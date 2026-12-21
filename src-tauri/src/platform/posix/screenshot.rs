//! Screenshots on Linux and macOS: one picture of a screen or window from
//! xcap, saved as a PNG and put on the clipboard.
//!
//! Picking an area freezes every screen, then shows each frozen picture,
//! dimmed, in a window of its own that covers that screen (the `snip` view),
//! where the area is dragged out.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::recorder::{unique_path, SourceSel};
use crate::snip::{self, Rect};

#[derive(Serialize, Clone, Debug)]
pub struct Shot {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

/// A picture: tightly packed RGBA rows.
struct Image {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

fn primary() -> Result<xcap::Monitor, String> {
    let all = xcap::Monitor::all().map_err(|e| format!("Couldn't list the screens: {e}"))?;
    let first = all.first().cloned();
    all.into_iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or(first)
        .ok_or_else(|| "No screen to capture.".into())
}

fn monitor(id: &str) -> Result<xcap::Monitor, String> {
    xcap::Monitor::all()
        .map_err(|e| format!("Couldn't list the screens: {e}"))?
        .into_iter()
        .find(|m| m.id().ok().map(|i| i.to_string()).as_deref() == Some(id))
        .ok_or_else(|| "That screen is no longer connected. Pick it again from the list.".into())
}

/// One picture of a screen, with the pointer drawn in when asked (X11 leaves
/// it out; macOS and Wayland screenshots are as the system gives them).
fn grab_monitor(m: &xcap::Monitor, cursor: bool) -> Result<Image, String> {
    let img = m.capture_image().map_err(|e| format!("Couldn't take the screenshot: {e}"))?;
    let (width, height) = (img.width(), img.height());
    let mut rgba = img.into_raw();
    use crate::platform::os;
    if cursor && os::capture::DRAWS_POINTER {
        if let Some(p) = os::cursor::Cursor::open().and_then(|mut c| c.read()) {
            super::draw_pointer(&p, m.x().unwrap_or(0), m.y().unwrap_or(0), &mut rgba, width, height);
        }
    }
    Ok(Image { width, height, rgba })
}

fn grab(source: Option<&SourceSel>, cursor: bool) -> Result<Image, String> {
    match source {
        None => grab_monitor(&primary()?, cursor),
        Some(SourceSel::Monitor { id }) => grab_monitor(&monitor(id)?, cursor),
        Some(SourceSel::Area { monitor: id, x, y, width, height }) => {
            let full = grab_monitor(&monitor(id)?, cursor)?;
            let area = snip::clamp(Rect { x: *x as i64, y: *y as i64, width: *width as i64, height: *height as i64 }, full.width, full.height).ok_or("The selected area is empty.")?;
            Ok(crop(&full, area))
        }
        Some(SourceSel::Window { id }) => {
            let w = xcap::Window::all()
                .map_err(|e| format!("Couldn't list the windows: {e}"))?
                .into_iter()
                .find(|w| w.id().ok().map(|i| i.to_string()).as_deref() == Some(id))
                .ok_or("That window is gone. Pick it again from the list.")?;
            let img = w.capture_image().map_err(|e| format!("Couldn't take the screenshot: {e}"))?;
            Ok(Image { width: img.width(), height: img.height(), rgba: img.into_raw() })
        }
    }
}

fn crop(img: &Image, (x, y, w, h): (u32, u32, u32, u32)) -> Image {
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * img.width + x) * 4) as usize;
        out.extend_from_slice(&img.rgba[start..start + (w * 4) as usize]);
    }
    Image { width: w, height: h, rgba: out }
}

fn save_png(img: &Image, dir: &str) -> Result<Shot, String> {
    let dir = Path::new(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("Can't create the folder {}: {e}", dir.display()))?;
    let path = unique_path(dir, "png");
    image::save_buffer_with_format(&path, &img.rgba, img.width, img.height, image::ExtendedColorType::Rgba8, image::ImageFormat::Png)
        .map_err(|e| format!("Couldn't save the screenshot: {e}"))?;
    let size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    log::info!("screenshot saved: {} ({}x{}, {size_bytes} bytes)", path.display(), img.width, img.height);
    // Ready to paste.
    let copied = arboard::Clipboard::new().and_then(|mut c| {
        c.set_image(arboard::ImageData { width: img.width as usize, height: img.height as usize, bytes: img.rgba.as_slice().into() })
    });
    if let Err(e) = copied {
        log::warn!("screenshot not copied: {e}");
    }
    Ok(Shot { path: path.to_string_lossy().into_owned(), width: img.width, height: img.height, size_bytes })
}

/// Saves a PNG of `source` (`None` = the primary screen) in `dir`.
pub fn take(source: Option<SourceSel>, cursor: bool, dir: &str) -> Result<Shot, String> {
    let image = grab(source.as_ref(), cursor)?;
    save_png(&image, dir)
}

// ---------------------------------------------------------------------------
// Area selection
// ---------------------------------------------------------------------------

/// Set while an area is being selected (one at a time).
static PICKING: AtomicBool = AtomicBool::new(false);
/// Where the snip windows send the area (screen index and rectangle), or None.
static ANSWER: parking_lot::Mutex<Option<mpsc::Sender<Option<(usize, Rect)>>>> = parking_lot::Mutex::new(None);

struct PickSlot;

impl PickSlot {
    fn claim() -> Result<Self, String> {
        if PICKING.swap(true, Ordering::SeqCst) {
            return Err("An area is already being selected.".into());
        }
        Ok(Self)
    }
}

impl Drop for PickSlot {
    fn drop(&mut self) {
        PICKING.store(false, Ordering::SeqCst);
        *ANSWER.lock() = None;
    }
}

