//! Audio capture for recordings: microphone, system sound, or both mixed.
//!
//! * System sound uses WASAPI loopback (cpal does this automatically when an
//!   *output* device is opened as an input stream).
//! * Microphone uses the default input device.
//!
//! Everything is resampled to 48 kHz stereo and mixed on a wall-clock
//! timeline that starts with the video. Output runs a fixed 100 ms behind
//! real time so every device's packets have arrived before they are mixed.
//! A source that delivers nothing (loopback while nothing plays) simply
//! contributes silence, so the audio track is always continuous.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use serde::Serialize;

use crate::recorder::{ensure_com, Shared};

pub const OUT_RATE: u32 = 48_000;

/// Output lags the wall clock by this much (frames) so packets can arrive.
const LATENCY_FRAMES: u64 = (OUT_RATE / 10) as u64; // 100 ms
/// A source queue longer than this (beyond what is due) is trimmed: protects
/// against clock drift between the sound card and the system clock.
const MAX_EXTRA_FRAMES: u64 = (OUT_RATE * 4 / 10) as u64; // 400 ms
const PUMP_TICK: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct AudioSel {
    pub mic: bool,
    pub system: bool,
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

/// Names of the default microphone and playback device (for the UI).
pub fn default_devices() -> AudioDevices {
    let host = cpal::default_host();
    AudioDevices {
        mic: host.default_input_device().map(|d| device_name(&d)),
        system: host.default_output_device().map(|d| device_name(&d)),
    }
}

/// Peak levels (0..1) of the sources, for the meters in the UI.
#[derive(Default)]
pub struct Levels {
    pub mic: AtomicU32,
    pub system: AtomicU32,
}

impl Levels {
    pub fn get(a: &AtomicU32) -> f32 {
        f32::from_bits(a.load(Ordering::Relaxed))
    }
}

/// Interleaved stereo f32 chunk at the device's native sample rate.
struct Chunk(Vec<f32>);

pub struct AudioPump {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
    pub devices: AudioDevices,
}

impl AudioPump {
    /// Opens the devices and starts the pump. Fails fast (before recording
    /// starts) if a device can't be opened, so the user gets a clear error.
    pub fn start(sel: AudioSel, shared: Arc<Shared>) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<AudioDevices, String>>(1);

        let stop_flag = stop.clone();
        let handle = thread::Builder::new()
            .name("rekko-audio".into())
            .spawn(move || pump_thread(sel, shared, stop_flag, init_tx))
            .map_err(|e| format!("Failed to start audio thread: {e}"))?;

        match init_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(devices)) => Ok(Self { stop, handle: Some(handle), devices }),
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Mic,
    System,
}

