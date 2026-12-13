//! Screenshots: grabs one frame of a screen or window with Windows Graphics
//! Capture and saves it as a PNG.
//!
//! Area screenshots freeze the whole screen first, then show a borderless
//! overlay window (label `snip`, see `src/Snip.tsx`) over that screen where
//! the user drags out the area to keep. Picking an area to record
//! (`select_area`) uses the same overlay and returns the area instead.

use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::encoder::{ImageEncoder, ImageEncoderPixelFormat, ImageFormat};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::window::Window;

use crate::recorder::{capture_settings, ensure_com, parse_handle, unique_path, SourceSel};
use crate::snip::{self, Rect};

type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// How long to wait for a usable frame (a minimised window never sends one).
const TIMEOUT: Duration = Duration::from_secs(5);
/// How long the selection overlay may take to load before we give up.
const OVERLAY_TIMEOUT: Duration = Duration::from_secs(15);
/// Window label of the selection overlay.
const SNIP_LABEL: &str = "snip";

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

/// The area screenshot in progress. `Some` while one runs.
struct Snip {
    /// Frozen screen as a BMP, until the overlay fetches it.
    preview: Option<Vec<u8>>,
    /// Where the overlay window goes.
    bounds: Option<Bounds>,
    /// Receives the selection (`None` = cancelled).
    done: Option<mpsc::Sender<Option<Rect>>>,
    /// The overlay has loaded the picture and is showing.
    ready: bool,
}

static SNIP: Mutex<Option<Snip>> = Mutex::new(None);

/// Holds the "one area screenshot at a time" slot; frees it when dropped.
struct SnipSlot;

impl SnipSlot {
    fn claim() -> Result<Self, String> {
        let mut snip = SNIP.lock();
        if snip.is_some() {
            return Err("An area is already being selected.".into());
        }
        *snip = Some(Snip { preview: None, bounds: None, done: None, ready: false });
        Ok(Self)
    }
}

impl Drop for SnipSlot {
    fn drop(&mut self) {
        *SNIP.lock() = None;
    }
}

/// Reports the selection to the waiting command (once).
fn finish(rect: Option<Rect>) {
    if let Some(done) = SNIP.lock().as_mut().and_then(|s| s.done.take()) {
        let _ = done.send(rect);
    }
}

/// The monitor to freeze: the chosen screen, the screen the chosen window or
/// area is on, or the primary screen.
fn monitor_for(source: Option<&SourceSel>) -> Result<Monitor, String> {
    match source {
        Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => {
            Ok(Monitor::from_raw_hmonitor(parse_handle(id)? as *mut _))
        }
        Some(SourceSel::Window { id }) => {
            let w = Window::from_raw_hwnd(parse_handle(id)? as *mut _);
            w.monitor().map_or_else(primary_monitor, Ok)
        }
        None => primary_monitor(),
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

/// A frozen screen: one frame of the whole monitor, the monitor's id and
/// bounds, and a BMP preview for the overlay.
struct Frozen {
    image: Image,
    monitor: String,
    bounds: Bounds,
    preview: Vec<u8>,
}

fn freeze(source: Option<SourceSel>, cursor: bool) -> Result<Frozen, String> {
    check_supported()?;
    let monitor = monitor_for(source.as_ref())?;
    let bounds = monitor_bounds(&monitor)?;
    let id = (monitor.as_raw_hmonitor() as usize).to_string();
    let image = grab(Some(&SourceSel::Monitor { id: id.clone() }), cursor)?;
    let preview = snip::bmp_from_bgra(&image.bgra, image.width, image.height);
    Ok(Frozen { image, monitor: id, bounds, preview })
}

/// Moves the overlay over the monitor, in physical pixels. Position first
/// (that may rescale it for the monitor's DPI), then size, then position again.
fn place(win: &WebviewWindow, b: Bounds) {
    let pos = PhysicalPosition::new(b.x, b.y);
    let _ = win.set_position(pos);
    let _ = win.set_size(PhysicalSize::new(b.width, b.height));
    let _ = win.set_position(pos);
}

/// Keeps the overlay out of screen captures (a recording may be running).
fn exclude_from_capture(win: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};
    if let Ok(hwnd) = win.hwnd() {
        let _ = unsafe { SetWindowDisplayAffinity(HWND(hwnd.0 as _), WDA_EXCLUDEFROMCAPTURE) };
    }
}

/// Creates the (hidden) overlay window; it shows itself through `snip_ready`
/// once the frozen picture is on screen.
fn open_overlay(app: &AppHandle, bounds: Bounds) -> Result<WebviewWindow, String> {
    if let Some(old) = app.get_webview_window(SNIP_LABEL) {
        let _ = old.destroy();
    }
    let win = WebviewWindowBuilder::new(app, SNIP_LABEL, WebviewUrl::App("index.html".into()))
        .title("Rekko: select an area")
        .visible(false)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(true)
        .build()
        .map_err(|e| format!("Couldn't open the selection overlay: {e}"))?;
    win.on_window_event(|event| {
        if matches!(event, WindowEvent::Destroyed) {
            finish(None);
        }
    });
    exclude_from_capture(&win);
    place(&win, bounds);
    Ok(win)
}

/// Waits for the selection. Gives up if the overlay never shows.
fn wait_for_selection(rx: mpsc::Receiver<Option<Rect>>) -> Result<Option<Rect>, String> {
    let started = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(rect) => return Ok(rect),
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let ready = SNIP.lock().as_ref().is_some_and(|s| s.ready);
                if !ready && started.elapsed() > OVERLAY_TIMEOUT {
                    return Err("The selection overlay didn't open. Please try again.".into());
                }
            }
        }
    }
}

