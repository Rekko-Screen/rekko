//! Studio: turns a finished recording into new videos (the recording itself
//! is never changed). What it needs from the recording (its size, the mouse
//! and clicks, the camera's place) is saved next to it when recording stops,
//! in `.rekko/<file name>.json`, with the words heard once they are.
//!
//! This file holds the parts that don't touch Windows: the saved details,
//! what to cut, the export sizes, file names and the thumbnail picture.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::compose::Layout;
use crate::edit_audio::Sound;
use crate::edit_plan::Timed;
use crate::events::EventLog;

/// Version of the saved details (older or newer ones are still read: every
/// field has a default).
pub const SIDECAR_VERSION: u32 = 1;

/// What Studio knows about a recording.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Sidecar {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Video bitrate of the recording, in bits per second.
    pub bitrate: u32,
    pub audio_kbps: u32,
    pub audio: bool,
    /// Recorded with the graphics card's encoder.
    pub hardware: bool,
    pub duration_ms: u64,
    /// Shortcuts were drawn into the picture while recording.
    pub keys_live: bool,
    /// Mouse, clicks, shortcuts, layouts and the camera's place.
    pub log: EventLog,
    /// The words heard, once Studio has listened.
    pub transcript: Option<Transcript>,
}

/// The words of a recording, by sentence, in recording time.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Transcript {
    /// The language and custom words it was heard with.
    pub key: String,
    pub sentences: Vec<Vec<Timed>>,
}

/// The key a transcript is kept under: a new language or new custom words
/// mean listening again.
pub fn transcript_key(language: &str, custom_words: &str) -> String {
    let words: Vec<&str> = custom_words.split([',', '\n', ';']).map(str::trim).filter(|w| !w.is_empty()).collect();
    format!("v1|{}|{}", language.trim(), words.join(","))
}

/// The details of a recording made with `config`, `duration_ms` long.
#[cfg(windows)]
pub fn details_of(config: &crate::mf_writer::WriterConfig, duration_ms: u64, keys_live: bool, log: EventLog) -> Sidecar {
    Sidecar {
        version: SIDECAR_VERSION,
        width: config.width,
        height: config.height,
        fps: config.fps,
        bitrate: config.bitrate,
        audio_kbps: config.audio_kbps,
        audio: config.audio,
        hardware: config.hardware,
        duration_ms,
        keys_live,
        log,
        transcript: None,
    }
}

/// Where the details of `video` are kept.
pub fn sidecar_path(video: &Path) -> PathBuf {
    let name = video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    video.with_file_name(".rekko").join(format!("{name}.json"))
}

pub fn load(video: &Path) -> Option<Sidecar> {
    let text = std::fs::read_to_string(sidecar_path(video)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(video: &Path, sc: &Sidecar) -> Result<(), String> {
    let p = sidecar_path(video);
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string(sc).map_err(|e| e.to_string())?;
    // Written next to it first, so a crash never leaves half a file.
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Moves the details along with a renamed recording.
#[cfg_attr(not(test), allow(dead_code))]
pub fn rename(from: &Path, to: &Path) {
    let (a, b) = (sidecar_path(from), sidecar_path(to));
    if a.is_file() {
        let _ = std::fs::rename(a, b);
    }
}

/// Deletes the details of a deleted recording.
pub fn forget(video: &Path) {
    let _ = std::fs::remove_file(sidecar_path(video));
}

/// The kind of video Studio makes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Export {
    /// Up to 1080p, at the recording's frame rate, sharp for YouTube.
    #[default]
    Youtube,
    /// 9:16 for Shorts, Reels and TikTok, following the mouse.
    Vertical,
    /// Small enough to send: 720p, 30 fps.
    Light,
    /// The recording's own size and frame rate.
    Original,
}

/// What to do with a recording in Studio, besides the editing steps.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Plan {
    /// Cut before this (0: from the start).
    pub trim_start_ms: u64,
    /// Cut from this on (0: to the end).
    pub trim_end_ms: u64,
    /// Passages removed by striking their words, in recording time.
    pub removed: Vec<(u64, u64)>,
    pub export: Export,
    /// Music under the whole video, lowered while someone speaks.
    pub music: String,
    /// 0 to 100.
    pub music_volume: u32,
    /// The layout from each time on (recording time); empty keeps the
    /// recording's own.
    pub layouts: Vec<(u64, Layout)>,
    /// Chapter starts (recording time); None keeps the marks made while
    /// recording.
    pub chapters: Option<Vec<u64>>,
    /// Pictures and videos put on the video track.
    pub inserts: Vec<Insert>,
    /// Volume, parts made louder or silent, one side, voice clean-up.
    pub sound: Sound,
    /// The edited copy made right after a recording: its own height and
    /// frame rate, and a higher bitrate (None keeps the recording's).
    pub finish: Option<Finish>,
}

/// Size, frame rate and quality of the copy made right after a recording.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Finish {
    /// Made at most this high (0 keeps the recording's height). The
    /// recording itself may be bigger, for sharper zooms.
    pub height: u32,
    /// Made at this frame rate (0 keeps the recording's), like 60 so the
    /// zoom and the cursor glide.
    pub fps: u32,
    /// A higher bitrate, so editing loses no sharpness.
    pub boost: bool,
}

