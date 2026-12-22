//! The on-screen camera bubble on Linux and macOS: the round live camera
//! picture, shown as soon as the camera is switched on, before and during a
//! recording, where the recorder draws its bubble into the video (same place,
//! same size, from `overlay::placement_at`).
//!
//! It is a small borderless, always-on-top Tauri window (the `bubble` view)
//! that loads the newest picture about 30 times a second, as a PNG from
//! Rekko's own address `rekko-bubble://` ([`protocol`]; the window's
//! commands can't carry pictures fast on Linux). The user can drag it inside what is being
//! recorded (`camera_bubble_drag`); the new spot goes to the recorder at once
//! (`overlay::set_spot`) and to the UI (`camera-bubble-moved`) to be saved.
//!
//! On macOS the window is left out of screen pictures, so a recording shows
//! the recorder's bubble only. X11 can't leave a window out: the recorder's
//! bubble is drawn over it, at the same spot. Wayland doesn't let a program
//! place its windows, so there the bubble is only in the video.
//!
//! The bubble holds the shared camera (`camera::shared`), the same one the
//! recorder takes, so the camera is opened once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Deserialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::bubble_image::{Renderer, Source};
use crate::camera::{self, Camera};
use crate::overlay::{self, Spot};
use crate::platform::os;
use crate::recorder::{CameraOptions, SourceSel};

const LABEL: &str = "camera-bubble";
/// How often the bubble picture is made (about 30 a second).
const FRAME: Duration = Duration::from_millis(33);
/// How often the bubble checks where it should be (the screen or window may move).
const PLACE_EVERY: Duration = Duration::from_millis(500);
/// How often a failed camera is looked for again (the recorder may reopen it).
const RETRY_EVERY: Duration = Duration::from_secs(1);
/// Largest picture sent to the window, in pixels across (it is scaled up on
/// very sharp screens; this keeps the window's work small).
const MAX_SIDE: usize = 360;

/// What the UI asks for: the camera and bubble settings plus what is being
/// recorded (the bubble goes in that screen's or window's corner).
#[derive(Deserialize, Clone, Debug)]
pub struct BubbleOptions {
    #[serde(flatten)]
    pub camera: CameraOptions,
    #[serde(default)]
    pub source: Option<SourceSel>,
}

#[derive(Clone, Debug)]
struct Layout {
    camera: CameraOptions,
    source: Option<SourceSel>,
}

/// A rectangle on the desktop, in the window system's units (points on
/// macOS, pixels on X11), as xcap and the windows use them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Where the bubble is: what it sits on, its top-left and its diameter.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    room: Bounds,
    x: f64,
    y: f64,
    d: f64,
}

