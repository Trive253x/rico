//! Keeps the screen on while a stream is watched. Only on Windows, for now.

#[cfg(windows)]
use windows::System::Display::DisplayRequest;

/// Windows neither turns the screen off nor sleeps for as long as this value
/// lives. To be made and dropped on the window's thread: Windows accepts the
/// request only from there. If it does not, the stream plays anyway.
pub struct ScreenOn {
    #[cfg(windows)]
    request: Option<DisplayRequest>,
}

impl ScreenOn {
    pub fn new() -> Self {
        #[cfg(windows)]
        {
            let request = DisplayRequest::new().and_then(|r| r.RequestActive().map(|()| r));
            match &request {
                Ok(_) => tracing::info!("screen: kept on"),
                Err(e) => tracing::warn!("screen: not kept on: {e}"),
            }
            Self {
                request: request.ok(),
            }
        }
        #[cfg(not(windows))]
        Self {}
    }
}

#[cfg(windows)]
impl Drop for ScreenOn {
    fn drop(&mut self) {
        if let Some(Err(e)) = self.request.as_ref().map(DisplayRequest::RequestRelease) {
            tracing::warn!("screen: request not released: {e}");
        }
    }
}
