//! The extras drawn into the video while recording: the camera layouts,
//! the on-screen drawing, the highlighted cursor with its click ripples and
//! the shortcut captions. Also keeps the log of what happened (clicks,
//! typing, shortcuts, layout and bubble changes) for the editing pass.
//!
//! Positions arrive in desktop pixels (the mouse hook, the cursor, the
//! drawing) and are moved into the recorded picture with the recorded
//! source's place on the desktop, which is looked up again every quarter
//! second (a recorded window can move).

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, HMONITOR, MONITORINFO};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, GetObjectW, ReleaseDC, SelectObject, BITMAP,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, GetCursorInfo, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetIconInfo, GetWindowThreadProcessId, CURSORINFO,
    CURSOR_SHOWING, DI_NORMAL, GUITHREADINFO, HCURSOR, HICON, ICONINFO,
};

use crate::compose::{self, Layout, Nv12};
use crate::effects::Effects;
use crate::events::{BubbleAt, EventLog};
use crate::framing::Area;
use crate::input_hook::Input;
use crate::ink::{self, InkMask};
use crate::keys::{self, KeyFeed, Press};
use crate::nv12::Matrix;
use crate::overlay::Placement;
use crate::paint::{Canvas, Yuv};
use crate::recorder::{parse_handle, SourceSel};
use crate::text::Fonts;

/// How often the recorded source's place on the desktop is looked up.
const ORIGIN_EVERY: Duration = Duration::from_millis(250);

/// From desktop pixels to pixels of the recorded picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geom {
    pub ox: f64,
    pub oy: f64,
    pub sx: f64,
    pub sy: f64,
    pub w: u32,
    pub h: u32,
}

impl Geom {
    /// `origin`: the captured frame's top-left on the desktop; `region`: the
    /// recorded part of the frame; `w × h`: the video size.
    pub fn new(origin: (i32, i32), region: Area, w: u32, h: u32) -> Option<Geom> {
        (region.width > 0 && region.height > 0).then(|| Geom {
            ox: origin.0 as f64 + region.x as f64,
            oy: origin.1 as f64 + region.y as f64,
            sx: w as f64 / region.width as f64,
            sy: h as f64 / region.height as f64,
            w,
            h,
        })
    }

    pub fn map(&self, x: f64, y: f64) -> (f32, f32) {
        (((x - self.ox) * self.sx) as f32, ((y - self.oy) * self.sy) as f32)
    }

    pub fn inside(&self, p: (f32, f32)) -> bool {
        p.0 >= 0.0 && p.1 >= 0.0 && p.0 < self.w as f32 && p.1 < self.h as f32
    }

    /// Share (0 to 1) of the picture.
    pub fn share(&self, p: (f32, f32)) -> (f32, f32) {
        (p.0 / self.w.max(1) as f32, p.1 / self.h.max(1) as f32)
    }
}

/// The camera picture as NV12, made once per camera picture.
pub struct CamFrame {
    pub seq: u64,
    pub data: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

struct State {
    layout: Layout,
    framing: Option<(Area, u32, u32)>,
    origin: Option<(i32, i32)>,
    origin_at: Option<Instant>,
    /// Cursor in picture pixels.
    cursor: Option<(f32, f32)>,
    /// Click ripples: when, where (picture pixels), right button.
    ripples: Vec<(Instant, f32, f32, bool)>,
    /// Shortcut captions; times in ms since `epoch`.
    keys: KeyFeed,
    epoch: Instant,
}

impl State {
    fn geom(&self) -> Option<Geom> {
        let (region, w, h) = self.framing?;
        Geom::new(self.origin?, region, w, h)
    }
}

/// Frame size, layout and where the source sits (the ink is drawn again when one changes).
type InkKey = (u32, u32, Layout, (i64, i64, i64, i64));

#[derive(Default)]
struct InkCache {
    /// Ink version, then frame size, layout and where the source sits.
    version: u64,
    key: Option<InkKey>,
    /// Each stroke with its mask, so only a changed stroke is drawn again.
    strokes: Vec<(ink::Stroke, Vec<InkMask>)>,
    masks: Arc<Vec<InkMask>>,
}

/// What to draw over one frame, already placed in it.
#[derive(Default)]
pub struct Extras {
    ink: Arc<Vec<InkMask>>,
    /// Cursor and its size factor.
    cursor: Option<(f32, f32, f32)>,
    /// Ripple position, age, size factor, right button.
    ripples: Vec<(f32, f32, u64, f32, bool)>,
    keys: Option<(String, u64)>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.ink.is_empty() && self.cursor.is_none() && self.ripples.is_empty() && self.keys.is_none()
    }
}

