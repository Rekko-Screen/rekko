//! Audio capture for recordings: microphone, system sound, or both mixed,
//! plus the live level preview shown before recording.
//!
//! * System sound uses WASAPI loopback (cpal does this automatically when an
//!   *output* device is opened as an input stream).
//! * Microphone uses the default input device, downmixed to mono (all
//!   capsules of a microphone array averaged) and sent to both sides.
//!
//! Every device is resampled to 48 kHz with a band-limited filter and placed
//! on a wall-clock timeline that starts with the video. Each packet carries
//! the time it was captured (WASAPI's QPC timestamp), so every device lands
//! on the timeline where it belongs. A device's own clock always runs a bit
//! fast or slow; instead of inserting silence (crackles) or throwing packets
//! away (clicks) when its queue runs dry or overflows, the resampling ratio is
//! nudged by up to ±0.5 % to follow it ([`dsp::DriftControl`]).
//!
//! Output runs a fixed 100 ms behind real time so every device's packets
//! have arrived before they are mixed. A source that delivers nothing
//! (loopback while nothing plays) simply contributes silence, so the audio
//! track is always continuous. The mix goes through a look-ahead limiter
//! (no clipping when the microphone and system sound add up) and is rounded
//! to 16 bits with dither.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, InputStreamTimestamp, SampleFormat, SizedSample};
use parking_lot::Mutex;
use serde::Serialize;

use crate::dsp::{self, DcBlocker, DriftControl, Limiter, MicEnhancer, Quantizer, Resampler, LIMITER_DELAY};
use crate::voice::{self, VoiceChain, VoiceSettings};
use crate::recorder::{ensure_com, Shared};

pub const OUT_RATE: u32 = dsp::RATE;

/// Output lags the wall clock by this much (frames) so packets can arrive.
const LATENCY_FRAMES: u64 = (OUT_RATE / 10) as u64; // 100 ms
/// A source this far off the timeline (seconds) is put back at once (silence
/// inserted or old audio dropped): only after a device stalled or when a
/// source starts. Smaller errors are steered away by drift control.
const RESYNC_SECS: f64 = 0.03;
/// A gap this long in a device's packets restarts its resampler.
const GAP_SECS: f64 = 0.05;
/// A device that sent nothing for this long is idle (loopback while nothing
/// plays): its queue runs dry and it is put back on time when it returns.
const IDLE_AFTER: Duration = Duration::from_millis(100);
/// While nothing is being written, keep at most this much audio (frames).
const IDLE_KEEP_FRAMES: usize = (OUT_RATE / 4) as usize;
const PUMP_TICK: Duration = Duration::from_millis(10);
/// Never wait longer than this for a microphone to start.
const WARMUP_LIMIT: Duration = Duration::from_secs(4);
/// A microphone that sent no real sound for this long (only digital silence,
/// or nothing at all) is reported, and opened again once.
const SILENT_AFTER: Duration = Duration::from_secs(3);
/// Open a silent microphone again after this long, once per switch-on.
const REOPEN_AFTER: Duration = Duration::from_secs(6);

#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct AudioSel {
    pub mic: bool,
    pub system: bool,
    /// Microphone clean-up: rumble filter, noise reduction, level control
    /// (before 0.21; the UI no longer sends it).
    #[serde(default)]
    pub enhance: bool,
    /// Background noise removal and steady voice level (0.26).
    #[serde(default)]
    pub voice: VoiceSettings,
}

impl AudioSel {
    pub fn any(&self) -> bool {
        self.mic || self.system
    }
}

#[derive(Serialize, Default, Clone)]
pub struct AudioDevices {
    pub mic: Option<String>,
    pub system: Option<String>,
}

fn device_name(d: &cpal::Device) -> String {
    d.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Audio device".into())
}

/// The sound system and its "system sound" device: per system, in
/// `platform/*/sound.rs`.
use crate::platform::sound::{host, system_config, system_device};

/// Names of the default microphone and playback device (for the UI).
pub fn default_devices() -> AudioDevices {
    let host = host();
    AudioDevices {
        mic: host.default_input_device().map(|d| device_name(&d)),
        system: system_device(&host).and_then(|_| host.default_output_device()).map(|d| device_name(&d)),
    }
}

/// Peak levels (0..1) of the sources, for the meters in the UI.
pub struct Levels {
    pub mic: AtomicU32,
    pub system: AtomicU32,
}

impl Default for Levels {
    fn default() -> Self {
        Self::new()
    }
}

impl Levels {
    pub const fn new() -> Self {
        Self { mic: AtomicU32::new(0), system: AtomicU32::new(0) }
    }

    pub fn get(a: &AtomicU32) -> f32 {
        f32::from_bits(a.load(Ordering::Relaxed))
    }

    fn slot(&self, kind: Kind) -> &AtomicU32 {
        match kind {
            Kind::Mic => &self.mic,
            Kind::System => &self.system,
        }
    }

    fn set(&self, kind: Kind, v: f32) {
        self.slot(kind).store(v.to_bits(), Ordering::Relaxed);
    }
}

