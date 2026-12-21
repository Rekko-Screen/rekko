//! Screen/window recording: Windows Graphics Capture for frames, our own
//! Media Foundation sink-writer pipeline (`mf_writer`) for H.264 + AAC.
//! Also records sound alone (audio-only mode, `.m4a`) and draws the camera
//! bubble (`camera` + `overlay`) into the video.
//!
//! Requires Windows 10 version 1903 (build 18362) or newer.
//!
//! How a recording is protected from being lost:
//! 1. Files are fragmented MP4: everything written so far stays playable,
//!    even if the encoder or the app dies.
//! 2. The encoder is pushed frames (it never "asks" for them), and its
//!    progress is watched. If it fails or stalls, it is replaced on the fly
//!    (GPU → CPU, or a fresh CPU encoder) and recording continues in a new
//!    part file. Nothing stops the recording except the user.
//! 3. Saving runs under a watchdog, so "Saving…" can never hang forever.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};
use windows_capture::capture::{CaptureControl, Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::{GraphicsCaptureApi, InternalCaptureControl};
use windows_capture::monitor::Monitor;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings,
    MinimumUpdateIntervalSettings, SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

use crate::audio::{AudioDevices, AudioPump, AudioSel, Levels};
use crate::area_outline::AreaOutline;
use crate::camera::{self, Camera};
use crate::compose::Layout;
use crate::effects::Effects;
use crate::events::EventLog;
use crate::input_hook::Watcher;
use crate::live::Live;
use crate::formats::{AudioFormat, Encoding, Quality, VideoFormat};
use crate::framing::{self, Area, Framing};
use crate::mf_writer::{self, FrameReader, Mp4Writer, VideoFrame, WriterConfig, HNS_PER_SEC};
use crate::nv12::Matrix;
use crate::overlay::{self, BubbleSize, Corner, Placement, Tile};
use crate::pacing::Pacer;

/// Largest frame dimension the H.264 Media Foundation encoders accept.
const MAX_H264_DIM: u32 = 4096;
/// Encoder made no progress for this long while frames were waiting = stalled.
const STALL_TIMEOUT: Duration = Duration::from_secs(6);
/// While saving: give up if the file stops growing for this long.
const FINISH_IDLE_TIMEOUT: Duration = Duration::from_secs(20);
/// Repeat the last frame when the screen hasn't changed for this long, so
/// the video track stays continuous (and in step with audio).
const REPEAT_AFTER: Duration = Duration::from_millis(500);
/// How many times a stalled CPU encoder may be replaced in one recording.
const MAX_RESTARTS: u32 = 3;
/// Smallest part file worth keeping when it couldn't be closed cleanly.
const MIN_KEEP_BYTES: u64 = 16 * 1024;

type BoxError = Box<dyn std::error::Error + Send + Sync>;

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

/// Camera bubble drawn into the video.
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
    /// Convert the picture on the graphics card instead of the processor.
    #[serde(default)]
    pub gpu_convert: bool,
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

fn encoder_label(hardware: bool) -> &'static str {
    if hardware {
        "gpu"
    } else {
        "cpu"
    }
}

// ---------------------------------------------------------------------------
// COM / WinRT
// ---------------------------------------------------------------------------

/// WinRT and Media Foundation calls need COM initialised on the calling
/// thread. Tauri runs our blocking work on pool threads that never do that,
/// so initialise the multithreaded apartment once per thread. On a thread
/// that is already STA (e.g. the UI thread) this is a harmless no-op.
pub fn ensure_com() {
    use std::cell::Cell;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    thread_local!(static INIT: Cell<bool> = const { Cell::new(false) });
    INIT.with(|done| {
        if !done.get() {
            // S_OK / S_FALSE / RPC_E_CHANGED_MODE are all fine for our use.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            done.set(true);
        }
    });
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

    fn set(&self, v: GpuProbe) {
        *self.state.lock() = v;
        self.cv.notify_all();
    }
}

fn even(v: u32) -> u32 {
    v & !1
}

/// Runs the GPU encoder self-test on a background thread.
pub fn spawn_gpu_probe(cell: Arc<ProbeCell>) {
    std::thread::Builder::new()
        .name("rekko-gpu-probe".into())
        .spawn(move || {
            let result = run_gpu_probe();
            if let Err(e) = &result {
                log::warn!("GPU encoder self-test failed: {e}");
            }
            cell.set(match result {
                Ok(()) => GpuProbe::Ok,
                Err(reason) => GpuProbe::Failed { reason },
            });
        })
        .ok();
}

fn run_gpu_probe() -> Result<(), String> {
    ensure_com();
    // Test at the main display's resolution: encoder limits depend on size.
    let (w, h) = Monitor::primary()
        .ok()
        .and_then(|m| Some((even(m.width().ok()?), even(m.height().ok()?))))
        .filter(|&(w, h)| (64..=MAX_H264_DIM).contains(&w) && (64..=MAX_H264_DIM).contains(&h))
        .unwrap_or((1920, 1080));

    let path = std::env::temp_dir().join(format!("rekko-gpu-selftest-{}.mp4", std::process::id()));
    let (tx, rx) = mpsc::channel();
    let test_path = path.clone();
    std::thread::spawn(move || {
        ensure_com();
        let _ = tx.send(mf_writer::self_test(w, h, 60, true, &test_path));
    });

    // A broken driver can hang forever instead of failing: treat that as a failure.
    let result = rx
        .recv_timeout(Duration::from_secs(25))
        .unwrap_or_else(|_| Err("the GPU encoder stopped responding".into()));
    let size = file_size(&path);
    let _ = std::fs::remove_file(&path);
    result?;
    if size < 1024 {
        return Err("the GPU encoder produced an empty file".into());
    }
    Ok(())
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
            ensure_com();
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
                    ensure_com();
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

// ---------------------------------------------------------------------------
// Source enumeration
// ---------------------------------------------------------------------------

pub fn capabilities() -> Capabilities {
    ensure_com();
    Capabilities {
        capture_supported: GraphicsCaptureApi::is_supported().unwrap_or(false),
        cursor_toggle: GraphicsCaptureApi::is_cursor_settings_supported().unwrap_or(false),
        border_toggle: GraphicsCaptureApi::is_border_settings_supported().unwrap_or(false),
    }
}

pub fn list_sources() -> Result<Sources, String> {
    ensure_com();
    let primary = Monitor::primary().ok().map(|m| m.as_raw_hmonitor() as usize);

    let monitors = Monitor::enumerate()
        .map_err(|e| format!("Can't list displays: {e}"))?
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let raw = m.as_raw_hmonitor() as usize;
            MonitorInfo {
                id: raw.to_string(),
                name: format!("Screen {}", i + 1),
                width: m.width().unwrap_or(0),
                height: m.height().unwrap_or(0),
                refresh_rate: m.refresh_rate().unwrap_or(60),
                primary: Some(raw) == primary,
            }
        })
        .collect();

    let own_pid = std::process::id();
    let windows = Window::enumerate()
        .map_err(|e| format!("Can't list windows: {e}"))?
        .into_iter()
        .filter_map(|w| {
            let title = w.title().ok()?.trim().to_string();
            if title.is_empty() || w.process_id().ok()? == own_pid {
                return None;
            }
            let (width, height) = (w.width().unwrap_or(0), w.height().unwrap_or(0));
            if width < 64 || height < 64 {
                return None;
            }
            Some(WindowInfo {
                id: (w.as_raw_hwnd() as usize).to_string(),
                title,
                process: w.process_name().unwrap_or_default(),
                width,
                height,
            })
        })
        .collect();

    Ok(Sources { monitors, windows })
}

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

