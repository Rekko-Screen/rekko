//! Studio on Windows: reads a recording's details (or works them out for a
//! file Rekko didn't save details of), shows its frames, hears its words,
//! makes thumbnails and builds the editing job for a new video.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::effects::Effects;
use crate::formats::VideoFormat;
use crate::mf_reader::{self, VideoIn};
use crate::mf_writer::WriterConfig;
use crate::nv12::Matrix;
use crate::paint::Canvas;
use crate::post;
use crate::studio::{self, Plan, Sidecar, SIDECAR_VERSION};

/// The details of `path`: saved when it was recorded, or read from the file
/// (and saved, so the words heard can be kept with them).
pub fn details(path: &Path) -> Result<Sidecar, String> {
    if let Some(sc) = studio::load(path).filter(|s| s.width >= 2 && s.height >= 2) {
        return Ok(sc);
    }
    if !path.is_file() {
        return Err("The recording isn't there any more.".into());
    }
    let p = mf_reader::probe(path)?;
    let sc = Sidecar {
        version: SIDECAR_VERSION,
        width: p.width,
        height: p.height,
        fps: p.fps,
        bitrate: p.bitrate,
        audio_kbps: 192,
        audio: p.audio,
        hardware: false,
        duration_ms: p.duration_ms,
        ..Default::default()
    };
    if let Err(e) = studio::save(path, &sc) {
        log::warn!("couldn't save the details of {}: {e}", path.display());
    }
    Ok(sc)
}

/// What Studio shows about a recording.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub duration_ms: u64,
    pub audio: bool,
    /// Mouse and clicks were saved (smart zoom and the vertical video
    /// follow them).
    pub has_events: bool,
    /// Words heard, if they were, for this language and these custom words.
    pub transcript: Option<Vec<Vec<crate::edit_plan::Timed>>>,
    pub made: Vec<Made>,
    /// Chapter marks made while recording.
    pub chapters: Vec<u64>,
    /// The camera bubble was in the video (so Studio can make layouts).
    pub camera: bool,
    /// Layouts switched while recording (drawn into the video then).
    pub live_layouts: bool,
    /// "Redo" marks made while recording.
    pub redos: usize,
    /// Mouse and clicks were saved (for the cursor highlight).
    pub has_mouse: bool,
    /// Shortcuts were drawn into the video while recording.
    pub keys_live: bool,
}

/// A file made from a recording.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Made {
    pub kind: &'static str,
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub modified: u64,
}

/// The files made from `path` that are next to it, newest first.
pub fn made_files(path: &Path) -> Vec<Made> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(dir) = path.parent() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Made> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let kind = studio::output_kind(&stem, &name)?;
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            Some(Made { kind, path: e.path().to_string_lossy().into_owned(), name, size_bytes: m.len(), modified })
        })
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.modified));
    out
}

pub fn info(path: &Path, language: &str, words: &str) -> Result<Info, String> {
    let sc = details(path)?;
    let key = studio::transcript_key(language, words);
    let log = &sc.log;
    Ok(Info {
        width: sc.width,
        height: sc.height,
        fps: sc.fps,
        duration_ms: sc.duration_ms,
        audio: sc.audio,
        has_events: !log.moves.is_empty() || !log.clicks.is_empty(),
        chapters: log.chapters.clone(),
        camera: log.bubble.iter().any(|b| b.1.is_some()),
        live_layouts: log.layouts.iter().any(|l| l.1 != crate::compose::Layout::Screen),
        redos: log.redos.len(),
        has_mouse: !log.moves.is_empty(),
        keys_live: sc.keys_live,
        transcript: sc.transcript.filter(|t| t.key == key).map(|t| t.sentences),
        made: made_files(path),
    })
}

fn config_of(sc: &Sidecar) -> WriterConfig {
    WriterConfig {
        width: sc.width & !1,
        height: sc.height & !1,
        fps: sc.fps.clamp(1, 240),
        bitrate: sc.bitrate,
        audio_kbps: if sc.audio_kbps == 0 { 192 } else { sc.audio_kbps },
        audio: sc.audio,
        video: true,
        hardware: sc.hardware,
        encoding: VideoFormat::Mp4.encoding(),
        tuned: false,
    }
}

/// The settings of a Studio editing: what was drawn while recording isn't
/// drawn again, and the vertical copy is a separate export.
fn studio_effects(mut fx: Effects, sc: &Sidecar) -> Effects {
    if sc.keys_live {
        fx.keystrokes = false;
    }
    fx.short_export = false;
    // Chapter marks always count; "redo" marks made while recording go with
    // the retakes.
    fx.chapters = true;
    fx.redo = fx.cut_retakes;
    fx
}

