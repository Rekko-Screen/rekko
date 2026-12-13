//! On-screen camera bubble: the round live camera picture, shown on screen
//! as soon as the camera is switched on, before and during a recording.
//!
//! It is a small borderless, always-on-top, click-through layered window that
//! sits where the recorder draws its bubble into the video (same corner, same
//! size, from `overlay::placement`). The window is excluded from screen
//! capture, so a screen recording shows the recorder's bubble only, never two.
//!
//! The bubble holds the shared camera (`camera::shared`), the same one the
//! recorder takes, so the camera is opened once and the light stays steady.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Deserialize;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IsIconic, IsWindow, IsWindowVisible,
    PeekMessageW, RegisterClassW, SetWindowDisplayAffinity, ShowWindow, TranslateMessage, UpdateLayeredWindow,
    HTTRANSPARENT, MSG, PM_REMOVE, SW_HIDE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_NCHITTEST,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_capture::monitor::Monitor;

use crate::bubble_image::{Renderer, Source};
use crate::camera::{self, Camera};
use crate::overlay;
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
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
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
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

/// Screen position and diameter of the bubble for `layout`.
fn place(layout: &Layout) -> Option<(i32, i32, usize)> {
    let t = target(layout.source.as_ref())?;
    let (corner, size) = layout.camera.bubble();
    let p = overlay::placement(t.width as usize, t.height as usize, corner, size)?;
    Some((t.x + p.x as i32, t.y + p.y as i32, p.d))
}

fn pump(hwnd: HWND) {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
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
        pump(hwnd);

        if placed_at.elapsed() >= PLACE_EVERY {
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
                            .map(|p| Source { bgra: &p.bgra, width: p.width, height: p.height });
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
        std::thread::sleep(FRAME);
    }

    drop(canvas);
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    pump(hwnd);
}
