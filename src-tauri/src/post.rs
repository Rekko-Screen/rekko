//! Editing a recording after it stops (the "- Edited" copy): cuts (dead
//! time, silences, "redo last sentence"), the smart zoom, the cursor
//! highlight and the smooth cursor.
//!
//! The recording is decoded frame by frame and encoded again at a constant
//! frame rate. The edited video replaces the original only once it is
//! complete; if anything fails, the original stays as it was.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::compose::{self, Layout};
use crate::edit_audio::{AudioCursor, AudioOut, Pieces};
use crate::edit_plan::{self, At, Envelope, Timeline};
use crate::effects::Effects;
use crate::events::{BubbleAt, EventLog};
use crate::formats::VideoFormat;
use crate::mf_reader::{self, AudioIn, VideoIn};
use crate::mf_writer::{self, Mp4Writer, VideoFrame, WriterConfig, AUDIO_RATE, HNS_PER_SEC};
use crate::nv12::Matrix;
use crate::overlay;
use crate::paint::Canvas;
use crate::screen_watch::Change;
use crate::zoom::{Actions, Focus, View, ZoomTrack};

/// Set to stop the editing in progress (the original is kept).
pub static CANCEL: AtomicBool = AtomicBool::new(false);
/// Stops the editing that runs now (only the queue resets it, before each
/// job, so a stop asked for just as a job starts is never lost).
pub static STOP_JOB: AtomicBool = AtomicBool::new(false);
/// True while a recording is being edited.
pub static BUSY: AtomicBool = AtomicBool::new(false);

/// A finished recording to edit.
pub struct Job {
    pub path: PathBuf,
    /// How the recording was encoded (size, frame rate, codecs).
    pub config: WriterConfig,
    pub duration_ms: u64,
    pub log: EventLog,
    pub effects: Effects,
    /// The "- Edited" copy: a new file, the recording left as it is.
    pub studio: Option<StudioJob>,
}

/// The copy made next to the recording.
pub struct StudioJob {
    /// The video to make (replaced if it is there).
    pub target: PathBuf,
    pub out: crate::studio::OutSize,
    /// The trim, in recording time.
    pub cuts: Vec<(u64, u64)>,
    /// Volume, parts made louder or silent, one side, voice clean-up.
    pub sound: crate::edit_audio::Sound,
}

/// What the editing made.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Edited {
    pub path: String,
    /// The video itself was edited (not only a chapter list written).
    pub edited: bool,
    pub size_bytes: u64,
    pub duration_ms: u64,
    /// Things that didn't work while the rest did.
    pub warnings: Vec<String>,
}

pub const CANCELLED: &str = "Editing was stopped. The recording was kept as it was.";

fn cancelled() -> Result<(), String> {
    if CANCEL.load(Ordering::Relaxed) || STOP_JOB.load(Ordering::Relaxed) {
        Err(CANCELLED.into())
    } else {
        Ok(())
    }
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into())
}

fn sibling(path: &Path, name: String) -> PathBuf {
    path.with_file_name(name)
}

fn file_size(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Where an editing stands.
#[derive(Clone, Copy, Debug)]
pub struct Progress<'a> {
    /// The step being done, like "Writing subtitles".
    pub label: &'a str,
    /// What part of the step, like "Intro" (may be empty).
    pub detail: &'a str,
    /// The steps planned for this video, in order.
    pub steps: &'a [String],
    /// Index of `label` in `steps`.
    pub step: usize,
    /// 0 to 100 within the step.
    pub step_percent: u32,
    /// 0 to 100 for the whole editing.
    pub percent: u32,
}

/// The steps of an editing and the part of the whole (percent from, to)
/// each one takes.
#[derive(Default)]
struct Plan(Vec<(String, u32, u32)>);

impl Plan {
    fn names(&self) -> Vec<String> {
        self.0.iter().map(|s| s.0.clone()).collect()
    }

    /// The step called `label` and how far into it `percent` (of the whole) is.
    fn place(&self, label: &str, percent: u32) -> (usize, u32) {
        match self.0.iter().position(|s| s.0 == label) {
            Some(i) => {
                let (_, from, to) = self.0[i];
                let within = if to > from { (percent.clamp(from, to) - from) * 100 / (to - from) } else { 100 };
                (i, within)
            }
            None => (0, percent),
        }
    }
}

/// Runs the editing. `progress` hears each step, how far it is and how far
/// the whole editing is.
pub fn run(job: Job, mut progress: impl FnMut(&Progress)) -> Result<Edited, String> {
    crate::recorder::ensure_com();
    mf_writer::mf_startup()?;
    below_normal_priority();
    CANCEL.store(false, Ordering::Relaxed);
    BUSY.store(true, Ordering::Relaxed);
    let plan = std::cell::RefCell::new(Plan::default());
    let mut names: Vec<String> = Vec::new();
    let r = run_inner(&job, &plan, &mut |label, detail, percent| {
        let plan = plan.borrow();
        if names.len() != plan.0.len() {
            names = plan.names();
        }
        let (step, step_percent) = plan.place(label, percent);
        progress(&Progress { label, detail, steps: &names, step, step_percent, percent: percent.min(100) });
    });
    BUSY.store(false, Ordering::Relaxed);
    if let Err(e) = &r {
        log::warn!("editing {} failed: {e}", job.path.display());
    }
    r
}