/// The active writer and its timeline. The audio pump reads `epoch` under
/// the same lock, so it re-syncs whenever the writer is replaced.
pub struct Slot {
    pub writer: Option<Mp4Writer>,
    /// Wall-clock instant of time 0 in the current file.
    pub epoch: Option<Instant>,
    /// Capture timestamp (100 ns) that corresponds to time 0.
    origin_ts: Option<i64>,
    /// Last frame written (with the camera bubble, if any).
    last_frame: Option<VideoFrame>,
    /// Last screen picture without the camera bubble (redrawn while the
    /// screen is still, so the camera keeps moving).
    last_base: Option<VideoFrame>,
    last_write: Option<Instant>,
    /// Video timestamps: captured frames keep theirs, repeats fill gaps only.
    pacer: Pacer,
    /// Encoded-frame count and when it last changed (stall detection).
    progress: (u64, Instant),
    restarts: u32,
    /// Bumped for every new file, so the audio pump restarts its timeline.
    pub generation: u64,
}

/// A writer that was replaced mid-recording and is being closed.
struct Retired {
    path: PathBuf,
    fragmented: bool,
    has_data: bool,
    done: mpsc::Receiver<Result<(), String>>,
}

/// Fixed per-recording settings.
struct Plan {
    dir: PathBuf,
    base: PathBuf,
    fps: u32,
    resolution: Resolution,
    /// Part of the captured screen to record (area sources).
    area: Option<Area>,
    audio: bool,
    /// False in audio-only mode.
    video: bool,
    camera: Option<(Corner, BubbleSize)>,
    allow_fallback: bool,
    /// Container and codecs of the files.
    encoding: Encoding,
    quality: Quality,
    screen_tuned: bool,
    gpu_convert: bool,
}

impl Plan {
    fn what(&self) -> &'static str {
        if self.video {
            "video"
        } else {
            "audio"
        }
    }

    fn ext(&self) -> String {
        self.base.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into())
    }
}

/// State shared between the capture thread, the audio pump, the ticker and the UI.
pub struct Shared {
    pub slot: Mutex<Slot>,
    plan: Plan,
    /// All files of this recording in order; the last one is being written.
    parts: Mutex<Vec<PathBuf>>,
    retired: Mutex<Vec<Retired>>,
    config: Mutex<Option<WriterConfig>>,
    pub frames: AtomicU64,
    pub dropped: AtomicU64,
    /// Frames the ticker repeated (still screen, or the camera moving).
    pub repeated: AtomicU64,
    /// Captured frames that had to be moved after the previous frame (should
    /// stay 0; a rising count means the video stutters).
    pub adjusted: AtomicU64,
    /// Longest wait for the writer lock in the capture callback since the
    /// last log line, in microseconds (a busy lock means dropped frames).
    pub lock_wait_us: AtomicU64,
    pub closed: AtomicBool,
    pub stopping: AtomicBool,
    /// The recording can't continue (no encoder works any more).
    pub fatal: AtomicBool,
    pub error: Mutex<Option<String>>,
    pub notice: Mutex<Option<String>>,
    pub last_encoder_error: Mutex<Option<String>>,
    pub size: Mutex<(u32, u32)>,
    pub first_frame_at: Mutex<Option<Instant>>,
    pub hardware: AtomicBool,
    pub gpu_failed: AtomicBool,
    pub levels: Levels,
    pub paused: AtomicBool,
    /// Prepared but not writing yet (see `RecordOptions::armed`).
    pub armed: AtomicBool,
    /// The encoder is open and the recording can write.
    ready: AtomicBool,
    /// When the current pause began, and the total of earlier pauses.
    pause: Mutex<(Option<Instant>, Duration)>,
    /// Discarding (restart): skip converting files that are about to be deleted.
    discard: AtomicBool,
    /// Shared with the live preview (see `camera::shared`): dropping it
    /// stops the camera only if the preview isn't using it.
    camera: Mutex<Option<Arc<Camera>>>,
    /// Camera bubble for the newest camera picture: (picture seq, diameter, tile).
    tile: Mutex<Option<(u64, usize, Arc<Tile>)>>,
    /// Effects drawn live and the log of what happened.
    pub live: Live,
    /// Pictures for the screen watch, and its thread (it returns what changed).
    screen_tx: Mutex<Option<mpsc::SyncSender<ScreenLook>>>,
    screen_thread: Mutex<Option<std::thread::JoinHandle<Vec<crate::screen_watch::Change>>>>,
    /// Recording time (ms) of the last picture sent to the screen watch.
    screen_sent: AtomicU64,
}

/// One picture for the screen watch: when, the picture, its size, the mouse.
type ScreenLook = (u64, VideoFrame, u32, u32, Option<(f32, f32)>);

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

/// Temporary file used while a recording is converted to a regular MP4.
fn converting_path(p: &Path) -> PathBuf {
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "mp4".into());
    p.with_extension(format!("converting.{ext}"))
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

fn hns(d: Duration) -> i64 {
    (d.as_nanos() / 100) as i64
}

fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

impl Shared {
    fn new(plan: Plan, hardware: bool, live: Live) -> Self {
        Self {
            slot: Mutex::new(Slot {
                writer: None,
                epoch: None,
                origin_ts: None,
                last_frame: None,
                last_base: None,
                last_write: None,
                pacer: Pacer::new(plan.fps),
                progress: (0, Instant::now()),
                restarts: 0,
                generation: 0,
            }),
            parts: Mutex::new(vec![plan.base.clone()]),
            plan,
            retired: Mutex::new(Vec::new()),
            config: Mutex::new(None),
            frames: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            repeated: AtomicU64::new(0),
            adjusted: AtomicU64::new(0),
            lock_wait_us: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            stopping: AtomicBool::new(false),
            fatal: AtomicBool::new(false),
            error: Mutex::new(None),
            notice: Mutex::new(None),
            last_encoder_error: Mutex::new(None),
            size: Mutex::new((0, 0)),
            first_frame_at: Mutex::new(None),
            hardware: AtomicBool::new(hardware),
            gpu_failed: AtomicBool::new(false),
            levels: Levels::default(),
            paused: AtomicBool::new(false),
            armed: AtomicBool::new(false),
            ready: AtomicBool::new(false),
            pause: Mutex::new((None, Duration::ZERO)),
            discard: AtomicBool::new(false),
            camera: Mutex::new(None),
            tile: Mutex::new(None),
            live,
            screen_tx: Mutex::new(None),
            screen_thread: Mutex::new(None),
            screen_sent: AtomicU64::new(u64::MAX),
        }
    }

    /// Starts watching the screen on a thread of its own (pictures that
    /// arrive while it is busy are skipped).
    fn start_screen_watch(&self) {
        let (tx, rx) = mpsc::sync_channel::<ScreenLook>(2);
        let handle = std::thread::Builder::new().name("rekko-screen-watch".into()).spawn(move || {
            let mut watch = crate::screen_watch::ScreenWatch::default();
            for (t, frame, w, h, pointer) in rx {
                if !watch.wants(t) {
                    continue;
                }
                let len = (w * h) as usize;
                let _ = frame.read(len, |src| watch.look(t, &src[..len], w as usize, w as usize, h as usize, pointer));
            }
            watch.changes
        });
        match handle {
            Ok(h) => {
                *self.screen_tx.lock() = Some(tx);
                *self.screen_thread.lock() = Some(h);
            }
            Err(e) => log::warn!("screen not watched: {e}"),
        }
    }

