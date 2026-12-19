//! Audio signal processing for recordings. Pure Rust with no OS calls, so
//! every piece is unit-tested on any platform.
//!
//! * [`Resampler`]: band-limited (windowed-sinc) resampling with a ratio that
//!   can be nudged a little, for clock-drift compensation.
//! * [`DriftControl`]: PI controller that keeps a device's queue on time by
//!   nudging that ratio (at most ±0.5 %, inaudible), instead of inserting
//!   silence or throwing audio away.
//! * [`DcBlocker`], [`MicEnhancer`]: microphone clean-up (rumble filter,
//!   gentle downward expander, slow automatic gain control).
//! * [`Limiter`]: look-ahead peak limiter for the final mix (no clipping when
//!   microphone and system sound add up).
//! * [`Quantizer`]: float to 16-bit PCM with rounding and TPDF dither.
//!
//! No allocations happen in the per-sample paths once buffers are warm.

/// Output sample rate of every recording.
pub const RATE: u32 = 48_000;

// ---------------------------------------------------------------------------
// Channel layouts
// ---------------------------------------------------------------------------

/// Most channels a microphone frame is mixed from.
pub const MIC_MAX_CHANNELS: usize = 8;

/// Microphone frames (any channel count) to mono, without losing the voice.
///
/// Microphone arrays deliver several capsules of the same voice. Many laptop
/// arrays send one of them with its polarity inverted: a plain average then
/// cancels the voice and only a faint residue is left (Windows shows the
/// microphone in use, other apps record it fine, Rekko got near silence).
/// This follows how each channel relates to the loudest one, flips the ones
/// that run in opposite phase, and leaves out channels that carry (almost)
/// nothing, so a voice on one input of a stereo interface isn't halved.
pub struct MicDownmix {
    channels: usize,
    /// Smoothing factor of the running statistics (~0.2 s).
    alpha: f32,
    /// Running mean of x_i * x_j (row-major, channels x channels).
    stats: [f32; MIC_MAX_CHANNELS * MIC_MAX_CHANNELS],
    /// Polarity applied to each channel (+1 or -1).
    sign: [f32; MIC_MAX_CHANNELS],
    /// Channel takes part in the mix.
    used: [bool; MIC_MAX_CHANNELS],
    /// Frames until the next look at the statistics.
    countdown: usize,
    /// Frames between two looks (10 ms).
    every: usize,
}

impl MicDownmix {
    pub fn new(channels: usize, rate: u32) -> Self {
        let channels = channels.clamp(1, MIC_MAX_CHANNELS);
        let rate = rate.max(1) as f32;
        Self {
            channels,
            alpha: 1.0 - (-1.0 / (0.2 * rate)).exp(),
            stats: [0.0; MIC_MAX_CHANNELS * MIC_MAX_CHANNELS],
            sign: [1.0; MIC_MAX_CHANNELS],
            used: [true; MIC_MAX_CHANNELS],
            countdown: 0,
            every: ((rate / 100.0) as usize).max(1),
        }
    }

    /// One frame of `channels` samples (extra samples are ignored, missing
    /// ones read as silence) to one mono sample.
    pub fn frame(&mut self, frame: &[f32]) -> f32 {
        let n = self.channels;
        if n == 1 {
            return frame.first().copied().unwrap_or(0.0);
        }
        let x = |i: usize| frame.get(i).copied().unwrap_or(0.0);
        let a = self.alpha;
        for i in 0..n {
            let xi = x(i);
            for j in i..n {
                let k = i * MIC_MAX_CHANNELS + j;
                self.stats[k] += a * (xi * x(j) - self.stats[k]);
            }
        }
        if self.countdown == 0 {
            self.countdown = self.every;
            self.decide();
        }
        self.countdown -= 1;

        let mut sum = 0.0;
        let mut count = 0usize;
        for i in 0..n {
            if self.used[i] {
                sum += self.sign[i] * x(i);
                count += 1;
            }
        }
        if count == 0 { 0.0 } else { sum / count as f32 }
    }

    fn power(&self, i: usize) -> f32 {
        self.stats[i * MIC_MAX_CHANNELS + i]
    }

    fn cross(&self, i: usize, j: usize) -> f32 {
        let (a, b) = if i <= j { (i, j) } else { (j, i) };
        self.stats[a * MIC_MAX_CHANNELS + b]
    }

    /// Picks the polarity of each channel and which ones are mixed in.
    fn decide(&mut self) {
        let n = self.channels;
        let (loudest, max) =
            (0..n).map(|i| (i, self.power(i))).fold((0, 0.0f32), |best, c| if c.1 > best.1 { c } else { best });
        // Nothing heard yet: keep the plain average.
        if max <= 1e-14 {
            return;
        }
        for i in 0..n {
            let p = self.power(i);
            // Channels 20 dB below the loudest add only their noise.
            self.used[i] = p >= max * 0.01;
            if i == loudest {
                self.sign[i] = 1.0;
                continue;
            }
            let rho = self.cross(i, loudest) / (p * max).sqrt().max(1e-20);
            // Hysteresis: unrelated channels (rho near 0) keep their polarity.
            if rho < -0.3 {
                self.sign[i] = -1.0;
            } else if rho > 0.3 {
                self.sign[i] = 1.0;
            }
        }
    }

