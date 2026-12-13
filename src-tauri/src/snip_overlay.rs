//! The area selection overlay: dims every screen and lets the user drag out
//! the area to keep with the mouse.
//!
//! Each screen gets a plain borderless, always-on-top Win32 window showing a
//! picture of that screen taken just before ("frozen"), darkened. While the
//! user drags, the selected part is shown at full brightness with a red
//! border and its size in pixels. Releasing the mouse confirms, Esc or a
//! right-click cancels. The windows are excluded from screen capture, so a
//! running recording never shows them.
//!
//! Native windows (not a second web view) so the overlay shows at once and
//! does not depend on a page loading in a hidden window.

use std::cell::Cell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetTextExtentPoint32W, InvalidateRect, SelectObject, SetBkMode, SetStretchBltMode,
    SetTextColor, StretchBlt, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HALFTONE,
    HBITMAP, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowLongPtrW,
    LoadCursorW, RegisterClassW, SetCursor, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, GWLP_USERDATA, HWND_TOPMOST, IDC_CROSS, MSG, SWP_SHOWWINDOW,
    SW_SHOW, WDA_EXCLUDEFROMCAPTURE, WM_CLOSE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::screenshot::Bounds;
use crate::snip::{compose, dim_bgra, label_position, rect_from_points, scale_point, scale_rect, Rect};

const CLASS: PCWSTR = w!("RekkoAreaSelect");
const HINT: &str = "Drag to select an area  ·  Esc to cancel";
/// Red border width around the selection, in picture pixels.
const OUTLINE: i64 = 2;

/// One screen to select on: where it is and its frozen picture (BGRA rows).
pub struct ScreenPicture<'a> {
    pub bounds: Bounds,
    pub width: u32,
    pub height: u32,
    pub bgra: &'a [u8],
}

/// Shows the overlay on every screen and waits for the user. Returns the
/// screen (index into `screens`) and the area in that picture's pixels, or
/// `None` when the user cancels.
pub fn select(screens: &[ScreenPicture]) -> Result<Option<(usize, Rect)>, String> {
    if screens.is_empty() {
        return Err("No screen to select on.".into());
    }
    // Window and mouse positions in real pixels on every screen, whatever
    // the rest of the app uses.
    let old_dpi = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut overlay = Overlay::default();
    let result = run(&mut overlay, screens);
    overlay.close();
    if !old_dpi.0.is_null() {
        unsafe { SetThreadDpiAwarenessContext(old_dpi) };
    }
    result
}

thread_local! {
    /// The overlay running on this thread, for the window procedure.
    static CURRENT: Cell<*mut Overlay<'static>> = const { Cell::new(std::ptr::null_mut()) };
}

