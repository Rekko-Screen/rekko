//! Screen, window, area and audio-only recording on Linux and macOS.
//!
//! Screen pictures come from xcap: ScreenCaptureKit on macOS, the X server
//! on Linux X11 (polled at the frame rate, the pointer drawn in from XFixes),
//! PipeWire through the desktop portal on Wayland. Frames become NV12 like on
//! Windows and go to `mf_writer` (FFmpeg) with the sound from `audio`.
//! The mouse, the keyboard and what changes on the screen are logged for the
//! edited copy, as on Windows. The camera bubble (`camera` + `overlay`) and
//! what is drawn on the screen (`ink`, from `draw.rs`) are drawn into each
//! frame, as on Windows.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::audio::{AudioPump, Levels};
use crate::camera::{self, Camera};
use crate::ink::{self, InkMask};
use crate::overlay::{self, BubbleSize, Corner, Tile};
use crate::effects::Effects;
use crate::events::EventLog;
use crate::formats::{Encoding, Quality};
use crate::framing::{self, Area, Framing};
use crate::mf_writer::{self, Mp4Writer, VideoFrame, WriterConfig};
use crate::nv12::{bgra_to_nv12, Matrix};
use crate::scale::Scaler;
use crate::platform::os;
use crate::platform::posix::capture::{Poll, Target};
use crate::platform::posix::input::{Input, Watcher};
use crate::platform::posix::{FrameSource, Picture};

pub use crate::rec_types::*;

/// Largest frame dimension recorded.
const MAX_DIM: u32 = 4096;
/// Repeat the last frame when the screen hasn't changed for this long.
const REPEAT_AFTER: Duration = Duration::from_millis(500);

/// Nothing to set up for a thread here (COM is a Windows thing).
pub fn ensure_com() {}

pub fn capabilities() -> Capabilities {
    let monitors = xcap::Monitor::all().map(|m| !m.is_empty()).unwrap_or(false);
    Capabilities {
        capture_supported: monitors,
        // The pointer can be left out of recordings, except on Wayland.
        cursor_toggle: os::notes().pointer_hidden,
        border_toggle: false,
    }
}

/// The graphics card's encoder: VideoToolbox on macOS (every Mac has it); on
/// Linux, Rekko encodes on the processor.
pub fn spawn_gpu_probe(cell: Arc<ProbeCell>) {
    std::thread::Builder::new()
        .name("rekko-gpu-probe".into())
        .spawn(move || {
            if !cfg!(target_os = "macos") {
                cell.set(GpuProbe::Failed { reason: "Rekko encodes on the processor on Linux.".into() });
                return;
            }
            let path = std::env::temp_dir().join(format!("rekko-gpu-selftest-{}.mp4", std::process::id()));
            let r = mf_writer::self_test(1280, 720, 30, true, &path);
            let size = file_size(&path);
            let _ = std::fs::remove_file(&path);
            cell.set(match r {
                Ok(()) if size > 1024 => GpuProbe::Ok,
                Ok(()) => GpuProbe::Failed { reason: "the encoder produced an empty file".into() },
                Err(reason) => {
                    log::warn!("VideoToolbox self-test failed: {reason}");
                    GpuProbe::Failed { reason }
                }
            });
        })
        .ok();
}

// ---------------------------------------------------------------------------
// Sources
// ---------------------------------------------------------------------------

fn monitor_by_id(id: &str) -> Result<xcap::Monitor, String> {
    let all = xcap::Monitor::all().map_err(|e| format!("Can't list displays: {e}"))?;
    all.into_iter()
        .find(|m| m.id().ok().map(|i| i.to_string()).as_deref() == Some(id))
        .ok_or_else(|| "That screen is no longer connected. Pick it again from the list.".into())
}

fn window_by_id(id: &str) -> Result<xcap::Window, String> {
    let all = xcap::Window::all().map_err(|e| format!("Can't list windows: {e}"))?;
    all.into_iter()
        .find(|w| w.id().ok().map(|i| i.to_string()).as_deref() == Some(id))
        .ok_or_else(|| "That window is gone. Pick it again from the list.".into())
}

/// The screen's size in pixels (points × scale on macOS).
fn pixel_size(m: &xcap::Monitor) -> (u32, u32) {
    let s = m.scale_factor().unwrap_or(1.0).max(0.5);
    let (w, h) = (m.width().unwrap_or(0), m.height().unwrap_or(0));
    if cfg!(target_os = "macos") {
        ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32)
    } else {
        (w, h)
    }
}

