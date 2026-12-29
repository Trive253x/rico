//! The ringtone of an incoming call, made here note by note (no sound file):
//! four soft notes going up, then a pause.
//!
//! It plays on its own thread, never on the interface's, and stops when the
//! [`Ringtone`] is dropped, or by itself after [`LONGEST`].

use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::device::Playback;
use super::dsp::{mono_to_stereo, PlaybackConverter};
use super::SAMPLE_RATE;

/// Even if nobody ever says that the call is over.
const LONGEST: Duration = Duration::from_secs(60);
/// From one time to the next (seconds).
const EVERY: f32 = 2.4;
/// When each note starts (seconds) and how high it is (Hz).
const NOTES: [(f32, f32); 4] = [(0.0, 523.25), (0.16, 659.25), (0.32, 783.99), (0.48, 1046.5)];
/// How fast a note dies away (per second).
const DECAY: f32 = 5.0;
const LOUDNESS: f32 = 0.16;
/// What is made at a time, and how much is kept ready for the speakers.
const CHUNK: Duration = Duration::from_millis(40);
const AHEAD: f32 = 0.12;

/// The ringtone `at` seconds from its start, for ever.
fn sample(at: f32) -> f32 {
    let at = at % EVERY;
    let note = |&(start, hz): &(f32, f32)| {
        let t = at - start;
        if t < 0.0 {
            return 0.0;
        }
        // 5 ms to come up, or it would click.
        let level = (t / 0.005).min(1.0) * (-DECAY * t).exp();
        let wave = std::f32::consts::TAU * hz * t;
        level * (wave.sin() + 0.2 * (wave * 2.0).sin())
    };
    LOUDNESS * NOTES.iter().map(note).sum::<f32>()
}

/// It rings for as long as this value lives.
pub struct Ringtone {
    _stop: mpsc::Sender<()>,
}

impl Ringtone {
    /// On the speakers called `device` (as in the settings), at `volume`.
    pub fn start(device: Option<String>, volume: f32) -> Self {
        let (stop, stopped) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("rico-ringtone".into())
            .spawn(move || {
                if let Err(e) = play(device.as_deref(), volume, &stopped) {
                    tracing::warn!("audio: ringtone: {e:#}");
                }
            });
        if let Err(e) = spawned {
            tracing::warn!("audio: ringtone: {e}");
        }
        Self { _stop: stop }
    }
}

fn play(device: Option<&str>, volume: f32, stopped: &mpsc::Receiver<()>) -> anyhow::Result<()> {
    let speakers = Playback::start(device)?;
    let format = speakers.format;
    let mut converter = PlaybackConverter::new(format.rate, format.channels);
    let ready = (format.rate as f32 * format.channels as f32 * AHEAD) as usize;
    let samples = (SAMPLE_RATE as f32 * CHUNK.as_secs_f32()) as u64;
    let begun = Instant::now();
    let mut next = 0;
    let mut out = Vec::new();
    while begun.elapsed() < LONGEST {
        while speakers.queue.len() < ready {
            let mono: Vec<f32> = (next..next + samples)
                .map(|i| volume * sample((i as f64 / f64::from(SAMPLE_RATE)) as f32))
                .collect();
            next += samples;
            out.clear();
            converter.process(&mono_to_stereo(&mono), &mut out);
            speakers.queue.push(&out);
        }
        match stopped.recv_timeout(CHUNK) {
            Err(RecvTimeoutError::Timeout) => {}
            // Answered, declined or over.
            _ => break,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rings_softly_then_pauses() {
        let at = |s: f32| (s * SAMPLE_RATE as f32) as usize;
        let sound: Vec<f32> = (0..at(EVERY))
            .map(|i| sample(i as f32 / SAMPLE_RATE as f32))
            .collect();
        assert!(sound.iter().all(|s| s.is_finite() && s.abs() < 0.8));
        let loudest = |part: &[f32]| part.iter().fold(0.0f32, |a, s| a.max(s.abs()));
        assert!(loudest(&sound[..at(0.7)]) > 0.1);
        assert!(loudest(&sound[at(1.8)..]) < 0.01);
        // It starts and starts again without a click.
        assert!(sample(0.0).abs() < 1e-6 && sample(EVERY).abs() < 1e-3);
    }
}