pub struct Live {
    pub effects: Effects,
    /// A camera is recorded (layouts need one).
    camera: bool,
    source: Option<SourceSel>,
    fonts: Option<Arc<Fonts>>,
    state: Mutex<State>,
    log: Mutex<EventLog>,
    ink: Mutex<InkCache>,
    cam: Mutex<Option<Arc<CamFrame>>>,
    /// The smooth cursor: the pointer's path and pictures are logged.
    pointer: Mutex<PointerWatch>,
}

/// The pointer pictures seen so far, by their handle.
#[derive(Default)]
struct PointerWatch {
    on: bool,
    handles: Vec<isize>,
}

/// Most pointer pictures kept for one recording.
const MAX_POINTER_SHAPES: usize = 48;
/// Windows' Enter key.
const VK_ENTER: u32 = 0x0D;

impl Live {
    /// What is recorded (None: the main screen).
    pub fn source(&self) -> Option<&SourceSel> {
        self.source.as_ref()
    }

    pub fn new(effects: Effects, camera: bool, source: Option<SourceSel>) -> Live {
        let fonts = if effects.keys_live() { Fonts::system() } else { None };
        if effects.keys_live() && fonts.is_none() {
            log::warn!("no system font found: shortcuts are not shown");
        }
        Live {
            effects,
            camera,
            source,
            fonts,
            state: Mutex::new(State {
                layout: Layout::Screen,
                framing: None,
                origin: None,
                origin_at: None,
                cursor: None,
                ripples: Vec::new(),
                keys: KeyFeed::default(),
                epoch: Instant::now(),
            }),
            log: Mutex::new(EventLog::default()),
            ink: Mutex::new(InkCache::default()),
            cam: Mutex::new(None),
            pointer: Mutex::new(PointerWatch::default()),
        }
    }

    /// The pointer is left out of the picture and logged for the smooth cursor.
    pub fn watch_pointer(&self) {
        self.pointer.lock().on = true;
    }

    /// Where the mouse is, as shares of the picture (for the screen watch).
    pub fn pointer_share(&self) -> Option<(f32, f32)> {
        let s = self.state.lock();
        let g = s.geom()?;
        s.cursor.map(|p| g.share(p))
    }

    /// Notes the pointer at `t` (recording ms), at `at` on the desktop (now
    /// if None), with its picture.
    fn log_pointer(&self, t: u64, at: Option<(i32, i32)>) {
        if !self.pointer.lock().on {
            return;
        }
        let Some(g) = self.state.lock().geom() else { return };
        let mut ci = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        let ok = unsafe { GetCursorInfo(&mut ci) }.is_ok();
        let pos = at.unwrap_or((ci.ptScreenPos.x, ci.ptScreenPos.y));
        let showing = ok && (ci.flags.0 & CURSOR_SHOWING.0) != 0 && !ci.hCursor.is_invalid();
        let (x, y) = g.share(g.map(pos.0 as f64, pos.1 as f64));
        let shape = if showing { self.shape_index(ci.hCursor) } else { u16::MAX };
        let mut log = self.log.lock();
        if log.pointer_scale <= 0.0 {
            log.pointer_scale = g.sx as f32;
        }
        log.pointer(t, x, y, shape);
    }

