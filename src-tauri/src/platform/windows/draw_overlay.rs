//! Drawing on the screen while recording: a see-through window over the
//! recorded screen that takes the mouse, so dragging draws pen lines,
//! circles or arrows.
//!
//! The window is left out of screen capture: the recorder draws the same
//! strokes (`ink::INK`) into the video itself, so the drawing shows the same
//! in every kind of recording. Keys for the tools are caught with a
//! low-level keyboard hook while drawing is on, so the app below keeps the
//! keyboard focus and nothing has to be clicked to come back to it.
//!
//! Keys: 1 or P pen, 2 or C circle, 3 or A arrow, Ctrl+Z or Backspace undo,
//! Delete wipes, Esc (or the drawing shortcut again) leaves. Leaving wipes
//! the drawing.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use parking_lot::Mutex;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_LWIN, VK_MENU,
    VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, KillTimer,
    LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SetCursor, SetTimer, SetWindowDisplayAffinity,
    SetWindowsHookExW, ShowWindow, TranslateMessage, UnhookWindowsHookEx, UpdateLayeredWindow, IDC_CROSS,
    KBDLLHOOKSTRUCT, MA_NOACTIVATE, MSG, SW_SHOWNOACTIVATE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WH_KEYBOARD_LL,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_SETCURSOR, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::ink::{self, InkMask, Stroke, Tool, INK};
use crate::recorder::SourceSel;
use crate::screenshot::Bounds;
use crate::text::Fonts;

const CLASS: PCWSTR = w!("RekkoDrawing");
const TIMER: usize = 1;

/// The drawing window while it is open (its handle), else 0.
static OPEN: AtomicIsize = AtomicIsize::new(0);
/// The drawing window's thread, so a new window waits for the old one to
/// be gone (and serialises opening and closing).
static THREAD: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

/// Opens the drawing window over the recorded screen, or closes it when it
/// is open. Returns whether drawing is now on.
pub fn toggle(source: Option<&SourceSel>) -> bool {
    let mut thread = THREAD.lock();
    if close_locked(&mut thread) {
        return false;
    }
    let Some(bounds) = crate::countdown_overlay::screen_of(source) else {
        log::warn!("drawing: no screen to draw on");
        return false;
    };
    let (tx, rx) = mpsc::channel();
    match std::thread::Builder::new().name("rekko-draw".into()).spawn(move || run(bounds, tx)) {
        Ok(handle) => *thread = Some(handle),
        Err(e) => {
            log::warn!("drawing: couldn't start: {e}");
            return false;
        }
    }
    match rx.recv() {
        Ok(Ok(hwnd)) => {
            OPEN.store(hwnd, Ordering::SeqCst);
            log::info!("drawing on");
            true
        }
        Ok(Err(e)) => {
            log::warn!("drawing: {e}");
            false
        }
        Err(_) => false,
    }
}

/// Closes the drawing window if it is open (when the recording stops).
pub fn close() {
    close_locked(&mut THREAD.lock());
}

/// Closes the window if it is open and waits for its thread. True when a
/// window was open.
fn close_locked(thread: &mut Option<std::thread::JoinHandle<()>>) -> bool {
    let hwnd = OPEN.swap(0, Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    // Also when Esc closed it from inside: wait until it's really gone.
    if let Some(t) = thread.take() {
        let _ = t.join();
    }
    hwnd != 0
}

/// Per-window state, on the window's own thread.
struct State {
    hwnd: HWND,
    bounds: Bounds,
    width: f32,
    dragging: bool,
    picture: Picture,
    fonts: Option<Arc<Fonts>>,
    shown: Option<u64>,
    /// Strokes already turned into masks (same index as in `INK`).
    cache: Vec<(Stroke, Option<InkMask>)>,
    /// Keys the hook swallowed, so their release is swallowed too.
    eaten: Vec<u32>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn run(bounds: Bounds, ready: mpsc::Sender<Result<isize, String>>) {
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let made = unsafe { make_window(bounds) };
    let (hwnd, picture) = match made {
        Ok(v) => v,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    INK.lock().set_active(true);
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            hwnd,
            bounds,
            width: ink::line_width(bounds.height),
            dragging: false,
            picture,
            fonts: Fonts::system(),
            shown: None,
            cache: Vec::new(),
            eaten: Vec::new(),
        })
    });
    redraw();
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TIMER, 16, None);
    }
    let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_proc), None, 0) }
        .map_err(|e| log::warn!("drawing: no keyboard keys: {e}"))
        .ok();
    let _ = ready.send(Ok(hwnd.0 as isize));
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if let Some(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    STATE.with(|s| s.borrow_mut().take());
    // No new window can open before this thread is joined.
    let _ = OPEN.compare_exchange(hwnd.0 as isize, 0, Ordering::SeqCst, Ordering::SeqCst);
    INK.lock().set_active(false);
    log::info!("drawing off");
}

