//! Automatic subtitles: the speech model, its download, and turning the
//! voice of a recording into timed text.
//!
//! The model (whisper "small", 5-bit, about 190 MB) is downloaded the first
//! time the subtitles are switched on, checked against its SHA-256 and kept
//! in the app data folder. Speech recognition runs in a separate copy of Rekko started
//! with `--transcribe`, so a crash there (or a processor too old for it)
//! never takes the app or the recording down with it.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

pub const MODEL_FILE: &str = "ggml-small-q5_1.bin";
pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small-q5_1.bin";
pub const MODEL_SHA256: &str = "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb";
/// Models of earlier versions, removed once the new one is in place.
const OLD_MODELS: &[&str] = &["ggml-base.bin"];

/// The speech model's sample rate.
#[cfg_attr(not(all(windows, feature = "subtitles")), allow(dead_code))]
pub const RATE: u32 = 16_000;

/// Where the model is kept.
pub fn model_path(data_dir: &Path) -> PathBuf {
    data_dir.join("speech").join(MODEL_FILE)
}

/// A marker written once the model's checksum was verified, so it isn't
/// checked again at every start.
fn verified_marker(model: &Path) -> PathBuf {
    model.with_extension("verified")
}

/// True when the model is downloaded and checked.
pub fn model_ready(model: &Path) -> bool {
    verified(model, MODEL_SHA256)
}

fn verified(model: &Path, sha: &str) -> bool {
    let Ok(meta) = std::fs::metadata(model) else { return false };
    let Ok(mark) = std::fs::read_to_string(verified_marker(model)) else { return false };
    mark.trim() == format!("{sha} {}", meta.len())
}

/// SHA-256 of a file, as hex.
#[cfg_attr(not(test), allow(dead_code))]
pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    use sha2::Digest;
    let mut f = std::fs::File::open(path)?;
    let mut h = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Copies `body` into `model` (through a `.part` file), checking its SHA-256
/// against `sha`. `progress(done, total)` is called as bytes arrive
/// (`total` 0 when unknown). Stops when `cancel` is set.
pub fn save_model(
    mut body: impl Read,
    total: u64,
    model: &Path,
    sha: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let dir = model.parent().ok_or("No folder for the speech model.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let part = model.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
    use sha2::Digest;
    let mut hasher = sha2::Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut done = 0u64;
    let result = (|| -> Result<(), String> {
        loop {
            if cancel.load(Ordering::SeqCst) {
                return Err("Download cancelled.".into());
            }
            let n = body.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
            file.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
            done += n as u64;
            progress(done, total);
        }
        file.flush().map_err(|e| format!("Couldn't save the speech model: {e}"))?;
        if total > 0 && done != total {
            return Err("The download was cut short. Please try again.".into());
        }
        let got = hex(&hasher.finalize_reset());
        if got != sha {
            return Err("The downloaded speech model is damaged. Please try again.".into());
        }
        Ok(())
    })();
    drop(file);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    let _ = std::fs::remove_file(model);
    std::fs::rename(&part, model).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
    std::fs::write(verified_marker(model), format!("{sha} {done}")).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
    Ok(())
}

/// Downloads the speech model from its official place.
pub fn download_model(model: &Path, cancel: &AtomicBool, progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(20))
        .timeout_read(std::time::Duration::from_secs(60))
        .redirects(8)
        .build();
    let resp = agent.get(MODEL_URL).call().map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("The speech model couldn't be downloaded (server answered {code})."),
        other => format!("The speech model couldn't be downloaded. Check the internet connection. ({other})"),
    })?;
    let total = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    save_model(resp.into_reader(), total, model, MODEL_SHA256, cancel, progress)?;
    remove_old_models(model);
    Ok(())
}

/// Frees the space of models earlier versions downloaded.
fn remove_old_models(model: &Path) {
    let Some(dir) = model.parent() else { return };
    for old in OLD_MODELS {
        let p = dir.join(old);
        let _ = std::fs::remove_file(verified_marker(&p));
        let _ = std::fs::remove_file(&p);
    }
}

