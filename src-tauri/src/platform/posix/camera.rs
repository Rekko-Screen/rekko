//! Cameras on Linux and macOS, for the camera bubble. Rekko's own FFmpeg
//! (`rekko-ffmpeg`) opens the camera (Video4Linux on Linux, AVFoundation on
//! macOS) and hands over its pictures as BGRA, so no other library is needed.
//! A background thread keeps the newest picture; the recorder blends it into
//! each frame as a round tile (`overlay.rs`) and the on-screen bubble
//! (`camera_bubble.rs`) shows it. Both share one running camera through
//! [`shared`], as on Windows.

use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;

use crate::camera_hub::{Device, Hub};
use crate::platform::posix::ffmpeg;

/// Largest camera picture Rekko keeps: the bubble is small, so 720p is plenty.
const MAX_WIDTH: u32 = 1280;

#[derive(Serialize, Clone, Debug)]
pub struct CameraInfo {
    /// Linux: the device file (`/dev/video0`). macOS: the camera's name.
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

// ---------------------------------------------------------------------------
// Listing
// ---------------------------------------------------------------------------

/// `REKKO_TEST_CAMERA` set: one made-up camera that FFmpeg draws (moving
/// test pictures), so the camera can be tested where there is none (CI).
fn test_camera() -> bool {
    std::env::var_os("REKKO_TEST_CAMERA").is_some()
}
const TEST_ID: &str = "rekko-test-camera";

/// Cameras connected to this computer.
pub fn list() -> Vec<CameraInfo> {
    if test_camera() {
        return vec![CameraInfo { id: TEST_ID.into(), name: "Test camera".into() }];
    }
    let found = list_os();
    log::info!("cameras: {:?}", found.iter().map(|c| c.name.as_str()).collect::<Vec<_>>());
    found
}

/// Video4Linux devices that take pictures. A camera often has two device
/// files (pictures and metadata); only the first of each (`index` 0) is one.
#[cfg(target_os = "linux")]
fn list_os() -> Vec<CameraInfo> {
    let Ok(dir) = std::fs::read_dir("/sys/class/video4linux") else { return Vec::new() };
    let mut found: Vec<(u32, CameraInfo)> = dir
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let node = e.file_name().to_string_lossy().into_owned();
            let n: u32 = node.strip_prefix("video")?.parse().ok()?;
            let read = |f: &str| std::fs::read_to_string(e.path().join(f)).ok().map(|s| s.trim().to_string());
            if read("index").is_some_and(|i| i != "0") {
                return None;
            }
            let name = read("name").filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Camera {}", n + 1));
            Some((n, CameraInfo { id: format!("/dev/{node}"), name }))
        })
        .collect();
    found.sort_by_key(|(n, _)| *n);
    found.into_iter().map(|(_, c)| c).collect()
}

/// AVFoundation's cameras, as FFmpeg lists them (screens are left out).
#[cfg(target_os = "macos")]
fn list_os() -> Vec<CameraInfo> {
    let Ok(mut cmd) = ffmpeg::command() else { return Vec::new() };
    let out = cmd
        .args(["-loglevel", "info", "-f", "avfoundation", "-list_devices", "true", "-i", ""])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output();
    let Ok(out) = out else { return Vec::new() };
    parse_avfoundation_list(&String::from_utf8_lossy(&out.stderr))
}

/// The video devices in FFmpeg's `-list_devices` answer for AVFoundation.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_avfoundation_list(text: &str) -> Vec<CameraInfo> {
    let mut video = false;
    let mut found = Vec::new();
    for line in text.lines() {
        if line.contains("AVFoundation video devices") {
            video = true;
            continue;
        }
        if line.contains("AVFoundation audio devices") {
            break;
        }
        if !video {
            continue;
        }
        // "[AVFoundation indev @ 0x…] [0] FaceTime HD Camera"
        let Some(rest) = line.split_once("] [").map(|(_, r)| r) else { continue };
        let Some((_, name)) = rest.split_once("] ") else { continue };
        let name = name.trim();
        if name.is_empty() || name.starts_with("Capture screen") {
            continue;
        }
        found.push(CameraInfo { id: name.to_string(), name: name.to_string() });
    }
    found
}

// ---------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------

