//! Webcam capture for the camera bubble, with Media Foundation's source
//! reader. A background thread keeps the newest picture (BGRA, top-down);
//! the recorder scales it into a round tile (`overlay.rs`) and blends it
//! into each frame. The on-screen bubble (`camera_bubble.rs`) and the recorder
//! share one running camera through [`shared`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use windows::core::{Interface, GUID, PWSTR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;

use crate::camera_hub::{Device, Hub};
use crate::mf_writer::mf_startup;
use crate::recorder::ensure_com;

/// Largest camera mode Rekko asks for: the bubble is small, so 720p is plenty.
const MAX_PIXELS: u64 = 1280 * 720;
const FIRST_VIDEO_STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

#[derive(Serialize, Clone, Debug)]
pub struct CameraInfo {
    /// Device path (stable while the camera stays plugged in).
    pub id: String,
    pub name: String,
}

/// One camera picture: BGRA, top-down, `width * 4` bytes per row.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub bgra: Vec<u8>,
    /// Increases with every new picture.
    pub seq: u64,
    /// The alpha holds the person's outline (silhouette mode, once ready).
    /// Otherwise every alpha is 255.
    pub cutout: bool,
}

fn devices() -> windows::core::Result<Vec<IMFActivate>> {
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 1)?;
        let attrs = attrs.ok_or_else(windows::core::Error::empty)?;
        attrs.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        MFEnumDeviceSources(&attrs, &mut list, &mut count)?;
        let mut out = Vec::with_capacity(count as usize);
        if !list.is_null() {
            for i in 0..count as usize {
                if let Some(a) = (*list.add(i)).take() {
                    out.push(a);
                }
            }
            CoTaskMemFree(Some(list as *const _));
        }
        Ok(out)
    }
}