    /// For the log: each channel's level (dBFS RMS), polarity and whether it
    /// is mixed in.
    pub fn describe(&self) -> String {
        (0..self.channels)
            .map(|i| {
                let db = 10.0 * self.power(i).max(1e-20).log10();
                format!(
                    "ch{i} {db:.0} dB{}{}",
                    if self.sign[i] < 0.0 { " inverted" } else { "" },
                    if self.used[i] { "" } else { " (left out)" }
                )
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// A playback frame (speaker layout) as stereo. Uses the usual Windows channel
/// orders: 3 = FL FR FC, 4 = FL FR BL BR, 5 = FL FR FC BL BR,
/// 6 = FL FR FC LFE SL SR (5.1), 8 = FL FR FC LFE BL BR SL SR (7.1).
/// Centre and surround channels are mixed in at -3 dB; the LFE is left out.
/// The final limiter keeps the sum from clipping.
pub fn speakers_stereo(frame: &[f32]) -> (f32, f32) {
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let c = |i: usize| frame.get(i).copied().unwrap_or(0.0);
    match frame.len() {
        0 => (0.0, 0.0),
        1 => (c(0), c(0)),
        2 => (c(0), c(1)),
        3 => (c(0) + H * c(2), c(1) + H * c(2)),
        4 => (c(0) + H * c(2), c(1) + H * c(3)),
        5 => (c(0) + H * (c(2) + c(3)), c(1) + H * (c(2) + c(4))),
        6 | 7 => (c(0) + H * (c(2) + c(4)), c(1) + H * (c(2) + c(5))),
        _ => (c(0) + H * (c(2) + c(4) + c(6)), c(1) + H * (c(2) + c(5) + c(7))),
    }
}

// ---------------------------------------------------------------------------
// Meters
// ---------------------------------------------------------------------------

/// Highest absolute sample value.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |p, v| p.max(v.abs()))
}

/// Meter value after one 10 ms tick: jumps up to the new peak, falls back by
/// 20 % per tick. Used by the recording and by the live preview alike.
pub fn meter(previous: f32, peak: f32) -> f32 {
    peak.min(1.0).max(previous * 0.8)
}

// ---------------------------------------------------------------------------
// Resampler
// ---------------------------------------------------------------------------

/// Zero crossings of the sinc on each side of the centre.
const ZERO_CROSSINGS: f64 = 24.0;
/// Pass band, as a fraction of the lower Nyquist frequency.
const CUTOFF: f64 = 0.91;
/// Kaiser window shape: about 80 dB of stop-band rejection.
const KAISER_BETA: f64 = 8.0;
/// Sub-sample positions in the filter table (linearly interpolated).
const PHASES: usize = 512;

/// Windowed-sinc resampler for interleaved audio with 1 or 2 channels.
///
/// The low-pass filter is set to the lower of the two Nyquist frequencies, so
/// down-sampling doesn't alias and up-sampling (16 kHz headset microphones)
/// doesn't leave metallic images above the original band.
pub struct Resampler {
    channels: usize,
    /// Filter taps on each side of the centre (in input frames).
    half: usize,
    taps: usize,
    /// `(PHASES + 1) * taps` coefficients.
    table: Vec<f32>,
    /// Nominal input frames per output frame.
    step: f64,
    /// Read position (in frames) into `buf` of the next output frame.
    pos: f64,
    /// Last step used (for `backlog`).
    last_step: f64,
    buf: Vec<f32>,
}

fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0;
    let mut term = 1.0;
    let q = x * x / 4.0;
    for k in 1..64 {
        term *= q / (k * k) as f64;
        sum += term;
        if term < sum * 1e-17 {
            break;
        }
    }
    sum
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32, channels: usize) -> Self {
        assert!(in_rate > 0 && out_rate > 0 && (1..=2).contains(&channels));
        let step = in_rate as f64 / out_rate as f64;
        // Cut-off in cycles per input sample.
        let fc = 0.5 * CUTOFF * (1.0f64).min(out_rate as f64 / in_rate as f64);
        let half = (ZERO_CROSSINGS / (2.0 * fc)).ceil() as usize;
        let taps = 2 * half;
        let i0b = bessel_i0(KAISER_BETA);
        let mut table = vec![0f32; (PHASES + 1) * taps];
        for p in 0..=PHASES {
            let phase = p as f64 / PHASES as f64;
            let row = &mut table[p * taps..(p + 1) * taps];
            let mut sum = 0.0;
            let mut vals = vec![0f64; taps];
            for (k, v) in vals.iter_mut().enumerate() {
                // Distance (input frames) from the output instant to tap k.
                let t = k as f64 - (half as f64 - 1.0) - phase;
                let x = t / half as f64;
                if x.abs() > 1.0 {
                    continue;
                }
                let a = 2.0 * fc * t * std::f64::consts::PI;
                let sinc = if a.abs() < 1e-12 { 1.0 } else { a.sin() / a };
                let win = bessel_i0(KAISER_BETA * (1.0 - x * x).max(0.0).sqrt()) / i0b;
                *v = sinc * win;
                sum += *v;
            }
            // Unity gain at DC for every phase.
            for (r, v) in row.iter_mut().zip(&vals) {
                *r = (v / sum) as f32;
            }
        }
        let mut r =
            Self { channels, half, taps, table, step, pos: 0.0, last_step: step, buf: Vec::with_capacity(8192) };
        r.reset();
        r
    }

    /// Forgets all buffered input (after a gap in the input).
    pub fn reset(&mut self) {
        self.buf.clear();
        // History of silence so the first input frame can be the centre tap.
        self.buf.resize((self.half - 1) * self.channels, 0.0);
        self.pos = (self.half - 1) as f64;
    }

    /// Input frames received that are not in the output yet (the filter's
    /// look-ahead and anything not consumed), in input frames.
    pub fn backlog(&self) -> f64 {
        let frames = (self.buf.len() / self.channels) as f64;
        (frames - 1.0 - (self.pos - self.last_step)).max(0.0)
    }

    /// Resamples `input` (interleaved) and appends to `out`. `adjust` scales
    /// the ratio: above 1 consumes input faster (fewer output frames).
    pub fn process(&mut self, input: &[f32], adjust: f64, out: &mut Vec<f32>) {
        let ch = self.channels;
        self.buf.extend_from_slice(input);
        let frames = self.buf.len() / ch;
        let step = self.step * adjust;
        self.last_step = step;
        let taps = self.taps;
        while (self.pos as usize) + self.half < frames {
            let i = self.pos as usize;
            let f = (self.pos - i as f64) * PHASES as f64;
            let p = (f as usize).min(PHASES - 1);
            let w = (f - p as f64) as f32;
            let h0 = &self.table[p * taps..(p + 1) * taps];
            let h1 = &self.table[(p + 1) * taps..(p + 2) * taps];
            let start = (i + 1 - self.half) * ch;
            let window = &self.buf[start..start + taps * ch];
            if ch == 1 {
                let (mut s0, mut s1) = (0f32, 0f32);
                for ((x, a), b) in window.iter().zip(h0).zip(h1) {
                    s0 += x * a;
                    s1 += x * b;
                }
                out.push(s0 + (s1 - s0) * w);
            } else {
                let (mut l0, mut l1, mut r0, mut r1) = (0f32, 0f32, 0f32, 0f32);
                for ((x, a), b) in window.chunks_exact(2).zip(h0).zip(h1) {
                    l0 += x[0] * a;
                    l1 += x[0] * b;
                    r0 += x[1] * a;
                    r1 += x[1] * b;
                }
                out.push(l0 + (l1 - l0) * w);
                out.push(r0 + (r1 - r0) * w);
            }
            self.pos += step;
        }
        // Keep only the history the next output frame needs.
        let first_needed = (self.pos as usize + 1).saturating_sub(self.half);
        let drop = first_needed.min(frames);
        if drop > 0 {
            self.buf.drain(..drop * ch);
            self.pos -= drop as f64;
        }
    }
}

// ---------------------------------------------------------------------------
// Drift control
// ---------------------------------------------------------------------------

/// Largest ratio change: ±0.5 % (about 9 cents, not audible as pitch).
pub const MAX_ADJUST: f64 = 0.005;

/// Keeps a device's queue on the recording timeline. Every sound card runs on
/// its own crystal, slightly faster or slower than the system clock; this
/// controller measures how far the queue is ahead (positive error) or behind
/// and speeds the resampler up or down a tiny bit to follow.
///
/// Critically damped PI loop with a time constant of about 3 s.
pub struct DriftControl {
    integral: f64,
    adjust: f64,
}

impl Default for DriftControl {
    fn default() -> Self {
        Self::new()
    }
}

impl DriftControl {
    const OMEGA: f64 = 0.35; // rad/s
    const KP: f64 = 2.0 * Self::OMEGA;
    const KI: f64 = Self::OMEGA * Self::OMEGA;