    /// Hands a recorded picture to the screen watch, about ten a second.
    fn watch_screen(&self, frame: &VideoFrame, w: u32, h: u32) {
        let Some(t) = self.rec_ms(None) else { return };
        let last = self.screen_sent.load(Ordering::Relaxed);
        if last != u64::MAX && t < last + crate::screen_watch::LOOK_EVERY_MS && t >= last {
            return;
        }
        if let Some(tx) = self.screen_tx.lock().as_ref() {
            if tx.try_send((t, frame.clone(), w, h, self.live.pointer_share())).is_ok() {
                self.screen_sent.store(t, Ordering::Relaxed);
            }
        }
    }

    /// Stops the screen watch and returns what changed (None if it didn't run).
    fn finish_screen_watch(&self) -> Option<Vec<crate::screen_watch::Change>> {
        drop(self.screen_tx.lock().take());
        let handle = self.screen_thread.lock().take()?;
        handle.join().ok()
    }

    /// Time on the recording's timeline (ms) of something that happened at
    /// `at` (now if None). None while nothing is being written: before the
    /// start, counting down, paused or stopping.
    pub fn rec_ms(&self, at: Option<Instant>) -> Option<u64> {
        if self.armed.load(Ordering::SeqCst)
            || self.paused.load(Ordering::SeqCst)
            || self.stopping.load(Ordering::SeqCst)
            || self.first_frame_at.lock().is_none()
        {
            return None;
        }
        let ago = at.map(|a| a.elapsed()).unwrap_or_default();
        Some(self.elapsed().saturating_sub(ago).as_millis() as u64)
    }

    fn current_path(&self) -> PathBuf {
        self.parts.lock().last().cloned().unwrap_or_else(|| self.plan.base.clone())
    }

    /// Recorded time, without pauses.
    fn elapsed(&self) -> Duration {
        let Some(start) = *self.first_frame_at.lock() else { return Duration::ZERO };
        let (since, total) = *self.pause.lock();
        let now = since.unwrap_or_else(Instant::now);
        now.saturating_duration_since(start).saturating_sub(total)
    }

    /// Opens a writer for the current part file and resets the timeline.
    fn open_writer(&self, slot: &mut Slot) -> Result<(), String> {
        let mut cfg = self.config.lock().ok_or("no frame size yet")?;
        cfg.hardware = self.hardware.load(Ordering::SeqCst);
        let writer = Mp4Writer::create(&self.current_path(), &cfg)?;
        slot.writer = Some(writer);
        slot.epoch = Some(Instant::now());
        slot.origin_ts = None;
        slot.pacer.reset();
        slot.progress = (0, Instant::now());
        slot.generation += 1;
        *self.last_encoder_error.lock() = None;
        Ok(())
    }

    /// First frame: sizes the video and opens the first writer.
    fn begin(&self, slot: &mut Slot, w: u32, h: u32) -> Result<(), String> {
        let cfg = WriterConfig {
            width: w,
            height: h,
            fps: self.plan.fps,
            bitrate: framing::bitrate_for(w, h, self.plan.fps, &self.plan.quality),
            audio_kbps: self.plan.quality.audio_kbps(),
            audio: self.plan.audio,
            video: true,
            hardware: self.hardware.load(Ordering::SeqCst),
            encoding: self.plan.encoding,
            tuned: self.plan.screen_tuned,
        };
        *self.config.lock() = Some(cfg);
        *self.size.lock() = (w, h);
        match self.open_writer(slot) {
            Ok(()) => {}
            Err(e) if cfg.hardware && self.plan.allow_fallback => {
                log::warn!("GPU encoder failed to start: {e}");
                self.hardware.store(false, Ordering::SeqCst);
                self.gpu_failed.store(true, Ordering::SeqCst);
                self.open_writer(slot)?;
                *self.notice.lock() =
                    Some("The GPU encoder didn't start on this PC, so Rekko is using the CPU encoder.".into());
            }
            Err(e) => return Err(e),
        }
        self.ready.store(true, Ordering::SeqCst);
        if !self.armed.load(Ordering::SeqCst) {
            self.first_frame_at.lock().get_or_insert_with(Instant::now);
        }
        Ok(())
    }

    /// Audio-only mode: opens the writer right away (there are no frames).
    fn begin_audio(&self) -> Result<(), String> {
        *self.config.lock() =
            Some(WriterConfig {
                width: 0,
                height: 0,
                fps: 30,
                bitrate: 0,
                audio_kbps: self.plan.quality.audio_kbps(),
                audio: true,
                video: false,
                hardware: false,
                encoding: self.plan.encoding,
                tuned: false,
            });
        let mut slot = self.slot.lock();
        self.open_writer(&mut slot)?;
        self.ready.store(true, Ordering::SeqCst);
        if !self.armed.load(Ordering::SeqCst) {
            self.first_frame_at.lock().get_or_insert_with(Instant::now);
        }
        Ok(())
    }

    /// The camera bubble for the newest camera picture and where it goes in a
    /// `w × h` frame. Rebuilt only when the camera delivers a new picture.
    fn camera_tile(&self, w: u32, h: u32) -> Option<(Arc<Tile>, Placement)> {
        let (corner, size) = self.plan.camera?;
        // Follows the bubble live when the user drags it during a recording.
        let place = overlay::placement_at(w as usize, h as usize, corner, size, overlay::spot())?;
        let picture = self.camera.lock().as_ref()?.latest()?;
        if picture.cutout {
            self.live.silhouette();
        }
        let mut cache = self.tile.lock();
        if let Some((seq, d, tile)) = cache.as_ref() {
            if *seq == picture.seq && *d == place.d {
                return Some((tile.clone(), place));
            }
        }
        let tile = Arc::new(overlay::build_tile_with(
            &picture.bgra,
            picture.width * 4,
            picture.width,
            picture.height,
            place.d,
            Matrix::for_height(h),
            true,
            picture.cutout,
        )?);
        *cache = Some((picture.seq, place.d, tile.clone()));
        Some((tile, place))
    }

    /// `base` (the screen picture) with everything drawn live: the layout,
    /// the drawing, the cursor, the camera bubble and the shortcuts. `base`
    /// itself when there is nothing to draw.
    fn decorate(&self, base: &VideoFrame) -> VideoFrame {
        let (w, h) = *self.size.lock();
        let live = &self.live;
        let layout = live.layout();
        let rec = self.rec_ms(None);
        let extras = live.extras(w, h, layout);
        let attempt = if layout == Layout::Screen {
            let tile = self.camera_tile(w, h);
            if self.plan.camera.is_some() {
                live.bubble(rec, tile.as_ref().map(|t| t.1));
            }
            if tile.is_none() && extras.is_empty() {
                return base.clone();
            }
            base.edited(w, h, |d| {
                live.draw_under(&extras, d, w, h);
                if let Some((tile, p)) = &tile {
                    overlay::composite(d, w as usize, h as usize, tile, p.x, p.y);
                }
                live.draw_over(&extras, d, w, h);
            })
        } else {
            live.bubble(rec, None);
            let m = Matrix::for_height(h);
            let picture = self.camera.lock().as_ref().and_then(|c| c.latest());
            let cam = picture.and_then(|p| live.camera_frame(&p, m));
            let len = (w * h * 3 / 2) as usize;
            VideoFrame::filled(w, h, |d| {
                let drawn = base.read(len, |src| live.draw_layout(d, w, h, &src[..len], cam.as_deref(), layout));
                if drawn.is_err() {
                    let (y, uv) = d.split_at_mut((w * h) as usize);
                    y.fill(16);
                    uv.fill(128);
                }
                live.draw_under(&extras, d, w, h);
                live.draw_over(&extras, d, w, h);
            })
        };
        attempt.unwrap_or_else(|e| {
            log::warn!("live drawing skipped: {e}");
            base.clone()
        })
    }

