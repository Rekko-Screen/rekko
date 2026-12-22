//! Drawing on the screen while recording, on Linux and macOS: a see-through
//! window over the recorded screen (the `draw` view) that takes the mouse,
//! so dragging draws pen lines, circles or arrows.
//!
//! The strokes are kept in `ink::INK`, in the screen's units, and the
//! recorder draws them into the video itself, as on Windows. On macOS the
//! window is left out of screen pictures; on X11 the recorder's strokes land
//! on the window's own, at the same place.
//!
//! Keys (the window has the keyboard while drawing is on): 1 or P pen,
//! 2 or C circle, 3 or A arrow, Ctrl+Z or Backspace undo, Delete wipes, Esc
//! (or the drawing shortcut again) leaves. Leaving wipes the drawing.

use std::sync::OnceLock;

use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};

use crate::ink::{self, Stroke, Tool, INK};
use crate::platform::os;
use crate::recorder::SourceSel;

const LABEL: &str = "draw";

static APP: OnceLock<AppHandle> = OnceLock::new();
/// The screen the drawing window covers: x, y, width, height in the window
/// system's units (points on macOS, pixels on X11).
static SCREEN: Mutex<Option<(f64, f64, f64, f64)>> = Mutex::new(None);
/// One open or close at a time.
static SERIAL: Mutex<()> = Mutex::new(());

pub fn init(app: AppHandle) {
    let _ = APP.set(app);
}

/// The screen being recorded (a window's screen for a window).
fn screen_of(source: Option<&SourceSel>) -> Option<(f64, f64, f64, f64)> {
    let all = xcap::Monitor::all().ok()?;
    let by_id = |id: &str| all.iter().find(|m| m.id().ok().map(|i| i.to_string()).as_deref() == Some(id)).cloned();
    let m = match source {
        Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => by_id(id),
        Some(SourceSel::Window { id }) => xcap::Window::all()
            .ok()?
            .into_iter()
            .find(|w| w.id().ok().map(|i| i.to_string()).as_deref() == Some(id.as_str()))
            .and_then(|w| w.current_monitor().ok()),
        None => None,
    }
    .or_else(|| all.iter().find(|m| m.is_primary().unwrap_or(false)).cloned())
    .or_else(|| all.first().cloned())?;
    Some((m.x().ok()? as f64, m.y().ok()? as f64, m.width().ok()? as f64, m.height().ok()? as f64))
}

/// Drawing works where Rekko can put a window over the screen (not on Wayland).
pub fn supported() -> bool {
    !os::is_wayland()
}

/// Opens the drawing window over the recorded screen, or closes it when it
/// is open. Returns whether drawing is now on.
pub fn toggle(source: Option<&SourceSel>) -> bool {
    let _serial = SERIAL.lock();
    let Some(app) = APP.get() else { return false };
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.destroy();
        INK.lock().set_active(false);
        *SCREEN.lock() = None;
        log::info!("drawing off");
        return false;
    }
    if !supported() {
        return false;
    }
    let Some((x, y, w, h)) = screen_of(source) else {
        log::warn!("drawing: no screen to draw on");
        return false;
    };
    let mac = cfg!(target_os = "macos");
    let b = tauri::WebviewWindowBuilder::new(app, LABEL, tauri::WebviewUrl::App("index.html?view=draw".into()))
        .initialization_script("window.__REKKO_VIEW = 'draw';")
        .title("Rekko drawing")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(true)
        .focused(true)
        .visible(false)
        // macOS: left out of screen pictures (the recorder draws the strokes).
        .content_protected(true);
    let win = match b.build() {
        Ok(win) => win,
        Err(e) => {
            log::warn!("drawing window: {e}");
            return false;
        }
    };
    if mac {
        let _ = win.set_size(tauri::LogicalSize::new(w, h));
        let _ = win.set_position(tauri::LogicalPosition::new(x, y));
    } else {
        let _ = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32));
        let _ = win.set_position(tauri::PhysicalPosition::new(x as i32, y as i32));
    }
    let _ = win.show();
    let _ = win.set_focus();
    *SCREEN.lock() = Some((x, y, w, h));
    INK.lock().set_active(true);
    log::info!("drawing on");
    true
}

/// Closes the drawing window if it is open (when the recording stops).
pub fn close() {
    let _serial = SERIAL.lock();
    if let Some(w) = APP.get().and_then(|a| a.get_webview_window(LABEL)) {
        let _ = w.destroy();
    }
    *SCREEN.lock() = None;
    INK.lock().set_active(false);
}

/// The page's units (CSS pixels from the window's top-left) in the screen's.
fn to_screen(x: f64, y: f64) -> Option<(f32, f32)> {
    let (sx, sy, _, _) = (*SCREEN.lock())?;
    let scale = if cfg!(target_os = "macos") {
        1.0
    } else {
        APP.get().and_then(|a| a.get_webview_window(LABEL)).and_then(|w| w.scale_factor().ok()).unwrap_or(1.0)
    };
    Some(((sx + x * scale) as f32, (sy + y * scale) as f32))
}

/// One stroke as the drawing window has it: its tool and its points in
/// the page (CSS pixels from its top-left).
#[derive(serde::Deserialize)]
pub struct PageStroke {
    tool: Tool,
    points: Vec<(f64, f64)>,
}

/// The whole drawing as it stands in the window (sent after each change).
#[tauri::command]
pub fn draw_set(strokes: Vec<PageStroke>) {
    let Some((_, _, _, h)) = *SCREEN.lock() else { return };
    let width = ink::line_width(h as u32);
    let strokes: Vec<Stroke> = strokes
        .into_iter()
        .filter_map(|s| {
            let points: Vec<(f32, f32)> = s.points.iter().filter_map(|&(x, y)| to_screen(x, y)).collect();
            (!points.is_empty()).then_some(Stroke { tool: s.tool, points, width })
        })
        .collect();
    INK.lock().replace(strokes);
}

/// A key in the drawing window: "pen", "circle", "arrow" or "close".
/// Returns the tool now in use. (Undo and wiping change the drawing, which
/// the window sends with `draw_set`.)
#[tauri::command]
pub fn draw_key(key: String) -> Tool {
    match key.as_str() {
        "pen" => INK.lock().set_tool(Tool::Pen),
        "circle" => INK.lock().set_tool(Tool::Ellipse),
        "arrow" => INK.lock().set_tool(Tool::Arrow),
        "close" => {
            // The window can't destroy itself from its own command.
            std::thread::spawn(|| {
                close();
                if let Some(app) = APP.get() {
                    let _ = app.emit("drawing", false);
                }
                log::info!("drawing off");
            });
        }
        _ => {}
    }
    INK.lock().tool
}

/// The line width the page draws with, in its own units (CSS pixels).
#[tauri::command]
pub fn draw_line_width() -> f32 {
    let Some((_, _, _, h)) = *SCREEN.lock() else { return 6.0 };
    let scale = if cfg!(target_os = "macos") {
        1.0
    } else {
        APP.get().and_then(|a| a.get_webview_window(LABEL)).and_then(|w| w.scale_factor().ok()).unwrap_or(1.0)
    };
    (ink::line_width(h as u32) as f64 / scale) as f32
}
