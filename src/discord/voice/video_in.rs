//! Video received on a voice connection: the webcams of a call, or the
//! picture of a watched stream (Go Live).
//!
//! Each source (a video SSRC from the server's op 12) is put back together
//! frame by frame; its decoder thread starts at its first complete frame,
//! and only while the pictures are wanted (the interface shows them).
//! When they are not, every decoder stops and packets are ignored: the
//! call costs no decoding while its video is out of sight. Sources and
//! decoders are capped ([`MAX_VIDEO_SOURCES`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;
use tracing::{info, warn};

use crate::video::decoder::{Sink, VideoDecoder};
use crate::video::h264::Depacketizer;

/// Most video sources followed on one connection (and so most decoders).
pub const MAX_VIDEO_SOURCES: usize = 8;

/// Where the decoded pictures of a source go, given the sender's user ID
/// when its first frame arrives; `None` turns the source down.
pub type VideoSinks = Arc<dyn Fn(&str) -> Option<Sink> + Send + Sync>;

/// One destination for every source: a watched stream has one picture.
pub fn one_sink(sink: Sink) -> VideoSinks {
    let sink = Arc::new(Mutex::new(sink));
    Arc::new(move |_user: &str| {
        let sink = sink.clone();
        let forward: Sink = Box::new(move |picture| {
            if let Ok(mut s) = sink.lock() {
                s(picture);
            }
        });
        Some(forward)
    })
}

pub(super) struct Source {
    pub user: String,
    pub depack: Depacketizer,
    decoder: Option<VideoDecoder>,
    /// The decoder could not start: not tried again for this source.
    failed: bool,
}

/// Decoder counters, summed over the sources.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Totals {
    pub decoded: u64,
    pub dropped: u64,
    pub errors: u64,
}

impl Totals {
    fn add(&mut self, d: &VideoDecoder) {
        use std::sync::atomic::Ordering::Relaxed;
        self.decoded += d.shared.decoded.load(Relaxed);
        self.dropped += d.shared.dropped.load(Relaxed);
        self.errors += d.shared.errors.load(Relaxed);
    }
}

pub(super) struct VideoIn {
    sinks: VideoSinks,
    /// The pictures are shown: decoders run.
    wanted: bool,
    /// Video SSRC → its source, from op 12.
    pub sources: HashMap<u32, Source>,
    /// Retransmission SSRC → video SSRC (RFC 4588).
    pub rtx: HashMap<u32, u32>,
    /// Packets asked again: (video SSRC, sequence) → (when, how many times).
    nacked: HashMap<(u32, u16), (Instant, u8)>,
    pub last_pli: Option<Instant>,
    /// Diagnostics for the log, a minute at a time.
    pub watch: StallWatch,
    /// Counters of the decoders already stopped, so the totals only grow.
    stopped: Totals,
}

impl VideoIn {
    pub fn new(sinks: VideoSinks, wanted: bool) -> Self {
        Self {
            sinks,
            wanted,
            sources: HashMap::new(),
            rtx: HashMap::new(),
            nacked: HashMap::new(),
            last_pli: None,
            watch: StallWatch::default(),
            stopped: Totals::default(),
        }
    }

    pub fn wanted(&self) -> bool {
        self.wanted
    }

    /// Shows or hides the pictures; `true` if that changed. Hiding stops
    /// every decoder.
    pub fn set_wanted(&mut self, wanted: bool) -> bool {
        if self.wanted == wanted {
            return false;
        }
        self.wanted = wanted;
        if !wanted {
            for source in self.sources.values_mut() {
                if let Some(d) = source.decoder.take() {
                    self.stopped.add(&d);
                }
                source.failed = false;
            }
            self.nacked.clear();
        }
        true
    }

    /// A user's video SSRCs (op 12); an empty list: their video stopped.
    pub fn set_user_sources(&mut self, user: &str, ssrcs: &[u32]) {
        if ssrcs.is_empty() {
            self.remove_user(user);
            return;
        }
        for &ssrc in ssrcs {
            if self.sources.len() >= MAX_VIDEO_SOURCES && !self.sources.contains_key(&ssrc) {
                break;
            }
            self.sources.entry(ssrc).or_insert_with(|| Source {
                user: user.to_string(),
                depack: Depacketizer::default(),
                decoder: None,
                failed: false,
            });
        }
    }

