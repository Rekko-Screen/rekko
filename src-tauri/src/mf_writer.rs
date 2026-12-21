//! Recording writer built directly on Media Foundation's `IMFSinkWriter`.
//! It writes MP4 by default and the other formats in `formats`.
//!
//! Why not the `windows-capture` encoder: it drives a `MediaStreamSource` +
//! `MediaTranscoder` pipeline that *pulls* frames through thread-pool
//! callbacks. On some machines that pipeline simply stops requesting frames
//! (with either the GPU or the CPU encoder), which ended recordings early.
//!
//! This writer is push-based and simple:
//! * frames are copied from the GPU and converted to NV12 (the native input
//!   of every H.264 encoder) in plain memory buffers, so no extra colour
//!   converter or GPU texture sharing sits in the pipeline;
//! * audio is 48 kHz stereo PCM encoded to AAC;
//! * audio-only recordings (`WriterConfig::video == false`) are the same
//!   file without a video stream, saved as `.m4a`;
//! * output is **fragmented MP4** when available, so a file stays playable up
//!   to the last fragment even if finalising fails or the app crashes;
//! * throttling is disabled so `WriteSample` never blocks the capture thread;
//!   the caller watches `video_stats()` to detect a stalled encoder.

use std::path::Path;
use std::sync::OnceLock;