struct Frozen {
    image: Image,
    monitor: String,
}

/// The snip window's answer: the area in the screen's pixels, or none (cancelled).
#[derive(serde::Deserialize, Debug)]
pub struct SnipRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[tauri::command]
pub fn snip_done(screen: usize, rect: Option<SnipRect>) {
    if let Some(tx) = ANSWER.lock().as_ref() {
        let _ = tx.send(rect.map(|r| (screen, Rect { x: r.x.round() as i64, y: r.y.round() as i64, width: r.width.round() as i64, height: r.height.round() as i64 })));
    }
}

/// Freezes every screen and lets the user drag out an area on one of them.
async fn pick_area(app: AppHandle, cursor: bool) -> Result<Option<(Frozen, Rect)>, String> {
    let slot = PickSlot::claim()?;
    let (frozen, places) = tauri::async_runtime::spawn_blocking(move || {
        let monitors = xcap::Monitor::all().map_err(|e| format!("Couldn't list the screens: {e}"))?;
        let mut frozen = Vec::new();
        let mut places = Vec::new();
        for m in monitors {
            match grab_monitor(&m, cursor) {
                Ok(image) => {
                    places.push((m.x().unwrap_or(0), m.y().unwrap_or(0), m.width().unwrap_or(800), m.height().unwrap_or(600)));
                    frozen.push(Frozen { image, monitor: m.id().map(|i| i.to_string()).unwrap_or_default() });
                }
                Err(e) => log::warn!("area selection: a screen couldn't be captured: {e}"),
            }
        }
        if frozen.is_empty() {
            return Err("No screen to capture.".to_string());
        }
        Ok((frozen, places))
    })
    .await
    .map_err(|e| e.to_string())??;

    let (tx, rx) = mpsc::channel();
    *ANSWER.lock() = Some(tx);
    let dir = std::env::temp_dir().join("Rekko").join("snip");
    let _ = std::fs::create_dir_all(&dir);
    let mut labels = Vec::new();
    for (i, (f, &(x, y, w, h))) in frozen.iter().zip(places.iter()).enumerate() {
        let file = dir.join(format!("screen-{}-{i}.png", std::process::id()));
        let saved = image::save_buffer_with_format(&file, &f.image.rgba, f.image.width, f.image.height, image::ExtendedColorType::Rgba8, image::ImageFormat::Png);
        if let Err(e) = saved {
            log::warn!("area selection: {e}");
            continue;
        }
        let _ = app.asset_protocol_scope().allow_file(&file);
        let label = format!("snip-{i}");
        let init = format!(
            "window.__REKKO_VIEW = 'snip'; window.__REKKO_SNIP = {};",
            serde_json::json!({ "screen": i, "file": file.to_string_lossy(), "width": f.image.width, "height": f.image.height })
        );
        let made = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App("index.html?view=snip".into()))
            .initialization_script(&init)
            .title("Select an area")
            .decorations(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .resizable(false)
            .position(x as f64, y as f64)
            .inner_size(w as f64, h as f64)
            .focused(true)
            .build();
        match made {
            Ok(win) => {
                // Wayland places windows itself: covering the screen is the way.
                if crate::platform::os::is_wayland() {
                    let _ = win.set_fullscreen(true);
                }
                labels.push(label);
            }
            Err(e) => log::warn!("area selection window: {e}"),
        }
    }
    if labels.is_empty() {
        return Err("Couldn't show the screens to select an area.".into());
    }
    let answer = tauri::async_runtime::spawn_blocking(move || rx.recv().ok().flatten()).await.map_err(|e| e.to_string())?;
    for l in labels {
        if let Some(w) = app.get_webview_window(&l) {
            let _ = w.destroy();
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    drop(slot);
    let mut frozen = frozen;
    Ok(answer.and_then(|(i, rect)| (i < frozen.len()).then(|| (frozen.swap_remove(i), rect))))
}

/// Freezes the screens, lets the user drag out an area and saves it as a PNG
/// in `dir`. `None` when the user cancels.
#[tauri::command]
pub async fn take_screenshot_area(app: AppHandle, cursor: bool, dir: String) -> Result<Option<Shot>, String> {
    let Some((Frozen { image, .. }, rect)) = pick_area(app, cursor).await? else {
        log::info!("area screenshot cancelled");
        return Ok(None);
    };
    tauri::async_runtime::spawn_blocking(move || {
        let area = snip::clamp(rect, image.width, image.height).ok_or("The selected area is empty.")?;
        save_png(&crop(&image, area), &dir).map(Some)
    })
    .await
    .map_err(|e| e.to_string())?
}

const MIN_RECORD_AREA: u32 = 64;

#[derive(Serialize, Clone, Debug)]
pub struct AreaPick {
    pub monitor: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Lets the user drag out an area to record on one of the screens.
#[tauri::command]
pub async fn select_area(app: AppHandle) -> Result<Option<AreaPick>, String> {
    let Some((frozen, rect)) = pick_area(app, false).await? else {
        log::info!("area selection cancelled");
        return Ok(None);
    };
    let (w, h) = (frozen.image.width, frozen.image.height);
    let (x, y, width, height) = snip::clamp(rect, w, h).ok_or("The selected area is empty.")?;
    let (width, height) = (width & !1, height & !1);
    if width < MIN_RECORD_AREA || height < MIN_RECORD_AREA {
        return Err(format!(
            "The selected area is too small to record. Select at least {MIN_RECORD_AREA} × {MIN_RECORD_AREA} pixels."
        ));
    }
    log::info!("area selected: {width}x{height} at {x},{y} of a {w}x{h} screen");
    Ok(Some(AreaPick { monitor: frozen.monitor, x, y, width, height }))
}