/// Freezes the screen of `source` and lets the user drag out an area on it.
/// Returns the frozen screen and the selection in its pixels, or `None` when
/// the user cancels.
async fn pick_area(app: &AppHandle, source: Option<SourceSel>, cursor: bool) -> Result<Option<(Frozen, Rect)>, String> {
    let _slot = SnipSlot::claim()?;
    let mut frozen =
        tauri::async_runtime::spawn_blocking(move || freeze(source, cursor)).await.map_err(|e| e.to_string())??;

    let (tx, rx) = mpsc::channel();
    if let Some(s) = SNIP.lock().as_mut() {
        s.preview = Some(std::mem::take(&mut frozen.preview));
        s.bounds = Some(frozen.bounds);
        s.done = Some(tx);
    }
    let win = open_overlay(app, frozen.bounds)?;
    let selection =
        tauri::async_runtime::spawn_blocking(move || wait_for_selection(rx)).await.map_err(|e| e.to_string());
    let _ = win.destroy();
    Ok(selection??.map(|rect| (frozen, rect)))
}

/// Freezes a screen, lets the user drag out an area and saves it as a PNG
/// in `dir`. `None` when the user cancels.
#[tauri::command]
pub async fn take_screenshot_area(
    app: AppHandle,
    source: Option<SourceSel>,
    cursor: bool,
    dir: String,
) -> Result<Option<Shot>, String> {
    let Some((Frozen { image, .. }, rect)) = pick_area(&app, source, cursor).await? else {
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

/// Freezes the screen of `source` (the chosen screen, the screen of the
/// chosen window or area, or the primary screen) and lets the user drag out
/// an area to record. Nothing is saved. `None` when the user cancels.
#[tauri::command]
pub async fn select_area(app: AppHandle, source: Option<SourceSel>) -> Result<Option<AreaPick>, String> {
    let Some((frozen, rect)) = pick_area(&app, source, false).await? else {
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

fn check_overlay(win: &WebviewWindow) -> Result<(), String> {
    if win.label() == SNIP_LABEL {
        Ok(())
    } else {
        Err("Not available in this window.".into())
    }
}

/// The frozen screen as a BMP (raw bytes), for the overlay. Can be fetched once.
#[tauri::command]
pub fn snip_image(window: WebviewWindow) -> Result<tauri::ipc::Response, String> {
    check_overlay(&window)?;
    let bytes = SNIP.lock().as_mut().and_then(|s| s.preview.take()).ok_or("No screenshot in progress.")?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// The overlay shows the frozen picture: put it over the screen and focus it.
#[tauri::command]
pub fn snip_ready(window: WebviewWindow) -> Result<(), String> {
    check_overlay(&window)?;
    let bounds = {
        let mut snip = SNIP.lock();
        let s = snip.as_mut().ok_or("No screenshot in progress.")?;
        s.ready = true;
        s.bounds
    };
    if let Some(b) = bounds {
        place(&window, b);
    }
    window.show().map_err(|e| e.to_string())?;
    let _ = window.set_focus();
    Ok(())
}

/// The user's choice: an area in physical pixels of the frozen picture, or
/// `None` to cancel.
#[tauri::command]
pub fn snip_done(window: WebviewWindow, rect: Option<Rect>) -> Result<(), String> {
    check_overlay(&window)?;
    finish(rect);
    Ok(())
}