/// True if this processor can run the speech model (it needs AVX2 and FMA,
/// found in nearly every PC from 2015 on).
pub fn cpu_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
            && std::arch::is_x86_feature_detected!("fma")
            && std::arch::is_x86_feature_detected!("f16c")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

/// What was said, with its time in the audio (ms).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub start: u64,
    pub end: u64,
    pub text: String,
    /// Each word with the time it is said, so the subtitle can follow the
    /// voice word by word (empty from an older copy of the model).
    #[serde(default)]
    pub words: Vec<Heard>,
}

/// One word and when it starts and ends (ms).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// Puts tokens (pieces of words, as bytes, with their start in ms) together
/// into words: a piece starting with a space starts a new word. A word ends
/// where the next begins, the last one at `end`.
#[cfg_attr(not(any(test, all(windows, feature = "subtitles"))), allow(dead_code))]
pub fn words_of(pieces: &[(Vec<u8>, u64)], start: u64, end: u64) -> Vec<Heard> {
    let mut words: Vec<(Vec<u8>, u64)> = Vec::new();
    for (bytes, t) in pieces {
        let new_word = bytes.first() == Some(&b' ') || words.is_empty();
        if new_word {
            words.push((Vec::new(), (*t).clamp(start, end)));
        }
        if let Some(w) = words.last_mut() {
            w.0.extend_from_slice(bytes);
        }
    }
    let mut out: Vec<Heard> = Vec::new();
    for (bytes, t) in words {
        let text = String::from_utf8_lossy(&bytes).trim().to_string();
        if text.is_empty() {
            continue;
        }
        // A piece made only of punctuation belongs to the word before.
        if !text.chars().any(char::is_alphanumeric) {
            if let Some(last) = out.last_mut() {
                last.text.push_str(&text);
                continue;
            }
        }
        let t = out.last().map_or(t, |w| t.max(w.start));
        out.push(Heard { start: t, end: end.max(t), text });
    }
    for i in 1..out.len() {
        out[i - 1].end = out[i].start;
    }
    out
}

/// Longest piece of text the model writes in one go: two subtitle lines.
#[cfg_attr(not(all(windows, feature = "subtitles")), allow(dead_code))]
pub const MAX_CUE_CHARS: usize = 2 * crate::edit_plan::LINE_CHARS;

/// Languages offered in Settings (whisper codes); "auto" detects it.
pub const LANGUAGES: &[&str] = &["auto", "en", "fr", "es", "de", "pt", "it", "nl", "ar", "zh", "ja", "ko", "ru", "hi", "tr"];

/// Writes 16 kHz mono audio for the speech model (raw 32-bit floats).
pub fn write_audio(path: &Path, samples: &[f32]) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    for s in samples {
        out.write_all(&s.to_le_bytes())?;
    }
    out.flush()
}

