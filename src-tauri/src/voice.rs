//! Voice clean-up while recording (0.26), on the microphone only, before it
//! is mixed with system sound:
//!
//! * **Background noise removal**: RNNoise (the `nnnoiseless` port, pure
//!   Rust, about 1 % of one core) after an 80 Hz rumble filter. It tells
//!   voice from fans, hum, keyboard and street noise in 10 ms frames, and
//!   also says how likely each frame is to be speech, which the level
//!   control below uses. Light and Medium leave a little of the room
//!   (-12 / -20 dB) so the voice keeps a natural sound; Strong removes all
//!   it can. RNNoise leaves some kinds of steady hiss in, so the pauses
//!   between sentences (where noise is heard most) are also lowered, by
//!   10 / 20 / 35 dB, opening 10 ms ahead of each word and closing 250 ms
//!   after it.
//! * **Steady voice level**: a slow automatic gain that brings speech to the
//!   same loudness whether you lean in or sit back (moving only while you
//!   speak, so pauses and noise are never pumped up), then a gentle
//!   compressor that evens out loud and soft syllables. The recorder's final
//!   limiter still guards the ceiling.
//!
//! Everything runs at 48 kHz mono, in place of the plain DC blocker. Noise
//! removal holds back [`VoiceChain::latency`] samples (10 to 20 ms), which
//! the recorder takes into account to keep the voice in time with the
//! picture.

use nnnoiseless::DenoiseState;

use crate::dsp::{DcBlocker, HighPass, RATE};

/// Samples per RNNoise frame (10 ms at 48 kHz). RNNoise's output is one
/// frame late.
pub const FRAME: usize = DenoiseState::FRAME_SIZE;

/// How much background noise is removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NoiseLevel {
    #[default]
    Off,
    Light,
    Medium,
    Strong,
}

impl NoiseLevel {
    /// Share of the original sound kept under the cleaned one, and how far
    /// the pauses between sentences are lowered (dB), or `None` when off.
    fn amounts(self) -> Option<(f32, f32)> {
        match self {
            NoiseLevel::Off => None,
            NoiseLevel::Light => Some((0.25, 10.0)),
            NoiseLevel::Medium => Some((0.1, 20.0)),
            NoiseLevel::Strong => Some((0.0, 35.0)),
        }
    }
}

/// How firmly the voice level is held steady.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Steadiness {
    #[default]
    Off,
    Gentle,
    Normal,
    Strong,
}

#[derive(Clone, Copy, Debug)]
struct Tuning {
    /// Gain range of the automatic gain (dB).
    min_db: f32,
    max_db: f32,
    /// Fastest gain change (dB per second) up and down.
    up: f32,
    down: f32,
    /// Time constant of the speech loudness it follows (s).
    tau: f32,
    /// Compressor threshold (dBFS) and ratio.
    threshold_db: f32,
    ratio: f32,
}

impl Steadiness {
    fn tuning(self) -> Option<Tuning> {
        match self {
            Steadiness::Off => None,
            Steadiness::Gentle => {
                Some(Tuning { min_db: -6.0, max_db: 10.0, up: 3.0, down: 8.0, tau: 0.8, threshold_db: -12.0, ratio: 2.0 })
            }
            Steadiness::Normal => {
                Some(Tuning { min_db: -10.0, max_db: 16.0, up: 6.0, down: 15.0, tau: 0.5, threshold_db: -14.0, ratio: 3.0 })
            }
            Steadiness::Strong => {
                Some(Tuning { min_db: -12.0, max_db: 22.0, up: 12.0, down: 25.0, tau: 0.3, threshold_db: -16.0, ratio: 4.0 })
            }
        }
    }
}

/// What the microphone gets while recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct VoiceSettings {
    #[serde(default)]
    pub noise: NoiseLevel,
    #[serde(default)]
    pub level: Steadiness,
}

impl VoiceSettings {
    pub fn any(&self) -> bool {
        self.noise != NoiseLevel::Off || self.level != Steadiness::Off
    }

