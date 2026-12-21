#[cfg(windows)]
mod area_outline;
#[cfg(windows)]
mod audio;
#[cfg_attr(not(windows), allow(dead_code))]
mod bubble_image;
#[cfg(windows)]
mod camera;
#[cfg(windows)]
mod camera_bubble;
#[cfg_attr(not(windows), allow(dead_code))]
mod camera_hub;
#[cfg(windows)]
mod clipboard;
#[cfg(windows)]
mod countdown_overlay;
#[cfg(windows)]
mod draw_overlay;
#[cfg_attr(not(windows), allow(dead_code))]
mod dsp;
#[cfg_attr(not(windows), allow(dead_code))]
mod voice;
mod editor;
#[cfg_attr(not(windows), allow(dead_code))]
mod formats;
#[cfg_attr(not(windows), allow(dead_code))]
mod framing;
mod hotkey;
#[cfg(windows)]
mod gpu_convert;
#[cfg(windows)]
mod input_hook;
#[cfg(windows)]
mod library;
#[cfg(windows)]
mod live;
mod logger;
#[cfg(windows)]
mod mf_writer;
#[cfg_attr(not(windows), allow(dead_code))]
mod nv12;
#[cfg_attr(not(windows), allow(dead_code))]
mod overlay;
#[cfg_attr(not(windows), allow(dead_code))]
mod pacing;
#[cfg(windows)]
mod recorder;
#[cfg_attr(not(windows), allow(dead_code))]
mod scale;
#[cfg_attr(not(windows), allow(dead_code))]
mod pointer;
#[cfg_attr(not(windows), allow(dead_code))]
mod screen_watch;
#[cfg(windows)]
mod screenshot;
#[cfg_attr(not(windows), allow(dead_code))]
mod snip;
#[cfg(windows)]
mod snip_overlay;
mod update;
#[cfg_attr(not(windows), allow(dead_code))]
mod blur;
#[cfg_attr(not(windows), allow(dead_code))]
mod cards;
#[cfg_attr(not(windows), allow(dead_code))]
mod compose;
#[cfg_attr(not(windows), allow(dead_code))]
mod edit_audio;
#[cfg_attr(not(windows), allow(dead_code))]
mod edit_plan;
#[cfg_attr(not(windows), allow(dead_code))]
mod effects;
#[cfg_attr(not(windows), allow(dead_code))]
mod events;
#[cfg_attr(not(windows), allow(dead_code))]
mod ink;
#[cfg_attr(not(windows), allow(dead_code))]
mod keys;
#[cfg_attr(not(windows), allow(dead_code))]
mod paint;
mod pc;
#[cfg_attr(not(windows), allow(dead_code))]
mod smart_edit;
#[cfg_attr(not(windows), allow(dead_code))]
mod speech;
#[cfg_attr(not(windows), allow(dead_code))]
mod topics;
#[cfg_attr(not(windows), allow(dead_code))]
mod moments;
#[cfg_attr(not(windows), allow(dead_code))]
mod youtube;
mod vocab;
mod window_fit;
#[cfg_attr(not(windows), allow(dead_code))]
mod text;
#[cfg_attr(not(windows), allow(dead_code))]
mod zoom;
#[cfg(windows)]
mod mf_reader;
#[cfg(windows)]
mod post;
#[cfg_attr(not(windows), allow(dead_code))]
mod studio;
#[cfg(windows)]
mod studio_run;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

#[cfg(windows)]
use recorder::{EncoderPref, Finished, GpuProbe, ProbeCell, RecordOptions, Session, StartInfo, Status, StopError};
#[cfg(windows)]
use std::sync::Arc;

/// What a global shortcut does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Record,
    Screenshot,
    Draw,
    Notes,
}

impl Action {
    const ALL: [Action; 4] = [Action::Record, Action::Screenshot, Action::Draw, Action::Notes];
}

/// The global shortcuts currently registered.
#[derive(Default)]
struct Hotkeys {
    keys: Vec<(Action, Shortcut)>,
}

struct AppState {
    #[cfg(windows)]
    session: Mutex<Option<Session>>,
    #[cfg(windows)]
    gpu_probe: Arc<ProbeCell>,
    #[cfg(windows)]
    formats: recorder::FormatsCell,
    hotkeys: Mutex<Hotkeys>,
    /// Set to stop the countdown that is running, if any.
    #[cfg(windows)]
    countdown: Mutex<Option<Arc<std::sync::atomic::AtomicBool>>>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            session: Mutex::new(None),
            #[cfg(windows)]
            gpu_probe: ProbeCell::new(),
            #[cfg(windows)]
            formats: Default::default(),
            hotkeys: Mutex::new(Hotkeys::default()),
            #[cfg(windows)]
            countdown: Mutex::new(None),
        }
    }
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    #[cfg(windows)]
    capabilities: recorder::Capabilities,
    /// Result of the GPU encoder self-test run at startup.
    #[cfg(windows)]
    gpu_encoder: GpuProbe,
    /// Which output formats work here; `null` while they are being checked.
    #[cfg(windows)]
    formats: Option<Vec<recorder::FormatStatus>>,
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        #[cfg(windows)]
        capabilities: recorder::capabilities(),
        #[cfg(windows)]
        gpu_encoder: state.gpu_probe.get(),
        #[cfg(windows)]
        formats: state.formats.lock().clone(),
    }
}