    pub fn remove_user(&mut self, user: &str) {
        let stopped = &mut self.stopped;
        self.sources.retain(|_, s| {
            let keep = s.user != user;
            if let (false, Some(d)) = (keep, &s.decoder) {
                stopped.add(d);
            }
            keep
        });
        let sources = &self.sources;
        self.rtx.retain(|_, media| sources.contains_key(media));
    }

    /// The decoder of a source, started now if needed: `None` while the
    /// pictures are not wanted, or if it cannot run.
    pub fn decoder(&mut self, ssrc: u32) -> Option<&VideoDecoder> {
        if !self.wanted {
            return None;
        }
        let source = self.sources.get_mut(&ssrc)?;
        if source.decoder.is_none() && !source.failed {
            let started = (self.sinks)(&source.user).map(VideoDecoder::start);
            match started {
                Some(Ok(d)) => source.decoder = Some(d),
                Some(Err(e)) => {
                    warn!("video in: decoder not started: {e:#}");
                    source.failed = true;
                }
                None => source.failed = true,
            }
        }
        source.decoder.as_ref()
    }

    /// A packet is missing somewhere: worth calling [`Self::ask_again`].
    pub fn has_gaps(&self) -> bool {
        self.wanted && self.sources.values().any(|s| s.depack.has_gap())
    }

    /// The missing packets to ask again now, for each video SSRC. How long
    /// they are waited for, and how often asked, follows the ping.
    pub fn ask_again(&mut self, now: Instant, ping_ms: Option<u32>) -> Vec<(u32, Vec<u16>)> {
        self.nacked
            .retain(|_, (at, _)| now.duration_since(*at) < NACK_FORGET);
        if !self.wanted {
            return Vec::new();
        }
        let ping = ping_ms.map_or(DEFAULT_PING, |ms| Duration::from_millis(ms.into()));
        let again_after = ping + NACK_MARGIN;
        let patience = (again_after * 2).clamp(MIN_PATIENCE, MAX_PATIENCE);
        let mut out = Vec::new();
        for (&ssrc, source) in &mut self.sources {
            source.depack.set_patience(patience);
            let mut ask = Vec::new();
            for seq in source.depack.missing(NACK_MAX) {
                let entry = self.nacked.entry((ssrc, seq)).or_insert((now, 0));
                let due = entry.1 == 0 || now.duration_since(entry.0) >= again_after;
                if due && entry.1 < NACK_TRIES {
                    *entry = (now, entry.1 + 1);
                    ask.push(seq);
                }
            }
            if !ask.is_empty() {
                out.push((ssrc, ask));
            }
        }
        out
    }

    /// Sources whose decoder waits for (or would like) a keyframe.
    pub fn keyframe_wanted(&self) -> Vec<u32> {
        self.sources
            .iter()
            .filter(|(_, s)| s.decoder.as_ref().is_some_and(VideoDecoder::needs_keyframe))
            .map(|(ssrc, _)| *ssrc)
            .collect()
    }

    pub fn totals(&self) -> Totals {
        let mut t = self.stopped;
        for d in self.sources.values().filter_map(|s| s.decoder.as_ref()) {
            t.add(d);
        }
        t
    }
}

/// Most packets in one NACK round.
pub(super) const NACK_MAX: usize = 64;
/// A missing packet is asked again (NACK) at most this many times.
const NACK_TRIES: u8 = 3;
/// Added to the ping for the time the answer takes: the server's own work,
/// packets a little late.
const NACK_MARGIN: Duration = Duration::from_millis(40);
const NACK_FORGET: Duration = Duration::from_secs(2);
/// Before the first heartbeat answer.
const DEFAULT_PING: Duration = Duration::from_millis(60);
/// A missing packet is waited for the time of two requests, within these: the
/// video stands still meanwhile, but giving up costs about a second (until
/// the next keyframe).
const MIN_PATIENCE: Duration = Duration::from_millis(133);
const MAX_PATIENCE: Duration = Duration::from_millis(400);

/// A pause in the video packets at least this long counts as a stall.
const VIDEO_STALL: Duration = Duration::from_millis(500);