// ---------------------------------------------------------------------------
// Live levels (recording or preview)
// ---------------------------------------------------------------------------

/// Levels of the running recording's devices.
static RECORDING_LEVELS: Levels = Levels::new();
/// Levels of the preview's devices.
static PREVIEW_LEVELS: Levels = Levels::new();
/// How many recordings hold the microphone / system sound open. While one
/// does, the preview closes that device and shows the recording's levels.
static RECORDING_MIC: AtomicUsize = AtomicUsize::new(0);
static RECORDING_SYSTEM: AtomicUsize = AtomicUsize::new(0);

fn recording_count(kind: Kind) -> &'static AtomicUsize {
    match kind {
        Kind::Mic => &RECORDING_MIC,
        Kind::System => &RECORDING_SYSTEM,
    }
}

/// Marks a recording's devices as in use for as long as it lives.
struct Claim(AudioSel);

impl Claim {
    fn new(sel: AudioSel) -> Self {
        for kind in Kind::selected(sel) {
            recording_count(kind).fetch_add(1, Ordering::SeqCst);
        }
        Self(sel)
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        for kind in Kind::selected(self.0) {
            RECORDING_LEVELS.set(kind, 0.0);
            recording_count(kind).fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// Live input levels (0..1) for the UI.
#[derive(Serialize, Clone, Default, Debug)]
pub struct LiveLevels {
    pub mic: f32,
    pub system: f32,
    /// The microphone is not starting up any more (false while it starts).
    pub mic_ready: bool,
    /// "off", "starting", "ok", "silent" (only digital silence comes in:
    /// muted), "nodata" (nothing comes in) or "error" (see `mic_error`).
    pub mic_state: &'static str,
    pub mic_error: Option<String>,
}

/// What the preview knows about the microphone it holds.
#[derive(Clone, Debug, PartialEq)]
enum MicState {
    Off,
    Starting,
    Ok,
    Silent,
    NoData,
    Error(String),
}

static MIC_STATE: Mutex<MicState> = Mutex::new(MicState::Off);

fn set_mic_state(state: MicState) {
    let mut cur = MIC_STATE.lock();
    if *cur != state {
        match &state {
            MicState::Silent => log::warn!("microphone: only digital silence comes in (muted, or blocked by Windows privacy settings)"),
            MicState::NoData => log::warn!("microphone: no audio packets arrive"),
            MicState::Error(e) => log::warn!("microphone: {e}"),
            _ => log::info!("microphone: {state:?}"),
        }
        *cur = state;
    }
}

/// The recording's levels for the devices it records, the preview's for the
/// others. Same meter (peak with a 20 %-per-10 ms fall) in both.
pub fn live_levels() -> LiveLevels {
    let pick = |kind: Kind| {
        let from = if recording_count(kind).load(Ordering::SeqCst) > 0 { &RECORDING_LEVELS } else { &PREVIEW_LEVELS };
        Levels::get(from.slot(kind))
    };
    let held = recording_count(Kind::Mic).load(Ordering::SeqCst) > 0;
    let state = if held { MicState::Ok } else { MIC_STATE.lock().clone() };
    let (mic_state, mic_error) = match state {
        MicState::Off => ("off", None),
        MicState::Starting => ("starting", None),
        MicState::Ok => ("ok", None),
        MicState::Silent => ("silent", None),
        MicState::NoData => ("nodata", None),
        MicState::Error(e) => ("error", Some(e)),
    };
    LiveLevels { mic: pick(Kind::Mic), system: pick(Kind::System), mic_ready: mic_state != "starting", mic_state, mic_error }
}

/// Keeps the microphone and/or system sound open for the meters (`false`
/// for both closes them). Devices a recording already holds are not opened
/// twice: their levels come from the recording.
pub fn set_preview(mic: bool, system: bool) {
    let mut slot = PREVIEW.lock();
    if mic || system {
        if slot.is_none() {
            match Preview::start() {
                Ok(p) => *slot = Some(p),
                Err(e) => {
                    log::warn!("level preview: {e}");
                    return;
                }
            }
        }
        if let Some(p) = slot.as_ref() {
            p.ctl.mic.store(mic, Ordering::SeqCst);
            p.ctl.system.store(system, Ordering::SeqCst);
        }
    } else if let Some(p) = slot.take() {
        drop(slot);
        p.stop();
    }
}

static PREVIEW: Mutex<Option<Preview>> = Mutex::new(None);

// ---------------------------------------------------------------------------
// Microphone test (Settings → Audio)
// ---------------------------------------------------------------------------

/// What the preview hears from the microphone, kept for the test.
struct MicTap {
    secs: f32,
    rate: u32,
    want: usize,
    samples: Vec<f32>,
}

static MIC_TAP: Mutex<Option<MicTap>> = Mutex::new(None);
/// Never used: system sound has no test (keeps the preview loop simple).
static MIC_NO_TAP: Mutex<Option<MicTap>> = Mutex::new(None);

/// The test's two recordings and what they measured.
#[derive(Serialize, Clone)]
pub struct MicTest {
    pub before: String,
    pub after: String,
    /// Room noise and voice (dBFS) before and after the clean-up.
    pub room_before: f32,
    pub room_after: f32,
    pub voice_before: f32,
    pub voice_after: f32,
}

/// Records `secs` of the microphone as the meter hears it (the microphone
/// switch must be on), then saves it as it is and cleaned up with `voice`,
/// as two WAV files in `dir`.
pub fn mic_test(secs: f32, voice: VoiceSettings, dir: &std::path::Path) -> Result<MicTest, String> {
    if recording_count(Kind::Mic).load(Ordering::SeqCst) > 0 {
        return Err("Stop the recording first.".into());
    }
    if !PREVIEW.lock().as_ref().is_some_and(|p| p.ctl.wants(Kind::Mic)) {
        return Err("Turn on the microphone first.".into());
    }
    let secs = secs.clamp(2.0, 15.0);
    *MIC_TAP.lock() = Some(MicTap { secs, rate: 0, want: usize::MAX, samples: Vec::new() });
    let started = Instant::now();
    let taken = loop {
        thread::sleep(Duration::from_millis(50));
        let done = MIC_TAP.lock().as_ref().is_some_and(|t| t.rate > 0 && t.samples.len() >= t.want);
        if done || started.elapsed() > Duration::from_secs_f32(secs + 4.0) {
            break MIC_TAP.lock().take();
        }
    };
    let tap = taken.filter(|t| t.rate > 0 && t.samples.len() >= t.want / 2).ok_or("No sound came from the microphone.")?;

    let mut raw = Vec::with_capacity((secs * OUT_RATE as f32) as usize + 1024);
    Resampler::new(tap.rate, OUT_RATE, 1).process(&tap.samples, 0.0, &mut raw);
    let mut dc = DcBlocker::new(OUT_RATE);
    raw.iter_mut().for_each(|v| *v = dc.tick(*v));
    let mut clean = voice::clean_copy(&raw, voice);
    voice::safe_peak(&mut clean);
    let (room_before, voice_before) = voice::room_and_voice_db(&raw);
    let (room_after, voice_after) = voice::room_and_voice_db(&clean);

    std::fs::create_dir_all(dir).map_err(|e| format!("Can't save the test: {e}"))?;
    // Older tests go; a new name each time so the player doesn't replay the old one.
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let stamp = chrono::Local::now().format("%H%M%S%3f");
    let before = dir.join(format!("before-{stamp}.wav"));
    let after = dir.join(format!("after-{stamp}.wav"));
    std::fs::write(&before, voice::wav_bytes(&raw)).map_err(|e| format!("Can't save the test: {e}"))?;
    std::fs::write(&after, voice::wav_bytes(&clean)).map_err(|e| format!("Can't save the test: {e}"))?;
    log::info!(
        "microphone test ({}): room {room_before:.0} -> {room_after:.0} dBFS, voice {voice_before:.0} -> {voice_after:.0} dBFS",
        voice.describe()
    );
    Ok(MicTest {
        before: before.to_string_lossy().into_owned(),
        after: after.to_string_lossy().into_owned(),
        room_before,
        room_after,
        voice_before,
        voice_after,
    })
}

struct PreviewCtl {
    mic: AtomicBool,
    system: AtomicBool,
    stop: AtomicBool,
}

impl PreviewCtl {
    fn wants(&self, kind: Kind) -> bool {
        match kind {
            Kind::Mic => self.mic.load(Ordering::SeqCst),
            Kind::System => self.system.load(Ordering::SeqCst),
        }
    }
}

struct Preview {
    ctl: Arc<PreviewCtl>,
    handle: JoinHandle<()>,
}

impl Preview {
    fn start() -> Result<Self, String> {
        let ctl = Arc::new(PreviewCtl {
            mic: AtomicBool::new(false),
            system: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });
        let thread_ctl = ctl.clone();
        let handle = thread::Builder::new()
            .name("rekko-levels".into())
            .spawn(move || preview_thread(thread_ctl))
            .map_err(|e| format!("couldn't start: {e}"))?;
        Ok(Self { ctl, handle })
    }

    fn stop(self) {
        self.ctl.stop.store(true, Ordering::SeqCst);
        let _ = self.handle.join();
    }
}

/// A device kept open from the moment its switch is turned on, for the
/// meter and then for the recording, which takes it over instead of opening
/// it again: many microphones need a second or two after opening before they
/// deliver sound, and that would cut the start of the recording.
struct OpenDevice {
    _stream: cpal::Stream,
    rx: Receiver<Chunk>,
    rate: u32,
    name: String,
    dead: Arc<AtomicBool>,
    opened: Instant,
    /// When the last packet arrived.
    last_packet: Option<Instant>,
    /// When real sound last arrived (not the digital silence of a starting
    /// or muted device: a working microphone is never exactly silent).
    last_heard: Option<Instant>,
    level: f32,
}

impl OpenDevice {
    fn open(kind: Kind) -> Result<Self, String> {
        // Bounded queue: ~2 s of 10 ms packets.
        let (tx, rx) = mpsc::sync_channel(256);
        let dead = Arc::new(AtomicBool::new(false));
        let (stream, rate, name) = open_stream(kind, tx, Some(dead.clone()))?;
        Ok(Self { _stream: stream, rx, rate, name, dead, opened: Instant::now(), last_packet: None, last_heard: None, level: 0.0 })
    }

    fn dead(&self) -> bool {
        self.dead.load(Ordering::SeqCst)
    }

    /// Notes a packet for `ready`.
    fn note(&mut self, data: &[f32]) {
        let now = Instant::now();
        self.last_packet = Some(now);
        if data.iter().any(|v| v.abs() > 1e-7) {
            self.last_heard = Some(now);
        }
    }

    /// The device delivers sound. Only the microphone has to start up;
    /// system sound sends nothing at all while nothing plays.
    fn ready(&self, kind: Kind) -> bool {
        kind == Kind::System || self.last_heard.is_some() || self.opened.elapsed() >= WARMUP_LIMIT
    }

    /// How the microphone is doing.
    fn mic_state(&self) -> MicState {
        let quiet_since = self.last_heard.unwrap_or(self.opened);
        if quiet_since.elapsed() < SILENT_AFTER && self.last_heard.is_some() {
            MicState::Ok
        } else if self.last_heard.is_none() && self.opened.elapsed() < WARMUP_LIMIT {
            MicState::Starting
        } else if self.last_packet.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            MicState::Silent
        } else {
            MicState::NoData
        }
    }
}

static OPEN_MIC: Mutex<Option<OpenDevice>> = Mutex::new(None);
static OPEN_SYSTEM: Mutex<Option<OpenDevice>> = Mutex::new(None);

fn open_slot(kind: Kind) -> &'static Mutex<Option<OpenDevice>> {
    match kind {
        Kind::Mic => &OPEN_MIC,
        Kind::System => &OPEN_SYSTEM,
    }
}

/// A recording hands its device back for the meter when it ends, if the
/// switch is still on, so it doesn't have to start up again.
fn hand_back(kind: Kind, dev: OpenDevice) {
    if dev.dead() {
        return;
    }
    let preview = PREVIEW.lock();
    if preview.as_ref().is_some_and(|p| p.ctl.wants(kind)) {
        *open_slot(kind).lock() = Some(dev);
    }
}

fn preview_thread(ctl: Arc<PreviewCtl>) {
    ensure_com();
    let mut retry_at: [Option<Instant>; 2] = [None, None];
    // The silent microphone was opened again since it was switched on.
    let mut reopened = false;
    while !ctl.stop.load(Ordering::SeqCst) {
        thread::sleep(PUMP_TICK);
        for (i, kind) in [Kind::Mic, Kind::System].into_iter().enumerate() {
            let held = recording_count(kind).load(Ordering::SeqCst) > 0;
            let wants = ctl.wants(kind);
            let need_open = {
                let mut slot = open_slot(kind).lock();
                if slot.as_ref().is_some_and(OpenDevice::dead) {
                    // Unplugged: try again in a moment (maybe another default).
                    *slot = None;
                    retry_at[i] = Some(Instant::now() + Duration::from_secs(2));
                }
                if !wants {
                    *slot = None;
                    retry_at[i] = None;
                    if kind == Kind::Mic {
                        reopened = false;
                    }
                }
                wants && !held && slot.is_none() && retry_at[i].is_none_or(|t| Instant::now() >= t)
            };
            // Opening can take a while: not under the lock the recording
            // takes the device from.
            if need_open {
                match OpenDevice::open(kind) {
                    Ok(dev) => {
                        let mut slot = open_slot(kind).lock();
                        if slot.is_none() && recording_count(kind).load(Ordering::SeqCst) == 0 {
                            *slot = Some(dev);
                        }
                        retry_at[i] = None;
                    }
                    Err(e) => {
                        if kind == Kind::Mic {
                            set_mic_state(MicState::Error(e));
                        } else if retry_at[i].is_none() {
                            log::warn!("level preview: {e}");
                        }
                        retry_at[i] = Some(Instant::now() + Duration::from_secs(3));
                    }
                }
            }
            let mut slot = open_slot(kind).lock();
            // While a recording holds the device, its levels come from there.
            let level = match slot.as_mut().filter(|_| !held) {
                Some(dev) => {
                    let mut peak = 0f32;
                    let mut tap = if kind == Kind::Mic { MIC_TAP.lock() } else { MIC_NO_TAP.lock() };
                    while let Ok(c) = dev.rx.try_recv() {
                        dev.note(&c.data);
                        peak = peak.max(dsp::peak(&c.data));
                        // The test starts with the first real sound, not the
                        // silence of a microphone that is still starting.
                        let heard = c.data.iter().any(|v| v.abs() > 1e-7);
                        if let Some(t) = tap.as_mut().filter(|t| t.samples.len() < t.want && (heard || !t.samples.is_empty())) {
                            if t.rate != dev.rate {
                                // First packet, or another microphone: start over.
                                t.rate = dev.rate;
                                t.samples.clear();
                                t.want = (t.secs * dev.rate as f32) as usize;
                            }
                            t.samples.extend_from_slice(&c.data);
                        }
                    }
                    drop(tap);
                    dev.level = dsp::meter(dev.level, peak);
                    dev.level
                }
                None => 0.0,
            };
            if kind == Kind::Mic && !held {
                match slot.as_ref() {
                    Some(dev) => {
                        let state = dev.mic_state();
                        // A device that stays silent may just be stuck:
                        // open it again, once.
                        if matches!(state, MicState::Silent | MicState::NoData)
                            && !reopened
                            && dev.opened.elapsed() >= REOPEN_AFTER
                        {
                            log::info!("microphone: opening it again");
                            *slot = None;
                            reopened = true;
                        }
                        set_mic_state(state);
                    }
                    None if !wants => set_mic_state(MicState::Off),
                    // Opening, or waiting to try again after an error.
                    None => {
                        if !matches!(*MIC_STATE.lock(), MicState::Error(_) | MicState::Silent | MicState::NoData) {
                            set_mic_state(MicState::Starting);
                        }
                    }
                }
            }
            drop(slot);
            PREVIEW_LEVELS.set(kind, level);
        }
    }
    *OPEN_MIC.lock() = None;
    *OPEN_SYSTEM.lock() = None;
    set_mic_state(MicState::Off);
    PREVIEW_LEVELS.set(Kind::Mic, 0.0);
    PREVIEW_LEVELS.set(Kind::System, 0.0);
}

// ---------------------------------------------------------------------------
// Devices
// ---------------------------------------------------------------------------

/// A packet at the device's sample rate: mono for the microphone,
/// interleaved stereo for system sound.
struct Chunk {
    data: Vec<f32>,
    /// When its first frame was captured.
    captured: Instant,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Mic,
    System,
}

impl Kind {
    fn channels(self) -> usize {
        match self {
            Kind::Mic => 1,
            Kind::System => 2,
        }
    }

