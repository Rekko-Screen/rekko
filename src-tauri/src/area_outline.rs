//! On-screen outline around a recorded area, so the user can see what is
//! being recorded.
//!
//! Four thin always-on-top, click-through layered windows, one per side, just
//! outside the area (nothing covers the area itself). They are excluded from
//! screen capture, so they never show up in the video, in screenshots or in
//! other apps' captures. Modelled on the camera bubble (`camera_bubble.rs`):
//! the windows belong to a helper thread that pumps their messages.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW,
    SetWindowDisplayAffinity, ShowWindow, TranslateMessage, UpdateLayeredWindow, HTTRANSPARENT, MSG, PM_REMOVE,
    SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_capture::monitor::Monitor;

use crate::framing::{outline_bars, Area};
use crate::recorder::parse_handle;
use crate::screenshot::monitor_bounds;

/// Width of the outline, in physical pixels.
const THICKNESS: u32 = 2;
/// Outline colour as BGRA (Rekko's red, opaque).
const COLOUR: [u8; 4] = [0x38, 0x44, 0xff, 0xff];
/// How often the helper thread checks for messages and the stop flag.
const TICK: Duration = Duration::from_millis(50);

const CLASS: PCWSTR = w!("RekkoAreaOutline");

/// The outline on screen; removed when dropped.
pub struct AreaOutline {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AreaOutline {
    /// Shows an outline around `area` (physical pixels relative to the
    /// screen `monitor`). `None` if it can't be shown; recording goes on
    /// without it.
    pub fn show(monitor: &str, area: Area) -> Option<Self> {
        let handle = parse_handle(monitor).ok()?;
        let bounds = match monitor_bounds(&Monitor::from_raw_hmonitor(handle as *mut _)) {
            Ok(b) => b,
            Err(e) => {
                log::warn!("area outline: {e}");
                return None;
            }
        };
        let bars = outline_bars(bounds.x + area.x as i32, bounds.y + area.y as i32, area.width, area.height, THICKNESS);
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("rekko-area-outline".into())
            .spawn({
                let stop = stop.clone();
                move || run(bars, stop)
            })
            .map_err(|e| log::warn!("area outline: {e}"))
            .ok()?;
        Some(Self { stop, thread: Some(thread) })
    }
}

impl Drop for AreaOutline {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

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
            w!("Rekko recording area"),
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

/// Fills the layered window with the outline colour at `x, y`, `w × h`.
fn paint(hwnd: HWND, x: i32, y: i32, w: u32, h: u32) -> Result<(), String> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return Err("no drawing context".into());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(b) if !bits.is_null() => b,
            Ok(b) => {
                let _ = DeleteObject(b.into());
                let _ = DeleteDC(dc);
                return Err("no bitmap".into());
            }
            Err(e) => {
                let _ = DeleteDC(dc);
                return Err(e.to_string());
            }
        };
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), w as usize * h as usize * 4);
        for px in pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&COLOUR);
        }
        let old = SelectObject(dc, bitmap.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE { cx: w as i32, cy: h as i32 };
        let at = POINT { x, y };
        let origin = POINT { x: 0, y: 0 };
        let result = UpdateLayeredWindow(
            hwnd,
            None,
            Some(&at),
            Some(&size),
            Some(dc),
            Some(&origin),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .map_err(|e| e.to_string());
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        result
    }
}

fn pump() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn run(bars: [(i32, i32, u32, u32); 4], stop: Arc<AtomicBool>) {
    let mut windows = Vec::new();
    for (x, y, w, h) in bars {
        let hwnd = match create_window() {
            Ok(h) => h,
            Err(e) => {
                log::warn!("area outline: couldn't create a window: {e}");
                break;
            }
        };
        windows.push(hwnd);
        // Never in a capture: the area is recorded, its outline isn't.
        if let Err(e) = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } {
            log::warn!("area outline: couldn't exclude it from capture: {e}");
        }
        match paint(hwnd, x, y, w, h) {
            Ok(()) => unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            },
            Err(e) => log::warn!("area outline: couldn't draw it: {e}"),
        }
    }
    log::info!("area outline shown");

    while !stop.load(Ordering::SeqCst) {
        pump();
        std::thread::sleep(TICK);
    }

    for hwnd in windows {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    pump();
    log::info!("area outline removed");
}