struct Running {
    device: Option<String>,
    layout: Arc<Mutex<Layout>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    fn alive(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

static BUBBLE: Mutex<Option<Running>> = Mutex::new(None);
static APP: OnceLock<AppHandle> = OnceLock::new();
/// The user is dragging the bubble: the UI's (older) spot must not undo it.
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// One `set` at a time (opening a camera can take a few seconds).
static SERIAL: Mutex<()> = Mutex::new(());

/// The newest bubble picture for the window: a PNG, `side × side`.
struct Frame {
    side: usize,
    png: Arc<Vec<u8>>,
}
static FRAME_NOW: Mutex<Option<Frame>> = Mutex::new(None);
/// Where the bubble is now, and the grab point of a drag under way.
static PLACE: Mutex<Option<Place>> = Mutex::new(None);
static GRAB: Mutex<Option<(f64, f64)>> = Mutex::new(None);

/// Lets the bubble open its window and tell the UI where the user dragged it.
pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

/// Shows the bubble with `options`, or hides it (`None`).
#[tauri::command]
pub async fn set_camera_bubble(options: Option<BubbleOptions>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || set(options)).await.map_err(|e| e.to_string())?
}

fn set(options: Option<BubbleOptions>) -> Result<(), String> {
    let _serial = SERIAL.lock();
    let Some(options) = options else {
        let old = BUBBLE.lock().take();
        if old.is_some() {
            log::info!("camera bubble hidden");
        }
        drop(old);
        return Ok(());
    };
    if !DRAGGING.load(Ordering::SeqCst) {
        overlay::set_spot(options.camera.position);
    }
    let layout = Layout { camera: options.camera.clone(), source: options.source };
    {
        let slot = BUBBLE.lock();
        if let Some(r) = slot.as_ref().filter(|r| r.alive() && r.device == options.camera.device) {
            *r.layout.lock() = layout;
            return Ok(());
        }
    }
    // A different camera (or none running): close the old bubble first so
    // its camera is released before the new one opens.
    let old = BUBBLE.lock().take();
    drop(old);

    let device = options.camera.device.clone();
    let cam = camera::shared(device.clone())?;
    let layout = Arc::new(Mutex::new(layout));
    let stop = Arc::new(AtomicBool::new(false));
    let thread = std::thread::Builder::new()
        .name("rekko-camera-bubble".into())
        .spawn({
            let (layout, stop, device) = (layout.clone(), stop.clone(), device.clone());
            move || run(cam, device, layout, stop)
        })
        .map_err(|e| format!("Couldn't show the camera: {e}"))?;
    log::info!("camera bubble shown");
    *BUBBLE.lock() = Some(Running { device, layout, stop, thread: Some(thread) });
    Ok(())
}

/// Hides the bubble and releases the camera when the app quits.
pub fn shutdown() {
    let old = BUBBLE.lock().take();
    drop(old);
}

/// The window can be placed where the recorder draws the bubble (not on
/// Wayland, where the system places windows).
fn can_place() -> bool {
    !os::is_wayland()
}

// ---------------------------------------------------------------------------
// Where it goes
// ---------------------------------------------------------------------------

fn monitor_bounds(m: &xcap::Monitor) -> Option<Bounds> {
    Some(Bounds { x: m.x().ok()? as f64, y: m.y().ok()? as f64, w: m.width().ok()? as f64, h: m.height().ok()? as f64 })
}

fn monitor(id: Option<&str>) -> Option<xcap::Monitor> {
    let all = xcap::Monitor::all().ok()?;
    match id {
        Some(id) => all.into_iter().find(|m| m.id().ok().map(|i| i.to_string()).as_deref() == Some(id)),
        None => {
            let primary = all.iter().position(|m| m.is_primary().unwrap_or(false)).unwrap_or(0);
            all.into_iter().nth(primary)
        }
    }
}

/// The rectangle being recorded: the chosen screen, window or area, or the
/// main screen. `None` when there is nothing visible to sit on.
fn target(source: Option<&SourceSel>) -> Option<Bounds> {
    match source {
        Some(SourceSel::Monitor { id }) => monitor_bounds(&monitor(Some(id))?),
        Some(SourceSel::Area { monitor: id, x, y, width, height }) => {
            let m = monitor(Some(id))?;
            let b = monitor_bounds(&m)?;
            // Areas are picked in pixels; macOS places windows in points.
            let s = if cfg!(target_os = "macos") { m.scale_factor().unwrap_or(1.0).max(0.5) as f64 } else { 1.0 };
            Some(Bounds { x: b.x + *x as f64 / s, y: b.y + *y as f64 / s, w: *width as f64 / s, h: *height as f64 / s })
        }
        Some(SourceSel::Window { id }) => {
            let w = xcap::Window::all()
                .ok()?
                .into_iter()
                .find(|w| w.id().ok().map(|i| i.to_string()).as_deref() == Some(id.as_str()))?;
            if w.is_minimized().unwrap_or(false) {
                return None;
            }
            let b = Bounds { x: w.x().ok()? as f64, y: w.y().ok()? as f64, w: w.width().ok()? as f64, h: w.height().ok()? as f64 };
            (b.w > 0.0 && b.h > 0.0).then_some(b)
        }
        None => monitor_bounds(&monitor(None)?),
    }
}

/// Where the bubble goes for `layout`: in its corner, or where the user dragged it.
fn place(layout: &Layout) -> Option<Place> {
    let room = target(layout.source.as_ref())?;
    let (corner, size) = layout.camera.bubble();
    let p = overlay::placement_at(room.w as usize, room.h as usize, corner, size, overlay::spot())?;
    Some(Place { room, x: room.x + p.x as f64, y: room.y + p.y as f64, d: p.d as f64 })
}

/// Moves and sizes the window to `p`.
fn put(win: &tauri::WebviewWindow, p: &Place) {
    if cfg!(target_os = "macos") {
        let _ = win.set_size(tauri::LogicalSize::new(p.d, p.d));
        let _ = win.set_position(tauri::LogicalPosition::new(p.x, p.y));
    } else {
        let _ = win.set_size(tauri::PhysicalSize::new(p.d.round() as u32, p.d.round() as u32));
        let _ = win.set_position(tauri::PhysicalPosition::new(p.x.round() as i32, p.y.round() as i32));
    }
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

fn open_window(app: &AppHandle) -> Option<tauri::WebviewWindow> {
    if let Some(w) = app.get_webview_window(LABEL) {
        return Some(w);
    }
    let b = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("index.html?view=bubble".into()))
        .initialization_script("window.__REKKO_VIEW = 'bubble';")
        .title("Rekko camera")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        // A window that can't be resized keeps GTK's own size (200 × 200
        // at least); with no frame, nobody can resize it anyway.
        .resizable(true)
        .min_inner_size(16.0, 16.0)
        .focused(false)
        .visible(false)
        // macOS: left out of screen pictures (the recorder draws its own bubble).
        .content_protected(true)
        .inner_size(160.0, 160.0);
    b.build().map_err(|e| log::warn!("camera bubble window: {e}")).ok()
}

/// Straight RGBA from the renderer's premultiplied BGRA.
fn to_rgba(bgra: &[u8], out: &mut Vec<u8>) {
    out.resize(bgra.len(), 0);
    for (o, i) in out.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
        let a = i[3] as u32;
        let un = |c: u8| (c as u32 * 255 + a / 2).checked_div(a).unwrap_or(0).min(255) as u8;
        o[0] = un(i[2]);
        o[1] = un(i[1]);
        o[2] = un(i[0]);
        o[3] = a as u8;
    }
}