impl Finish {
    /// `out` (the recording's own size) changed as asked.
    pub fn apply(&self, mut out: OutSize) -> OutSize {
        let (w, h) = (out.width, out.height);
        if self.height >= 2 && h > self.height {
            out.height = even(self.height);
            out.width = even(((w as u64 * self.height as u64) / h as u64) as u32).max(2);
        }
        let fps = if self.fps > 0 { self.fps.clamp(1, 120).max(out.fps) } else { out.fps };
        // The bitrate follows the size and the frame rate.
        let area = (out.width as f64 * out.height as f64) / (w.max(1) as f64 * h.max(1) as f64);
        let rate = (fps as f64 / out.fps.max(1) as f64).powf(0.585);
        let boost = if self.boost { 1.3 } else { 1.0 };
        out.bitrate = ((out.bitrate as f64 * area * rate * boost) as u32).clamp(1_000_000, 80_000_000);
        out.fps = fps;
        out
    }
}

/// What an insert on the video track is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InsertKind {
    Image,
    Video,
}

/// A picture or a video shown over the recording for a while; the
/// recording's sound goes on under it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Insert {
    pub path: String,
    pub kind: InsertKind,
    /// When it starts, in recording time.
    pub start_ms: u64,
    pub len_ms: u64,
    /// A video starts this far into itself.
    #[serde(default)]
    pub from_ms: u64,
}

/// At most this many inserts in one video.
pub const MAX_INSERTS: usize = 50;
/// Inserts are at least this long.
pub const INSERT_MIN_MS: u64 = 300;

/// Struck words closer together than this are cut as one passage, so the
/// pause between them goes too.
const JOIN_GAP_MS: u64 = 350;
/// A little room around struck words, so their first and last sounds go.
const STRIKE_PAD_MS: u64 = 40;

impl Plan {
    /// The parts of the recording to leave out, in order, not overlapping.
    pub fn cuts(&self, duration_ms: u64) -> Vec<(u64, u64)> {
        let dur = duration_ms;
        let mut out = Vec::new();
        let (start, end) = self.trim(dur);
        if start > 0 {
            out.push((0, start));
        }
        if end < dur {
            out.push((end, dur));
        }
        let mut struck: Vec<(u64, u64)> =
            self.removed.iter().filter(|(a, b)| b > a).map(|&(a, b)| (a.saturating_sub(STRIKE_PAD_MS), (b + STRIKE_PAD_MS).min(dur))).collect();
        struck.sort_unstable();
        let mut joined: Vec<(u64, u64)> = Vec::new();
        for (a, b) in struck {
            match joined.last_mut() {
                Some(last) if a <= last.1 + JOIN_GAP_MS => last.1 = last.1.max(b),
                _ => joined.push((a, b)),
            }
        }
        out.extend(joined);
        crate::edit_plan::merge(out.into_iter().filter(|(a, b)| b > a).collect())
    }

    /// The part kept by the trim handles, never less than a second.
    pub fn trim(&self, dur: u64) -> (u64, u64) {
        let start = self.trim_start_ms.min(dur);
        let end = if self.trim_end_ms == 0 { dur } else { self.trim_end_ms.min(dur) };
        if end < start + 1000.min(dur) {
            (0, dur)
        } else {
            (start, end)
        }
    }

