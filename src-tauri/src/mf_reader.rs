//! Reads a recording back (for editing it after it was recorded): video as
//! NV12 frames, sound as 48 kHz stereo 16-bit samples, each in order.

use std::path::Path;

use windows::core::{Interface, HSTRING};
use windows::Win32::Media::MediaFoundation::*;

use crate::mf_writer::{self, mf_startup, AUDIO_CHANNELS, AUDIO_RATE};

fn err(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

fn open(path: &Path, video_processing: bool) -> Result<IMFSourceReader, String> {
    mf_startup()?;
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1).map_err(err("attributes"))?;
        let attrs = attrs.ok_or("attributes")?;
        if video_processing {
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(err("attributes"))?;
        }
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)
            .map_err(err("couldn't open the recording"))?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).map_err(err("stream"))?;
        Ok(reader)
    }
}

/// One sample from a stream; None at the end.
fn read(reader: &IMFSourceReader, stream: u32) -> Result<(u32, i64, Option<IMFSample>), String> {
    let (mut flags, mut ts) = (0u32, 0i64);
    let mut sample: Option<IMFSample> = None;
    unsafe {
        reader
            .ReadSample(stream, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))
            .map_err(err("couldn't read the recording"))?;
    }
    if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
        return Err("the recording couldn't be read".into());
    }
    Ok((flags, ts, sample))
}

/// The video of a recording, frame by frame.
pub struct VideoIn {
    reader: IMFSourceReader,
    /// Size of the frames handed out (the recording's size).
    pub width: usize,
    pub height: usize,
    done: bool,
    stride: usize,
    /// Rows of the luma plane in the decoded pictures (the decoder's frame
    /// height, often rounded up: 900 becomes 912, 1080 becomes 1088). The
    /// colour plane starts right after them.
    rows: usize,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

impl VideoIn {
    /// Opens the video of `path`, which is `width × height`.
    pub fn open(path: &Path, width: usize, height: usize) -> Result<Self, String> {
        let reader = open(path, true)?;
        unsafe {
            reader.SetStreamSelection(VIDEO, true).map_err(err("the recording has no video"))?;
            let t = MFCreateMediaType().map_err(err("media type"))?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(err("media type"))?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(err("media type"))?;
            reader.SetCurrentMediaType(VIDEO, None, &t).map_err(err("couldn't decode the video"))?;
        }
        let mut v = VideoIn { reader, width, height, done: false, stride: width, rows: height };
        v.read_type()?;
        Ok(v)
    }

    fn read_type(&mut self) -> Result<(), String> {
        unsafe {
            let t = self.reader.GetCurrentMediaType(VIDEO).map_err(err("media type"))?;
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(err("frame size"))?;
            let (w, h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
            if w < self.width || h < self.height {
                return Err(format!("the video is {w}×{h}, not {}×{}", self.width, self.height));
            }
            self.stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| (s as i32).unsigned_abs() as usize).unwrap_or(w).max(w);
            self.rows = h;
        }
        Ok(())
    }

    /// Goes to `hns` (100 ns units): the next frames start at the key frame
    /// before it.
    pub fn seek(&mut self, hns: i64) -> Result<(), String> {
        use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
        let mut v = PROPVARIANT::default();
        unsafe {
            (*v.Anonymous.Anonymous).vt = windows::Win32::System::Variant::VT_I8;
            (*v.Anonymous.Anonymous).Anonymous.hVal = hns.max(0);
            self.reader.SetCurrentPosition(&windows::core::GUID::zeroed(), &v).map_err(err("couldn't go to that moment"))?;
        }
        self.done = false;
        Ok(())
    }

    /// The next frame into `out` (tight `width × height` NV12) and its time
    /// in 100 ns units; None at the end.
    pub fn next(&mut self, out: &mut Vec<u8>) -> Result<Option<i64>, String> {
        while !self.done {
            let (flags, ts, sample) = read(&self.reader, VIDEO)?;
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.read_type()?;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                self.done = true;
            }
            let Some(sample) = sample else { continue };
            self.copy(&sample, out)?;
            return Ok(Some(ts));
        }
        Ok(None)
    }