    /// The index of the pointer picture `h` in the log, read the first time
    /// it is seen. `u16::MAX` if it can't be read.
    fn shape_index(&self, h: HCURSOR) -> u16 {
        let key = h.0 as isize;
        {
            let w = self.pointer.lock();
            if let Some(i) = w.handles.iter().position(|&k| k == key) {
                return i as u16;
            }
            if w.handles.len() >= MAX_POINTER_SHAPES {
                return 0;
            }
        }
        let Some(shape) = (unsafe { pointer_picture(h) }) else { return u16::MAX };
        let mut w = self.pointer.lock();
        let mut log = self.log.lock();
        // The log and the handles stay in step (both start empty).
        if log.pointer_shapes.len() != w.handles.len() {
            log.pointer_shapes.truncate(w.handles.len());
            w.handles.truncate(log.pointer_shapes.len());
        }
        w.handles.push(key);
        log.pointer_shapes.push(shape);
        (w.handles.len() - 1) as u16
    }

    /// Anything drawn over the frames, so a still screen must be redrawn.
    pub fn redraws(&self) -> bool {
        self.effects.draws_live()
    }

    /// The recorded part of the captured frame and the video size.
    pub fn set_framing(&self, region: Area, w: u32, h: u32) {
        self.state.lock().framing = Some((region, w, h));
    }

    pub fn layout(&self) -> Layout {
        if self.camera {
            self.state.lock().layout
        } else {
            Layout::Screen
        }
    }

    /// The recording started (the countdown reached zero): the log begins.
    pub fn begin(&self) {
        let layout = self.layout();
        let mut log = self.log.lock();
        *log = EventLog::default();
        log.layout(0, layout);
    }

    /// A copy of the log so far (kept on disk while recording, in case
    /// Rekko closes before the end).
    pub fn snapshot_log(&self) -> EventLog {
        self.log.lock().clone()
    }

    pub fn take_log(&self) -> EventLog {
        std::mem::take(&mut *self.log.lock())
    }

    /// Notes where the camera bubble is (or that there is none).
    pub fn bubble(&self, rec_ms: Option<u64>, place: Option<Placement>) {
        if let Some(t) = rec_ms {
            self.log.lock().bubble_at(t, place.map(|p| BubbleAt { t, x: p.x, y: p.y, d: p.d }));
        }
    }

    /// The camera shows the person alone (silhouette): the editing keeps
    /// the portrait frame.
    pub fn silhouette(&self) {
        self.log.lock().silhouette = true;
    }

    /// The camera picture as NV12, converted again only when it changed.
    /// A silhouette is set on a dark backdrop (the full-camera layouts have
    /// nothing else behind the person).
    pub fn camera_frame(&self, picture: &crate::camera::Picture, m: Matrix) -> Option<Arc<CamFrame>> {
        let mut cache = self.cam.lock();
        if let Some(c) = cache.as_ref() {
            if c.seq == picture.seq {
                return Some(c.clone());
            }
        }
        let (w, h) = (picture.width & !1, picture.height & !1);
        if w < 2 || h < 2 || picture.bgra.len() < picture.width * picture.height * 4 {
            return None;
        }
        let mut data = vec![0u8; w * h * 3 / 2];
        let flat;
        let bgra = if picture.cutout {
            flat = on_backdrop(&picture.bgra);
            &flat
        } else {
            &picture.bgra
        };
        crate::nv12::bgra_to_nv12(bgra, picture.width * 4, picture.width, picture.height, w, h, &mut data, m);
        let frame = Arc::new(CamFrame { seq: picture.seq, data, w, h });
        *cache = Some(frame.clone());
        Some(frame)
    }

    // -- input --------------------------------------------------------------

    /// Looks up where the recorded source is on the desktop (now and then).
    fn refresh_origin(&self) {
        let due = self.state.lock().origin_at.is_none_or(|t| t.elapsed() >= ORIGIN_EVERY);
        if !due {
            return;
        }
        let origin = self.source.as_ref().and_then(source_origin);
        let mut s = self.state.lock();
        s.origin_at = Some(Instant::now());
        if origin.is_some() {
            s.origin = origin;
        }
    }