use windows::core::{Interface, GUID, HSTRING};
use windows::Win32::Graphics::Direct3D11::{
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Media::MediaFoundation::*;

use crate::formats::{AudioCodec, Container, Encoding, VideoCodec, VideoFormat};
use crate::framing::{self, Framing};
use crate::nv12::{bgra_to_nv12, Matrix};
use crate::scale::Scaler;

pub const HNS_PER_SEC: i64 = 10_000_000;
pub const AUDIO_RATE: u32 = 48_000;
pub const AUDIO_CHANNELS: u32 = 2;
const AUDIO_BLOCK_ALIGN: u32 = AUDIO_CHANNELS * 2; // 16-bit

fn pack(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | lo as u64
}

pub fn mf_startup() -> Result<(), String> {
    static RESULT: OnceLock<Result<(), String>> = OnceLock::new();
    RESULT
        .get_or_init(|| unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation is unavailable: {e}"))
        })
        .clone()
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

/// One NV12 frame in a Media Foundation memory buffer.
#[derive(Clone)]
pub struct VideoFrame {
    buffer: IMFMediaBuffer,
}

// Memory buffers are free-threaded.
unsafe impl Send for VideoFrame {}

fn new_frame(w: u32, h: u32, fill: impl FnOnce(&mut [u8])) -> windows::core::Result<VideoFrame> {
    let len = w * h * 3 / 2;
    unsafe {
        let buffer = MFCreateMemoryBuffer(len)?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        fill(std::slice::from_raw_parts_mut(ptr, len as usize));
        buffer.Unlock()?;
        buffer.SetCurrentLength(len)?;
        Ok(VideoFrame { buffer })
    }
}

impl VideoFrame {
    /// A copy of this `w × h` frame changed by `edit` (used to draw the
    /// camera bubble without touching the screen picture it came from).
    pub fn edited(&self, w: u32, h: u32, edit: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
        let len = (w * h * 3 / 2) as usize;
        unsafe {
            let cur = self.buffer.GetCurrentLength().map_err(|e| e.to_string())?;
            let mut src: *mut u8 = std::ptr::null_mut();
            self.buffer.Lock(&mut src, None, None).map_err(|e| e.to_string())?;
            let result = if (cur as usize) < len {
                Err("frame has the wrong size".to_string())
            } else {
                let source = std::slice::from_raw_parts(src, len);
                new_frame(w, h, |dst| {
                    dst.copy_from_slice(source);
                    edit(dst);
                })
                .map_err(|e| e.to_string())
            };
            let _ = self.buffer.Unlock();
            result
        }
    }
}

impl VideoFrame {
    /// A new `w × h` frame whose bytes `fill` writes.
    pub fn filled(w: u32, h: u32, fill: impl FnOnce(&mut [u8])) -> Result<VideoFrame, String> {
        new_frame(w, h, fill).map_err(|e| e.to_string())
    }

    /// Lets `f` read the frame's bytes (`len` of them at least).
    pub fn read<R>(&self, len: usize, f: impl FnOnce(&[u8]) -> R) -> Result<R, String> {
        unsafe {
            let cur = self.buffer.GetCurrentLength().map_err(|e| e.to_string())?;
            if (cur as usize) < len {
                return Err("frame has the wrong size".into());
            }
            let mut src: *mut u8 = std::ptr::null_mut();
            self.buffer.Lock(&mut src, None, None).map_err(|e| e.to_string())?;
            let r = f(std::slice::from_raw_parts(src, cur as usize));
            let _ = self.buffer.Unlock();
            Ok(r)
        }
    }
}

/// A test-pattern frame (used by the encoder self-test).
pub fn pattern_frame(w: u32, h: u32, i: u32) -> Result<VideoFrame, String> {
    new_frame(w, h, |d| {
        let (yp, uvp) = d.split_at_mut((w * h) as usize);
        for (n, v) in yp.iter_mut().enumerate() {
            *v = (16 + ((n as u32 % w + i * 4) % 220)) as u8;
        }
        for (n, v) in uvp.iter_mut().enumerate() {
            *v = if n % 2 == 0 { 90 } else { (128 + i % 64) as u8 };
        }
    })
    .map_err(|e| e.to_string())
}

/// Reads captured GPU textures back into NV12 memory frames, cropped to the
/// recorded region and scaled to the video size on the way.
///
/// Cropping happens on the GPU: only the region is copied into the staging
/// texture that the CPU reads (`CopySubresourceRegion`), so an area costs
/// less than the whole screen. Scaling (resolution presets) happens on the
/// CPU right after the readback, with an area-averaging filter
/// (`scale::Scaler`, built once per size), followed by the usual NV12
/// conversion at the (smaller) video size.
#[derive(Default)]
pub struct FrameReader {
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    scaler: Option<Scaler>,
    /// The scaled picture (BGRA, video size), reused between frames.
    scaled: Vec<u8>,
    /// Convert on the graphics card when it can (see `gpu_convert`).
    use_gpu: bool,
    gpu: Option<crate::gpu_convert::GpuConvert>,
    /// The graphics card couldn't do it: the processor does from now on.
    gpu_off: bool,
}

unsafe impl Send for FrameReader {}

impl FrameReader {
    /// A reader that converts on the graphics card when `gpu` (and it can).
    pub fn with_gpu(gpu: bool) -> Self {
        FrameReader { use_gpu: gpu, ..Self::default() }
    }

    /// Reads `framing.region` of `texture` (BGRA, `frame_w × frame_h`) into a
    /// new NV12 frame of the video size. Parts of the region the frame
    /// doesn't cover are black.
    pub fn read(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        texture: &ID3D11Texture2D,
        frame_w: u32,
        frame_h: u32,
        framing: &Framing,
    ) -> Result<VideoFrame, String> {
        let (w, h) = (framing.width, framing.height);
        let region = framing.region;
        if frame_w == 0 || frame_h == 0 || region.width == 0 || region.height == 0 {
            return Err("empty frame".into());
        }
        let m = Matrix::for_height(h);
        let Some((left, top, right, bottom)) = framing::copy_box(region, frame_w, frame_h) else {
            // The recorded part is off the frame (e.g. the window shrank).
            return new_frame(w, h, |d| {
                let (y, uv) = d.split_at_mut((w * h) as usize);
                y.fill(16);
                uv.fill(128);
            })
            .map_err(|e| format!("Couldn't prepare the frame: {e}"));
        };
        let (valid_w, valid_h) = ((right - left) as usize, (bottom - top) as usize);
        // On the graphics card, when the whole region is on the frame.
        if self.use_gpu && !self.gpu_off && valid_w == region.width as usize && valid_h == region.height as usize {
            let sizes = (region.width, region.height, w, h);
            if self.gpu.as_ref().is_none_or(|g| !g.fits(device, sizes)) {
                match crate::gpu_convert::GpuConvert::new(device, context, sizes.0, sizes.1, sizes.2, sizes.3) {
                    Ok(g) => {
                        log::info!("converting frames on the graphics card ({}x{} to {w}x{h})", sizes.0, sizes.1);
                        self.gpu = Some(g);
                    }
                    Err(e) => {
                        log::warn!("graphics card conversion unavailable ({e}); converting on the processor");
                        self.gpu_off = true;
                        self.gpu = None;
                    }
                }
            }
            if let Some(g) = self.gpu.as_ref() {
                let copy = D3D11_BOX { left, top, front: 0, right, bottom, back: 1 };
                let mut result = Ok(());
                let frame = new_frame(w, h, |d| result = g.convert(context, texture, copy, d));
                match (frame, result) {
                    (Ok(f), Ok(())) => return Ok(f),
                    (_, Err(e)) => log::warn!("graphics card conversion failed ({e}); converting on the processor"),
                    (Err(e), _) => log::warn!("graphics card conversion failed ({e}); converting on the processor"),
                }
                self.gpu_off = true;
                self.gpu = None;
            }
        }
        unsafe {
            if self.staging.as_ref().is_none_or(|s| s.1 != region.width || s.2 != region.height) {
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: region.width,
                    Height: region.height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut tex = None;
                device
                    .CreateTexture2D(&desc, None, Some(&mut tex))
                    .map_err(|e| format!("Couldn't allocate a frame buffer: {e}"))?;
                self.staging = Some((tex.ok_or("Couldn't allocate a frame buffer")?, region.width, region.height));
            }
            let staging = &self.staging.as_ref().expect("staging").0;
            let copy = D3D11_BOX { left, top, front: 0, right, bottom, back: 1 };
            context.CopySubresourceRegion(staging, 0, 0, 0, 0, texture, 0, Some(&copy));

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| format!("Couldn't read the captured frame: {e}"))?;
            let pitch = mapped.RowPitch as usize;
            let len = pitch * (valid_h - 1) + valid_w * 4;
            let src = std::slice::from_raw_parts(mapped.pData as *const u8, len);

            if framing.is_unscaled() {
                let frame = new_frame(w, h, |dst| {
                    bgra_to_nv12(src, pitch, valid_w, valid_h, w as usize, h as usize, dst, m)
                });
                context.Unmap(staging, 0);
                return frame.map_err(|e| format!("Couldn't prepare the frame: {e}"));
            }

            let sizes = (region.width as usize, region.height as usize, w as usize, h as usize);
            if self.scaler.as_ref().is_none_or(|s| s.sizes() != sizes) {
                self.scaler = Scaler::new(sizes.0, sizes.1, sizes.2, sizes.3);
            }
            let Some(scaler) = self.scaler.as_ref() else {
                context.Unmap(staging, 0);
                return Err("empty frame".into());
            };
            self.scaled.resize(w as usize * h as usize * 4, 0);
            scaler.run(src, pitch, valid_w, valid_h, &mut self.scaled);
            context.Unmap(staging, 0);
        }
        let scaled = &self.scaled;
        new_frame(w, h, |dst| bgra_to_nv12(scaled, w as usize * 4, w as usize, h as usize, w as usize, h as usize, dst, m))
            .map_err(|e| format!("Couldn't prepare the frame: {e}"))
    }
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// The encoder settings for `WriterConfig::tuned`.
fn tuned_params(cfg: &WriterConfig) -> windows::core::Result<IMFAttributes> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32)?;
        attrs.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, cfg.bitrate)?;
        attrs.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, cfg.bitrate.saturating_mul(2))?;
        attrs.SetUINT32(&CODECAPI_AVEncCommonQualityVsSpeed, 100)?;
        Ok(attrs)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WriterConfig {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate: u32,
    /// Sound bitrate in kbps (192 when 0). AAC tops out at 192.
    pub audio_kbps: u32,
    pub audio: bool,
    /// False for audio-only recordings (no video stream at all).
    pub video: bool,
    pub hardware: bool,
    /// Container and codecs (MP4 with H.264 and AAC by default).
    pub encoding: Encoding,
    /// Encoder settings made for screens: H.264 High profile, a bitrate that
    /// can rise for busy moments (twice the average at most) and the
    /// encoder's best quality. Falls back to the usual settings if the
    /// encoder refuses them.
    pub tuned: bool,
}

