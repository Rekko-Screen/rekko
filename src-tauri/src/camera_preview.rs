//! Live camera preview for the main screen, before and during recording.
//!
//! `camera_preview_start` takes the shared camera (`camera::shared`, the same
//! one the recorder uses) and streams small RGBA frames (`camera_frame.rs`)
//! to the UI over a channel, about 15 per second. The UI acknowledges each
//! frame it draws (`camera_preview_ack`); at most two frames are in flight,
//! so a busy or hidden window never piles frames up. Status changes go over
//! the same channel as JSON: `{"error": "..."}` and `{"live": "<name>"}`.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::camera::{self, Camera};
use crate::camera_frame;

const MAX_W: usize = 320;
const MAX_H: usize = 320;
const FRAME_INTERVAL: Duration = Duration::from_millis(66);
/// Frames sent but not yet drawn by the UI.
const MAX_IN_FLIGHT: u32 = 2;

/// The running preview (one window, so one preview at a time).
static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);
/// Serialises start/stop so two starts never race for the camera.
static STARTING: Mutex<()> = Mutex::new(());
static NEXT_ID: AtomicU32 = AtomicU32::new(1);
static NEXT_FRAME: AtomicU32 = AtomicU32::new(1);

struct Preview {
    id: u32,
    stop: Arc<AtomicBool>,
    /// Newest frame id the UI has drawn.
    acked: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The thread only sleeps briefly between frames, so this is quick;
        // joining makes sure the camera is released before anyone reopens it.
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[derive(Serialize)]
pub struct PreviewStarted {
    /// Pass to `camera_preview_stop`.
    id: u32,
    /// Camera name.
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Note<'a> {
    Error(&'a str),
    Live(&'a str),
}

fn note(channel: &Channel<InvokeResponseBody>, n: Note) {
    if let Ok(json) = serde_json::to_string(&n) {
        let _ = channel.send(InvokeResponseBody::Json(json));
    }
}

fn stream(
    mut cam: Arc<Camera>,
    key: Option<String>,
    channel: Channel<InvokeResponseBody>,
    stop: Arc<AtomicBool>,
    acked: Arc<AtomicU32>,
) {
    let mut sent = acked.load(Ordering::SeqCst);
    let mut last_seq = 0u64;
    let mut last_send = Instant::now().checked_sub(FRAME_INTERVAL).unwrap_or_else(Instant::now);
    let mut failed = false;
    while !stop.load(Ordering::SeqCst) {
        if let Some(err) = cam.error() {
            if !failed {
                failed = true;
                note(&channel, Note::Error(&err));
            }
            // The recorder may reopen the camera (a new recording): follow it.
            if let Some(again) = camera::running(&key).filter(|c| !Arc::ptr_eq(c, &cam)) {
                cam = again;
                failed = false;
                last_seq = 0;
                note(&channel, Note::Live(&cam.name));
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let wait = FRAME_INTERVAL.saturating_sub(last_send.elapsed());
        if !wait.is_zero() {
            std::thread::sleep(wait.min(Duration::from_millis(20)));
            continue;
        }
        let in_flight = sent.wrapping_sub(acked.load(Ordering::SeqCst));
        let picture = cam.latest().filter(|p| p.seq != last_seq);
        let Some(p) = picture.filter(|_| in_flight < MAX_IN_FLIGHT) else {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        last_seq = p.seq;
        let id = NEXT_FRAME.fetch_add(1, Ordering::SeqCst);
        let Some(frame) = camera_frame::encode(&p.bgra, p.width * 4, p.width, p.height, MAX_W, MAX_H, id) else {
            continue;
        };
        if let Err(e) = channel.send(InvokeResponseBody::Raw(frame)) {
            log::warn!("camera preview: {e}");
            break;
        }
        sent = id;
        last_send = Instant::now();
    }
    // `cam` drops here: the camera stops unless a recording still uses it.
}

fn start(device: Option<String>, channel: Channel<InvokeResponseBody>) -> Result<PreviewStarted, String> {
    let _serial = STARTING.lock();
    // Release the previous preview first (it may hold another camera).
    let old = PREVIEW.lock().take();
    drop(old);
    let cam = camera::shared(device.clone())?;
    let name = cam.name.clone();
    let id = NEXT_ID.fetch_add(1, Ordering::SeqCst);
    let stop = Arc::new(AtomicBool::new(false));
    // Frame ids keep counting across previews, so a late ack is harmless.
    let acked = Arc::new(AtomicU32::new(NEXT_FRAME.load(Ordering::SeqCst).wrapping_sub(1)));
    let thread = std::thread::Builder::new()
        .name("rekko-camera-preview".into())
        .spawn({
            let (stop, acked) = (stop.clone(), acked.clone());
            move || stream(cam, device, channel, stop, acked)
        })
        .map_err(|e| format!("Couldn't start the camera preview: {e}"))?;
    *PREVIEW.lock() = Some(Preview { id, stop, acked, thread: Some(thread) });
    log::info!("camera preview started: {name}");
    Ok(PreviewStarted { id, name })
}

/// Starts the live preview of `device` (`null` = the first camera), replacing
/// any running preview. Frames and status notes arrive on `channel`.
#[tauri::command]
pub async fn camera_preview_start(
    device: Option<String>,
    channel: Channel<InvokeResponseBody>,
) -> Result<PreviewStarted, String> {
    tauri::async_runtime::spawn_blocking(move || start(device, channel)).await.map_err(|e| e.to_string())?
}

/// Stops the preview `id` (any preview when `id` is null). A stop for a
/// preview that was already replaced does nothing.
#[tauri::command]
pub async fn camera_preview_stop(id: Option<u32>) {
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let _serial = STARTING.lock();
        let old = {
            let mut slot = PREVIEW.lock();
            if id.is_none() || slot.as_ref().map(|p| p.id) == id {
                slot.take()
            } else {
                None
            }
        };
        if old.is_some() {
            log::info!("camera preview stopped");
        }
        drop(old);
    })
    .await;
}

/// The UI drew frame `frame`: the preview may send more.
#[tauri::command]
pub fn camera_preview_ack(frame: u32) {
    if let Some(p) = PREVIEW.lock().as_ref() {
        // Ids only grow (wrapping after years of frames: ignore that case).
        let acked = p.acked.load(Ordering::SeqCst);
        if frame.wrapping_sub(acked) < u32::MAX / 2 {
            p.acked.store(frame, Ordering::SeqCst);
        }
    }
}

/// Releases the camera when the app quits.
pub fn shutdown() {
    let old = PREVIEW.lock().take();
    drop(old);
}