pub fn list_sources() -> Result<Sources, String> {
    let monitors = xcap::Monitor::all()
        .map_err(|e| format!("Can't list displays: {e}"))?
        .into_iter()
        .enumerate()
        .map(|(i, m)| {
            let (width, height) = pixel_size(&m);
            MonitorInfo {
                id: m.id().map(|i| i.to_string()).unwrap_or_default(),
                name: format!("Screen {}", i + 1),
                width,
                height,
                refresh_rate: m.frequency().map(|f| f.round() as u32).unwrap_or(60).max(1),
                primary: m.is_primary().unwrap_or(false),
            }
        })
        .collect();
    let own_pid = std::process::id();
    // Wayland shows no other program's windows; X11 and macOS do.
    let windows = if os::is_wayland() {
        Vec::new()
    } else {
        xcap::Window::all()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|w| {
                let title = w.title().ok()?.trim().to_string();
                if title.is_empty() || w.pid().ok()? == own_pid || w.is_minimized().unwrap_or(false) {
                    return None;
                }
                let (width, height) = (w.width().ok()? as i32, w.height().ok()? as i32);
                if width < 64 || height < 64 {
                    return None;
                }
                Some(WindowInfo {
                    id: w.id().ok()?.to_string(),
                    title,
                    process: w.app_name().unwrap_or_default(),
                    width,
                    height,
                })
            })
            .collect()
    };
    Ok(Sources { monitors, windows })
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

/// Where the recorded picture is on the screen, in the mouse's units.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The pictures of `source` and where it is on the screen.
fn open_source(source: &SourceSel, fps: u32, cursor: bool) -> Result<(Box<dyn FrameSource>, Place), String> {
    match source {
        SourceSel::Monitor { id } | SourceSel::Area { monitor: id, .. } => {
            let m = monitor_by_id(id)?;
            let place = Place {
                x: m.x().unwrap_or(0) as f64,
                y: m.y().unwrap_or(0) as f64,
                w: m.width().unwrap_or(1).max(1) as f64,
                h: m.height().unwrap_or(1).max(1) as f64,
            };
            Ok((os::capture::monitor_source(m, fps, cursor)?, place))
        }
        SourceSel::Window { id } => {
            let w = window_by_id(id)?;
            let place = Place {
                x: w.x().unwrap_or(0) as f64,
                y: w.y().unwrap_or(0) as f64,
                w: w.width().unwrap_or(1).max(1) as f64,
                h: w.height().unwrap_or(1).max(1) as f64,
            };
            Ok((Box::new(Poll::new(Target::Window(w), fps)), place))
        }
    }
}

/// Turns RGBA pictures into NV12 frames of the video's size.
#[derive(Default)]
struct Converter {
    bgra: Vec<u8>,
    scaled: Vec<u8>,
    scaler: Option<Scaler>,
}

impl Converter {
    fn convert(&mut self, p: &Picture, f: &Framing) -> VideoFrame {
        let (w, h) = (f.width, f.height);
        let m = Matrix::for_height(h);
        let r = f.region;
        // The part of the region inside the picture, as BGRA.
        let (vw, vh) = (r.width.min(p.width.saturating_sub(r.x)), r.height.min(p.height.saturating_sub(r.y)));
        self.bgra.resize((r.width * r.height * 4) as usize, 0);
        self.bgra.fill(0);
        for row in 0..vh {
            let src = (((r.y + row) * p.width + r.x) * 4) as usize;
            let dst = (row * r.width * 4) as usize;
            let s = &p.rgba[src..src + (vw * 4) as usize];
            let d = &mut self.bgra[dst..dst + (vw * 4) as usize];
            for (dp, sp) in d.chunks_exact_mut(4).zip(s.chunks_exact(4)) {
                dp[0] = sp[2];
                dp[1] = sp[1];
                dp[2] = sp[0];
                dp[3] = 255;
            }
        }
        let pitch = (r.width * 4) as usize;
        if f.is_unscaled() {
            let src = &self.bgra;
            return VideoFrame::filled(w, h, |d| bgra_to_nv12(src, pitch, r.width as usize, r.height as usize, w as usize, h as usize, d, m))
                .expect("frame");
        }
        let sizes = (r.width as usize, r.height as usize, w as usize, h as usize);
        if self.scaler.as_ref().is_none_or(|s| s.sizes() != sizes) {
            self.scaler = Scaler::new(sizes.0, sizes.1, sizes.2, sizes.3);
        }
        self.scaled.resize((w * h * 4) as usize, 0);
        if let Some(s) = self.scaler.as_ref() {
            s.run(&self.bgra, pitch, r.width as usize, r.height as usize, &mut self.scaled);
        }
        let src = &self.scaled;
        VideoFrame::filled(w, h, |d| bgra_to_nv12(src, w as usize * 4, w as usize, h as usize, w as usize, h as usize, d, m)).expect("frame")
    }
}

// ---------------------------------------------------------------------------
// Shared state
// ---------------------------------------------------------------------------

/// The active writer and its timeline (the audio pump reads `epoch` and
/// `generation` under the same lock).
pub struct Slot {
    pub writer: Option<Mp4Writer>,
    /// Wall-clock instant of time 0 in the file.
    pub epoch: Option<Instant>,
    /// Bumped when the timeline starts (again), so the audio pump starts over.
    pub generation: u64,
    last_frame: Option<VideoFrame>,
    /// The last screen picture without the camera bubble (drawn again while
    /// the screen is still, so the camera keeps moving).
    last_base: Option<VideoFrame>,
    last_write: Option<Instant>,
}

