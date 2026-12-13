//! Quick screenshots: grabs one frame of a screen or window with Windows
//! Graphics Capture and saves it as a PNG.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::ImageFormat;
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::window::Window;

use crate::recorder::{capture_settings, ensure_com, parse_handle, unique_path, SourceSel};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// How long to wait for a usable frame (a minimised window never sends one).
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Serialize, Clone, Debug)]
pub struct Shot {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

type Outcome = Result<(u32, u32), String>;

struct Grabber {
    path: PathBuf,
    done: Option<mpsc::SyncSender<Outcome>>,
}

impl GraphicsCaptureApiHandler for Grabber {
    type Flags = (PathBuf, mpsc::SyncSender<Outcome>);
    type Error = BoxError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let (path, done) = ctx.flags;
        Ok(Self { path, done: Some(done) })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let Some(done) = self.done.as_ref() else { return Ok(()) };
        let (w, h) = (frame.width(), frame.height());
        if w < 2 || h < 2 {
            return Ok(()); // minimised window etc.: wait for a real frame
        }
        let outcome = frame.save_as_image(&self.path, ImageFormat::Png).map(|()| (w, h)).map_err(|e| e.to_string());
        let _ = done.send(outcome);
        self.done = None;
        control.stop();
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        if let Some(done) = self.done.take() {
            let _ = done.send(Err("The window was closed.".into()));
        }
        Ok(())
    }
}

/// Saves a PNG of `source` in `dir` and returns where it went.
pub fn take(source: SourceSel, cursor: bool, dir: &str) -> Result<Shot, String> {
    ensure_com();
    if !GraphicsCaptureApi::is_supported().unwrap_or(false) {
        return Err("Screenshots need Windows 10 version 1903 or newer. Please update Windows.".into());
    }
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create the folder {}: {e}", dir.display()))?;
    let path = unique_path(dir, "png");

    let (tx, rx) = mpsc::sync_channel(1);
    let flags = (path.clone(), tx);
    let control = match &source {
        SourceSel::Monitor { id } => {
            let m = Monitor::from_raw_hmonitor(parse_handle(id)? as *mut _);
            Grabber::start_free_threaded(capture_settings(m, cursor, None, flags))
        }
        SourceSel::Window { id } => {
            let w = Window::from_raw_hwnd(parse_handle(id)? as *mut _);
            if !w.is_valid() {
                return Err("That window is gone. Pick it again from the list.".into());
            }
            Grabber::start_free_threaded(capture_settings(w, cursor, None, flags))
        }
    }
    .map_err(|e| format!("Couldn't take the screenshot: {e}"))?;

    let outcome = rx.recv_timeout(TIMEOUT);
    let _ = control.stop();
    let (width, height) = match outcome {
        Ok(Ok(size)) => size,
        Ok(Err(e)) => {
            let _ = std::fs::remove_file(&path);
            return Err(format!("Couldn't save the screenshot: {e}"));
        }
        Err(_) => {
            let _ = std::fs::remove_file(&path);
            return Err("Nothing to capture. If you picked a window, make sure it isn't minimised.".into());
        }
    };
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    log::info!("screenshot saved: {} ({width}x{height}, {size_bytes} bytes)", path.display());
    Ok(Shot { path: path.to_string_lossy().into_owned(), width, height, size_bytes })
}