/// Default save folders: Videos\Rekko, Music\Rekko and Pictures\Rekko.
#[derive(Serialize)]
struct DefaultDirs {
    video: String,
    audio: String,
    screenshot: String,
}

#[tauri::command]
fn default_dirs(app: AppHandle) -> Result<DefaultDirs, String> {
    let paths = app.path();
    let home = paths.home_dir().map_err(|e| e.to_string())?;
    let rekko = |dir: tauri::Result<std::path::PathBuf>| {
        dir.unwrap_or_else(|_| home.clone()).join("Rekko").to_string_lossy().into_owned()
    };
    Ok(DefaultDirs {
        video: rekko(paths.video_dir()),
        audio: rekko(paths.audio_dir()),
        screenshot: rekko(paths.picture_dir()),
    })
}

/// Turns a validated shortcut into a global-shortcut key.
fn to_shortcut(combo: &hotkey::Combo) -> Option<Shortcut> {
    macro_rules! keys {
        ($key:expr; $($name:literal => $code:ident),* $(,)?) => {
            match $key { $($name => Code::$code,)* _ => return None }
        };
    }
    let code = keys!(combo.key.as_str();
        "A" => KeyA, "B" => KeyB, "C" => KeyC, "D" => KeyD, "E" => KeyE, "F" => KeyF, "G" => KeyG,
        "H" => KeyH, "I" => KeyI, "J" => KeyJ, "K" => KeyK, "L" => KeyL, "M" => KeyM, "N" => KeyN,
        "O" => KeyO, "P" => KeyP, "Q" => KeyQ, "R" => KeyR, "S" => KeyS, "T" => KeyT, "U" => KeyU,
        "V" => KeyV, "W" => KeyW, "X" => KeyX, "Y" => KeyY, "Z" => KeyZ,
        "0" => Digit0, "1" => Digit1, "2" => Digit2, "3" => Digit3, "4" => Digit4,
        "5" => Digit5, "6" => Digit6, "7" => Digit7, "8" => Digit8, "9" => Digit9,
        "F1" => F1, "F2" => F2, "F3" => F3, "F4" => F4, "F5" => F5, "F6" => F6, "F7" => F7, "F8" => F8,
        "F9" => F9, "F10" => F10, "F11" => F11, "F12" => F12, "F13" => F13, "F14" => F14, "F15" => F15,
        "F16" => F16, "F17" => F17, "F18" => F18, "F19" => F19, "F20" => F20, "F21" => F21, "F22" => F22,
        "F23" => F23, "F24" => F24,
        "Space" => Space, "PrintScreen" => PrintScreen, "Insert" => Insert, "Delete" => Delete,
        "Home" => Home, "End" => End, "PageUp" => PageUp, "PageDown" => PageDown,
        "Up" => ArrowUp, "Down" => ArrowDown, "Left" => ArrowLeft, "Right" => ArrowRight,
    );
    let mut mods = Modifiers::empty();
    if combo.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if combo.alt {
        mods |= Modifiers::ALT;
    }
    if combo.shift {
        mods |= Modifiers::SHIFT;
    }
    Some(Shortcut::new((!mods.is_empty()).then_some(mods), code))
}

/// Result of registering one shortcut.
#[derive(Serialize)]
struct ShortcutResult {
    ok: bool,
    /// Why it didn't work (bad shortcut, or another app already uses it).
    error: Option<String>,
}

/// Replaces the global shortcuts: one per action, `None` (or a missing
/// action) for none. The UI leaves out the actions whose feature is off, and
/// turns them all off while the user types a new one in Settings.
#[tauri::command]
fn set_shortcuts(
    app: AppHandle,
    state: State<'_, AppState>,
    shortcuts: std::collections::HashMap<Action, Option<String>>,
) -> std::collections::HashMap<Action, ShortcutResult> {
    let gs = app.global_shortcut();
    let mut keys = state.hotkeys.lock();
    for (_, old) in keys.keys.drain(..) {
        let _ = gs.unregister(old);
    }
    let mut results = std::collections::HashMap::new();
    let mut labels = Vec::new();
    // In a fixed order, so the same clash always goes to the same action.
    for action in Action::ALL {
        let Some(Some(text)) = shortcuts.get(&action) else {
            results.insert(action, ShortcutResult { ok: true, error: None });
            continue;
        };
        let result = match hotkey::parse(text) {
            Ok(combo) => match to_shortcut(&combo) {
                None => Err(format!("{text} can't be used.")),
                Some(s) if keys.keys.iter().any(|(_, k)| *k == s) => Err(format!("{text} is used twice.")),
                Some(s) => match gs.register(s) {
                    Ok(()) => {
                        keys.keys.push((action, s));
                        labels.push(combo.label());
                        Ok(())
                    }
                    Err(e) => {
                        log::warn!("couldn't register {text}: {e}");
                        Err(format!("{text} is already used by another app."))
                    }
                },
            },
            Err(e) => Err(e),
        };
        results.insert(
            action,
            match result {
                Ok(()) => ShortcutResult { ok: true, error: None },
                Err(e) => ShortcutResult { ok: false, error: Some(e) },
            },
        );
    }
    // Rekko's own shortcuts never show up as keys pressed in a video.
    keys::set_hidden(&labels);
    results
}