struct Plan {
    base: PathBuf,
    fps: u32,
    resolution: Resolution,
    area: Option<Area>,
    audio: bool,
    video: bool,
    encoding: Encoding,
    quality: Quality,
    screen_tuned: bool,
    hardware: bool,
    /// The camera bubble's corner and size, when the camera is on.
    camera: Option<(Corner, BubbleSize)>,
}

/// State shared by the capture thread, the audio pump, the input watcher and the UI.
pub struct Shared {
    pub slot: Mutex<Slot>,
    plan: Plan,
    config: Mutex<Option<WriterConfig>>,
    pub frames: AtomicU64,
    pub dropped: AtomicU64,
    pub stopping: AtomicBool,
    pub fatal: AtomicBool,
    pub ended: AtomicBool,
    pub error: Mutex<Option<String>>,
    pub last_encoder_error: Mutex<Option<String>>,
    pub size: Mutex<(u32, u32)>,
    pub first_frame_at: Mutex<Option<Instant>>,
    pub levels: Levels,
    pub paused: AtomicBool,
    pub armed: AtomicBool,
    ready: AtomicBool,
    pause: Mutex<(Option<Instant>, Duration)>,
    discard: AtomicBool,
    /// Where the recorded picture is on the screen, and how it is cut (for the mouse).
    place: Mutex<Option<(Place, Framing, u32, u32)>>,
    log: Mutex<EventLog>,
    /// The mouse now, as shares of the video (for the screen watch).
    pointer: Mutex<Option<(f32, f32)>>,
    effects: Effects,
    smooth_pointer: bool,
    /// Pointer pictures already in the log, by their X11 serial.
    shapes: Mutex<Vec<u32>>,
    screen_tx: Mutex<Option<mpsc::SyncSender<(u64, VideoFrame, u32, u32, Option<(f32, f32)>)>>>,
    screen_thread: Mutex<Option<JoinHandle<Vec<crate::screen_watch::Change>>>>,
    screen_sent: AtomicU64,
    /// The camera, shared with the on-screen bubble (`camera::shared`):
    /// dropping it stops the camera only if the bubble isn't using it.
    camera: Mutex<Option<Arc<Camera>>>,
    /// The bubble for the newest camera picture: (picture seq, diameter, tile).
    tile: Mutex<Option<(u64, usize, Arc<Tile>)>>,
    /// The drawing as masks for one frame size: (ink version, w, h, masks).
    ink: Mutex<Option<(u64, u32, u32, Arc<Vec<InkMask>>)>>,
}

impl Shared {
    /// Time on the recording's timeline (ms) of something at `at` (now if None).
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

    fn elapsed(&self) -> Duration {
        let Some(start) = *self.first_frame_at.lock() else { return Duration::ZERO };
        let (since, total) = *self.pause.lock();
        let now = since.unwrap_or_else(Instant::now);
        now.saturating_duration_since(start).saturating_sub(total)
    }

    fn open_writer(&self, slot: &mut Slot) -> Result<(), String> {
        let cfg = self.config.lock().ok_or("no frame size yet")?;
        slot.writer = Some(Mp4Writer::create(&self.plan.base, &cfg)?);
        slot.epoch = Some(Instant::now());
        slot.generation += 1;
        Ok(())
    }

    fn begin(&self, slot: &mut Slot, w: u32, h: u32) -> Result<(), String> {
        *self.config.lock() = Some(WriterConfig {
            width: w,
            height: h,
            fps: self.plan.fps,
            bitrate: framing::bitrate_for(w, h, self.plan.fps, &self.plan.quality),
            audio_kbps: self.plan.quality.audio_kbps(),
            audio: self.plan.audio,
            video: true,
            hardware: self.plan.hardware,
            encoding: self.plan.encoding,
            tuned: self.plan.screen_tuned,
        });
        *self.size.lock() = (w, h);
        self.open_writer(slot)?;
        self.ready.store(true, Ordering::SeqCst);
        if !self.armed.load(Ordering::SeqCst) {
            self.first_frame_at.lock().get_or_insert_with(Instant::now);
        }
        Ok(())
    }