/// What the received video did in the last minute, to tell where a frozen
/// stream comes from: no packets (the person streaming or the network) or
/// packets without pictures (Rico: lost packets, waiting for a keyframe,
/// the decoder). Numbers only.
#[derive(Debug, Default)]
pub(super) struct StallWatch {
    packets: u64,
    last_packet: Option<Instant>,
    /// Pauses between packets over [`VIDEO_STALL`], and the longest one.
    stalls: u32,
    longest: Duration,
    /// Times the depacketizer found packets missing.
    pub(super) losses: u32,
    pub(super) keyframe_requests: u32,
    /// Seconds with no packet; seconds with packets but no new picture.
    silent_seconds: u32,
    stuck_seconds: u32,
    packets_at_second: u64,
    pictures_at_second: u64,
    pictures_at_minute: u64,
    dropped_at_minute: u64,
    nacked_at_minute: u64,
    retransmitted_at_minute: u64,
}

impl StallWatch {
    pub(super) fn packet(&mut self, now: Instant) {
        if let Some(last) = self.last_packet {
            let gap = now.duration_since(last);
            if gap >= VIDEO_STALL {
                self.stalls += 1;
            }
            self.longest = self.longest.max(gap);
        }
        self.last_packet = Some(now);
        self.packets += 1;
    }

    /// Once a second, with the decoder's count of pictures.
    pub(super) fn second(&mut self, pictures: u64) {
        if self.packets == self.packets_at_second {
            self.silent_seconds += 1;
        } else if pictures == self.pictures_at_second {
            self.stuck_seconds += 1;
        }
        self.packets_at_second = self.packets;
        self.pictures_at_second = pictures;
    }

