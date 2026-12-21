//! The countdown before a recording: big numbers in the middle of the
//! recorded screen, which is dimmed a little while it counts.
//!
//! A plain borderless, always-on-top Win32 window covering that screen. It
//! never takes the mouse or the keyboard (clicks go to the apps below), and
//! it is excluded from screen capture, so it never shows in a video. The
//! recording is already prepared when the countdown starts; `run` calls
//! `at_zero` on the second the count reaches zero, which starts writing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW, GetMonitorInfoW,
    MonitorFromPoint, MonitorFromWindow, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
    ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_BOLD, HBITMAP, HDC, HGDIOBJ, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, OUT_DEFAULT_PRECIS, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW,
    RegisterClassW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, TranslateMessage, UpdateLayeredWindow,
    HWND_TOPMOST, MSG, PM_REMOVE, QS_ALLINPUT, SWP_NOACTIVATE, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::recorder::{parse_handle, SourceSel};
use crate::screenshot::Bounds;

const CLASS: PCWSTR = w!("RekkoCountdown");
/// How dark the screen gets (0 = not at all, 255 = black).
const DIM: u32 = 110;

/// Counts `secs` down on the screen of `source` (the main screen when there
/// is none), calling `on_tick` with each number shown and `at_zero` when the
/// count reaches zero. Returns false, without calling `at_zero`, when
/// `cancel` is set first. Blocks until done.
pub fn run(
    secs: u32,
    source: Option<&SourceSel>,
    cancel: &AtomicBool,
    mut on_tick: impl FnMut(u32),
    at_zero: impl FnOnce(),
) -> bool {
    let old_dpi = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let bounds = screen_of(source);
    let window = bounds.and_then(|b| Window::new(b).map_err(|e| log::warn!("countdown overlay: {e}")).ok());
    let start = Instant::now();
    let mut done = true;
    for (i, n) in (1..=secs).rev().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            done = false;
            break;
        }
        if let Some(w) = &window {
            w.show(n);
        }
        on_tick(n);
        // Each number stays one second from the start, so the count never drifts.
        if !wait_until(start + Duration::from_secs(i as u64 + 1), cancel) {
            done = false;
            break;
        }
    }
    if done {
        at_zero();
    }
    drop(window);
    if !old_dpi.0.is_null() {
        unsafe { SetThreadDpiAwarenessContext(old_dpi) };
    }
    log::info!("countdown {}", if done { "finished" } else { "cancelled" });
    done
}

/// Waits until `deadline`, handling window messages. False when cancelled.
fn wait_until(deadline: Instant, cancel: &AtomicBool) -> bool {
    loop {
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        let wait = (deadline - now).min(Duration::from_millis(20));
        unsafe {
            let _ = MsgWaitForMultipleObjects(None, false, wait.as_millis() as u32, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// The whole screen the recording is on.
pub(crate) fn screen_of(source: Option<&SourceSel>) -> Option<Bounds> {
    let monitor = unsafe {
        match source {
            Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => {
                HMONITOR(parse_handle(id).ok()? as *mut _)
            }
            Some(SourceSel::Window { id }) => {
                MonitorFromWindow(HWND(parse_handle(id).ok()? as *mut _), MONITOR_DEFAULTTONEAREST)
            }
            None => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
        }
    };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return None;
    }
    let r = info.rcMonitor;
    (r.right > r.left && r.bottom > r.top).then(|| Bounds {
        x: r.left,
        y: r.top,
        width: (r.right - r.left) as u32,
        height: (r.bottom - r.top) as u32,
    })
}

/// The overlay window and its picture.
struct Window {
    hwnd: HWND,
    bounds: Bounds,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Window {
    fn new(bounds: Bounds) -> Result<Self, String> {
        unsafe {
            let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            // Registering twice fails harmlessly (the class already exists).
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!("Rekko countdown"),
                WS_POPUP,
                bounds.x,
                bounds.y,
                bounds.width as i32,
                bounds.height as i32,
                None,
                None,
                Some(instance.into()),
                None,
            )
            .map_err(|e| e.to_string())?;
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: bounds.width as i32,
                    biHeight: -(bounds.height as i32),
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
                _ => {
                    let _ = DeleteDC(dc);
                    let _ = DestroyWindow(hwnd);
                    return Err("couldn't make the picture".into());
                }
            };
            let old = SelectObject(dc, bitmap.into());
            Ok(Self { hwnd, bounds, dc, bitmap, old, bits: bits.cast() })
        }
    }

    /// Shows `n` in big white digits over the dimmed screen.
    fn show(&self, n: u32) {
        let (w, h) = (self.bounds.width as usize, self.bounds.height as usize);
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h * 4) };
        pixels.fill(0);
        unsafe {
            // GDI draws the digits white on black, then each pixel becomes
            // premultiplied white over the dim: brightness says how much digit.
            let size = (w.min(h) as i32 * 2 / 5).max(48);
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                FW_BOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(self.dc, font.into());
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, COLORREF(0x00FF_FFFF));
            let mut text: Vec<u16> = n.to_string().encode_utf16().collect();
            let mut rect = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            DrawTextW(self.dc, &mut text, &mut rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            SelectObject(self.dc, old_font);
            let _ = DeleteObject(font.into());
        }
        for px in pixels.chunks_exact_mut(4) {
            let v = px[0].max(px[1]).max(px[2]) as u32;
            let a = DIM + v * (255 - DIM) / 255;
            px[0] = v as u8;
            px[1] = v as u8;
            px[2] = v as u8;
            px[3] = a as u8;
        }
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: w as i32, cy: h as i32 };
            let at = POINT { x: self.bounds.x, y: self.bounds.y };
            let origin = POINT { x: 0, y: 0 };
            if let Err(e) = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(self.dc),
                Some(&origin),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            ) {
                log::warn!("countdown overlay: draw failed: {e}");
            }
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                self.bounds.x,
                self.bounds.y,
                w as i32,
                h as i32,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