#[cfg_attr(not(all(windows, feature = "subtitles")), allow(dead_code))]
pub fn read_audio(path: &Path) -> std::io::Result<Vec<f32>> {
    let bytes = std::fs::read(path)?;
    Ok(bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
}

/// Low-pass filter length (taps at 48 kHz) used before keeping one sample
/// in three.
const TAPS: usize = 63;

/// Turns 48 kHz stereo 16-bit audio into the model's 16 kHz mono, a chunk
/// at a time. A low-pass filter comes before keeping one sample in three, so
/// high sounds (hiss, keyboard clicks, "s" sounds) don't fold back into the
/// voice as noise the model would mishear.
pub struct Downmix {
    taps: Vec<f32>,
    /// The last `TAPS` mono samples, as a ring.
    ring: Vec<f32>,
    at: usize,
    phase: u32,
    half: Option<i16>,
    pub out: Vec<f32>,
}

impl Default for Downmix {
    fn default() -> Self {
        Downmix { taps: lowpass(TAPS, 7_200.0 / 48_000.0), ring: vec![0.0; TAPS], at: 0, phase: 0, half: None, out: Vec::new() }
    }
}

/// A windowed-sinc low-pass filter with `n` taps, cutting at `cut` (a
/// fraction of the sample rate), with a gain of 1 for steady sound.
fn lowpass(n: usize, cut: f32) -> Vec<f32> {
    use std::f32::consts::PI;
    let mid = (n - 1) as f32 / 2.0;
    let mut taps: Vec<f32> = (0..n)
        .map(|i| {
            let x = i as f32 - mid;
            let sinc = if x == 0.0 { 2.0 * cut } else { (2.0 * PI * cut * x).sin() / (PI * x) };
            let t = i as f32 / (n - 1) as f32;
            let blackman = 0.42 - 0.5 * (2.0 * PI * t).cos() + 0.08 * (4.0 * PI * t).cos();
            sinc * blackman
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|t| *t /= sum);
    taps
}

impl Downmix {
    pub fn push(&mut self, stereo: &[i16]) {
        let mut rest = stereo;
        if let (Some(l), Some((&r, tail))) = (self.half, rest.split_first()) {
            self.half = None;
            self.add(l, r);
            rest = tail;
        }
        let mut pairs = rest.chunks_exact(2);
        for p in &mut pairs {
            self.add(p[0], p[1]);
        }
        if let [l] = pairs.remainder() {
            self.half = Some(*l);
        }
    }

    fn add(&mut self, l: i16, r: i16) {
        self.ring[self.at] = (l as f32 + r as f32) / 65536.0;
        self.at = (self.at + 1) % TAPS;
        self.phase += 1;
        if self.phase == 3 {
            self.phase = 0;
            let (newer, older) = self.ring.split_at(self.at);
            let sum: f32 = older.iter().chain(newer).zip(&self.taps).map(|(x, t)| x * t).sum();
            self.out.push(sum);
        }
    }

    /// Adds `ms` of silence (the intro, for example).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn silence(&mut self, ms: u64) {
        self.out.extend(std::iter::repeat_n(0.0, (ms * RATE as u64 / 1000) as usize));
    }
}

/// What `transcribe` says when `stop` asked it to end.
pub const STOPPED: &str = "Speech recognition was stopped.";

/// Runs speech recognition in a separate copy of `exe`. `progress` gets 0 to
/// 100. The process is ended as soon as `stop` says so.
#[allow(clippy::too_many_arguments)]
pub fn transcribe(
    exe: &Path,
    audio: &Path,
    model: &Path,
    language: &str,
    hint: Option<&str>,
    translate: bool,
    stop: &dyn Fn() -> bool,
    mut progress: impl FnMut(u32),
) -> Result<Vec<Said>, String> {
    if !cpu_supported() {
        return Err("This processor is too old for automatic subtitles (it needs AVX2).".into());
    }
    let out = audio.with_extension("json");
    let _ = std::fs::remove_file(&out);
    let mut cmd = Command::new(exe);
    cmd.arg("--transcribe").arg(audio).arg(model).arg(&out).arg(language);
    if hint.is_some() || translate {
        cmd.arg(hint.unwrap_or(""));
    }
    if translate {
        cmd.arg("translate");
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start speech recognition: {e}"))?;
    // The progress lines come on their own thread, so a stop is seen at once
    // even while the model works on a long stretch without a word.
    let (tx, rx) = std::sync::mpsc::channel::<u32>();
    if let Some(stdout) = child.stdout.take() {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Some(p) = line.strip_prefix("progress ").and_then(|v| v.trim().parse::<u32>().ok()) {
                    if tx.send(p.min(100)).is_err() {
                        break;
                    }
                }
            }
        });
    } else {
        drop(tx);
    }
    let status = loop {
        if stop() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&out);
            return Err(STOPPED.into());
        }
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(p) => progress(p),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // The output closed: the process is ending.
                if let Some(s) = child.try_wait().map_err(|e| format!("Speech recognition failed: {e}"))? {
                    break s;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    };
    let text = std::fs::read_to_string(&out);
    let _ = std::fs::remove_file(&out);
    match (status.success(), text) {
        (true, Ok(text)) => serde_json::from_str(&text).map_err(|e| format!("Speech recognition gave no result: {e}")),
        (true, Err(e)) => Err(format!("Speech recognition gave no result: {e}")),
        (false, _) => Err(match status.code() {
            Some(3) => "The speech model couldn't be loaded. Turn subtitles off and on to download it again.".into(),
            Some(c) => format!("Speech recognition stopped (code {c})."),
            None => "Speech recognition stopped.".into(),
        }),
    }
}

