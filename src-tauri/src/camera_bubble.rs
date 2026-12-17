//! On-screen camera bubble: the round live camera picture, shown on screen
//! as soon as the camera is switched on, before and during a recording.
//!
//! It is a small borderless, always-on-top layered window that sits where the
//! recorder draws its bubble into the video (same place, same size, from
//! `overlay::placement_at`). The window is excluded from screen capture, so a
//! screen recording shows the recorder's bubble only, never two.
//!
//! The user can drag the bubble anywhere inside what is being recorded, before
//! or during a recording. The new spot is shared with the recorder at once
//! (`overlay::set_spot`), so the video follows, and sent to the UI
//! (`camera-bubble-moved`) to be saved with the settings. Outside the circle
//! the window lets clicks through.
//!
//! The bubble holds the shared camera (`camera::shared`), the same one the
//! recorder takes, so the camera is opened once and the light stays steady.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Deserialize;
use tauri::{AppHandle, Emitter};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetWindowRect, IsIconic, IsWindow,
    IsWindowVisible, LoadCursorW, MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW, SetWindowDisplayAffinity,
    ShowWindow, TranslateMessage, UpdateLayeredWindow, HTCLIENT, HTTRANSPARENT, IDC_SIZEALL, MA_NOACTIVATE, MSG,
    PM_REMOVE, QS_ALLINPUT, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_CAPTURECHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_capture::monitor::Monitor;

use crate::bubble_image::{Renderer, Source};
use crate::camera::{self, Camera};
use crate::overlay::{self, Spot};
use crate::recorder::{parse_handle, CameraOptions, SourceSel};
use crate::screenshot::{monitor_bounds, primary_monitor, Bounds};

/// How often the bubble redraws (about 30 pictures a second).
const FRAME: Duration = Duration::from_millis(33);
/// How often the bubble checks where it should be (the screen or window may move).
const PLACE_EVERY: Duration = Duration::from_millis(500);
/// How often a failed camera is looked for again (the recorder may reopen it).
const RETRY_EVERY: Duration = Duration::from_secs(1);

/// What the UI asks for: the camera and bubble settings plus what is being
/// recorded (the bubble goes in that screen's or window's corner).
#[derive(Deserialize, Clone, Debug)]
pub struct BubbleOptions {
    #[serde(flatten)]
    pub camera: CameraOptions,
    #[serde(default)]
    pub source: Option<SourceSel>,
}

/// Where the bubble goes; the UI can change it while the bubble runs.
#[derive(Clone, Debug)]
struct Layout {
    camera: CameraOptions,
    source: Option<SourceSel>,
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
/// Tells the UI where the user dropped the bubble (set at startup).
static APP: OnceLock<AppHandle> = OnceLock::new();
/// The user is dragging the bubble: the UI's (older) spot must not undo it.
static DRAGGING: AtomicBool = AtomicBool::new(false);

/// Lets the bubble tell the UI where the user dragged it.
pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}
/// One `set` at a time (opening a camera can take a few seconds).
static SERIAL: Mutex<()> = Mutex::new(());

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

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

const CLASS: PCWSTR = w!("RekkoCameraBubble");

/// Dragging, kept by the bubble's own thread (the window procedure runs there).
#[derive(Default)]
struct Drag {
    /// What the bubble sits on and its diameter, from the last `place`.
    room: Option<(Bounds, usize)>,
    /// Cursor offset from the bubble's top-left while a drag is under way.
    grab: Option<(i32, i32)>,
    /// The spot changed: the bubble should be drawn there at once.
    moved: bool,
}

thread_local! {
    static DRAG: RefCell<Drag> = RefCell::default();
}

fn cursor() -> Option<POINT> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| p)
}

fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.ok().map(|_| r)
}

/// The cursor is on the round picture (not the see-through corners of its
/// square). A silhouette can be grabbed anywhere in its square.
fn on_circle(hwnd: HWND) -> bool {
    let (Some(p), Some(r)) = (cursor(), window_rect(hwnd)) else { return false };
    if crate::blur::mode() == crate::blur::Background::Silhouette {
        return p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
    }
    let rad = (r.right - r.left) as f64 / 2.0;
    let (dx, dy) = (p.x as f64 - (r.left as f64 + rad), p.y as f64 - (r.top as f64 + rad));
    rad > 0.0 && dx * dx + dy * dy <= rad * rad
}