/// A global shortcut was pressed.
fn on_hotkey(app: &AppHandle, action: Action) {
    match action {
        // The UI owns these (it knows the settings and what is on screen).
        Action::Record => {
            let _ = app.emit("hotkey-toggle", ());
        }
        Action::Screenshot => {
            let _ = app.emit("hotkey-screenshot", ());
        }
        // Never build a window on the thread that runs the event loop: on
        // Windows the new webview waits for that loop and both hang.
        Action::Notes => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { toggle_notes(&app) });
        }
        #[cfg(windows)]
        Action::Draw => {
            let state = app.state::<AppState>();
            let session = state.session.lock();
            let Some(s) = session.as_ref() else { return };
            if let Some(source) = s.drawing_source() {
                // The window takes a moment to open; don't hold the session.
                drop(session);
                let app = app.clone();
                std::thread::spawn(move || {
                    let on = draw_overlay::toggle(source.as_ref());
                    let _ = app.emit("drawing", on);
                });
            }
        }
        #[cfg(not(windows))]
        _ => {}
    }
}

/// A picture of the intro or outro card as Settings has it, for the live
/// preview: a PNG data URL, or None when that card has nothing to show.
#[tauri::command]
async fn card_preview(effects: effects::Effects, outro: bool) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (w, h) = (640usize, 360usize);
        let logo = match effects.intro_logo.trim() {
            "" => None,
            p => compose::load_logo(std::path::Path::new(p)).ok(),
        };
        let fonts = text::Fonts::system();
        let Some(rgb) = cards::preview(&effects, outro, logo.as_ref(), w, h, fonts.as_deref()) else {
            return Ok(None);
        };
        let mut png = Vec::new();
        image::ImageEncoder::write_image(
            image::codecs::png::PngEncoder::new(&mut png),
            &rgb,
            w as u32,
            h as u32,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(|e| e.to_string())?;
        Ok(Some(format!("data:image/png;base64,{}", cards::base64(&png))))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Makes the 16:9 main window smaller, same ratio, on a screen too small for it.
fn fit_main_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else { return };
    let Ok(Some(monitor)) = win.current_monitor().or_else(|_| win.primary_monitor()) else { return };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    if let Some((w, h)) = window_fit::fitted_size(area.size.width as f64 / scale, area.size.height as f64 / scale) {
        let _ = win.set_size(tauri::LogicalSize::new(w, h));
        let _ = win.center();
    }
}

/// Opens the notes window (which recordings leave out), or hides it.
fn toggle_notes(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("notes") {
        if w.is_visible().unwrap_or(false) {
            let _ = w.hide();
        } else {
            let _ = w.show();
            let _ = w.set_focus();
        }
        return;
    }
    let made = tauri::WebviewWindowBuilder::new(app, "notes", tauri::WebviewUrl::App("index.html?view=notes".into()))
        // The query names the view; the script does too, in case a URL loses it.
        .initialization_script("window.__REKKO_VIEW = 'notes';")
        .title("Rekko notes")
        .inner_size(340.0, 420.0)
        .min_inner_size(220.0, 160.0)
        .always_on_top(true)
        .build();
    match made {
        Ok(w) => {
            #[cfg(windows)]
            if let Ok(hwnd) = w.hwnd() {
                use windows::Win32::Foundation::HWND;
                use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};
                if let Err(e) = unsafe { SetWindowDisplayAffinity(HWND(hwnd.0 as _), WDA_EXCLUDEFROMCAPTURE) } {
                    log::warn!("notes window would show in recordings: {e}");
                }
            }
            #[cfg(not(windows))]
            let _ = w;
        }
        Err(e) => log::warn!("couldn't open the notes window: {e}"),
    }
}

/// The notes button in the app. Async, so it runs off the main thread: a
/// window built from a plain command there deadlocks on Windows.
#[tauri::command]
async fn open_notes(app: AppHandle) {
    toggle_notes(&app);
}