fn string_attr(a: &IMFActivate, key: &GUID) -> Option<String> {
    unsafe {
        let mut p = PWSTR::null();
        let mut len = 0u32;
        a.GetAllocatedString(key, &mut p, &mut len).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

fn info(a: &IMFActivate) -> Option<CameraInfo> {
    Some(CameraInfo {
        id: string_attr(a, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK)?,
        name: string_attr(a, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_else(|| "Camera".into()),
    })
}

/// Cameras connected to this PC.
pub fn list() -> Vec<CameraInfo> {
    ensure_com();
    if mf_startup().is_err() {
        return Vec::new();
    }
    match devices() {
        Ok(d) => d.iter().filter_map(info).collect(),
        Err(e) => {
            log::warn!("can't list cameras: {e}");
            Vec::new()
        }
    }
}

fn friendly(e: &windows::core::Error) -> String {
    if e.code() == windows::Win32::Foundation::E_ACCESSDENIED {
        "Windows blocked the camera. Allow desktop apps to use it in Settings > Privacy & security > Camera.".into()
    } else {
        format!("the camera couldn't be started ({e}). It may be in use by another app.")
    }
}

fn unpack(v: u64) -> (u32, u32) {
    ((v >> 32) as u32, v as u32)
}

/// Picks the camera mode closest to 720p (larger modes cost CPU for nothing).
fn choose_native_type(reader: &IMFSourceReader) -> Option<IMFMediaType> {
    let mut best: Option<(u64, u32, IMFMediaType)> = None;
    for i in 0..256 {
        let Ok(t) = (unsafe { reader.GetNativeMediaType(FIRST_VIDEO_STREAM, i) }) else { break };
        let Ok(size) = (unsafe { t.GetUINT64(&MF_MT_FRAME_SIZE) }) else { continue };
        let (w, h) = unpack(size);
        let pixels = w as u64 * h as u64;
        let fps = unsafe { t.GetUINT64(&MF_MT_FRAME_RATE) }
            .map(unpack)
            .map(|(n, d)| n.checked_div(d).unwrap_or(0))
            .unwrap_or(0);
        if pixels == 0 || pixels > MAX_PIXELS || fps < 10 {
            continue;
        }
        let better = best.as_ref().is_none_or(|(p, f, _)| (pixels, fps.min(30)) > (*p, (*f).min(30)));
        if better {
            best = Some((pixels, fps, t));
        }
    }
    best.map(|b| b.2)
}

struct Reader {
    reader: IMFSourceReader,
    source: IMFMediaSource,
    width: usize,
    height: usize,
    stride: i32,
}

impl Reader {
    /// Opens the camera; also returns its name and device id.
    fn open(id: Option<&str>) -> Result<(Self, CameraInfo), String> {
        mf_startup()?;
        let all = devices().map_err(|e| friendly(&e))?;
        let activate = all
            .iter()
            .find(|a| id.is_some_and(|id| info(a).is_some_and(|i| i.id == id)))
            .or_else(|| all.first())
            .ok_or("no camera found. Plug one in or turn the camera off.")?;
        let opened = info(activate).unwrap_or_else(|| CameraInfo { id: String::new(), name: "Camera".into() });
        let name = opened.name.clone();
        unsafe {
            let source: IMFMediaSource = activate.ActivateObject().map_err(|e| friendly(&e))?;
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 1).map_err(|e| friendly(&e))?;
            let attrs = attrs.ok_or("attributes")?;
            // Lets the reader decode MJPEG and convert any format to RGB32.
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1).map_err(|e| friendly(&e))?;
            let reader = MFCreateSourceReaderFromMediaSource(&source, &attrs).map_err(|e| friendly(&e))?;

            if let Some(native) = choose_native_type(&reader) {
                if let Err(e) = reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &native) {
                    log::warn!("camera mode not accepted ({e}); using the default");
                }
            }
            let out = MFCreateMediaType().map_err(|e| friendly(&e))?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| friendly(&e))?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| friendly(&e))?;
            reader.SetCurrentMediaType(FIRST_VIDEO_STREAM, None, &out).map_err(|e| friendly(&e))?;
            let _ = reader.SetStreamSelection(FIRST_VIDEO_STREAM, true);

            let mut r = Reader { reader, source, width: 0, height: 0, stride: 0 };
            r.read_format().map_err(|e| friendly(&e))?;
            log::info!("camera \"{name}\" opened at {}x{}", r.width, r.height);
            Ok((r, opened))
        }
    }

    fn read_format(&mut self) -> windows::core::Result<()> {
        unsafe {
            let t = self.reader.GetCurrentMediaType(FIRST_VIDEO_STREAM)?;
            let (w, h) = unpack(t.GetUINT64(&MF_MT_FRAME_SIZE)?);
            self.width = w as usize;
            self.height = h as usize;
            self.stride = t.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or(w as i32 * 4);
        }
        Ok(())
    }

    /// Blocks until the next picture. `Ok(None)`: no picture this time.
    fn next(&mut self, seq: u64) -> Result<Option<Picture>, String> {
        unsafe {
            let (mut idx, mut flags, mut ts) = (0u32, 0u32, 0i64);
            let mut sample: Option<IMFSample> = None;
            self.reader
                .ReadSample(FIRST_VIDEO_STREAM, 0, Some(&mut idx), Some(&mut flags), Some(&mut ts), Some(&mut sample))
                .map_err(|e| friendly(&e))?;
            if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
                return Err("the camera stopped".into());
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.read_format().map_err(|e| friendly(&e))?;
            }
            let Some(sample) = sample else { return Ok(None) };
            let buffer = sample.ConvertToContiguousBuffer().map_err(|e| friendly(&e))?;
            let (w, h) = (self.width, self.height);
            if w == 0 || h == 0 {
                return Ok(None);
            }
            let mut bgra = vec![0u8; w * h * 4];
            let copy = |scan0: *const u8, pitch: isize, bgra: &mut [u8]| {
                for (y, row) in bgra.chunks_exact_mut(w * 4).enumerate() {
                    let src = std::slice::from_raw_parts(scan0.offset(y as isize * pitch), w * 4);
                    row.copy_from_slice(src);
                }
            };
            if let Ok(b2d) = buffer.cast::<IMF2DBuffer>() {
                let (mut scan0, mut pitch) = (std::ptr::null_mut::<u8>(), 0i32);
                b2d.Lock2D(&mut scan0, &mut pitch).map_err(|e| friendly(&e))?;
                if pitch.unsigned_abs() as usize >= w * 4 {
                    copy(scan0 as *const u8, pitch as isize, &mut bgra);
                }
                let _ = b2d.Unlock2D();
            } else {
                let len = buffer.GetCurrentLength().map_err(|e| friendly(&e))?;
                let mut base: *mut u8 = std::ptr::null_mut();
                buffer.Lock(&mut base, None, None).map_err(|e| friendly(&e))?;
                let stride = self.stride as isize;
                if (len as usize) >= stride.unsigned_abs() * h && stride.unsigned_abs() >= w * 4 {
                    // A negative stride means bottom-up rows.
                    let scan0 = if stride < 0 { base.offset(-stride * (h as isize - 1)) } else { base };
                    copy(scan0 as *const u8, stride, &mut bgra);
                }
                let _ = buffer.Unlock();
            }
            Ok(Some(Picture { width: w, height: h, bgra, seq, cutout: false }))
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            let _ = self.source.Shutdown();
        }
    }
}

