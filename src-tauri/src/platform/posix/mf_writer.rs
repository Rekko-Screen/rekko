//! Writes recordings on Linux and macOS through FFmpeg (`ffmpeg`), with the
//! same API as the Windows writer built on Media Foundation, so the editing
//! (`post`) and everything above it are the same on every system.
//!
//! * Frames are NV12 in memory, fed to FFmpeg's standard input at a constant
//!   frame rate: a frame is held until the next one arrives, then repeated
//!   for as long as it was on screen.
//! * While recording, sound (48 kHz stereo 16-bit) goes through a named
//!   pipe, so FFmpeg encodes both at once; both arrive in real time. The
//!   editing writes faster than real time, video and sound in turns, which
//!   two pipes can't take (FFmpeg would wait for the one Rekko isn't writing
//!   to), so there the sound goes to a file and is added in `finish`.
//! * FFmpeg writes a Matroska file next to the target while recording (it
//!   stays playable when Rekko stops suddenly), and `finish` copies it into the
//!   chosen container without encoding again.
//!
//! Encoders: x264 on Linux, VideoToolbox (the Mac's own) on macOS, AAC for sound.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;

use crate::formats::{AudioCodec, Container, Encoding, VideoCodec};
use crate::nv12::Matrix;
use crate::platform::posix::ffmpeg;

pub const HNS_PER_SEC: i64 = 10_000_000;
pub const AUDIO_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;