#[cfg(windows)]
#[tauri::command]
async fn list_sources() -> Result<recorder::Sources, String> {
    tauri::async_runtime::spawn_blocking(recorder::list_sources)
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn start_recording(
    app: AppHandle,
    options: RecordOptions,
) -> Result<StartInfo, String> {
    let state = app.state::<AppState>();
    if state.session.lock().is_some() {
        return Err("Already recording".into());
    }
    if update::INSTALLING.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("Rekko is installing its update and starts again in a moment.".into());
    }
    let probe = state.gpu_probe.clone();
    let (session, info) = tauri::async_runtime::spawn_blocking(move || {
        // GPU or CPU encoder? Auto trusts the startup self-test and what the
        // UI remembers; any GPU recording still falls back to CPU on failure.
        let hardware = match options.encoder {
            EncoderPref::Cpu => false,
            EncoderPref::Gpu => true,
            EncoderPref::Auto => {
                !options.gpu_known_bad
                    && probe.wait(std::time::Duration::from_secs(25)) == GpuProbe::Ok
            }
        };
        let allow_fallback = options.encoder != EncoderPref::Cpu;
        Session::start(options, hardware, allow_fallback)
    })
    .await
    .map_err(|e| e.to_string())??;
    *state.session.lock() = Some(session);
    Ok(info)
}

#[cfg(windows)]
#[tauri::command]
async fn stop_recording(app: AppHandle) -> Result<Finished, StopError> {
    let session = app.state::<AppState>().session.lock().take().ok_or(StopError {
        message: "Not recording".into(),
        gpu_failed: false,
    })?;
    let mut finished = tauri::async_runtime::spawn_blocking(move || session.stop())
        .await
        .map_err(|e| StopError { message: e.to_string(), gpu_failed: false })??;
    keep_details(&mut finished);
    Ok(finished)
}

/// Saves what Studio needs to edit the recording later.
#[cfg(windows)]
fn keep_details(finished: &mut Finished) {
    finished.editing = false;
    let Some(edit) = finished.edit.take() else { return };
    let c = edit.config;
    let sc = studio::Sidecar {
        version: studio::SIDECAR_VERSION,
        width: c.width,
        height: c.height,
        fps: c.fps,
        bitrate: c.bitrate,
        audio_kbps: c.audio_kbps,
        audio: c.audio,
        hardware: c.hardware,
        duration_ms: finished.duration_ms,
        keys_live: edit.effects.keys_live(),
        log: edit.log,
        transcript: None,
    };
    let path = std::path::Path::new(&finished.path);
    if let Err(e) = studio::save(path, &sc) {
        log::warn!("couldn't save the Studio details of {}: {e}", path.display());
    }
}

/// Editings waiting or running.
#[cfg(windows)]
static EDITS_PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The recording being edited now.
#[cfg(windows)]
static EDIT_RUNNING: Mutex<Option<String>> = Mutex::new(None);
/// Waiting recordings whose editing was stopped before it began.
#[cfg(windows)]
static EDIT_SKIP: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What is in progress and would be cut by closing Rekko (an update): a
/// recording (with its countdown) or an editing. None when nothing is.
#[cfg(windows)]
pub(crate) fn busy_with(app: &AppHandle) -> Option<&'static str> {
    if app.state::<AppState>().session.lock().is_some() {
        Some("the recording")
    } else if EDITS_PENDING.load(std::sync::atomic::Ordering::SeqCst) > 0 {
        Some("the editing")
    } else {
        None
    }
}

/// Queues an editing (Studio). Videos are made one at a time, in order,
/// while new recordings can be made. False if it couldn't start.
#[cfg(windows)]
fn enqueue(app: &AppHandle, job: post::Job) -> bool {
    use std::sync::mpsc::Sender;
    static QUEUE: Mutex<Option<Sender<post::Job>>> = Mutex::new(None);
    use std::sync::atomic::Ordering;
    EDITS_PENDING.fetch_add(1, Ordering::SeqCst);
    let mut queue = QUEUE.lock();
    let job = match queue.as_ref() {
        Some(q) => match q.send(job) {
            Ok(()) => return true,
            Err(e) => e.0, // the editing thread is gone: start another
        },
        None => job,
    };
    let (tx, rx) = std::sync::mpsc::channel::<post::Job>();
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("rekko-edit".into()).spawn(move || {
        // Editing is heavy: leave the window, the mouse and a new recording
        // first in line for the processor.
        #[cfg(windows)]
        unsafe {
            use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        for job in rx {
            let path = job.path.to_string_lossy().into_owned();
            let skipped = {
                let mut skip = EDIT_SKIP.lock();
                let at = skip.iter().position(|p| *p == path);
                at.map(|i| skip.remove(i)).is_some() || post::CANCEL.load(Ordering::SeqCst)
            };
            let result = if skipped {
                Err(post::CANCELLED.to_string())
            } else {
                {
                    let mut running = EDIT_RUNNING.lock();
                    post::STOP_JOB.store(false, Ordering::SeqCst);
                    *running = Some(path.clone());
                }
                let mut last = (String::new(), String::new(), u32::MAX);
                let mut left = TimeLeft::new();
                let r = post::run(job, |p| {
                    if last.0 != p.label || last.1 != p.detail || last.2 != p.percent {
                        last = (p.label.to_string(), p.detail.to_string(), p.percent);
                        let _ = app.emit(
                            "post-progress",
                            PostProgress {
                                path: &path,
                                label: p.label,
                                percent: p.percent,
                                detail: p.detail,
                                steps: p.steps,
                                step: p.step,
                                step_percent: p.step_percent,
                                seconds_left: left.at(p.percent),
                            },
                        );
                    }
                });
                *EDIT_RUNNING.lock() = None;
                r
            };
            EDITS_PENDING.fetch_sub(1, Ordering::SeqCst);
            let _ = app.emit("post-done", PostDone { path: &path, result: result.as_ref().ok(), error: result.as_ref().err() });
        }
    });
    match spawned {
        Ok(_) => {
            let _ = tx.send(job);
            *queue = Some(tx);
            true
        }
        Err(e) => {
            log::warn!("couldn't start the editing: {e}");
            EDITS_PENDING.fetch_sub(1, Ordering::SeqCst);
            false
        }
    }
}

#[cfg(windows)]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct PostProgress<'a> {
    path: &'a str,
    label: &'a str,
    percent: u32,
    detail: &'a str,
    steps: &'a [String],
    step: usize,
    step_percent: u32,
    /// Time left, once there is enough progress to tell.
    seconds_left: Option<u64>,
}