    /// Closes a writer on a helper thread (it may hang if it is broken).
    fn retire(&self, writer: Mp4Writer, path: PathBuf, end: Option<i64>) {
        let (tx, rx) = mpsc::channel();
        let fragmented = writer.fragmented;
        let has_data = writer.has_data();
        std::thread::spawn(move || {
            ensure_com();
            let _ = tx.send(writer.finish(end));
        });
        self.retired.lock().push(Retired { path, fragmented, has_data, done: rx });
    }

    /// Replaces a failed or stalled writer and keeps recording in a new part
    /// file. Only gives up when no encoder works any more.
    fn failover(&self, slot: &mut Slot, reason: &str) -> Result<(), String> {
        let at = mmss(self.elapsed());
        log::warn!("encoder problem at {at}: {reason}");
        let old_path = self.current_path();
        if let Some(old) = slot.writer.take() {
            let end = slot.epoch.map(|e| hns(e.elapsed()));
            self.retire(old, old_path.clone(), end);
        }
        slot.epoch = None;

        let was_gpu = self.hardware.load(Ordering::SeqCst);
        if was_gpu && self.plan.allow_fallback {
            self.hardware.store(false, Ordering::SeqCst);
            self.gpu_failed.store(true, Ordering::SeqCst);
        } else if slot.restarts < MAX_RESTARTS {
            slot.restarts += 1;
        } else {
            let what = self.plan.what();
            let msg = format!("The {what} encoder keeps failing ({reason}). Recording stopped; what was recorded is saved.");
            *self.error.lock() = Some(msg.clone());
            self.fatal.store(true, Ordering::SeqCst);
            return Err(msg);
        }

        // Next part file next to the first one.
        let n = self.parts.lock().len() + 1;
        let stem = self.plan.base.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = self.plan.ext();
        let mut next = self.plan.dir.join(format!("{stem} (part {n}).{ext}"));
        let mut k = 2;
        while next.exists() {
            next = self.plan.dir.join(format!("{stem} (part {n}-{k}).{ext}"));
            k += 1;
        }
        crate::recovery::recording_part(&self.plan.base.to_string_lossy(), &next.to_string_lossy());
        self.parts.lock().push(next);

        if let Err(e) = self.open_writer(slot) {
            let what = self.plan.what();
            let msg = format!("Couldn't restart the {what} encoder ({e}). Recording stopped; what was recorded is saved.");
            *self.error.lock() = Some(msg.clone());
            self.fatal.store(true, Ordering::SeqCst);
            return Err(msg);
        }
        // Start the new file with the current picture.
        if let (Some(frame), Some(w)) = (slot.last_frame.clone(), slot.writer.as_mut()) {
            let _ = w.write_video(&frame, 0);
            slot.pacer.started_at(0);
            slot.last_write = Some(Instant::now());
        }

        let parts = self.parts.lock().len();
        *self.notice.lock() = Some(if was_gpu && self.plan.allow_fallback {
            format!(
                "The GPU encoder stopped working at {at}, so Rekko switched to the CPU encoder and kept \
                 recording. The video will be saved in {parts} parts."
            )
        } else {
            let what = self.plan.what();
            format!("The {what} encoder stalled at {at} and was restarted. The recording will be saved in {parts} parts.")
        });
        Ok(())
    }

    /// Checks the writer's health. Returns a reason if it must be replaced.
    fn check_health(&self, slot: &mut Slot) -> Option<String> {
        if let Some(e) = self.last_encoder_error.lock().take() {
            return Some(e);
        }
        let stats = slot.writer.as_ref()?.video_stats()?;
        if stats.encoded != slot.progress.0 {
            slot.progress = (stats.encoded, Instant::now());
        } else if stats.backlog() > 0 && slot.progress.1.elapsed() >= STALL_TIMEOUT {
            return Some("it stopped encoding frames".into());
        }
        None
    }

    /// Frames allowed to wait inside the encoder before new ones are dropped.
    fn max_backlog(&self) -> u64 {
        let (w, h) = *self.size.lock();
        let frame_bytes = (w as u64 * h as u64 * 3 / 2).max(1);
        (256 * 1024 * 1024 / frame_bytes).min(self.plan.fps as u64 * 2).max(4)
    }

    /// Writes a frame, replacing the writer once if it fails.
    fn write(&self, slot: &mut Slot, frame: &VideoFrame, stamp: Stamp) -> Result<(), String> {
        for attempt in 0..2 {
            let Some(epoch) = slot.epoch else { return Err("no encoder".into()) };
            let time = match stamp {
                // Captured frames use their precise capture time.
                Stamp::Captured(ts) => {
                    let now = hns(epoch.elapsed());
                    let (time, moved) = slot.pacer.captured(ts - *slot.origin_ts.get_or_insert(ts - now));
                    if moved {
                        self.adjusted.fetch_add(1, Ordering::Relaxed);
                    }
                    time
                }
                // A new file already starts with the current picture.
                Stamp::Repeat(_) if attempt > 0 => return Ok(()),
                Stamp::Repeat(time) => {
                    slot.pacer.repeated(time);
                    time
                }
            };
            let Some(w) = slot.writer.as_mut() else { return Err("no encoder".into()) };
            match w.write_video(frame, time) {
                Ok(()) => {
                    slot.last_frame = Some(frame.clone());
                    slot.last_write = Some(Instant::now());
                    return Ok(());
                }
                Err(e) => self.failover(slot, &e)?,
            }
        }
        Err("the video encoder failed twice in a row".into())
    }
}

/// How a video frame is timed.
#[derive(Clone, Copy)]
enum Stamp {
    /// A captured frame with its capture timestamp (100 ns).
    Captured(i64),
    /// A repeated frame at this time on the file's timeline.
    Repeat(i64),
}

// ---------------------------------------------------------------------------
// Capture handler
// ---------------------------------------------------------------------------