/// The ways to open a camera, tried in order: a good mode first, then
/// whatever the camera offers by itself.
fn open_tries(device: &str) -> Vec<Vec<String>> {
    let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
    if device == TEST_ID {
        return vec![s(&["-re", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30"])];
    }
    if cfg!(target_os = "macos") {
        let input = format!("{device}:none");
        vec![
            [s(&["-f", "avfoundation", "-framerate", "30", "-video_size", "1280x720", "-i"]), vec![input.clone()]].concat(),
            [s(&["-f", "avfoundation", "-framerate", "30", "-i"]), vec![input.clone()]].concat(),
            [s(&["-f", "avfoundation", "-framerate", "15", "-i"]), vec![input]].concat(),
        ]
    } else {
        vec![
            // Most webcams send 720p at 30 fps only as MJPEG.
            [s(&["-f", "v4l2", "-input_format", "mjpeg", "-framerate", "30", "-video_size", "1280x720", "-i"]), vec![device.into()]]
                .concat(),
            [s(&["-f", "v4l2", "-framerate", "30", "-i"]), vec![device.into()]].concat(),
            [s(&["-f", "v4l2", "-i"]), vec![device.into()]].concat(),
        ]
    }
}

/// A running FFmpeg that reads the camera, and the size of its pictures.
struct Reader {
    child: Child,
    out: std::process::ChildStdout,
    width: usize,
    height: usize,
    /// FFmpeg's last error line, for the message when the camera stops.
    errors: Arc<Mutex<String>>,
}

impl Reader {
    fn open(device: &str) -> Result<Reader, String> {
        let mut last = String::from("it didn't start");
        for input in open_tries(device) {
            match Self::start(&input) {
                Ok(r) => return Ok(r),
                Err(e) => {
                    log::info!("camera: {device} didn't open with {input:?}: {e}");
                    last = e;
                }
            }
        }
        Err(last)
    }

    fn start(input: &[String]) -> Result<Reader, String> {
        let mut cmd = ffmpeg::command()?;
        // "info" so FFmpeg says the size of the pictures it sends.
        cmd.args(["-loglevel", "info", "-probesize", "32", "-analyzeduration", "0", "-fflags", "nobuffer"]);
        cmd.args(input);
        cmd.args(["-map", "0:v:0", "-an", "-vf"]);
        cmd.arg(format!("scale=w='min({MAX_WIDTH},iw)':h=-2:flags=bilinear,format=bgra"));
        cmd.args(["-f", "rawvideo", "pipe:1"]);
        cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("couldn't start FFmpeg: {e}"))?;
        let out = child.stdout.take().ok_or("no camera output")?;
        let err = child.stderr.take().ok_or("no camera messages")?;
        let errors = Arc::new(Mutex::new(String::new()));
        let (size_tx, size_rx) = mpsc::sync_channel::<(usize, usize)>(1);
        {
            let errors = errors.clone();
            std::thread::Builder::new()
                .name("rekko-camera-log".into())
                .spawn(move || {
                    let mut sent = false;
                    let mut output = false;
                    for line in BufReader::new(err).lines().map_while(Result::ok) {
                        if line.starts_with("Output #0") {
                            output = true;
                        }
                        if output && !sent {
                            if let Some(size) = picture_size(&line) {
                                let _ = size_tx.try_send(size);
                                sent = true;
                            }
                        }
                        let low = line.to_ascii_lowercase();
                        if ["error", "not supported", "denied", "busy", "not authorized", "cannot"].iter().any(|w| low.contains(w)) {
                            let mut e = errors.lock();
                            e.clear();
                            e.push_str(line.trim());
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
        }
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Ok((width, height)) = size_rx.recv_timeout(Duration::from_millis(100)) {
                return Ok(Reader { child, out, width, height, errors });
            }
            if let Ok(Some(_)) = child.try_wait() {
                // The log thread may still hold the last line: give it a moment.
                std::thread::sleep(Duration::from_millis(50));
                let e = errors.lock().clone();
                return Err(if e.is_empty() { "the camera didn't open".into() } else { e });
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err("it took too long to start".into());
            }
        }
    }

    /// The next picture, waiting for it.
    fn next(&mut self, buf: &mut Vec<u8>) -> Result<(), String> {
        buf.resize(self.width * self.height * 4, 0);
        self.out.read_exact(buf).map_err(|_| {
            let e = self.errors.lock().clone();
            if e.is_empty() {
                "the camera stopped".to_string()
            } else {
                format!("the camera stopped ({})", ffmpeg::tail(&e))
            }
        })
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The `W×H` of a video stream line in FFmpeg's log, as in
/// "Stream #0:0: Video: rawvideo (BGRA / 0x41524742), bgra, 1280x720, …".
fn picture_size(line: &str) -> Option<(usize, usize)> {
    if !line.contains("Video:") {
        return None;
    }
    line.split([',', ' ', '[', ']'])
        .filter_map(|t| {
            let (w, h) = t.split_once('x')?;
            let (w, h) = (w.parse::<usize>().ok()?, h.parse::<usize>().ok()?);
            (w >= 16 && h >= 16 && w <= 8192 && h <= 8192).then_some((w, h))
        })
        .next()
}

// ---------------------------------------------------------------------------
// The running camera
// ---------------------------------------------------------------------------

/// A running camera. Dropping it stops the camera.
pub struct Camera {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    latest: Arc<Mutex<Option<Arc<Picture>>>>,
    error: Arc<Mutex<Option<String>>>,
    pub name: String,
    pub id: String,
}

/// The camera for `id`, or the first one.
fn pick(id: Option<&str>) -> Result<CameraInfo, String> {
    let all = list();
    if let Some(id) = id {
        if let Some(c) = all.iter().find(|c| c.id == id) {
            return Ok(c.clone());
        }
    }
    all.into_iter().next().ok_or_else(|| "No camera found.".to_string())
}

impl Camera {
    /// Opens the camera (`id` from [`list`], or the first one). Fails fast so
    /// the user gets a clear error before recording starts.
    pub fn start(id: Option<String>) -> Result<Self, String> {
        let info = pick(id.as_deref()).map_err(|e| format!("Camera: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let latest: Arc<Mutex<Option<Arc<Picture>>>> = Arc::new(Mutex::new(None));
        let error = Arc::new(Mutex::new(None));
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let handle = std::thread::Builder::new()
            .name("rekko-camera".into())
            .spawn({
                let (stop, latest, error, device) = (stop.clone(), latest.clone(), error.clone(), info.id.clone());
                move || {
                    let mut reader = match Reader::open(&device) {
                        Ok(r) => {
                            log::info!("camera {device}: {}x{}", r.width, r.height);
                            let _ = init_tx.send(Ok(()));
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
                    let mut buf = Vec::new();
                    while !stop.load(Ordering::SeqCst) {
                        match reader.next(&mut buf) {
                            Ok(()) => {
                                seq += 1;
                                let (w, h) = (reader.width, reader.height);
                                let mut bgra = std::mem::take(&mut buf);
                                let cutout = blur.process(&mut bgra, w, h, crate::blur::mode());
                                *latest.lock() = Some(Arc::new(Picture { width: w, height: h, bgra, seq, cutout }));
                            }
                            Err(e) => {
                                if !stop.load(Ordering::SeqCst) {
                                    log::warn!("camera: {e}");
                                    *latest.lock() = None;
                                    *error.lock() = Some(e);
                                }
                                break;
                            }
                        }
                    }
                }
            })
            .map_err(|e| format!("Couldn't start the camera thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(())) => Ok(Self { stop, handle: Some(handle), latest, error, name: info.name, id: info.id }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(format!("Camera: {}", explain(&e)))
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
}

/// FFmpeg's words, said for the user.
fn explain(e: &str) -> String {
    let low = e.to_ascii_lowercase();
    if low.contains("busy") {
        "another app is using it. Close that app and try again.".into()
    } else if low.contains("denied") || low.contains("not authorized") || low.contains("permission") {
        if cfg!(target_os = "macos") {
            "Rekko isn't allowed to use it. Allow Rekko in System Settings → Privacy & Security → Camera, then try again.".into()
        } else {
            "Rekko isn't allowed to use it (on most systems, your user must be in the \"video\" group).".into()
        }
    } else {
        e.to_string()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            // The thread waits for FFmpeg's next picture: it ends at the next
            // one, or when FFmpeg stops. Don't hold up the caller for long.
            let deadline = Instant::now() + Duration::from_millis(500);
            while !h.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if h.is_finished() {
                let _ = h.join();
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_picture_size_from_ffmpeg() {
        let line = "  Stream #0:0: Video: rawvideo (BGRA / 0x41524742), bgra(pc, gbr/unknown/unknown, progressive), 1280x720 [SAR 1:1 DAR 16:9], q=2-31, 884736 kb/s, 30 fps";
        assert_eq!(picture_size(line), Some((1280, 720)));
        assert_eq!(picture_size("  Stream #0:0: Audio: pcm_s16le, 48000 Hz"), None);
        assert_eq!(picture_size("Output #0, rawvideo, to 'pipe:1':"), None);
    }

    #[test]
    fn lists_avfoundation_cameras_but_not_screens() {
        let text = "[AVFoundation indev @ 0x7f8] AVFoundation video devices:\n\
            [AVFoundation indev @ 0x7f8] [0] FaceTime HD Camera\n\
            [AVFoundation indev @ 0x7f8] [1] OBS Virtual Camera\n\
            [AVFoundation indev @ 0x7f8] [2] Capture screen 0\n\
            [AVFoundation indev @ 0x7f8] AVFoundation audio devices:\n\
            [AVFoundation indev @ 0x7f8] [0] MacBook Pro Microphone\n";
        let names: Vec<String> = parse_avfoundation_list(text).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["FaceTime HD Camera", "OBS Virtual Camera"]);
    }
}