    /// For the log.
    pub fn describe(&self) -> String {
        format!("noise removal {:?}, steady level {:?}", self.noise, self.level).to_lowercase()
    }
}

fn db(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}

fn pow_db(p: f32) -> f32 {
    10.0 * p.max(1e-12).log10()
}

fn undb(d: f32) -> f32 {
    10f32.powf(d / 20.0)
}

/// RNNoise with its rumble filter and the share of the room kept.
struct Denoiser {
    state: Box<DenoiseState<'static>>,
    hpf: HighPass,
    residual: f32,
    gate: PauseGate,
    /// Speech chance of the frame coming out.
    vad_out: f32,
    /// The frame before the one being cleaned: RNNoise's output lines up
    /// with it, so the kept share of the room is in time with the voice.
    prev: [f32; FRAME],
    scaled: [f32; FRAME],
    wet: [f32; FRAME],
}

impl Denoiser {
    fn new((residual, pause_db): (f32, f32)) -> Self {
        Self {
            state: DenoiseState::new(),
            hpf: HighPass::new(80.0, RATE),
            residual,
            gate: PauseGate::new(pause_db),
            vad_out: 0.0,
            prev: [0.0; FRAME],
            scaled: [0.0; FRAME],
            wet: [0.0; FRAME],
        }
    }

    /// Cleans one frame in place (it comes out one frame late) and gives the
    /// chance that the frame coming out holds speech, seen 10 ms ahead (0..1).
    fn frame(&mut self, x: &mut [f32]) -> f32 {
        for (s, v) in self.scaled.iter_mut().zip(x.iter()) {
            *s = self.hpf.tick(*v) * 32768.0;
        }
        // RNNoise's verdict is on the frame that went in, which is the one
        // after the frame that comes out: a free look ahead.
        let vad_in = self.state.process_frame(&mut self.wet, &self.scaled);
        let speech = self.vad_out.max(vad_in);
        self.vad_out = vad_in;
        let keep = self.residual;
        self.gate.decide(speech);
        for i in 0..FRAME {
            let dry = self.prev[i];
            self.prev[i] = self.scaled[i] / 32768.0;
            x[i] = ((1.0 - keep) * self.wet[i] / 32768.0 + keep * dry) * self.gate.tick();
        }
        speech
    }
}

/// Lowers the pauses between sentences, from RNNoise's speech verdict.
struct PauseGate {
    floor: f32,
    hold: f32,
    gain: f32,
    step: f32,
}

impl PauseGate {
    const HOLD_SECS: f32 = 0.25;
    /// Closing time from open to the floor.
    const CLOSE_SECS: f32 = 0.15;

    fn new(pause_db: f32) -> Self {
        Self { floor: undb(-pause_db), hold: 0.0, gain: 1.0, step: 0.0 }
    }

    /// Once per frame.
    fn decide(&mut self, speech: f32) {
        let frame_secs = FRAME as f32 / RATE as f32;
        if speech > 0.5 {
            self.hold = Self::HOLD_SECS;
        } else {
            self.hold = (self.hold - frame_secs).max(0.0);
        }
        let target = if self.hold > 0.0 {
            1.0
        } else {
            // Close smoothly: at most this much lower per frame.
            let per_frame = (1.0 - self.floor) * frame_secs / Self::CLOSE_SECS;
            (self.gain - per_frame).max(self.floor)
        };
        // Opening takes one frame (10 ms ahead of the word, so nothing is cut).
        self.step = (target - self.gain) / FRAME as f32;
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        let g = self.gain;
        self.gain += self.step;
        g
    }
}

