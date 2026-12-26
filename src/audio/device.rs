//! Microphone and speakers (cpal: WASAPI on Windows, ALSA on Linux, where
//! the desktop's sound server is reached through its ALSA plugin). Linux is
//! not tried yet.
//!
//! Each device runs on its own thread, which owns the cpal stream until the
//! [`Capture`] or [`Playback`] value is dropped: dropping it stops the stream
//! and releases the device. The callbacks only copy samples to or from a
//! bounded [`SampleQueue`] in the device's own format; conversion happens in
//! the voice task (see `dsp`).

use anyhow::Result;

use super::dsp::SampleQueue;

/// Sample rate and channel count of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceFormat {
    pub rate: u32,
    pub channels: usize,
}

/// Speakers: samples pushed to `queue` (in `format`) are played.
pub struct Playback {
    pub queue: SampleQueue,
    pub format: DeviceFormat,
    _worker: Worker,
}

/// Microphone: captured samples (in `format`) arrive in `queue`.
pub struct Capture {
    pub queue: SampleQueue,
    pub format: DeviceFormat,
    _worker: Worker,
}

// Only the Windows backend builds streams; elsewhere these stay unused.
/// Seconds of audio a device queue can hold.
#[cfg_attr(not(windows), allow(dead_code))]
const PLAYBACK_SECONDS: f32 = 0.25;
#[cfg_attr(not(windows), allow(dead_code))]
const CAPTURE_SECONDS: f32 = 0.5;

#[cfg_attr(not(windows), allow(dead_code))]
fn queue_for(format: DeviceFormat, seconds: f32) -> SampleQueue {
    SampleQueue::new((format.rate as f32 * format.channels as f32 * seconds) as usize)
}

/// Names of the microphones (`input`) or speakers, for the settings.
/// Empty where audio devices are not supported.
pub fn device_names(input: bool) -> Vec<String> {
    imp::names(if input {
        imp::Direction::Input
    } else {
        imp::Direction::Output
    })
}

impl Playback {
    /// Opens the speakers called `name` (the system default if `None` or
    /// not found).
    pub fn start(name: Option<&str>) -> Result<Self> {
        let (queue, format, worker) = imp::start(imp::Direction::Output, name.map(str::to_string))?;
        Ok(Self {
            queue,
            format,
            _worker: worker,
        })
    }
}

impl Capture {
    /// Opens the microphone called `name` (the system default if `None` or
    /// not found). Call only after an explicit user action.
    pub fn start(name: Option<&str>) -> Result<Self> {
        let (queue, format, worker) = imp::start(imp::Direction::Input, name.map(str::to_string))?;
        Ok(Self {
            queue,
            format,
            _worker: worker,
        })
    }
}

/// Thread holding a device stream; stops it when dropped.
#[cfg_attr(not(windows), allow(dead_code))]
struct Worker {
    stop: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Closing the channel wakes the thread, which drops the stream.
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(any(windows, target_os = "linux"))]
mod imp {
    use std::sync::mpsc;
    use std::time::Duration;

    use anyhow::{anyhow, bail, Context, Result};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::SampleFormat;

    use super::{queue_for, DeviceFormat, SampleQueue, Worker, CAPTURE_SECONDS, PLAYBACK_SECONDS};

    #[derive(Clone, Copy)]
    pub enum Direction {
        Input,
        Output,
    }

    pub fn names(direction: Direction) -> Vec<String> {
        let mut names: Vec<String> = match devices(&cpal::default_host(), direction) {
            Ok(list) => list
                .iter()
                .filter_map(|d| d.description().ok().map(|d| d.name().to_string()))
                .collect(),
            Err(e) => {
                tracing::warn!("audio: listing devices: {e}");
                Vec::new()
            }
        };
        names.sort();
        names.dedup();
        names
    }

    fn devices(host: &cpal::Host, direction: Direction) -> Result<Vec<cpal::Device>, cpal::Error> {
        Ok(match direction {
            Direction::Input => host.input_devices()?.collect(),
            Direction::Output => host.output_devices()?.collect(),
        })
    }

    /// The first device of the list that `wanted` accepts.
    fn find(
        host: &cpal::Host,
        direction: Direction,
        wanted: impl Fn(&cpal::Device) -> bool,
    ) -> Option<cpal::Device> {
        devices(host, direction).ok()?.into_iter().find(wanted)
    }

