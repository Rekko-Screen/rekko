//! Screen pictures on Linux: X11 is asked for a picture at the frame rate;
//! Wayland shares the screen through the desktop portal (the system asks
//! which screen to share) and PipeWire pushes the pictures.

use crate::platform::posix::capture::{Poll, Stream, Target};
use crate::platform::posix::FrameSource;

/// The pictures of screen `m`. `cursor`: X11 pictures never hold the
/// pointer (Rekko draws it); Wayland's are as the portal sends them.
pub fn monitor_source(m: xcap::Monitor, fps: u32, _cursor: bool) -> Result<Box<dyn FrameSource>, String> {
    if super::is_wayland() {
        let (rec, rx) = m.video_recorder().map_err(|e| e.to_string())?;
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        let rx2 = rx.clone();
        let stream = Stream::new(
            rec,
            Box::new(move |t| rx.lock().map_err(|_| std::sync::mpsc::RecvTimeoutError::Disconnected)?.recv_timeout(t)),
            Box::new(move || rx2.lock().ok()?.try_recv().ok()),
        )?;
        return Ok(Box::new(stream));
    }
    Ok(Box::new(Poll::new(Target::Monitor(m), fps)))
}

/// Pictures leave the pointer out (X11): Rekko draws it in.
pub const DRAWS_POINTER: bool = true;