/// Analysis block of the level control: 10 ms.
const BLOCK: usize = 480;
const BLOCK_SECS: f32 = BLOCK as f32 / RATE as f32;
/// Compressor control rate: 1 ms.
const SUB: usize = 48;
const SUB_SECS: f32 = SUB as f32 / RATE as f32;
/// Noise floor: quietest 10 ms block of the last 2 s (10 slots of 200 ms).
const FLOOR_SLOTS: usize = 10;
const SLOT_BLOCKS: usize = 20;
/// Speech loudness the level control aims at (RMS, dBFS). Peaks then sit
/// near -8 dBFS: loud enough for YouTube without touching the ceiling.
const TARGET_DB: f32 = -20.0;
/// The first seconds of speech settle faster, so a recording doesn't start
/// too quiet or too loud.
const WARM_SECS: f32 = 2.0;

/// Steady voice level: slow automatic gain, then a compressor.
struct Leveller {
    t: Tuning,
    count: usize,
    sum_sq: f32,
    slots: [f32; FLOOR_SLOTS],
    slot: usize,
    slot_blocks: usize,
    /// Speech loudness (power), followed only while speaking.
    speech_pow: Option<f32>,
    spoken: f32,
    agc_db: f32,
    gain: f32,
    gain_step: f32,
    /// Compressor.
    sub_count: usize,
    sub_peak: f32,
    env_db: f32,
    gr_db: f32,
    comp: f32,
    comp_step: f32,
}

impl Leveller {
    fn new(t: Tuning) -> Self {
        Self {
            t,
            count: 0,
            sum_sq: 0.0,
            slots: [0.0; FLOOR_SLOTS],
            slot: 0,
            slot_blocks: 0,
            speech_pow: None,
            spoken: 0.0,
            agc_db: 0.0,
            gain: 1.0,
            gain_step: 0.0,
            sub_count: 0,
            sub_peak: 0.0,
            env_db: -120.0,
            gr_db: 0.0,
            comp: 1.0,
            comp_step: 0.0,
        }
    }

    fn floor_db(&self) -> f32 {
        self.slots.iter().fold(0.0f32, |m, &v| m.min(v))
    }

    /// One sample; `vad` is the chance that the current 10 ms hold speech,
    /// when noise removal knows it.
    #[inline]
    fn tick(&mut self, x: f32, vad: Option<f32>) -> f32 {
        self.sum_sq += x * x;
        self.count += 1;
        let y = x * self.gain;
        self.gain += self.gain_step;
        if self.count == BLOCK {
            self.control(vad);
        }
        // Compressor on the levelled voice.
        self.sub_peak = self.sub_peak.max(y.abs());
        let out = y * self.comp;
        self.comp += self.comp_step;
        self.sub_count += 1;
        if self.sub_count == SUB {
            self.compress();
        }
        out
    }

    fn control(&mut self, vad: Option<f32>) {
        let block_pow = self.sum_sq / BLOCK as f32;
        self.sum_sq = 0.0;
        self.count = 0;
        let level = pow_db(block_pow);

        self.slots[self.slot] = self.slots[self.slot].min(level);
        self.slot_blocks += 1;
        if self.slot_blocks == SLOT_BLOCKS {
            self.slot_blocks = 0;
            self.slot = (self.slot + 1) % FLOOR_SLOTS;
            self.slots[self.slot] = 0.0;
        }

        // Speaking: noise removal's verdict when on, else clearly above the
        // room. Never in near-silence.
        let speaking = level > -60.0
            && match vad {
                Some(p) => p > 0.55 && level > self.floor_db() + 6.0,
                None => level > self.floor_db() + 12.0,
            };
        if speaking {
            let a = (-BLOCK_SECS / self.t.tau).exp();
            let pow = match self.speech_pow {
                Some(p) => a * p + (1.0 - a) * block_pow,
                None => block_pow,
            };
            self.speech_pow = Some(pow);
            self.spoken += BLOCK_SECS;
            let want = (TARGET_DB - pow_db(pow)).clamp(self.t.min_db, self.t.max_db);
            let warm = if self.spoken < WARM_SECS { 3.0 } else { 1.0 };
            let rate = if want > self.agc_db { self.t.up } else { self.t.down } * warm;
            let max_move = rate * BLOCK_SECS;
            self.agc_db += (want - self.agc_db).clamp(-max_move, max_move);
        }
        let target = undb(self.agc_db);
        self.gain_step = (target - self.gain) / BLOCK as f32;
    }