impl WriterConfig {
    /// The settings the encoder gets. A graphics card's encoder (AMD, Intel,
    /// Nvidia) is fast but needs more bits than the processor's for the same
    /// picture: at the processor's bitrate and its default speed setting,
    /// text gets grainy and colour bleeds past letters. So on the graphics
    /// card it gets half as much bitrate again and the settings made for
    /// screens (High profile, its best quality, more bits for busy moments),
    /// which cost the processor nothing there.
    fn for_encoder(&self) -> WriterConfig {
        let codec = self.encoding.video.unwrap_or(VideoCodec::H264);
        if !self.hardware || !self.video || codec == VideoCodec::Wmv9 {
            return *self;
        }
        WriterConfig { bitrate: (self.bitrate as u64 * 3 / 2).min(80_000_000) as u32, tuned: true, ..*self }
    }
}

/// Snapshot of the video stream's progress inside the sink writer.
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

pub struct Mp4Writer {
    writer: IMFSinkWriter,
    video: Option<u32>,
    audio: Option<u32>,
    frame_duration: i64,
    last_video_time: Option<i64>,
    /// Each frame is held until the next one arrives so it can be written
    /// with its real duration (the gap to the next frame). Fixed durations
    /// make players squeeze the video track when frames are irregular (a
    /// still screen sends few frames), freezing the picture against audio.
    pending: Option<(VideoFrame, i64)>,
    audio_frames_written: u64,
    pub frames_written: u64,
    pub fragmented: bool,
}