    fn copy(&self, sample: &IMFSample, out: &mut Vec<u8>) -> Result<(), String> {
        let (w, h) = (self.width, self.height);
        out.resize(w * h * 3 / 2, 0);
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().map_err(err("frame"))?;
            // A 2D buffer knows its real row pitch. Lock2DSize also gives the
            // buffer's real length: GetContiguousLength is the tight size,
            // which is shorter than pitch × rows when the width isn't a
            // multiple of 16 (a Short, an area recording).
            if let Ok(b2) = buffer.cast::<IMF2DBuffer2>() {
                let (mut line0, mut pitch, mut start, mut size) = (std::ptr::null_mut(), 0i32, std::ptr::null_mut(), 0u32);
                if b2.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut line0, &mut pitch, &mut start, &mut size).is_ok() {
                    let before = (line0 as usize).wrapping_sub(start as usize);
                    let r = if pitch > 0 && before <= size as usize {
                        copy_nv12(line0, pitch as usize, size as usize - before, w, h, self.rows, out)
                    } else {
                        Err("upside-down frame".into())
                    };
                    let _ = b2.Unlock2D();
                    return r;
                }
            }
            if let Ok(b2) = buffer.cast::<IMF2DBuffer>() {
                let (mut ptr, mut pitch) = (std::ptr::null_mut(), 0i32);
                if b2.Lock2D(&mut ptr, &mut pitch).is_ok() {
                    let len = b2.GetContiguousLength().unwrap_or(0) as usize;
                    let r = if pitch > 0 { copy_nv12(ptr, pitch as usize, len, w, h, self.rows, out) } else { Err("upside-down frame".into()) };
                    let _ = b2.Unlock2D();
                    return r;
                }
            }
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(err("frame"))?;
            let r = copy_nv12(ptr, self.stride, len as usize, w, h, self.rows, out);
            let _ = buffer.Unlock();
            r
        }
    }
}

/// Copies the top-left `w × h` of an NV12 picture with rows of `pitch`
/// bytes. `rows` is the decoder's frame height: the colour plane starts
/// `rows` rows down. A buffer can be longer than its picture (rounded up
/// for the graphics card or the memory pages), so its length doesn't say
/// where the colour plane is; it is only used when `rows` doesn't fit.
unsafe fn copy_nv12(src: *const u8, pitch: usize, len: usize, w: usize, h: usize, rows: usize, out: &mut [u8]) -> Result<(), String> {
    if pitch < w || len < pitch * h * 3 / 2 {
        return Err("frame has the wrong size".into());
    }
    let fits = |r: usize| r >= h && r * pitch + (h / 2 - 1) * pitch + w <= len;
    let rows = if fits(rows) {
        rows
    } else {
        // Rows the luma plane really has, from the length.
        (len * 2 / 3 / pitch).max(h)
    };
    let src = unsafe { std::slice::from_raw_parts(src, len) };
    let (yo, uvo) = out.split_at_mut(w * h);
    for r in 0..h {
        yo[r * w..(r + 1) * w].copy_from_slice(&src[r * pitch..r * pitch + w]);
    }
    let uv = rows * pitch;
    if uv + (h / 2 - 1) * pitch + w > len {
        return Err("frame has the wrong size".into());
    }
    for r in 0..h / 2 {
        uvo[r * w..(r + 1) * w].copy_from_slice(&src[uv + r * pitch..uv + r * pitch + w]);
    }
    Ok(())
}

/// The sound of a recording, in pieces.
pub struct AudioIn {
    reader: IMFSourceReader,
    done: bool,
}