fn run(mut cam: Arc<Camera>, device: Option<String>, layout: Arc<Mutex<Layout>>, stop: Arc<AtomicBool>) {
    let Some(app) = APP.get().cloned() else { return };
    let win = if can_place() { open_window(&app) } else { None };
    if win.is_none() && can_place() {
        log::warn!("camera bubble: no window; the camera is still recorded");
    }
    let mut renderer = Renderer::default();
    let mut bgra = Vec::new();
    let mut rgba = Vec::new();
    let mut shown = false;
    let mut last_seq = 0u64;
    let mut placed: Option<Place> = None;
    let mut placed_at = Instant::now() - PLACE_EVERY;
    let mut retried_at = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        let start = Instant::now();
        let dragging = GRAB.lock().is_some();
        if !dragging && placed_at.elapsed() >= PLACE_EVERY {
            placed_at = Instant::now();
            let current = layout.lock().clone();
            let p = place(&current);
            if p != placed {
                if let (Some(w), Some(p)) = (win.as_ref(), p.as_ref()) {
                    put(w, p);
                }
                placed = p;
                *PLACE.lock() = p;
            }
        }
        if dragging {
            placed = *PLACE.lock();
        }

        // The camera stopped (unplugged, or taken by another app): follow the
        // recorder if it reopens it, and show the placeholder meanwhile.
        if cam.error().is_some() && retried_at.elapsed() >= RETRY_EVERY {
            retried_at = Instant::now();
            if let Some(again) = camera::running(&device).filter(|c| !Arc::ptr_eq(c, &cam)) {
                cam = again;
                last_seq = 0;
            }
        }

        match (placed, win.as_ref()) {
            (Some(p), Some(w)) => {
                let picture = cam.latest();
                let pseq = picture.as_ref().map_or(0, |p| p.seq);
                let scale = w.scale_factor().unwrap_or(1.0);
                let px = if cfg!(target_os = "macos") { p.d * scale } else { p.d };
                let side = (px.round() as usize).clamp(16, MAX_SIDE);
                let size_changed = FRAME_NOW.lock().as_ref().is_none_or(|f| f.side != side);
                if pseq != last_seq || size_changed {
                    let src = picture
                        .as_deref()
                        .map(|p| Source { bgra: &p.bgra, width: p.width, height: p.height, cutout: p.cutout });
                    renderer.render(src, side, &mut bgra);
                    to_rgba(&bgra, &mut rgba);
                    if let Some(png) = encode_png(&rgba, side) {
                        *FRAME_NOW.lock() = Some(Frame { side, png: Arc::new(png) });
                    }
                    last_seq = pseq;
                }
                if !shown {
                    let _ = w.show();
                    shown = true;
                }
            }
            (None, Some(w)) if shown => {
                let _ = w.hide();
                shown = false;
            }
            _ => {}
        }
        std::thread::sleep(FRAME.saturating_sub(start.elapsed()));
    }

    end_drag();
    if let Some(w) = win {
        let _ = w.destroy();
    }
    *FRAME_NOW.lock() = None;
    *PLACE.lock() = None;
}