    /// Handles one input (or a timer tick, `None`). `rec_ms`: the time on
    /// the recording's timeline, None while it isn't writing (paused,
    /// counting down).
    pub fn on_input(&self, input: Option<(Instant, Input)>, rec_ms: Option<u64>) {
        let drawing = ink::INK.lock().active;
        match input {
            None => {
                self.refresh_origin();
                let cursor = cursor_pos();
                let mut s = self.state.lock();
                let Some(g) = s.geom() else { return };
                let p = cursor.map(|c| g.map(c.0 as f64, c.1 as f64)).filter(|p| g.inside(*p));
                s.cursor = p;
                s.ripples.retain(|r| r.0.elapsed() < Duration::from_millis(compose::RIPPLE_MS));
                drop(s);
                if let (Some(t), Some(p)) = (rec_ms, p) {
                    let (x, y) = g.share(p);
                    self.log.lock().mouse(t, x, y);
                }
                if let Some(t) = rec_ms {
                    self.log_pointer(t, None);
                }
            }
            Some((_, Input::Move { x, y })) => {
                if let Some(t) = rec_ms {
                    self.log_pointer(t, Some((x, y)));
                }
            }
            Some((_, Input::Wheel)) => {
                if let Some(t) = rec_ms {
                    self.log.lock().wheel(t);
                }
            }
            Some((at, Input::Click { x, y, right })) => {
                if drawing {
                    return;
                }
                let mut s = self.state.lock();
                let Some(g) = s.geom() else { return };
                let p = g.map(x as f64, y as f64);
                if !g.inside(p) {
                    return;
                }
                if self.effects.click_ripples() {
                    s.ripples.push((at, p.0, p.1, right));
                    if s.ripples.len() > 16 {
                        s.ripples.remove(0);
                    }
                }
                drop(s);
                if let Some(t) = rec_ms {
                    let (sx, sy) = g.share(p);
                    self.log.lock().click(t, sx, sy, right);
                }
            }
            Some((at, Input::Key { code, mods })) => {
                if drawing {
                    return;
                }
                if code == VK_ENTER && !mods.ctrl && !mods.alt && !mods.win {
                    if let Some(t) = rec_ms {
                        self.log.lock().enter(t);
                    }
                }
                match keys::press(code, mods) {
                    Press::Shortcut(label) => {
                        if !self.effects.keystrokes || keys::is_hidden(&label) {
                            return;
                        }
                        if self.effects.keys_live() {
                            let mut s = self.state.lock();
                            let ms = at.saturating_duration_since(s.epoch).as_millis() as u64;
                            s.keys.push(ms, &label);
                        }
                        if let Some(t) = rec_ms {
                            self.log.lock().shortcut(t, label);
                        }
                    }
                    Press::Typing => {
                        let Some(t) = rec_ms else { return };
                        let g = self.state.lock().geom();
                        let Some(g) = g else { return };
                        // Where the typing happens: the text cursor, else the mouse.
                        let at = caret_pos().or_else(cursor_pos);
                        let Some(p) = at.map(|c| g.map(c.0 as f64, c.1 as f64)).filter(|p| g.inside(*p)) else {
                            return;
                        };
                        let (x, y) = g.share(p);
                        self.log.lock().typing(t, x, y);
                    }
                    Press::Ignore => {}
                }
            }
        }
    }

    // -- drawing ------------------------------------------------------------

    /// What to draw over a `w × h` frame in `layout`, placed in it.
    pub fn extras(&self, w: u32, h: u32, layout: Layout) -> Extras {
        let (wu, hu) = (w as usize, h as usize);
        // The screen picture's place in the frame.
        let rect = compose::screen_rect(layout, wu, hu, wu, hu);
        let crop = (0.0, 0.0, w as f32, h as f32);
        let place = |x: f32, y: f32| rect.and_then(|r| compose::map_point(r, crop, x, y));
        let unit = compose::unit(wu, hu);
        let mut out = Extras::default();
        let s = self.state.lock();
        let now = Instant::now();
        let drawing = self.effects.drawing && !ink::INK.lock().strokes.is_empty();
        if self.effects.cursor_highlight && !ink::INK.lock().active {
            if let Some(c) = s.cursor.filter(|_| self.effects.cursor_circle()) {
                out.cursor = place(c.0, c.1).map(|(x, y, k)| (x, y, unit * k.max(0.4)));
            }
            for r in &s.ripples {
                let age = now.saturating_duration_since(r.0).as_millis() as u64;
                if let Some((x, y, k)) = place(r.1, r.2) {
                    out.ripples.push((x, y, age, unit * k.max(0.4), r.3));
                }
            }
        }
        if self.effects.keys_live() && self.fonts.is_some() {
            let t = now.saturating_duration_since(s.epoch).as_millis() as u64;
            out.keys = s.keys.line(t, compose::KEY_SHOW_MS);
        }
        let geom = s.geom();
        drop(s);
        if drawing {
            if let (Some(g), Some(r)) = (geom, rect) {
                out.ink = self.ink_masks(g, w, h, layout, r);
            }
        }
        out
    }

