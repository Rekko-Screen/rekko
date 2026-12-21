//! Reads a recording back on Linux and macOS (for editing it): video as NV12
//! frames, sound as 48 kHz stereo 16-bit samples, each in order, decoded by
//! FFmpeg. Same API as the Windows reader built on Media Foundation.

use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Stdio};

use crate::platform::posix::ffmpeg;
use crate::mf_writer::{self, AUDIO_CHANNELS, AUDIO_RATE, HNS_PER_SEC};

/// The video of a recording, frame by frame.
pub struct VideoIn {
    child: Child,
    out: ChildStdout,
    /// Size of the frames handed out (the recording's size).
    pub width: usize,
    pub height: usize,
    fps: u32,
    index: i64,
    done: bool,
}

impl VideoIn {
    /// Opens the video of `path`, which is `width × height`.
    pub fn open(path: &Path, width: usize, height: usize) -> Result<Self, String> {
        let fps = probe(path).map(|p| p.fps).unwrap_or(30).max(1);
        let mut child = ffmpeg::command()?
            .arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-an", "-vf"])
            .arg(format!("scale={width}:{height}:flags=area,format=nv12"))
            .args(["-fps_mode", "cfr", "-r", &fps.to_string(), "-f", "rawvideo", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("couldn't open the recording: {e}"))?;
        let out = child.stdout.take().ok_or("couldn't read the recording")?;
        Ok(VideoIn { child, out, width, height, fps, index: 0, done: false })
    }

    /// The next frame into `out` (tight `width × height` NV12) and its time
    /// in 100 ns units; None at the end.
    pub fn next(&mut self, out: &mut Vec<u8>) -> Result<Option<i64>, String> {
        if self.done {
            return Ok(None);
        }
        out.resize(self.width * self.height * 3 / 2, 0);
        match read_full(&mut self.out, out) {
            Ok(true) => {
                let t = self.index * HNS_PER_SEC / self.fps as i64;
                self.index += 1;
                Ok(Some(t))
            }
            Ok(false) => {
                self.done = true;
                let _ = self.child.wait();
                Ok(None)
            }
            Err(e) => Err(format!("couldn't read the recording: {e}")),
        }
    }
}

impl Drop for VideoIn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Fills `buf` whole; false at the end (a piece left over is dropped).
fn read_full(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<bool> {
    let mut got = 0;
    while got < buf.len() {
        match r.read(&mut buf[got..]) {
            Ok(0) => return Ok(false),
            Ok(n) => got += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// The sound of a recording, in pieces.
pub struct AudioIn {
    child: Child,
    out: ChildStdout,
    /// Sample frames handed out so far.
    pos: i64,
    done: bool,
}

/// Sample frames per piece (100 ms).
const PIECE: usize = AUDIO_RATE as usize / 10;

impl AudioIn {
    /// None when the recording has no sound.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        if !probe_any(path).map(|p| p.audio).unwrap_or(false) {
            return Ok(None);
        }
        let mut child = ffmpeg::command()?
            .arg("-i")
            .arg(path)
            .args(["-map", "0:a:0", "-vn", "-af", "aresample=async=1:first_pts=0"])
            .args(["-ar", &AUDIO_RATE.to_string(), "-ac", &AUDIO_CHANNELS.to_string(), "-f", "s16le", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("couldn't open the sound: {e}"))?;
        let out = child.stdout.take().ok_or("couldn't read the sound")?;
        Ok(Some(AudioIn { child, out, pos: 0, done: false }))
    }

    /// The next piece: its time (100 ns) and its samples (stereo, interleaved).
    pub fn next(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
        if self.done {
            return Ok(None);
        }
        let ch = AUDIO_CHANNELS as usize;
        let mut bytes = vec![0u8; PIECE * ch * 2];
        let mut got = 0;
        while got < bytes.len() {
            match self.out.read(&mut bytes[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("couldn't read the sound: {e}")),
            }
        }
        let whole = got / (ch * 2) * ch * 2;
        if whole < bytes.len() {
            self.done = true;
            let _ = self.child.wait();
        }
        if whole == 0 {
            return Ok(None);
        }
        let pcm: Vec<i16> = bytes[..whole].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let t = self.pos * HNS_PER_SEC / AUDIO_RATE as i64;
        self.pos += (pcm.len() / ch) as i64;
        Ok(Some((t, pcm)))
    }
}

impl Drop for AudioIn {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads all the sound of `path` through `each` as stereo pieces with the
/// frame index each starts at.
pub fn for_each_audio(path: &Path, mut each: impl FnMut(u64, &[i16]) -> Result<(), String>) -> Result<bool, String> {
    let Some(mut audio) = AudioIn::open(path)? else { return Ok(false) };
    let mut pos: u64 = 0;
    let ch = AUDIO_CHANNELS as usize;
    while let Some((_, pcm)) = audio.next()? {
        each(pos, &pcm)?;
        pos += (pcm.len() / ch) as u64;
    }
    Ok(true)
}

/// What a video file holds, for one Rekko didn't save details of.
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    pub audio: bool,
    pub duration_ms: u64,
}

/// What a video file holds (an error when it has no video).
pub fn probe(path: &Path) -> Result<Probe, String> {
    let p = probe_any(path)?;
    if p.width == 0 {
        return Err("the file has no video".into());
    }
    Ok(p)
}

fn probe_any(path: &Path) -> Result<Probe, String> {
    let text = ffmpeg::describe(path)?;
    if !text.contains("Stream #") {
        return Err(format!("couldn't open the recording: {}", ffmpeg::tail(&text)));
    }
    Ok(parse_probe(&text, mf_writer::duration_ms(path)))
}

/// Reads FFmpeg's description of a file.
pub fn parse_probe(text: &str, duration_ms: Option<u64>) -> Probe {
    let mut p = Probe { width: 0, height: 0, fps: 30, bitrate: 0, audio: false, duration_ms: duration_ms.unwrap_or(0) };
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with("Stream #") {
            continue;
        }
        if line.contains("Audio:") {
            p.audio = true;
        }
        if line.contains("Video:") && p.width == 0 {
            for part in line.split([',', ' ']) {
                if let Some((w, h)) = part.split_once('x') {
                    if let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.trim_end_matches(']').parse::<u32>()) {
                        if w >= 16 && h >= 16 {
                            p.width = w & !1;
                            p.height = h & !1;
                            break;
                        }
                    }
                }
            }
            let fields: Vec<&str> = line.split(',').map(str::trim).collect();
            for f in &fields {
                if let Some(v) = f.strip_suffix(" fps") {
                    if let Ok(v) = v.parse::<f64>() {
                        p.fps = (v.round() as u32).clamp(1, 240);
                    }
                }
                if let Some(v) = f.strip_suffix(" kb/s") {
                    if let Ok(v) = v.trim().parse::<u32>() {
                        p.bitrate = v * 1000;
                    }
                }
            }
        }
    }
    if p.duration_ms == 0 {
        p.duration_ms = mf_writer::parse_duration(text).unwrap_or(0);
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_ffmpeg_says_about_a_file() {
        let t = "Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'a.mp4':\n  Duration: 00:00:05.03, start: 0.000000, bitrate: 6154 kb/s\n  \
                 Stream #0:0[0x1](und): Video: h264 (High) (avc1 / 0x31637661), yuv420p(tv, bt709, progressive), 1920x1080, 5980 kb/s, 30 fps, 30 tbr, 15360 tbn (default)\n  \
                 Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 48000 Hz, stereo, fltp, 192 kb/s (default)";
        let p = parse_probe(t, None);
        assert_eq!((p.width, p.height, p.fps, p.bitrate, p.audio, p.duration_ms), (1920, 1080, 30, 5_980_000, true, 5030));
    }
}