    fn selected(sel: AudioSel) -> impl Iterator<Item = Kind> {
        [(sel.mic, Kind::Mic), (sel.system, Kind::System)].into_iter().filter_map(|(on, k)| on.then_some(k))
    }
}

fn open_stream(
    kind: Kind,
    tx: SyncSender<Chunk>,
    dead: Option<Arc<AtomicBool>>,
) -> Result<(cpal::Stream, u32, String), String> {
    let host = host();
    let (device, config) = match kind {
        Kind::System => {
            let dev = system_device(&host).ok_or("No speakers or headphones found for system sound.")?;
            let cfg = system_config(&dev).map_err(|e| format!("Can't read the playback device format: {e}"))?;
            (dev, cfg)
        }
        Kind::Mic => {
            let dev =
                host.default_input_device().ok_or("No microphone found. Plug one in or turn the microphone off.")?;
            let cfg = dev.default_input_config().map_err(|e| format!("Can't read the microphone format: {e}"))?;
            (dev, cfg)
        }
    };
    let name = device_name(&device);

    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.config();
    let channels = stream_config.channels as usize;
    let rate = stream_config.sample_rate;
    if channels == 0 || rate == 0 {
        return Err(format!("\"{name}\" reports an unusable format."));
    }
    log::info!("{kind:?} \"{name}\": {rate} Hz, {channels} ch, {sample_format:?}");

    let err_fn = move |e: cpal::Error| {
        log::warn!("audio stream error: {e}");
        if e.kind() == cpal::ErrorKind::DeviceNotAvailable {
            if let Some(d) = &dead {
                d.store(true, Ordering::SeqCst);
            }
        }
    };

    macro_rules! build {
        ($t:ty) => {
            device.build_input_stream::<$t, _, _>(
                stream_config.clone(),
                {
                    let tx = tx.clone();
                    let mut mix = MicMix::new(&name, channels, rate);
                    move |data: &[$t], info: &cpal::InputCallbackInfo| {
                        push_chunk(kind, data, channels, rate, info.timestamp(), &tx, &mut mix)
                    }
                },
                err_fn,
                Some(Duration::from_secs(5)),
            )
        };
    }

    let stream = match sample_format {
        SampleFormat::F32 => build!(f32),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U8 => build!(u8),
        SampleFormat::I8 => build!(i8),
        SampleFormat::F64 => build!(f64),
        other => return Err(format!("Unsupported audio sample format: {other:?}")),
    }
    .map_err(|e| format!("Can't open \"{name}\": {e}"))?;

    stream.play().map_err(|e| format!("Can't start \"{name}\": {e}"))?;
    Ok((stream, rate, name))
}

/// The microphone's channels to mono, logging once how they relate (which
/// one runs in opposite phase, which carry nothing), so a log shows it.
struct MicMix {
    downmix: dsp::MicDownmix,
    name: String,
    frames: u64,
    logged: bool,
    log_after: u64,
}

impl MicMix {
    fn new(name: &str, channels: usize, rate: u32) -> Self {
        Self {
            downmix: dsp::MicDownmix::new(channels, rate),
            name: name.to_string(),
            frames: 0,
            logged: false,
            log_after: rate as u64 * 3,
        }
    }

