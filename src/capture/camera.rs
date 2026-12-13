//! The webcam on Windows: `Windows.Media.Capture` (`WinRT`) through the
//! `windows` crate, safe calls only.
//!
//! The system's default camera is opened shared and read-only (other
//! programs can keep using it), in CPU memory, as BGRA pictures; a thread
//! takes the latest picture about 30 times a second and hands it to the
//! [`Shaper`] (scaled, converted, encoded). Stopping (dropping
//! [`CameraCapture`]) stops the thread, which closes the reader and the
//! camera: Windows' camera light goes off.
//!
//! Errors (no camera, in use, turned off for desktop programs in Windows'
//! privacy settings) end the capture with a message; nothing about the
//! device goes to the log but counts and sizes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context as _, Result};
use tracing::{debug, info, warn};

use ::windows::Graphics::Imaging::{BitmapBufferAccessMode, BitmapPixelFormat, SoftwareBitmap};
use ::windows::Media::Capture::Frames::{MediaFrameReader, MediaFrameSourceKind};
use ::windows::Media::Capture::{
    MediaCapture, MediaCaptureInitializationSettings, MediaCaptureMemoryPreference, MediaCaptureSharingMode,
    StreamingCaptureMode,
};
use ::windows::Media::MediaProperties::MediaEncodingSubtypes;
use ::windows::Storage::Streams::{Buffer, DataReader};

use super::Shaper;
use crate::i18n::t;
use crate::video::convert::{Frame, PixelOrder};

/// Largest picture accepted from a camera (4K): anything bigger is refused.
const MAX_SIDE: u32 = 4096;
/// Without a picture for this long after opening, the camera is given up.
const FIRST_PICTURE_WITHIN: Duration = Duration::from_secs(10);

/// The running webcam; dropping it stops the thread and releases the camera.
pub struct CameraCapture {
    stop: Arc<AtomicBool>,
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl CameraCapture {
    pub fn start(shaper: Shaper, ended: Arc<AtomicBool>, error: Arc<Mutex<Option<String>>>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        std::thread::Builder::new()
            .name("capture-camera".into())
            .spawn(move || {
                if let Err(e) = run(shaper, &s) {
                    warn!("camera: {e:#}");
                    if let Ok(mut slot) = error.lock() {
                        *slot = Some(format!("{e:#}"));
                    }
                }
                ended.store(true, Ordering::Relaxed);
            })?;
        Ok(Self { stop })
    }
}

/// The camera's reader, closed (with the camera) when dropped.
struct Opened {
    capture: MediaCapture,
    reader: MediaFrameReader,
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Ok(op) = self.reader.StopAsync() {
            let _ = op.join();
        }
        let _ = self.reader.Close();
        let _ = self.capture.Close();
        info!("camera: closed");
    }
}

fn open() -> Result<Opened> {
    let unavailable = || {
        t(
            "The webcam could not be opened (no camera, in use, or not allowed for desktop apps in Windows' privacy settings)",
            "Impossibile aprire la webcam (nessuna fotocamera, già in uso, o non consentita alle app desktop nelle impostazioni di privacy di Windows)",
        )
    };
    let settings = MediaCaptureInitializationSettings::new()?;
    settings.SetStreamingCaptureMode(StreamingCaptureMode::Video)?;
    settings.SetMemoryPreference(MediaCaptureMemoryPreference::Cpu)?;
    // Shared: other programs keep the camera, and we cannot change its format.
    settings.SetSharingMode(MediaCaptureSharingMode::SharedReadOnly)?;
    let capture = MediaCapture::new()?;
    capture
        .InitializeWithSettingsAsync(&settings)?
        .join()
        .context(unavailable())?;
    // The first colour source; others (infrared for Windows Hello, depth)
    // are skipped, and so is any that cannot be read.
    let color = capture.FrameSources()?.into_iter().find_map(|pair| {
        let source = pair.Value().ok()?;
        let kind = source.Info().ok()?.SourceKind().ok()?;
        (kind == MediaFrameSourceKind::Color).then_some(source)
    });
    let source = color.ok_or_else(|| anyhow!(unavailable()))?;
    let reader = capture
        .CreateFrameReaderWithSubtypeAsync(&source, &MediaEncodingSubtypes::Bgra8()?)?
        .join()?;
    let opened = Opened { capture, reader };
    opened.reader.StartAsync()?.join().context(unavailable())?;
    info!("camera: opened");
    Ok(opened)
}