// The sink writer is free-threaded; every call is serialised by the caller.
unsafe impl Send for Mp4Writer {}

fn video_type(subtype: &GUID, cfg: &WriterConfig) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(cfg.width, cfg.height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(cfg.fps, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        let bt709 = Matrix::for_height(cfg.height) == Matrix::Bt709;
        let _ = t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32);
        let _ = t.SetUINT32(
            &MF_MT_YUV_MATRIX,
            if bt709 { MFVideoTransferMatrix_BT709.0 as u32 } else { MFVideoTransferMatrix_BT601.0 as u32 },
        );
        let _ = t.SetUINT32(
            &MF_MT_VIDEO_PRIMARIES,
            if bt709 { MFVideoPrimaries_BT709.0 as u32 } else { MFVideoPrimaries_SMPTE170M.0 as u32 },
        );
        Ok(t)
    }
}

/// The encoder's own output type for `subtype` at 48 kHz stereo with the
/// highest bitrate up to `max_bytes` per second (MP3, WMA and FLAC encoders
/// only accept exact types they list).
fn listed_audio_type(subtype: &GUID, max_bytes: u32) -> Option<IMFMediaType> {
    unsafe {
        let list = MFTranscodeGetAudioOutputAvailableTypes(subtype, MFT_ENUM_FLAG_ALL.0 as u32, None).ok()?;
        let mut best: Option<(u32, IMFMediaType)> = None;
        for i in 0..list.GetElementCount().ok()? {
            let Ok(t) = list.GetElement(i).and_then(|u| u.cast::<IMFMediaType>()) else { continue };
            let rate = t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND).unwrap_or(0);
            let ch = t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(0);
            let bytes = t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND).unwrap_or(0);
            if rate != AUDIO_RATE || ch != AUDIO_CHANNELS || bytes > max_bytes {
                continue;
            }
            if best.as_ref().is_none_or(|b| bytes > b.0) {
                best = Some((bytes, t));
            }
        }
        best.map(|b| b.1)
    }
}

/// AAC rates Media Foundation's encoder takes, in bytes per second.
const AAC_RATES: [u32; 4] = [12_000, 16_000, 20_000, 24_000];

/// The highest AAC rate up to `kbps` (the lowest when `kbps` is below them).
pub(crate) fn aac_bytes(kbps: u32) -> u32 {
    let want = kbps * 125;
    AAC_RATES.iter().copied().filter(|&b| b <= want).max().unwrap_or(AAC_RATES[0])
}

/// The compressed sound type for `codec` at up to `kbps` (192 when 0).
fn audio_output(codec: AudioCodec, kbps: u32) -> windows::core::Result<IMFMediaType> {
    let kbps = if kbps == 0 { 192 } else { kbps };
    let max_bytes = kbps * 125;
    unsafe {
        match codec {
            AudioCodec::Aac => {
                let out = audio_type(&MFAudioFormat_AAC)?;
                out.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, aac_bytes(kbps))?;
                out.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
                Ok(out)
            }
            AudioCodec::Pcm => pcm_type(),
            AudioCodec::Mp3 => match listed_audio_type(&MFAudioFormat_MP3, max_bytes) {
                Some(t) => Ok(t),
                None => {
                    let t = MFCreateMediaType()?;
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
                    t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_MP3)?;
                    t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE)?;
                    t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
                    t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, max_bytes.min(40_000))?;
                    Ok(t)
                }
            },
            AudioCodec::Flac => match listed_audio_type(&MFAudioFormat_FLAC, u32::MAX) {
                Some(t) => Ok(t),
                None => audio_type(&MFAudioFormat_FLAC),
            },
            AudioCodec::Wma => listed_audio_type(&MFAudioFormat_WMAudioV8, max_bytes)
                .or_else(|| listed_audio_type(&MFAudioFormat_WMAudioV8, u32::MAX))
                .ok_or_else(|| windows::core::Error::new(MF_E_TRANSFORM_NOT_POSSIBLE_FOR_CURRENT_MEDIATYPE_COMBINATION, "no WMA encoder for 48 kHz stereo")),
        }
    }
}