    /// The drawing as masks for this frame, made again only when the
    /// drawing, the frame or where the source sits changed.
    fn ink_masks(&self, g: Geom, w: u32, h: u32, layout: Layout, rect: (usize, usize, usize, usize)) -> Arc<Vec<InkMask>> {
        let place_key = ((g.ox * 4.0) as i64, (g.oy * 4.0) as i64, (g.sx * 1000.0) as i64, (g.sy * 1000.0) as i64);
        let key = Some((w, h, layout, place_key));
        let version = ink::INK.lock().version;
        let mut cache = self.ink.lock();
        if cache.key == key && cache.version == version {
            return cache.masks.clone();
        }
        if cache.key != key {
            cache.strokes.clear();
        }
        let strokes = ink::INK.lock().strokes.clone();
        let k = rect.2 as f32 / w.max(1) as f32;
        let map = |x: f32, y: f32| {
            let p = g.map(x as f64, y as f64);
            (rect.0 as f32 + p.0 * k, rect.1 as f32 + p.1 * rect.3 as f32 / h.max(1) as f32)
        };
        let old = std::mem::take(&mut cache.strokes);
        let mut done = Vec::with_capacity(strokes.len());
        for (i, s) in strokes.into_iter().enumerate() {
            let m = match old.get(i) {
                Some((o, m)) if *o == s => m.clone(),
                _ => ink::masks(std::slice::from_ref(&s), map, g.sx as f32 * k, w as usize, h as usize),
            };
            done.push((s, m));
        }
        let masks = Arc::new(done.iter().flat_map(|d| d.1.iter().cloned()).collect::<Vec<_>>());
        cache.strokes = done;
        cache.version = version;
        cache.key = key;
        cache.masks = masks.clone();
        masks
    }

    /// Draws what goes under the camera bubble: the drawing, the cursor
    /// halo and the click ripples.
    pub fn draw_under(&self, extras: &Extras, d: &mut [u8], w: u32, h: u32) {
        let Some(mut canvas) = Canvas::new(d, w as usize, h as usize) else { return };
        let m = Matrix::for_height(h);
        if !extras.ink.is_empty() {
            let red = Yuv::rgb(m, ink::COLOR.0, ink::COLOR.1, ink::COLOR.2);
            for k in extras.ink.iter() {
                canvas.mask(k.x, k.y, &k.data, k.w, k.h, red, 1.0);
            }
        }
        let color = self.effects.cursor_rgb();
        for &(x, y, age, size, right) in &extras.ripples {
            compose::draw_ripple(&mut canvas, x, y, age, size, right, color, m);
        }
        if let Some((x, y, size)) = extras.cursor {
            compose::draw_halo(&mut canvas, x, y, size, color, m);
        }
    }

    /// Draws what goes over everything: the shortcut caption.
    pub fn draw_over(&self, extras: &Extras, d: &mut [u8], w: u32, h: u32) {
        let (Some((text, age)), Some(fonts)) = (&extras.keys, &self.fonts) else {
            return;
        };
        let Some(mut canvas) = Canvas::new(d, w as usize, h as usize) else {
            return;
        };
        compose::draw_keys(&mut canvas, fonts, text, *age, Matrix::for_height(h));
    }

