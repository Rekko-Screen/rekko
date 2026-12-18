//! Studio: turns a finished recording into new videos (the recording itself
//! is never changed). What it needs from the recording (its size, the mouse
//! and clicks, the camera's place) is saved next to it when recording stops,
//! in `.rekko/<file name>.json`, with the words heard once they are.
//!
//! This file holds the parts that don't touch Windows: the saved details,
//! what to cut, the export sizes, file names and the thumbnail picture.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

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
}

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

    /// The background music and its level (0 to 1), if any.
    pub fn bed(&self) -> Option<(&str, f32)> {
        let p = self.music.trim();
        (!p.is_empty() && self.music_volume > 0).then(|| (p, self.music_volume.min(100) as f32 / 100.0))
    }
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
}