#[cfg(not(windows))]
fn below_normal_priority() {
    extern "C" {
        fn setpriority(which: i32, who: u32, prio: i32) -> i32;
    }
    // Editing runs in the background (its own process): a new recording comes first.
    // SAFETY: lowers this process's own priority.
    let _ = unsafe { setpriority(0, 0, 10) };
}

#[cfg(windows)]
fn below_normal_priority() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // Editing runs in the background: a new recording comes first.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

type Report<'a> = dyn FnMut(&str, &str, u32) + 'a;

fn run_inner(job: &Job, plan: &std::cell::RefCell<Plan>, progress: &mut Report) -> Result<Edited, String> {
    let fx = &job.effects;
    let mut out = Edited { path: job.path.to_string_lossy().into_owned(), ..Default::default() };
    let dur = job.duration_ms.max(1);
    let wants_cuts = fx.remove_silences || fx.dead_time.is_on() || (fx.redo && !job.log.redos.is_empty());
    let studio = job.studio.as_ref();
    let edits = (fx.needs_edit(&job.log) || studio.is_some()) && job.config.video;

    // The steps, so the person sees what comes and how far each one is.
    {
        let mut steps = Vec::new();
        if (wants_cuts || fx.zoom_hears()) && job.config.audio {
            steps.push(("Finding silences".to_string(), 0, 10));
        }
        if edits {
            steps.push(("Editing the video".to_string(), 10, 100));
        }
        *plan.borrow_mut() = Plan(steps);
    }

    // 1. What to keep.
    let mut env = Vec::new();
    let mut has_audio = job.config.audio;
    if (wants_cuts || fx.zoom_hears()) && has_audio {
        progress("Finding silences", "", 0);
        let mut e = Envelope::new();
        let mut last = 0;
        has_audio = mf_reader::for_each_audio(&job.path, |pos, pcm| {
            cancelled()?;
            e.push(pcm);
            let pct = (pos * 1000 / AUDIO_RATE as u64 * 100 / dur).min(100) as u32;
            if pct != last {
                last = pct;
                progress("Finding silences", "", pct / 10);
            }
            Ok(())
        })?;
        env = e.finish();
    }
    let mut cuts = studio.map(|s| s.cuts.clone()).unwrap_or_default();
    if fx.redo {
        cuts.extend(edit_plan::redo_cuts(&env, &job.log.redos, dur));
    }
    if fx.remove_silences {
        if !has_audio || env.is_empty() {
            out.warnings.push("Silences weren't removed: the recording has no sound.".into());
        } else {
            let silences = edit_plan::silence_cuts(&env, &job.log.activity(), dur);
            let kept = Timeline::new(dur, &[cuts.as_slice(), silences.as_slice()].concat(), 0, 0).kept_ms();
            if kept < 1000.min(dur) {
                out.warnings.push("Silences weren't removed: almost nothing would be left.".into());
            } else {
                cuts.extend(silences);
            }
        }
    }
    // Dead time: still pauses cut, waits sped up (from the sound and what
    // changed on the screen).
    let mut speeds: Vec<(u64, u64, u32)> = Vec::new();
    if fx.dead_time.is_on() {
        let screen = job.log.watched_screen();
        let voice: &[f32] = if has_audio { &env } else { &[] };
        if voice.is_empty() && screen.is_none() {
            out.warnings.push("Dead time wasn't cut: the recording has no sound and its screen wasn't watched.".into());
        } else {
            let (dead, waits) = edit_plan::dead_time(voice, &job.log.activity(), screen, dur, fx.dead_time);
            let fast: Vec<(u64, u64, u32)> = waits.iter().map(|&(a, b)| (a, b, fx.dead_time.factor())).collect();
            let all: Vec<(u64, u64)> = [cuts.as_slice(), dead.as_slice()].concat();
            if Timeline::with_speeds(dur, &all, &fast, 0, 0).kept_ms() < 1000.min(dur) {
                out.warnings.push("Dead time wasn't cut: almost nothing would be left.".into());
            } else {
                cuts.extend(dead);
                speeds = fast;
            }
        }
    }
    let voice_spans = if fx.zoom_hears() && has_audio {
        edit_plan::voice_spans(&env)
    } else {
        Vec::new()
    };
    let mut timeline = Timeline::with_speeds(dur, &cuts, &speeds, 0, 0);
    if timeline.kept_ms() == 0 {
        out.warnings
            .push("Nothing was cut: the cuts would have removed everything.".into());
        timeline = Timeline::new(dur, &[], 0, 0);
    }
    cancelled()?;

    if !edits {
        out.size_bytes = file_size(&job.path);
        out.duration_ms = dur;
        return Ok(out);
    }

    // 2. The video.
    let path = render(
        job,
        &timeline,
        &voice_spans,
        &mut out.warnings,
        &mut |p, d| progress("Editing the video", d, 10 + p * 90 / 100),
    )?;
    out.edited = true;
    out.path = path.to_string_lossy().into_owned();
    out.size_bytes = file_size(&path);
    out.duration_ms = mf_writer::duration_ms(&path).unwrap_or(timeline.output_ms());
    Ok(out)
}

// ---------------------------------------------------------------------------
// Sound
// ---------------------------------------------------------------------------

impl Pieces for AudioIn {
    fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
        self.next()
    }
}

fn audio_cursor(path: &Path) -> Result<AudioCursor<AudioIn>, String> {
    Ok(AudioCursor::new(AudioIn::open(path)?))
}

// ---------------------------------------------------------------------------
// Pictures
// ---------------------------------------------------------------------------