fn job_for(path: &Path, sc: Sidecar, effects: Effects, data_dir: PathBuf, studio: Option<post::StudioJob>) -> post::Job {
    post::Job {
        path: path.to_path_buf(),
        config: config_of(&sc),
        duration_ms: sc.duration_ms,
        effects: studio_effects(effects, &sc),
        log: sc.log,
        data_dir,
        exe: std::env::current_exe().unwrap_or_default(),
        studio,
    }
}

/// The editing that makes a new video from `path` with `effects` and `plan`.
pub fn make_job(path: &Path, effects: Effects, plan: &Plan, data_dir: PathBuf) -> Result<post::Job, String> {
    let sc = details(path)?;
    if sc.duration_ms == 0 {
        return Err("The recording can't be read (it has no length).".into());
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into());
    let target = path.with_file_name(studio::output_name(&stem, plan.export));
    let out = studio::out_size(plan.export, sc.width, sc.height, sc.fps, sc.bitrate);
    let out = plan.finish.map_or(out, |f| f.apply(out));
    let key = studio::transcript_key(effects.language(), &effects.subtitle_words);
    let words = sc.transcript.as_ref().filter(|t| t.key == key).map(|t| t.sentences.clone());
    let job = post::StudioJob {
        target,
        out,
        cuts: plan.cuts(sc.duration_ms),
        trim: plan.trim(sc.duration_ms),
        bed: plan.bed().map(|(p, g)| (PathBuf::from(p), g)),
        words,
        layouts: plan.layouts.clone(),
        inserts: plan.inserts(sc.duration_ms),
        sound: plan.sound.checked(),
    };
    let mut sc = sc;
    // Chapter marks: the ones set in Studio, or those made while recording.
    if let Some(marks) = &plan.chapters {
        let mut marks: Vec<u64> = marks.iter().copied().filter(|&t| t < sc.duration_ms).collect();
        marks.sort_unstable();
        marks.dedup();
        sc.log.chapters = marks;
    }
    Ok(job_for(path, sc, effects, data_dir, Some(job)))
}

/// Hears the words of `path` and keeps them with its details.
pub fn transcript(path: &Path, effects: Effects, data_dir: PathBuf, progress: &mut dyn FnMut(u32, &str)) -> Result<Vec<Vec<crate::edit_plan::Timed>>, String> {
    let sc = details(path)?;
    if !sc.audio {
        return Err("The recording has no sound, so there are no words to show.".into());
    }
    let key = studio::transcript_key(effects.language(), &effects.subtitle_words);
    if let Some(t) = sc.transcript.as_ref().filter(|t| t.key == key) {
        return Ok(t.sentences.clone());
    }
    let job = job_for(path, sc.clone(), effects, data_dir, None);
    let words = post::hear(&job, progress)?;
    let mut sc = sc;
    sc.transcript = Some(studio::Transcript { key, sentences: words.clone() });
    if let Err(e) = studio::save(path, &sc) {
        log::warn!("couldn't keep the words of {}: {e}", path.display());
    }
    Ok(words)
}

/// The sound of `path` drawn for the audio track (worked out once, then
/// kept next to it).
pub fn wave(path: &Path) -> Result<studio::Wave, String> {
    let sc = details(path)?;
    let cache = studio::wave_path(path);
    if let Some(w) = std::fs::read_to_string(&cache).ok().and_then(|t| serde_json::from_str::<studio::Wave>(&t).ok()) {
        if w.duration_ms == sc.duration_ms && w.left.len() == studio::wave_slices(sc.duration_ms) {
            return Ok(w);
        }
    }
    if !sc.audio {
        return Err("This recording has no sound.".into());
    }
    crate::recorder::ensure_com();
    crate::mf_writer::mf_startup()?;
    let mut b = studio::WaveBuilder::new(sc.duration_ms);
    let found = mf_reader::for_each_audio(path, |pos, pcm| {
        b.push(pos, pcm);
        Ok(())
    })?;
    if !found {
        return Err("This recording has no sound.".into());
    }
    let w = b.finish();
    if let Ok(text) = serde_json::to_string(&w) {
        let _ = std::fs::create_dir_all(cache.parent().unwrap_or(Path::new(".")));
        let _ = std::fs::write(&cache, text);
    }
    Ok(w)
}

/// What a file put on the video track is: its kind, size and length.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub kind: studio::InsertKind,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u64,
}