/// Time left in an editing, from how fast it has gone so far, smoothed so
/// it doesn't jump with each step.
#[cfg_attr(not(windows), allow(dead_code))]
struct TimeLeft {
    start: std::time::Instant,
    smooth: Option<f64>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl TimeLeft {
    fn new() -> Self {
        TimeLeft { start: std::time::Instant::now(), smooth: None }
    }

    fn at(&mut self, percent: u32) -> Option<u64> {
        Self::estimate(&mut self.smooth, self.start.elapsed().as_secs_f64(), percent)
    }

    /// `elapsed` seconds for `percent`: None until 3 % and 3 s have passed.
    fn estimate(smooth: &mut Option<f64>, elapsed: f64, percent: u32) -> Option<u64> {
        if percent < 3 || elapsed < 3.0 {
            return None;
        }
        let p = percent.min(100) as f64;
        let raw = elapsed * (100.0 - p) / p;
        let s = match *smooth {
            Some(old) => 0.7 * old + 0.3 * raw,
            None => raw,
        };
        *smooth = Some(s);
        Some(s.round().max(0.0) as u64)
    }
}

#[cfg(windows)]
#[derive(Serialize, Clone)]
struct PostDone<'a> {
    path: &'a str,
    result: Option<&'a post::Edited>,
    error: Option<&'a String>,
}

/// Stops the editing of `path` (the one in progress when None), whether it
/// runs or waits; the recording stays as it was recorded.
#[cfg(windows)]
#[tauri::command]
fn cancel_editing(path: Option<String>) {
    let running = EDIT_RUNNING.lock();
    match path {
        Some(p) if running.as_deref() != Some(p.as_str()) => EDIT_SKIP.lock().push(p),
        _ => post::STOP_JOB.store(true, std::sync::atomic::Ordering::SeqCst),
    }
}

/// What Studio shows of a recording: its size, length, words already heard
/// and the videos already made from it.
#[cfg(windows)]
#[tauri::command]
async fn studio_info(path: String, language: String, words: String) -> Result<studio_run::Info, String> {
    tauri::async_runtime::spawn_blocking(move || studio_run::info(std::path::Path::new(&path), &language, &words))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Hearing<'a> {
    path: &'a str,
    percent: u32,
    detail: &'a str,
}