/// The recording's frames, held until the next one is due.
struct Frames {
    input: VideoIn,
    cur: Vec<u8>,
    next: Vec<u8>,
    next_ts: Option<i64>,
}

impl Frames {
    fn open(path: &Path, w: usize, h: usize) -> Result<Self, String> {
        let mut input = VideoIn::open(path, w, h)?;
        let mut cur = Vec::new();
        if input.next(&mut cur)?.is_none() {
            return Err("the recording has no pictures".into());
        }
        let mut next = Vec::new();
        let next_ts = input.next(&mut next)?;
        Ok(Frames { input, cur, next, next_ts })
    }

    /// The frame showing at `hns`.
    fn at(&mut self, hns: i64) -> Result<&[u8], String> {
        while let Some(t) = self.next_ts {
            if t > hns {
                break;
            }
            std::mem::swap(&mut self.cur, &mut self.next);
            self.next_ts = self.input.next(&mut self.next)?;
        }
        Ok(&self.cur)
    }
}

/// Copies the square `b` of an NV12 frame and makes a tile of side `d` from
/// it: round, or the portrait frame of a silhouette.
fn bubble_tile(src: &[u8], w: usize, h: usize, b: &BubbleAt, d: usize, silhouette: bool) -> Option<overlay::Tile> {
    let s = b.d;
    if s < 2 || s % 2 != 0 || b.x % 2 != 0 || b.y % 2 != 0 || b.x + s > w || b.y + s > h || src.len() < w * h * 3 / 2 {
        return None;
    }
    let mut sq = vec![0u8; s * s * 3 / 2];
    for r in 0..s {
        sq[r * s..][..s].copy_from_slice(&src[(b.y + r) * w + b.x..][..s]);
    }
    for r in 0..s / 2 {
        sq[s * s + r * s..][..s].copy_from_slice(&src[w * h + (b.y / 2 + r) * w + b.x..][..s]);
    }
    overlay::tile_from_nv12(&sq, s, s, d & !1, false).map(|t| if silhouette { t.portrait() } else { t })
}

/// The bitrate of a video made again from a recording at `bitrate`: half
/// as much again, so the second compression keeps what the first kept.
pub(crate) fn reencode_bitrate(bitrate: u32) -> u32 {
    (bitrate as u64 * 3 / 2).min(80_000_000) as u32
}

/// A writer for an edited file, removed again if it isn't finished.
struct Output {
    writer: Option<Mp4Writer>,
    tmp: PathBuf,
}

impl Output {
    fn create(tmp: PathBuf, cfg: &WriterConfig) -> Result<Self, String> {
        let _ = std::fs::remove_file(&tmp);
        // Written in one go, so a regular file: nothing to convert at the end.
        Ok(Output { writer: Some(Mp4Writer::create_regular(&tmp, cfg)?), tmp })
    }

    fn writer(&mut self) -> &mut Mp4Writer {
        self.writer.as_mut().expect("writer open")
    }

    /// Finishes the file and makes it a regular MP4.
    fn finish(mut self, end: i64) -> Result<PathBuf, String> {
        let w = self.writer.take().expect("writer open");
        let fragmented = w.fragmented;
        w.finish(Some(end))?;
        if fragmented {
            crate::recorder::convert_to_regular(&self.tmp)?;
        }
        Ok(std::mem::take(&mut self.tmp))
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(w) = self.writer.take() {
            let _ = w.finish(None);
        }
        if !self.tmp.as_os_str().is_empty() {
            let _ = std::fs::remove_file(&self.tmp);
        }
    }
}

/// Blends the last picture before a cut into the pictures after it, over
/// `edit_plan::CROSSFADE_MS`, so a cut reads as a quick dissolve.
#[derive(Default)]
struct Fade {
    last: Vec<u8>,
    held: Vec<u8>,
    k: Option<f32>,
}

impl Fade {
    /// Before each frame of the recording: `since_cut` from the timeline.
    fn begin(&mut self, since_cut: Option<f64>, frame_ms: f64) {
        self.k = None;
        let Some(t) = since_cut else { return };
        if t < frame_ms && !self.last.is_empty() {
            std::mem::swap(&mut self.held, &mut self.last);
        }
        let len = edit_plan::CROSSFADE_MS as f64;
        if t < len && !self.held.is_empty() {
            self.k = Some(((t + frame_ms) / (len + frame_ms)) as f32);
        }
    }

    /// The finished frame: blended if a cut was just passed, then remembered.
    fn end(&mut self, buf: &mut [u8]) {
        if let Some(k) = self.k {
            if self.held.len() == buf.len() {
                blend(buf, &self.held, k);
            }
        }
        self.last.clear();
        self.last.extend_from_slice(buf);
    }
}

/// A frame of `out` size, painted by `paint` at the recording's size `src`
/// (in `scratch`, then scaled) when the two differ.
fn sized_frame(out: (usize, usize), src: (usize, usize), scratch: &mut [u8], paint: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
    if out == src {
        return VideoFrame::filled(out.0 as u32, out.1 as u32, paint);
    }
    paint(scratch);
    VideoFrame::filled(out.0 as u32, out.1 as u32, |buf| {
        if let Some(mut c) = Canvas::new(buf, out.0, out.1) {
            c.draw_frame(scratch, src.0, src.1, (0.0, 0.0, src.0 as f32, src.1 as f32), 0, 0, out.0, out.1, false);
        }
    })
}