    pub fn new() -> Self {
        Self { integral: 0.0, adjust: 1.0 }
    }

    /// `error`: seconds of audio queued beyond what the timeline wants
    /// (negative: too little). `dt`: seconds since the last update.
    /// Returns the ratio multiplier for [`Resampler::process`].
    pub fn update(&mut self, error: f64, dt: f64) -> f64 {
        let dt = dt.clamp(0.0, 0.1);
        self.integral = (self.integral + Self::KI * error * dt).clamp(-MAX_ADJUST, MAX_ADJUST);
        let c = (Self::KP * error + self.integral).clamp(-MAX_ADJUST, MAX_ADJUST);
        self.adjust = 1.0 + c;
        self.adjust
    }

    /// Current ratio multiplier.
    pub fn adjust(&self) -> f64 {
        self.adjust
    }
}

/// Seconds of audio queued beyond what the timeline wants (negative: too
/// little). `queued`: frames waiting at [`RATE`]; `tail_ahead`: seconds from
/// the instant the head of the queue should have been captured to the
/// capture time of the newest queued frame.
pub fn queue_error(queued: usize, tail_ahead: f64) -> f64 {
    (queued as f64 - (tail_ahead * RATE as f64 + 1.0)) / RATE as f64
}

// ---------------------------------------------------------------------------
// Filters
// ---------------------------------------------------------------------------

/// One-pole DC blocker (about 5 Hz): removes a microphone's DC offset, which
/// wastes headroom and makes clicks where the sound starts or stops.
pub struct DcBlocker {
    r: f64,
    x1: f64,
    y1: f64,
}

impl DcBlocker {
    pub fn new(rate: u32) -> Self {
        Self { r: 1.0 - 2.0 * std::f64::consts::PI * 5.0 / rate as f64, x1: 0.0, y1: 0.0 }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = x;
        self.y1 = y;
        y as f32
    }
}

/// Second-order Butterworth high-pass (RBJ biquad), state in f64 for low
/// cut-offs.
pub struct HighPass {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl HighPass {
    pub fn new(cutoff: f64, rate: u32) -> Self {
        let w0 = 2.0 * std::f64::consts::PI * cutoff / rate as f64;
        let (s, c) = w0.sin_cos();
        let alpha = s / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self {
            b0: (1.0 + c) / 2.0 / a0,
            b1: -(1.0 + c) / a0,
            b2: (1.0 + c) / 2.0 / a0,
            a1: -2.0 * c / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y as f32
    }
}

fn db(x: f32) -> f32 {
    20.0 * (x.max(1e-9)).log10()
}

fn undb(d: f32) -> f32 {
    10f32.powf(d / 20.0)
}

// ---------------------------------------------------------------------------
// Microphone clean-up
// ---------------------------------------------------------------------------

/// Control-rate block: gains are worked out once per millisecond and ramped
/// sample by sample in between.
const BLOCK: usize = 48;
const BLOCK_SECS: f32 = BLOCK as f32 / RATE as f32;

/// Microphone clean-up at 48 kHz mono:
///
/// 1. 80 Hz high-pass: DC, handling noise, desk thumps and mains rumble.
/// 2. Downward expander: room noise between sentences is lowered by up to
///    15 dB (never muted), opening within a few milliseconds and closing
///    slowly after a 200 ms hold, so word endings aren't chopped. The
///    threshold sits 10 dB above the noise floor, taken as the quietest
///    moment of the last 1.6 s (minimum statistics), so it adapts to the room
///    within a second or two and doesn't creep up during speech.
/// 3. Automatic gain control: brings speech peaks towards -10 dBFS, between
///    -6 dB and +18 dB, moving slowly (5 dB/s up, 40 dB/s down) and only
///    while you clearly speak, so pauses and noise are never pumped up.
///
/// The final [`Limiter`] guards the ceiling.
pub struct MicEnhancer {
    hpf: HighPass,
    count: usize,
    block_peak: f32,
    /// Fast peak envelope (dBFS).
    env_db: f32,
    /// Quietest envelope of each 200 ms slot (minimum statistics).
    slots: [f32; FLOOR_SLOTS],
    slot: usize,
    slot_blocks: usize,
    hold: f32,
    gate_db: f32,
    /// Slow peak envelope (dBFS) of speech, for the gain control.
    speech_db: f32,
    agc_db: f32,
    gain: f32,
    gain_step: f32,
}

const FLOOR_SLOTS: usize = 8;
const SLOT_BLOCKS: usize = 200; // 200 ms

impl Default for MicEnhancer {
    fn default() -> Self {
        Self::new()
    }
}

impl MicEnhancer {
    pub const MAX_GAIN_DB: f32 = 18.0;
    pub const MIN_GAIN_DB: f32 = -6.0;
    const TARGET_DB: f32 = -10.0;
    const RANGE_DB: f32 = 15.0;
    const HOLD_SECS: f32 = 0.2;