    pub fn start(
        direction: Direction,
        device: Option<String>,
    ) -> Result<(SampleQueue, DeviceFormat, Worker)> {
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(SampleQueue, DeviceFormat)>>(1);
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let name = match direction {
            Direction::Input => "rico-microphone",
            Direction::Output => "rico-speakers",
        };
        let thread = std::thread::Builder::new().name(name.into()).spawn(move || {
            match open(direction, device.as_deref()) {
                Ok((stream, queue, format)) => {
                    if let Err(e) = stream.play() {
                        let _ = ready_tx.send(Err(anyhow!("starting the audio stream: {e}")));
                        return;
                    }
                    let _ = ready_tx.send(Ok((queue, format)));
                    // Keep the stream alive until the owner goes away.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })?;
        let worker = Worker {
            stop: Some(stop_tx),
            thread: Some(thread),
        };
        let (queue, format) = ready_rx
            .recv_timeout(Duration::from_secs(10))
            .context("the audio device did not start")??;
        Ok((queue, format, worker))
    }

    fn open(direction: Direction, name: Option<&str>) -> Result<(cpal::Stream, SampleQueue, DeviceFormat)> {
        let host = cpal::default_host();
        if let Some(name) = name {
            let called = |d: &cpal::Device| d.description().is_ok_and(|desc| desc.name() == name);
            if let Some(device) = find(&host, direction, called) {
                return open_device(direction, &device);
            }
            tracing::warn!("audio: chosen device not found, using the default one");
        }
        let device = match direction {
            Direction::Input => host.default_input_device().context("no microphone found")?,
            Direction::Output => host.default_output_device().context("no speakers found")?,
        };
        // cpal's default device is a virtual one, which follows the system's
        // choice. On Windows it can stop opening until the program ends
        // ("Cannot change thread mode after it is set", RustAudio/cpal#1402):
        // the real device behind it still works.
        open_device(direction, &device).or_else(|e| {
            let same = |d: &cpal::Device| matches!((d.id(), device.id()), (Ok(a), Ok(b)) if a == b);
            let Some(real) = find(&host, direction, same) else {
                return Err(e);
            };
            tracing::warn!("audio: the default device did not open, trying the real one: {e:#}");
            open_device(direction, &real)
        })
    }

    fn open_device(
        direction: Direction,
        device: &cpal::Device,
    ) -> Result<(cpal::Stream, SampleQueue, DeviceFormat)> {
        let supported = match direction {
            Direction::Input => device.default_input_config()?,
            Direction::Output => device.default_output_config()?,
        };
        let config = supported.config();
        let format = DeviceFormat {
            rate: config.sample_rate,
            channels: config.channels as usize,
        };
        if format.channels == 0 || format.rate == 0 {
            bail!("the audio device reports an invalid format");
        }
        let stream = match (direction, supported.sample_format()) {
            (Direction::Output, SampleFormat::F32) => {
                let queue = queue_for(format, PLAYBACK_SECONDS);
                let q = queue.clone();
                let s = device.build_output_stream::<f32, _, _>(
                    config,
                    move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                        q.pop_into(data);
                    },
                    |e| tracing::warn!("audio: speakers: {e}"),
                    None,
                )?;
                (s, queue)
            }
            (Direction::Output, SampleFormat::I16) => {
                let queue = queue_for(format, PLAYBACK_SECONDS);
                let q = queue.clone();
                let mut buf: Vec<f32> = Vec::new();
                let s = device.build_output_stream::<i16, _, _>(
                    config,
                    move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                        buf.resize(data.len(), 0.0);
                        q.pop_into(&mut buf);
                        for (d, s) in data.iter_mut().zip(&buf) {
                            *d = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                        }
                    },
                    |e| tracing::warn!("audio: speakers: {e}"),
                    None,
                )?;
                (s, queue)
            }
            (Direction::Input, SampleFormat::F32) => {
                let queue = queue_for(format, CAPTURE_SECONDS);
                let q = queue.clone();
                let s = device.build_input_stream::<f32, _, _>(
                    config,
                    move |data: &[f32], _: &cpal::InputCallbackInfo| q.push(data),
                    |e| tracing::warn!("audio: microphone: {e}"),
                    None,
                )?;
                (s, queue)
            }
            (Direction::Input, SampleFormat::I16) => {
                let queue = queue_for(format, CAPTURE_SECONDS);
                let q = queue.clone();
                let mut buf: Vec<f32> = Vec::new();
                let s = device.build_input_stream::<i16, _, _>(
                    config,
                    move |data: &[i16], _: &cpal::InputCallbackInfo| {
                        buf.clear();
                        buf.extend(data.iter().map(|s| f32::from(*s) / f32::from(i16::MAX)));
                        q.push(&buf);
                    },
                    |e| tracing::warn!("audio: microphone: {e}"),
                    None,
                )?;
                (s, queue)
            }
            (_, other) => bail!("unsupported audio sample format: {other:?}"),
        };
        let (stream, queue) = stream;
        Ok((stream, queue, format))
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use anyhow::{bail, Result};

    use super::{DeviceFormat, SampleQueue, Worker};

    #[derive(Clone, Copy)]
    pub enum Direction {
        Input,
        Output,
    }

    pub fn start(_: Direction, _: Option<String>) -> Result<(SampleQueue, DeviceFormat, Worker)> {
        bail!("microphone and speakers are only supported on Windows and Linux for now")
    }

    pub fn names(_: Direction) -> Vec<String> {
        Vec::new()
    }
}
