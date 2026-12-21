//! Screenshots: grabs one frame of a screen or window with Windows Graphics
//! Capture and saves it as a PNG.
//!
//! Area screenshots freeze every screen first, then dim them and let the user
//! drag out the area to keep (`snip_overlay.rs`). Picking an area to record
//! (`select_area`) uses the same overlay and returns the area instead.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde::Serialize;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{ImageEncoder, ImageEncoderPixelFormat, ImageFormat};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::window::Window;

use crate::recorder::{capture_settings, ensure_com, parse_handle, unique_path, SourceSel};
use crate::snip::{self, Rect};
use crate::snip_overlay::{self, ScreenPicture};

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

/// A captured frame: tightly packed BGRA rows.
struct Image {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

type Outcome = Result<Image, String>;

struct Grabber {
    done: Option<mpsc::SyncSender<Outcome>>,
}

impl GraphicsCaptureApiHandler for Grabber {
    type Flags = mpsc::SyncSender<Outcome>;
    type Error = BoxError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Self { done: Some(ctx.flags) })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        let Some(done) = self.done.as_ref() else { return Ok(()) };
        let (width, height) = (frame.width(), frame.height());
        if width < 2 || height < 2 {
            return Ok(()); // minimised window etc.: wait for a real frame
        }
        let outcome = frame.buffer().map_err(|e| e.to_string()).map(|buffer| {
            let mut scratch = Vec::new();
            let bgra = buffer.as_nopadding_buffer(&mut scratch).to_vec();
            Image { width, height, bgra }
        });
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

fn check_supported() -> Result<(), String> {
    ensure_com();
    if GraphicsCaptureApi::is_supported().unwrap_or(false) {
        Ok(())
    } else {
        Err("Screenshots need Windows 10 version 1903 or newer. Please update Windows.".into())
    }
}

pub(crate) fn primary_monitor() -> Result<Monitor, String> {
    Monitor::primary().map_err(|e| format!("Couldn't find the main screen: {e}"))
}

/// Grabs one frame of `source` (`None` = the primary screen; an area = its
/// whole screen).
fn grab(source: Option<&SourceSel>, cursor: bool) -> Result<Image, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let control = match source {
        None => Grabber::start_free_threaded(capture_settings(primary_monitor()?, cursor, None, tx)),
        Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => {
            let m = Monitor::from_raw_hmonitor(parse_handle(id)? as *mut _);
            Grabber::start_free_threaded(capture_settings(m, cursor, None, tx))
        }
        Some(SourceSel::Window { id }) => {
            let w = Window::from_raw_hwnd(parse_handle(id)? as *mut _);
            if !w.is_valid() {
                return Err("That window is gone. Pick it again from the list.".into());
            }
            Grabber::start_free_threaded(capture_settings(w, cursor, None, tx))
        }
    }
    .map_err(|e| format!("Couldn't take the screenshot: {e}"))?;

    let outcome = rx.recv_timeout(TIMEOUT);
    let _ = control.stop();
    match outcome {
        Ok(Ok(image)) => Ok(image),
        Ok(Err(e)) => Err(format!("Couldn't take the screenshot: {e}")),
        Err(_) => Err("Nothing to capture. If you picked a window, make sure it isn't minimised.".into()),
    }
}

/// Encodes BGRA pixels as a PNG in `dir`.
fn save_png(bgra: &[u8], width: u32, height: u32, dir: &str) -> Result<Shot, String> {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create the folder {}: {e}", dir.display()))?;
    let png = ImageEncoder::new(ImageFormat::Png, ImageEncoderPixelFormat::Bgra8)
        .and_then(|enc| enc.encode(bgra, width, height))
        .map_err(|e| format!("Couldn't save the screenshot: {e}"))?;
    let path = unique_path(dir, "png");
    std::fs::write(&path, &png).map_err(|e| format!("Couldn't save the screenshot: {e}"))?;
    let size_bytes = png.len() as u64;
    log::info!("screenshot saved: {} ({width}x{height}, {size_bytes} bytes)", path.display());
    // Ready to paste: the picture, the file, or its path in a text box.
    if let Err(e) = crate::clipboard::copy_screenshot(&path.to_string_lossy(), bgra, width, height, &png) {
        log::warn!("screenshot not copied: {e}");
    }
    Ok(Shot { path: path.to_string_lossy().into_owned(), width, height, size_bytes })
}

/// Saves a PNG of `source` (`None` = the primary screen) in `dir`.
pub fn take(source: Option<SourceSel>, cursor: bool, dir: &str) -> Result<Shot, String> {
    check_supported()?;
    let image = grab(source.as_ref(), cursor)?;
    save_png(&image.bgra, image.width, image.height, dir)
}

// ---------------------------------------------------------------------------
// Area screenshots
// ---------------------------------------------------------------------------

/// Physical bounds of a monitor on the virtual desktop.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Set while an area is being selected (one at a time).
static PICKING: AtomicBool = AtomicBool::new(false);

/// Holds the "one area selection at a time" slot; frees it when dropped.
struct PickSlot;

impl PickSlot {
    fn claim() -> Result<Self, String> {
        if PICKING.swap(true, Ordering::SeqCst) {
            return Err("An area is already being selected.".into());
        }
        Ok(Self)
    }
}