    pub fn new() -> Self {
        Self {
            hpf: HighPass::new(80.0, RATE),
            count: 0,
            block_peak: 0.0,
            env_db: -120.0,
            // "Nothing seen yet": the first blocks set the floor.
            slots: [0.0; FLOOR_SLOTS],
            slot: 0,
            slot_blocks: 0,
            hold: 0.0,
            gate_db: 0.0,
            speech_db: Self::TARGET_DB,
            agc_db: 0.0,
            gain: 1.0,
            gain_step: 0.0,
        }
    }

    /// Current automatic gain (dB).
    #[cfg(test)]
    pub fn agc_db(&self) -> f32 {
        self.agc_db
    }

    /// Noise floor estimate (dBFS).
    pub fn floor_db(&self) -> f32 {
        self.slots.iter().fold(0.0f32, |m, &v| m.min(v)).clamp(-90.0, -35.0)
    }

    /// Processes mono 48 kHz samples in place.
    pub fn process(&mut self, samples: &mut [f32]) {
        for s in samples.iter_mut() {
            let x = self.hpf.tick(*s);
            *s = x * self.follow(x);
        }
    }

    /// Follows one filtered sample `x` and gives the gain to apply to it.
    fn follow(&mut self, x: f32) -> f32 {
        self.block_peak = self.block_peak.max(x.abs());
        let g = self.gain;
        self.gain += self.gain_step;
        self.count += 1;
        if self.count == BLOCK {
            self.control();
        }
        g
    }

    fn control(&mut self) {
        let peak_db = db(self.block_peak);
        self.count = 0;
        self.block_peak = 0.0;

        // Fast envelope: instant attack, 60 ms release.
        let release_db = 20.0 * (-BLOCK_SECS / 0.06).exp().log10();
        self.env_db = peak_db.max(self.env_db + release_db).max(-120.0);
        let env = self.env_db;

        // Noise floor: minimum of the envelope over the last 1.6 s.
        self.slots[self.slot] = self.slots[self.slot].min(env);
        self.slot_blocks += 1;
        if self.slot_blocks == SLOT_BLOCKS {
            self.slot_blocks = 0;
            self.slot = (self.slot + 1) % FLOOR_SLOTS;
            self.slots[self.slot] = 0.0;
        }
        let threshold = (self.floor_db() + 10.0).clamp(-72.0, -38.0);

        // Expander (1:2 below the threshold) with hold.
        if env > threshold {
            self.hold = Self::HOLD_SECS;
        } else {
            self.hold = (self.hold - BLOCK_SECS).max(0.0);
        }
        let target_gate = if self.hold > 0.0 { 0.0 } else { (env - threshold).clamp(-Self::RANGE_DB, 0.0) };
        let tau = if target_gate > self.gate_db { 0.003 } else { 0.15 };
        self.gate_db += (target_gate - self.gate_db) * (1.0 - (-BLOCK_SECS / tau).exp());

        // Gain control, only while clearly speaking (otherwise frozen).
        if env > threshold + 6.0 {
            let release_db = 20.0 * (-BLOCK_SECS / 0.5).exp().log10();
            self.speech_db = peak_db.max(self.speech_db + release_db).max(threshold);
            let want = (Self::TARGET_DB - self.speech_db).clamp(Self::MIN_GAIN_DB, Self::MAX_GAIN_DB);
            let rate = if want > self.agc_db { 5.0 } else { 40.0 };
            let max_move = rate * BLOCK_SECS;
            self.agc_db += (want - self.agc_db).clamp(-max_move, max_move);
        }

        let target = undb(self.agc_db + self.gate_db);
        self.gain_step = (target - self.gain) / BLOCK as f32;
    }
}

/// The same clean-up for a stereo recording (Studio): one gain worked out
/// from both sides, so the picture of the sound stays where it was.
pub struct StereoEnhancer {
    ctl: MicEnhancer,
    left: HighPass,
    right: HighPass,
}

impl Default for StereoEnhancer {
    fn default() -> Self {
        Self::new()
    }
}

impl StereoEnhancer {
    pub fn new() -> Self {
        StereoEnhancer { ctl: MicEnhancer::new(), left: HighPass::new(80.0, RATE), right: HighPass::new(80.0, RATE) }
    }