/// The words of a recording, sentence by sentence (heard once, then kept).
#[cfg(windows)]
#[tauri::command]
async fn studio_transcript(
    app: AppHandle,
    path: String,
    effects: effects::Effects,
) -> Result<Vec<Vec<edit_plan::Timed>>, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _one = ONE.lock();
        let mut last = u32::MAX;
        studio_run::transcript(std::path::Path::new(&path), effects, data_dir, &mut |percent, detail| {
            if percent != last {
                last = percent;
                let _ = app.emit("studio-hearing", Hearing { path: &path, percent, detail });
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lets Studio's player read this one recording (an MP4 that exists) through
/// the asset protocol, so it plays in the window.
#[cfg(windows)]
#[tauri::command]
fn studio_allow_play(app: AppHandle, path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let mp4 = p.extension().map(|e| e.eq_ignore_ascii_case("mp4")).unwrap_or(false);
    if !mp4 || !p.is_file() {
        return Err("This recording can't play here.".into());
    }
    app.asset_protocol_scope().allow_file(p).map_err(|e| e.to_string())
}

/// The recording's sound drawn for the audio track.
#[cfg(windows)]
#[tauri::command]
async fn studio_wave(path: String) -> Result<studio::Wave, String> {
    tauri::async_runtime::spawn_blocking(move || studio_run::wave(std::path::Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// A picture or video to put on the video track: its kind, size and length.
#[cfg(windows)]
#[tauri::command]
async fn studio_media(path: String) -> Result<studio_run::Media, String> {
    tauri::async_runtime::spawn_blocking(move || studio_run::media(std::path::Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// A picture of the recording at `at_ms`, `width` wide (a JPEG data URL).
#[cfg(windows)]
#[tauri::command]
async fn studio_frame(path: String, at_ms: u64, width: usize) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || studio_run::frame(std::path::Path::new(&path), at_ms, width))
        .await
        .map_err(|e| e.to_string())?
}

/// A thumbnail from the picture at `at_ms` with `title`; saved next to the
/// recording when `save`.
#[cfg(windows)]
#[tauri::command]
async fn studio_thumbnail(
    path: String,
    at_ms: u64,
    title: String,
    accent: String,
    save: bool,
) -> Result<studio_run::Thumbnail, String> {
    tauri::async_runtime::spawn_blocking(move || {
        studio_run::thumbnail(std::path::Path::new(&path), at_ms, &title, &accent, save)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Starts making a new video from a recording; the recording stays as it
/// is. Progress comes as "post-progress" and "post-done" for its path.
/// Returns where the new video will be.
#[cfg(windows)]
#[tauri::command]
async fn studio_make(app: AppHandle, path: String, effects: effects::Effects, plan: studio::Plan) -> Result<String, String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let p = path.clone();
    let job = tauri::async_runtime::spawn_blocking(move || {
        studio_run::make_job(std::path::Path::new(&p), effects, &plan, data_dir)
    })
    .await
    .map_err(|e| e.to_string())??;
    let target = job.studio.as_ref().map(|s| s.target.to_string_lossy().into_owned()).unwrap_or_default();
    if !enqueue(&app, job) {
        return Err("The editing couldn't start.".into());
    }
    Ok(target)
}

/// What happens behind the person in the camera: nothing, blur, or removed
/// (applies at once).
#[cfg(windows)]
#[tauri::command]
fn set_camera_background(mode: blur::Background) {
    blur::set_mode(mode);
}

/// Whether the speech model for subtitles is here.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelStatus {
    ready: bool,
    downloading: bool,
    /// This processor can run it.
    supported: bool,
}

static MODEL_DOWNLOADING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static MODEL_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
fn subtitle_model_status(app: AppHandle) -> ModelStatus {
    let ready = app.path().app_data_dir().map(|d| speech::model_ready(&speech::model_path(&d))).unwrap_or(false);
    ModelStatus {
        ready,
        downloading: MODEL_DOWNLOADING.load(std::sync::atomic::Ordering::SeqCst),
        supported: speech::cpu_supported(),
    }
}

#[derive(Serialize, Clone)]
struct ModelProgress {
    done: u64,
    total: u64,
}

#[derive(Serialize, Clone)]
struct ModelDone {
    ok: bool,
    error: Option<String>,
}

/// Downloads the speech model in the background. Emits `model-progress`
/// and then `model-done`.
#[tauri::command]
fn download_subtitle_model(app: AppHandle) -> Result<(), String> {
    use std::sync::atomic::Ordering;
    let model = speech::model_path(&app.path().app_data_dir().map_err(|e| e.to_string())?);
    if speech::model_ready(&model) {
        let _ = app.emit("model-done", ModelDone { ok: true, error: None });
        return Ok(());
    }
    if MODEL_DOWNLOADING.swap(true, Ordering::SeqCst) {
        return Ok(()); // already on its way
    }
    MODEL_CANCEL.store(false, Ordering::SeqCst);
    let spawned = std::thread::Builder::new().name("rekko-model".into()).spawn(move || {
        let mut last = std::time::Instant::now();
        let result = speech::download_model(&model, &MODEL_CANCEL, |done, total| {
            if last.elapsed().as_millis() >= 200 || done == total {
                last = std::time::Instant::now();
                let _ = app.emit("model-progress", ModelProgress { done, total });
            }
        });
        MODEL_DOWNLOADING.store(false, Ordering::SeqCst);
        if let Err(e) = &result {
            log::warn!("speech model: {e}");
        }
        let _ = app.emit("model-done", ModelDone { ok: result.is_ok(), error: result.err() });
    });
    if let Err(e) = spawned {
        MODEL_DOWNLOADING.store(false, Ordering::SeqCst);
        return Err(e.to_string());
    }
    Ok(())
}

#[tauri::command]
fn cancel_model_download() {
    MODEL_CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// `Rekko.exe --transcribe …`: speech recognition in a process of its own
/// (see `speech`). Its exit code, or None for a normal start.
pub fn child_process() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) != Some("--transcribe") {
        return None;
    }
    #[cfg(all(windows, feature = "subtitles"))]
    {
        Some(speech::run_child(&args[2..]))
    }
    #[cfg(not(all(windows, feature = "subtitles")))]
    {
        Some(2)
    }
}

/// Default microphone and playback device names (shown next to the toggles).
#[cfg(windows)]
#[tauri::command]
async fn audio_devices() -> audio::AudioDevices {
    tauri::async_runtime::spawn_blocking(|| {
        recorder::ensure_com();
        audio::default_devices()
    })
    .await
    .unwrap_or_default()
}

/// Opens the microphone and/or system sound just for the live meters
/// (both false closes them).
#[cfg(windows)]
#[tauri::command]
async fn set_audio_preview(mic: bool, system: bool) {
    let _ = tauri::async_runtime::spawn_blocking(move || audio::set_preview(mic, system)).await;
}

/// Live input levels: the recording's while recording, else the preview's.
#[cfg(windows)]
#[tauri::command]
fn audio_levels() -> audio::LiveLevels {
    audio::live_levels()
}

/// Settings → Audio → Test: a few seconds of the microphone, as it is and
/// cleaned up, ready to play in the window.
#[cfg(windows)]
#[tauri::command]
async fn mic_test(app: AppHandle, secs: f32, voice: voice::VoiceSettings) -> Result<audio::MicTest, String> {
    let dir = std::env::temp_dir().join("Rekko").join("mic-test");
    let test = tauri::async_runtime::spawn_blocking(move || audio::mic_test(secs, voice, &dir))
        .await
        .map_err(|e| e.to_string())??;
    for p in [&test.before, &test.after] {
        app.asset_protocol_scope().allow_file(p).map_err(|e| e.to_string())?;
    }
    Ok(test)
}

#[cfg(windows)]
#[tauri::command]
fn pause_recording(state: State<'_, AppState>, paused: bool) -> Result<(), String> {
    let guard = state.session.lock();
    let s = guard.as_ref().ok_or("Not recording")?;
    if paused {
        s.pause()
    } else {
        s.resume()
    }
    Ok(())
}

/// Stops and deletes the current recording (the UI then starts a new one).
#[cfg(windows)]
#[tauri::command]
async fn discard_recording(app: AppHandle) -> Result<(), String> {
    let session = app.state::<AppState>().session.lock().take().ok_or("Not recording")?;
    tauri::async_runtime::spawn_blocking(move || session.discard())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
#[tauri::command]
async fn list_recordings(dirs: Vec<String>) -> Vec<library::Recording> {
    tauri::async_runtime::spawn_blocking(move || library::list(&dirs)).await.unwrap_or_default()
}

/// Cameras for the camera bubble.
#[cfg(windows)]
#[tauri::command]
async fn list_cameras() -> Vec<camera::CameraInfo> {
    tauri::async_runtime::spawn_blocking(camera::list).await.unwrap_or_default()
}

/// Saves a PNG of a screen or window (`None` = the primary screen).
#[cfg(windows)]
#[tauri::command]
async fn take_screenshot(
    source: Option<recorder::SourceSel>,
    cursor: bool,
    dir: String,
) -> Result<screenshot::Shot, String> {
    tauri::async_runtime::spawn_blocking(move || screenshot::take(source, cursor, &dir))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(windows)]
#[tauri::command]
async fn delete_recordings(paths: Vec<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || library::delete(&paths))
        .await
        .map_err(|e| e.to_string())?
}

/// The countdown before an armed recording: big numbers on the recorded
/// screen, then writing starts at zero. Emits `countdown` with the number
/// shown, and `countdown-done` with whether the recording started.
#[cfg(windows)]
#[tauri::command]
fn start_countdown(app: AppHandle, seconds: u32, source: Option<recorder::SourceSel>) -> Result<(), String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let state = app.state::<AppState>();
    if state.session.lock().is_none() {
        return Err("Not recording".into());
    }
    let cancel = Arc::new(AtomicBool::new(false));
    if let Some(old) = state.countdown.lock().replace(cancel.clone()) {
        old.store(true, Ordering::SeqCst);
    }
    let seconds = seconds.clamp(1, 60);
    std::thread::Builder::new()
        .name("rekko-countdown".into())
        .spawn(move || {
            let started = countdown_overlay::run(
                seconds,
                source.as_ref(),
                &cancel,
                |n| {
                    let _ = app.emit("countdown", n);
                },
                || {
                    if let Some(s) = app.state::<AppState>().session.lock().as_ref() {
                        s.go();
                    }
                },
            );
            let _ = app.emit("countdown-done", started);
        })
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Stops the countdown (the UI then throws the prepared recording away).
#[cfg(windows)]
#[tauri::command]
fn cancel_countdown(state: State<'_, AppState>) {
    if let Some(c) = state.countdown.lock().take() {
        c.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(windows)]
#[tauri::command]
fn recording_status(state: State<'_, AppState>) -> Status {
    match state.session.lock().as_ref() {
        Some(s) => s.status(),
        None => Status::idle(),
    }
}

#[tauri::command]
fn open_path(app: AppHandle, path: String) -> Result<(), String> {
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Opens a page of the project's GitHub repositories (Rekko and Rekko Editor)
/// in the browser. Only those repositories' pages are allowed.
#[tauri::command]
fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    const REPOS: [&str; 2] = ["https://github.com/toscani-tenekeu/rekko", "https://github.com/toscani-tenekeu/rekko-editor"];
    if !REPOS.iter().any(|r| url == *r || url.starts_with(&format!("{r}/"))) {
        return Err("This link can't be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// What this PC has (memory, video memory, processor), for the camera notice.
#[tauri::command]
async fn pc_specs() -> pc::PcSpecs {
    tauri::async_runtime::spawn_blocking(pc::specs).await.unwrap_or_default()
}

/// Whether Rekko Editor is on this PC (and where).
#[tauri::command]
fn editor_status(picked: Option<String>) -> Option<String> {
    editor::find(picked.as_deref()).map(|p| p.to_string_lossy().into_owned())
}

/// Opens `path` (or nothing) in Rekko Editor, with these settings and the
/// Studio projects kept in the app. Errs with "not installed" when it isn't found.
#[tauri::command]
fn open_editor(path: Option<String>, picked: Option<String>, settings: serde_json::Value, projects: Vec<editor::Handed>) -> Result<(), String> {
    let exe = editor::find(picked.as_deref()).ok_or_else(|| "not installed".to_string())?;
    let n = editor::hand_projects(&projects);
    if n > 0 {
        log::info!("handed {n} Studio project(s) to Rekko Editor");
    }
    log::info!("opening Rekko Editor: {}", exe.display());
    editor::open(&exe, path.as_deref(), &settings)
}

#[tauri::command]
fn open_log_folder(app: AppHandle) -> Result<(), String> {
    let dir = logger::log_dir();
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    app.opener().reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Hides (or shows) the recorder's own window from screen captures, so it
/// never appears in your recordings. Needs Windows 10 2004+; returns false if
/// the OS doesn't support it.
#[tauri::command]
fn set_exclude_from_capture(app: AppHandle, exclude: bool) -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
        };
        let Some(win) = app.get_webview_window("main") else { return false };
        let Ok(hwnd) = win.hwnd() else { return false };
        let affinity = if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        unsafe { SetWindowDisplayAffinity(HWND(hwnd.0 as _), affinity).is_ok() }
    }
    #[cfg(not(windows))]
    {
        let _ = (app, exclude);
        false
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    logger::init();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    let action = {
                        let keys = app.state::<AppState>();
                        let keys = keys.hotkeys.lock();
                        keys.keys.iter().find(|(_, k)| k == shortcut).map(|(a, _)| *a)
                    };
                    if let Some(action) = action {
                        on_hotkey(app, action);
                    }
                })
                .build(),
        )
        .manage(AppState::default())
        .setup(move |app| {
            fit_main_window(app.handle());
            // Remove what a finished update left behind.
            std::thread::spawn(update::clean_old);
            // The camera bubble tells the UI where the user dragged it.
            #[cfg(windows)]
            camera_bubble::init(app.handle().clone());
            // Shortcuts are registered by the UI (set_shortcuts) once it has
            // loaded the user's settings.
            // Check the GPU encoder in the background (takes ~1 s) so a broken
            // driver can't eat a recording later.
            #[cfg(windows)]
            recorder::spawn_gpu_probe(app.state::<AppState>().gpu_probe.clone());
            // Check which output formats this PC can write (a second or two).
            #[cfg(windows)]
            recorder::spawn_format_probe(app.state::<AppState>().formats.clone());
            Ok(())
        });

    #[cfg(windows)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_info,
        default_dirs,
        set_shortcuts,
        open_notes,
        subtitle_model_status,
        download_subtitle_model,
        cancel_model_download,
        list_sources,
        list_cameras,
        cancel_editing,
        studio_info,
        studio_transcript,
        studio_frame,
        studio_wave,
        studio_media,
        studio_allow_play,
        studio_thumbnail,
        studio_make,
        set_camera_background,
        camera_bubble::set_camera_bubble,
        take_screenshot,
        screenshot::take_screenshot_area,
        screenshot::select_area,
        audio_devices,
        set_audio_preview,
        audio_levels,
        mic_test,
        start_recording,
        stop_recording,
        pause_recording,
        discard_recording,
        list_recordings,
        delete_recordings,
        recording_status,
        start_countdown,
        cancel_countdown,
        open_path,
        open_url,
        pc_specs,
        editor_status,
        open_editor,
        update::check_update,
        update::download_update,
        update::apply_update,
        reveal_path,
        open_log_folder,
        set_exclude_from_capture,
        card_preview,
    ]);
    #[cfg(not(windows))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_info,
        default_dirs,
        set_shortcuts,
        open_notes,
        subtitle_model_status,
        download_subtitle_model,
        cancel_model_download,
        open_path,
        open_url,
        pc_specs,
        editor_status,
        open_editor,
        update::check_update,
        update::download_update,
        update::apply_update,
        reveal_path,
        open_log_folder,
        set_exclude_from_capture,
        card_preview,
    ]);

    builder
        .build(tauri::generate_context!())
        .expect("error while building Rekko")
        .run(|_app, event| {
            // The notes window goes with the main window.
            if let RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } = &event {
                if label == "main" {
                    if let Some(w) = _app.get_webview_window("notes") {
                        let _ = w.destroy();
                    }
                }
            }
            if let RunEvent::Exit = event {
                // Editing stops; the recording stays as it was recorded.
                #[cfg(windows)]
                post::CANCEL.store(true, std::sync::atomic::Ordering::SeqCst);
                // Finalise any in-progress recording so the MP4 stays playable.
                #[cfg(windows)]
                if let Some(session) = _app.state::<AppState>().session.lock().take() {
                    let _ = session.stop();
                }
                #[cfg(windows)]
                camera_bubble::shutdown();
            }
        });
}