    fn compress(&mut self) {
        let peak_db = db(self.sub_peak);
        self.sub_peak = 0.0;
        self.sub_count = 0;
        // Peak envelope: 3 ms attack, 120 ms release.
        let coef = |tau: f32| 1.0 - (-SUB_SECS / tau).exp();
        let tau = if peak_db > self.env_db { 0.003 } else { 0.12 };
        self.env_db += (peak_db - self.env_db) * coef(tau);
        let over = self.env_db - self.t.threshold_db;
        let want = if over > 0.0 { -over * (1.0 - 1.0 / self.t.ratio) } else { 0.0 };
        self.gr_db += (want - self.gr_db) * coef(if want < self.gr_db { 0.003 } else { 0.12 });
        self.comp_step = (undb(self.gr_db) - self.comp) / SUB as f32;
    }

    #[cfg(test)]
    fn agc_db(&self) -> f32 {
        self.agc_db
    }
}

/// The microphone's clean-up chain.
pub struct VoiceChain {
    dc: DcBlocker,
    denoise: Option<Denoiser>,
    level: Option<Leveller>,
    /// Samples waiting for a full noise-removal frame.
    pending: Vec<f32>,
}

impl VoiceChain {
    pub fn new(s: VoiceSettings) -> Self {
        Self {
            dc: DcBlocker::new(RATE),
            denoise: s.noise.amounts().map(Denoiser::new),
            level: s.level.tuning().map(Leveller::new),
            pending: Vec::with_capacity(FRAME),
        }
    }

    /// Samples held back (output lags input by this many).
    pub fn latency(&self) -> usize {
        if self.denoise.is_some() {
            self.pending.len() + FRAME
        } else {
            0
        }
    }

    /// Forgets what is held back (after a gap in the sound).
    pub fn reset(&mut self) {
        self.pending.clear();
    }

    /// Cleans 48 kHz mono `input` and appends the result to `out`.
    pub fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        match self.denoise.as_mut() {
            None => {
                for &v in input {
                    let x = self.dc.tick(v);
                    out.push(match self.level.as_mut() {
                        Some(l) => l.tick(x, None),
                        None => x,
                    });
                }
            }
            Some(d) => {
                for &v in input {
                    self.pending.push(v);
                    if self.pending.len() == FRAME {
                        let speech = d.frame(&mut self.pending);
                        for &x in &self.pending {
                            out.push(match self.level.as_mut() {
                                Some(l) => l.tick(x, Some(speech)),
                                None => x,
                            });
                        }
                        self.pending.clear();
                    }
                }
            }
        }
    }
}

/// A whole stretch of 48 kHz mono sound cleaned up, the same length and in
/// time with it (for the microphone test).
pub fn clean_copy(samples: &[f32], s: VoiceSettings) -> Vec<f32> {
    let mut chain = VoiceChain::new(s);
    let mut out = Vec::with_capacity(samples.len() + 2 * FRAME);
    chain.process(samples, &mut out);
    let lag = chain.latency();
    // Push the held-back sound out with silence.
    chain.process(&vec![0.0; lag + FRAME], &mut out);
    out.drain(..lag.min(out.len()));
    out.truncate(samples.len());
    out
}

/// Loudness of the quietest moments (the room) and of speech (dBFS RMS):
/// the 10th and 90th percentile of the 10 ms blocks.
pub fn room_and_voice_db(samples: &[f32]) -> (f32, f32) {
    let mut levels: Vec<f32> =
        samples.chunks_exact(BLOCK).map(|c| pow_db(c.iter().map(|v| v * v).sum::<f32>() / BLOCK as f32)).collect();
    if levels.is_empty() {
        return (-120.0, -120.0);
    }
    levels.sort_by(|a, b| a.total_cmp(b));
    let at = |q: f32| levels[((levels.len() - 1) as f32 * q) as usize].max(-120.0);
    (at(0.1), at(0.9))
}

