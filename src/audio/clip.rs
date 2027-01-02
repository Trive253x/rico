//! Plays a voice message: Opus in an Ogg file, as Discord sends them.
//!
//! The file comes from others: it is read here with every length checked
//! (Ogg is only pages around the packets), and the packets go to the same
//! decoder as the voice channels', one at a time. It plays on its own
//! thread, never on the interface's, and stops when the [`Clip`] is dropped.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};

use super::codec::Decoder;
use super::device::Playback;
use super::dsp::PlaybackConverter;
use super::{CHANNELS, SAMPLE_RATE};

/// Largest file played (Discord's own limit for who sends it is lower).
pub const MAX_BYTES: usize = 25 * 1024 * 1024;
/// How much is kept ready for the speakers, and how often it is filled.
const AHEAD: f32 = 0.12;
const CHUNK: Duration = Duration::from_millis(40);
/// Largest page of an Ogg file: 27 bytes, 255 lengths, 255 × 255 of data.
const PAGE_HEADER: usize = 27;

/// The packets of an Ogg Opus file, and the samples (per channel) to skip at
/// the start.
#[derive(Debug)]
struct Sound {
    packets: Vec<Vec<u8>>,
    skip: usize,
}

fn read_ogg(mut file: &[u8]) -> Result<Sound> {
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut open: Vec<u8> = Vec::new();
    while !file.is_empty() {
        ensure!(file.starts_with(b"OggS"), "not an Ogg file");
        let count = usize::from(*file.get(PAGE_HEADER - 1).context("cut page")?);
        let lengths = file.get(PAGE_HEADER..PAGE_HEADER + count).context("cut page")?;
        let size: usize = lengths.iter().map(|l| usize::from(*l)).sum();
        let start = PAGE_HEADER + count;
        let mut data = file.get(start..start + size).context("cut page")?;
        for &len in lengths {
            let (piece, rest) = data.split_at(usize::from(len));
            data = rest;
            open.extend_from_slice(piece);
            // A full piece goes on in the next one.
            if len < 255 {
                packets.push(std::mem::take(&mut open));
            }
        }
        file = &file[start + size..];
    }
    // First what it is, then the tags, then the sound.
    let mut packets = packets.into_iter();
    let head = packets.next().context("no sound")?;
    ensure!(head.starts_with(b"OpusHead") && head.len() >= 19, "not Opus");
    ensure!(head[18] == 0, "more than two channels");
    let skip = usize::from(u16::from_le_bytes([head[10], head[11]]));
    if !packets.next().is_some_and(|t| t.starts_with(b"OpusTags")) {
        bail!("no Opus tags");
    }
    Ok(Sound {
        packets: packets.collect(),
        skip,
    })
}

#[derive(Default)]
struct Shared {
    /// Milliseconds heard so far.
    heard: AtomicU32,
    done: AtomicBool,
    failed: AtomicBool,
}

/// A sound that plays for as long as this value lives.
pub struct Clip {
    shared: Arc<Shared>,
    /// `true` pauses, `false` goes on; closed, it stops.
    pause: mpsc::Sender<bool>,
    paused: bool,
}

impl Clip {
    /// Plays an Ogg Opus file on the speakers called `device` (as in the
    /// settings), at `volume`.
    pub fn start(file: Vec<u8>, device: Option<String>, volume: f32) -> Self {
        let (pause, commands) = mpsc::channel();
        let shared = Arc::new(Shared::default());
        let on_thread = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("rico-clip".into())
            .spawn(move || {
                let played = read_ogg(&file).and_then(|sound| {
                    drop(file);
                    play(&sound, device.as_deref(), volume, &commands, &on_thread)
                });
                if let Err(e) = played {
                    tracing::warn!("audio: voice message: {e:#}");
                    on_thread.failed.store(true, Ordering::Relaxed);
                }
                on_thread.done.store(true, Ordering::Relaxed);
            });
        if let Err(e) = spawned {
            tracing::warn!("audio: voice message: {e}");
            shared.failed.store(true, Ordering::Relaxed);
            shared.done.store(true, Ordering::Relaxed);
        }
        Self {
            shared,
            pause,
            paused: false,
        }
    }

    pub fn toggle(&mut self) {
        self.paused = !self.paused;
        // Closed when the sound is over.
        let _ = self.pause.send(self.paused);
    }

    pub fn paused(&self) -> bool {
        self.paused
    }

    pub fn heard(&self) -> Duration {
        Duration::from_millis(self.shared.heard.load(Ordering::Relaxed).into())
    }

    /// Over: `Ok` if it was heard to the end.
    pub fn finished(&self) -> Option<Result<(), ()>> {
        self.shared
            .done
            .load(Ordering::Relaxed)
            .then(|| match self.shared.failed.load(Ordering::Relaxed) {
                true => Err(()),
                false => Ok(()),
            })
    }
}