/// 48 kHz stereo 16-bit PCM: what the audio pump delivers.
pub(crate) fn pcm_type() -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = audio_type(&MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, AUDIO_BLOCK_ALIGN)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_RATE * AUDIO_BLOCK_ALIGN)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        Ok(t)
    }
}

fn audio_type(subtype: &GUID) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS)?;
        Ok(t)
    }
}

impl Mp4Writer {
    /// Creates the file and starts writing. MP4 tries fragmented MP4 first
    /// and falls back to regular MP4 if this Windows build can't write it.
    pub fn create(path: &Path, cfg: &WriterConfig) -> Result<Self, String> {
        mf_startup()?;
        if !cfg.encoding.fragmentable() {
            return Self::create_inner(path, cfg, false).map_err(|e| {
                let _ = std::fs::remove_file(path);
                format!("couldn't start the {} encoder: {e}", cfg.encoding.ext.to_uppercase())
            });
        }
        match Self::create_inner(path, cfg, true) {
            Ok(w) => Ok(w),
            Err(frag_err) => {
                log::warn!("fragmented MP4 unavailable ({frag_err}); using regular MP4");
                let _ = std::fs::remove_file(path);
                Self::create_inner(path, cfg, false).map_err(|e| {
                    let _ = std::fs::remove_file(path);
                    format!("couldn't start the video encoder: {e}")
                })
            }
        }
    }

    /// Creates a regular (not fragmented) file: for a file written in one go
    /// from finished material, like an edited video, that needs no
    /// conversion afterwards.
    pub fn create_regular(path: &Path, cfg: &WriterConfig) -> Result<Self, String> {
        mf_startup()?;
        Self::create_inner(path, cfg, false).map_err(|e| {
            let _ = std::fs::remove_file(path);
            format!("couldn't start the video encoder: {e}")
        })
    }

    fn create_inner(path: &Path, cfg: &WriterConfig, fragmented: bool) -> windows::core::Result<Self> {
        let cfg = &cfg.for_encoder();
        match Self::create_once(path, cfg, fragmented) {
            Err(e) if cfg.tuned => {
                log::warn!("screen-tuned encoder settings refused ({e}); using the usual ones");
                let _ = std::fs::remove_file(path);
                Self::create_once(path, &WriterConfig { tuned: false, ..*cfg }, fragmented)
            }
            r => r,
        }
    }