    /// Draws the layout (screen and camera) into `d`.
    pub fn draw_layout(&self, d: &mut [u8], w: u32, h: u32, screen: &[u8], cam: Option<&CamFrame>, layout: Layout) {
        let Some(mut canvas) = Canvas::new(d, w as usize, h as usize) else { return };
        let crop = (0.0, 0.0, w as f32, h as f32);
        let screen = Nv12 { data: screen, w: w as usize, h: h as usize };
        let camera = cam.map(|c| Nv12 { data: &c.data, w: c.w, h: c.h });
        compose::draw_layout(&mut canvas, layout, Some((screen, crop)), camera, true, Matrix::for_height(h));
    }
}

// -- Windows lookups --------------------------------------------------------

fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

/// The text cursor of the window being typed in, on the desktop. Many
/// programs draw their own text cursor; then there is none.
fn caret_pos() -> Option<(i32, i32)> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return None;
        }
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.0.is_null() {
            return None;
        }
        let r = info.rcCaret;
        let mut p = POINT { x: r.left, y: r.bottom };
        ClientToScreen(info.hwndCaret, &mut p).ok().ok()?;
        Some((p.x, p.y))
    }
}

/// The captured frame's top-left corner on the desktop.
fn source_origin(source: &SourceSel) -> Option<(i32, i32)> {
    unsafe {
        match source {
            SourceSel::Monitor { id } | SourceSel::Area { monitor: id, .. } => {
                let monitor = HMONITOR(parse_handle(id).ok()? as *mut _);
                let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
                GetMonitorInfoW(monitor, &mut info).as_bool().then_some((info.rcMonitor.left, info.rcMonitor.top))
            }
            SourceSel::Window { id } => {
                let hwnd = HWND(parse_handle(id).ok()? as *mut _);
                let mut r = RECT::default();
                DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut r as *mut RECT as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                )
                .ok()?;
                Some((r.left, r.top))
            }
        }
    }
}

/// A cut-out BGRA picture laid over a dark grey backdrop, made opaque.
fn on_backdrop(bgra: &[u8]) -> Vec<u8> {
    const BACK: [u32; 3] = [0x22, 0x1e, 0x1e];
    let mut out = bgra.to_vec();
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * a + BACK[c] * (255 - a) + 127) / 255) as u8;
        }
        p[3] = 255;
    }
    out
}

/// The picture of pointer `h`: drawn on black and on white to find what is
/// see-through and what inverts (see `pointer::shape_from_pair`).
unsafe fn pointer_picture(h: HCURSOR) -> Option<crate::events::PointerShape> {
    let icon = HICON(h.0);
    let mut info = ICONINFO::default();
    GetIconInfo(icon, &mut info).ok()?;
    let free = |info: &ICONINFO| {
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmColor.0));
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(info.hbmMask.0));
        }
    };
    let colour = !info.hbmColor.is_invalid();
    let src = if colour { info.hbmColor } else { info.hbmMask };
    let mut bm = BITMAP::default();
    let got = GetObjectW(HGDIOBJ(src.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _));
    let (w, hgt) = (bm.bmWidth, if colour { bm.bmHeight } else { bm.bmHeight / 2 });
    if got == 0 || w <= 0 || hgt <= 0 || w > 256 || hgt > 256 {
        free(&info);
        return None;
    }
    let screen = GetDC(None);
    let dc = CreateCompatibleDC(Some(screen));
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -hgt,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let n = (w * hgt * 4) as usize;
    let mut drawn: Vec<Vec<u8>> = Vec::new();
    if let Ok(dib) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        for bg in [0u8, 255] {
            let buf = std::slice::from_raw_parts_mut(bits as *mut u8, n);
            buf.fill(bg);
            if DrawIconEx(dc, 0, 0, icon, w, hgt, 0, None, DI_NORMAL).is_err() {
                break;
            }
            let _ = GdiFlush();
            drawn.push(buf.to_vec());
        }
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, screen);
    free(&info);
    if drawn.len() != 2 {
        return None;
    }
    crate::pointer::shape_from_pair(&drawn[0], &drawn[1], w as u32, hgt as u32, info.xHotspot, info.yHotspot)
}