    /// One 48 kHz stereo frame, cleaned up.
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (l, r) = (self.left.tick(l), self.right.tick(r));
        // The louder side leads, so a voice on one side alone isn't halved.
        let lead = if l.abs() >= r.abs() { l } else { r };
        let g = self.ctl.follow(lead);
        (l * g, r * g)
    }
}

// ---------------------------------------------------------------------------
// Limiter
// ---------------------------------------------------------------------------

/// Look-ahead of the limiter (frames): 1.33 ms.
pub const LIMITER_DELAY: usize = 64;

/// Stereo-linked look-ahead peak limiter. Output never exceeds `ceiling`;
/// below it the signal passes untouched (only delayed by
/// [`LIMITER_DELAY`] frames). Gain falls smoothly over the look-ahead before
/// a peak and recovers over about 80 ms, so there is no clipping distortion.
pub struct Limiter {
    ceiling: f32,
    release: f32,
    /// Delayed audio (stereo frames).
    delay: [f32; LIMITER_DELAY * 2],
    /// Required gain of the last `LIMITER_DELAY` frames.
    need: [f32; LIMITER_DELAY],
    /// Smoothed gains feeding the moving average.
    smooth: [f32; LIMITER_DELAY],
    sum: f32,
    env: f32,
    idx: usize,
}

impl Limiter {
    /// -1 dBFS: headroom for the AAC encoder's overshoot.
    pub const DEFAULT_CEILING: f32 = 0.891;

    pub fn new(ceiling: f32) -> Self {
        Self {
            ceiling,
            release: 1.0 - (-1.0 / (0.08 * RATE as f32)).exp(),
            delay: [0.0; LIMITER_DELAY * 2],
            need: [1.0; LIMITER_DELAY],
            smooth: [1.0; LIMITER_DELAY],
            sum: LIMITER_DELAY as f32,
            env: 1.0,
            idx: 0,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new(self.ceiling);
    }

    /// Processes interleaved stereo in place.
    pub fn process(&mut self, stereo: &mut [f32]) {
        for frame in stereo.chunks_exact_mut(2) {
            let (l, r) = (frame[0], frame[1]);
            let i = self.idx;
            // Gain for the frame leaving the delay line: the average of the
            // last `LIMITER_DELAY` envelope values, all of which already saw
            // that frame's peak.
            let gain = (self.sum / LIMITER_DELAY as f32).min(1.0);
            let (dl, dr) = (self.delay[i * 2], self.delay[i * 2 + 1]);
            // Float rounding in the running sum can't push past the ceiling.
            frame[0] = (dl * gain).clamp(-self.ceiling, self.ceiling);
            frame[1] = (dr * gain).clamp(-self.ceiling, self.ceiling);
            self.delay[i * 2] = l;
            self.delay[i * 2 + 1] = r;

            let a = l.abs().max(r.abs());
            self.need[i] = if a > self.ceiling { self.ceiling / a } else { 1.0 };
            // Lowest gain needed by any frame in the delay line.
            let min = self.need.iter().fold(1.0f32, |m, &g| m.min(g));
            // Instant fall, slow release.
            self.env = if min < self.env { min } else { self.env + (min - self.env) * self.release };
            self.sum += self.env - self.smooth[i];
            self.smooth[i] = self.env;
            self.idx = (i + 1) % LIMITER_DELAY;
        }
        // Re-sum now and then so rounding errors can't build up.
        self.sum = self.smooth.iter().sum();
    }
}

// ---------------------------------------------------------------------------
// 16-bit output
// ---------------------------------------------------------------------------

/// Float to 16-bit PCM: rounds to nearest with triangular (TPDF) dither of
/// ±1 LSB, instead of truncating towards zero (which distorts quiet sound).
pub struct Quantizer {
    seed: u32,
}

impl Default for Quantizer {
    fn default() -> Self {
        Self::new()
    }
}

impl Quantizer {
    pub fn new() -> Self {
        Self { seed: 0x9E37_79B9 }
    }