/// 16-bit PCM WAV of 48 kHz mono samples.
pub fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for &v in samples {
        b.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
    }
    b
}

/// Keeps a test recording from clipping when played back: peaks at -1 dBFS
/// at most.
pub fn safe_peak(samples: &mut [f32]) {
    let peak = samples.iter().fold(0f32, |m, v| m.max(v.abs()));
    let ceiling = undb(-1.0);
    if peak > ceiling {
        let g = ceiling / peak;
        samples.iter_mut().for_each(|v| *v *= g);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Noise(u32);
    impl Noise {
        fn next(&mut self) -> f32 {
            self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
            (self.0 >> 8) as f32 / 16_777_216.0 * 2.0 - 1.0
        }
    }

    /// A voice-like sound: a 140 Hz buzz with harmonics, `amp` loud, said
    /// in 0.6 s bursts with 0.4 s pauses.
    fn voice(secs: f32, amp: f32, noise_amp: f32) -> Vec<f32> {
        let mut n = Noise(7);
        (0..(secs * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let on = (t % 1.0) < 0.6;
                let mut v = 0.0;
                for h in 1..12 {
                    v += (2.0 * std::f32::consts::PI * 140.0 * h as f32 * t).sin() / h as f32;
                }
                (if on { amp * v / 1.6 } else { 0.0 }) + noise_amp * n.next()
            })
            .collect()
    }

    fn rms_db(x: &[f32]) -> f32 {
        pow_db(x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32)
    }

    #[test]
    fn off_is_only_the_dc_blocker() {
        let x = voice(1.0, 0.3, 0.0);
        let mut out = Vec::new();
        let mut c = VoiceChain::new(VoiceSettings::default());
        c.process(&x, &mut out);
        assert_eq!(out.len(), x.len());
        assert_eq!(c.latency(), 0);
        assert!((rms_db(&out[4800..]) - rms_db(&x[4800..])).abs() < 0.5);
    }

    #[test]
    fn noise_alone_is_removed() {
        let mut n = Noise(3);
        // White hiss (which RNNoise alone leaves in) and a low fan.
        let mut fan = (0.0f32, 0.0f32);
        let x: Vec<f32> = (0..RATE as usize * 3)
            .map(|_| {
                let w = n.next();
                fan.0 = 0.9 * fan.0 + 0.1 * n.next();
                fan.1 = 0.9 * fan.1 + 0.1 * fan.0;
                0.01 * w + 0.1 * fan.1
            })
            .collect();
        for (level, at_least) in [(NoiseLevel::Light, 9.0), (NoiseLevel::Medium, 18.0), (NoiseLevel::Strong, 30.0)] {
            let y = clean_copy(&x, VoiceSettings { noise: level, level: Steadiness::Off });
            let drop = rms_db(&x[RATE as usize..]) - rms_db(&y[RATE as usize..]);
            assert!(drop > at_least, "{level:?}: noise lowered by only {drop:.1} dB");
        }
    }

    #[test]
    fn noise_removal_keeps_the_voice_in_time() {
        let x = voice(3.0, 0.3, 0.0);
        let y = clean_copy(&x, VoiceSettings { noise: NoiseLevel::Light, level: Steadiness::Off });
        assert_eq!(y.len(), x.len());
        // Best match within ±5 ms is at no shift (the rumble filter moves
        // the lowest notes a little: under 0.5 ms).
        let corr = |lag: i64| -> f64 {
            (24_000..120_000).map(|i| x[i] as f64 * y[(i as i64 + lag) as usize] as f64).sum()
        };
        let best = (-240i64..=240).max_by(|a, b| corr(*a).total_cmp(&corr(*b))).unwrap();
        assert!(best.abs() <= 24, "voice moved by {best} samples");
    }

    #[test]
    fn voice_stays_and_pauses_get_quiet() {
        let x = voice(4.0, 0.3, 0.003);
        let y = clean_copy(&x, VoiceSettings { noise: NoiseLevel::Medium, level: Steadiness::Off });
        let r = RATE as usize;
        // Spoken from 2.0 to 2.6 s, quiet from 2.65 to 3.0 s.
        let (said_in, said_out) = (rms_db(&x[2 * r + 2400..2 * r + 26_400]), rms_db(&y[2 * r + 2400..2 * r + 26_400]));
        let (pause_in, pause_out) = (rms_db(&x[2 * r + 31_200..3 * r]), rms_db(&y[2 * r + 31_200..3 * r]));
        assert!(said_in - said_out < 4.0, "voice lowered by {:.1} dB", said_in - said_out);
        assert!(pause_in - pause_out > 12.0, "pause lowered by only {:.1} dB", pause_in - pause_out);
    }

    #[test]
    fn latency_is_reported() {
        let mut c = VoiceChain::new(VoiceSettings { noise: NoiseLevel::Medium, level: Steadiness::Normal });
        let mut out = Vec::new();
        c.process(&[0.0; 1000], &mut out);
        assert_eq!(out.len() + c.latency(), 1000 + FRAME);
        c.reset();
        assert_eq!(c.latency(), FRAME);
    }

    #[test]
    fn quiet_voice_is_raised_loud_voice_lowered() {
        for noise in [NoiseLevel::Off, NoiseLevel::Medium] {
            for amp in [0.02f32, 0.6] {
                let x = voice(8.0, amp, 0.0005);
                let y = clean_copy(&x, VoiceSettings { noise, level: Steadiness::Normal });
                // Speech only: 0.1 to 0.5 s of each second after 5 s.
                let r = RATE as usize;
                let said: Vec<f32> = (5..8).flat_map(|s| y[s * r + r / 10..s * r + r / 2].to_vec()).collect();
                let speech = rms_db(&said);
                assert!((speech - TARGET_DB).abs() < 4.0, "{noise:?}, amp {amp}: speech at {speech:.1} dBFS");
            }
        }
    }

    #[test]
    fn leaning_back_is_caught_up() {
        // 4 s close to the microphone, then 6 s 12 dB quieter.
        let mut x = voice(4.0, 0.3, 0.0005);
        x.extend(voice(6.0, 0.075, 0.0005));
        let y = clean_copy(&x, VoiceSettings { noise: NoiseLevel::Off, level: Steadiness::Normal });
        let near = rms_db(&y[RATE as usize * 2..RATE as usize * 4]);
        let far = rms_db(&y[RATE as usize * 8..]);
        assert!((near - far).abs() < 3.0, "close {near:.1} dB, sitting back {far:.1} dB");
    }

    #[test]
    fn pauses_are_not_pumped_up() {
        let mut l = Leveller::new(Steadiness::Strong.tuning().unwrap());
        let mut n = Noise(5);
        // 1 s of speech-level sound, then 5 s of quiet room.
        for i in 0..RATE as usize {
            l.tick(0.1 * (i as f32 * 0.05).sin(), None);
        }
        let after_speech = l.agc_db();
        for _ in 0..RATE as usize * 5 {
            l.tick(0.0005 * n.next(), None);
        }
        assert!((l.agc_db() - after_speech).abs() < 0.01);
    }

    #[test]
    fn room_and_voice() {
        let x = voice(3.0, 0.3, 0.001);
        let (room, speech) = room_and_voice_db(&x);
        assert!(room < -55.0 && room > -70.0, "room {room}");
        assert!(speech > -20.0, "voice {speech}");
    }

    #[test]
    fn wav_header() {
        let b = wav_bytes(&[0.0, 0.5, -1.0]);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(b.len(), 44 + 6);
        assert_eq!(i16::from_le_bytes([b[46], b[47]]), 16384);
    }
}