    /// The layout Studio was told to use at `t`, or None to keep the
    /// recording's own.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn layout_at(&self, t: u64) -> Option<Layout> {
        if self.layouts.is_empty() {
            return None;
        }
        Some(self.layouts.iter().filter(|l| l.0 <= t).max_by_key(|l| l.0).map(|l| l.1).unwrap_or_default())
    }

    /// The inserts that can be shown in a `dur` ms recording: inside it, long
    /// enough, in order of their start, at most [`MAX_INSERTS`].
    pub fn inserts(&self, dur: u64) -> Vec<Insert> {
        let mut v: Vec<Insert> = self
            .inserts
            .iter()
            .filter(|i| !i.path.trim().is_empty() && i.start_ms < dur)
            .map(|i| Insert { len_ms: i.len_ms.min(dur - i.start_ms), ..i.clone() })
            .filter(|i| i.len_ms >= INSERT_MIN_MS)
            .take(MAX_INSERTS)
            .collect();
        v.sort_by_key(|i| i.start_ms);
        v
    }

    /// The background music and its level (0 to 1), if any.
    pub fn bed(&self) -> Option<(&str, f32)> {
        let p = self.music.trim();
        (!p.is_empty() && self.music_volume > 0).then(|| (p, self.music_volume.min(100) as f32 / 100.0))
    }
}

/// The insert showing at `t` (recording time) and how far into it `t` is.
/// The one that starts last is on top.
pub fn insert_at(inserts: &[Insert], t: u64) -> Option<(usize, u64)> {
    inserts.iter().enumerate().rev().find(|(_, i)| t >= i.start_ms && t < i.start_ms + i.len_ms).map(|(k, i)| (k, t - i.start_ms))
}

/// The recording's sound drawn on the audio track: the loudest sample of
/// each slice of time, for each side.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Wave {
    pub duration_ms: u64,
    /// The two sides differ (true stereo); false when both carry the same.
    pub stereo: bool,
    /// 0 to 255 per slice.
    pub left: Vec<u8>,
    pub right: Vec<u8>,
    /// Loudest moment of the whole sound, in dBFS.
    pub peak_db: f32,
}

/// Slices of a [`Wave`] per second of sound (one per 25 ms), so the waves
/// stay sharp when the timeline is stretched.
pub const WAVE_PER_SEC: u64 = 40;
/// A wave holds at least and at most this many slices (an hour and a quarter
/// at 40 a second; longer recordings get wider slices).
pub const WAVE_MIN_SLICES: usize = 400;
pub const WAVE_MAX_SLICES: usize = 180_000;

/// How many slices the wave of a `duration_ms` recording has.
pub fn wave_slices(duration_ms: u64) -> usize {
    ((duration_ms * WAVE_PER_SEC / 1000) as usize).clamp(WAVE_MIN_SLICES, WAVE_MAX_SLICES)
}

/// Builds a [`Wave`] from 48 kHz stereo pieces, in order.
pub struct WaveBuilder {
    frames: u64,
    slices: usize,
    left: Vec<u8>,
    right: Vec<u8>,
    /// How much the sides differ, against how loud they are.
    diff: f64,
    level: f64,
    peak: f32,
    duration_ms: u64,
}

impl WaveBuilder {
    pub fn new(duration_ms: u64) -> Self {
        let slices = wave_slices(duration_ms);
        WaveBuilder {
            frames: (duration_ms.max(1) * 48).max(1),
            slices,
            left: vec![0; slices],
            right: vec![0; slices],
            diff: 0.0,
            level: 0.0,
            peak: 0.0,
            duration_ms,
        }
    }

    /// Interleaved stereo starting at frame `at`.
    pub fn push(&mut self, at: u64, pcm: &[i16]) {
        for (j, f) in pcm.chunks_exact(2).enumerate() {
            let i = (((at + j as u64) as u128 * self.slices as u128 / self.frames as u128) as usize).min(self.slices - 1);
            let (l, r) = (f[0].unsigned_abs(), f[1].unsigned_abs());
            let v = |x: u16| ((x as u32 * 255 + 16_383) / 32_768).min(255) as u8;
            self.left[i] = self.left[i].max(v(l));
            self.right[i] = self.right[i].max(v(r));
            self.peak = self.peak.max(l.max(r) as f32 / 32_768.0);
            self.diff += (f[0] as f64 - f[1] as f64).abs();
            self.level += l as f64 + r as f64;
        }
    }