    /// Once a minute while video is received: the log line (also for a minute with
    /// no video at all: the stream stopped), then a new minute.
    pub(super) fn minute(&mut self, pictures: u64, dropped: u64, nacked: u64, retransmitted: u64) {
        info!(
            "video in, last minute: {} packets, {} pauses over {} ms (longest {} ms), \
             {} s without packets, {} s with packets but no new picture; {} pictures, {} dropped, \
             {} losses, {} packets asked again, {} came, {} keyframe requests",
            self.packets,
            self.stalls,
            VIDEO_STALL.as_millis(),
            self.longest.as_millis(),
            self.silent_seconds,
            self.stuck_seconds,
            pictures.saturating_sub(self.pictures_at_minute),
            dropped.saturating_sub(self.dropped_at_minute),
            self.losses,
            nacked.saturating_sub(self.nacked_at_minute),
            retransmitted.saturating_sub(self.retransmitted_at_minute),
            self.keyframe_requests,
        );
        *self = Self {
            last_packet: self.last_packet,
            pictures_at_second: pictures,
            pictures_at_minute: pictures,
            dropped_at_minute: dropped,
            nacked_at_minute: nacked,
            retransmitted_at_minute: retransmitted,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stall_watch_tells_missing_packets_from_missing_pictures() {
        let mut w = StallWatch::default();
        let start = Instant::now();
        w.packet(start);
        w.packet(start + Duration::from_millis(20));
        w.second(1); // packets and a picture
        w.second(1); // no packets: the sender or the network
        w.packet(start + Duration::from_millis(2_020));
        w.second(1); // packets, no new picture: Rico's side
        assert_eq!((w.silent_seconds, w.stuck_seconds), (1, 1));
        assert_eq!(w.stalls, 1);
        assert_eq!(w.longest, Duration::from_secs(2));
        w.minute(1, 0, 0, 0);
        assert_eq!((w.packets, w.stalls, w.silent_seconds), (0, 0, 0));
        // A minute with no video at all is counted too (and logged).
        for _ in 0..60 {
            w.second(1);
        }
        assert_eq!(w.silent_seconds, 60);
        assert!(
            w.last_packet.is_some(),
            "the next gap is measured from the last packet"
        );
    }

    fn counting_sinks() -> (VideoSinks, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let sinks: VideoSinks = Arc::new(move |user: &str| {
            log.lock().unwrap().push(user.to_string());
            let sink: Sink = Box::new(|_| {});
            Some(sink)
        });
        (sinks, asked)
    }

    /// A 30 or 60 fps stream, one packet a frame, one of them lost: asked
    /// again as soon as the next one comes, the answer after `ping`.
    fn recovers(fps: u32, ping_ms: u32) -> bool {
        const LOST: u16 = 10;
        let (sinks, _) = counting_sinks();
        let mut v = VideoIn::new(sinks, true);
        v.set_user_sources("1", &[7]);
        let start = Instant::now();
        let at = |frame: u32| Duration::from_millis(u64::from(frame * 1000 / fps));
        let slice = [0x61, 1, 2, 3];
        // As in the call: once at the start, then with every packet.
        v.ask_again(start, Some(ping_ms));
        let mut answer: Option<Duration> = None;
        for frame in 0..100u32 {
            if answer.is_some_and(|t| t <= at(frame)) {
                answer = None;
                let ts = u32::from(LOST) * 90_000 / fps;
                let out = v.sources.get_mut(&7).unwrap().depack.push(LOST, ts, true, &slice);
                assert!(!out.lost && !v.has_gaps());
            }
            if frame == u32::from(LOST) {
                continue;
            }
            let depack = &mut v.sources.get_mut(&7).unwrap().depack;
            if depack.push(frame as u16, frame * 90_000 / fps, true, &slice).lost {
                return false;
            }
            if v.has_gaps() {
                for (ssrc, seqs) in v.ask_again(start + at(frame), Some(ping_ms)) {
                    assert_eq!((ssrc, seqs), (7, vec![LOST]));
                    answer.get_or_insert_with(|| at(frame) + Duration::from_millis(ping_ms.into()));
                }
            }
        }
        true
    }

    #[test]
    fn a_lost_packet_comes_back_in_time() {
        for fps in [30, 60] {
            for ping in [20, 56, 100, 200] {
                assert!(recovers(fps, ping), "{fps} fps, ping {ping} ms");
            }
        }
        // So far away that waiting would stop the video for too long.
        assert!(!recovers(30, 900));
    }

    #[test]
    fn a_missing_packet_is_asked_a_few_times_by_the_ping() {
        let (sinks, _) = counting_sinks();
        let mut v = VideoIn::new(sinks, true);
        v.set_user_sources("1", &[7]);
        let depack = &mut v.sources.get_mut(&7).unwrap().depack;
        depack.push(0, 0, true, &[0x61, 1]);
        depack.push(2, 3_000, true, &[0x61, 1]);
        let start = Instant::now();
        let asked = |v: &mut VideoIn, ms| {
            !v.ask_again(start + Duration::from_millis(ms), Some(60))
                .is_empty()
        };
        assert!(asked(&mut v, 0));
        assert!(!asked(&mut v, 50));
        assert!(asked(&mut v, 100));
        assert!(asked(&mut v, 200));
        assert!(!asked(&mut v, 300), "only {NACK_TRIES} times");
        // Nothing is asked for a video nobody looks at.
        v.set_wanted(false);
        assert!(!v.has_gaps() && !asked(&mut v, 3_000));
    }

    #[test]
    fn decoders_run_only_while_the_video_is_shown() {
        let (sinks, asked) = counting_sinks();
        let mut v = VideoIn::new(sinks, false);
        v.set_user_sources("1", &[10]);
        // Hidden: no decoder, nobody asked for a picture slot.
        assert!(v.decoder(10).is_none());
        assert!(asked.lock().unwrap().is_empty());
        assert!(v.set_wanted(true));
        assert!(!v.set_wanted(true));
        assert!(v.decoder(10).is_some());
        assert_eq!(*asked.lock().unwrap(), ["1"]);
        // A new decoder waits for a keyframe: asked for.
        assert_eq!(v.keyframe_wanted(), [10]);
        // Hidden again: decoders stop; shown again: a new one.
        assert!(v.set_wanted(false));
        assert!(v.keyframe_wanted().is_empty());
        assert!(v.set_wanted(true));
        assert!(v.decoder(10).is_some());
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[test]
    fn sources_are_capped_and_follow_op_12() {
        let (sinks, _) = counting_sinks();
        let mut v = VideoIn::new(sinks, true);
        let many: Vec<u32> = (1..=20).collect();
        v.set_user_sources("1", &many);
        assert_eq!(v.sources.len(), MAX_VIDEO_SOURCES);
        v.rtx.insert(100, 1);
        // An empty list: that person's video stopped.
        v.set_user_sources("1", &[]);
        assert!(v.sources.is_empty());
        assert!(v.rtx.is_empty());
    }

    #[test]
    fn a_refused_source_is_not_asked_again() {
        let asked = Arc::new(Mutex::new(0));
        let n = asked.clone();
        let sinks: VideoSinks = Arc::new(move |_: &str| {
            *n.lock().unwrap() += 1;
            None
        });
        let mut v = VideoIn::new(sinks, true);
        v.set_user_sources("1", &[10]);
        assert!(v.decoder(10).is_none());
        assert!(v.decoder(10).is_none());
        assert_eq!(*asked.lock().unwrap(), 1);
    }
}