    fn frame(&mut self, frame: &[f32]) -> f32 {
        let y = self.downmix.frame(frame);
        if !self.logged {
            self.frames += 1;
            if self.frames >= self.log_after {
                self.logged = true;
                log::info!("microphone \"{}\" channels: {}", self.name, self.downmix.describe());
            }
        }
        y
    }
}

/// Converts a device packet to f32 (mono for the microphone, stereo for
/// system sound) and stamps it with its capture time.
fn push_chunk<T>(
    kind: Kind,
    data: &[T],
    channels: usize,
    rate: u32,
    ts: InputStreamTimestamp,
    tx: &SyncSender<Chunk>,
    mix: &mut MicMix,
) where
    T: SizedSample,
    f32: FromSample<T>,
{
    let frames = data.len() / channels;
    if frames == 0 {
        return;
    }
    // WASAPI stamps the first frame of each packet with the time it was
    // captured; `callback` is now, on the same clock. Without a sensible
    // stamp, assume the packet just finished arriving.
    let age = ts
        .callback
        .checked_duration_since(ts.capture)
        .filter(|d| *d < Duration::from_millis(500))
        .unwrap_or_else(|| Duration::from_secs_f64(frames as f64 / rate as f64));
    let now = Instant::now();
    let captured = now.checked_sub(age).unwrap_or(now);

    let mut out = Vec::with_capacity(frames * kind.channels());
    let mut tmp = [0f32; dsp::MIC_MAX_CHANNELS];
    let n = channels.min(tmp.len());
    for frame in data.chunks_exact(channels) {
        for (t, s) in tmp.iter_mut().zip(&frame[..n]) {
            *t = s.to_sample::<f32>();
        }
        match kind {
            Kind::Mic => out.push(mix.frame(&tmp[..n])),
            Kind::System => {
                let (l, r) = dsp::speakers_stereo(&tmp[..n]);
                out.push(l);
                out.push(r);
            }
        }
    }
    // Never block the audio callback; drop if the pump is hopelessly behind.
    let _ = tx.try_send(Chunk { data: out, captured });
}

/// Signed seconds from `a` to `b`.
fn secs_between(a: Instant, b: Instant) -> f64 {
    match b.checked_duration_since(a) {
        Some(d) => d.as_secs_f64(),
        None => -a.duration_since(b).as_secs_f64(),
    }
}

// ---------------------------------------------------------------------------
// Recording
// ---------------------------------------------------------------------------

pub struct AudioPump {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub devices: AudioDevices,
    _claim: Claim,
}

impl AudioPump {
    /// Opens the devices and starts the pump. Fails fast (before recording
    /// starts) if a device can't be opened, so the user gets a clear error.
    pub fn start(sel: AudioSel, shared: Arc<Shared>) -> Result<Self, String> {
        let claim = Claim::new(sel);
        let stop = Arc::new(AtomicBool::new(false));
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<AudioDevices, String>>(1);

        let stop_flag = stop.clone();
        let handle = thread::Builder::new()
            .name("rekko-audio".into())
            .spawn(move || pump_thread(sel, shared, stop_flag, init_tx))
            .map_err(|e| format!("Failed to start audio thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(devices)) => Ok(Self { stop, handle: Some(handle), devices, _claim: claim }),
            Ok(Err(e)) => {
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::SeqCst);
                Err("Timed out opening the audio device".into())
            }
        }
    }