fn play(
    sound: &Sound,
    device: Option<&str>,
    volume: f32,
    commands: &mpsc::Receiver<bool>,
    shared: &Shared,
) -> Result<()> {
    let speakers = Playback::start(device)?;
    let format = speakers.format;
    let mut decoder = Decoder::new()?;
    let mut converter = PlaybackConverter::new(format.rate, format.channels);
    let per_second = format.rate as f32 * format.channels as f32;
    let mut skip = sound.skip * CHANNELS;
    let mut given = 0.0;
    let mut out = Vec::new();
    let mut packets = sound.packets.iter();
    let mut over = false;
    while !over || !speakers.queue.is_empty() {
        while !over && speakers.queue.len() < (per_second * AHEAD) as usize {
            let Some(packet) = packets.next() else {
                over = true;
                break;
            };
            // A packet that cannot be read is a short silence, not the end.
            let Ok(mut pcm) = decoder.decode(packet) else {
                continue;
            };
            let skipped = skip.min(pcm.len());
            pcm.drain(..skipped);
            skip -= skipped;
            pcm.iter_mut().for_each(|s| *s *= volume);
            given += pcm.len() as f32 / CHANNELS as f32 / SAMPLE_RATE as f32;
            out.clear();
            converter.process(&pcm, &mut out);
            speakers.queue.push(&out);
        }
        let heard = given - speakers.queue.len() as f32 / per_second;
        shared
            .heard
            .store((heard.max(0.0) * 1000.0) as u32, Ordering::Relaxed);
        let mut command = commands.recv_timeout(CHUNK);
        while command == Ok(true) {
            command = commands.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected);
        }
        if command == Err(mpsc::RecvTimeoutError::Disconnected) {
            break;
        }
    }
    Ok(())
}

/// An Ogg file around Opus packets (for the demo and the tests).
fn write_ogg(packets: &[Vec<u8>]) -> Vec<u8> {
    let mut head = b"OpusHead\x01\x02".to_vec();
    head.extend([0x38, 0x01, 0x80, 0xbb, 0, 0, 0, 0, 0]);
    let mut out = Vec::new();
    for p in [&head, &b"OpusTags\0\0\0\0\0\0\0\0".to_vec()]
        .into_iter()
        .chain(packets)
    {
        out.extend(b"OggS");
        out.extend([0; PAGE_HEADER - 5]);
        out.push((p.len() / 255 + 1) as u8);
        out.extend(std::iter::repeat_n(255, p.len() / 255));
        out.push((p.len() % 255) as u8);
        out.extend(p);
    }
    out
}

/// A few seconds of soft notes, as a voice message of the demo.
pub fn demo_file(seconds: u32) -> Vec<u8> {
    let Ok(mut encoder) = super::codec::Encoder::new() else {
        return Vec::new();
    };
    let frames = seconds as usize * SAMPLE_RATE as usize * CHANNELS / super::FRAME_LEN;
    let mut at = 0u32;
    let packets: Vec<Vec<u8>> = (0..frames)
        .filter_map(|_| {
            let pcm: Vec<f32> = (0..super::FRAME_LEN / CHANNELS)
                .flat_map(|_| {
                    let t = at as f32 / SAMPLE_RATE as f32;
                    at += 1;
                    let hz = [262.0, 330.0, 392.0, 330.0][(t * 2.0) as usize % 4];
                    let level = 0.15 * (-4.0 * (t * 2.0).fract()).exp();
                    [level * (std::f32::consts::TAU * hz * t).sin(); CHANNELS]
                })
                .collect();
            encoder.encode(&pcm).ok()
        })
        .collect();
    write_ogg(&packets)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_the_packets() {
        let packets = vec![vec![1; 10], vec![2; 255], vec![3; 700], vec![4]];
        let sound = read_ogg(&write_ogg(&packets)).unwrap();
        assert_eq!(sound.packets, packets);
        assert_eq!(sound.skip, 312);

        let sound = read_ogg(&demo_file(2)).unwrap();
        let mut decoder = Decoder::new().unwrap();
        let samples: usize = sound
            .packets
            .iter()
            .map(|p| decoder.decode(p).unwrap().len())
            .sum();
        assert_eq!(samples, 2 * SAMPLE_RATE as usize * CHANNELS);
    }

    #[test]
    fn broken_files_are_errors() {
        let good = write_ogg(&[vec![1; 300]]);
        // Cut anywhere, and with any byte changed: never a panic.
        for n in 0..good.len() {
            let _ = read_ogg(&good[..n]);
            let mut bad = good.clone();
            bad[n] ^= 0xff;
            let _ = read_ogg(&bad);
        }
        assert!(read_ogg(b"").is_err());
        assert!(read_ogg(b"RIFF....WAVE").is_err());
        assert!(read_ogg(&good[..good.len() - 1]).is_err());
    }
}