/// Moves the bubble so the grabbed point stays under the cursor, kept fully
/// inside what is being recorded.
fn drag_to(p: POINT) {
    let spot = DRAG.with_borrow(|d| {
        let ((t, size), (gx, gy)) = (d.room?, d.grab?);
        let (x, y) = ((p.x - gx - t.x) as f64, (p.y - gy - t.y) as f64);
        Some(Spot::from_pixels(t.width as usize, t.height as usize, size, x, y))
    });
    if let Some(spot) = spot.filter(|s| overlay::spot() != Some(*s)) {
        overlay::set_spot(Some(spot));
        DRAG.with_borrow_mut(|d| d.moved = true);
    }
}

/// The drag is over: the UI saves the new spot.
fn end_drag() {
    let was = DRAG.with_borrow_mut(|d| d.grab.take()).is_some();
    if was {
        DRAGGING.store(false, Ordering::SeqCst);
        if let (Some(app), Some(spot)) = (APP.get(), overlay::spot()) {
            let _ = app.emit("camera-bubble-moved", spot);
        }
        log::info!("camera bubble moved to {:?}", overlay::spot());
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Only the circle catches the mouse; clicks around it go to what's below.
        WM_NCHITTEST => {
            let hit = if on_circle(hwnd) { HTCLIENT as isize } else { HTTRANSPARENT as isize };
            return LRESULT(hit);
        }
        // Never take the focus from the app being recorded.
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            if let (Some(p), Some(r)) = (cursor(), window_rect(hwnd)) {
                DRAG.with_borrow_mut(|d| d.grab = Some((p.x - r.left, p.y - r.top)));
                DRAGGING.store(true, Ordering::SeqCst);
                unsafe {
                    SetCapture(hwnd);
                }
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if let Some(p) = cursor().filter(|_| DRAG.with_borrow(|d| d.grab.is_some())) {
                drag_to(p);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            if let Some(p) = cursor().filter(|_| DRAG.with_borrow(|d| d.grab.is_some())) {
                drag_to(p);
            }
            end_drag();
            unsafe {
                let _ = ReleaseCapture();
            }
            return LRESULT(0);
        }
        // Capture lost (another window took it, Alt+Tab): keep where it got to.
        WM_CAPTURECHANGED => {
            end_drag();
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn create_window() -> Result<HWND, String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        // Registering twice fails harmlessly (the class already exists).
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            // The four-way arrow says the bubble can be moved.
            hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Rekko camera"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| e.to_string())
    }
}

/// A 32-bit top-down DIB selected into a memory DC, for `UpdateLayeredWindow`.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    d: usize,
}

impl Canvas {
    fn new(d: usize) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return None;
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: d as i32,
                    biHeight: -(d as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, old, bits: bits.cast(), d })
        }
    }

    fn draw(&mut self, hwnd: HWND, x: i32, y: i32, pixels: &[u8]) {
        let len = self.d * self.d * 4;
        if pixels.len() != len {
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(pixels.as_ptr(), self.bits, len);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: self.d as i32, cy: self.d as i32 };
            let at = POINT { x, y };
            let origin = POINT { x: 0, y: 0 };
            if let Err(e) = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(self.dc),
                Some(&origin),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            ) {
                log::warn!("camera bubble: draw failed: {e}");
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// The on-screen rectangle being recorded: the chosen screen, the chosen
/// window, the chosen area, or the main screen. `None` when there is nothing visible to sit on
/// (a closed or minimised window).
fn target(source: Option<&SourceSel>) -> Option<Bounds> {
    match source {
        Some(SourceSel::Monitor { id }) => {
            let m = Monitor::from_raw_hmonitor(parse_handle(id).ok()? as *mut _);
            monitor_bounds(&m).ok()
        }
        Some(SourceSel::Area { monitor, x, y, width, height }) => {
            let m = Monitor::from_raw_hmonitor(parse_handle(monitor).ok()? as *mut _);
            let b = monitor_bounds(&m).ok()?;
            Some(Bounds { x: b.x + *x as i32, y: b.y + *y as i32, width: *width, height: *height })
        }
        Some(SourceSel::Window { id }) => {
            let hwnd = HWND(parse_handle(id).ok()? as *mut _);
            unsafe {
                if !IsWindow(Some(hwnd)).as_bool() || !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                    return None;
                }
                let mut r = RECT::default();
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    (&mut r as *mut RECT).cast(),
                    std::mem::size_of::<RECT>() as u32,
                )
                .ok()?;
                (r.right > r.left && r.bottom > r.top).then(|| Bounds {
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left) as u32,
                    height: (r.bottom - r.top) as u32,
                })
            }
        }
        None => monitor_bounds(&primary_monitor().ok()?).ok(),
    }
}