struct Handler {
    shared: Arc<Shared>,
    reader: FrameReader,
    /// What is read from each frame and the video size; set by the first frame.
    framing: Option<Framing>,
    /// Minimum spacing between encoded frames, in 100 ns units.
    min_interval: i64,
    last_ts: Option<i64>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Shared>;
    type Error = BoxError;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        let shared = ctx.flags;
        let fps = shared.plan.fps as i64;
        let use_gpu = shared.plan.gpu_convert;
        Ok(Self {
            shared,
            reader: FrameReader::with_gpu(use_gpu),
            framing: None,
            // 85 % of the nominal interval so a 60 Hz source still yields a
            // steady 30 fps (every other frame) despite timestamp jitter.
            min_interval: (HNS_PER_SEC / fps) * 85 / 100,
            last_ts: None,
        })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, _control: InternalCaptureControl) -> Result<(), Self::Error> {
        let shared = self.shared.clone();
        if shared.fatal.load(Ordering::SeqCst) {
            return Err(shared.error.lock().clone().unwrap_or_else(|| "encoder failure".into()).into());
        }
        if shared.stopping.load(Ordering::SeqCst) || shared.paused.load(Ordering::SeqCst) {
            return Ok(());
        }
        // Armed and the encoder already open: wait for the countdown.
        if shared.armed.load(Ordering::SeqCst) && shared.ready.load(Ordering::SeqCst) {
            return Ok(());
        }
        let ts = frame.timestamp()?.Duration;
        if self.last_ts.is_some_and(|last| ts - last < self.min_interval) {
            return Ok(()); // pace to the requested FPS
        }
        ensure_com();

        // The recorded region and the video size are fixed by the first
        // frame; later frames are cropped or padded (e.g. when a recorded
        // window is resized). An area is cropped out of the screen, and a
        // resolution preset scales the result (never up).
        let first = shared.size.lock().0 == 0;
        if first || self.framing.is_none() {
            let Some(f) = framing::plan(
                frame.width(),
                frame.height(),
                shared.plan.area,
                shared.plan.resolution.height(),
                MAX_H264_DIM,
            ) else {
                if shared.plan.area.is_some() && frame.width() >= 2 && frame.height() >= 2 {
                    let msg = "The selected area is outside the screen. Select the area again.".to_string();
                    *shared.error.lock() = Some(msg.clone());
                    return Err(msg.into());
                }
                return Ok(()); // minimised window etc.: wait for a real frame
            };
            if !f.is_unscaled() || shared.plan.area.is_some() {
                log::info!(
                    "frame {}x{}: recording {:?} as {}x{}",
                    frame.width(),
                    frame.height(),
                    f.region,
                    f.width,
                    f.height
                );
            }
            shared.live.set_framing(f.region, f.width, f.height);
            self.framing = Some(f);
        }
        let Some(framing) = self.framing else { return Ok(()) };
        let (w, h) = (framing.width, framing.height);

        // GPU → memory (crop and scale) + colour conversion, outside the lock.
        let vf = match self.reader.read(
            frame.device(),
            frame.device_context(),
            frame.as_raw_texture(),
            frame.width(),
            frame.height(),
            &framing,
        ) {
            Ok(f) => f,
            Err(e) => {
                log::warn!("frame skipped: {e}");
                shared.dropped.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
        };
        shared.watch_screen(&vf, w, h);
        // Camera bubble and live effects: drawn on a copy, outside the lock.
        let out = if shared.plan.camera.is_some() || shared.live.redraws() { shared.decorate(&vf) } else { vf.clone() };

        let waited = Instant::now();
        let mut guard = shared.slot.lock();
        shared.lock_wait_us.fetch_max(waited.elapsed().as_micros() as u64, Ordering::Relaxed);
        let slot = &mut *guard;
        if shared.stopping.load(Ordering::SeqCst) || shared.paused.load(Ordering::SeqCst) {
            return Ok(());
        }
        if slot.writer.is_none() {
            if !first {
                return Ok(()); // being replaced / fatal: handled elsewhere
            }
            if let Err(e) = shared.begin(slot, w, h) {
                let msg = format!("Couldn't start the video encoder: {e}");
                *shared.error.lock() = Some(msg.clone());
                shared.fatal.store(true, Ordering::SeqCst);
                return Err(msg.into());
            }
        }
        // Armed: the first frame only opened the encoder; nothing is written yet.
        if shared.armed.load(Ordering::SeqCst) {
            return Ok(());
        }

        if let Some(reason) = shared.check_health(slot) {
            shared.failover(slot, &reason)?;
        }
        // Encoder behind: drop this frame rather than pile up memory.
        if let Some(stats) = slot.writer.as_ref().and_then(|w| w.video_stats()) {
            if stats.backlog() >= shared.max_backlog() {
                shared.dropped.fetch_add(1, Ordering::Relaxed);
                return Ok(());
            }
        }
        shared.write(slot, &out, Stamp::Captured(ts))?;
        slot.last_base = Some(vf);
        shared.frames.fetch_add(1, Ordering::Relaxed);
        self.last_ts = Some(ts);
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        // The captured window was closed (or the display disconnected).
        self.shared.closed.store(true, Ordering::SeqCst);
        Ok(())
    }
}

/// Background housekeeping: watches the encoder and keeps the video track
/// continuous while the screen is still (capture sends no frames then).
/// With the camera bubble on, a still screen is redrawn at the full frame
/// rate so the camera keeps moving.
fn ticker(shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    ensure_com();
    // The camera moves and live drawings change while the screen is still.
    let camera = shared.plan.camera.is_some() || shared.live.redraws();
    let frame_interval = Duration::from_micros(1_000_000 / shared.plan.fps.max(1) as u64);
    // With the camera, check often so a still screen is filled on time.
    let tick = if camera { (frame_interval / 2).min(Duration::from_millis(100)) } else { Duration::from_millis(100) };
    let repeat_after = shared.slot.lock().pacer.repeat_after(camera, hns(REPEAT_AFTER));
    let mut last_log = Instant::now();
    while !stop.load(Ordering::SeqCst) {
        std::thread::sleep(tick);
        if shared.stopping.load(Ordering::SeqCst)
            || shared.fatal.load(Ordering::SeqCst)
            || shared.paused.load(Ordering::SeqCst)
            || shared.armed.load(Ordering::SeqCst)
        {
            continue;
        }
        let mut guard = shared.slot.lock();
        let slot = &mut *guard;
        if slot.writer.is_none() {
            continue;
        }
        if let Some(reason) = shared.check_health(slot) {
            if shared.failover(slot, &reason).is_err() {
                continue;
            }
        }
        let stats = slot.writer.as_ref().and_then(|w| w.video_stats());
        if last_log.elapsed() >= Duration::from_secs(5) {
            last_log = Instant::now();
            log::info!(
                "t={} captured={} repeated={} adjusted={} dropped={} lock_wait_max={}us encoder={:?} gpu={}",
                mmss(shared.elapsed()),
                shared.frames.load(Ordering::Relaxed),
                shared.repeated.load(Ordering::Relaxed),
                shared.adjusted.load(Ordering::Relaxed),
                shared.dropped.load(Ordering::Relaxed),
                shared.lock_wait_us.swap(0, Ordering::Relaxed),
                stats,
                shared.hardware.load(Ordering::Relaxed)
            );
        }
        if !shared.plan.video {
            continue; // audio only: nothing to repeat
        }
        let behind = stats.is_some_and(|s| s.backlog() >= shared.max_backlog());
        // Repeat only after a real gap (a still screen), on the captured
        // frames' timeline, so repeats never land between captured frames.
        let due = |slot: &Slot| slot.last_write.and_then(|t| slot.pacer.repeat_due(hns(t.elapsed()), repeat_after));
        if due(slot).is_none() || behind || shared.closed.load(Ordering::SeqCst) {
            continue;
        }
        let generation = slot.generation;
        let last_write = slot.last_write;
        let frame = match (camera, slot.last_base.clone()) {
            (true, Some(base)) => {
                // Drawing the bubble copies a whole frame: do it without the
                // lock, so the capture thread never waits behind it.
                drop(guard);
                let frame = shared.decorate(&base);
                guard = shared.slot.lock();
                // A real frame (or a new file) arrived meanwhile: skip.
                if guard.generation != generation || guard.last_write != last_write {
                    continue;
                }
                Some(frame)
            }
            _ => guard.last_frame.clone(),
        };
        let (Some(frame), Some(time)) = (frame, due(&guard)) else { continue };
        if shared.write(&mut guard, &frame, Stamp::Repeat(time)).is_ok() {
            shared.repeated.fetch_add(1, Ordering::Relaxed);
        }
    }
}

// ---------------------------------------------------------------------------
// Recording session
// ---------------------------------------------------------------------------

pub struct Session {
    control: Option<CaptureControl<Handler, BoxError>>,
    audio: Option<AudioPump>,
    ticker: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    /// Outline around a recorded area; removed when recording ends.
    outline: Option<AreaOutline>,
    /// Watches the mouse and keyboard for the live effects.
    input: Option<Watcher>,
    /// Keeps the recording's details on disk while it runs (see `keeper`).
    keeper: Option<JoinHandle<()>>,
    shared: Arc<Shared>,
    done: bool,
}