    pub fn stop(mut self) {
        self.halt();
    }

    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AudioPump {
    fn drop(&mut self) {
        self.halt();
    }
}

struct Source {
    kind: Kind,
    dev: OpenDevice,
    rate: u32,
    resampler: Resampler,
    drift: DriftControl,
    dc: DcBlocker,
    enhancer: Option<MicEnhancer>,
    voice: Option<VoiceChain>,
    cleaned: Vec<f32>,
    /// Resampler output (the source's channels, 48 kHz).
    scratch: Vec<f32>,
    /// Interleaved stereo samples at 48 kHz waiting to be mixed.
    fifo: VecDeque<f32>,
    /// Capture time of the newest frame received.
    newest: Option<Instant>,
    /// When the last packet arrived.
    last_data: Option<Instant>,
    last_control: Option<Instant>,
    /// Placed on the current timeline yet.
    aligned: bool,
    level: f32,
}

impl Source {
    fn new(kind: Kind, dev: OpenDevice, enhance: bool, voice: VoiceSettings) -> Self {
        let rate = dev.rate;
        Self {
            kind,
            dev,
            rate,
            resampler: Resampler::new(rate, OUT_RATE, kind.channels()),
            drift: DriftControl::new(),
            dc: DcBlocker::new(OUT_RATE),
            enhancer: (kind == Kind::Mic && enhance && !voice.any()).then(MicEnhancer::new),
            voice: (kind == Kind::Mic && voice.any()).then(|| VoiceChain::new(voice)),
            cleaned: Vec::with_capacity(OUT_RATE as usize),
            scratch: Vec::with_capacity(OUT_RATE as usize),
            fifo: VecDeque::with_capacity(OUT_RATE as usize),
            newest: None,
            last_data: None,
            last_control: None,
            aligned: false,
            level: 0.0,
        }
    }

