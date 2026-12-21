//! The countdown before a recording on Linux and macOS: the number in a
//! small window in the middle of the recorded screen (the `countdown` view),
//! closed at zero, before anything is written.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};

use crate::recorder::SourceSel;

const SIDE: f64 = 220.0;

/// Where the recorded screen is (x, y, width, height in the window system's units).
fn screen_of(source: Option<&SourceSel>) -> Option<(f64, f64, f64, f64)> {
    let all = xcap::Monitor::all().ok()?;
    let id = match source {
        Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => Some(id.clone()),
        _ => None,
    };
    let m = match id {
        Some(id) => all.iter().find(|m| m.id().ok().map(|i| i.to_string()).as_deref() == Some(id.as_str())).cloned(),
        None => all.iter().find(|m| m.is_primary().unwrap_or(false)).cloned(),
    }
    .or_else(|| all.first().cloned())?;
    Some((m.x().ok()? as f64, m.y().ok()? as f64, m.width().ok()? as f64, m.height().ok()? as f64))
}

/// Counts `secs` down, calling `on_tick` with each number and `at_zero` at
/// zero. False, without `at_zero`, when `cancel` is set first.
pub fn run(
    app: &AppHandle,
    secs: u32,
    source: Option<&SourceSel>,
    cancel: &AtomicBool,
    mut on_tick: impl FnMut(u32),
    at_zero: impl FnOnce(),
) -> bool {
    let window = screen_of(source).and_then(|(x, y, w, h)| {
        let init = format!("window.__REKKO_VIEW = 'countdown'; window.__REKKO_COUNT = {secs};");
        tauri::WebviewWindowBuilder::new(app, "countdown", tauri::WebviewUrl::App("index.html?view=countdown".into()))
            .initialization_script(&init)
            .title("Rekko countdown")
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .focused(false)
            .position(x + (w - SIDE) / 2.0, y + (h - SIDE) / 2.0)
            .inner_size(SIDE, SIDE)
            .build()
            .map_err(|e| log::warn!("countdown window: {e}"))
            .ok()
    });
    let start = Instant::now();
    let mut done = true;
    for (i, n) in (1..=secs).rev().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            done = false;
            break;
        }
        on_tick(n);
        let _ = app.emit_to("countdown", "countdown", n);
        let until = start + Duration::from_secs(i as u64 + 1);
        while Instant::now() < until {
            if cancel.load(Ordering::SeqCst) {
                done = false;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !done {
            break;
        }
    }
    if let Some(w) = window.and_then(|w| app.get_webview_window(w.label())) {
        let _ = w.destroy();
    }
    if done {
        // The window is gone from the screen before writing starts.
        std::thread::sleep(Duration::from_millis(120));
        at_zero();
    }
    done
}