    fn begin_audio(&self) -> Result<(), String> {
        *self.config.lock() = Some(WriterConfig {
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
    fn camera_tile(&self, w: u32, h: u32) -> Option<(Arc<Tile>, overlay::Placement)> {
        let (corner, size) = self.plan.camera?;
        // Follows the bubble live when the user drags it during a recording.
        let place = overlay::placement_at(w as usize, h as usize, corner, size, overlay::spot())?;
        let picture = self.camera.lock().as_ref()?.latest()?;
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

    /// Frames get something drawn into them (the camera or the drawing), so
    /// a still screen is drawn again at the frame rate.
    fn draws_live(&self) -> bool {
        self.plan.camera.is_some() || self.effects.drawing
    }

    /// What is drawn on the screen, as masks in a `w × h` frame; made again
    /// only when the drawing changes.
    fn ink_masks(&self, w: u32, h: u32) -> Option<Arc<Vec<InkMask>>> {
        if !self.effects.drawing {
            return None;
        }
        let (version, strokes) = {
            let ink = ink::INK.lock();
            if ink.strokes.is_empty() {
                return None;
            }
            (ink.version, ink.strokes.clone())
        };
        if let Some((v, cw, ch, masks)) = self.ink.lock().as_ref() {
            if *v == version && *cw == w && *ch == h {
                return Some(masks.clone());
            }
        }
        let (place, framing, pw, ph) = *self.place.lock().as_ref()?;
        let r = framing.region;
        // Screen units to picture pixels, then to the frame (cut and scaled).
        let (kx, ky) = (pw as f64 / place.w, ph as f64 / place.h);
        let (fx, fy) = (w as f64 / r.width.max(1) as f64, h as f64 / r.height.max(1) as f64);
        let map = |x: f32, y: f32| {
            let px = (x as f64 - place.x) * kx - r.x as f64;
            let py = (y as f64 - place.y) * ky - r.y as f64;
            ((px * fx) as f32, (py * fy) as f32)
        };
        let masks = Arc::new(ink::masks(&strokes, map, (kx * fx) as f32, w as usize, h as usize));
        *self.ink.lock() = Some((version, w, h, masks.clone()));
        Some(masks)
    }

    /// `base` with the drawing and the camera bubble drawn in (`base`
    /// itself when there is nothing to draw).
    fn decorate(&self, base: &VideoFrame, w: u32, h: u32) -> VideoFrame {
        let tile = self.camera_tile(w, h);
        let ink = self.ink_masks(w, h);
        if tile.is_none() && ink.is_none() {
            return base.clone();
        }
        base.edited(w, h, |d| {
            if let Some(masks) = &ink {
                if let Some(mut canvas) = crate::paint::Canvas::new(d, w as usize, h as usize) {
                    let red = crate::paint::Yuv::rgb(Matrix::for_height(h), ink::COLOR.0, ink::COLOR.1, ink::COLOR.2);
                    for k in masks.iter() {
                        canvas.mask(k.x, k.y, &k.data, k.w, k.h, red, 1.0);
                    }
                }
            }
            if let Some((tile, p)) = &tile {
                overlay::composite(d, w as usize, h as usize, tile, p.x, p.y);
            }
        })
        .unwrap_or_else(|e| {
            log::warn!("live drawing skipped: {e}");
            base.clone()
        })
    }

    /// Writes a frame shown from now.
    fn write(&self, slot: &mut Slot, frame: &VideoFrame) -> Result<(), String> {
        let Some(epoch) = slot.epoch else { return Ok(()) };
        let time = hns(epoch.elapsed());
        let w = slot.writer.as_mut().ok_or("no encoder")?;
        w.write_video(frame, time)?;
        slot.last_frame = Some(frame.clone());
        slot.last_write = Some(Instant::now());
        Ok(())
    }

    /// The mouse at screen point (`x`, `y`) as shares of the video, if it is in it.
    fn share(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        let (place, framing, fw, fh) = *self.place.lock().as_ref()?;
        let px = (x - place.x) / place.w * fw as f64;
        let py = (y - place.y) / place.h * fh as f64;
        let r = framing.region;
        let sx = (px - r.x as f64) / r.width.max(1) as f64;
        let sy = (py - r.y as f64) / r.height.max(1) as f64;
        ((0.0..=1.0).contains(&sx) && (0.0..=1.0).contains(&sy)).then_some((sx as f32, sy as f32))
    }

    fn on_input(&self, at: Instant, input: Input) {
        let t = self.rec_ms(Some(at));
        match input {
            Input::Move { x, y } => {
                let s = self.share(x, y);
                *self.pointer.lock() = s;
                if let (Some(t), Some((sx, sy))) = (t, s) {
                    self.log.lock().mouse(t, sx, sy);
                }
            }
            Input::Click { x, y, right } => {
                if let (Some(t), Some((sx, sy))) = (t, self.share(x, y)) {
                    self.log.lock().click(t, sx, sy, right);
                }
            }
            Input::Type => {
                if let (Some(t), Some((x, y))) = (t, *self.pointer.lock()) {
                    self.log.lock().typing(t, x, y);
                }
            }
            Input::Enter => {
                if let Some(t) = t {
                    self.log.lock().enter(t);
                }
            }
            Input::Shortcut(m, c) => {
                if let Some(t) = t {
                    self.log.lock().shortcut(t, format!("{m}+{c}"));
                }
            }
        }
    }

    fn start_screen_watch(&self) {
        let (tx, rx) = mpsc::sync_channel::<(u64, VideoFrame, u32, u32, Option<(f32, f32)>)>(2);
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
        if let Ok(h) = handle {
            *self.screen_tx.lock() = Some(tx);
            *self.screen_thread.lock() = Some(h);
        }
    }

    fn watch_screen(&self, frame: &VideoFrame, w: u32, h: u32) {
        let Some(t) = self.rec_ms(None) else { return };
        let last = self.screen_sent.load(Ordering::Relaxed);
        if last != u64::MAX && t < last + crate::screen_watch::LOOK_EVERY_MS && t >= last {
            return;
        }
        if let Some(tx) = self.screen_tx.lock().as_ref() {
            if tx.try_send((t, frame.clone(), w, h, *self.pointer.lock())).is_ok() {
                self.screen_sent.store(t, Ordering::Relaxed);
            }
        }
    }

    fn finish_screen_watch(&self) -> Option<Vec<crate::screen_watch::Change>> {
        drop(self.screen_tx.lock().take());
        self.screen_thread.lock().take()?.join().ok()
    }

    /// The pointer for the smooth cursor (X11): its place and picture.
    fn log_pointer(&self, p: &crate::platform::posix::Pointer, fw: u32) {
        let Some(t) = self.rec_ms(None) else { return };
        let Some((place, framing, _, _)) = *self.place.lock() else { return };
        let Some((sx, sy)) = self.share(p.x as f64, p.y as f64) else {
            self.log.lock().pointer(t, 0.0, 0.0, u16::MAX);
            return;
        };
        let _ = place;
        let mut shapes = self.shapes.lock();
        let mut log = self.log.lock();
        let index = match shapes.iter().position(|s| *s == p.serial) {
            Some(i) => i,
            None => {
                shapes.push(p.serial);
                log.pointer_shapes.push(crate::events::PointerShape {
                    w: p.width,
                    h: p.height,
                    hot_x: p.hot_x,
                    hot_y: p.hot_y,
                    rgba: p.rgba.to_vec(),
                });
                shapes.len() - 1
            }
        };
        log.pointer_scale = fw as f32 / framing.region.width.max(1) as f32;
        log.pointer(t, sx, sy, index.min(u16::MAX as usize - 1) as u16);
    }
}

// ---------------------------------------------------------------------------
// Capture loop
// ---------------------------------------------------------------------------

fn capture(shared: Arc<Shared>, mut grabber: Box<dyn FrameSource>, place: Place, cursor: bool) {
    let mut converter = Converter::default();
    let mut framing: Option<Framing> = None;
    // Pictures that leave the pointer out (X11): Rekko draws it in.
    let mut pointer = if cursor && os::capture::DRAWS_POINTER { os::cursor::Cursor::open() } else { None };
    let interval = Duration::from_micros(1_000_000 / shared.plan.fps.max(1) as u64);
    // With the camera, a still screen is drawn again at the frame rate.
    let wait = if shared.draws_live() { interval } else { interval.max(Duration::from_millis(50)) };
    while !shared.stopping.load(Ordering::SeqCst) {
        let picture = match grabber.next(wait) {
            Ok(p) => p,
            Err(e) => {
                *shared.error.lock() = Some(e);
                shared.ended.store(true, Ordering::SeqCst);
                break;
            }
        };
        let paused = shared.paused.load(Ordering::SeqCst);
        let Some(mut picture) = picture else {
            repeat_if_still(&shared);
            continue;
        };
        if paused || (shared.armed.load(Ordering::SeqCst) && shared.ready.load(Ordering::SeqCst)) {
            continue;
        }
        if framing.is_none() {
            let Some(f) = framing::plan(picture.width, picture.height, shared.plan.area, shared.plan.resolution.height(), MAX_DIM) else {
                if shared.plan.area.is_some() {
                    *shared.error.lock() = Some("The selected area is outside the screen. Select the area again.".into());
                    shared.ended.store(true, Ordering::SeqCst);
                    break;
                }
                continue;
            };
            log::info!("frame {}x{}: recording {:?} as {}x{}", picture.width, picture.height, f.region, f.width, f.height);
            *shared.place.lock() = Some((place, f, picture.width, picture.height));
            framing = Some(f);
        }
        let f = framing.expect("framing");
        // X11 leaves the pointer out: draw it in, or keep its place for the smooth cursor.
        if let Some(c) = pointer.as_mut() {
            if let Some(p) = c.read() {
                if shared.smooth_pointer {
                    shared.log_pointer(&p, f.width);
                } else {
                    // Screen pixels per picture pixel are 1 on X11.
                    let (ox, oy) = (place.x as i32, place.y as i32);
                    let (w, h) = (picture.width, picture.height);
                    crate::platform::posix::draw_pointer(&p, ox, oy, &mut picture.rgba, w, h);
                }
            }
        }
        let base = converter.convert(&picture, &f);
        shared.watch_screen(&base, f.width, f.height);
        let frame = if shared.draws_live() { shared.decorate(&base, f.width, f.height) } else { base.clone() };
        let mut slot = shared.slot.lock();
        if shared.stopping.load(Ordering::SeqCst) {
            break;
        }
        if shared.paused.load(Ordering::SeqCst) {
            continue;
        }
        if slot.writer.is_none() {
            if let Err(e) = shared.begin(&mut slot, f.width, f.height) {
                *shared.error.lock() = Some(format!("Couldn't start the video encoder: {e}"));
                shared.fatal.store(true, Ordering::SeqCst);
                break;
            }
        }
        if shared.armed.load(Ordering::SeqCst) {
            continue;
        }
        if let Some(stats) = slot.writer.as_ref().and_then(|w| w.video_stats()) {
            if stats.backlog() > shared.plan.fps as u64 * 2 {
                shared.dropped.fetch_add(1, Ordering::Relaxed);
                continue;
            }
        }
        if let Some(e) = shared.last_encoder_error.lock().take() {
            *shared.error.lock() = Some(format!("The encoder stopped: {e}"));
            shared.fatal.store(true, Ordering::SeqCst);
            break;
        }
        match shared.write(&mut slot, &frame) {
            Ok(()) => {
                slot.last_base = Some(base);
                shared.frames.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => {
                *shared.error.lock() = Some(format!("The encoder stopped: {e}. What was recorded is saved."));
                shared.fatal.store(true, Ordering::SeqCst);
                break;
            }
        }
    }
}

/// A still screen sends no new pictures (ScreenCaptureKit, PipeWire): the
/// last frame is shown on, so the video keeps time with the sound.
fn repeat_if_still(shared: &Shared) {
    if shared.paused.load(Ordering::SeqCst) || shared.armed.load(Ordering::SeqCst) {
        return;
    }
    let camera = shared.draws_live();
    let repeat_after = if camera { Duration::from_micros(1_000_000 / shared.plan.fps.max(1) as u64) } else { REPEAT_AFTER };
    let (due, base) = {
        let slot = shared.slot.lock();
        (slot.last_write.is_some_and(|t| t.elapsed() >= repeat_after), if camera { slot.last_base.clone() } else { None })
    };
    if !due {
        return;
    }
    // The camera moves while the screen is still: the bubble is drawn on the
    // last screen picture again, outside the lock.
    let redrawn = base.map(|b| {
        let (w, h) = *shared.size.lock();
        shared.decorate(&b, w, h)
    });
    let mut guard = shared.slot.lock();
    let slot = &mut *guard;
    if slot.last_write.is_none() || shared.paused.load(Ordering::SeqCst) {
        return;
    }
    if let Some(frame) = redrawn.or_else(|| slot.last_frame.clone()) {
        let _ = shared.write(slot, &frame);
    }
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

pub struct Session {
    capture: Option<JoinHandle<()>>,
    audio: Option<AudioPump>,
    input: Option<Watcher>,
    shared: Arc<Shared>,
    /// What is recorded (the drawing goes over its screen).
    source: Option<SourceSel>,
    done: bool,
}

impl Session {
    pub fn start(opts: RecordOptions, hardware: bool, _allow_fallback: bool) -> Result<(Self, StartInfo), String> {
        mf_writer::mf_startup()?;
        let video = opts.mode == Mode::Screen;
        let source = if video {
            Some(opts.source.clone().ok_or("Choose a screen, window or area to record.")?)
        } else {
            if !opts.audio.any() {
                return Err("Turn on the microphone or system sound to record audio.".into());
            }
            None
        };
        let dir = PathBuf::from(&opts.output_dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Can't create the folder {}: {e}", dir.display()))?;
        let encoding = Encoding::for_recording(video, opts.video_format, opts.audio_format);
        let path = unique_path(&dir, encoding.ext);
        let hardware = cfg!(target_os = "macos") && video && hardware;
        let camera_opts = opts.camera.clone().filter(|_| video && os::notes().camera);
        let plan = Plan {
            base: path.clone(),
            fps: opts.fps.clamp(1, 120),
            resolution: opts.resolution,
            area: source.as_ref().and_then(SourceSel::area),
            audio: opts.audio.any(),
            video,
            encoding,
            quality: opts.quality,
            screen_tuned: opts.screen_tuned,
            hardware,
            camera: camera_opts.as_ref().map(crate::recorder::CameraOptions::bubble),
        };
        // The smooth cursor: the pointer is left out of the picture and drawn
        // back by the editing (X11 only, where Rekko draws the pointer itself).
        let smooth_pointer = video && opts.cursor && opts.smooth_cursor && os::notes().smooth_cursor;
        let shared = Arc::new(Shared {
            slot: Mutex::new(Slot { writer: None, epoch: None, generation: 0, last_frame: None, last_base: None, last_write: None }),
            plan,
            config: Mutex::new(None),
            frames: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            stopping: AtomicBool::new(false),
            fatal: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            error: Mutex::new(None),
            last_encoder_error: Mutex::new(None),
            size: Mutex::new((0, 0)),
            first_frame_at: Mutex::new(None),
            levels: Levels::default(),
            paused: AtomicBool::new(false),
            armed: AtomicBool::new(opts.armed),
            ready: AtomicBool::new(false),
            pause: Mutex::new((None, Duration::ZERO)),
            discard: AtomicBool::new(false),
            place: Mutex::new(None),
            log: Mutex::new(EventLog::default()),
            pointer: Mutex::new(None),
            effects: if video { opts.effects.clone() } else { Effects::default() },
            smooth_pointer,
            shapes: Mutex::new(Vec::new()),
            screen_tx: Mutex::new(None),
            screen_thread: Mutex::new(None),
            screen_sent: AtomicU64::new(u64::MAX),
            camera: Mutex::new(None),
            tile: Mutex::new(None),
            ink: Mutex::new(None),
        });
        // A drawing left from before isn't part of this recording.
        ink::INK.lock().clear();
        if video && opts.watch_screen {
            shared.start_screen_watch();
        }
        // Open the camera and the sound first so their errors come before
        // anything starts. A camera already open for the bubble is reused.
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
        let capture = match &source {
            Some(src) => {
                let draw_cursor = opts.cursor && !smooth_pointer;
                let (grabber, place) = open_source(src, shared.plan.fps, opts.cursor)
                    .map_err(|e| format!("Couldn't start capture: {e}"))?;
                let sh = shared.clone();
                Some(
                    std::thread::Builder::new()
                        .name("rekko-capture".into())
                        .spawn(move || capture(sh, grabber, place, draw_cursor || smooth_pointer))
                        .map_err(|e| e.to_string())?,
                )
            }
            None => {
                shared.begin_audio().map_err(|e| format!("Couldn't start the audio encoder: {e}"))?;
                None
            }
        };
        let input = if video {
            let sh = shared.clone();
            match Watcher::start(move |at, ev| sh.on_input(at, ev)) {
                Ok(w) => Some(w),
                Err(e) => {
                    log::warn!("mouse and keyboard not watched: {e}");
                    None
                }
            }
        } else {
            None
        };
        log::info!(
            "recording started: mode={:?} {:?} format={:?} fps={} resolution={:?} mic={} system={} camera={:?} hardware={hardware}",
            opts.mode, source, encoding, opts.fps, opts.resolution, opts.audio.mic, opts.audio.system, camera_name
        );
        crate::recovery::recording_started(&path.to_string_lossy(), video);
        let info = StartInfo { path: path.to_string_lossy().into_owned(), devices, camera: camera_name, encoder: encoder_label(hardware) };
        Ok((Session { capture, audio, input, shared, source, done: false }, info))
    }

    pub fn status(&self) -> Status {
        let s = &self.shared;
        let finished = s.ended.load(Ordering::SeqCst) || s.fatal.load(Ordering::SeqCst);
        let started = *s.first_frame_at.lock();
        let (width, height) = *s.size.lock();
        let part = mf_writer::part_path(&s.plan.base);
        Status {
            state: if finished {
                "ended"
            } else if started.is_some() {
                "recording"
            } else {
                "starting"
            },
            elapsed_ms: started.map(|_| s.elapsed().as_millis() as u64).unwrap_or(0),
            frames: s.frames.load(Ordering::Relaxed),
            dropped: s.dropped.load(Ordering::Relaxed),
            size_bytes: file_size(&part).max(file_size(&s.plan.base)),
            width,
            height,
            path: Some(s.plan.base.to_string_lossy().into_owned()),
            error: s.error.lock().clone(),
            notice: s.camera.lock().as_ref().and_then(|c| c.error()).map(|err| {
                format!("The camera stopped, so the rest of the video has no camera bubble ({err}).")
            }),
            encoder: encoder_label(s.plan.hardware),
            mic_level: Levels::get(&s.levels.mic),
            system_level: Levels::get(&s.levels.system),
            paused: s.paused.load(Ordering::SeqCst),
            ready: s.ready.load(Ordering::SeqCst),
        }
    }

    /// What to draw over, when drawing on the screen is on (Settings) and
    /// this is a video recording; `None` otherwise.
    pub fn drawing_source(&self) -> Option<Option<SourceSel>> {
        (self.shared.effects.drawing && self.shared.plan.video).then(|| self.source.clone())
    }

    /// Starts writing an armed recording, now (the countdown reached zero).
    pub fn go(&self) {
        let mut slot = self.shared.slot.lock();
        if !self.shared.armed.load(Ordering::SeqCst) {
            return;
        }
        let now = Instant::now();
        if slot.writer.is_some() {
            slot.epoch = Some(now);
            slot.last_write = None;
            slot.generation += 1;
            *self.shared.first_frame_at.lock() = Some(now);
        }
        *self.shared.log.lock() = EventLog::default();
        self.shared.shapes.lock().clear();
        self.shared.armed.store(false, Ordering::SeqCst);
        log::info!("countdown over: recording");
    }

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
        let mut slot = self.shared.slot.lock();
        if !self.shared.paused.load(Ordering::SeqCst) {
            return;
        }
        let gap = {
            let mut p = self.shared.pause.lock();
            let gap = p.0.take().map(|t| t.elapsed()).unwrap_or_default();
            p.1 += gap;
            gap
        };
        if let Some(e) = slot.epoch.as_mut() {
            *e += gap;
        }
        slot.last_write = Some(Instant::now());
        self.shared.paused.store(false, Ordering::SeqCst);
        log::info!("resumed after {:.1} s", gap.as_secs_f32());
    }

    /// Stops and throws the recording away (used by "Restart").
    pub fn discard(mut self) {
        self.shared.discard.store(true, Ordering::SeqCst);
        let _ = self.shutdown();
        let base = self.shared.plan.base.clone();
        let _ = std::fs::remove_file(&base);
        let _ = std::fs::remove_file(mf_writer::part_path(&base));
        let _ = std::fs::remove_file(crate::studio::sidecar_path(&base));
        log::info!("recording discarded");
    }

    pub fn stop(mut self) -> Result<Finished, StopError> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<Finished, StopError> {
        let r = self.shutdown_inner();
        crate::recovery::recording_ended(&self.shared.plan.base.to_string_lossy());
        r
    }

    fn shutdown_inner(&mut self) -> Result<Finished, StopError> {
        self.done = true;
        let shared = self.shared.clone();
        drop(self.input.take());
        crate::platform::posix::draw::close();
        if shared.paused.load(Ordering::SeqCst) {
            self.resume();
        }
        shared.stopping.store(true, Ordering::SeqCst);
        if let Some(c) = self.capture.take() {
            let _ = c.join();
        }
        if let Some(a) = self.audio.take() {
            a.stop();
        }
        drop(shared.camera.lock().take());
        let duration_ms = shared.elapsed().as_millis() as u64;
        let (writer, epoch) = {
            let mut slot = shared.slot.lock();
            (slot.writer.take(), slot.epoch.take())
        };
        let path = shared.plan.base.clone();
        let mut warning = None;
        let saved = match writer {
            Some(w) if w.has_data() => match w.finish(epoch.map(|e| hns(e.elapsed()))) {
                Ok(()) => path.is_file(),
                Err(e) => {
                    log::warn!("finalise failed: {e}");
                    // What FFmpeg wrote so far is kept.
                    let part = mf_writer::part_path(&path);
                    if file_size(&part) > 16 * 1024 && salvage(&path).is_ok() {
                        warning = Some("The recording was saved, but the encoder didn't close the file cleanly, so the last few seconds may be missing.".to_string());
                        true
                    } else {
                        *shared.error.lock() = Some(format!("Couldn't save the recording: {e}"));
                        false
                    }
                }
            },
            Some(w) => {
                let _ = w.finish(None);
                false
            }
            None => false,
        };
        let discarding = shared.discard.load(Ordering::SeqCst);
        if !saved {
            let _ = std::fs::remove_file(mf_writer::part_path(&path));
            let message = shared.error.lock().clone().unwrap_or_else(|| {
                if shared.plan.video {
                    "Nothing was captured. If you picked a window, make sure it isn't minimised.".into()
                } else {
                    "Nothing was recorded.".into()
                }
            });
            return Err(StopError { message, gpu_failed: false });
        }
        if warning.is_none() {
            warning = shared.error.lock().clone();
        }
        let (width, height) = *shared.size.lock();
        let screen = shared.finish_screen_watch();
        let mut log = std::mem::take(&mut *shared.log.lock());
        if let Some(changes) = screen {
            log.screen_watched = true;
            log.screen = changes;
        }
        let edit = match *shared.config.lock() {
            Some(config) if !discarding && shared.plan.video => Some(EditInput { config, log, effects: shared.effects.clone() }),
            _ => None,
        };
        log::info!("recording saved: {} ms, captured={} dropped={}", duration_ms, shared.frames.load(Ordering::Relaxed), shared.dropped.load(Ordering::Relaxed));
        let p = path.to_string_lossy().into_owned();
        Ok(Finished {
            path: p.clone(),
            parts: vec![p],
            duration_ms,
            size_bytes: file_size(&path),
            width,
            height,
            encoder: encoder_label(shared.plan.hardware),
            gpu_failed: false,
            warning,
            editing: edit.is_some(),
            edit,
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.done {
            let _ = self.shutdown();
        }
    }
}

/// The editing writes a regular file at once: nothing to convert.
pub(crate) fn convert_to_regular(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Saves what a recording cut short by a crash holds: what FFmpeg had
/// written (`… .part.mkv`) is copied into the recording's own format.
pub(crate) fn salvage(path: &Path) -> Result<(), String> {
    let part = mf_writer::part_path(path);
    if !part.is_file() {
        return if path.is_file() { Ok(()) } else { Err("nothing was written".into()) };
    }
    mf_writer::salvage_to_mp4(&part, path)?;
    let _ = std::fs::remove_file(&part);
    Ok(())
}