    /// Takes the packets that arrived, resamples and cleans them up into the
    /// queue. Returns their peak (for the meter).
    fn ingest(&mut self) -> f32 {
        let ch = self.kind.channels();
        let frame_secs = 1.0 / self.rate as f64;
        let mut peak = 0f32;
        while let Ok(Chunk { data, captured }) = self.dev.rx.try_recv() {
            let frames = data.len() / ch;
            if frames == 0 {
                continue;
            }
            self.dev.note(&data);
            // A gap (loopback goes quiet while nothing plays, or a device
            // hiccup): don't join the two sides with the filter's history;
            // put silence in between so the new sound lands where it belongs.
            if let Some(newest) = self.newest {
                let ahead = secs_between(newest, captured);
                if ahead > frame_secs + GAP_SECS {
                    let held = self.resampler.backlog() / self.rate as f64 + self.voice_lag();
                    if let Some(v) = self.voice.as_mut() {
                        v.reset();
                    }
                    let fill = ((ahead + held).min(1.0) * OUT_RATE as f64 - 1.0).round().max(0.0) as usize;
                    self.fifo.extend(std::iter::repeat_n(0.0, fill * 2));
                    self.resampler.reset();
                }
            }
            peak = peak.max(dsp::peak(&data));
            self.scratch.clear();
            self.resampler.process(&data, self.drift.adjust(), &mut self.scratch);
            match self.kind {
                Kind::Mic => {
                    if let Some(chain) = self.voice.as_mut() {
                        self.cleaned.clear();
                        chain.process(&self.scratch, &mut self.cleaned);
                        std::mem::swap(&mut self.scratch, &mut self.cleaned);
                    } else {
                        match self.enhancer.as_mut() {
                            Some(e) => e.process(&mut self.scratch),
                            None => {
                                for v in self.scratch.iter_mut() {
                                    *v = self.dc.tick(*v);
                                }
                            }
                        }
                    }
                    for &v in &self.scratch {
                        self.fifo.push_back(v);
                        self.fifo.push_back(v);
                    }
                }
                Kind::System => self.fifo.extend(self.scratch.iter().copied()),
            }
            self.newest = Some(captured + Duration::from_secs_f64((frames - 1) as f64 * frame_secs));
            self.last_data = Some(Instant::now());
        }
        peak
    }

