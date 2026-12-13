#[cfg(windows)]
mod audio;
#[cfg(windows)]
mod library;
mod logger;
#[cfg(windows)]
mod mf_writer;
#[cfg(windows)]
mod nv12;
#[cfg(windows)]
mod recorder;

use parking_lot::Mutex;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_opener::OpenerExt;

#[cfg(windows)]
use recorder::{EncoderPref, Finished, GpuProbe, ProbeCell, RecordOptions, Session, StartInfo, Status, StopError};
#[cfg(windows)]
use std::sync::Arc;

pub const HOTKEY_LABEL: &str = "Ctrl+Shift+F9";

struct AppState {
    #[cfg(windows)]
    session: Mutex<Option<Session>>,
    #[cfg(windows)]
    gpu_probe: Arc<ProbeCell>,
    hotkey_ok: Mutex<bool>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            #[cfg(windows)]
            session: Mutex::new(None),
            #[cfg(windows)]
            gpu_probe: ProbeCell::new(),
            hotkey_ok: Mutex::new(false),
        }
    }
}

#[derive(Serialize)]
struct AppInfo {
    version: &'static str,
    hotkey: &'static str,
    hotkey_registered: bool,
    #[cfg(windows)]
    capabilities: recorder::Capabilities,
    /// Result of the GPU encoder self-test run at startup.
    #[cfg(windows)]
    gpu_encoder: GpuProbe,
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        hotkey: HOTKEY_LABEL,
        hotkey_registered: *state.hotkey_ok.lock(),
        #[cfg(windows)]
        capabilities: recorder::capabilities(),
        #[cfg(windows)]
        gpu_encoder: state.gpu_probe.get(),
    }
}

#[tauri::command]
fn default_output_dir(app: AppHandle) -> Result<String, String> {
    let base = app
        .path()
        .video_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|e| e.to_string())?;
    Ok(base.join("Rekko").to_string_lossy().into_owned())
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
    tauri::async_runtime::spawn_blocking(move || session.stop())
        .await
        .map_err(|e| StopError { message: e.to_string(), gpu_failed: false })?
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
async fn list_recordings(dir: String) -> Vec<library::Recording> {
    tauri::async_runtime::spawn_blocking(move || library::list(&dir)).await.unwrap_or_default()
}

#[cfg(windows)]
#[tauri::command]
async fn delete_recordings(paths: Vec<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || library::delete(&paths))
        .await
        .map_err(|e| e.to_string())?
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
    let hotkey = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::F9);

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, shortcut, event| {
                    if shortcut == &hotkey && event.state() == ShortcutState::Pressed {
                        // The UI owns the settings, so let it decide start vs stop.
                        let _ = app.emit("hotkey-toggle", ());
                    }
                })
                .build(),
        )
        .manage(AppState::default())
        .setup(move |app| {
            let ok = app.global_shortcut().register(hotkey).is_ok();
            *app.state::<AppState>().hotkey_ok.lock() = ok;
            // Check the GPU encoder in the background (takes ~1 s) so a broken
            // driver can't eat a recording later.
            #[cfg(windows)]
            recorder::spawn_gpu_probe(app.state::<AppState>().gpu_probe.clone());
            Ok(())
        });

    #[cfg(windows)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_info,
        default_output_dir,
        list_sources,
        audio_devices,
        start_recording,
        stop_recording,
        pause_recording,
        discard_recording,
        list_recordings,
        delete_recordings,
        recording_status,
        open_path,
        reveal_path,
        open_log_folder,
        set_exclude_from_capture,
    ]);
    #[cfg(not(windows))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        app_info,
        default_output_dir,
        open_path,
        reveal_path,
        open_log_folder,
        set_exclude_from_capture,
    ]);

    builder
        .build(tauri::generate_context!())
        .expect("error while building Rekko")
        .run(|_app, event| {
            if let RunEvent::Exit = event {
                // Finalise any in-progress recording so the MP4 stays playable.
                #[cfg(windows)]
                if let Some(session) = _app.state::<AppState>().session.lock().take() {
                    let _ = session.stop();
                }
            }
        });
}
