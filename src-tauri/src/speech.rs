//! Automatic subtitles: the speech model, its download, and turning the
//! voice of a recording into timed text.
//!
//! The model (whisper "base", about 142 MB) is downloaded the first time the
//! subtitles are switched on, checked against its SHA-1 and kept in the app
//! data folder. Speech recognition runs in a separate copy of Rekko started
//! with `--transcribe`, so a crash there (or a processor too old for it)
//! never takes the app or the recording down with it.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

pub const MODEL_FILE: &str = "ggml-base.bin";
pub const MODEL_URL: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.bin";
pub const MODEL_SHA1: &str = "465707469ff3a37a2b9b8d8f89f2f99de7299dac";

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
    verified(model, MODEL_SHA1)
}

fn verified(model: &Path, sha1: &str) -> bool {
    let Ok(meta) = std::fs::metadata(model) else { return false };
    let Ok(mark) = std::fs::read_to_string(verified_marker(model)) else { return false };
    mark.trim() == format!("{sha1} {}", meta.len())
}

/// SHA-1 of a file, as hex.
#[cfg_attr(not(test), allow(dead_code))]
pub fn sha1_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = sha1_smol::Sha1::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.digest().to_string())
}

/// Copies `body` into `model` (through a `.part` file), checking its SHA-1
/// against `sha1`. `progress(done, total)` is called as bytes arrive
/// (`total` 0 when unknown). Stops when `cancel` is set.
pub fn save_model(
    mut body: impl Read,
    total: u64,
    model: &Path,
    sha1: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let dir = model.parent().ok_or("No folder for the speech model.")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let part = model.with_extension("part");
    let mut file = std::fs::File::create(&part).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
    let mut hasher = sha1_smol::Sha1::new();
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
        let got = hasher.digest().to_string();
        if got != sha1 {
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
    std::fs::write(verified_marker(model), format!("{sha1} {done}")).map_err(|e| format!("Couldn't save the speech model: {e}"))?;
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
    save_model(resp.into_reader(), total, model, MODEL_SHA1, cancel, progress)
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
}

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

/// Turns 48 kHz stereo 16-bit audio into the model's 16 kHz mono, a chunk
/// at a time (each output sample averages 3 input frames).
#[derive(Default)]
pub struct Downmix {
    acc: f32,
    n: u32,
    half: Option<i16>,
    pub out: Vec<f32>,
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
        self.acc += (l as f32 + r as f32) / 65536.0;
        self.n += 1;
        if self.n == 3 {
            self.out.push(self.acc / 3.0);
            self.acc = 0.0;
            self.n = 0;
        }
    }

    /// Adds `ms` of silence (the intro, for example).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn silence(&mut self, ms: u64) {
        self.out.extend(std::iter::repeat_n(0.0, (ms * RATE as u64 / 1000) as usize));
    }
}

/// Runs speech recognition in a separate copy of `exe`. `progress` gets 0 to
/// 100.
pub fn transcribe(
    exe: &Path,
    audio: &Path,
    model: &Path,
    language: &str,
    mut progress: impl FnMut(u32),
) -> Result<Vec<Said>, String> {
    if !cpu_supported() {
        return Err("This processor is too old for automatic subtitles (it needs AVX2).".into());
    }
    let out = audio.with_extension("json");
    let _ = std::fs::remove_file(&out);
    let mut cmd = Command::new(exe);
    cmd.arg("--transcribe").arg(audio).arg(model).arg(&out).arg(language);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        cmd.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = cmd.spawn().map_err(|e| format!("Couldn't start speech recognition: {e}"))?;
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(p) = line.strip_prefix("progress ").and_then(|v| v.trim().parse::<u32>().ok()) {
                progress(p.min(100));
            }
        }
    }
    let status = child.wait().map_err(|e| format!("Speech recognition failed: {e}"))?;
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

/// `rekko --transcribe <audio> <model> <out.json> <language>`: the separate
/// process. Returns the exit code.
#[cfg(all(windows, feature = "subtitles"))]
pub fn run_child(args: &[String]) -> i32 {
    let [audio, model, out, language] = args else { return 2 };
    let samples = match read_audio(Path::new(audio)) {
        Ok(s) => s,
        Err(_) => return 2,
    };
    match recognise(&samples, Path::new(model), language) {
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
fn recognise(samples: &[f32], model: &Path, language: &str) -> Result<Vec<Said>, i32> {
    use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};
    let ctx = WhisperContext::new_with_params(model, WhisperContextParameters::default()).map_err(|_| 3)?;
    let mut state = ctx.create_state().map_err(|_| 3)?;
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 8);
    params.set_n_threads(threads as i32);
    params.set_language(Some(if LANGUAGES.contains(&language) { language } else { "auto" }));
    params.set_translate(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_special(false);
    params.set_print_timestamps(false);
    params.set_suppress_blank(true);
    params.set_suppress_nst(true);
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
    let mut said = Vec::new();
    for seg in state.as_iter() {
        let text = seg.to_str_lossy().map(|t| t.trim().to_string()).unwrap_or_default();
        if text.is_empty() || seg.no_speech_probability() > 0.8 || is_noise_tag(&text) {
            continue;
        }
        let start = (seg.start_timestamp().max(0) as u64) * 10;
        let end = (seg.end_timestamp().max(0) as u64) * 10;
        said.push(Said { start, end: end.max(start), text });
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
    fn saving_checks_the_sha1() {
        let dir = temp("save");
        let model = dir.join("speech").join(MODEL_FILE);
        let data = b"pretend model".repeat(10_000);
        let sha = sha1_smol::Sha1::from(&data).digest().to_string();
        let cancel = AtomicBool::new(false);
        let mut last = (0, 0);
        save_model(&data[..], data.len() as u64, &model, &sha, &cancel, |d, t| last = (d, t)).unwrap();
        assert_eq!(last, (data.len() as u64, data.len() as u64));
        assert!(verified(&model, &sha) && !model_ready(&model));
        assert_eq!(sha1_file(&model).unwrap(), sha);
        assert!(!model.with_extension("part").exists());

        // Damaged or short downloads are refused and leave nothing behind.
        let other = dir.join("other").join(MODEL_FILE);
        assert!(save_model(&data[..], data.len() as u64, &other, MODEL_SHA1, &cancel, |_, _| {}).is_err());
        assert!(!other.exists() && !other.with_extension("part").exists());
        assert!(save_model(&data[..100], data.len() as u64, &other, &sha, &cancel, |_, _| {}).is_err());
        cancel.store(true, Ordering::SeqCst);
        assert!(save_model(&data[..], 0, &other, &sha, &cancel, |_, _| {}).unwrap_err().contains("cancelled"));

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
        assert!((d.out[31] - 0.5).abs() < 1e-6);
        d.silence(1000);
        assert_eq!(d.out.len(), 32 + 16_000);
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
        assert!(p.ends_with("speech/ggml-base.bin"));
        assert!(LANGUAGES.contains(&"fr") && LANGUAGES[0] == "auto");
    }
}