    fn create_once(path: &Path, cfg: &WriterConfig, fragmented: bool) -> windows::core::Result<Self> {
        unsafe {
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4)?;
            let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
            attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, cfg.hardware as u32)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let container = match cfg.encoding.container {
                Container::Mp4 if fragmented => MFTranscodeContainerType_FMPEG4,
                Container::Mp4 => MFTranscodeContainerType_MPEG4,
                Container::Asf => MFTranscodeContainerType_ASF,
                Container::Mp3 => MFTranscodeContainerType_MP3,
                Container::Wave => MFTranscodeContainerType_WAVE,
                Container::Flac => MFTranscodeContainerType_FLAC,
            };
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &container)?;

            let url = HSTRING::from(path.as_os_str());
            let writer = MFCreateSinkWriterFromURL(&url, None, &attrs)?;

            // Video: NV12 in memory -> H.264 Main (or HEVC Main, or WMV 9),
            // keyframe every 2 s (also the fragment cadence of fragmented MP4).
            let codec = cfg.encoding.video.unwrap_or(VideoCodec::H264);
            let video = if cfg.video {
                let subtype = match codec {
                    VideoCodec::H264 => MFVideoFormat_H264,
                    VideoCodec::Hevc => MFVideoFormat_HEVC,
                    VideoCodec::Wmv9 => MFVideoFormat_WMV3,
                };
                let out = video_type(&subtype, cfg)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, cfg.bitrate)?;
                match codec {
                    VideoCodec::H264 if cfg.tuned => out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?,
                    VideoCodec::H264 => out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?,
                    VideoCodec::Hevc => out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH265VProfile_Main_420_8.0 as u32)?,
                    VideoCodec::Wmv9 => {}
                }
                if codec != VideoCodec::Wmv9 {
                    let _ = out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, cfg.fps * 2);
                }
                let video = writer.AddStream(&out)?;

                let input = video_type(&MFVideoFormat_NV12, cfg)?;
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, cfg.width)?;
                input.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
                let params = if cfg.tuned && codec != VideoCodec::Wmv9 { tuned_params(cfg).ok() } else { None };
                writer.SetInputMediaType(video, &input, params.as_ref())?;
                Some(video)
            } else {
                None
            };

            // Audio: 48 kHz stereo 16-bit PCM -> AAC 192 kbps (or MP3, WAV,
            // FLAC, WMA).
            let audio = if cfg.audio {
                let out = audio_output(cfg.encoding.audio, cfg.audio_kbps)?;
                let idx = writer.AddStream(&out)?;
                writer.SetInputMediaType(idx, &pcm_type()?, None)?;
                Some(idx)
            } else {
                None
            };
            if video.is_none() && audio.is_none() {
                return Err(windows::core::Error::new(windows::Win32::Foundation::E_INVALIDARG, "nothing to record"));
            }

            writer.BeginWriting()?;

            Ok(Self {
                writer,
                video,
                audio,
                frame_duration: HNS_PER_SEC / cfg.fps.max(1) as i64,
                last_video_time: None,
                pending: None,
                audio_frames_written: 0,
                frames_written: 0,
                fragmented,
            })
        }
    }

    /// Queues a frame shown from `time` (100 ns units from the start of the
    /// file) and writes the previous one. Times are forced to increase.
    pub fn write_video(&mut self, frame: &VideoFrame, time: i64) -> Result<(), String> {
        if self.video.is_none() {
            return Err("this recording has no video".into());
        }
        let time = match self.last_video_time {
            Some(last) => time.max(last + 1),
            None => time.max(0),
        };
        if let Some((prev, prev_time)) = self.pending.take() {
            if let Err(e) = self.write_sample(&prev, prev_time, time - prev_time) {
                self.pending = Some((prev, prev_time));
                return Err(e);
            }
        }
        self.pending = Some((frame.clone(), time));
        self.last_video_time = Some(time);
        self.frames_written += 1;
        Ok(())
    }

    fn write_sample(&mut self, frame: &VideoFrame, time: i64, duration: i64) -> Result<(), String> {
        let Some(video) = self.video else { return Err("this recording has no video".into()) };
        unsafe {
            let r = (|| -> windows::core::Result<()> {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&frame.buffer)?;
                sample.SetSampleTime(time)?;
                sample.SetSampleDuration(duration.max(1))?;
                self.writer.WriteSample(video, &sample)
            })();
            r.map_err(|e| format!("video encoder error: {e}"))
        }
    }

    /// Writes interleaved 16-bit stereo 48 kHz PCM. The audio timeline is the
    /// running sample count from the start of the file.
    pub fn write_audio(&mut self, pcm: &[u8]) -> Result<(), String> {
        let Some(stream) = self.audio else { return Ok(()) };
        let frames = (pcm.len() as u32 / AUDIO_BLOCK_ALIGN) as u64;
        if frames == 0 {
            return Ok(());
        }
        let len = (frames as u32) * AUDIO_BLOCK_ALIGN;
        let to_hns = |f: u64| (f as i128 * HNS_PER_SEC as i128 / AUDIO_RATE as i128) as i64;
        let time = to_hns(self.audio_frames_written);
        let duration = to_hns(self.audio_frames_written + frames) - time;
        unsafe {
            let r = (|| -> windows::core::Result<()> {
                let buffer = MFCreateMemoryBuffer(len)?;
                let mut dst: *mut u8 = std::ptr::null_mut();
                buffer.Lock(&mut dst, None, None)?;
                std::ptr::copy_nonoverlapping(pcm.as_ptr(), dst, len as usize);
                buffer.Unlock()?;
                buffer.SetCurrentLength(len)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(time)?;
                sample.SetSampleDuration(duration)?;
                self.writer.WriteSample(stream, &sample)
            })();
            r.map_err(|e| format!("audio encoder error: {e}"))?;
        }
        self.audio_frames_written += frames;
        Ok(())
    }

    /// True once anything (video or sound) has been written.
    pub fn has_data(&self) -> bool {
        self.frames_written > 0 || self.audio_frames_written > 0
    }

    pub fn video_stats(&self) -> Option<VideoStats> {
        let video = self.video?;
        let mut s = MF_SINK_WRITER_STATISTICS {
            cb: std::mem::size_of::<MF_SINK_WRITER_STATISTICS>() as u32,
            ..Default::default()
        };
        unsafe { self.writer.GetStatistics(video, &mut s) }
            .ok()
            .map(|_| VideoStats { received: s.qwNumSamplesReceived, encoded: s.qwNumSamplesEncoded })
    }

    /// Writes the last frame so it lasts until `end_time` (the moment
    /// recording stopped, even if the screen was still), then finalises the
    /// file. Blocking: run it on a helper thread with a watchdog.
    pub fn finish(mut self, end_time: Option<i64>) -> Result<(), String> {
        if let Some((frame, time)) = self.pending.take() {
            let duration = end_time.map(|e| e - time).unwrap_or(0).max(self.frame_duration);
            let _ = self.write_sample(&frame, time, duration);
        }
        unsafe { self.writer.Finalize() }.map_err(|e| format!("couldn't finalise the video: {e}"))
    }
}