impl Drop for PickSlot {
    fn drop(&mut self) {
        PICKING.store(false, Ordering::SeqCst);
    }
}

pub(crate) fn monitor_bounds(m: &Monitor) -> Result<Bounds, String> {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let ok = unsafe { GetMonitorInfoW(HMONITOR(m.as_raw_hmonitor()), &mut info) }.as_bool();
    if !ok {
        return Err("That screen is no longer connected. Pick it again from the list.".into());
    }
    let r = info.rcMonitor;
    Ok(Bounds {
        x: r.left,
        y: r.top,
        width: (r.right - r.left).max(1) as u32,
        height: (r.bottom - r.top).max(1) as u32,
    })
}

/// A frozen screen: one frame of the whole monitor, its id and bounds.
struct Frozen {
    image: Image,
    monitor: String,
    bounds: Bounds,
}

/// Takes a picture of every screen, side by side in time.
fn freeze_all(cursor: bool) -> Result<Vec<Frozen>, String> {
    check_supported()?;
    let mut ids: Vec<usize> = Monitor::enumerate()
        .map_err(|e| format!("Couldn't list the screens: {e}"))?
        .iter()
        .map(|m| m.as_raw_hmonitor() as usize)
        .collect();
    if ids.is_empty() {
        ids.push(primary_monitor()?.as_raw_hmonitor() as usize);
    }
    let results: Vec<Result<Frozen, String>> = std::thread::scope(|scope| {
        let jobs: Vec<_> = ids
            .iter()
            .map(|&raw| {
                scope.spawn(move || {
                    ensure_com();
                    let bounds = monitor_bounds(&Monitor::from_raw_hmonitor(raw as *mut _))?;
                    let monitor = raw.to_string();
                    let image = grab(Some(&SourceSel::Monitor { id: monitor.clone() }), cursor)?;
                    Ok(Frozen { image, monitor, bounds })
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap_or_else(|_| Err("A screen couldn't be captured.".into()))).collect()
    });
    let mut frozen = Vec::new();
    let mut first_error = None;
    for r in results {
        match r {
            Ok(f) => frozen.push(f),
            Err(e) => {
                log::warn!("area selection: a screen couldn't be captured: {e}");
                first_error.get_or_insert(e);
            }
        }
    }
    if frozen.is_empty() {
        return Err(first_error.unwrap_or_else(|| "No screen to capture.".into()));
    }
    Ok(frozen)
}

/// Freezes every screen and lets the user drag out an area on one of them.
/// Returns that screen and the selection in its pixels, or `None` when the
/// user cancels.
async fn pick_area(cursor: bool) -> Result<Option<(Frozen, Rect)>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _slot = PickSlot::claim()?;
        let mut frozen = freeze_all(cursor)?;
        let picked = {
            let screens: Vec<ScreenPicture> = frozen
                .iter()
                .map(|f| ScreenPicture {
                    bounds: f.bounds,
                    width: f.image.width,
                    height: f.image.height,
                    bgra: &f.image.bgra,
                })
                .collect();
            snip_overlay::select(&screens)?
        };
        Ok(picked.map(|(i, rect)| (frozen.swap_remove(i), rect)))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Freezes the screens, lets the user drag out an area and saves it as a PNG
/// in `dir`. `None` when the user cancels.
#[tauri::command]
pub async fn take_screenshot_area(cursor: bool, dir: String) -> Result<Option<Shot>, String> {
    let Some((Frozen { image, .. }, rect)) = pick_area(cursor).await? else {
        log::info!("area screenshot cancelled");
        return Ok(None);
    };

    tauri::async_runtime::spawn_blocking(move || {
        ensure_com();
        let area = snip::clamp(rect, image.width, image.height).ok_or("The selected area is empty.")?;
        let pixels = snip::crop_bgra(&image.bgra, image.width, area);
        save_png(&pixels, area.2, area.3, &dir).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Smallest area that can be recorded, in pixels per side.
const MIN_RECORD_AREA: u32 = 64;

/// An area picked for recording: physical pixels relative to the screen
/// `monitor` (sent back as an area source, see `SourceSel::Area`).
#[derive(Serialize, Clone, Debug)]
pub struct AreaPick {
    pub monitor: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Dims every screen and lets the user drag out an area to record on one of
/// them. Nothing is saved. `None` when the user cancels.
#[tauri::command]
pub async fn select_area() -> Result<Option<AreaPick>, String> {
    let Some((frozen, rect)) = pick_area(false).await? else {
        log::info!("area selection cancelled");
        return Ok(None);
    };
    let (w, h) = (frozen.image.width, frozen.image.height);
    let (x, y, width, height) = snip::clamp(rect, w, h).ok_or("The selected area is empty.")?;
    // Video sizes are even.
    let (width, height) = (width & !1, height & !1);
    if width < MIN_RECORD_AREA || height < MIN_RECORD_AREA {
        return Err(format!(
            "The selected area is too small to record. Select at least {MIN_RECORD_AREA} × {MIN_RECORD_AREA} pixels."
        ));
    }
    log::info!("area selected: {width}x{height} at {x},{y} of a {w}x{h} screen");
    Ok(Some(AreaPick { monitor: frozen.monitor, x, y, width, height }))
}