/// Capture settings shared by recordings and screenshots. `fps`: pace the
/// capture to this rate (recordings); `None` for the default (screenshots).
pub fn capture_settings<T, F>(item: T, show_cursor: bool, fps: Option<u32>, flags: F) -> Settings<F, T>
where
    T: TryInto<windows_capture::settings::GraphicsCaptureItemType>,
{
    let caps = capabilities();
    let cursor = match (caps.cursor_toggle, show_cursor) {
        (true, true) => CursorCaptureSettings::WithCursor,
        (true, false) => CursorCaptureSettings::WithoutCursor,
        (false, _) => CursorCaptureSettings::Default,
    };
    // Windows 11 lets us hide the yellow capture border; Windows 10 always
    // draws it (it is not recorded into the video).
    let border = if caps.border_toggle { DrawBorderSettings::WithoutBorder } else { DrawBorderSettings::Default };
    let interval = match fps {
        Some(fps) if GraphicsCaptureApi::is_minimum_update_interval_supported().unwrap_or(false) => {
            MinimumUpdateIntervalSettings::Custom(Duration::from_micros(1_000_000 / fps.clamp(1, 120) as u64 * 9 / 10))
        }
        _ => MinimumUpdateIntervalSettings::Default,
    };

    Settings::new(
        item,
        cursor,
        border,
        SecondaryWindowSettings::Default,
        interval,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        flags,
    )
}

pub fn parse_handle(id: &str) -> Result<usize, String> {
    id.parse::<usize>().map_err(|_| "Invalid source id".to_string())
}

/// Finalises the MP4 on a helper thread. Returns an error instead of hanging
/// if the encoder makes no progress (file stops growing) for a while.
fn finish_with_watchdog(writer: Mp4Writer, path: &Path, end: Option<i64>) -> Result<(), String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        ensure_com();
        let _ = tx.send(writer.finish(end));
    });
    let mut last_size = file_size(path);
    let mut last_change = Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err("the encoder crashed while saving".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let s = file_size(path);
                if s != last_size {
                    last_size = s;
                    last_change = Instant::now();
                } else if last_change.elapsed() >= FINISH_IDLE_TIMEOUT {
                    return Err("the encoder stopped responding while saving".into());
                }
            }
        }
    }
}

/// How often the details of a recording (size, mouse, clicks…) are written
/// next to it while it runs.
const KEEP_EVERY: Duration = Duration::from_secs(10);

/// Writes the recording's details next to it every `KEEP_EVERY` until it
/// stops: if Rekko crashes, the part recorded is saved at the next start
/// and its edited copy can still follow the mouse and the clicks.
fn keeper(shared: Arc<Shared>) {
    let mut last = Instant::now();
    let mut dropped = false;
    while !shared.stopping.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(250));
        if last.elapsed() < KEEP_EVERY {
            continue;
        }
        last = Instant::now();
        if !shared.plan.video || shared.first_frame_at.lock().is_none() || shared.armed.load(Ordering::SeqCst) {
            continue;
        }
        let Some(config) = *shared.config.lock() else { continue };
        if shared.parts.lock().len() > 1 {
            // Details only fit a recording in one file (as after a stop).
            if !dropped {
                let _ = std::fs::remove_file(crate::studio::sidecar_path(&shared.plan.base));
                dropped = true;
            }
            continue;
        }
        let events = shared.live.snapshot_log();
        let sc = crate::studio::details_of(&config, shared.elapsed().as_millis() as u64, shared.live.effects.keys_live(), events);
        if let Err(e) = crate::studio::save(&shared.plan.base, &sc) {
            log::warn!("couldn't keep the details while recording: {e}");
        }
    }
}

/// Rewrites a finished fragmented MP4 as a regular MP4 (no re-encoding),
/// replacing the original only once the copy is complete.
pub(crate) fn convert_to_regular(path: &Path) -> Result<(), String> {
    convert(path, false)
}

/// Saves what a recording cut short by a crash holds: its fragments are
/// copied into a regular MP4 up to the last one that was written whole.
pub(crate) fn salvage(path: &Path) -> Result<(), String> {
    convert(path, true)
}