/// Length of a video or audio file, if Media Foundation can read it.
pub fn duration_ms(path: &Path) -> Option<u64> {
    mf_startup().ok()?;
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), None).ok()?;
        let v = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
            .ok()?;
        let hns = v.Anonymous.Anonymous.Anonymous.uhVal;
        Some(hns / 10_000)
    }
}

/// Copies a recording into a regular (non-fragmented) MP4 without
/// re-encoding. Fragmented MP4 keeps a recording safe while it is being
/// written, but Media Foundation's fragments lack timing boxes some players
/// need (they show a frozen picture), so the finished file is converted to
/// the classic layout every player understands.
pub fn remux_to_mp4(src: &Path, dst: &Path) -> Result<(), String> {
    remux(src, dst, false)
}

/// Like `remux_to_mp4`, for a recording cut short (Rekko crashed): copies
/// everything that can be read and stops at the first damaged part, which
/// is the end of what was written.
pub fn salvage_to_mp4(src: &Path, dst: &Path) -> Result<(), String> {
    remux(src, dst, true)
}

fn remux(src: &Path, dst: &Path, salvage: bool) -> Result<(), String> {
    mf_startup()?;
    let err = |what: &str, e: windows::core::Error| format!("{what}: {e}");
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(src.as_os_str()), None)
            .map_err(|e| err("couldn't open the recording", e))?;

        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 2).map_err(|e| err("attributes", e))?;
        let attrs = attrs.ok_or("attributes")?;
        attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4).map_err(|e| err("attributes", e))?;
        attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1).map_err(|e| err("attributes", e))?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(dst.as_os_str()), None, &attrs)
            .map_err(|e| err("couldn't create the output", e))?;

        // Map every stream of the recording to a pass-through output stream.
        let mut map: Vec<Option<u32>> = Vec::new();
        for i in 0..16u32 {
            let t = match reader.GetNativeMediaType(i, 0) {
                Ok(t) => t,
                Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER => break,
                Err(e) => return Err(err("couldn't read a stream", e)),
            };
            reader.SetStreamSelection(i, true).map_err(|e| err("stream", e))?;
            let out = writer.AddStream(&t).map_err(|e| err("couldn't add a stream", e))?;
            writer.SetInputMediaType(out, &t, None).map_err(|e| err("couldn't set a stream", e))?;
            map.push(Some(out));
        }
        if map.is_empty() {
            return Err("the recording has no streams".into());
        }
        writer.BeginWriting().map_err(|e| err("couldn't start writing", e))?;

        let mut open = map.len();
        let mut samples = 0u64;
        while open > 0 {
            let (mut idx, mut flags, mut ts) = (0u32, 0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            let read = reader.ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut idx),
                Some(&mut flags),
                Some(&mut ts),
                Some(&mut sample),
            );
            let broken = read.is_err() || flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0;
            if broken && salvage && samples > 0 {
                log::info!("recording cut short: kept {samples} samples");
                break;
            }
            read.map_err(|e| err("couldn't read the recording", e))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err("the recording couldn't be read".into());
            }
            if let (Some(s), Some(Some(out))) = (sample, map.get(idx as usize)) {
                writer.WriteSample(*out, &s).map_err(|e| err("couldn't write", e))?;
                samples += 1;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                if let Some(slot) = map.get_mut(idx as usize) {
                    if slot.take().is_some() {
                        open -= 1;
                    }
                }
            }
        }
        if samples == 0 {
            return Err("the recording is empty".into());
        }
        writer.Finalize().map_err(|e| err("couldn't finish the file", e))
    }
}