    pub fn finish(self) -> Wave {
        let stereo = self.level > 0.0 && self.diff / self.level > 0.03;
        let peak_db = if self.peak > 0.0 { (20.0 * self.peak.log10()).max(-90.0) } else { -90.0 };
        Wave { duration_ms: self.duration_ms, stereo, left: self.left, right: self.right, peak_db }
    }
}

/// Where the drawn sound of `video` is kept.
pub fn wave_path(video: &Path) -> PathBuf {
    let name = video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    video.with_file_name(".rekko").join(format!("{name}.wave.json"))
}

/// How the video Studio makes is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutSize {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    pub audio_kbps: u32,
    /// The vertical video is made instead of the wide one.
    pub vertical: bool,
}

const fn even(v: u32) -> u32 {
    v & !1
}

/// A bitrate for `w × h` at `fps`: `per_1080p30` for 1920×1080 at 30 fps,
/// more or less with the area and the frame rate.
fn rate(w: u32, h: u32, fps: u32, per_1080p30: f64) -> u32 {
    let area = (w as f64 * h as f64) / (1920.0 * 1080.0);
    let motion = if fps > 30 { 1.5 } else { 1.0 };
    (per_1080p30 * area * motion).round() as u32
}

/// The size, frame rate and bitrates of a `kind` export of a recording of
/// `w × h` at `fps` and `bitrate`. Never larger than the recording.
pub fn out_size(kind: Export, w: u32, h: u32, fps: u32, bitrate: u32) -> OutSize {
    let (w, h, fps) = (even(w.max(2)), even(h.max(2)), fps.clamp(1, 120));
    let scaled = |max_h: u32| -> (u32, u32) {
        if h <= max_h {
            (w, h)
        } else {
            (even(((w as u64 * max_h as u64) / h as u64) as u32).max(2), max_h)
        }
    };
    match kind {
        Export::Youtube => {
            let (ow, oh) = scaled(1080);
            // YouTube asks for about 8 Mbps at 1080p 30 fps.
            let b = rate(ow, oh, fps, 8_000_000.0).max(2_000_000);
            OutSize { width: ow, height: oh, fps, bitrate: b, audio_kbps: 192, vertical: false }
        }
        Export::Light => {
            let (ow, oh) = scaled(720);
            let fps = fps.min(30);
            let b = rate(ow, oh, fps, 2_600_000.0).clamp(600_000, 1_200_000);
            OutSize { width: ow, height: oh, fps, bitrate: b, audio_kbps: 128, vertical: false }
        }
        Export::Vertical => {
            let (sw, sh) = short_size(h as usize);
            let (sw, sh) = (sw as u32, sh as u32);
            let b = rate(sw, sh, fps, 8_000_000.0).max(2_500_000);
            OutSize { width: sw, height: sh, fps, bitrate: b, audio_kbps: 192, vertical: true }
        }
        Export::Original => {
            let b = if bitrate > 0 { bitrate } else { rate(w, h, fps, 8_000_000.0) };
            OutSize { width: w, height: h, fps, bitrate: b.max(1_000_000), audio_kbps: 192, vertical: false }
        }
    }
}

/// Size of the vertical video for a recording `h` pixels high.
pub fn short_size(h: usize) -> (usize, usize) {
    let sh = h.min(1920) & !1;
    ((sh * 9 / 16) & !1, sh)
}

/// The file name of a `kind` export of the recording called `stem`.
pub fn output_name(stem: &str, kind: Export) -> String {
    let tag = match kind {
        Export::Youtube => "YouTube",
        Export::Vertical => "Vertical",
        Export::Light => "Light",
        Export::Original => "Edited",
    };
    format!("{stem} - {tag}.mp4")
}

/// The file name of a recording's thumbnail.
pub fn thumbnail_name(stem: &str) -> String {
    format!("{stem} - Thumbnail.png")
}