/// Screen position and diameter of the bubble for `layout`: in its corner, or
/// where the user dragged it. Remembers what it sits on, for dragging.
fn place(layout: &Layout) -> Option<(i32, i32, usize)> {
    let spot = target(layout.source.as_ref()).and_then(|t| {
        let (corner, size) = layout.camera.bubble();
        let p = overlay::placement_at(t.width as usize, t.height as usize, corner, size, overlay::spot())?;
        Some((t, p))
    });
    DRAG.with_borrow_mut(|d| d.room = spot.map(|(t, p)| (t, p.d)));
    let (t, p) = spot?;
    Some((t.x + p.x as i32, t.y + p.y as i32, p.d))
}

/// Handles all waiting messages of this thread (only the bubble's window lives here).
fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn run(mut cam: Arc<Camera>, device: Option<String>, layout: Arc<Mutex<Layout>>, stop: Arc<AtomicBool>) {
    let hwnd = match create_window() {
        Ok(h) => h,
        Err(e) => {
            log::warn!("camera bubble: couldn't create the window: {e}");
            return;
        }
    };
    // Keep the bubble out of screen recordings and screenshots: the recorder
    // draws its own bubble into the video. Needs Windows 10 2004 or later.
    if let Err(e) = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } {
        log::warn!("camera bubble: couldn't exclude it from capture: {e}");
    }

    let mut canvas: Option<Canvas> = None;
    let mut renderer = Renderer::default();
    let mut pixels = Vec::new();
    let mut spot: Option<(i32, i32, usize)> = None;
    let mut shown = false;
    let mut last_seq = 0u64;
    let mut drawn_at: Option<(i32, i32, usize)> = None;
    let mut placed_at = Instant::now() - PLACE_EVERY;
    let mut retried_at = Instant::now();

    while !stop.load(Ordering::SeqCst) {
        let frame_start = Instant::now();
        pump();

        let moved = DRAG.with_borrow_mut(|d| std::mem::take(&mut d.moved));
        if moved || placed_at.elapsed() >= PLACE_EVERY {
            placed_at = Instant::now();
            let current = layout.lock().clone();
            spot = place(&current);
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

        match spot {
            None => {
                if shown {
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                    shown = false;
                    drawn_at = None;
                }
            }
            Some((x, y, d)) => {
                let picture = cam.latest();
                let seq = picture.as_ref().map_or(0, |p| p.seq);
                if seq != last_seq || drawn_at != spot {
                    if canvas.as_ref().map(|c| c.d) != Some(d) {
                        canvas = Canvas::new(d);
                    }
                    if let Some(c) = canvas.as_mut() {
                        let src = picture
                            .as_deref()
                            .map(|p| Source { bgra: &p.bgra, width: p.width, height: p.height, cutout: p.cutout });
                        renderer.render(src, d, &mut pixels);
                        c.draw(hwnd, x, y, &pixels);
                        last_seq = seq;
                        drawn_at = spot;
                        if !shown {
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            }
                            shown = true;
                        }
                    }
                }
            }
        }
        // Wait for the next picture, but wake at once for the mouse so a
        // drag follows the pointer smoothly.
        let wait = FRAME.saturating_sub(frame_start.elapsed()).as_millis() as u32;
        if wait > 0 {
            unsafe {
                MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT);
            }
        }
    }

    end_drag();
    drop(canvas);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    pump();
}