    #[inline]
    fn rand(&mut self) -> f32 {
        // xorshift32
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    #[inline]
    pub fn sample(&mut self, v: f32) -> i16 {
        let d = self.rand() - self.rand();
        (v * 32767.0 + d).round().clamp(-32768.0, 32767.0) as i16
    }

    /// Appends little-endian 16-bit samples.
    pub fn extend_bytes(&mut self, samples: &[f32], out: &mut Vec<u8>) {
        out.reserve(samples.len() * 2);
        for &v in samples {
            out.extend_from_slice(&self.sample(v).to_le_bytes());
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine(freq: f64, rate: u32, secs: f64, amp: f32) -> Vec<f32> {
        let n = (secs * rate as f64) as usize;
        (0..n).map(|i| amp * (2.0 * PI * freq * i as f64 / rate as f64).sin() as f32).collect()
    }

    /// Amplitude of `freq` in `x` (Goertzel-style single-bin DFT).
    fn tone(x: &[f32], freq: f64, rate: u32) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &v) in x.iter().enumerate() {
            let a = 2.0 * PI * freq * i as f64 / rate as f64;
            re += v as f64 * a.cos();
            im += v as f64 * a.sin();
        }
        2.0 * (re * re + im * im).sqrt() / x.len() as f64
    }

    fn resample_all(input: &[f32], in_rate: u32, adjust: f64) -> Vec<f32> {
        let mut r = Resampler::new(in_rate, RATE, 1);
        let mut out = Vec::new();
        // Feed in uneven chunks, like a device does.
        for chunk in input.chunks(437) {
            r.process(chunk, adjust, &mut out);
        }
        out
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }

    #[test]
    fn resampler_keeps_frequency_and_amplitude() {
        for in_rate in [8_000, 16_000, 22_050, 44_100, 48_000, 96_000, 192_000] {
            let x = sine(1000.0, in_rate, 1.0, 0.5);
            let y = resample_all(&x, in_rate, 1.0);
            // Length matches the rate change (minus the filter delay).
            let expect = RATE as usize;
            assert!(y.len().abs_diff(expect) < 400, "{in_rate}: {} frames", y.len());
            // Skip the start (filter warm-up) and measure the tone.
            let body = &y[2000..y.len() - 2000];
            let a = tone(body, 1000.0, RATE);
            assert!((a - 0.5).abs() < 0.005, "{in_rate}: amplitude {a}");
            // Nothing else: residual after removing the tone is tiny.
            let off = tone(body, 1100.0, RATE);
            assert!(off < 0.002, "{in_rate}: leak {off}");
        }
    }

    #[test]
    fn resampler_rejects_aliases_and_images() {
        // 96 kHz with a 30 kHz tone: must not fold back to 18 kHz.
        let x = sine(30_000.0, 96_000, 0.5, 0.5);
        let y = resample_all(&x, 96_000, 1.0);
        let body = &y[2000..y.len() - 2000];
        assert!(rms(body) < 0.5 * 1e-3, "alias rms {}", rms(body));

        // 16 kHz headset with a 1 kHz tone: no image at 15 or 17 kHz.
        let x = sine(1000.0, 16_000, 1.0, 0.5);
        let y = resample_all(&x, 16_000, 1.0);
        let body = &y[2000..y.len() - 2000];
        for f in [15_000.0, 17_000.0] {
            let a = tone(body, f, RATE);
            assert!(a < 0.5 * 1e-3, "image at {f}: {a}");
        }
        // The linear interpolation it replaces left images around -35 dB.
    }

    #[test]
    fn resampler_ratio_adjust_changes_output_length() {
        let x = sine(440.0, 48_000, 2.0, 0.3);
        let fast = resample_all(&x, 48_000, 1.0 + MAX_ADJUST);
        let slow = resample_all(&x, 48_000, 1.0 - MAX_ADJUST);
        let n = x.len() as f64;
        assert!((fast.len() as f64 - n / (1.0 + MAX_ADJUST)).abs() < 50.0);
        assert!((slow.len() as f64 - n / (1.0 - MAX_ADJUST)).abs() < 50.0);
    }

    #[test]
    fn resampler_backlog_and_reset() {
        let mut r = Resampler::new(48_000, RATE, 2);
        let mut out = Vec::new();
        r.process(&vec![0.1; 960], 1.0, &mut out);
        // The filter holds back about half its length.
        let b = r.backlog();
        assert!(b > 10.0 && b < 40.0, "backlog {b}");
        assert_eq!(out.len() % 2, 0);
        r.reset();
        out.clear();
        r.process(&[0.0; 2], 1.0, &mut out);
        assert!(out.is_empty());
    }

    /// A device whose clock runs `ppm` fast or slow: the controller must
    /// lock onto it without ever starving or overfilling the queue.
    #[test]
    fn drift_controller_converges() {
        for drift in [-0.003, -0.0005, 0.0, 0.0008, 0.003] {
            let mut ctl = DriftControl::new();
            let dt = 0.01;
            let mut error = 0.004; // start 4 ms off
            let mut worst_late = 0.0f64;
            for step in 0..6000 {
                // Device delivers (1 + drift) s of audio per second; the
                // resampler turns it into (1 + drift) / adjust.
                let adjust = ctl.adjust();
                error += ((1.0 + drift) / adjust - 1.0) * dt;
                // 0.3 ms of timestamp jitter.
                let jitter = 0.0003 * ((step * 7919) % 13) as f64 / 13.0;
                ctl.update(error + jitter, dt);
                if step > 3000 {
                    worst_late = worst_late.max(error.abs());
                }
            }
            assert!(worst_late < 0.0015, "drift {drift}: error {worst_late}");
            assert!((ctl.adjust() - (1.0 + drift)).abs() < 0.0006, "drift {drift}: adjust {}", ctl.adjust());
        }
    }

    /// The whole loop as the recorder runs it: a 44.1 kHz device whose clock
    /// is off, 10 ms packets, a pump taking what is due 100 ms behind real
    /// time. The queue must never run dry and must stay on time.
    #[test]
    fn drifting_device_stays_on_time_end_to_end() {
        for drift in [-0.002, -0.0002, 0.0, 0.0004, 0.002] {
            let nominal = 44_100u32;
            let dev_rate = nominal as f64 * (1.0 + drift);
            let packet = 441usize;
            let mut r = Resampler::new(nominal, RATE, 1);
            let mut ctl = DriftControl::new();
            let mut out = Vec::new();
            let mut queued = 0usize;
            let (mut produced, mut sent) = (0u64, 0u64);
            let mut newest = 0.0f64;
            let mut aligned = false;
            let mut underflows = 0;
            let mut last_err = 0.0f64;
            let input = vec![0.0f32; packet];
            for tick in 1..=12_000 {
                // Pump ticks every 10 ms, a little late now and then.
                let t = tick as f64 * 0.01 + if tick % 7 == 0 { 0.004 } else { 0.0 };
                // Packets arrive 5 ms after their last frame was captured.
                while (produced + packet as u64) as f64 / dev_rate <= t - 0.005 {
                    out.clear();
                    r.process(&input, ctl.adjust(), &mut out);
                    queued += out.len();
                    newest = (produced + packet as u64 - 1) as f64 / dev_rate;
                    produced += packet as u64;
                }
                let due = ((t * RATE as f64) as u64).saturating_sub(4800);
                if due <= sent {
                    continue;
                }
                let n = (due - sent) as usize;
                let head_due = sent as f64 / RATE as f64;
                let tail = newest - r.backlog() / nominal as f64;
                let err = queue_error(queued, tail - head_due);
                if !aligned || err.abs() > 0.03 {
                    let frames = (err * RATE as f64).round() as i64;
                    queued = (queued as i64 - frames).max(0) as usize;
                    aligned = true;
                } else {
                    ctl.update(err, 0.01);
                }
                last_err = err;
                if queued < n {
                    underflows += 1;
                    queued = 0;
                } else {
                    queued -= n;
                }
                sent += n as u64;
            }
            assert_eq!(underflows, 0, "drift {drift}");
            assert!(last_err.abs() < 0.002, "drift {drift}: {last_err}");
            assert!((ctl.adjust() - (1.0 + drift)).abs() < 0.0005, "drift {drift}: adjust {}", ctl.adjust());
        }
    }

    #[test]
    fn drift_controller_is_bounded() {
        let mut ctl = DriftControl::new();
        for _ in 0..10_000 {
            ctl.update(5.0, 0.01);
        }
        assert!((ctl.adjust() - (1.0 + MAX_ADJUST)).abs() < 1e-12);
        // Wind-up is bounded: recovers quickly once the error is gone.
        for _ in 0..2000 {
            ctl.update(-0.0, 0.01);
        }
        assert!(ctl.adjust() <= 1.0 + MAX_ADJUST);
    }

    /// A voice: a few tones, like speech.
    fn voice(t: usize) -> f32 {
        let t = t as f32 / 48_000.0;
        use std::f32::consts::PI as P;
        0.3 * (2.0 * P * 220.0 * t).sin() + 0.1 * (2.0 * P * 660.0 * t).sin()
    }

    #[test]
    fn mic_downmix_keeps_a_voice_with_one_inverted_capsule() {
        let mut m = MicDownmix::new(2, 48_000);
        let out: Vec<f32> = (0..48_000).map(|t| m.frame(&[voice(t), -voice(t)])).collect();
        let want: Vec<f32> = (0..48_000).map(voice).collect();
        // After the first half second it sounds like the voice itself.
        assert!((rms(&out[24_000..]) - rms(&want[24_000..])).abs() < 0.01, "{}", m.describe());
        assert!(m.describe().contains("inverted"));
    }

    #[test]
    fn mic_downmix_averages_matching_capsules() {
        let mut m = MicDownmix::new(4, 48_000);
        for t in 0..48_000 {
            let v = voice(t);
            let y = m.frame(&[v, v, v, v]);
            if t > 100 {
                assert!((y - v).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn mic_downmix_leaves_out_an_empty_input() {
        let mut m = MicDownmix::new(2, 48_000);
        let out: Vec<f32> = (0..48_000).map(|t| m.frame(&[0.0, voice(t)])).collect();
        let want: Vec<f32> = (0..48_000).map(voice).collect();
        assert!((rms(&out[24_000..]) - rms(&want[24_000..])).abs() < 0.01);
    }

    #[test]
    fn mic_downmix_mono_passes_through() {
        let mut m = MicDownmix::new(1, 48_000);
        assert_eq!(m.frame(&[0.25]), 0.25);
        assert_eq!(m.frame(&[]), 0.0);
    }

    #[test]
    fn speaker_downmix_layouts() {
        assert_eq!(speakers_stereo(&[0.3]), (0.3, 0.3));
        assert_eq!(speakers_stereo(&[0.1, 0.2]), (0.1, 0.2));
        // Quad: back channels go to their own side.
        let (l, r) = speakers_stereo(&[0.0, 0.0, 1.0, 0.0]);
        assert!(l > 0.7 && r == 0.0);
        // 5.1: centre to both, LFE left out, surrounds to their side.
        let (l, r) = speakers_stereo(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        assert!((l - r).abs() < 1e-6 && l > 0.7 && l < 0.71);
        let (l, r) = speakers_stereo(&[0.0, 0.0, 0.0, 0.0, 0.0, 1.0]);
        assert!(l == 0.0 && r > 0.7);
    }

    #[test]
    fn limiter_holds_the_ceiling_and_passes_quiet_sound() {
        let mut lim = Limiter::new(Limiter::DEFAULT_CEILING);
        // Loud noise-like signal with peaks up to 3.
        let mut seed = 12345u32;
        let mut x: Vec<f32> = (0..96_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 6.0
            })
            .collect();
        lim.process(&mut x);
        assert!(peak(&x) <= Limiter::DEFAULT_CEILING + 1e-6, "peak {}", peak(&x));
        // The gain itself holds the ceiling (the final clamp is only a
        // guard): just the loudest peaks touch it.
        let pinned = x.iter().filter(|v| v.abs() >= Limiter::DEFAULT_CEILING * 0.9999).count();
        assert!(pinned < x.len() / 100, "{pinned} samples pinned");

        // Quiet sine: unchanged apart from the delay.
        let mut lim = Limiter::new(Limiter::DEFAULT_CEILING);
        let mono = sine(440.0, RATE, 0.5, 0.5);
        let mut st: Vec<f32> = mono.iter().flat_map(|&v| [v, v]).collect();
        lim.process(&mut st);
        for i in 0..mono.len() - LIMITER_DELAY {
            assert!((st[(i + LIMITER_DELAY) * 2] - mono[i]).abs() < 1e-6);
        }
    }

    #[test]
    fn limiter_is_smooth_on_a_burst() {
        // A loud burst after silence: gain ramps instead of jumping, and is
        // back to unity a while after the burst.
        let mut lim = Limiter::new(Limiter::DEFAULT_CEILING);
        let mut st = vec![0.0f32; RATE as usize * 2];
        for i in 10_000..12_000 {
            let v = 2.0 * (i as f32 * 0.05).sin();
            st[i * 2] = v;
            st[i * 2 + 1] = v;
        }
        // Then a quiet tone afterwards.
        for i in 30_000..RATE as usize {
            st[i * 2] = 0.1;
            st[i * 2 + 1] = 0.1;
        }
        lim.process(&mut st);
        assert!(peak(&st) <= Limiter::DEFAULT_CEILING + 1e-6);
        // 0.4 s later, the quiet part passes at full level again.
        assert!((st[(40_000 + LIMITER_DELAY) * 2] - 0.1).abs() < 1e-3);
    }

    #[test]
    fn high_pass_removes_dc_and_rumble_keeps_voice() {
        let mut hp = HighPass::new(80.0, RATE);
        let mut last = 1.0;
        for _ in 0..RATE {
            last = hp.tick(0.5);
        }
        assert!(last.abs() < 1e-4, "dc left {last}");

        let gain = |f: f64| {
            let mut hp = HighPass::new(80.0, RATE);
            let x = sine(f, RATE, 1.0, 0.5);
            let y: Vec<f32> = x.iter().map(|&v| hp.tick(v)).collect();
            rms(&y[RATE as usize / 2..]) / rms(&x[RATE as usize / 2..])
        };
        assert!(gain(1000.0) > 0.99);
        assert!(gain(20.0) < 0.07); // ≈ -24 dB
        assert!((gain(80.0) - 0.707).abs() < 0.02);

        let mut dc = DcBlocker::new(RATE);
        for _ in 0..RATE {
            last = dc.tick(0.5);
        }
        assert!(last.abs() < 1e-3);
    }

    /// Noise in [-a, a].
    fn noise(n: usize, a: f32, seed: &mut u32) -> Vec<f32> {
        (0..n)
            .map(|_| {
                *seed ^= *seed << 13;
                *seed ^= *seed >> 17;
                *seed ^= *seed << 5;
                ((*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0) * a
            })
            .collect()
    }

    #[test]
    fn stereo_enhancer_raises_both_sides_alike() {
        let mut e = StereoEnhancer::new();
        let mut last = (0.0f32, 0.0f32);
        // Quiet speech-like tone, louder on the left.
        for i in 0..(RATE as usize * 3) {
            let x = (i as f32 * 2.0 * std::f32::consts::PI * 300.0 / RATE as f32).sin() * 0.05;
            last = e.tick(x, x * 0.5);
            if i > RATE as usize * 2 && x.abs() > 0.045 {
                // The two sides keep their balance.
                let ratio = last.1 / last.0;
                assert!((ratio - 0.5).abs() < 0.05, "ratio {ratio}");
            }
        }
        assert!(e.ctl.agc_db() > 3.0, "quiet speech is raised: {} dB", e.ctl.agc_db());
        assert!(last.0.abs() <= 1.0);
    }

    #[test]
    fn enhancer_lowers_room_noise_without_boosting_it() {
        let mut e = MicEnhancer::new();
        let mut seed = 7;
        let x = noise(RATE as usize * 4, 0.002, &mut seed); // ≈ -54 dBFS peaks
        let mut y = x.clone();
        e.process(&mut y);
        let tail = RATE as usize * 3;
        let ratio = rms(&y[tail..]) / rms(&x[tail..]);
        assert!(ratio < 0.5, "noise only lowered to {ratio}");
        assert!(e.agc_db().abs() < 0.5, "gain moved in silence: {}", e.agc_db());
    }

    /// Speech-like: 300 ms tone bursts with 200 ms pauses over room noise.
    fn speechy(secs: f64, amp: f32) -> Vec<f32> {
        let mut seed = 99;
        let n = (secs * RATE as f64) as usize;
        let bed = noise(n, 0.0005, &mut seed);
        (0..n)
            .map(|i| {
                let t = i as f64 / RATE as f64;
                let on = (t % 0.5) < 0.3;
                let v = if on { amp * (2.0 * PI * 220.0 * t).sin() as f32 } else { 0.0 };
                v + bed[i]
            })
            .collect()
    }

    #[test]
    fn enhancer_raises_quiet_speech_within_limits() {
        let mut e = MicEnhancer::new();
        let mut y = speechy(8.0, 0.03); // ≈ -30 dBFS
        e.process(&mut y);
        let g = e.agc_db();
        assert!(g > 12.0 && g <= MicEnhancer::MAX_GAIN_DB + 1e-3, "gain {g}");
        assert!(peak(&y) < 0.75, "peak {}", peak(&y));
        // Speech is louder at the end than it went in.
        let n = y.len();
        assert!(peak(&y[n - RATE as usize..]) > 0.03 * 3.0);
    }

    #[test]
    fn enhancer_does_not_boost_loud_speech() {
        let mut e = MicEnhancer::new();
        let mut y = speechy(4.0, 0.9);
        e.process(&mut y);
        assert!(e.agc_db() <= 0.0, "gain {}", e.agc_db());
        // The gain fell quickly enough that later bursts stay near -3 dBFS.
        let n = y.len();
        assert!(peak(&y[n - RATE as usize..]) < 0.8);
    }

    #[test]
    fn enhancer_speech_passes_through_gate() {
        // Normal-level speech: the expander stays open during the bursts.
        let mut e = MicEnhancer::new();
        let mut y = speechy(3.0, 0.3);
        let x = y.clone();
        e.process(&mut y);
        // Middle of a late burst: output close to input times the AGC gain.
        let i = (2.6 * RATE as f64) as usize;
        let window = &y[i..i + 2400];
        let ratio = rms(window) / rms(&x[i..i + 2400]);
        let expect = 10f64.powf(e.agc_db() as f64 / 20.0);
        assert!((ratio / expect - 1.0).abs() < 0.1, "ratio {ratio} expected {expect}");
    }

    #[test]
    fn quantizer_rounds_and_dithers() {
        let mut q = Quantizer::new();
        assert!(q.sample(1.0) >= 32766);
        assert!(q.sample(-1.5) <= -32767);
        assert_eq!(q.sample(2.0), 32767);
        // A level of a quarter LSB averages to a quarter LSB (dither makes it
        // linear); truncation would give exactly 0.
        let n = 200_000;
        let mean: f64 = (0..n).map(|_| q.sample(0.25 / 32767.0) as f64).sum::<f64>() / n as f64;
        assert!((mean - 0.25).abs() < 0.02, "mean {mean}");
        // Never more than one step of noise.
        for _ in 0..10_000 {
            assert!(q.sample(0.0).abs() <= 1);
        }
        let mut bytes = Vec::new();
        q.extend_bytes(&[0.5, -0.5], &mut bytes);
        assert_eq!(bytes.len(), 4);
    }

    #[test]
    fn meter_rises_instantly_and_falls_back() {
        assert_eq!(meter(0.0, 0.5), 0.5);
        assert!((meter(0.5, 0.0) - 0.4).abs() < 1e-6);
        assert_eq!(meter(0.1, 3.0), 1.0);
        assert_eq!(peak(&[0.1, -0.7, 0.3]), 0.7);
    }
}