fn open_stream(kind: Kind, tx: SyncSender<Chunk>) -> Result<(cpal::Stream, u32, String), String> {
    let host = cpal::default_host();
    let (device, config) = match kind {
        Kind::System => {
            let dev = host.default_output_device().ok_or("No speakers or headphones found for system sound.")?;
            let cfg = dev.default_output_config().map_err(|e| format!("Can't read the playback device format: {e}"))?;
            (dev, cfg)
        }
        Kind::Mic => {
            let dev = host
                .default_input_device()
                .ok_or("No microphone found. Plug one in or turn the microphone off.")?;
            let cfg = dev.default_input_config().map_err(|e| format!("Can't read the microphone format: {e}"))?;
            (dev, cfg)
        }
    };
    let name = device_name(&device);

    let sample_format = config.sample_format();
    let stream_config: cpal::StreamConfig = config.config();
    let channels = stream_config.channels as usize;
    let rate = stream_config.sample_rate;

    let err_fn = |e: cpal::Error| log::warn!("audio stream error: {e}");

    macro_rules! build {
        ($t:ty) => {
            device.build_input_stream::<$t, _, _>(
                stream_config.clone(),
                {
                    let tx = tx.clone();
                    move |data: &[$t], _| push_stereo(data, channels, &tx)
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

/// Converts any sample type / channel layout to interleaved stereo f32.
fn push_stereo<T>(data: &[T], channels: usize, tx: &SyncSender<Chunk>)
where
    T: SizedSample,
    f32: FromSample<T>,
{
    if channels == 0 {
        return;
    }
    let mut out = Vec::with_capacity(data.len() / channels * 2);
    for frame in data.chunks_exact(channels) {
        let (l, r) = match channels {
            1 => {
                let m = frame[0].to_sample::<f32>();
                (m, m)
            }
            2 => (frame[0].to_sample::<f32>(), frame[1].to_sample::<f32>()),
            _ => {
                // 5.1 / 7.1 etc: front L/R plus centre at -3 dB.
                let c = frame[2].to_sample::<f32>() * 0.707;
                (frame[0].to_sample::<f32>() + c, frame[1].to_sample::<f32>() + c)
            }
        };
        out.push(l);
        out.push(r);
    }
    // Never block the audio callback; drop if the pump is hopelessly behind.
    let _ = tx.try_send(Chunk(out));
}

/// Simple linear-interpolation resampler for interleaved stereo.
struct Resampler {
    step: f64, // input frames per output frame
    pos: f64,  // fractional read position into `buf` (in frames)
    buf: Vec<f32>,
}

impl Resampler {
    fn new(in_rate: u32) -> Self {
        Self { step: in_rate as f64 / OUT_RATE as f64, pos: 0.0, buf: Vec::new() }
    }

    fn process(&mut self, input: &[f32], out: &mut impl Extend<f32>) {
        if (self.step - 1.0).abs() < f64::EPSILON {
            out.extend(input.iter().copied());
            return;
        }
        self.buf.extend_from_slice(input);
        let frames = self.buf.len() / 2;
        while self.pos + 1.0 < frames as f64 {
            let i = self.pos.floor() as usize;
            let t = (self.pos - i as f64) as f32;
            let (l0, r0) = (self.buf[i * 2], self.buf[i * 2 + 1]);
            let (l1, r1) = (self.buf[i * 2 + 2], self.buf[i * 2 + 3]);
            out.extend([l0 + (l1 - l0) * t, r0 + (r1 - r0) * t]);
            self.pos += self.step;
        }
        // Drop fully consumed frames, keep the one we interpolate from.
        let consumed = (self.pos.floor() as usize).min(frames.saturating_sub(1));
        self.buf.drain(..consumed * 2);
        self.pos -= consumed as f64;
    }
}

struct Source {
    kind: Kind,
    _stream: cpal::Stream,
    rx: Receiver<Chunk>,
    resampler: Resampler,
    /// Interleaved stereo samples at 48 kHz waiting to be mixed.
    fifo: VecDeque<f32>,
    level: f32,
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
    for (on, kind) in [(sel.mic, Kind::Mic), (sel.system, Kind::System)] {
        if !on {
            continue;
        }
        // Bounded queue: ~2 s of 10 ms packets.
        let (tx, rx) = mpsc::sync_channel(256);
        match open_stream(kind, tx) {
            Ok((stream, rate, name)) => {
                match kind {
                    Kind::Mic => devices.mic = Some(name),
                    Kind::System => devices.system = Some(name),
                }
                sources.push(Source {
                    kind,
                    _stream: stream,
                    rx,
                    resampler: Resampler::new(rate),
                    fifo: VecDeque::with_capacity(OUT_RATE as usize),
                    level: 0.0,
                });
            }
            Err(e) => {
                let _ = init_tx.send(Err(e));
                return;
            }
        }
    }
    let _ = init_tx.send(Ok(devices));

    let mut mix: Vec<f32> = Vec::with_capacity(OUT_RATE as usize);
    let mut bytes: Vec<u8> = Vec::with_capacity(OUT_RATE as usize * 4);
    let mut sent: u64 = 0;
    let mut timeline: Option<u64> = None;

    while !stop.load(Ordering::SeqCst) {
        thread::sleep(PUMP_TICK);

        // Gather new audio and update the meters (outside the writer lock).
        for s in sources.iter_mut() {
            let mut peak = 0f32;
            while let Ok(Chunk(c)) = s.rx.try_recv() {
                peak = c.iter().fold(peak, |p, v| p.max(v.abs()));
                s.resampler.process(&c, &mut s.fifo);
            }
            s.level = peak.min(1.0).max(s.level * 0.8);
            let slot = match s.kind {
                Kind::Mic => &shared.levels.mic,
                Kind::System => &shared.levels.system,
            };
            slot.store(s.level.to_bits(), Ordering::Relaxed);
        }

        let mut guard = shared.slot.lock();
        let slot = &mut *guard;
        let generation = slot.generation;
        let paused = shared.paused.load(Ordering::SeqCst);
        let (Some(epoch), Some(writer), false) = (slot.epoch, slot.writer.as_mut(), paused) else {
            if paused {
                // Paused: throw the sound away, keep the timeline.
                for s in sources.iter_mut() {
                    s.fifo.clear();
                }
                continue;
            }
            // Not writing yet: audio from before the video starts is dropped.
            for s in sources.iter_mut() {
                s.fifo.clear();
            }
            timeline = None;
            continue;
        };
        // A new file (first frame, or a switch to another encoder) starts a
        // new timeline: start over with it.
        if timeline != Some(generation) {
            timeline = Some(generation);
            sent = 0;
            for s in sources.iter_mut() {
                s.fifo.clear();
            }
        }

        let due = ((epoch.elapsed().as_secs_f64() * OUT_RATE as f64) as u64).saturating_sub(LATENCY_FRAMES);
        if due <= sent {
            continue;
        }
        let n = (due - sent) as usize;

        mix.clear();
        mix.resize(n * 2, 0.0);
        for s in sources.iter_mut() {
            // Drift protection: never let a device run far ahead.
            let queued = s.fifo.len() / 2;
            let limit = n + (LATENCY_FRAMES + MAX_EXTRA_FRAMES) as usize;
            if queued > limit {
                s.fifo.drain(..(queued - n - LATENCY_FRAMES as usize) * 2);
            }
            let take = (s.fifo.len()).min(n * 2);
            for (m, v) in mix.iter_mut().zip(s.fifo.drain(..take)) {
                *m += v;
            }
        }

        bytes.clear();
        for v in &mix {
            bytes.extend_from_slice(&((v.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
        }
        match writer.write_audio(&bytes) {
            Ok(()) => sent += n as u64,
            // The video path notices a failed writer and replaces it.
            Err(e) => *shared.last_encoder_error.lock() = Some(e),
        }
    }

    shared.levels.mic.store(0, Ordering::Relaxed);
    shared.levels.system.store(0, Ordering::Relaxed);
}