/// Checks a picture or video before it goes on the video track.
pub fn media(path: &Path) -> Result<Media, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "png" | "jpg" | "jpeg") {
        let (w, h) = image::image_dimensions(path).map_err(|_| "Rekko can't read this picture. Use a PNG or JPEG.".to_string())?;
        return Ok(Media { kind: studio::InsertKind::Image, width: w, height: h, duration_ms: 0 });
    }
    crate::recorder::ensure_com();
    crate::mf_writer::mf_startup()?;
    let p = mf_reader::probe(path).map_err(|_| "Rekko can't read this video. Use an MP4 file.".to_string())?;
    Ok(Media { kind: studio::InsertKind::Video, width: p.width, height: p.height, duration_ms: p.duration_ms })
}

/// The picture of `path` at `at_ms`, at its own size (NV12).
fn frame_at(path: &Path, sc: &Sidecar, at_ms: u64) -> Result<Vec<u8>, String> {
    crate::recorder::ensure_com();
    let (w, h) = (sc.width as usize & !1, sc.height as usize & !1);
    let mut v = VideoIn::open(path, w, h)?;
    let want = (at_ms.min(sc.duration_ms.saturating_sub(50)) * 10_000) as i64;
    v.seek(want)?;
    let (mut cur, mut next) = (Vec::new(), Vec::new());
    if v.next(&mut cur)?.is_none() {
        return Err("No picture there.".into());
    }
    // From the key frame before it, up to the frame showing then.
    let half = 5_000_000 / sc.fps.max(1) as i64;
    let mut guard = 0;
    while let Some(t) = v.next(&mut next)? {
        if t > want + half || guard > 2_000 {
            break;
        }
        std::mem::swap(&mut cur, &mut next);
        guard += 1;
    }
    Ok(cur)
}

/// `src` (`w × h` NV12) as a JPEG `width` wide, as a data URL.
fn jpeg_url(src: &[u8], (w, h): (usize, usize), width: usize) -> Result<String, String> {
    let tw = width.clamp(64, 1280).min(w) & !1;
    let th = ((h * tw / w.max(1)) & !1).max(2);
    let mut small = vec![0u8; tw * th * 3 / 2];
    if let Some(mut c) = Canvas::new(&mut small, tw, th) {
        c.draw_frame(src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, tw, th, false);
    }
    let rgb = crate::cards::nv12_to_rgb(&small, tw, th, Matrix::for_height(h as u32));
    let mut out = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82),
        &rgb,
        tw as u32,
        th as u32,
        image::ExtendedColorType::Rgb8,
    )
    .map_err(|e| e.to_string())?;
    Ok(format!("data:image/jpeg;base64,{}", crate::cards::base64(&out)))
}

/// A small picture of `path` at `at_ms`.
pub fn frame(path: &Path, at_ms: u64, width: usize) -> Result<String, String> {
    let sc = details(path)?;
    let f = frame_at(path, &sc, at_ms)?;
    jpeg_url(&f, (sc.width as usize & !1, sc.height as usize & !1), width)
}

/// A saved thumbnail and how it looks.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thumbnail {
    pub path: String,
    pub preview: String,
}

/// Makes "<name> - Thumbnail.png" (1280 × 720) from the picture at `at_ms`
/// with `title` on it. `save` false only shows it.
pub fn thumbnail(path: &Path, at_ms: u64, title: &str, accent: &str, save: bool) -> Result<Thumbnail, String> {
    let sc = details(path)?;
    let f = frame_at(path, &sc, at_ms)?;
    let (tw, th) = (studio::THUMB_W, studio::THUMB_H);
    let mut buf = vec![0u8; tw * th * 3 / 2];
    let fonts = crate::text::Fonts::system();
    let accent = crate::cards::parse_hex(accent).unwrap_or(crate::compose::SAID_BLUE);
    studio::draw_thumbnail(&mut buf, &f, (sc.width as usize & !1, sc.height as usize & !1), title, accent, fonts.as_deref());
    let preview = jpeg_url(&buf, (tw, th), 640)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into());
    let dst = path.with_file_name(studio::thumbnail_name(&stem));
    if save {
        let rgb = crate::cards::nv12_to_rgb(&buf, tw, th, Matrix::for_height(th as u32));
        let mut png = Vec::new();
        image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut png), &rgb, tw as u32, th as u32, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        std::fs::write(&dst, png).map_err(|e| format!("Couldn't save the thumbnail: {e}"))?;
    }
    Ok(Thumbnail { path: dst.to_string_lossy().into_owned(), preview })
}