/// `dst` becomes `from` × (1 − k) + `dst` × k, byte by byte (fine for NV12).
fn blend(dst: &mut [u8], from: &[u8], k: f32) {
    let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
    for (d, f) in dst.iter_mut().zip(from) {
        *d = ((*f as u32 * (256 - k) + *d as u32 * k) >> 8) as u8;
    }
}

/// The cursor highlight drawn by Studio, from the mouse saved while
/// recording.
struct Pointer {
    color: (u8, u8, u8),
    circle: bool,
    ripples: bool,
}

impl Pointer {
    /// At `s` (recording time) into `canvas`, where the screen is at `rect`
    /// showing the part `crop` of the `(w, h)` recording.
    #[allow(clippy::too_many_arguments)]
    fn draw(&self, canvas: &mut Canvas, log: &EventLog, s: u64, rect: (usize, usize, usize, usize), crop: (f32, f32, f32, f32), (w, h): (usize, usize), m: Matrix) {
        // As big as it was on the screen, times the zoom.
        let unit = compose::unit(w, h);
        if self.ripples {
            for c in log.clicks_since(s.saturating_sub(compose::RIPPLE_MS), s) {
                if let Some((x, y, k)) = compose::map_point(rect, crop, c.x * w as f32, c.y * h as f32) {
                    let size = unit * k.clamp(0.3, 4.0);
                    compose::draw_ripple(canvas, x, y, s - c.t, size, c.right, self.color, m);
                }
            }
        }
        if self.circle {
            if let Some((x, y)) = log.mouse_at(s) {
                if let Some((fx, fy, k)) = compose::map_point(rect, crop, x * w as f32, y * h as f32) {
                    let size = unit * k.clamp(0.3, 4.0);
                    compose::draw_halo(canvas, fx, fy, size, self.color, m);
                }
            }
        }
    }
}

