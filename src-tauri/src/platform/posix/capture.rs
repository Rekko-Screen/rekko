//! Where the screen pictures of a recording come from on Linux and macOS:
//! asked for one by one at the frame rate (`Poll`: X11 screens, and windows
//! everywhere), or pushed by the system (`Stream`: ScreenCaptureKit,
//! PipeWire), where only the newest picture counts.

use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use super::{FrameSource, Picture};

#[cfg_attr(target_os = "macos", allow(dead_code))] // macOS streams every screen
pub enum Target {
    Monitor(xcap::Monitor),
    Window(xcap::Window),
}

/// Asks for a picture at the frame rate.
pub struct Poll {
    target: Target,
    interval: Duration,
    next: Instant,
}

impl Poll {
    pub fn new(target: Target, fps: u32) -> Poll {
        Poll { target, interval: Duration::from_micros(1_000_000 / fps.max(1) as u64), next: Instant::now() }
    }
}

impl FrameSource for Poll {
    fn next(&mut self, timeout: Duration) -> Result<Option<Picture>, String> {
        let now = Instant::now();
        if self.next > now {
            std::thread::sleep((self.next - now).min(timeout));
            if Instant::now() < self.next {
                return Ok(None);
            }
        }
        self.next = (self.next + self.interval).max(Instant::now());
        let image = match &self.target {
            Target::Monitor(m) => m.capture_image(),
            Target::Window(w) => w.capture_image(),
        };
        match image {
            Ok(img) => Ok(Some(Picture { width: img.width(), height: img.height(), rgba: img.into_raw() })),
            Err(e) => match self.target {
                Target::Window(_) => Err(format!("The recorded window can't be captured any more ({e}).")),
                Target::Monitor(_) => {
                    log::warn!("screen picture skipped: {e}");
                    Ok(None)
                }
            },
        }
    }
}

/// How a stream hands over its next frame.
pub type Receive = Box<dyn FnMut(Duration) -> Result<xcap::Frame, RecvTimeoutError> + Send>;
pub type TryReceive = Box<dyn FnMut() -> Option<xcap::Frame> + Send>;

/// Pictures pushed by the system.
pub struct Stream {
    /// Kept so the system goes on sending (stopped when dropped).
    recorder: Recorder,
    recv: Receive,
    try_recv: TryReceive,
}

impl Stream {
    pub fn new(recorder: xcap::VideoRecorder, recv: Receive, try_recv: TryReceive) -> Result<Stream, String> {
        recorder.start().map_err(|e| e.to_string())?;
        Ok(Stream { recorder: Recorder(recorder), recv, try_recv })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.recorder.0.stop();
    }
}

/// The system's stream, moved to the capture thread with the rest. On macOS
/// it holds an `SCStream`, which ScreenCaptureKit lets any thread start and
/// stop (Swift marks it `Sendable`); objc2 can't know that, so it is said
/// here. It is only started (above) and stopped (on drop), never shared.
struct Recorder(xcap::VideoRecorder);

// SAFETY: see `Recorder`. Linux's recorder is `Send` by itself.
#[cfg(target_os = "macos")]
unsafe impl Send for Recorder {}

impl FrameSource for Stream {
    fn next(&mut self, timeout: Duration) -> Result<Option<Picture>, String> {
        let mut frame = match (self.recv)(timeout) {
            Ok(f) => f,
            Err(RecvTimeoutError::Timeout) => return Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                return Err("The screen capture stopped (the system or its permission ended it).".into())
            }
        };
        while let Some(f) = (self.try_recv)() {
            frame = f;
        }
        if frame.raw.is_empty() {
            return Ok(None);
        }
        Ok(Some(Picture { width: frame.width, height: frame.height, rgba: frame.raw }))
    }
}
