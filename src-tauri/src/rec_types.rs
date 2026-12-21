//! What a recording is asked to do and what it reports, on every system:
//! the types the window sends and gets back, and the checks run at start
//! (which encoders and file formats work). The recorders themselves are
//! `recorder.rs` (Windows) and `unix/recorder.rs` (Linux and macOS).

use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::audio::{AudioDevices, AudioSel};
use crate::effects::Effects;
use crate::events::EventLog;
use crate::formats::{AudioFormat, Quality, VideoFormat};
use crate::framing::Area;
use crate::mf_writer::{self, WriterConfig};
use crate::overlay::{self, BubbleSize, Corner};

// ---------------------------------------------------------------------------
// Public data types (shared with the frontend)
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct MonitorInfo {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub refresh_rate: u32,
    pub primary: bool,
}

#[derive(Serialize)]
pub struct WindowInfo {
    pub id: String,
    pub title: String,
    pub process: String,
    pub width: i32,
    pub height: i32,
}

#[derive(Serialize)]
pub struct Sources {
    pub monitors: Vec<MonitorInfo>,
    pub windows: Vec<WindowInfo>,
}

/// What this system can do when recording, so the window greys out the rest
/// and says why (see `platform/*/mod.rs`).
#[derive(Serialize, Clone, Copy, Debug)]
pub struct PlatformNotes {
    /// Windows can be picked to record (not on Wayland).
    pub windows_listed: bool,
    /// The pointer can be left out of the picture.
    pub pointer_hidden: bool,
    /// The smooth cursor (pointer left out, drawn back by the editing).
    pub smooth_cursor: bool,
    /// The mouse and keyboard are seen while recording (clicks, typing).
    pub input_watched: bool,
    /// "Hide Rekko in recordings" works.
    pub hide_own: bool,
    /// The camera bubble.
    pub camera: bool,
    /// Drawing on the screen while recording.
    pub drawing: bool,
    /// The graphics card's encoder.
    pub gpu_encoder: bool,
}

#[derive(Serialize)]
pub struct Capabilities {
    pub capture_supported: bool,
    pub cursor_toggle: bool,
    pub border_toggle: bool,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SourceSel {
    Monitor { id: String },
    Window { id: String },
    /// Part of a screen: `monitor` is the screen's id, the rectangle is in
    /// physical pixels relative to its top-left corner.
    Area { monitor: String, x: u32, y: u32, width: u32, height: u32 },
}

impl SourceSel {
    /// The rectangle of an area source.
    pub fn area(&self) -> Option<Area> {
        match *self {
            SourceSel::Area { x, y, width, height, .. } => Some(Area { x, y, width, height }),
            _ => None,
        }
    }
}

/// Video resolution: the source's own, or a preset height (the width
/// follows the source's shape; never larger than the source).
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Resolution {
    #[default]
    #[serde(rename = "original")]
    Original,
    #[serde(rename = "2160")]
    P2160,
    #[serde(rename = "1440")]
    P1440,
    #[serde(rename = "1080")]
    P1080,
    #[serde(rename = "720")]
    P720,
    #[serde(rename = "480")]
    P480,
    #[serde(rename = "360")]
    P360,
    #[serde(rename = "240")]
    P240,
    #[serde(rename = "144")]
    P144,
}

impl Resolution {
    /// Video height of the preset; `None` = the source's own size.
    pub fn height(self) -> Option<u32> {
        match self {
            Resolution::Original => None,
            Resolution::P2160 => Some(2160),
            Resolution::P1440 => Some(1440),
            Resolution::P1080 => Some(1080),
            Resolution::P720 => Some(720),
            Resolution::P480 => Some(480),
            Resolution::P360 => Some(360),
            Resolution::P240 => Some(240),
            Resolution::P144 => Some(144),
        }
    }
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EncoderPref {
    Auto,
    Gpu,
    Cpu,
}

/// Screen (video with sound) or audio only (microphone and/or system sound).
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Screen,
    Audio,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "kebab-case")]
pub enum CameraCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(rename_all = "lowercase")]
pub enum CameraSize {
    Small,
    Medium,
    Large,
}