/// What a file next to recording `stem` is, if Studio or the editing made
/// it: "youtube", "vertical", "light", "edited", "short", "thumbnail",
/// "subtitles", "chapters", "text".
pub fn output_kind(stem: &str, file: &str) -> Option<&'static str> {
    let rest = file.strip_prefix(stem)?;
    let lower = rest.to_lowercase();
    let kind = match lower.as_str() {
        " - youtube.mp4" => "youtube",
        " - vertical.mp4" => "vertical",
        " - light.mp4" => "light",
        " - edited.mp4" | " (edited).mp4" | " (edited).wmv" => "edited",
        " - thumbnail.png" => "thumbnail",
        " (short).mp4" => "vertical",
        " chapters.txt" => "chapters",
        " youtube.txt" => "text",
        _ if lower.ends_with(".srt") && (lower == ".srt" || (lower.starts_with('.') && lower.len() <= 8)) => "subtitles",
        _ if lower.starts_with(" (short ") && lower.ends_with(").mp4") => {
            let n = &lower[" (short ".len()..lower.len() - ").mp4".len()];
            if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                "short"
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some(kind)
}

/// Whether a file Rekko lists is something made from another recording
/// (so Studio lists only the recordings themselves).
pub fn is_made_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    let Some(dot) = lower.rfind('.') else { return false };
    let base = &lower[..dot];
    [" - youtube", " - vertical", " - light", " - edited", " - thumbnail", " (edited)", " (short)"].iter().any(|t| base.ends_with(t))
        || (base.ends_with(')') && base.rfind(" (short ").is_some_and(|i| base[i + 8..base.len() - 1].chars().all(|c| c.is_ascii_digit())))
}

// ---------------------------------------------------------------------------
// The thumbnail
// ---------------------------------------------------------------------------

pub const THUMB_W: usize = 1280;
pub const THUMB_H: usize = 720;

/// Draws a thumbnail into `buf` (NV12, `THUMB_W × THUMB_H`): the frame
/// `src` (`sw × sh`) filling it, darker towards the bottom, and `title` in
/// big white letters at the bottom left under a coloured bar.
pub fn draw_thumbnail(
    buf: &mut [u8],
    src: &[u8],
    (sw, sh): (usize, usize),
    title: &str,
    accent: (u8, u8, u8),
    fonts: Option<&crate::text::Fonts>,
) {
    use crate::paint::{self, Canvas, Yuv};
    let (w, h) = (THUMB_W, THUMB_H);
    let m = crate::nv12::Matrix::for_height(h as u32);
    let Some(mut c) = Canvas::new(buf, w, h) else { return };
    c.clear(Yuv::rgb(m, 18, 18, 22));
    c.draw_frame(src, sw, sh, paint::cover_crop(sw, sh, w, h), 0, 0, w, h, false);
    let title = title.trim();
    if title.is_empty() {
        return;
    }
    shade_bottom(buf, w, h, 0.38, 0.82);
    let Some(fonts) = fonts else { return };
    let max_w = w as f32 * 0.86;
    let mut px = 104.0;
    let mut lines = fonts.wrap(title, px, max_w);
    while lines.len() > 3 && px > 54.0 {
        px -= 6.0;
        lines = fonts.wrap(title, px, max_w);
    }
    lines.truncate(3);
    let masks: Vec<_> = lines.iter().map(|l| fonts.render(l, px)).collect();
    let line_h = (px * 1.12).max(masks.iter().map(|k| k.h).max().unwrap_or(0) as f32);
    let left = (w as f32 * 0.06) as i64;
    let bottom = h as f32 * 0.92;
    let top = bottom - line_h * masks.len() as f32;
    let Some(mut c) = Canvas::new(buf, w, h) else { return };
    let bar_h = (px * 0.14).max(8.0);
    c.round_rect(left as f32, top - bar_h * 2.6, px * 1.6, bar_h, bar_h / 2.0, Yuv::rgb(m, accent.0, accent.1, accent.2), 1.0);
    let shadow = Yuv::rgb(m, 0, 0, 0);
    let white = Yuv::rgb(m, 255, 255, 255);
    let off = (px * 0.05).max(3.0) as i64;
    for (i, k) in masks.iter().enumerate() {
        let y = (top + line_h * i as f32 + (line_h - k.h as f32) / 2.0) as i64;
        c.mask(left + off, y + off, &k.data, k.w, k.h, shadow, 0.65);
        c.mask(left, y, &k.data, k.w, k.h, white, 1.0);
    }
}