fn run(mut shaper: Shaper, stop: &AtomicBool) -> Result<()> {
    let opened = open()?;
    let interval = shaper.min_interval();
    let started = Instant::now();
    let mut pictures = 0u64;
    let mut last_time = None;
    let mut data = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        let tick = Instant::now();
        if let Some(bitmap) = latest(&opened.reader, &mut last_time) {
            match copy(&bitmap, &mut data) {
                Ok((width, height, pitch)) => {
                    shaper.push(&Frame {
                        data: &data,
                        width,
                        height,
                        pitch,
                        order: PixelOrder::Bgra,
                    });
                    pictures += 1;
                    if pictures == 1 {
                        debug!("camera: first picture {width}×{height}");
                    }
                }
                Err(e) => debug!("camera: picture skipped: {e:#}"),
            }
        }
        if pictures == 0 && started.elapsed() > FIRST_PICTURE_WITHIN {
            return Err(anyhow!(t(
                "The webcam sends no pictures",
                "La webcam non invia immagini",
            )));
        }
        std::thread::sleep(interval.saturating_sub(tick.elapsed()));
    }
    info!("camera: stopped after {pictures} pictures");
    Ok(())
}

/// The newest picture, if it is not the one already taken.
fn latest(reader: &MediaFrameReader, last_time: &mut Option<i64>) -> Option<SoftwareBitmap> {
    let frame = reader.TryAcquireLatestFrame().ok()?;
    let time = frame
        .SystemRelativeTime()
        .ok()
        .and_then(|t| t.Value().ok())
        .map(|t| t.Duration);
    if time.is_some() && time == *last_time {
        return None;
    }
    *last_time = time;
    frame.VideoMediaFrame().ok()?.SoftwareBitmap().ok()
}

/// Copies a picture as BGRA into `data`: (width, height, bytes per row).
fn copy(bitmap: &SoftwareBitmap, data: &mut Vec<u8>) -> Result<(usize, usize, usize)> {
    let bitmap = if bitmap.BitmapPixelFormat()? == BitmapPixelFormat::Bgra8 {
        bitmap.clone()
    } else {
        SoftwareBitmap::Convert(bitmap, BitmapPixelFormat::Bgra8)?
    };
    let (width, height) = (bitmap.PixelWidth()?, bitmap.PixelHeight()?);
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err(anyhow!("bad size"));
    };
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return Err(anyhow!("size {w}×{h} refused"));
    }
    // Bytes per row as the system lays them out (at least width × 4).
    let stride = {
        let locked = bitmap.LockBuffer(BitmapBufferAccessMode::Read)?;
        let plane = locked.GetPlaneDescription(0)?;
        let _ = locked.Close();
        usize::try_from(plane.Stride).unwrap_or(0).max(w as usize * 4)
    };
    let size = u32::try_from(stride * h as usize)?;
    let buffer = Buffer::Create(size)?;
    bitmap.CopyToBuffer(&buffer)?;
    let length = buffer.Length()?;
    if length < size {
        // A tightly packed copy (the stride was only padding).
        if length as usize != w as usize * 4 * h as usize {
            return Err(anyhow!("copy of {length} bytes refused"));
        }
    }
    data.resize(length as usize, 0);
    DataReader::FromBuffer(&buffer)?.ReadBytes(data)?;
    let pitch = if length < size { w as usize * 4 } else { stride };
    Ok((w as usize, h as usize, pitch))
}