impl AudioIn {
    /// None when the recording has no sound.
    pub fn open(path: &Path) -> Result<Option<Self>, String> {
        let reader = open(path, false)?;
        unsafe {
            if reader.SetStreamSelection(AUDIO, true).is_err() {
                return Ok(None);
            }
            let t = mf_writer::pcm_type().map_err(err("media type"))?;
            reader.SetCurrentMediaType(AUDIO, None, &t).map_err(err("couldn't decode the sound"))?;
        }
        Ok(Some(AudioIn { reader, done: false }))
    }

    /// The next piece: its time (100 ns) and its samples (stereo, interleaved).
    pub fn next(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
        while !self.done {
            let (flags, ts, sample) = read(&self.reader, AUDIO)?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                self.done = true;
            }
            let Some(sample) = sample else { continue };
            unsafe {
                let buffer = sample.ConvertToContiguousBuffer().map_err(err("sound"))?;
                let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
                buffer.Lock(&mut ptr, None, Some(&mut len)).map_err(err("sound"))?;
                let bytes = std::slice::from_raw_parts(ptr, len as usize);
                let pcm: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                let _ = buffer.Unlock();
                return Ok(Some((ts, pcm)));
            }
        }
        Ok(None)
    }
}

/// Sample frames (one left plus one right) per 100 ns unit.
pub fn frames_at(hns: i64) -> i64 {
    (hns as i128 * AUDIO_RATE as i128 / 10_000_000) as i64
}