/// Camera bubble drawn into the video (Windows only for now).
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Deserialize, Clone, Debug)]
pub struct CameraOptions {
    /// Device id from `list_cameras`; the first camera if missing or gone.
    #[serde(default)]
    pub device: Option<String>,
    pub corner: CameraCorner,
    pub size: CameraSize,
    /// Where the user dragged the bubble; in its corner when missing.
    #[serde(default)]
    pub position: Option<overlay::Spot>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl CameraOptions {
    pub(crate) fn bubble(&self) -> (Corner, BubbleSize) {
        let corner = match self.corner {
            CameraCorner::TopLeft => Corner::TopLeft,
            CameraCorner::TopRight => Corner::TopRight,
            CameraCorner::BottomLeft => Corner::BottomLeft,
            CameraCorner::BottomRight => Corner::BottomRight,
        };
        let size = match self.size {
            CameraSize::Small => BubbleSize::Small,
            CameraSize::Medium => BubbleSize::Medium,
            CameraSize::Large => BubbleSize::Large,
        };
        (corner, size)
    }
}

#[derive(Deserialize, Clone, Debug)]
pub struct RecordOptions {
    #[serde(default)]
    pub mode: Mode,
    /// What to capture; not used in audio-only mode.
    #[serde(default)]
    pub source: Option<SourceSel>,
    #[serde(default)]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub camera: Option<CameraOptions>,
    pub fps: u32,
    /// Video size; the source's own when missing.
    #[serde(default)]
    pub resolution: Resolution,
    pub audio: AudioSel,
    pub cursor: bool,
    pub output_dir: String,
    pub encoder: EncoderPref,
    /// The GPU encoder failed on this PC before (remembered by the UI).
    #[serde(default)]
    pub gpu_known_bad: bool,
    /// File format of video recordings (MP4 with H.264 by default).
    #[serde(default)]
    pub video_format: VideoFormat,
    /// File format of audio-only recordings (M4A by default).
    #[serde(default)]
    pub audio_format: AudioFormat,
    /// Get everything ready (capture, camera, sound, encoder) but write
    /// nothing until `Session::go`, which the countdown calls at zero.
    #[serde(default)]
    pub armed: bool,
    /// Effects turned on in Settings (drawing, cursor, shortcuts, editing…).
    #[serde(default)]
    pub effects: Effects,
    /// Sound kbps and video quality.
    #[serde(default)]
    pub quality: Quality,
    /// Watch what changes on the screen, for the smart zoom and dead time
    /// (see `screen_watch`).
    #[serde(default)]
    pub watch_screen: bool,
    /// Record without the pointer and log it for the smooth cursor (needs
    /// Windows to let the pointer be left out; otherwise it stays in).
    #[serde(default)]
    pub smooth_cursor: bool,
    /// Encoder settings made for screens (High profile, best quality per bit).
    #[serde(default)]
    pub screen_tuned: bool,
}

#[derive(Serialize, Clone)]
pub struct StartInfo {
    pub path: String,
    pub devices: AudioDevices,
    /// Name of the camera drawn into the video, if any.
    pub camera: Option<String>,
    pub encoder: &'static str,
}

/// What the editing pass after the recording needs.
#[derive(Clone)]
pub struct EditInput {
    pub config: WriterConfig,
    pub log: EventLog,
    pub effects: Effects,
}

#[derive(Serialize, Clone)]
pub struct Finished {
    /// The (last) saved file.
    pub path: String,
    /// Every saved file, in order. More than one if the encoder had to be
    /// replaced during the recording.
    pub parts: Vec<String>,
    pub duration_ms: u64,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub encoder: &'static str,
    /// The GPU encoder failed during this recording (CPU was used instead).
    pub gpu_failed: bool,
    /// Saved, but with a caveat worth telling the user.
    pub warning: Option<String>,
    /// The editing pass runs next (see `post`).
    pub editing: bool,
    #[serde(skip)]
    pub edit: Option<EditInput>,
}

#[derive(Serialize, Debug)]
pub struct StopError {
    pub message: String,
    /// The failure involved the GPU encoder; the UI switches to CPU next time.
    pub gpu_failed: bool,
}

#[derive(Serialize)]
pub struct Status {
    /// "idle" | "starting" | "recording" | "ended"
    pub state: &'static str,
    pub elapsed_ms: u64,
    pub frames: u64,
    pub dropped: u64,
    pub size_bytes: u64,
    pub width: u32,
    pub height: u32,
    pub path: Option<String>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub encoder: &'static str,
    pub mic_level: f32,
    pub system_level: f32,
    pub paused: bool,
    /// Everything is ready to write (the encoder is open); an armed
    /// recording waits for `go` from here.
    pub ready: bool,
}

impl Status {
    pub fn idle() -> Self {
        Status {
            state: "idle",
            elapsed_ms: 0,
            frames: 0,
            dropped: 0,
            size_bytes: 0,
            width: 0,
            height: 0,
            path: None,
            error: None,
            notice: None,
            encoder: "gpu",
            mic_level: 0.0,
            system_level: 0.0,
            paused: false,
            ready: false,
        }
    }
}

pub(crate) fn encoder_label(hardware: bool) -> &'static str {
    if hardware {
        "gpu"
    } else {
        "cpu"
    }
}