fn render(
    job: &Job,
    timeline: &Timeline,
    voice: &[(u64, u64)],
    warnings: &mut Vec<String>,
    progress: &mut dyn FnMut(u32, &str),
) -> Result<PathBuf, String> {
    let fx = &job.effects;
    // The edited copy is made from the recording's pictures, already
    // compressed once: at the recording's own bitrate the second pass blurs
    // text and dulls colours, so it gets more.
    let cfg = WriterConfig { bitrate: reencode_bitrate(job.config.bitrate), ..job.config };
    let (w, h) = (cfg.width as usize, cfg.height as usize);
    if w < 2 || h < 2 || w % 2 != 0 || h % 2 != 0 {
        return Err(format!("unexpected video size {w}×{h}"));
    }
    let studio = job.studio.as_ref();
    let fps = studio.map_or(cfg.fps, |s| s.out.fps).clamp(1, 240) as u64;
    // The video's size (the edited copy can be smaller than the recording).
    let (ow, oh) = match studio {
        Some(s) => (s.out.width as usize & !1, s.out.height as usize & !1),
        None => (w, h),
    };
    if ow < 2 || oh < 2 {
        return Err(format!("unexpected export size {ow}×{oh}"));
    }
    let m = Matrix::for_height(h as u32);
    let log = &job.log;

    // Zoom follows the video as cut, so it glides across a cut instead of
    // jumping to where it was in the recording.
    let out_dur = timeline.output_ms();
    let to_out = |pts: &[Focus]| -> Vec<Focus> {
        pts.iter().filter_map(|f| timeline.to_output(f.t).map(|t| Focus { t, ..*f })).collect()
    };
    let moves = to_out(&log.moves);
    let zoom = if fx.auto_zoom {
        let (clicks, typing) = log.zoom_actions();
        let (clicks, typing) = (to_out(&clicks), to_out(&typing));
        let screen: Vec<Change> = log.screen_changes().into_iter().filter_map(|c| timeline.to_output(c.t).map(|t| Change { t, ..c })).collect();
        let times = |v: &[u64]| -> Vec<u64> { v.iter().filter_map(|&t| timeline.to_output(t)).collect() };
        let (wheel, enters) = (times(&log.wheel), times(&log.enters));
        let voice: Vec<(u64, u64)> = voice
            .iter()
            .map(|&(a, b)| (timeline.to_output_clamped(a), timeline.to_output_clamped(b)))
            .filter(|(a, b)| b > a)
            .collect();
        let actions = Actions { clicks: &clicks, typing: &typing, moves: &moves, screen: &screen, wheel: &wheel, enters: &enters, voice: &voice };
        ZoomTrack::build_with(actions, out_dur, fx.zoom_options())
    } else {
        ZoomTrack::none()
    };

    let pointer =
        (studio.is_some() && fx.cursor_highlight && !log.moves.is_empty()).then(|| Pointer {
            color: fx.cursor_rgb(),
            circle: fx.cursor_circle(),
            ripples: fx.click_ripples(),
        });
    let smooth_cursor =
        fx.smooth_cursor && !log.pointer.is_empty() && !log.pointer_shapes.is_empty();

    let base = stem(&job.path);
    let mut main_cfg = cfg;
    if let Some(st) = studio {
        main_cfg.width = ow as u32;
        main_cfg.height = oh as u32;
        main_cfg.fps = fps as u32;
        main_cfg.bitrate = st.out.bitrate;
        main_cfg.audio_kbps = st.out.audio_kbps;
        main_cfg.encoding = VideoFormat::Mp4.encoding();
    }
    main_cfg.tuned = fx.screen_tuned;
    let ext = main_cfg.encoding.ext;
    // The edited copy is written as "<name>.editing.mp4" next to the video it makes.
    let tmp = match studio {
        Some(st) => st
            .target
            .with_file_name(format!("{}.editing.mp4", stem(&st.target))),
        None => sibling(&job.path, format!("{base}.editing.{ext}")),
    };
    let mut main = Output::create(tmp, &main_cfg)?;
    // A smaller video is drawn at the recording's size first, then scaled.
    let mut scratch: Vec<u8> = if (ow, oh) != (w, h) {
        vec![0u8; w * h * 3 / 2]
    } else {
        Vec::new()
    };

    let mut frames = Frames::open(&job.path, w, h)?;
    let has_audio = cfg.audio;
    let mut audio = AudioOut::new(timeline, audio_cursor(&job.path)?)
        .with_sound(studio.map(|s| s.sound.clone()));
    let mut pcm = Vec::new();

    let total_ms = timeline.output_ms();
    let count = (total_ms * fps).div_ceil(1000).max(1);
    let frame_hns = |i: u64| (i as i128 * HNS_PER_SEC as i128 / fps as i128) as i64;
    let mut last_pct = u32::MAX;

    let frame_ms = 1000.0 / fps as f64;
    let mut fade = Fade::default();
    let mut blank: Vec<u8> = Vec::new();
    for i in 0..count {
        cancelled()?;
        let out_ms_f = i as f64 * 1000.0 / fps as f64;
        let since_cut = timeline.since_cut(out_ms_f);
        let time = frame_hns(i);

        let frame = match timeline.at(out_ms_f) {
            At::Source(src) => {
                let s = src as u64;
                let layout = log.layout_at(s);
                let view = if layout == Layout::Screen {
                    zoom.at(out_ms_f)
                } else {
                    View::FULL
                };
                let cur = frames.at((src * 10_000.0) as i64)?;
                let bubble = log.bubble_at_time(s);
                fade.begin(since_cut, frame_ms);
                let fade = &mut fade;
                sized_frame((ow, oh), (w, h), &mut scratch, |buf| {
                    let crop = view.crop(w, h);
                    if view.scale > 1.001 {
                        if let Some(mut c) = Canvas::new(buf, w, h) {
                            if fx.sharp_zoom {
                                c.draw_frame_sharp(cur, w, h, crop, 0, 0, w, h, false);
                            } else {
                                c.draw_frame(cur, w, h, crop, 0, 0, w, h, false);
                            }
                        }
                        // The camera stays where and as big as it was.
                        if let Some(b) = bubble.as_ref().filter(|_| layout == Layout::Screen) {
                            if let Some(t) = bubble_tile(cur, w, h, b, b.d, log.silhouette) {
                                overlay::composite(buf, w, h, &t, b.x, b.y);
                            }
                        }
                    } else {
                        buf.copy_from_slice(&cur[..w * h * 3 / 2]);
                    }
                    // Where the screen shows, and the part of it shown.
                    let shown = if view.scale > 1.001 {
                        crop
                    } else {
                        (0.0, 0.0, w as f32, h as f32)
                    };
                    if layout == Layout::Screen {
                        if let (Some(pt), Some(mut c)) = (pointer.as_ref(), Canvas::new(buf, w, h))
                        {
                            pt.draw(&mut c, log, s, (0, 0, w, h), shown, (w, h), m);
                        }
                        // The smooth cursor, on top, as it moved.
                        if smooth_cursor {
                            if let Some((x, y, shape)) = crate::pointer::smooth_at(log, src) {
                                if let Some((fx, fy, k)) = compose::map_point(
                                    (0, 0, w, h),
                                    shown,
                                    x * w as f32,
                                    y * h as f32,
                                ) {
                                    let size = if log.pointer_scale.is_finite()
                                        && log.pointer_scale > 0.0
                                    {
                                        log.pointer_scale
                                    } else {
                                        1.0
                                    };
                                    crate::pointer::draw(buf, w, h, shape, fx, fy, size * k, m);
                                }
                            }
                        }
                    }
                    fade.end(buf);
                })?
            }
            // No cards are made: never reached, but drawn black to be safe.
            At::Intro(_) | At::Outro(_) => {
                if blank.is_empty() {
                    blank = vec![16u8; w * h * 3 / 2];
                    blank[w * h..].fill(128);
                }
                sized_frame((ow, oh), (w, h), &mut scratch, |buf| {
                    buf.copy_from_slice(&blank)
                })?
            }
        };
        main.writer().write_video(&frame, time)?;

        // Sound up to the end of this frame.
        if has_audio {
            let until = (i + 1) * AUDIO_RATE as u64 / fps;
            audio.until(until, &mut pcm)?;
            if !pcm.is_empty() {
                main.writer().write_audio(&pcm)?;
            }
        }

        let pct = (i * 100 / count) as u32;
        if pct != last_pct {
            last_pct = pct;
            progress(pct, "Recording");
        }
    }
    if has_audio {
        let total = audio.total();
        audio.until(total, &mut pcm)?;
        if !pcm.is_empty() {
            main.writer().write_audio(&pcm)?;
        }
    }
    cancelled()?;

    let end = (total_ms as i128 * HNS_PER_SEC as i128 / 1000) as i64;
    let edited = main.finish(end)?;
    check(&edited, total_ms, (ow, oh))?;
    if let Some(st) = studio {
        // A new file next to the recording, which stays as it was.
        let _ = std::fs::remove_file(&st.target);
        std::fs::rename(&edited, &st.target).map_err(|e| {
            let _ = std::fs::remove_file(&edited);
            format!(
                "couldn't save {}: {e} (is it open in a player?)",
                st.target
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        })?;
        return Ok(st.target.clone());
    }

    // Replace the original (Windows replaces the file in one step). If it
    // is open in a player, keep both.
    match std::fs::rename(&edited, &job.path) {
        Ok(()) => Ok(job.path.clone()),
        Err(e) => {
            log::warn!("couldn't replace {}: {e}", job.path.display());
            let alt = sibling(&job.path, format!("{base} (edited).{ext}"));
            std::fs::rename(&edited, &alt).map_err(|e| {
                let _ = std::fs::remove_file(&edited);
                format!("couldn't save the edited video: {e}")
            })?;
            warnings.push("The original recording was open elsewhere, so the edited video was saved next to it.".into());
            Ok(alt)
        }
    }
}

/// What a file holds, for an error that says it is too short: its video
/// frames and their times, and how long its sound lasts.
fn streams(path: &Path, (w, h): (usize, usize)) -> String {
    let mut video = String::from("no video");
    if let Ok(mut v) = VideoIn::open(path, w, h) {
        let (mut n, mut first, mut last, mut buf) = (0u64, None, 0i64, Vec::new());
        while let Ok(Some(t)) = v.next(&mut buf) {
            n += 1;
            first.get_or_insert(t);
            last = t;
        }
        video = format!("{n} frames from {} to {} ms", first.unwrap_or(0) / 10_000, last / 10_000);
    }
    let mut frames = 0u64;
    let sound = match mf_reader::for_each_audio(path, |at, pcm| {
        frames = at + (pcm.len() / 2) as u64;
        Ok(())
    }) {
        Ok(true) => format!("{} ms of sound", frames * 1000 / AUDIO_RATE as u64),
        Ok(false) => "no sound".into(),
        Err(e) => format!("sound unreadable: {e}"),
    };
    format!("{video}, {sound}")
}

/// The edited file must play and be about as long as planned.
fn check(path: &Path, expected_ms: u64, size: (usize, usize)) -> Result<(), String> {
    match mf_writer::duration_ms(path) {
        Some(d) if d + 2_000 >= expected_ms => Ok(()),
        Some(d) => {
            let streams = streams(path, size);
            let _ = std::fs::remove_file(path);
            Err(format!("the edited video is too short ({d} of {expected_ms} ms; {streams})"))
        }
        None => {
            let _ = std::fs::remove_file(path);
            Err("the edited video can't be read".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_dissolves_over_a_few_frames() {
        let frame = 1000.0 / 30.0;
        let mut f = Fade::default();
        // Before any cut: frames pass through untouched.
        f.begin(None, frame);
        let mut a = vec![200u8; 4];
        f.end(&mut a);
        assert_eq!(a, [200; 4]);
        // First frame after the cut: mostly the old picture.
        f.begin(Some(0.0), frame);
        let mut b = vec![0u8; 4];
        f.end(&mut b);
        assert!(b[0] > 150, "{b:?}");
        // Later frames lean more and more on the new picture.
        f.begin(Some(100.0), frame);
        let mut c = vec![0u8; 4];
        f.end(&mut c);
        assert!(c[0] < b[0] && c[0] > 0, "{c:?}");
        // Once the dissolve is over, the new picture alone.
        f.begin(Some(edit_plan::CROSSFADE_MS as f64), frame);
        let mut d = vec![0u8; 4];
        f.end(&mut d);
        assert_eq!(d, [0; 4]);
    }
}

/// The whole editing pass on a real file: written with this system's
/// writer (Media Foundation on Windows, FFmpeg elsewhere), edited, read back.
#[cfg(test)]
mod file_tests {
    use super::*;
    use crate::mf_writer::pattern_frame;

    /// `CANCEL` is shared: these tests take turns.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    const W: u32 = 640;
    const H: u32 = 360;
    const FPS: u32 = 30;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rekko-post-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Records `secs` seconds of a moving pattern, with a tone where `loud`.
    fn record(path: &Path, secs: u32, loud: impl Fn(f64) -> bool) -> WriterConfig {
        crate::recorder::ensure_com();
        mf_writer::mf_startup().unwrap();
        let cfg = WriterConfig {
            width: W,
            height: H,
            fps: FPS,
            bitrate: 2_000_000,
            audio_kbps: 0,
            audio: true,
            video: true,
            hardware: false,
            encoding: VideoFormat::Mp4.encoding(),
            tuned: false,
        };
        let mut w = Mp4Writer::create(path, &cfg).expect("this system's writer can write an MP4");
        let per = (AUDIO_RATE / FPS) as usize;
        let mut n: u64 = 0;
        for i in 0..secs * FPS {
            w.write_video(&pattern_frame(W, H, i).unwrap(), i as i64 * HNS_PER_SEC / FPS as i64).unwrap();
            let on = loud(i as f64 / FPS as f64);
            let mut pcm = Vec::with_capacity(per * 4);
            for _ in 0..per {
                let s = if on { ((n as f64 * 440.0 * std::f64::consts::TAU / AUDIO_RATE as f64).sin() * 9000.0) as i16 } else { 0 };
                n += 1;
                pcm.extend_from_slice(&s.to_le_bytes());
                pcm.extend_from_slice(&s.to_le_bytes());
            }
            w.write_audio(&pcm).unwrap();
        }
        w.finish(None).unwrap();
        cfg
    }

    fn job(path: &Path, config: WriterConfig, log: EventLog, effects: Effects) -> Job {
        Job {
            path: path.to_path_buf(),
            config,
            duration_ms: mf_writer::duration_ms(path).unwrap(),
            log,
            effects,
            studio: None,
        }
    }

    fn frames(path: &Path, w: usize, h: usize) -> usize {
        let mut v = VideoIn::open(path, w, h).unwrap();
        let mut buf = Vec::new();
        let mut n = 0;
        while v.next(&mut buf).unwrap().is_some() {
            assert_eq!(buf.len(), w * h * 3 / 2);
            n += 1;
        }
        n
    }

    #[test]
    fn edits_a_real_recording() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("full");
        let path = dir.join("Take.mp4");
        // Sound, 4 s of silence, sound.
        let config = record(&path, 8, |t| !(2.0..6.0).contains(&t));
        let before = mf_writer::duration_ms(&path).unwrap();
        assert!((7900..=8100).contains(&before), "recorded {before} ms");

        let mut log = EventLog::default();
        // Three clicks in one spot: worth a zoom.
        for t in [1000, 1200, 1500] {
            log.click(t, 0.3, 0.4, false);
        }
        log.typing(7000, 0.6, 0.5);
        // The mouse moves while there is sound: moving it keeps a pause.
        for t in (0..8000).step_by(100).filter(|t| !(2000..6000).contains(t)) {
            log.mouse(t, 0.2 + t as f32 / 20000.0, 0.5);
        }
        let effects = Effects {
            auto_zoom: true,
            zoom_level: 2.0,
            remove_silences: true,
            ..Effects::default()
        };
        let mut steps = Vec::new();
        let out = run(job(&path, config, log, effects), |p| {
            assert!(
                p.step < p.steps.len() && p.steps[p.step] == p.label && p.step_percent <= 100,
                "{p:?}"
            );
            steps.push((p.label.to_string(), p.percent))
        })
        .unwrap();

        assert!(out.edited, "{out:?}");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert!(
            !steps.is_empty() && steps.iter().all(|s| s.1 <= 100),
            "{steps:?}"
        );
        // About 3.3 s of silence cut.
        let after = mf_writer::duration_ms(&path).unwrap();
        assert!(
            (3_500..=6_500).contains(&after),
            "edited video is {after} ms"
        );
        assert!(
            after.abs_diff(out.duration_ms) < 200,
            "{after} vs {}",
            out.duration_ms
        );
        let n = frames(&path, W as usize, H as usize);
        assert!(n as u64 >= after * FPS as u64 / 1000 * 9 / 10, "{n} frames for {after} ms");
        assert!(mf_reader::for_each_audio(&path, |_, _| Ok(())).unwrap(), "the sound is kept");

        // Nothing half-made is left behind.
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn converting_a_recording_keeps_all_of_it() {
        // A recording is written as fragmented MP4 and made regular when it
        // stops: the copy must keep every second, sound and pictures.
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("convert");
        let path = dir.join("Take.mp4");
        let config = record(&path, 18, |t| !(3.0..12.0).contains(&t));
        let before = mf_writer::duration_ms(&path).unwrap();
        crate::recorder::convert_to_regular(&path).unwrap();
        let after = mf_writer::duration_ms(&path).unwrap();
        let what = streams(&path, (config.width as usize, config.height as usize));
        assert!(before.abs_diff(18_000) < 200 && after.abs_diff(before) < 200, "{before} ms, then {after} ms ({what})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_recording_cut_short_by_a_crash_is_saved() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("crash");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        // Rekko died while writing: the end of the file is missing.
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() * 6 / 10]).unwrap();
        crate::recorder::salvage(&path).unwrap();
        let kept = mf_writer::duration_ms(&path).unwrap();
        assert!(kept > 1000 && kept < 8200, "kept {kept} ms");
        let n = frames(&path, W as usize, H as usize);
        assert!(n > 30, "{n} frames");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dead_time_smart_zoom_and_the_smooth_cursor_after_recording() {
        use crate::screen_watch::{Change, Kind};
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("deadtime");
        let path = dir.join("Take.mp4");
        // Speech 0-2 s, nothing said 2-12 s, speech 12-14 s.
        let config = record(&path, 14, |t| !(2.0..12.0).contains(&t));

        let mut log = EventLog::default();
        log.screen_watched = true;
        // The screen still 2-5 s (cut), output printing 5-11 s (sped up).
        for t in (5000..11_000).step_by(200) {
            log.screen.push(Change { t, x0: 0.05, y0: 0.4, x1: 0.6, y1: 0.85, area: 0.08, kind: Kind::Change });
        }
        // Typing before, on a line the screen shows changing.
        for t in (600..2000).step_by(250) {
            log.typing(t, 0.1, 0.9);
            log.screen.push(Change { t: t + 50, x0: 0.6, y0: 0.3, x1: 0.62, y1: 0.33, area: 0.001, kind: Kind::Change });
        }
        log.enter(4900);
        // A pointer for the smooth cursor.
        log.pointer_shapes.push(crate::events::PointerShape { w: 2, h: 2, hot_x: 0, hot_y: 0, rgba: vec![255; 16] });
        log.pointer_scale = 1.0;
        for t in (0..14_000).step_by(16) {
            log.pointer(t, 0.5 + (t as f32 / 140_000.0), 0.5, 0);
        }
        let effects = Effects {
            auto_zoom: true,
            zoom_level: 2.0,
            smart_zoom: Some(crate::effects::SmartZoom { typing: true, clicks: true, screen: true, output: true, hover: true }),
            dead_time: edit_plan::DeadTime { pauses: true, waits: true, speed: 4 },
            sharp_zoom: true,
            smooth_cursor: true,
            screen_tuned: true,
            ..Effects::default()
        };
        let out = run(job(&path, config, log, effects), |_| {}).unwrap();
        assert!(out.edited, "{out:?}");
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        // About 2.5 s still cut and 6 s played in 1.5 s: well under 14 s.
        let after = mf_writer::duration_ms(&path).unwrap();
        assert!((5000..=10_500).contains(&after), "edited video is {after} ms");
        assert!(frames(&path, W as usize, H as usize) > 0);
        assert!(mf_reader::for_each_audio(&path, |_, _| Ok(())).unwrap(), "the sound is kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_edited_copy_is_made_next_to_the_recording() {
        use crate::studio::{self, Export, Plan};
        use crate::studio_run;
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("studio");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        let size = std::fs::metadata(&path).unwrap().len();
        // No details were saved while recording here: they are read from the file.
        for export in [Export::Youtube, Export::Light, Export::Original] {
            // Kept: 1 s to 7 s, without the part at 3 s to 4 s.
            let plan = Plan {
                trim_start_ms: 1000,
                trim_end_ms: 7000,
                removed: vec![(3000, 4000)],
                export,
                ..Default::default()
            };
            let job = studio_run::make_job(&path, Effects::default(), &plan).unwrap();
            let target = job.studio.as_ref().unwrap().target.clone();
            let want = studio::out_size(export, W, H, FPS, 0);
            let out = run(job, |_| {}).unwrap();
            assert!(out.edited, "{export:?}: {out:?}");
            assert!(out.warnings.is_empty(), "{export:?}: {:?}", out.warnings);
            assert_eq!(Path::new(&out.path), target.as_path(), "{export:?}");
            let p = mf_reader::probe(&target).unwrap();
            assert_eq!((p.width, p.height), (want.width, want.height), "{export:?}");
            assert!(p.audio, "{export:?} has sound");
            assert!((4500..=5400).contains(&p.duration_ms), "{export:?} is {} ms", p.duration_ms);
            assert!(frames(&target, want.width as usize, want.height as usize) as u64 >= p.duration_ms * want.fps as u64 / 1000 * 9 / 10, "{export:?}");
        }

        // The recording itself is as it was.
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        assert!(
            studio::load(&path).is_some(),
            "the details are kept for next time"
        );
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_edited_copy_keeps_the_sound_settings_and_draws_the_clicks() {
        use crate::edit_audio::{Region, Sound, MUTE_DB};
        use crate::events::BubbleAt;
        use crate::studio::{self, Export, Plan};
        use crate::studio_run;
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("sound");
        let path = dir.join("Take.mp4");
        record(&path, 8, |_| true);
        // What a recording with the camera saves: the bubble, the mouse, a click.
        let mut sc = studio_run::details(&path).unwrap();
        sc.log.bubble_at(0, Some(BubbleAt { t: 0, x: 480, y: 200, d: 120 }));
        for t in (0..8000).step_by(100) {
            sc.log.mouse(t, 0.2 + t as f32 / 20_000.0, 0.5);
        }
        sc.log.click(1500, 0.3, 0.5, false);
        studio::save(&path, &sc).unwrap();

        let plan = Plan {
            export: Export::Original,
            sound: Sound {
                gain_db: -3.0,
                regions: vec![Region {
                    start_ms: 1000,
                    end_ms: 2000,
                    gain_db: MUTE_DB,
                }],
                ..Default::default()
            },
            ..Default::default()
        };
        let effects = Effects {
            cursor_highlight: true,
            cursor_style: "clicks".into(),
            auto_zoom: true,
            ..Effects::default()
        };
        let job = studio_run::make_job(&path, effects, &plan).unwrap();
        let target = job.studio.as_ref().unwrap().target.clone();
        let out = run(job, |_| {}).unwrap();
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        let p = mf_reader::probe(&target).unwrap();
        assert!(p.duration_ms.abs_diff(8000) < 250, "{} ms", p.duration_ms);
        assert!(frames(&target, W as usize, H as usize) > 0);

        // The muted part is silent, the rest plays at -3 dB.
        let mut level = [0f64; 9];
        let mut count = [0u64; 9];
        mf_reader::for_each_audio(&target, |at, pcm| {
            for (j, f) in pcm.chunks_exact(2).enumerate() {
                let sec = ((at + j as u64) / AUDIO_RATE as u64) as usize;
                if sec < 9 {
                    level[sec] += (f[0] as f64).abs();
                    count[sec] += 1;
                }
            }
            Ok(())
        })
        .unwrap();
        let avg = |s: usize| level[s] / count[s].max(1) as f64;
        assert!(avg(1) < 600.0, "muted: {}", avg(1));
        assert!(avg(3) > 3000.0 && avg(3) < 5500.0, "quieter: {}", avg(3));
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".editing"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_keeps_the_recording_as_it_was() {
        let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_dir("cancel");
        let path = dir.join("Take.mp4");
        let config = record(&path, 3, |_| true);
        let size = std::fs::metadata(&path).unwrap().len();
        let effects = Effects {
            auto_zoom: true,
            ..Effects::default()
        };
        let mut log = EventLog::default();
        log.click(500, 0.5, 0.5, false);
        let r = run(job(&path, config, log, effects), |p| {
            if p.percent >= 20 {
                CANCEL.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        assert!(mf_writer::duration_ms(&path).is_some());
        let others: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(others.len(), 1, "{others:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