fn run<'a>(overlay: &mut Overlay<'a>, screens: &[ScreenPicture<'a>]) -> Result<Option<(usize, Rect)>, String> {
    let instance = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        hCursor: unsafe { LoadCursorW(None, IDC_CROSS) }.unwrap_or_default(),
        ..Default::default()
    };
    // Registering twice fails harmlessly (the class already exists).
    unsafe { RegisterClassW(&class) };

    for (i, s) in screens.iter().enumerate() {
        let pane = Pane::new(i, s, instance.into())?;
        overlay.panes.push(pane);
    }
    let windows: Vec<(HWND, Bounds)> = overlay.panes.iter().map(|p| (p.hwnd, p.bounds)).collect();
    // The window procedure reads the overlay through this pointer while the
    // windows exist; it is cleared before `overlay` goes away, and `overlay`
    // is only used through it from here on.
    let ptr = (overlay as *mut Overlay<'a>).cast::<Overlay<'static>>();
    CURRENT.with(|c| c.set(ptr));
    let _clear = ClearCurrent;

    for &(hwnd, b) in &windows {
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), b.x, b.y, b.width as i32, b.height as i32, SWP_SHOWWINDOW);
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
    }
    // Keyboard focus (for Esc) on the screen with the mouse pointer.
    let focus = unsafe {
        let mut pt = Default::default();
        let _ = GetCursorPos(&mut pt);
        windows
            .iter()
            .find(|(_, b)| pt.x >= b.x && pt.y >= b.y && pt.x < b.x + b.width as i32 && pt.y < b.y + b.height as i32)
            .unwrap_or(&windows[0])
            .0
    };
    unsafe {
        let _ = SetForegroundWindow(focus);
        let _ = SetFocus(Some(focus));
    }
    log::info!("area selection overlay shown on {} screen(s)", windows.len());

    let mut msg = MSG::default();
    loop {
        // SAFETY: the pointer set above is valid for this whole loop.
        if let Some(r) = unsafe { (*ptr).result.take() } {
            return Ok(r);
        }
        let got = unsafe { GetMessageW(&mut msg, None, 0, 0) };
        if got.0 <= 0 {
            return Ok(None);
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

struct ClearCurrent;
impl Drop for ClearCurrent {
    fn drop(&mut self) {
        CURRENT.with(|c| c.set(std::ptr::null_mut()));
    }
}

#[derive(Default)]
struct Overlay<'a> {
    panes: Vec<Pane<'a>>,
    /// The screen being selected on.
    active: Option<usize>,
    /// Where the drag started, in picture pixels of the active screen.
    start: Option<(i64, i64)>,
    sel: Option<Rect>,
    /// The size label as last drawn, in window pixels of the active screen.
    label: Option<RECT>,
    /// Set when the user is done: `Some(None)` = cancelled.
    result: Option<Option<(usize, Rect)>>,
}

impl Overlay<'_> {
    fn close(&mut self) {
        for p in self.panes.drain(..) {
            drop(p);
        }
    }

    fn finish(&mut self, r: Option<(usize, Rect)>) {
        if self.result.is_none() {
            self.result = Some(r);
        }
    }

    /// Clears the selection (and its screen).
    fn clear(&mut self) {
        if let (Some(i), Some(old)) = (self.active, self.sel.take()) {
            let p = &mut self.panes[i];
            let region = old.grow(OUTLINE, p.pw, p.ph);
            p.compose(region, None);
            p.invalidate_picture(region);
            if let Some(l) = self.label.take() {
                p.invalidate(&l);
            }
        }
        self.label = None;
    }

    fn select(&mut self, i: usize, new: Rect) {
        let old = self.sel.replace(new);
        let p = &mut self.panes[i];
        let region = old.map_or(new, |o| o.union(new)).grow(OUTLINE, p.pw, p.ph);
        p.compose(region, Some(new));
        p.invalidate_picture(region);
        if let Some(l) = self.label.take() {
            p.invalidate(&l);
        }
        let l = p.label_rect(new);
        p.invalidate(&l);
        self.label = Some(l);
    }

    fn hint_changed(&self) {
        for p in &self.panes {
            p.invalidate(&p.hint_rect());
        }
    }

    fn on_message(&mut self, i: usize, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        // The mouse position, in picture pixels (for mouse messages).
        let point = {
            let x = i64::from((lparam.0 & 0xffff) as u16 as i16);
            let y = i64::from(((lparam.0 >> 16) & 0xffff) as u16 as i16);
            let p = &self.panes[i];
            scale_point((x, y), (p.cw, p.ch), (p.pw, p.ph))
        };
        match msg {
            WM_LBUTTONDOWN => {
                let at = point;
                self.clear();
                self.active = Some(i);
                self.start = Some(at);
                unsafe { SetCapture(self.panes[i].hwnd) };
                self.hint_changed();
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                if let (Some(start), Some(a)) = (self.start, self.active) {
                    if a == i {
                        let p = &self.panes[i];
                        let r = rect_from_points(start, point, p.pw, p.ph);
                        if r.is_empty() {
                            self.clear();
                        } else {
                            self.select(i, r);
                        }
                    }
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if self.start.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    match self.sel {
                        Some(s) if s.is_usable() => self.finish(Some((i, s))),
                        _ => {
                            // A click, not a drag.
                            self.clear();
                            self.hint_changed();
                        }
                    }
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONDOWN | WM_CLOSE => {
                self.finish(None);
                Some(LRESULT(0))
            }
            WM_KEYDOWN => {
                if wparam.0 == usize::from(VK_ESCAPE.0) {
                    self.finish(None);
                } else if wparam.0 == usize::from(VK_RETURN.0) {
                    if let (Some(a), Some(s)) = (self.active, self.sel) {
                        if s.is_usable() && self.start.is_none() {
                            self.finish(Some((a, s)));
                        }
                    }
                }
                Some(LRESULT(0))
            }
            WM_SETCURSOR => {
                unsafe { SetCursor(LoadCursorW(None, IDC_CROSS).ok()) };
                Some(LRESULT(1))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            WM_PAINT => {
                let label = (self.active == Some(i)).then_some(self.sel).flatten();
                self.panes[i].paint(self.start.is_none() && self.sel.is_none(), label);
                Some(LRESULT(0))
            }
            _ => None,
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let index = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    let overlay = CURRENT.with(|c| c.get());
    if index > 0 && !overlay.is_null() {
        // SAFETY: set by `run` for the duration of its message loop; the
        // overlay is only touched from this thread.
        let overlay = unsafe { &mut *overlay };
        let i = (index - 1) as usize;
        if i < overlay.panes.len() {
            if let Some(r) = overlay.on_message(i, msg, wparam, lparam) {
                return r;
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// One screen's window and pictures.
struct Pane<'a> {
    hwnd: HWND,
    bounds: Bounds,
    /// Picture size.
    pw: i64,
    ph: i64,
    /// Window size (the screen in real pixels; normally the same).
    cw: i64,
    ch: i64,
    original: &'a [u8],
    dimmed: Vec<u8>,
    dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
    bits: *mut u8,
    font: HFONT,
    scale: f64,
}

impl<'a> Pane<'a> {
    fn new(i: usize, s: &ScreenPicture<'a>, instance: windows::Win32::Foundation::HINSTANCE) -> Result<Self, String> {
        let (pw, ph) = (i64::from(s.width), i64::from(s.height));
        let len = (s.width as usize) * (s.height as usize) * 4;
        if pw <= 0 || ph <= 0 || s.bgra.len() < len {
            return Err("The screen picture is incomplete. Please try again.".into());
        }
        let b = s.bounds;
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                CLASS,
                w!("Rekko: select an area"),
                WS_POPUP,
                b.x,
                b.y,
                b.width as i32,
                b.height as i32,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .map_err(|e| format!("Couldn't open the selection overlay: {e}"))?;
        unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, (i + 1) as isize) };

        let dimmed = dim_bgra(&s.bgra[..len]);
        let mut pane = Pane {
            hwnd,
            bounds: b,
            pw,
            ph,
            cw: i64::from(b.width),
            ch: i64::from(b.height),
            original: &s.bgra[..len],
            dimmed,
            dc: HDC::default(),
            bitmap: HBITMAP::default(),
            old_bitmap: HGDIOBJ::default(),
            bits: std::ptr::null_mut(),
            font: HFONT::default(),
            scale: 1.0,
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                let _ = DestroyWindow(hwnd);
                return Err("Couldn't draw the selection overlay.".into());
            }
            pane.dc = dc;
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: pw as i32,
                    biHeight: -(ph as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| format!("Couldn't draw the selection overlay: {e}"))?;
            pane.bitmap = bitmap;
            if bits.is_null() {
                return Err("Couldn't draw the selection overlay.".into());
            }
            pane.bits = bits.cast();
            pane.old_bitmap = SelectObject(dc, bitmap.into());
            std::ptr::copy_nonoverlapping(pane.dimmed.as_ptr(), pane.bits, len);

            let dpi = GetDpiForWindow(hwnd).max(96);
            pane.scale = f64::from(dpi) / 96.0;
            pane.font = CreateFontW(
                -((13.0 * pane.scale).round() as i32),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
        }
        Ok(pane)
    }

    fn picture_mut(&mut self) -> &mut [u8] {
        let len = (self.pw * self.ph * 4) as usize;
        // SAFETY: the DIB section holds `pw × ph` BGRA pixels and lives as long as `self`.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    fn compose(&mut self, region: Rect, sel: Option<Rect>) {
        let (w, original) = (self.pw as usize, self.original);
        let dimmed = std::mem::take(&mut self.dimmed);
        compose(self.picture_mut(), &dimmed, original, w, region, sel, OUTLINE);
        self.dimmed = dimmed;
    }

    fn invalidate(&self, r: &RECT) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(r), false);
        }
    }

    fn invalidate_picture(&self, region: Rect) {
        let r = scale_rect(region, (self.pw, self.ph), (self.cw, self.ch)).grow(1, self.cw, self.ch);
        self.invalidate(&to_win(r));
    }

    fn px(&self, v: f64) -> i32 {
        (v * self.scale).round() as i32
    }

    /// Measures `text` in the overlay font, in window pixels.
    fn measure(&self, text: &[u16]) -> SIZE {
        let mut size = SIZE::default();
        unsafe {
            let old = SelectObject(self.dc, self.font.into());
            let _ = GetTextExtentPoint32W(self.dc, text, &mut size);
            SelectObject(self.dc, old);
        }
        size
    }

    fn label_text(sel: Rect) -> Vec<u16> {
        format!("{} × {}", sel.width, sel.height).encode_utf16().collect()
    }

    /// Where the size label of `sel` goes, in window pixels.
    fn label_rect(&self, sel: Rect) -> RECT {
        let size = self.measure(&Self::label_text(sel));
        let (lw, lh) = (i64::from(size.cx + self.px(12.0)), i64::from(size.cy + self.px(6.0)));
        let s = scale_rect(sel, (self.pw, self.ph), (self.cw, self.ch));
        let (x, y) = label_position(s, (lw, lh), self.cw, self.ch, i64::from(self.px(6.0)));
        to_win(Rect { x, y, width: lw, height: lh })
    }

    fn hint_rect(&self) -> RECT {
        let text: Vec<u16> = HINT.encode_utf16().collect();
        let size = self.measure(&text);
        let (w, h) = (size.cx + self.px(28.0), size.cy + self.px(14.0));
        let x = (self.cw as i32 - w) / 2;
        let y = self.px(16.0);
        RECT { left: x, top: y, right: x + w, bottom: y + h }
    }

    fn paint(&mut self, hint: bool, label: Option<Rect>) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            if self.pw == self.cw && self.ph == self.ch {
                let r = ps.rcPaint;
                let _ = BitBlt(hdc, r.left, r.top, r.right - r.left, r.bottom - r.top, Some(self.dc), r.left, r.top, SRCCOPY);
            } else {
                SetStretchBltMode(hdc, HALFTONE);
                let _ = StretchBlt(
                    hdc,
                    0,
                    0,
                    self.cw as i32,
                    self.ch as i32,
                    Some(self.dc),
                    0,
                    0,
                    self.pw as i32,
                    self.ph as i32,
                    SRCCOPY,
                );
            }
            let old_font = SelectObject(hdc, self.font.into());
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00f2_f2f2));
            let panel = CreateSolidBrush(COLORREF(0x0018_1616));
            if hint {
                let mut r = self.hint_rect();
                FillRect(hdc, &r, panel);
                let mut text: Vec<u16> = HINT.encode_utf16().collect();
                DrawTextW(hdc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            if let Some(sel) = label {
                let mut r = self.label_rect(sel);
                FillRect(hdc, &r, panel);
                let mut text = Self::label_text(sel);
                DrawTextW(hdc, &mut text, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            let _ = DeleteObject(panel.into());
            SelectObject(hdc, old_font);
            let _ = EndPaint(self.hwnd, &ps);
        }
    }
}

impl Drop for Pane<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            if !self.dc.is_invalid() {
                if !self.old_bitmap.is_invalid() {
                    SelectObject(self.dc, self.old_bitmap);
                }
                let _ = DeleteDC(self.dc);
            }
            if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap.into());
            }
            if !self.font.is_invalid() {
                let _ = DeleteObject(self.font.into());
            }
        }
    }
}

fn to_win(r: Rect) -> RECT {
    RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 }
}