/// FFmpeg is there.
pub fn mf_startup() -> Result<(), String> {
    ffmpeg::path().map(|_| ())
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

/// One NV12 frame in memory (cheap to clone: the pixels are shared).
#[derive(Clone)]
pub struct VideoFrame {
    data: Arc<Vec<u8>>,
}

impl VideoFrame {
    /// A frame made of these NV12 bytes.
    pub fn from_vec(data: Vec<u8>) -> VideoFrame {
        VideoFrame { data: Arc::new(data) }
    }

    /// A copy of this `w × h` frame changed by `edit` (the live drawing, on Windows).
    #[allow(dead_code)]
    pub fn edited(&self, w: u32, h: u32, edit: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
        let len = (w * h * 3 / 2) as usize;
        if self.data.len() < len {
            return Err("frame has the wrong size".into());
        }
        let mut copy = self.data[..len].to_vec();
        edit(&mut copy);
        Ok(VideoFrame::from_vec(copy))
    }

    /// A new `w × h` frame whose bytes `fill` writes.
    pub fn filled(w: u32, h: u32, fill: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
        let mut data = vec![0u8; (w * h * 3 / 2) as usize];
        fill(&mut data);
        Ok(VideoFrame::from_vec(data))
    }

    /// Lets `f` read the frame's bytes (`len` of them at least).
    pub fn read<R>(&self, len: usize, f: impl FnOnce(&[u8]) -> R) -> Result<R, String> {
        if self.data.len() < len {
            return Err("frame has the wrong size".into());
        }
        Ok(f(&self.data))
    }

    fn bytes(&self) -> &[u8] {
        &self.data
    }
}

/// A test-pattern frame (used by the encoder self-test).
pub fn pattern_frame(w: u32, h: u32, i: u32) -> Result<VideoFrame, String> {
    VideoFrame::filled(w, h, |d| {
        let (yp, uvp) = d.split_at_mut((w * h) as usize);
        for (n, v) in yp.iter_mut().enumerate() {
            *v = (16 + ((n as u32 % w + i * 4) % 220)) as u8;
        }
        for (n, v) in uvp.iter_mut().enumerate() {
            *v = if n % 2 == 0 { 90 } else { (128 + i % 64) as u8 };
        }
    })
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct WriterConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    /// Sound bitrate in kbps (192 when 0).
    pub audio_kbps: u32,
    pub audio: bool,
    /// False for audio-only recordings (no video stream at all).
    pub video: bool,
    /// The graphics card's encoder (always so on macOS, never on Linux).
    pub hardware: bool,
    /// Container and codecs (MP4 with H.264 and AAC by default).
    pub encoding: Encoding,
    /// Encoder settings made for screens (High profile, more bits for busy moments).
    pub tuned: bool,
}

/// Snapshot of the video stream's progress inside the encoder.
#[derive(Clone, Copy, Debug, Default)]
pub struct VideoStats {
    pub received: u64,
    pub encoded: u64,
}

impl VideoStats {
    pub fn backlog(&self) -> u64 {
        self.received.saturating_sub(self.encoded)
    }
}

/// Encoder arguments for the video. `live`: while recording (fast settings).
fn video_args(cfg: &WriterConfig, live: bool) -> Result<Vec<String>, String> {
    let codec = cfg.encoding.video.unwrap_or(VideoCodec::H264);
    let b = cfg.bitrate.max(300_000);
    let mut a: Vec<String> = Vec::new();
    let mut push = |s: &[&str]| a.extend(s.iter().map(|x| x.to_string()));
    match codec {
        VideoCodec::H264 if cfg!(target_os = "macos") => {
            push(&["-c:v", "h264_videotoolbox", "-allow_sw", "1", "-pix_fmt", "nv12"]);
            push(&["-profile:v", if cfg.tuned { "high" } else { "main" }]);
            if live {
                push(&["-realtime", "1"]);
            }
        }
        VideoCodec::H264 => {
            push(&["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
            push(&["-preset", if live { "veryfast" } else { "faster" }]);
            push(&["-profile:v", if cfg.tuned { "high" } else { "main" }]);
        }
        VideoCodec::Hevc if cfg!(target_os = "macos") => {
            push(&["-c:v", "hevc_videotoolbox", "-allow_sw", "1", "-pix_fmt", "nv12", "-tag:v", "hvc1"]);
            if live {
                push(&["-realtime", "1"]);
            }
        }
        VideoCodec::Hevc if ffmpeg::has_encoder("libx265") => {
            push(&["-c:v", "libx265", "-pix_fmt", "yuv420p", "-preset", if live { "ultrafast" } else { "fast" }, "-tag:v", "hvc1"]);
            push(&["-x265-params", "log-level=error"]);
        }
        VideoCodec::Hevc => return Err("HEVC isn't available on this system".into()),
        VideoCodec::Wmv9 => push(&["-c:v", "wmv2", "-pix_fmt", "yuv420p"]),
    }
    let max = if cfg.tuned { b as u64 * 2 } else { b as u64 * 3 / 2 };
    a.extend(["-b:v".into(), b.to_string(), "-maxrate".into(), max.to_string(), "-bufsize".into(), (max * 2).to_string()]);
    a.extend(["-g".into(), (cfg.fps.max(1) * 2).to_string()]);
    let (space, trc) = match Matrix::for_height(cfg.height) {
        Matrix::Bt709 => ("bt709", "bt709"),
        Matrix::Bt601 => ("smpte170m", "smpte170m"),
    };
    a.extend(
        ["-colorspace", space, "-color_primaries", space, "-color_trc", trc, "-color_range", "tv"]
            .iter()
            .map(|s| s.to_string()),
    );
    Ok(a)
}

/// Encoder arguments for the sound.
fn audio_args(cfg: &WriterConfig) -> Result<Vec<String>, String> {
    let k = format!("{}k", if cfg.audio_kbps == 0 { 192 } else { cfg.audio_kbps.clamp(64, 320) });
    let k = k.as_str();
    let a: &[&str] = match cfg.encoding.audio {
        AudioCodec::Aac if cfg!(target_os = "macos") && ffmpeg::has_encoder("aac_at") => &["-c:a", "aac_at", "-b:a", k],
        AudioCodec::Aac => &["-c:a", "aac", "-b:a", k],
        AudioCodec::Mp3 if ffmpeg::has_encoder("libmp3lame") => &["-c:a", "libmp3lame", "-b:a", k],
        AudioCodec::Mp3 => return Err("MP3 isn't available on this system".into()),
        AudioCodec::Pcm => &["-c:a", "pcm_s16le"],
        AudioCodec::Flac => &["-c:a", "flac"],
        AudioCodec::Wma => &["-c:a", "wmav2", "-b:a", k],
    };
    Ok(a.iter().map(|s| s.to_string()).collect())
}

/// The muxer of the finished file.
fn final_format(encoding: &Encoding) -> &'static [&'static str] {
    match encoding.container {
        Container::Mp4 if encoding.video.is_none() => &["-f", "ipod", "-movflags", "+faststart"],
        Container::Mp4 => &["-f", "mp4", "-movflags", "+faststart"],
        Container::Asf => &["-f", "asf"],
        Container::Mp3 => &["-f", "mp3"],
        Container::Wave => &["-f", "wav"],
        Container::Flac => &["-f", "flac"],
    }
}

/// The file FFmpeg writes while recording, next to `path`.
pub fn part_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part.mkv");
    path.with_file_name(name)
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// What the threads that feed FFmpeg share.
#[derive(Default)]
struct Counters {
    received: AtomicU64,
    encoded: AtomicU64,
}

pub struct Mp4Writer {
    path: PathBuf,
    part: PathBuf,
    cfg: WriterConfig,
    child: Option<Child>,
    video_tx: Option<VideoTx>,
    audio_tx: Option<mpsc::Sender<Vec<u8>>>,
    feeders: Vec<JoinHandle<Result<(), String>>>,
    stderr: Option<JoinHandle<String>>,
    fifo: Option<PathBuf>,
    /// The editing's sound, added to the video in `finish`.
    sound_file: Option<PathBuf>,
    counters: Arc<Counters>,
    /// The frame on screen now and its index (written once the next one comes).
    pending: Option<(VideoFrame, i64)>,
    /// Frames handed to FFmpeg so far (the next frame's index).
    next_index: i64,
    audio_bytes: u64,
    pub frames_written: u64,
    /// Always false: `finish` leaves a regular file.
    pub fragmented: bool,
}

enum VideoTx {
    /// While recording: never blocks the capture.
    Live(mpsc::Sender<VideoFrame>),
    /// Editing: waits for the encoder, so memory stays small.
    Paced(mpsc::SyncSender<VideoFrame>),
}

impl VideoTx {
    fn send(&self, f: VideoFrame) -> Result<(), String> {
        let r = match self {
            VideoTx::Live(tx) => tx.send(f).map_err(|_| ()),
            VideoTx::Paced(tx) => tx.send(f).map_err(|_| ()),
        };
        r.map_err(|_| "the encoder stopped".to_string())
    }
}

/// A named pipe for the sound, in a temporary folder of its own.
fn make_fifo() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join(format!("rekko-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    static N: AtomicU64 = AtomicU64::new(0);
    let path = dir.join(format!("sound-{}.pcm", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&path);
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: a valid NUL-terminated path.
    if unsafe { libc_mkfifo(c.as_ptr(), 0o600) } != 0 {
        return Err(format!("couldn't make a pipe for the sound: {}", std::io::Error::last_os_error()));
    }
    Ok(path)
}

extern "C" {
    #[link_name = "mkfifo"]
    fn libc_mkfifo(path: *const std::os::raw::c_char, mode: u32) -> i32;
}

impl Mp4Writer {
    /// A writer for a recording (fast encoder settings).
    pub fn create(path: &Path, cfg: &WriterConfig) -> Result<Self, String> {
        Self::open(path, cfg, true)
    }

    /// A writer for a file made in one go (the editing): better compression.
    pub fn create_regular(path: &Path, cfg: &WriterConfig) -> Result<Self, String> {
        Self::open(path, cfg, false)
    }

    fn open(path: &Path, cfg: &WriterConfig, live: bool) -> Result<Self, String> {
        if cfg.video && (cfg.width < 2 || cfg.height < 2) {
            return Err("no frame size".into());
        }
        let part = part_path(path);
        let _ = std::fs::remove_file(&part);
        let mut cmd = ffmpeg::command()?;
        let rate = AUDIO_RATE.to_string();
        let channels = AUDIO_CHANNELS.to_string();
        // Raw inputs need no probing. Without these, FFmpeg 7 first reads
        // about 5 seconds of the sound (it arrives live) before it takes any
        // video, and the frames waiting meanwhile were dropped.
        const NO_PROBE: [&str; 4] = ["-probesize", "32", "-analyzeduration", "0"];
        let audio_in = |cmd: &mut std::process::Command, input: &std::ffi::OsStr| {
            cmd.args(NO_PROBE);
            cmd.args(["-thread_queue_size", "1024", "-f", "s16le", "-ar", &rate, "-ac", &channels, "-i"]).arg(input);
        };
        let mut fifo = None;
        // The editing: video now, sound in a file added at the end.
        let sound_file = (cfg.video && cfg.audio && !live).then(|| sound_path(path));
        let live_sound = cfg.audio && sound_file.is_none();
        if cfg.video {
            cmd.args(NO_PROBE);
            cmd.args(["-thread_queue_size", "64", "-f", "rawvideo", "-pix_fmt", "nv12"]);
            cmd.args(["-s", &format!("{}x{}", cfg.width, cfg.height), "-framerate", &cfg.fps.max(1).to_string()]);
            cmd.args(["-i", "pipe:0"]);
            if live_sound {
                let f = make_fifo()?;
                audio_in(&mut cmd, f.as_os_str());
                fifo = Some(f);
            }
            cmd.args(["-map", "0:v"]);
            if live_sound {
                cmd.args(["-map", "1:a"]);
            }
            cmd.args(video_args(cfg, live)?);
        } else {
            audio_in(&mut cmd, std::ffi::OsStr::new("pipe:0"));
            cmd.args(["-map", "0:a"]);
        }
        if live_sound || !cfg.video {
            cmd.args(audio_args(cfg)?);
        }
        cmd.args(["-f", "matroska"]).arg(&part);
        cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("Couldn't start the encoder: {e}"))?;
        let stdin = child.stdin.take().ok_or("no encoder input")?;
        let stderr = child.stderr.take().map(|mut e| {
            std::thread::spawn(move || {
                let mut text = String::new();
                let _ = std::io::Read::read_to_string(&mut e, &mut text);
                text
            })
        });
        let counters = Arc::new(Counters::default());
        let mut feeders = Vec::new();
        let mut video_tx = None;
        let mut audio_tx = None;
        if cfg.video {
            let (tx, rx) = if live {
                let (tx, rx) = mpsc::channel::<VideoFrame>();
                (VideoTx::Live(tx), rx)
            } else {
                let (tx, rx) = mpsc::sync_channel::<VideoFrame>(4);
                (VideoTx::Paced(tx), rx)
            };
            video_tx = Some(tx);
            let c = counters.clone();
            let len = (cfg.width * cfg.height * 3 / 2) as usize;
            feeders.push(std::thread::spawn(move || {
                let mut out = std::io::BufWriter::with_capacity(len, stdin);
                for f in rx {
                    out.write_all(&f.bytes()[..len]).map_err(|e| format!("the encoder stopped: {e}"))?;
                    c.encoded.fetch_add(1, Ordering::Relaxed);
                }
                out.flush().map_err(|e| e.to_string())
            }));
            if let Some(f) = sound_file.clone() {
                let (tx, rx) = mpsc::channel::<Vec<u8>>();
                audio_tx = Some(tx);
                feeders.push(std::thread::spawn(move || {
                    let file = std::fs::File::create(&f).map_err(|e| format!("couldn't keep the sound: {e}"))?;
                    let mut out = std::io::BufWriter::new(file);
                    for pcm in rx {
                        out.write_all(&pcm).map_err(|e| format!("couldn't keep the sound: {e}"))?;
                    }
                    out.flush().map_err(|e| e.to_string())
                }));
            }
            if let Some(f) = fifo.clone() {
                let (tx, rx) = mpsc::channel::<Vec<u8>>();
                audio_tx = Some(tx);
                feeders.push(std::thread::spawn(move || {
                    // Opening waits until FFmpeg opens the other end.
                    let pipe = std::fs::OpenOptions::new().write(true).open(&f).map_err(|e| e.to_string())?;
                    let mut out = std::io::BufWriter::new(pipe);
                    for pcm in rx {
                        out.write_all(&pcm).map_err(|e| format!("the encoder stopped: {e}"))?;
                    }
                    out.flush().map_err(|e| e.to_string())
                }));
            }
        } else {
            let (tx, rx) = mpsc::channel::<Vec<u8>>();
            audio_tx = Some(tx);
            feeders.push(std::thread::spawn(move || {
                let mut out = std::io::BufWriter::new(stdin);
                for pcm in rx {
                    out.write_all(&pcm).map_err(|e| format!("the encoder stopped: {e}"))?;
                }
                out.flush().map_err(|e| e.to_string())
            }));
        }
        Ok(Mp4Writer {
            path: path.to_path_buf(),
            part,
            cfg: *cfg,
            child: Some(child),
            video_tx,
            audio_tx,
            feeders,
            stderr,
            fifo,
            sound_file,
            counters,
            pending: None,
            next_index: 0,
            audio_bytes: 0,
            frames_written: 0,
            fragmented: false,
        })
    }

    fn index_at(&self, time: i64) -> i64 {
        ((time.max(0) as i128 * self.cfg.fps.max(1) as i128 + HNS_PER_SEC as i128 / 2) / HNS_PER_SEC as i128) as i64
    }

    /// Hands FFmpeg the frame on screen until index `until` (not included).
    fn flush_pending(&mut self, until: i64) -> Result<(), String> {
        let Some((frame, _)) = self.pending.as_ref() else { return Ok(()) };
        let frame = frame.clone();
        let tx = self.video_tx.as_ref().ok_or("the encoder is closed")?;
        // At least once, so a frame is never lost.
        let mut n = 0;
        while self.next_index < until || n == 0 {
            tx.send(frame.clone())?;
            self.counters.received.fetch_add(1, Ordering::Relaxed);
            self.next_index += 1;
            self.frames_written += 1;
            n += 1;
        }
        Ok(())
    }

    /// A frame shown from `time` (100 ns units from the start of the file).
    pub fn write_video(&mut self, frame: &VideoFrame, time: i64) -> Result<(), String> {
        if !self.cfg.video {
            return Ok(());
        }
        let index = self.index_at(time);
        match self.pending.as_ref().map(|p| p.1) {
            // Same frame slot: the newer picture wins.
            Some(prev) if index <= prev => {
                self.pending = Some((frame.clone(), prev));
                return Ok(());
            }
            Some(_) => self.flush_pending(index)?,
            // The first frame of a file shows from its start.
            None => {}
        }
        self.pending = Some((frame.clone(), index.max(self.next_index)));
        Ok(())
    }

    /// Stereo 16-bit PCM at 48 kHz, in order.
    pub fn write_audio(&mut self, pcm: &[u8]) -> Result<(), String> {
        if pcm.is_empty() {
            return Ok(());
        }
        let Some(tx) = self.audio_tx.as_ref() else { return Ok(()) };
        self.audio_bytes += pcm.len() as u64;
        tx.send(pcm.to_vec()).map_err(|_| "the encoder stopped".to_string())
    }

    pub fn has_data(&self) -> bool {
        self.frames_written > 0 || self.pending.is_some() || self.audio_bytes > 0
    }

    pub fn video_stats(&self) -> Option<VideoStats> {
        self.cfg.video.then(|| VideoStats {
            received: self.counters.received.load(Ordering::Relaxed),
            encoded: self.counters.encoded.load(Ordering::Relaxed),
        })
    }

    /// Writes what is left and makes the finished file. `end_time`: when the
    /// last frame stops showing.
    pub fn finish(mut self, end_time: Option<i64>) -> Result<(), String> {
        if self.pending.is_some() {
            let until = end_time.map(|t| self.index_at(t)).unwrap_or(0);
            self.flush_pending(until)?;
            self.pending = None;
        }
        let r = self.close();
        // Nothing written: no file.
        if !self.has_data() && self.next_index == 0 {
            let _ = std::fs::remove_file(&self.part);
            return r;
        }
        if let Err(e) = r {
            if let Some(f) = &self.sound_file {
                let _ = std::fs::remove_file(f);
            }
            return Err(e);
        }
        let done = match self.sound_file.take() {
            Some(sound) => {
                let r = add_sound(&self.part, &sound, &self.path, &self.cfg);
                let _ = std::fs::remove_file(&sound);
                r
            }
            None => remux(&self.part, &self.path, &self.cfg.encoding),
        };
        let _ = std::fs::remove_file(&self.part);
        done
    }

    /// Ends FFmpeg's input and waits for it.
    fn close(&mut self) -> Result<(), String> {
        self.video_tx = None;
        self.audio_tx = None;
        let mut first_err = None;
        for f in self.feeders.drain(..) {
            if let Ok(Err(e)) = f.join() {
                first_err.get_or_insert(e);
            }
        }
        let status = self.child.take().map(|mut c| c.wait());
        let text = self.stderr.take().and_then(|t| t.join().ok()).unwrap_or_default();
        if let Some(f) = self.fifo.take() {
            let _ = std::fs::remove_file(f);
        }
        match status {
            Some(Ok(s)) if s.success() => Ok(()),
            Some(Ok(_)) => Err(format!("the encoder failed: {}", ffmpeg::tail(&text))),
            Some(Err(e)) => Err(e.to_string()),
            None => first_err.map_or(Ok(()), Err),
        }
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        if self.child.is_some() {
            self.pending = None;
            let _ = self.close();
        }
    }
}

/// Where the editing keeps its sound until `finish`.
fn sound_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part.pcm");
    path.with_file_name(name)
}

/// Makes `dst` from the video of `video` (copied) and the raw sound in
/// `sound` (encoded now).
fn add_sound(video: &Path, sound: &Path, dst: &Path, cfg: &WriterConfig) -> Result<(), String> {
    let mut tmp_name = dst.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".mux");
    let tmp = dst.with_file_name(tmp_name);
    let (rate, ch) = (AUDIO_RATE.to_string(), AUDIO_CHANNELS.to_string());
    let mut args: Vec<OsString> = vec!["-i".into(), video.into()];
    for a in ["-f", "s16le", "-ar", &rate, "-ac", &ch, "-i"] {
        args.push(a.into());
    }
    args.push(sound.into());
    for a in ["-map", "0:v", "-map", "1:a", "-c:v", "copy"] {
        args.push(a.into());
    }
    args.extend(audio_args(cfg)?.into_iter().map(OsString::from));
    args.extend(final_format(&cfg.encoding).iter().map(OsString::from));
    args.push(tmp.clone().into());
    let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    let r = ffmpeg::run(&refs).and_then(|()| std::fs::rename(&tmp, dst).map_err(|e| e.to_string()));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Copies the streams of `src` into `dst` in the format of `encoding`,
/// without encoding again (through a temporary file, so `dst` is whole or untouched).
pub fn remux(src: &Path, dst: &Path, encoding: &Encoding) -> Result<(), String> {
    let mut tmp_name = dst.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".remux");
    let tmp = dst.with_file_name(tmp_name);
    let mut args: Vec<OsString> = vec!["-i".into(), src.into(), "-map".into(), "0".into(), "-c".into(), "copy".into()];
    args.extend(final_format(encoding).iter().map(OsString::from));
    args.push(tmp.clone().into());
    let refs: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_os_str()).collect();
    let r = ffmpeg::run(&refs).and_then(|()| std::fs::rename(&tmp, dst).map_err(|e| e.to_string()));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// The length of a recording, in ms. MP4 and M4A are read directly (fast,
/// for the recordings list); other files ask FFmpeg.
pub fn duration_ms(path: &Path) -> Option<u64> {
    if let Some(ms) = mp4_duration_ms(path) {
        return Some(ms);
    }
    let text = ffmpeg::describe(path).ok()?;
    parse_duration(&text)
}

/// "Duration: 00:01:02.50" in FFmpeg's description of a file.
pub fn parse_duration(text: &str) -> Option<u64> {
    let at = text.find("Duration: ")? + 10;
    let d = text[at..].split(',').next()?.trim();
    let mut parts = d.split(':');
    let (h, m, s) = (parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?, parts.next()?.parse::<f64>().ok()?);
    Some(((h * 3600.0 + m * 60.0 + s) * 1000.0).round() as u64)
}

/// The duration in the `mvhd` box of an MP4 file.
fn mp4_duration_ms(path: &Path) -> Option<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut pos = 0u64;
    // Top-level boxes, then inside `moov`.
    let mut end = len;
    let mut in_moov = false;
    while pos + 8 <= end {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut head = [0u8; 8];
        f.read_exact(&mut head).ok()?;
        let mut size = u32::from_be_bytes(head[..4].try_into().ok()?) as u64;
        let kind = &head[4..8];
        let mut header = 8;
        if size == 1 {
            let mut big = [0u8; 8];
            f.read_exact(&mut big).ok()?;
            size = u64::from_be_bytes(big);
            header = 16;
        } else if size == 0 {
            size = end - pos;
        }
        if size < header {
            return None;
        }
        match (in_moov, kind) {
            (false, b"moov") => {
                in_moov = true;
                end = pos + size;
                pos += header;
                continue;
            }
            (true, b"mvhd") => {
                let mut v = [0u8; 4];
                f.read_exact(&mut v).ok()?;
                let (scale, dur) = if v[0] == 1 {
                    let mut b = [0u8; 28];
                    f.read_exact(&mut b).ok()?;
                    (u32::from_be_bytes(b[16..20].try_into().ok()?) as u64, u64::from_be_bytes(b[20..28].try_into().ok()?))
                } else {
                    let mut b = [0u8; 16];
                    f.read_exact(&mut b).ok()?;
                    (u32::from_be_bytes(b[8..12].try_into().ok()?) as u64, u32::from_be_bytes(b[12..16].try_into().ok()?) as u64)
                };
                return (scale > 0 && dur > 0).then(|| dur * 1000 / scale);
            }
            _ => {}
        }
        pos += size;
    }
    None
}