/// Darkens the rows below `from` (0 to 1 of the height) more and more, up
/// to `most` at the bottom.
fn shade_bottom(buf: &mut [u8], w: usize, h: usize, from: f32, most: f32) {
    if buf.len() < w * h * 3 / 2 {
        return;
    }
    let y0 = (h as f32 * from) as usize;
    let k_at = |y: usize| -> u32 {
        let t = ((y.saturating_sub(y0)) as f32 / (h - y0).max(1) as f32).clamp(0.0, 1.0);
        (t.powf(1.3) * most * 256.0) as u32
    };
    let (luma, chroma) = buf.split_at_mut(w * h);
    for y in y0..h {
        let k = k_at(y);
        for p in &mut luma[y * w..(y + 1) * w] {
            *p = ((*p as u32 * (256 - k) + 16 * k) >> 8) as u8;
        }
    }
    for cy in y0 / 2..h / 2 {
        let k = k_at(cy * 2);
        for p in &mut chroma[cy * w..(cy + 1) * w] {
            *p = ((*p as u32 * (256 - k) + 128 * k) >> 8) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trim_and_struck_words_become_cuts() {
        let plan = Plan { trim_start_ms: 2_000, trim_end_ms: 50_000, removed: vec![(10_000, 10_400), (10_600, 11_000), (30_000, 30_500)], ..Default::default() };
        let cuts = plan.cuts(60_000);
        assert_eq!(cuts, vec![(0, 2_000), (9_960, 11_040), (29_960, 30_540), (50_000, 60_000)]);
    }

    #[test]
    fn the_copy_after_recording_takes_its_own_size_and_rate() {
        let out = out_size(Export::Original, 3840, 2160, 30, 20_000_000);
        let f = Finish { height: 1080, fps: 60, boost: true }.apply(out);
        assert_eq!((f.width, f.height, f.fps), (1920, 1080, 60));
        // A quarter of the pixels, twice the frames, 30 % more.
        assert!(f.bitrate > 20_000_000 / 4 && f.bitrate < 20_000_000 / 2, "{}", f.bitrate);
        // Never bigger or slower than the recording.
        let same = Finish { height: 4000, fps: 15, boost: false }.apply(out);
        assert_eq!((same.width, same.height, same.fps, same.bitrate), (3840, 2160, 30, 20_000_000));
        assert_eq!(Finish::default().apply(out), out);
    }

    #[test]
    fn a_trim_that_keeps_almost_nothing_is_ignored() {
        let plan = Plan { trim_start_ms: 5_000, trim_end_ms: 5_500, ..Default::default() };
        assert!(plan.cuts(60_000).is_empty());
        let plan = Plan { trim_start_ms: 0, trim_end_ms: 0, ..Default::default() };
        assert_eq!(plan.trim(60_000), (0, 60_000));
        let plan = Plan { trim_end_ms: 90_000, ..Default::default() };
        assert_eq!(plan.trim(60_000), (0, 60_000));
    }

    #[test]
    fn struck_words_are_kept_in_the_recording() {
        let plan = Plan { removed: vec![(59_900, 61_000), (500, 400)], ..Default::default() };
        assert_eq!(plan.cuts(60_000), vec![(59_860, 60_000)]);
    }

    #[test]
    fn exports_never_enlarge_and_stay_even() {
        let yt = out_size(Export::Youtube, 3840, 2160, 60, 40_000_000);
        assert_eq!((yt.width, yt.height, yt.fps), (1920, 1080, 60));
        assert_eq!(yt.bitrate, 12_000_000);
        let small = out_size(Export::Youtube, 1280, 720, 30, 5_000_000);
        assert_eq!((small.width, small.height), (1280, 720));
        let light = out_size(Export::Light, 1920, 1080, 60, 8_000_000);
        assert_eq!((light.width, light.height, light.fps, light.audio_kbps), (1280, 720, 30, 128));
        assert!(light.bitrate <= 1_200_000);
        let odd = out_size(Export::Light, 1366, 768, 30, 0);
        assert_eq!((odd.width % 2, odd.height), (0, 720));
        let v = out_size(Export::Vertical, 1920, 1080, 30, 0);
        assert!(v.vertical && v.height > v.width && v.width % 2 == 0);
        let o = out_size(Export::Original, 2560, 1440, 30, 20_000_000);
        assert_eq!((o.width, o.height, o.bitrate), (2560, 1440, 20_000_000));
    }

    #[test]
    fn outputs_are_named_and_recognised() {
        let s = "Rekko 2026-12-18 10-00";
        for kind in [Export::Youtube, Export::Vertical, Export::Light, Export::Original] {
            let name = output_name(s, kind);
            assert!(is_made_file(&name), "{name}");
            assert!(output_kind(s, &name).is_some(), "{name}");
        }
        assert_eq!(output_kind(s, &format!("{s} (Short 2).mp4")), Some("short"));
        assert_eq!(output_kind(s, &format!("{s}.fr.srt")), Some("subtitles"));
        assert_eq!(output_kind(s, &format!("{s}.srt")), Some("subtitles"));
        assert_eq!(output_kind(s, &format!("{s} chapters.txt")), Some("chapters"));
        assert_eq!(output_kind(s, &format!("{s} YouTube.txt")), Some("text"));
        assert_eq!(output_kind(s, &thumbnail_name(s)), Some("thumbnail"));
        assert_eq!(output_kind(s, &format!("{s}.mp4")), None);
        assert_eq!(output_kind(s, &format!("{s} 2.mp4")), None);
        assert!(is_made_file("A (Short 3).mp4"));
        assert!(!is_made_file("A (Short x).mp4"));
        assert!(!is_made_file("Rekko 1.mp4"));
        assert!(!is_made_file("My lighthouse.mp4"));
    }

    #[test]
    fn details_survive_a_round_trip_and_old_files() {
        let mut sc = Sidecar { version: SIDECAR_VERSION, width: 1920, height: 1080, fps: 30, audio: true, duration_ms: 5_000, ..Default::default() };
        sc.log.click(100, 0.5, 0.5, false);
        sc.transcript = Some(Transcript { key: transcript_key("fr", "Rekko, Tauri"), sentences: vec![vec![(0, 400, "Bonjour".into())]] });
        let text = serde_json::to_string(&sc).unwrap();
        let back: Sidecar = serde_json::from_str(&text).unwrap();
        assert_eq!(back.width, 1920);
        assert_eq!(back.log.clicks.len(), 1);
        assert_eq!(back.transcript, sc.transcript);
        let old: Sidecar = serde_json::from_str(r#"{"width":1280,"height":720}"#).unwrap();
        assert_eq!((old.width, old.fps, old.transcript), (1280, 0, None));
    }

    #[test]
    fn details_are_saved_next_to_the_recording() {
        let dir = std::env::temp_dir().join(format!("rekko-studio-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let video = dir.join("Rekko 1.mp4");
        let sc = Sidecar { width: 640, height: 360, ..Default::default() };
        save(&video, &sc).unwrap();
        assert!(sidecar_path(&video).ends_with(".rekko/Rekko 1.mp4.json"));
        assert_eq!(load(&video).unwrap().width, 640);
        let moved = dir.join("Renamed.mp4");
        rename(&video, &moved);
        assert!(load(&video).is_none());
        assert_eq!(load(&moved).unwrap().height, 360);
        forget(&moved);
        assert!(load(&moved).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcript_key_ignores_spacing() {
        assert_eq!(transcript_key("fr", " Rekko ,Tauri\n"), transcript_key("fr", "Rekko,Tauri"));
        assert_ne!(transcript_key("fr", ""), transcript_key("en", ""));
    }

    #[test]
    fn thumbnail_shows_the_frame_and_darkens_the_bottom() {
        let (sw, sh) = (64usize, 36usize);
        let src = vec![200u8; sw * sh * 3 / 2];
        let mut buf = vec![0u8; THUMB_W * THUMB_H * 3 / 2];
        draw_thumbnail(&mut buf, &src, (sw, sh), "A title", (64, 156, 255), None);
        let top = buf[10 * THUMB_W + 10];
        let bottom = buf[(THUMB_H - 4) * THUMB_W + 10];
        assert!(top > 150, "top {top}");
        assert!(bottom < top, "bottom {bottom} top {top}");
        // No title: the frame alone.
        let mut plain = vec![0u8; THUMB_W * THUMB_H * 3 / 2];
        draw_thumbnail(&mut plain, &src, (sw, sh), "  ", (0, 0, 0), None);
        assert!(plain[(THUMB_H - 4) * THUMB_W + 10] > 150);
    }

    #[test]
    fn layouts_inserts_and_sound_in_the_plan() {
        let plan: Plan = serde_json::from_str(
            r#"{"layouts": [[0, "screen"], [5000, "sideBySide"], [9000, "camera"]],
                "inserts": [{"path": "C:\\a.png", "kind": "image", "startMs": 2000, "lenMs": 3000},
                            {"path": "C:\\b.mp4", "kind": "video", "startMs": 3000, "lenMs": 99000, "fromMs": 500},
                            {"path": "", "kind": "image", "startMs": 0, "lenMs": 1000},
                            {"path": "C:\\c.png", "kind": "image", "startMs": 9800, "lenMs": 100}],
                "sound": {"gainDb": -3, "mono": true, "regions": [{"startMs": 1, "endMs": 900, "gainDb": -60}]}}"#,
        )
        .unwrap();
        assert_eq!(plan.layout_at(4000), Some(Layout::Screen));
        assert_eq!(plan.layout_at(6000), Some(Layout::SideBySide));
        assert_eq!(plan.layout_at(9500), Some(Layout::Camera));
        assert_eq!(Plan::default().layout_at(100), None, "the recording's own layout");
        let ins = plan.inserts(10_000);
        assert_eq!(ins.len(), 2, "empty and too short ones are left out");
        assert_eq!(ins[1].len_ms, 7000, "cut at the end of the recording");
        assert_eq!(insert_at(&ins, 2500), Some((0, 500)));
        assert_eq!(insert_at(&ins, 4000), Some((1, 1000)), "the later one is on top");
        assert_eq!(insert_at(&ins, 1000), None);
        assert!(plan.sound.mono && plan.sound.gain_db == -3.0);
        assert_eq!(plan.chapters, None);
        // Plans from 0.20 still read.
        let old: Plan = serde_json::from_str(r#"{"trimStartMs": 10, "export": "youtube"}"#).unwrap();
        assert!(old.layouts.is_empty() && old.inserts.is_empty() && old.sound.is_plain());
    }

    #[test]
    fn the_wave_shows_each_side_and_finds_stereo() {
        let mut b = WaveBuilder::new(1000);
        // Same on both sides, louder in the second half.
        let pcm: Vec<i16> = (0..48_000).flat_map(|i| {
            let v = if i < 24_000 { 3000 } else { 16000 };
            [v, v]
        }).collect();
        b.push(0, &pcm[..48_000]);
        b.push(24_000, &pcm[48_000..]);
        let w = b.finish();
        assert!(!w.stereo, "both sides alike");
        assert_eq!(w.left.len(), wave_slices(1000));
        assert!(w.left[10] < 30 && w.left[w.left.len() - 10] > 120);
        assert_eq!(wave_slices(9 * 60_000), 21_600, "25 ms slices");
        assert_eq!(wave_slices(100), WAVE_MIN_SLICES);
        assert_eq!(wave_slices(10 * 3_600_000), WAVE_MAX_SLICES);
        assert!((w.peak_db - -6.24).abs() < 0.1, "{}", w.peak_db);
        let mut b = WaveBuilder::new(500);
        let pcm: Vec<i16> = (0..24_000).flat_map(|i| [((i % 100) * 200) as i16, 0]).collect();
        b.push(0, &pcm);
        let w = b.finish();
        assert!(w.stereo, "only the left side");
        assert!(w.right.iter().all(|&v| v == 0));
        assert_eq!(WaveBuilder::new(10).finish().peak_db, -90.0);
    }
}