/// Encoder self-test: pushes `frames` test frames (plus silent audio) through
/// exactly the same path as a recording and finalises the file. Fails if the
/// encoder doesn't keep up.
pub fn self_test(width: u32, height: u32, frames: u32, hardware: bool, path: &Path) -> Result<(), String> {
    let fps = 30;
    let cfg = WriterConfig {
        width,
        height,
        fps,
        bitrate: 4_000_000,
        audio_kbps: 0,
        audio: true,
        video: true,
        hardware,
        encoding: VideoFormat::Mp4.encoding(),
        tuned: false,
    };
    let mut w = Mp4Writer::create(path, &cfg)?;
    let silence = vec![0u8; (AUDIO_RATE / fps * AUDIO_BLOCK_ALIGN) as usize];
    for i in 0..frames {
        let f = pattern_frame(width, height, i)?;
        w.write_video(&f, i as i64 * HNS_PER_SEC / fps as i64)?;
        w.write_audio(&silence)?;
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The encoder must actually produce output (and report it).
    let start = std::time::Instant::now();
    loop {
        let s = w.video_stats().unwrap_or_default();
        if s.encoded > 0 && s.backlog() <= 8 {
            break;
        }
        if start.elapsed() > std::time::Duration::from_secs(8) {
            return Err(format!("the encoder didn't keep up ({} of {} frames encoded)", s.encoded, s.received));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    w.finish(None)
}

/// Format self-test: writes a short file in `encoding` (a few small frames
/// for video, half a second of silence for sound) and finalises it.
pub fn format_test(encoding: Encoding, path: &Path) -> Result<(), String> {
    let video = encoding.video.is_some();
    let (width, height, fps) = (320, 240, 30);
    let cfg = WriterConfig { width, height, fps, bitrate: 1_000_000, audio_kbps: 0, audio: true, video, hardware: true, encoding, tuned: false };
    let mut w = Mp4Writer::create(path, &cfg)?;
    let silence = vec![0u8; (AUDIO_RATE / fps * AUDIO_BLOCK_ALIGN) as usize];
    for i in 0..15 {
        if video {
            w.write_video(&pattern_frame(width, height, i)?, i as i64 * HNS_PER_SEC / fps as i64)?;
        }
        w.write_audio(&silence)?;
    }
    w.finish(Some(HNS_PER_SEC / 2))
}

#[cfg(test)]
mod encoder_settings_tests {
    use super::*;

    fn cfg(hardware: bool, format: VideoFormat) -> WriterConfig {
        WriterConfig {
            width: 1600,
            height: 900,
            fps: 30,
            bitrate: 5_000_000,
            audio_kbps: 0,
            audio: true,
            video: true,
            hardware,
            encoding: format.encoding(),
            tuned: false,
        }
    }

    #[test]
    fn graphics_card_encoder_gets_more_bits_and_screen_settings() {
        let gpu = cfg(true, VideoFormat::Mp4).for_encoder();
        assert_eq!(gpu.bitrate, 7_500_000);
        assert!(gpu.tuned);
        let cpu = cfg(false, VideoFormat::Mp4).for_encoder();
        assert_eq!(cpu.bitrate, 5_000_000);
        assert!(!cpu.tuned);
        let wmv = cfg(true, VideoFormat::Wmv).for_encoder();
        assert_eq!(wmv.bitrate, 5_000_000);
        assert!(!wmv.tuned);
        let top = WriterConfig { bitrate: 70_000_000, ..cfg(true, VideoFormat::Mp4) }.for_encoder();
        assert_eq!(top.bitrate, 80_000_000);
    }
}