/// What a recording cut short holds, copied into a regular file.
pub fn salvage_to_mp4(src: &Path, dst: &Path) -> Result<(), String> {
    let ext = dst.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    remux(src, dst, &encoding_for_ext(&ext))
}

/// The format a file of this extension is saved in.
pub fn encoding_for_ext(ext: &str) -> Encoding {
    use crate::formats::{AudioFormat, VideoFormat};
    AudioFormat::ALL
        .iter()
        .map(|f| f.encoding())
        .find(|e| e.ext == ext)
        .unwrap_or_else(|| if ext == "wmv" { VideoFormat::Wmv.encoding() } else { VideoFormat::Mp4.encoding() })
}

/// Writes a short test video (the encoder self-test).
pub fn self_test(width: u32, height: u32, frames: u32, hardware: bool, path: &Path) -> Result<(), String> {
    let cfg = WriterConfig {
        width,
        height,
        fps: 30,
        bitrate: crate::framing::bitrate(width, height, 30),
        audio_kbps: 192,
        audio: true,
        video: true,
        hardware,
        encoding: Encoding::for_recording(true, Default::default(), Default::default()),
        tuned: false,
    };
    let mut w = Mp4Writer::create(path, &cfg)?;
    for i in 0..frames {
        w.write_video(&pattern_frame(width, height, i)?, i as i64 * HNS_PER_SEC / 30)?;
        w.write_audio(&vec![0u8; (AUDIO_RATE / 30 * AUDIO_CHANNELS * 2) as usize])?;
    }
    w.finish(Some(frames as i64 * HNS_PER_SEC / 30))
}

/// Writes a tiny file in `encoding` (which formats work here).
pub fn format_test(encoding: Encoding, path: &Path) -> Result<(), String> {
    let video = encoding.video.is_some();
    let cfg = WriterConfig {
        width: if video { 160 } else { 0 },
        height: if video { 90 } else { 0 },
        fps: 10,
        bitrate: 300_000,
        audio_kbps: 128,
        audio: true,
        video,
        hardware: cfg!(target_os = "macos"),
        encoding,
        tuned: false,
    };
    let mut w = Mp4Writer::create(path, &cfg)?;
    for i in 0..5 {
        if video {
            w.write_video(&pattern_frame(160, 90, i)?, i as i64 * HNS_PER_SEC / 10)?;
        }
        w.write_audio(&vec![0u8; (AUDIO_RATE / 10 * AUDIO_CHANNELS * 2) as usize])?;
    }
    w.finish(Some(5 * HNS_PER_SEC / 10))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_duration_in_ffmpeg_text() {
        let t = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:01:02.50, start: 0.000000, bitrate: 1 kb/s";
        assert_eq!(parse_duration(t), Some(62_500));
        assert_eq!(parse_duration("nothing"), None);
    }
}