/// A running camera. Dropping it stops the camera.
pub struct Camera {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    latest: Arc<Mutex<Option<Arc<Picture>>>>,
    error: Arc<Mutex<Option<String>>>,
    pub name: String,
    /// Device id it was opened with (empty if Windows didn't say).
    pub id: String,
}

impl Camera {
    /// Opens the camera (`id` from [`list`], or the first one). Fails fast so
    /// the user gets a clear error before recording starts.
    pub fn start(id: Option<String>) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let latest: Arc<Mutex<Option<Arc<Picture>>>> = Arc::new(Mutex::new(None));
        let error = Arc::new(Mutex::new(None));
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<CameraInfo, String>>(1);

        let handle = std::thread::Builder::new()
            .name("rekko-camera".into())
            .spawn({
                let (stop, latest, error) = (stop.clone(), latest.clone(), error.clone());
                move || {
                    ensure_com();
                    let mut reader = match Reader::open(id.as_deref()) {
                        Ok((r, opened)) => {
                            let _ = init_tx.send(Ok(opened));
                            r
                        }
                        Err(e) => {
                            let _ = init_tx.send(Err(e));
                            return;
                        }
                    };
                    let mut seq = 0u64;
                    // Background blur or removal (Settings), applied to every
                    // picture so the bubble and the video both show it.
                    let mut blur = crate::blur::Blur::new();
                    while !stop.load(Ordering::SeqCst) {
                        match reader.next(seq + 1) {
                            Ok(Some(mut p)) => {
                                seq = p.seq;
                                let (w, h) = (p.width, p.height);
                                p.cutout = blur.process(&mut p.bgra, w, h, crate::blur::mode());
                                *latest.lock() = Some(Arc::new(p));
                            }
                            Ok(None) => {}
                            Err(e) => {
                                log::warn!("camera: {e}");
                                // No frozen face in the video: drop the bubble.
                                *latest.lock() = None;
                                *error.lock() = Some(e);
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Couldn't start the camera thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(opened)) => Ok(Self { stop, handle: Some(handle), latest, error, name: opened.name, id: opened.id }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(format!("Camera: {e}"))
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                Err("Camera: it took too long to start.".into())
            }
        }
    }

    pub fn latest(&self) -> Option<Arc<Picture>> {
        self.latest.lock().clone()
    }

    /// Set when the camera stopped during the recording.
    pub fn error(&self) -> Option<String> {
        self.error.lock().clone()
    }

    /// Still delivering pictures.
    pub fn is_running(&self) -> bool {
        self.error.lock().is_none() && self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            // A camera that stopped delivering can block a read forever:
            // wait a moment, then let the thread finish on its own.
            let deadline = Instant::now() + Duration::from_secs(2);
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
            }
            if h.is_finished() {
                let _ = h.join();
            }
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.halt();
    }
}

impl Device for Camera {
    fn alive(&self) -> bool {
        self.is_running()
    }
    fn resolved_id(&self) -> Option<&str> {
        (!self.id.is_empty()).then_some(self.id.as_str())
    }
}

static HUB: Hub<Camera> = Hub::new();

/// The running camera for `id` (`None` = the first camera), shared with
/// whoever already has it open (the preview or the recorder), or opened now.
/// It stops when the last `Arc` is dropped.
pub fn shared(id: Option<String>) -> Result<Arc<Camera>, String> {
    HUB.acquire(id, Camera::start)
}

/// The camera for `id` if it is already running; never opens it.
pub fn running(id: &Option<String>) -> Option<Arc<Camera>> {
    HUB.running(id)
}