/// A `side × side` RGBA picture as a PNG, quickly (it is made 30 times a second).
fn encode_png(rgba: &[u8], side: usize) -> Option<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut out = Vec::with_capacity(rgba.len() / 3);
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub)
        .write_image(rgba, side as u32, side as u32, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// The newest bubble picture as a PNG, for the bubble window
/// (`rekko-bubble://localhost/frame`); an empty answer until there is one.
pub fn protocol(_request: tauri::http::Request<Vec<u8>>) -> tauri::http::Response<Vec<u8>> {
    let png = FRAME_NOW.lock().as_ref().map(|f| f.png.clone());
    let builder = tauri::http::Response::builder().header("Cache-Control", "no-store").header("Access-Control-Allow-Origin", "*");
    let r = match png {
        Some(png) => builder.header("Content-Type", "image/png").body(png.to_vec()),
        None => builder.status(404).body(Vec::new()),
    };
    r.unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

/// The user drags the bubble: `phase` "start", "move" or "end", with the
/// pointer at (`x`, `y`) on the desktop, in the window's units (CSS pixels).
#[tauri::command]
pub fn camera_bubble_drag(phase: String, x: f64, y: f64) {
    let Some(p) = *PLACE.lock() else { return };
    // The page's units are the window system's on macOS (points) and X11
    // (pixels at scale 1). With a desktop scale on X11, they are larger.
    let scale = if cfg!(target_os = "macos") {
        1.0
    } else {
        APP.get().and_then(|a| a.get_webview_window(LABEL)).and_then(|w| w.scale_factor().ok()).unwrap_or(1.0)
    };
    let (x, y) = (x * scale, y * scale);
    match phase.as_str() {
        "start" => {
            *GRAB.lock() = Some((x - p.x, y - p.y));
            DRAGGING.store(true, Ordering::SeqCst);
        }
        "move" | "end" => {
            let Some((gx, gy)) = *GRAB.lock() else { return };
            let r = p.room;
            let spot = Spot::from_pixels(r.w as usize, r.h as usize, p.d as usize, x - gx - r.x, y - gy - r.y);
            if overlay::spot() != Some(spot) {
                overlay::set_spot(Some(spot));
                // Where the recorder now draws it, so the window matches the video.
                // (as `overlay::placement_at` does it).
                let d = p.d as usize;
                let at = |share: f64, room: usize| ((share * room as f64).round() as usize).min(room) & !1;
                let (x, y) = (at(spot.x, (r.w as usize).saturating_sub(d)), at(spot.y, (r.h as usize).saturating_sub(d)));
                let moved = Place { room: r, x: r.x + x as f64, y: r.y + y as f64, d: p.d };
                *PLACE.lock() = Some(moved);
                if let Some(w) = APP.get().and_then(|a| a.get_webview_window(LABEL)) {
                    put(&w, &moved);
                }
            }
            if phase == "end" {
                end_drag();
            }
        }
        _ => {}
    }
}

/// The drag is over: the UI saves the new spot.
fn end_drag() {
    if GRAB.lock().take().is_some() {
        DRAGGING.store(false, Ordering::SeqCst);
        if let (Some(app), Some(spot)) = (APP.get(), overlay::spot()) {
            let _ = app.emit("camera-bubble-moved", spot);
        }
        log::info!("camera bubble moved to {:?}", overlay::spot());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn premultiplied_bgra_becomes_straight_rgba() {
        let mut out = Vec::new();
        // Half-covered pure red (premultiplied: 128 red at alpha 128), and a clear pixel.
        to_rgba(&[0, 0, 128, 128, 0, 0, 0, 0], &mut out);
        assert_eq!(out, [255, 0, 0, 128, 0, 0, 0, 0]);
    }
}