    fn queued(&self) -> usize {
        self.fifo.len() / 2
    }

    /// Seconds the voice clean-up holds back.
    fn voice_lag(&self) -> f64 {
        self.voice.as_ref().map_or(0.0, |v| v.latency() as f64 / OUT_RATE as f64)
    }

    /// Nothing is being written: keep at most `keep` recent frames, and place
    /// the source on the timeline again when writing resumes.
    fn idle(&mut self, keep: usize) {
        let extra = self.queued().saturating_sub(keep);
        self.fifo.drain(..extra * 2);
        self.aligned = false;
        self.last_control = None;
    }

    /// Seconds of audio queued beyond what the timeline wants when the head
    /// of the queue should have been captured at `head_due`.
    fn timeline_error(&self, head_due: Instant) -> Option<f64> {
        let newest = self.newest?;
        // Newest frame already in the queue (the filter holds some back).
        let tail = secs_between(head_due, newest) - self.resampler.backlog() / self.rate as f64 - self.voice_lag();
        Some(dsp::queue_error(self.queued(), tail))
    }

    /// Keeps the queue on the timeline: drift control normally, an immediate
    /// fix when starting or after a stall.
    fn keep_time(&mut self, head_due: Instant, now: Instant) {
        let live = self.last_data.is_some_and(|t| now.duration_since(t) < IDLE_AFTER);
        if !live {
            // Idle: it plays out and then contributes silence; put back on
            // time when packets return.
            self.aligned = false;
            self.last_control = None;
            return;
        }
        let Some(error) = self.timeline_error(head_due) else { return };
        if !self.aligned || error.abs() > RESYNC_SECS {
            let frames = (error * OUT_RATE as f64).round() as i64;
            if frames > 0 {
                let n = (frames as usize).min(self.queued());
                self.fifo.drain(..n * 2);
            } else {
                for _ in 0..(-frames) * 2 {
                    self.fifo.push_front(0.0);
                }
            }
            if self.aligned {
                log::info!("{:?} sound was {:.0} ms off; put back on time", self.kind, error * 1000.0);
            }
            self.aligned = true;
        } else {
            let dt = self.last_control.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
            self.drift.update(error, dt);
        }
        self.last_control = Some(now);
    }
}

fn pump_thread(
    sel: AudioSel,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    init_tx: SyncSender<Result<AudioDevices, String>>,
) {
    ensure_com();
    let mut sources = Vec::new();
    let mut devices = AudioDevices::default();
    for kind in Kind::selected(sel) {
        // The device the switch already opened, if any: it is warm.
        let warm = open_slot(kind).lock().take().filter(|d| !d.dead());
        let dev = match warm {
            Some(d) => d,
            None => match OpenDevice::open(kind) {
                Ok(d) => d,
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                    return;
                }
            },
        };
        match kind {
            Kind::Mic => devices.mic = Some(dev.name.clone()),
            Kind::System => devices.system = Some(dev.name.clone()),
        }
        sources.push(Source::new(kind, dev, sel.enhance, sel.voice));
    }
    // Start only once the microphone really captures, so the recording
    // doesn't begin with its start-up silence.
    while !sources.iter().all(|s| s.dev.ready(s.kind)) && !stop.load(Ordering::SeqCst) {
        thread::sleep(PUMP_TICK);
        for s in sources.iter_mut() {
            s.ingest();
        }
    }
    if sel.mic {
        if sel.voice.any() {
            log::info!("microphone: {}", sel.voice.describe());
        } else {
            log::info!("microphone clean-up {}", if sel.enhance { "on" } else { "off" });
        }
    }
    let _ = init_tx.send(Ok(devices));