unsafe fn make_window(bounds: Bounds) -> Result<(HWND, Picture), String> {
    let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
    let class = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: CLASS,
        ..Default::default()
    };
    // Registering twice fails harmlessly (the class already exists).
    RegisterClassW(&class);
    // Not WS_EX_TRANSPARENT: the window takes the mouse. Every pixel is at
    // least alpha 1 (invisible), which is what makes it clickable.
    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        CLASS,
        w!("Rekko drawing"),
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
    match Picture::new(bounds.width as usize, bounds.height as usize) {
        Ok(p) => Ok((hwnd, p)),
        Err(e) => {
            let _ = DestroyWindow(hwnd);
            Err(e)
        }
    }
}

fn key_down(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

/// What a key does while drawing (None: let it through).
fn action(vk: u32, ctrl: bool) -> Option<Action> {
    if ctrl {
        return (vk == 'Z' as u32).then_some(Action::Undo);
    }
    Some(match vk {
        0x31 | 0x61 | 0x50 => Action::Tool(Tool::Pen), // 1, numpad 1, P
        0x32 | 0x62 | 0x43 => Action::Tool(Tool::Ellipse), // 2, numpad 2, C
        0x33 | 0x63 | 0x41 => Action::Tool(Tool::Arrow), // 3, numpad 3, A
        v if v == VK_BACK.0 as u32 => Action::Undo,
        v if v == VK_DELETE.0 as u32 => Action::Clear,
        v if v == VK_ESCAPE.0 as u32 => Action::Leave,
        _ => return None,
    })
}

#[derive(Clone, Copy)]
enum Action {
    Tool(Tool),
    Undo,
    Clear,
    Leave,
}

unsafe extern "system" fn key_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam.0 as u32;
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode;
        // Leave shortcuts with Alt or Windows alone (the drawing shortcut
        // itself among them).
        let other = key_down(VK_MENU.0) || key_down(VK_LWIN.0) || key_down(VK_RWIN.0) || msg == WM_SYSKEYDOWN;
        if msg == WM_KEYDOWN && !other {
            if let Some(a) = action(vk, key_down(VK_CONTROL.0)) {
                let hwnd = STATE.with(|s| {
                    let mut s = s.try_borrow_mut().ok()?;
                    let s = s.as_mut()?;
                    if !s.eaten.contains(&vk) {
                        s.eaten.push(vk);
                    }
                    Some(s.hwnd)
                });
                if let Some(hwnd) = hwnd {
                    match a {
                        Action::Tool(t) => INK.lock().set_tool(t),
                        Action::Undo => INK.lock().undo(),
                        Action::Clear => INK.lock().clear(),
                        Action::Leave => {
                            let _ = OPEN.compare_exchange(hwnd.0 as isize, 0, Ordering::SeqCst, Ordering::SeqCst);
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                    return LRESULT(1);
                }
            }
        } else if msg == WM_KEYUP {
            let eaten = STATE.with(|s| {
                let Ok(mut s) = s.try_borrow_mut() else { return false };
                let Some(s) = s.as_mut() else { return false };
                let before = s.eaten.len();
                s.eaten.retain(|&k| k != vk);
                before != s.eaten.len()
            });
            if eaten {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

/// Desktop pixels of a mouse message (client pixels plus the window corner).
fn point_of(lparam: LPARAM, bounds: &Bounds) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as i32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
    ((bounds.x + x) as f32, (bounds.y + y) as f32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if let Ok(c) = LoadCursorW(None, IDC_CROSS) {
                SetCursor(Some(c));
                return LRESULT(1);
            }
        }
        WM_LBUTTONDOWN => {
            let started = STATE.with(|s| {
                let mut s = s.try_borrow_mut().ok()?;
                let s = s.as_mut()?;
                let (x, y) = point_of(lparam, &s.bounds);
                s.dragging = true;
                INK.lock().begin(x, y, s.width);
                Some(())
            });
            if started.is_some() {
                SetCapture(hwnd);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            STATE.with(|s| {
                if let Some(s) = s.try_borrow().ok().as_deref().and_then(Option::as_ref) {
                    if s.dragging {
                        let (x, y) = point_of(lparam, &s.bounds);
                        INK.lock().extend(x, y);
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            STATE.with(|s| {
                if let Some(s) = s.try_borrow_mut().ok().as_deref_mut().and_then(Option::as_mut) {
                    if s.dragging {
                        let (x, y) = point_of(lparam, &s.bounds);
                        INK.lock().extend(x, y);
                    }
                    s.dragging = false;
                }
            });
            let _ = ReleaseCapture();
            redraw();
            return LRESULT(0);
        }
        WM_CAPTURECHANGED => {
            STATE.with(|s| {
                if let Some(s) = s.try_borrow_mut().ok().as_deref_mut().and_then(Option::as_mut) {
                    s.dragging = false;
                }
            });
            return LRESULT(0);
        }
        WM_TIMER => {
            redraw();
            return LRESULT(0);
        }
        WM_CLOSE => {
            let _ = KillTimer(Some(hwnd), TIMER);
            let _ = DestroyWindow(hwnd);
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Draws the strokes and the hint again when the drawing changed.
fn redraw() {
    STATE.with(|s| {
        let Ok(mut s) = s.try_borrow_mut() else { return };
        let Some(s) = s.as_mut() else { return };
        let (version, strokes, tool) = {
            let ink = INK.lock();
            if s.shown == Some(ink.version) {
                return;
            }
            (ink.version, ink.strokes.clone(), ink.tool)
        };
        s.shown = Some(version);
        let (bx, by) = (s.bounds.x as f32, s.bounds.y as f32);
        let (w, h) = (s.picture.w, s.picture.h);
        // Only strokes that changed are turned into masks again.
        s.cache.truncate(strokes.len());
        for (i, st) in strokes.iter().enumerate() {
            if s.cache.get(i).is_some_and(|(c, _)| c == st) {
                continue;
            }
            let m = ink::masks(std::slice::from_ref(st), |x, y| (x - bx, y - by), 1.0, w, h).pop();
            if i < s.cache.len() {
                s.cache[i] = (st.clone(), m);
            } else {
                s.cache.push((st.clone(), m));
            }
        }
        let pixels = s.picture.pixels();
        // Invisible, but there: premultiplied black at alpha 1.
        for px in pixels.chunks_exact_mut(4) {
            px.copy_from_slice(&[0, 0, 0, 1]);
        }
        let (r, g, b) = ink::COLOR;
        for m in s.cache.iter().filter_map(|(_, m)| m.as_ref()) {
            blend_mask(pixels, w, h, m.x, m.y, m.w, m.h, &m.data, (r, g, b), 255);
        }
        if let Some(fonts) = &s.fonts {
            draw_hint(pixels, w, h, fonts, tool);
        }
        s.picture.show(s.hwnd, &s.bounds);
    });
}

/// Blends `color` at `alpha` through a coverage mask, premultiplied BGRA.
#[allow(clippy::too_many_arguments)]
fn blend_mask(
    pixels: &mut [u8],
    w: usize,
    h: usize,
    x: i64,
    y: i64,
    mw: usize,
    mh: usize,
    mask: &[u8],
    (r, g, b): (u8, u8, u8),
    alpha: u8,
) {
    for my in 0..mh {
        let py = y + my as i64;
        if py < 0 || py >= h as i64 {
            continue;
        }
        for mx in 0..mw {
            let px = x + mx as i64;
            if px < 0 || px >= w as i64 {
                continue;
            }
            let c = mask[my * mw + mx] as u32 * alpha as u32 / 255;
            if c == 0 {
                continue;
            }
            let i = (py as usize * w + px as usize) * 4;
            let p = &mut pixels[i..i + 4];
            let keep = 255 - c;
            p[0] = ((b as u32 * c + p[0] as u32 * keep) / 255) as u8;
            p[1] = ((g as u32 * c + p[1] as u32 * keep) / 255) as u8;
            p[2] = ((r as u32 * c + p[2] as u32 * keep) / 255) as u8;
            p[3] = (c + p[3] as u32 * keep / 255).min(255) as u8;
        }
    }
}

/// The keys, in a dark pill at the top of the screen (the user sees it, the
/// video doesn't).
fn draw_hint(pixels: &mut [u8], w: usize, h: usize, fonts: &Fonts, tool: Tool) {
    let px = (h as f32 / 1080.0 * 17.0).clamp(12.0, 30.0);
    let pad = (px * 0.8).round() as usize;
    let gap = (px * 1.1).round() as usize;
    let tool_part = |n: u32, t: Tool| (format!("{n} {}", t.label()), Some(t));
    let parts: [(String, Option<Tool>); 7] = [
        ("Drawing".into(), None),
        tool_part(1, Tool::Pen),
        tool_part(2, Tool::Ellipse),
        tool_part(3, Tool::Arrow),
        ("Ctrl+Z Undo".into(), None),
        ("Del Clear".into(), None),
        ("Esc Done".into(), None),
    ];
    let masks: Vec<_> = parts.iter().map(|(t, _)| fonts.render(t, px)).collect();
    let text_w: usize = masks.iter().map(|m| m.w).sum::<usize>() + gap * (masks.len() - 1);
    let line_h = masks.iter().map(|m| m.h).max().unwrap_or(1);
    let (bw, bh) = (text_w + pad * 2, line_h + pad);
    if bw >= w || bh * 4 >= h {
        return;
    }
    let bx = (w - bw) / 2;
    let by = (h as f32 * 0.03).round() as usize;
    // Rounded dark background.
    let radius = bh as f32 / 2.0;
    let mut bg = vec![0u8; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            let cx = (x as f32 + 0.5).clamp(radius, bw as f32 - radius);
            let cy = bh as f32 / 2.0;
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            bg[y * bw + x] = ((radius - d + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
    blend_mask(pixels, w, h, bx as i64, by as i64, bw, bh, &bg, (24, 24, 27), 215);
    let mut x = bx + pad;
    for ((_, t), m) in parts.iter().zip(&masks) {
        let color = match t {
            Some(t) if *t == tool => ink::COLOR,
            Some(_) => (200, 200, 205),
            None => (255, 255, 255),
        };
        let y = by + (bh - m.h) / 2;
        blend_mask(pixels, w, h, x as i64, y as i64, m.w, m.h, &m.data, color, 255);
        x += m.w + gap;
    }
}

/// The window's picture (premultiplied BGRA, top-down).
struct Picture {
    w: usize,
    h: usize,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Picture {
    fn new(w: usize, h: usize) -> Result<Self, String> {
        unsafe {
            let dc = CreateCompatibleDC(None);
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
            match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) if !bits.is_null() => {
                    let old = SelectObject(dc, bitmap.into());
                    Ok(Self { w, h, dc, bitmap, old, bits: bits.cast() })
                }
                _ => {
                    let _ = DeleteDC(dc);
                    Err("couldn't make the picture".into())
                }
            }
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.w * self.h * 4) }
    }

    fn show(&self, hwnd: HWND, bounds: &Bounds) {
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let size = SIZE { cx: self.w as i32, cy: self.h as i32 };
            let at = POINT { x: bounds.x, y: bounds.y };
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
                log::warn!("drawing: draw failed: {e}");
            }
        }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