/// `rekko --transcribe <audio> <model> <out.json> <language> [hint
/// [translate]]`: the separate process. `hint` is the custom words, given to
/// the model before it listens; `translate` writes English whatever the
/// language spoken. Returns the exit code.
#[cfg(all(windows, feature = "subtitles"))]
pub fn run_child(args: &[String]) -> i32 {
    let (audio, model, out, language, hint, translate) = match args {
        [a, m, o, l] => (a, m, o, l, "", false),
        [a, m, o, l, h] => (a, m, o, l, h.as_str(), false),
        [a, m, o, l, h, t] if t == "translate" => (a, m, o, l, h.as_str(), true),
        _ => return 2,
    };
    let hint = Some(hint).filter(|h| !h.trim().is_empty());
    let samples = match read_audio(Path::new(audio)) {
        Ok(s) => s,
        Err(_) => return 2,
    };
    match recognise(&samples, Path::new(model), language, hint, translate) {
        Ok(said) => {
            let json = serde_json::to_string(&said).unwrap_or_else(|_| "[]".into());
            if std::fs::write(out, json).is_err() {
                return 4;
            }
            println!("progress 100");
            0
        }
        Err(code) => code,
    }
}

#[cfg(all(windows, feature = "subtitles"))]
fn recognise(samples: &[f32], model: &Path, language: &str, hint: Option<&str>, translate: bool) -> Result<Vec<Said>, i32> {
    use whisper_rs::{DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    // Better word times (attention alignment), for the models it knows.
    let name = model.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    let preset = if name.contains("small.en") {
        Some(DtwModelPreset::SmallEn)
    } else if name.contains("small") {
        Some(DtwModelPreset::Small)
    } else if name.contains("base.en") {
        Some(DtwModelPreset::BaseEn)
    } else if name.contains("base") {
        Some(DtwModelPreset::Base)
    } else if name.contains("tiny.en") {
        Some(DtwModelPreset::TinyEn)
    } else if name.contains("tiny") {
        Some(DtwModelPreset::Tiny)
    } else {
        None
    };
    let mut cp = WhisperContextParameters::default();
    if let Some(model_preset) = preset {
        cp.dtw_parameters(DtwParameters { mode: DtwMode::ModelPreset { model_preset }, ..Default::default() });
    }
    let ctx = WhisperContext::new_with_params(model, cp).map_err(|_| 3)?;
    let mut state = ctx.create_state().map_err(|_| 3)?;
    // Beam search weighs five readings of each passage and keeps the most
    // likely, which fixes most of the words a single guess gets wrong.
    let mut params = FullParams::new(SamplingStrategy::BeamSearch { beam_size: 5, patience: -1.0 });
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    params.set_n_threads(threads as i32);
    params.set_language(Some(if LANGUAGES.contains(&language) { language } else { "auto" }));
    params.set_translate(translate);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
    // Times per word, and lines cut between words at about two subtitle
    // lines, so each cue shows while it is said.
    params.set_token_timestamps(true);
    params.set_split_on_word(true);
    params.set_max_len(MAX_CUE_CHARS as i32);
    if let Some(hint) = hint {
        params.set_initial_prompt(hint);
    }
    params.set_progress_callback_safe(|p: i32| {
        println!("progress {}", p.clamp(0, 99));
        let _ = std::io::stdout().flush();
    });
    // Whisper needs at least a second of audio.
    let mut padded;
    let data = if samples.len() < RATE as usize {
        padded = samples.to_vec();
        padded.resize(RATE as usize + 1600, 0.0);
        &padded[..]
    } else {
        samples
    };
    state.full(params, data).map_err(|_| 5)?;
    let eot = ctx.token_eot();
    let mut said = Vec::new();
    for seg in state.as_iter() {
        let text = seg.to_str_lossy().map(|t| t.trim().to_string()).unwrap_or_default();
        if text.is_empty() || seg.no_speech_probability() > 0.8 || is_noise_tag(&text) {
            continue;
        }
        let start = (seg.start_timestamp().max(0) as u64) * 10;
        let end = ((seg.end_timestamp().max(0) as u64) * 10).max(start);
        let mut pieces = Vec::new();
        for i in 0..seg.n_tokens() {
            let Some(tok) = seg.get_token(i) else { continue };
            // Special tokens (end of text, timestamps…) carry no words.
            if tok.token_id() >= eot {
                continue;
            }
            let Ok(bytes) = tok.to_bytes() else { continue };
            let d = tok.token_data();
            let t = if d.t_dtw >= 0 { d.t_dtw } else { d.t0.max(0) };
            pieces.push((bytes.to_vec(), t as u64 * 10));
        }
        let words = words_of(&pieces, start, end);
        said.push(Said { start, end, text, words });
    }
    Ok(said)
}

/// Whisper writes things like "[Music]" or "(applause)" for sounds.
#[cfg_attr(not(all(windows, feature = "subtitles")), allow(dead_code))]
pub fn is_noise_tag(text: &str) -> bool {
    let t = text.trim();
    (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) || t.chars().all(|c| !c.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rekko-speech-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saving_checks_the_sha256() {
        let dir = temp("save");
        let model = dir.join("speech").join(MODEL_FILE);
        let data = b"pretend model".repeat(10_000);
        let sha = {
            use sha2::Digest;
            hex(&sha2::Sha256::digest(&data))
        };
        let cancel = AtomicBool::new(false);
        let mut last = (0, 0);
        save_model(&data[..], data.len() as u64, &model, &sha, &cancel, |d, t| last = (d, t)).unwrap();
        assert_eq!(last, (data.len() as u64, data.len() as u64));
        assert!(verified(&model, &sha) && !model_ready(&model));
        assert_eq!(sha256_file(&model).unwrap(), sha);
        assert!(!model.with_extension("part").exists());

        // Damaged or short downloads are refused and leave nothing behind.
        let other = dir.join("other").join(MODEL_FILE);
        assert!(save_model(&data[..], data.len() as u64, &other, MODEL_SHA256, &cancel, |_, _| {}).is_err());
        assert!(!other.exists() && !other.with_extension("part").exists());
        assert!(save_model(&data[..100], data.len() as u64, &other, &sha, &cancel, |_, _| {}).is_err());
        cancel.store(true, Ordering::SeqCst);
        assert!(save_model(&data[..], 0, &other, &sha, &cancel, |_, _| {}).unwrap_err().contains("cancelled"));

        // The model of an earlier version is removed.
        let old = dir.join("speech").join("ggml-base.bin");
        std::fs::write(&old, b"old").unwrap();
        std::fs::write(verified_marker(&old), b"x 3").unwrap();
        remove_old_models(&model);
        assert!(!old.exists() && !verified_marker(&old).exists() && model.exists());

        // A file changed afterwards no longer counts as ready.
        std::fs::write(&model, b"short").unwrap();
        assert!(!verified(&model, &sha));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn downmix_to_16k_mono() {
        let mut d = Downmix::default();
        // 48 frames of L=16384, R=-16384 then 48 of both 16384: 16 + 16 samples.
        let mut pcm = Vec::new();
        for _ in 0..48 {
            pcm.extend_from_slice(&[16384i16, -16384]);
        }
        for _ in 0..48 {
            pcm.extend_from_slice(&[16384i16, 16384]);
        }
        for chunk in pcm.chunks(7) {
            d.push(chunk);
        }
        assert_eq!(d.out.len(), 32);
        assert_eq!(d.out[0], 0.0);
        // The low-pass ripples a little after a jump.
        assert!((d.out[31] - 0.5).abs() < 1e-2, "{}", d.out[31]);
        d.silence(1000);
        assert_eq!(d.out.len(), 32 + 16_000);
    }

    /// Strength of a tone after the downmix (RMS of the second half).
    fn level_after(freq: f32) -> f32 {
        let mut d = Downmix::default();
        let pcm: Vec<i16> = (0..48_000)
            .flat_map(|i| {
                let v = ((2.0 * std::f32::consts::PI * freq * i as f32 / 48_000.0).sin() * 16384.0) as i16;
                [v, v]
            })
            .collect();
        d.push(&pcm);
        let tail = &d.out[d.out.len() / 2..];
        (tail.iter().map(|x| x * x).sum::<f32>() / tail.len() as f32).sqrt()
    }

    #[test]
    fn downmix_keeps_the_voice_and_drops_what_would_fold_back() {
        let full = 0.5 / 2f32.sqrt();
        // Voice frequencies pass unchanged.
        for f in [200.0, 1_000.0, 4_000.0, 6_000.0] {
            assert!((level_after(f) / full - 1.0).abs() < 0.05, "{f} Hz: {}", level_after(f) / full);
        }
        // Above 8 kHz they would come back as false voice: removed.
        for f in [9_000.0, 12_000.0, 20_000.0] {
            assert!(level_after(f) / full < 0.01, "{f} Hz: {}", level_after(f) / full);
        }
    }

    #[test]
    fn tokens_become_words() {
        let p = |s: &str, t: u64| (s.as_bytes().to_vec(), t);
        // "ê" split over two tokens stays whole; punctuation joins its word.
        let e = "ê".as_bytes();
        let pieces = vec![
            p(" Bonjour", 1000),
            p(" à", 1400),
            p(" Kmer", 1600),
            p("Host", 1800),
            p("ing", 1900),
            (vec![b' ', b'f', e[0]], 2300),
            (vec![e[1], b't'], 2350),
            p("e", 2400),
            p(".", 2600),
        ];
        let w = words_of(&pieces, 900, 3000);
        let texts: Vec<_> = w.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["Bonjour", "à", "KmerHosting", "fête."]);
        assert_eq!((w[0].start, w[0].end), (1000, 1400));
        assert_eq!((w[2].start, w[2].end), (1600, 2300));
        assert_eq!((w[3].start, w[3].end), (2300, 3000));
        // Times never go back or leave the segment.
        let w = words_of(&[p(" a", 5000), p(" b", 100), p(" c", 2000)], 1000, 3000);
        assert_eq!(w.iter().map(|w| (w.start, w.end)).collect::<Vec<_>>(), [(3000, 3000), (3000, 3000), (3000, 3000)]);
        assert!(words_of(&[], 0, 10).is_empty());
    }

    #[test]
    fn audio_file_round_trip() {
        let dir = temp("audio");
        let p = dir.join("a.f32");
        write_audio(&p, &[0.0, 0.5, -1.0]).unwrap();
        assert_eq!(read_audio(&p).unwrap(), vec![0.0, 0.5, -1.0]);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn noise_tags() {
        assert!(is_noise_tag("[Music]"));
        assert!(is_noise_tag(" (applaudissements) "));
        assert!(is_noise_tag("..."));
        assert!(!is_noise_tag("Bonjour à tous."));
    }

    #[test]
    fn paths() {
        let p = model_path(Path::new("/data"));
        assert!(p.ends_with("speech/ggml-small-q5_1.bin"));
        assert_eq!(MAX_CUE_CHARS, 84);
        assert!(LANGUAGES.contains(&"fr") && LANGUAGES[0] == "auto");
    }
}