    let mut mix: Vec<f32> = Vec::with_capacity(OUT_RATE as usize);
    let mut bytes: Vec<u8> = Vec::with_capacity(OUT_RATE as usize * 4);
    let mut limiter = Limiter::new(Limiter::DEFAULT_CEILING);
    let mut quantizer = Quantizer::new();
    let mut sent: u64 = 0;
    let mut timeline: Option<u64> = None;

    while !stop.load(Ordering::SeqCst) {
        thread::sleep(PUMP_TICK);

        // Gather new audio and update the meters (outside the writer lock).
        for s in sources.iter_mut() {
            let peak = s.ingest();
            s.level = dsp::meter(s.level, peak);
            shared.levels.set(s.kind, s.level);
            RECORDING_LEVELS.set(s.kind, s.level);
        }

        // Only a quick look under the writer lock: the video path needs it
        // for every frame, so all the mixing happens outside it.
        let paused = shared.paused.load(Ordering::SeqCst);
        // Armed (waiting for the countdown) counts as not writing yet.
        let armed = shared.armed.load(Ordering::SeqCst);
        let state = {
            let slot = shared.slot.lock();
            match (slot.epoch, slot.writer.is_some(), paused) {
                (Some(epoch), true, false) if !armed => Some((slot.generation, epoch)),
                _ => None,
            }
        };
        let Some((generation, epoch)) = state else {
            // Not writing yet, or paused: the sound is thrown away. A pause
            // keeps the timeline; the sound after it is placed back on time
            // when it resumes. Before the first frame, the last moments are
            // kept so the file starts with sound.
            let keep = if paused { 0 } else { IDLE_KEEP_FRAMES };
            if !paused {
                timeline = None;
            }
            for s in sources.iter_mut() {
                s.idle(keep);
            }
            continue;
        };
        // A new file (first frame, or a switch to another encoder) starts a
        // new timeline: start over with it.
        if timeline != Some(generation) {
            timeline = Some(generation);
            sent = 0;
            limiter.reset();
            for s in sources.iter_mut() {
                s.aligned = false;
            }
        }

        let now = Instant::now();
        let due = ((epoch.elapsed().as_secs_f64() * OUT_RATE as f64) as u64).saturating_sub(LATENCY_FRAMES);
        if due <= sent {
            continue;
        }
        let n = (due - sent) as usize;

        // The next frame mixed leaves the limiter `LIMITER_DELAY` frames
        // later, so it should have been captured at this instant.
        let head_due = epoch + Duration::from_secs_f64((sent + LIMITER_DELAY as u64) as f64 / OUT_RATE as f64);
        mix.clear();
        mix.resize(n * 2, 0.0);
        for s in sources.iter_mut() {
            s.keep_time(head_due, now);
            let take = s.fifo.len().min(n * 2);
            for (m, v) in mix.iter_mut().zip(s.fifo.drain(..take)) {
                *m += v;
            }
        }
        limiter.process(&mut mix);

        bytes.clear();
        quantizer.extend_bytes(&mix, &mut bytes);

        let mut slot = shared.slot.lock();
        // The file changed (or a pause began) while mixing: this sound
        // belongs to the old timeline; the next round starts the new one.
        if slot.generation != generation || shared.paused.load(Ordering::SeqCst) {
            continue;
        }
        let Some(writer) = slot.writer.as_mut() else { continue };
        match writer.write_audio(&bytes) {
            Ok(()) => sent += n as u64,
            // The video path notices a failed writer and replaces it.
            Err(e) => *shared.last_encoder_error.lock() = Some(e),
        }
    }

    shared.levels.mic.store(0, Ordering::Relaxed);
    shared.levels.system.store(0, Ordering::Relaxed);
    for s in sources {
        hand_back(s.kind, s.dev);
    }
}