// ---------------------------------------------------------------------------
// GPU encoder self-test
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize, PartialEq, Eq, Debug)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum GpuProbe {
    Pending,
    Ok,
    Failed { reason: String },
}

pub struct ProbeCell {
    state: Mutex<GpuProbe>,
    cv: Condvar,
}

impl ProbeCell {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(GpuProbe::Pending), cv: Condvar::new() })
    }

    pub fn get(&self) -> GpuProbe {
        self.state.lock().clone()
    }

    /// Waits for the self-test (it normally finishes within a few seconds of
    /// launch, long before the first recording).
    pub fn wait(&self, timeout: Duration) -> GpuProbe {
        let mut s = self.state.lock();
        if *s == GpuProbe::Pending {
            let _ = self.cv.wait_for(&mut s, timeout);
        }
        s.clone()
    }

    pub(crate) fn set(&self, v: GpuProbe) {
        *self.state.lock() = v;
        self.cv.notify_all();
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn even(v: u32) -> u32 {
    v & !1
}

// ---------------------------------------------------------------------------
// Output format self-test
// ---------------------------------------------------------------------------

/// Whether an output format works on this PC.
#[derive(Serialize, Clone, Debug)]
pub struct FormatStatus {
    pub id: &'static str,
    pub ok: bool,
    /// Why it can't be used, for the UI.
    pub reason: Option<&'static str>,
}

/// Formats found so far by `probe_formats`; `None` until it has run.
pub type FormatsCell = Arc<Mutex<Option<Vec<FormatStatus>>>>;

/// Writes a tiny file in every output format, in the background, and keeps
/// which ones work (a missing encoder fails within a second).
pub fn spawn_format_probe(cell: FormatsCell) {
    std::thread::Builder::new()
        .name("rekko-format-probe".into())
        .spawn(move || {
            crate::recorder::ensure_com();
            let tests = VideoFormat::ALL
                .iter()
                .map(|f| (f.id(), f.encoding(), f.missing()))
                .chain(AudioFormat::ALL.iter().map(|f| (f.id(), f.encoding(), f.missing())));
            let mut found = Vec::new();
            for (id, encoding, missing) in tests {
                let path = std::env::temp_dir().join(format!("rekko-format-test-{}-{id}.{}", std::process::id(), encoding.ext));
                let (tx, rx) = mpsc::channel();
                let test_path = path.clone();
                std::thread::spawn(move || {
                    crate::recorder::ensure_com();
                    let _ = tx.send(mf_writer::format_test(encoding, &test_path));
                });
                let result = rx
                    .recv_timeout(Duration::from_secs(15))
                    .unwrap_or_else(|_| Err("the encoder stopped responding".into()));
                let result = result.and_then(|()| {
                    if file_size(&path) > 0 {
                        Ok(())
                    } else {
                        Err("the file is empty".into())
                    }
                });
                let _ = std::fs::remove_file(&path);
                if let Err(e) = &result {
                    log::warn!("output format {id} unavailable: {e}");
                }
                found.push(FormatStatus { id, ok: result.is_ok(), reason: result.err().map(|_| missing) });
            }
            log::info!(
                "output formats available: {}",
                found.iter().filter(|f| f.ok).map(|f| f.id).collect::<Vec<_>>().join(", ")
            );
            *cell.lock() = Some(found);
        })
        .ok();
}


/// A new file name like `Rekko 2026-12-13 11-23-37.mp4` in `dir`.
pub fn unique_path(dir: &Path, ext: &str) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
    let mut p = dir.join(format!("Rekko {stamp}.{ext}"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("Rekko {stamp} ({n}).{ext}"));
        n += 1;
    }
    p
}

pub(crate) fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

pub(crate) fn hns(d: Duration) -> i64 {
    (d.as_nanos() / 100) as i64
}

pub(crate) fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}
