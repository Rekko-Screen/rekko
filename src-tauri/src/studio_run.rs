//! The "- Edited" copy on Windows: reads a recording's details (or works
//! them out for a file Rekko didn't save details of) and builds the editing
//! job for the copy.

use std::path::Path;

use crate::effects::Effects;
use crate::formats::VideoFormat;
use crate::mf_reader;
use crate::mf_writer::WriterConfig;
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

/// The settings of the editing: what was drawn while recording isn't
/// drawn again.
fn edit_effects(mut fx: Effects, sc: &Sidecar) -> Effects {
    if sc.keys_live {
        fx.keystrokes = false;
    }
    fx.redo = false;
    fx
}

/// The editing that makes the copy of `path` with `effects` and `plan`.
pub fn make_job(path: &Path, effects: Effects, plan: &Plan) -> Result<post::Job, String> {
    let sc = details(path)?;
    if sc.duration_ms == 0 {
        return Err("The recording can't be read (it has no length).".into());
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into());
    let target = path.with_file_name(studio::output_name(&stem, plan.export));
    let out = studio::out_size(plan.export, sc.width, sc.height, sc.fps, sc.bitrate);
    let out = plan.finish.map_or(out, |f| f.apply(out));
    let job = post::StudioJob {
        target,
        out,
        cuts: plan.cuts(sc.duration_ms),
        sound: plan.sound.checked(),
    };
    Ok(post::Job {
        path: path.to_path_buf(),
        config: config_of(&sc),
        duration_ms: sc.duration_ms,
        effects: edit_effects(effects, &sc),
        log: sc.log,
        studio: Some(job),
    })
}
