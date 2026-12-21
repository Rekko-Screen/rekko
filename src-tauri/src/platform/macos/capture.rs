//! Screen pictures on macOS: ScreenCaptureKit pushes them at the frame rate,
//! with the pointer drawn in or left out, and without Rekko's own windows
//! when "Hide Rekko in recordings" is on. macOS asks once for the Screen
//! Recording permission.

use crate::platform::posix::capture::Stream;
use crate::platform::posix::FrameSource;

pub fn monitor_source(m: xcap::Monitor, fps: u32, cursor: bool) -> Result<Box<dyn FrameSource>, String> {
    let opts = xcap::VideoRecorderOptions::default()
        .fps(fps)
        .captures_cursor(cursor)
        .excludes_own_windows(super::hide_own())
        .channel_capacity(2);
    let (rec, rx) = m.video_recorder_with_options(opts).map_err(|e| e.to_string())?;
    let rx = std::sync::Arc::new(rx);
    let rx2 = rx.clone();
    let stream = Stream::new(rec, Box::new(move |t| rx.recv_timeout(t)), Box::new(move || rx2.try_recv().ok()))?;
    Ok(Box::new(stream))
}

/// ScreenCaptureKit draws the pointer itself.
pub const DRAWS_POINTER: bool = false;