fn convert(path: &Path, cut_short: bool) -> Result<(), String> {
    let tmp = converting_path(path);
    let _ = std::fs::remove_file(&tmp);
    let (tx, rx) = mpsc::channel();
    let (src, dst) = (path.to_path_buf(), tmp.clone());
    std::thread::spawn(move || {
        ensure_com();
        let r = if cut_short { mf_writer::salvage_to_mp4(&src, &dst) } else { mf_writer::remux_to_mp4(&src, &dst) };
        let _ = tx.send(r);
    });
    let mut last_size = 0;
    let mut last_change = Instant::now();
    let result = loop {
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(r) => break r,
            Err(mpsc::RecvTimeoutError::Disconnected) => break Err("converter crashed".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let s = file_size(&tmp);
                if s != last_size {
                    last_size = s;
                    last_change = Instant::now();
                } else if last_change.elapsed() >= FINISH_IDLE_TIMEOUT {
                    break Err("converter stopped responding".into());
                }
            }
        }
    };
    let result = result.and_then(|()| {
        // Sanity check: the copy must not have lost data.
        let (a, b) = (file_size(path), file_size(&tmp));
        // (A recording cut short may lose its damaged end.)
        if b < a / 2 && !(cut_short && b > 0) {
            return Err(format!("converted file too small ({b} of {a} bytes)"));
        }
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    log::info!("converted {} to regular MP4: {result:?}", path.display());
    result
}

impl Session {
    /// `hardware`: start with the GPU encoder. `allow_fallback`: switch to the
    /// CPU encoder if the GPU one fails.
    pub fn start(opts: RecordOptions, hardware: bool, allow_fallback: bool) -> Result<(Self, StartInfo), String> {
        ensure_com();
        let video = opts.mode == Mode::Screen;
        let source = if video {
            if !GraphicsCaptureApi::is_supported().unwrap_or(false) {
                return Err("Screen capture needs Windows 10 version 1903 or newer. Please update Windows.".into());
            }
            Some(opts.source.clone().ok_or("Choose a screen, window or area to record.")?)
        } else {
            if !opts.audio.any() {
                return Err("Turn on the microphone or system sound to record audio.".into());
            }
            None
        };
        // The GPU encoder is a video thing.
        let (hardware, allow_fallback) = if video { (hardware, allow_fallback) } else { (false, false) };
        let camera_opts = opts.camera.clone().filter(|_| video);

        let dir = PathBuf::from(&opts.output_dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't create the folder {}: {e}", dir.display()))?;
        let encoding = Encoding::for_recording(video, opts.video_format, opts.audio_format);
        let path = unique_path(&dir, encoding.ext);

        let plan = Plan {
            dir,
            base: path.clone(),
            fps: opts.fps.clamp(1, 120),
            resolution: opts.resolution,
            area: source.as_ref().and_then(SourceSel::area),
            audio: opts.audio.any(),
            video,
            camera: camera_opts.as_ref().map(CameraOptions::bubble),
            allow_fallback,
            encoding,
            quality: opts.quality,
            screen_tuned: opts.screen_tuned,
            gpu_convert: opts.gpu_convert && video,
        };
        let effects = if video { opts.effects.clone() } else { Effects::default() };
        let live = Live::new(effects.clone(), camera_opts.is_some(), source.clone());
        // The smooth cursor: the pointer is left out of the picture and drawn
        // back by the editing (only where Windows can leave it out).
        let smooth_pointer = video && opts.cursor && opts.smooth_cursor && capabilities().cursor_toggle;
        let capture_cursor = opts.cursor && !smooth_pointer;
        if smooth_pointer {
            live.watch_pointer();
        }
        let shared = Arc::new(Shared::new(plan, hardware, live));
        if video && opts.watch_screen {
            shared.start_screen_watch();
        }
        shared.armed.store(opts.armed, Ordering::SeqCst);
        shared.live.begin();
        // A drawing left from before isn't part of this recording.
        crate::ink::INK.lock().clear();

        // Open the camera and audio first so device errors surface before
        // anything starts. A camera already open for the preview is reused.
        let camera_name = match &camera_opts {
            Some(c) => {
                overlay::set_spot(c.position);
                let cam = camera::shared(c.device.clone())?;
                let name = cam.name.clone();
                *shared.camera.lock() = Some(cam);
                Some(name)
            }
            None => None,
        };
        let audio = if opts.audio.any() { Some(AudioPump::start(opts.audio, shared.clone())?) } else { None };
        let devices = audio.as_ref().map(|a| a.devices.clone()).unwrap_or_default();

        let control = match &source {
            Some(SourceSel::Monitor { id }) | Some(SourceSel::Area { monitor: id, .. }) => {
                let m = Monitor::from_raw_hmonitor(parse_handle(id)? as *mut _);
                Some(Handler::start_free_threaded(capture_settings(m, capture_cursor, Some(opts.fps), shared.clone())))
            }
            Some(SourceSel::Window { id }) => {
                let w = Window::from_raw_hwnd(parse_handle(id)? as *mut _);
                if !w.is_valid() {
                    return Err("That window is gone. Pick it again from the list.".into());
                }
                Some(Handler::start_free_threaded(capture_settings(w, capture_cursor, Some(opts.fps), shared.clone())))
            }
            None => None,
        }
        .transpose()
        .map_err(|e| format!("Couldn't start capture: {e}"))?;
        if !video {
            shared.begin_audio().map_err(|e| format!("Couldn't start the audio encoder: {e}"))?;
        }
        // An outline around a recorded area (left out of every capture).
        let outline = match &source {
            Some(SourceSel::Area { monitor, x, y, width, height }) => {
                AreaOutline::show(monitor, Area { x: *x, y: *y, width: *width, height: *height })
            }
            _ => None,
        };

        // The mouse and keyboard, for the cursor, shortcuts, automatic zoom,
        // the drawing's place, and what counts as activity.
        // Always watched for a video: Studio's zoom, cursor highlight,
        // shortcuts and vertical video work from them afterwards. Only
        // shortcuts are kept from the keyboard, never what is typed.
        let input = if video {
            let keyboard = true;
            let sh = shared.clone();
            match Watcher::start(keyboard, smooth_pointer, 33, move |ev| {
                let at = ev.as_ref().map(|e| e.0);
                sh.live.on_input(ev, sh.rec_ms(at));
            }) {
                Ok(w) => Some(w),
                Err(e) => {
                    log::warn!("mouse and keyboard not watched: {e}");
                    None
                }
            }
        } else {
            None
        };

        let stop = Arc::new(AtomicBool::new(false));
        let ticker = std::thread::Builder::new()
            .name("rekko-ticker".into())
            .spawn({
                let (shared, stop) = (shared.clone(), stop.clone());
                move || ticker(shared, stop)
            })
            .map_err(|e| e.to_string())?;

        log::info!(
            "recording started: mode={:?} {:?} format={:?} fps={} resolution={:?} mic={} system={} camera={:?} gpu={hardware} fallback={allow_fallback}",
            opts.mode, source, encoding, opts.fps, opts.resolution, opts.audio.mic, opts.audio.system, camera_name
        );
        let info = StartInfo {
            path: path.to_string_lossy().into_owned(),
            devices,
            camera: camera_name,
            encoder: encoder_label(hardware),
        };
        log::info!("effects: {effects:?}");
        crate::recovery::recording_started(&path.to_string_lossy(), video);
        let keeper = std::thread::Builder::new()
            .name("rekko-keeper".into())
            .spawn({
                let shared = shared.clone();
                move || keeper(shared)
            })
            .map_err(|e| log::warn!("recording details not kept while recording: {e}"))
            .ok();
        Ok((Self { control, audio, ticker: Some((stop, ticker)), outline, input, keeper, shared, done: false }, info))
    }

    pub fn status(&self) -> Status {
        // Audio-only recordings have no capture to end.
        let capture_ended = self.shared.plan.video && self.control.as_ref().is_none_or(|c| c.is_finished());
        let finished = capture_ended || self.shared.fatal.load(Ordering::SeqCst);
        let started = *self.shared.first_frame_at.lock();
        let (width, height) = *self.shared.size.lock();
        let parts = self.shared.parts.lock().clone();
        let mut error = self.shared.error.lock().clone();
        if finished && error.is_none() && self.shared.closed.load(Ordering::SeqCst) {
            error = Some("The recorded window was closed.".into());
        }
        Status {
            state: if finished {
                "ended"
            } else if started.is_some() {
                "recording"
            } else {
                "starting"
            },
            elapsed_ms: started.map(|_| self.shared.elapsed().as_millis() as u64).unwrap_or(0),
            paused: self.shared.paused.load(Ordering::SeqCst),
            frames: self.shared.frames.load(Ordering::Relaxed),
            dropped: self.shared.dropped.load(Ordering::Relaxed),
            size_bytes: parts.iter().map(|p| file_size(p)).sum(),
            width,
            height,
            path: parts.last().map(|p| p.to_string_lossy().into_owned()),
            error,
            notice: self.shared.notice.lock().clone().or_else(|| {
                let err = self.shared.camera.lock().as_ref()?.error()?;
                Some(format!("The camera stopped, so the rest of the video has no camera bubble ({err})."))
            }),
            encoder: encoder_label(self.shared.hardware.load(Ordering::SeqCst)),
            mic_level: Levels::get(&self.shared.levels.mic),
            system_level: Levels::get(&self.shared.levels.system),
            ready: self.shared.ready.load(Ordering::SeqCst),
        }
    }

    /// Starts writing an armed recording, now: the video and sound begin at
    /// this instant (the countdown reaching zero).
    pub fn go(&self) {
        let mut guard = self.shared.slot.lock();
        let slot = &mut *guard;
        if !self.shared.armed.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        if slot.writer.is_some() {
            // A fresh timeline from now; the audio pump starts over with it.
            slot.epoch = Some(now);
            slot.origin_ts = None;
            slot.pacer.reset();
            slot.progress.1 = now;
            slot.last_write = None;
            slot.generation += 1;
            *self.shared.first_frame_at.lock() = Some(now);
        }
        self.shared.armed.store(false, Ordering::SeqCst);
        self.shared.live.begin();
        log::info!("countdown over: recording");
    }

    /// The recorded screen, window or area, when drawing on it is switched on.
    pub fn drawing_source(&self) -> Option<Option<SourceSel>> {
        let live = &self.shared.live;
        (live.effects.drawing && self.shared.plan.video).then(|| live.source().cloned())
    }

    /// Pauses: frames and sound are ignored until `resume`, and the paused
    /// time is cut out of the video.
    pub fn pause(&self) {
        let mut slot = self.shared.slot.lock();
        if self.shared.paused.swap(true, Ordering::SeqCst) {
            return;
        }
        self.shared.pause.lock().0 = Some(Instant::now());
        slot.last_write = None;
        log::info!("paused at {}", mmss(self.shared.elapsed()));
    }

    pub fn resume(&self) {
        let mut guard = self.shared.slot.lock();
        let slot = &mut *guard;
        if !self.shared.paused.load(Ordering::SeqCst) {
            return;
        }
        let gap = {
            let mut p = self.shared.pause.lock();
            let gap = p.0.take().map(|t| t.elapsed()).unwrap_or_default();
            p.1 += gap;
            gap
        };
        // Shift the file's timeline so it continues where it paused.
        if let Some(e) = slot.epoch.as_mut() {
            *e += gap;
        }
        if let Some(o) = slot.origin_ts.as_mut() {
            *o += hns(gap);
        }
        slot.progress.1 = Instant::now();
        slot.last_write = Some(Instant::now());
        self.shared.paused.store(false, Ordering::SeqCst);
        log::info!("resumed after {:.1} s", gap.as_secs_f32());
    }

    /// Stops and throws the recording away (used by "Restart").
    pub fn discard(mut self) {
        self.shared.discard.store(true, Ordering::SeqCst);
        let parts = self.shared.parts.lock().clone();
        let _ = self.shutdown();
        for p in parts {
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(converting_path(&p));
            let _ = std::fs::remove_file(crate::studio::sidecar_path(&p));
        }
        log::info!("recording discarded");
    }

    /// Stops recording and finalises the MP4. Blocks until the file is written.
    pub fn stop(mut self) -> Result<Finished, StopError> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<Finished, StopError> {
        let r = self.shutdown_inner();
        if let Some(k) = self.keeper.take() {
            let _ = k.join();
        }
        // Saved (or nothing to save): no longer a recording to rescue.
        crate::recovery::recording_ended(&self.shared.plan.base.to_string_lossy());
        r
    }

    fn shutdown_inner(&mut self) -> Result<Finished, StopError> {
        self.done = true;
        ensure_com();
        let shared = self.shared.clone();
        // Drawing ends with the recording (and its strokes are wiped).
        crate::draw_overlay::close();
        drop(self.outline.take());
        drop(self.input.take());

        // 1. Stop feeding frames and audio. A pause is closed first so the
        //    paused time isn't added to the end of the video.
        if shared.paused.load(Ordering::SeqCst) {
            self.resume();
        }
        shared.stopping.store(true, Ordering::SeqCst);
        if let Some((stop, handle)) = self.ticker.take() {
            stop.store(true, Ordering::SeqCst);
            let _ = handle.join();
        }
        if let Some(a) = self.audio.take() {
            a.stop();
        }
        let camera = shared.camera.lock().take();
        drop(camera);

        // 2. Close the current file (the last frame is repeated up to "now").
        let duration_ms = shared.elapsed().as_millis() as u64;
        let (writer, epoch) = {
            let mut slot = shared.slot.lock();
            (slot.writer.take(), slot.epoch.take())
        };
        let current = shared.current_path();
        let mut warning = None;
        let mut keep: Vec<PathBuf> = Vec::new();
        let mut current_ok = false;
        // Files that closed cleanly as fragmented MP4: converted to regular MP4 below.
        let mut convert: Vec<PathBuf> = Vec::new();
        if let Some(w) = writer {
            let fragmented = w.fragmented;
            let has_data = w.has_data();
            match finish_with_watchdog(w, &current, epoch.map(|e| hns(e.elapsed()))) {
                Ok(()) => {
                    current_ok = has_data;
                    if fragmented && current_ok {
                        convert.push(current.clone());
                    }
                }
                Err(e) => {
                    log::warn!("finalise failed: {e}");
                    if fragmented && has_data && file_size(&current) >= MIN_KEEP_BYTES {
                        current_ok = true;
                        warning = Some(format!(
                            "The {} was saved, but the encoder didn't close the file cleanly, so the last \
                             few seconds may be missing.",
                            if shared.plan.video { "video" } else { "recording" }
                        ));
                    } else {
                        *shared.error.lock() = Some(format!("Couldn't save the recording: {e}"));
                    }
                }
            }
        }

        // 3. Tear down capture.
        if let Some(e) = self.control.take().and_then(|c| c.stop().err()) {
            log::warn!("capture stop: {e}");
        }

        // 4. Earlier parts (encoder replaced mid-recording): wait a little for
        //    them to close; fragmented files are playable either way.
        let deadline = Instant::now() + Duration::from_secs(5);
        let retired: Vec<Retired> = shared.retired.lock().drain(..).collect();
        let mut earlier = std::collections::HashMap::new();
        for r in retired {
            let wait = deadline.saturating_duration_since(Instant::now());
            let ok = matches!(r.done.recv_timeout(wait), Ok(Ok(())));
            let usable = r.has_data && (ok || (r.fragmented && file_size(&r.path) >= MIN_KEEP_BYTES));
            if usable && ok && r.fragmented {
                convert.push(r.path.clone());
            }
            earlier.insert(r.path.clone(), usable);
        }
        for p in shared.parts.lock().iter() {
            let usable = earlier.get(p).copied().unwrap_or(*p == current && current_ok);
            if usable {
                keep.push(p.clone());
            } else {
                let _ = std::fs::remove_file(p);
            }
        }

        // 5. Convert to the classic MP4 layout every player understands. If
        //    that fails, the fragmented file is kept as it is.
        let discarding = shared.discard.load(Ordering::SeqCst);
        for p in keep.iter().filter(|p| !discarding && convert.contains(p)) {
            if let Err(e) = convert_to_regular(p) {
                log::warn!("conversion of {} failed: {e}", p.display());
            }
        }

        let gpu_failed = shared.gpu_failed.load(Ordering::SeqCst);
        let hardware = shared.hardware.load(Ordering::SeqCst);
        let Some(last) = keep.last().cloned() else {
            let message = shared.error.lock().clone().unwrap_or_else(|| {
                if shared.plan.video {
                    "Nothing was captured. If you picked a window, make sure it isn't minimised.".into()
                } else {
                    "Nothing was recorded.".into()
                }
            });
            return Err(StopError { message, gpu_failed: gpu_failed || hardware });
        };
        if warning.is_none() {
            if let Some(e) = shared.error.lock().clone() {
                warning = Some(e);
            }
        }
        let (width, height) = *shared.size.lock();
        // The editing pass: only for a single, whole file.
        let screen = shared.finish_screen_watch();
        let mut log = shared.live.take_log();
        if let Some(changes) = screen {
            log.screen_watched = true;
            log.screen = changes;
        }
        let effects = shared.live.effects.clone();
        let edit = match *shared.config.lock() {
            // Studio edits it later from the details kept with it.
            Some(config) if !discarding && shared.plan.video => {
                if keep.len() == 1 {
                    Some(EditInput { config, log, effects })
                } else {
                    log::warn!("no Studio details: the recording is in {} parts", keep.len());
                    None
                }
            }
            _ => None,
        };
        log::info!(
            "recording saved: {} part(s), {} ms, captured={} dropped={} warning={warning:?}",
            keep.len(),
            duration_ms,
            shared.frames.load(Ordering::Relaxed),
            shared.dropped.load(Ordering::Relaxed)
        );
        Ok(Finished {
            path: last.to_string_lossy().into_owned(),
            parts: keep.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
            duration_ms,
            size_bytes: keep.iter().map(|p| file_size(p)).sum(),
            width,
            height,
            encoder: encoder_label(hardware),
            gpu_failed,
            warning,
            editing: edit.is_some(),
            edit,
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Safety net (e.g. app exit): finalise so the MP4 stays playable.
        if !self.done {
            let _ = self.shutdown();
        }
    }
}