/// Reads all the sound of `path` through `each` as stereo pieces with the
/// frame index each starts at. Gaps between pieces are filled with silence,
/// so frame indexes match the recording's time.
pub fn for_each_audio(path: &Path, mut each: impl FnMut(u64, &[i16]) -> Result<(), String>) -> Result<bool, String> {
    let Some(mut audio) = AudioIn::open(path)? else { return Ok(false) };
    let mut pos: u64 = 0;
    let ch = AUDIO_CHANNELS as usize;
    while let Some((ts, pcm)) = audio.next()? {
        let start = frames_at(ts).max(0) as u64;
        if start > pos + 480 {
            // A gap of more than 10 ms: silence.
            let silence = vec![0i16; ((start - pos) as usize).min(AUDIO_RATE as usize * 60) * ch];
            each(pos, &silence)?;
            pos += (silence.len() / ch) as u64;
        }
        each(pos, &pcm)?;
        pos += (pcm.len() / ch) as u64;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nv12_copy_handles_padding() {
        // 4×2 picture in rows of 6, luma padded to 4 rows.
        let (w, h, pitch, rows) = (4, 2, 6, 4);
        let mut src = vec![0u8; pitch * rows * 3 / 2];
        for r in 0..h {
            for x in 0..w {
                src[r * pitch + x] = (10 * r + x) as u8;
            }
        }
        for x in 0..w {
            src[rows * pitch + x] = 100 + x as u8;
        }
        let mut out = vec![0u8; w * h * 3 / 2];
        unsafe { copy_nv12(src.as_ptr(), pitch, src.len(), w, h, rows, &mut out).unwrap() };
        assert_eq!(out, vec![0, 1, 2, 3, 10, 11, 12, 13, 100, 101, 102, 103]);
        // Without the decoder's height, the length is used.
        unsafe { copy_nv12(src.as_ptr(), pitch, src.len(), w, h, 0, &mut out).unwrap() };
        assert_eq!(out, vec![0, 1, 2, 3, 10, 11, 12, 13, 100, 101, 102, 103]);
        assert!(unsafe { copy_nv12(src.as_ptr(), 3, src.len(), w, h, rows, &mut out) }.is_err());
        assert!(unsafe { copy_nv12(src.as_ptr(), pitch, 10, w, h, rows, &mut out) }.is_err());
        assert_eq!(frames_at(10_000_000), 48_000);
    }

    #[test]
    fn nv12_copy_ignores_slack_at_the_end() {
        // A buffer longer than its picture (rounded up to a page): the colour
        // plane is still found right after the decoder's rows.
        let (w, h, pitch, rows) = (4, 2, 6, 2);
        let mut src = vec![0u8; pitch * rows * 3 / 2 + pitch * 4];
        for x in 0..w {
            src[x] = x as u8;
            src[pitch + x] = 10 + x as u8;
            src[rows * pitch + x] = 100 + x as u8;
        }
        let mut out = vec![0u8; w * h * 3 / 2];
        unsafe { copy_nv12(src.as_ptr(), pitch, src.len(), w, h, rows, &mut out).unwrap() };
        assert_eq!(out, vec![0, 1, 2, 3, 10, 11, 12, 13, 100, 101, 102, 103]);
    }

    /// A screen-like picture: a light background, flat colour blocks, thin
    /// dark lines like text, as BGRA.
    fn screen_picture(w: usize, h: usize) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let (r, g, b) = colour_at(x, y);
                let o = (y * w + x) * 4;
                px[o..o + 4].copy_from_slice(&[b, g, r, 255]);
            }
        }
        px
    }

    const BLOCKS: [(usize, usize, (u8, u8, u8)); 6] = [
        (80, 80, (220, 40, 40)),
        (320, 80, (40, 180, 70)),
        (560, 80, (40, 90, 220)),
        (800, 80, (250, 160, 30)),
        (1040, 80, (150, 60, 200)),
        (1280, 80, (128, 128, 128)),
    ];
    const BLOCK: usize = 160;

    fn colour_at(x: usize, y: usize) -> (u8, u8, u8) {
        for &(bx, by, c) in &BLOCKS {
            if (bx..bx + BLOCK).contains(&x) && (by..by + BLOCK).contains(&y) {
                return c;
            }
        }
        // "Text": thin dark strokes in the lower half.
        if y >= 400 && y < 800 && (y % 20 < 2 || (x % 37 < 2 && y % 20 < 14)) {
            return (30, 30, 40);
        }
        (248, 248, 250)
    }

    /// Writes `frames` copies of `pic` (NV12) to `path`, regular MP4.
    fn write_file(path: &Path, pic: &[u8], w: u32, h: u32, bitrate: u32, frames: u32) -> Result<(), String> {
        use crate::formats::VideoFormat;
        use crate::mf_writer::{Mp4Writer, VideoFrame, WriterConfig, HNS_PER_SEC};
        let cfg = WriterConfig {
            width: w,
            height: h,
            fps: 30,
            bitrate,
            audio_kbps: 0,
            audio: false,
            video: true,
            hardware: false,
            encoding: VideoFormat::Mp4.encoding(),
            tuned: false,
        };
        let mut wr = Mp4Writer::create_regular(path, &cfg)?;
        for i in 0..frames {
            let f = VideoFrame::filled(w, h, |d| d.copy_from_slice(&pic[..d.len()]))?;
            wr.write_video(&f, i as i64 * HNS_PER_SEC / 30)?;
        }
        wr.finish(None)
    }

    /// The 20th picture of `path`.
    fn read_back(path: &Path, w: usize, h: usize) -> Result<Vec<u8>, String> {
        let mut v = VideoIn::open(path, w, h)?;
        let mut out = Vec::new();
        for _ in 0..20 {
            if v.next(&mut out)?.is_none() {
                break;
            }
        }
        Ok(out)
    }

    /// Luma PSNR, and the largest error of the mean Y, U, V of a block inside.
    fn fidelity(a: &[u8], b: &[u8], w: usize, h: usize) -> (f64, i32) {
        let se: f64 = a[..w * h].iter().zip(&b[..w * h]).map(|(&p, &q)| (p as f64 - q as f64).powi(2)).sum();
        let psnr = 10.0 * (255.0f64 * 255.0 / (se / (w * h) as f64).max(1e-9)).log10();
        let mut worst = 0;
        let inset = 16;
        for &(bx, by, _) in &BLOCKS {
            let (x0, x1, y0, y1) = (bx + inset, bx + BLOCK - inset, by + inset, by + BLOCK - inset);
            let mean = |pic: &[u8], plane: usize| -> i32 {
                let (mut sum, mut n) = (0u64, 0u64);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let i = match plane {
                            0 => y * w + x,
                            1 => w * h + (y / 2) * w + (x & !1),
                            _ => w * h + (y / 2) * w + (x & !1) + 1,
                        };
                        sum += pic[i] as u64;
                        n += 1;
                    }
                }
                (sum / n) as i32
            };
            for plane in 0..3 {
                worst = worst.max((mean(a, plane) - mean(b, plane)).abs());
            }
        }
        (psnr, worst)
    }

    /// A recording read back for the edited copy keeps its colours and its
    /// sharpness, and so does the edited copy made from it (same path as
    /// `post`: the decoded pictures encoded again). Skipped where Windows
    /// has no H.264 encoder.
    #[test]
    fn recording_and_edited_copy_keep_colours() {
        use crate::nv12::{bgra_to_nv12, Matrix};
        let (w, h) = (1600usize, 900usize);
        let rgb = screen_picture(w, h);
        let mut pic = vec![0u8; w * h * 3 / 2];
        bgra_to_nv12(&rgb, w * 4, w, h, w, h, &mut pic, Matrix::for_height(h as u32));
        let dir = std::env::temp_dir().join(format!("rekko-colour-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (first, second) = (dir.join("recording.mp4"), dir.join("recording - Edited.mp4"));
        let bitrate = crate::framing::bitrate(w as u32, h as u32, 30);
        if let Err(e) = write_file(&first, &pic, w as u32, h as u32, bitrate, 30) {
            eprintln!("skipped: no H.264 encoder here ({e})");
            return;
        }
        let back = read_back(&first, w, h).expect("read the recording back");
        let (psnr1, err1) = fidelity(&pic, &back, w, h);
        write_file(&second, &back, w as u32, h as u32, crate::post::reencode_bitrate(bitrate), 30).expect("edited copy");
        let edited = read_back(&second, w, h).expect("read the edited copy back");
        let (psnr2, err2) = fidelity(&pic, &edited, w, h);
        let _ = std::fs::remove_dir_all(&dir);
        let report = format!("recording: {psnr1:.1} dB, colour off by {err1}; edited copy: {psnr2:.1} dB, colour off by {err2}");
        eprintln!("{report}");
        assert!(err1 <= 3 && err2 <= 4, "colours changed: {report}");
        assert!(psnr1 >= 34.0 && psnr2 >= 32.0, "not sharp enough: {report}");
    }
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

pub fn probe(path: &Path) -> Result<Probe, String> {
    let reader = open(path, false)?;
    unsafe {
        let t = reader.GetNativeMediaType(VIDEO, 0).map_err(err("the file has no video"))?;
        let size = t.GetUINT64(&MF_MT_FRAME_SIZE).map_err(err("frame size"))?;
        let (w, h) = ((size >> 32) as u32, (size & 0xFFFF_FFFF) as u32);
        let rate = t.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((30 << 32) | 1);
        let (num, den) = ((rate >> 32) as u32, (rate & 0xFFFF_FFFF) as u32);
        let fps = if den > 0 && num > 0 { (num + den / 2) / den } else { 30 };
        let bitrate = t.GetUINT32(&MF_MT_AVG_BITRATE).unwrap_or(0);
        let audio = reader.GetNativeMediaType(AUDIO, 0).is_ok();
        drop(reader);
        Ok(Probe {
            width: w & !1,
            height: h & !1,
            fps: fps.clamp(1, 240),
            bitrate,
            audio,
            duration_ms: mf_writer::duration_ms(path).unwrap_or(0),
        })
    }
}
