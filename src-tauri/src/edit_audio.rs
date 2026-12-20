//! The sound of an edited recording: the kept parts of the recording, with
//! short fades at each cut, and silence (or music) under the intro and outro.
//! Platform independent: the recording's sound comes from a `Pieces` source
//! (Media Foundation on Windows, anything in tests).

use serde::{Deserialize, Serialize};

use crate::dsp::StereoEnhancer;
use crate::edit_plan::{self, Timeline};

/// 48 kHz stereo.
pub const RATE: u64 = 48_000;
pub const CH: usize = 2;
/// Frames of sound per ms.
pub const PER_MS: u64 = RATE / 1000;

/// Hands out the recording's sound in pieces: the time of each piece (100 ns
/// units) and its samples (interleaved stereo). None at the end.
pub trait Pieces {
    fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String>;
}

/// Frame index of a time in 100 ns units.
pub fn frames_at(hns: i64) -> i64 {
    (hns as i128 * RATE as i128 / 10_000_000) as i64
}

/// Reads the recording's sound forward from any point (frame 0 being the
/// start of the recording). Gaps between pieces are silence.
pub struct AudioCursor<P> {
    input: Option<P>,
    /// Interleaved stereo, starting at frame `start`.
    buf: Vec<i16>,
    start: u64,
    done: bool,
}

impl<P: Pieces> AudioCursor<P> {
    /// `input` None: a recording without sound (all silence).
    pub fn new(input: Option<P>) -> Self {
        AudioCursor { input, buf: Vec::new(), start: 0, done: false }
    }

    pub fn has_input(&self) -> bool {
        self.input.is_some()
    }

    fn end(&self) -> u64 {
        self.start + (self.buf.len() / CH) as u64
    }

    fn drop_before(&mut self, frame: u64) {
        if frame > self.start {
            let n = ((frame - self.start) as usize).min(self.buf.len() / CH);
            self.buf.drain(..n * CH);
            self.start += n as u64;
        }
    }

    /// `n` frames from frame `from` into `out`. `from` must not go back.
    pub fn take(&mut self, from: u64, n: usize, out: &mut Vec<i16>) -> Result<(), String> {
        self.drop_before(from);
        while self.end() < from + n as u64 && !self.done {
            let Some(input) = self.input.as_mut() else {
                self.done = true;
                break;
            };
            match input.next_piece()? {
                Some((ts, pcm)) => {
                    let at = frames_at(ts).max(0) as u64;
                    let end = self.end();
                    if at > end + 480 {
                        // A gap of more than 10 ms: silence, skipped outright
                        // when it is before what is asked for.
                        let mut gap = at - end;
                        if self.buf.is_empty() {
                            let skip = gap.min(from.saturating_sub(self.start));
                            self.start += skip;
                            gap -= skip;
                        }
                        self.buf.extend(std::iter::repeat_n(0i16, gap as usize * CH));
                    }
                    self.buf.extend_from_slice(&pcm[..pcm.len() / CH * CH]);
                    self.drop_before(from);
                }
                None => self.done = true,
            }
        }
        out.clear();
        out.resize(n * CH, 0);
        if from >= self.start {
            let skip = (from - self.start) as usize * CH;
            if skip < self.buf.len() {
                let avail = (self.buf.len() - skip).min(n * CH);
                out[..avail].copy_from_slice(&self.buf[skip..skip + avail]);
            }
        }
        Ok(())
    }
}

/// Music under the intro and the outro: it starts with each card and
/// fades out before the card ends.
pub struct Music {
    /// 48 kHz stereo, from the start of the music file.
    pub pcm: Vec<i16>,
    /// 0 to 1.
    pub gain: f32,
}

/// How long the music fades in on the outro, and out at the end of a card.
const MUSIC_IN_MS: f64 = 600.0;
const INTRO_MUSIC_OUT_MS: f64 = 700.0;
const OUTRO_MUSIC_OUT_MS: f64 = 1500.0;

impl Music {
    /// The music's level `t` ms into a card of `len` ms.
    fn level(&self, t: f64, len: f64, outro: bool) -> f32 {
        let fade_in = if outro { MUSIC_IN_MS } else { 30.0 };
        let fade_out = if outro { OUTRO_MUSIC_OUT_MS } else { INTRO_MUSIC_OUT_MS }.min(len / 2.0).max(1.0);
        let k = (t / fade_in).min((len - t) / fade_out).clamp(0.0, 1.0);
        self.gain * (k * k) as f32
    }

    /// Sample `frame` (one channel) of the music; silence after its end.
    fn sample(&self, frame: u64, ch: usize) -> i16 {
        self.pcm.get(frame as usize * CH + ch).copied().unwrap_or(0)
    }
}

/// Music under the whole video (Studio), looped, lowered while someone
/// speaks.
pub struct Bed {
    /// 48 kHz stereo.
    pub pcm: Vec<i16>,
    /// 0 to 1.
    pub gain: f32,
}

/// Follows the voice and says how loud the music under it may be: lowered
/// quickly when someone speaks, back up slowly once they have stopped.
#[derive(Clone, Copy, Debug)]
pub struct Duck {
    env: f32,
    gain: f32,
    /// Frames left before the music may come back up.
    hold: u32,
}

impl Default for Duck {
    fn default() -> Self {
        Duck { env: 0.0, gain: 1.0, hold: 0 }
    }
}

impl Duck {
    /// The music's level while someone speaks.
    pub const LOW: f32 = 0.22;
    /// A voice louder than this (0 to 1) counts as speaking (about -34 dB).
    const SPEAKING: f32 = 0.02;
    /// Envelope: up in 5 ms, down in 250 ms.
    const ENV_UP: f32 = 1.0 / (0.005 * RATE as f32);
    const ENV_DOWN: f32 = 1.0 / (0.25 * RATE as f32);
    /// Music: down in 80 ms, up in 700 ms after a 350 ms wait.
    const DOWN: f32 = 1.0 / (0.08 * RATE as f32);
    const UP: f32 = 1.0 / (0.7 * RATE as f32);
    const HOLD: u32 = (0.35 * RATE as f32) as u32;

    /// One frame with the voice at `level` (0 to 1): the music's level.
    pub fn step(&mut self, level: f32) -> f32 {
        let k = if level > self.env { Self::ENV_UP } else { Self::ENV_DOWN };
        self.env += (level - self.env) * k.min(1.0);
        if self.env > Self::SPEAKING {
            self.hold = Self::HOLD;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        let (target, k) = if self.hold > 0 { (Self::LOW, Self::DOWN) } else { (1.0, Self::UP) };
        self.gain += (target - self.gain) * k;
        self.gain
    }
}

/// A part of the sound made louder, quieter or silent (Studio), in
/// recording time.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Region {
    pub start_ms: u64,
    pub end_ms: u64,
    /// [`MUTE_DB`] or lower is silence.
    pub gain_db: f32,
}

/// How Studio changes the recording's sound.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Sound {
    /// Volume of the whole sound, in dB (0 as recorded).
    pub gain_db: f32,
    /// Both sides mixed into one, the same in each ear.
    pub mono: bool,
    /// Voice clean-up: rumble, room noise between sentences, even level.
    pub enhance: bool,
    pub regions: Vec<Region>,
}

/// At or below this, a part is silent.
pub const MUTE_DB: f32 = -60.0;
/// The whole sound's volume stays within these.
pub const GAIN_MIN_DB: f32 = -24.0;
pub const GAIN_MAX_DB: f32 = 12.0;
/// A part's volume changes over this long at each edge, so there's no click.
const REGION_RAMP_MS: f64 = 30.0;

fn undb(db: f32) -> f32 {
    if db <= MUTE_DB {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

impl Sound {
    /// Values in range, parts in order and at least 50 ms long.
    pub fn checked(&self) -> Sound {
        let clamp = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        let mut regions: Vec<Region> = self
            .regions
            .iter()
            .filter(|r| r.end_ms >= r.start_ms + 50)
            .map(|r| Region { gain_db: clamp(r.gain_db, MUTE_DB, GAIN_MAX_DB), ..*r })
            .collect();
        regions.sort_by_key(|r| r.start_ms);
        Sound { gain_db: clamp(self.gain_db, GAIN_MIN_DB, GAIN_MAX_DB), mono: self.mono, enhance: self.enhance, regions }
    }

    /// The sound comes out as recorded.
    pub fn is_plain(&self) -> bool {
        self.gain_db.abs() < 0.01 && !self.mono && !self.enhance && self.regions.iter().all(|r| r.gain_db.abs() < 0.01)
    }

    /// Volume of the parts at `ms` in recording time (1 outside them).
    pub fn region_gain(&self, ms: f64) -> f32 {
        let mut g = 1.0f32;
        for r in &self.regions {
            let (a, b) = (r.start_ms as f64, r.end_ms as f64);
            if ms < a || ms >= b {
                continue;
            }
            let k = ((ms - a) / REGION_RAMP_MS).min((b - ms) / REGION_RAMP_MS).clamp(0.0, 1.0) as f32;
            g *= 1.0 + (undb(r.gain_db) - 1.0) * k;
        }
        g
    }
}

/// Keeps a raised sound from clipping: untouched up to 0.95, then rounded
/// off so it never goes past 1.
fn soft_clip(x: f32) -> f32 {
    const KNEE: f32 = 0.95;
    let a = x.abs();
    if a <= KNEE {
        x
    } else {
        let rest = 1.0 - KNEE;
        x.signum() * (KNEE + rest * ((a - KNEE) / rest).tanh())
    }
}

/// Applies a [`Sound`] to the recording's sound as it is handed out.
struct SoundFx {
    sound: Sound,
    gain: f32,
    enhancer: Option<StereoEnhancer>,
}

impl SoundFx {
    fn new(sound: Sound) -> Option<SoundFx> {
        let sound = sound.checked();
        if sound.is_plain() {
            return None;
        }
        let enhancer = sound.enhance.then(StereoEnhancer::new);
        Some(SoundFx { gain: undb(sound.gain_db), sound, enhancer })
    }

    /// One stereo frame at `src_ms` (recording time).
    fn frame(&mut self, l: i16, r: i16, src_ms: f64) -> (f32, f32) {
        let (mut l, mut r) = (l as f32 / 32768.0, r as f32 / 32768.0);
        if let Some(e) = self.enhancer.as_mut() {
            (l, r) = e.tick(l, r);
        }
        if self.sound.mono {
            let m = (l + r) * 0.5;
            (l, r) = (m, m);
        }
        let g = self.gain * self.sound.region_gain(src_ms);
        (soft_clip(l * g) * 32767.0, soft_clip(r * g) * 32767.0)
    }
}

/// How long the music under the video fades in at the start and out at
/// the end, in ms.
const BED_IN_MS: f64 = 1500.0;
const BED_OUT_MS: f64 = 3000.0;

/// Writes the edited sound in order.
pub struct AudioOut<'a, P> {
    timeline: &'a Timeline,
    pub cursor: AudioCursor<P>,
    /// Frames handed out so far.
    pos: u64,
    piece: Vec<i16>,
    music: Option<Music>,
    bed: Option<Bed>,
    duck: Duck,
    /// The music under the video, made way for the cards' music (0 to 1).
    bed_cards: f32,
    sound: Option<SoundFx>,
}

impl<'a, P: Pieces> AudioOut<'a, P> {
    pub fn new(timeline: &'a Timeline, cursor: AudioCursor<P>) -> Self {
        AudioOut { timeline, cursor, pos: 0, piece: Vec::new(), music: None, bed: None, duck: Duck::default(), bed_cards: 1.0, sound: None }
    }

    /// Changes the recording's sound as Studio was told (volume, parts,
    /// one side, clean-up).
    pub fn with_sound(mut self, sound: Option<Sound>) -> Self {
        self.sound = sound.and_then(SoundFx::new);
        self
    }

    /// Plays `bed` under the whole video, lowered under the voice.
    pub fn with_bed(mut self, bed: Option<Bed>) -> Self {
        self.bed = bed.filter(|b| b.pcm.len() >= CH && b.gain > 0.0);
        self
    }

    /// Mixes the music under the video into output frames `from..` held in
    /// `out` (16-bit little-endian stereo).
    fn mix_bed(&mut self, from: u64, out: &mut [u8]) {
        let Some(bed) = self.bed.as_ref() else { return };
        let t = self.timeline;
        let total_ms = t.output_ms() as f64;
        let frames = (bed.pcm.len() / CH) as u64;
        let intro_end = t.intro_ms * PER_MS;
        let outro_start = (t.output_ms() - t.outro_ms) * PER_MS;
        let cards_music = self.music.is_some();
        // Making way for the cards' music, over about 300 ms.
        let way = 1.0 / (0.3 * RATE as f32);
        for (j, f) in out.chunks_exact_mut(CH * 2).enumerate() {
            let frame = from + j as u64;
            let mut level = 0f32;
            for c in 0..CH {
                let v = i16::from_le_bytes([f[c * 2], f[c * 2 + 1]]);
                level = level.max((v as f32 / 32768.0).abs());
            }
            let on_card = frame < intro_end || (t.outro_ms > 0 && frame >= outro_start);
            let to = if cards_music && on_card { 0.0 } else { 1.0 };
            self.bed_cards += (to - self.bed_cards) * way;
            let duck = self.duck.step(level);
            let ms = frame as f64 / PER_MS as f64;
            let edge = (ms / BED_IN_MS).min((total_ms - ms) / BED_OUT_MS).clamp(0.0, 1.0) as f32;
            let g = bed.gain * duck * edge * edge * self.bed_cards * (1.0 - t.dim_at(ms));
            if g <= 0.0005 {
                continue;
            }
            let at = (frame % frames) as usize * CH;
            for c in 0..CH {
                let v = i16::from_le_bytes([f[c * 2], f[c * 2 + 1]]) as f32;
                let m = bed.pcm[at + c] as f32 * g;
                let mixed = (v + m).round().clamp(-32768.0, 32767.0) as i16;
                f[c * 2..c * 2 + 2].copy_from_slice(&mixed.to_le_bytes());
            }
        }
    }

    /// Plays `music` under the intro and the outro.
    pub fn with_music(mut self, music: Option<Music>) -> Self {
        self.music = music.filter(|m| !m.pcm.is_empty() && m.gain > 0.0);
        self
    }

    /// Silence, or the music if a card is playing, for output frames
    /// `from..to`.
    fn between(&self, from: u64, to: u64, out: &mut Vec<u8>) {
        let t = self.timeline;
        let intro_end = t.intro_ms * PER_MS;
        let outro_start = (t.output_ms() - t.outro_ms) * PER_MS;
        let Some(music) = self.music.as_ref() else {
            out.extend(std::iter::repeat_n(0u8, (to - from) as usize * CH * 2));
            return;
        };
        for f in from..to {
            let card = if f < intro_end {
                Some((f, t.intro_ms as f64, false))
            } else if t.outro_ms > 0 && f >= outro_start {
                Some((f - outro_start, t.outro_ms as f64, true))
            } else {
                None
            };
            for c in 0..CH {
                let v = match card {
                    Some((at, len, outro)) => {
                        let g = music.level(at as f64 / PER_MS as f64, len, outro);
                        (music.sample(at, c) as f32 * g).round() as i16
                    }
                    None => 0,
                };
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
    }

    /// Frames in the whole edited video.
    pub fn total(&self) -> u64 {
        self.timeline.output_ms() * PER_MS
    }

    /// The edited sound up to output frame `until`, as 16-bit little-endian
    /// bytes in `out`.
    pub fn until(&mut self, until: u64, out: &mut Vec<u8>) -> Result<(), String> {
        out.clear();
        let from = self.pos;
        self.voice_until(until, out)?;
        self.mix_bed(from, out);
        Ok(())
    }

    fn voice_until(&mut self, until: u64, out: &mut Vec<u8>) -> Result<(), String> {
        let until = until.min(self.total());
        let source_ms = self.timeline.source_ms;
        let keeps = &self.timeline.keeps;
        while self.pos < until {
            let p = self.pos;
            let i = keeps.partition_point(|k| k.out_start * PER_MS <= p);
            let keep = i.checked_sub(1).map(|i| &keeps[i]).filter(|k| p < (k.out_start + k.out_len()) * PER_MS);
            match keep {
                Some(k) if k.sped_up() => {
                    // A wait played faster: no sound (a sped-up voice or
                    // keyboard would only be noise).
                    let a = k.out_start * PER_MS;
                    let n = (a + k.out_len() * PER_MS).min(until) - p;
                    out.resize(out.len() + n as usize * CH * 2, 0);
                    self.pos += n;
                }
                Some(k) => {
                    let a = k.out_start * PER_MS;
                    let n = (a + k.len() * PER_MS).min(until) - p;
                    let into = p - a;
                    let len = k.len() as f64;
                    let held_after = i == keeps.len() && self.timeline.hold_ms > 0;
                    let (fade_in, fade_out) = (k.src_start > 0, k.src_end < source_ms || held_after);
                    self.cursor.take(k.src_start * PER_MS + into, n as usize, &mut self.piece)?;
                    out.reserve(self.piece.len() * 2);
                    for (j, f) in self.piece.chunks_exact(CH).enumerate() {
                        let t = (into + j as u64) as f64 / PER_MS as f64;
                        let out_ms = (k.out_start as f64) + t;
                        let g = edit_plan::edge_gain(t, len, fade_in, fade_out) * (1.0 - self.timeline.dim_at(out_ms));
                        if let Some(fx) = self.sound.as_mut() {
                            let (l, r) = fx.frame(f[0], f[1], k.src_start as f64 + t);
                            for v in [l, r] {
                                let v = (v * g).round().clamp(-32768.0, 32767.0) as i16;
                                out.extend_from_slice(&v.to_le_bytes());
                            }
                            continue;
                        }
                        for s in f {
                            let v = if g >= 1.0 { *s } else { (*s as f32 * g).round() as i16 };
                            out.extend_from_slice(&v.to_le_bytes());
                        }
                    }
                    self.pos += n;
                }
                None => {
                    // Intro, held last picture, outro: silence (or the cards'
                    // music) up to the next kept part.
                    let next = keeps.get(i).map_or(until, |k| k.out_start * PER_MS).min(until).max(p + 1);
                    self.between(p, next, out);
                    self.pos = next;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pieces of 10 ms whose samples are their frame index (mod 30000), with
    /// some pieces missing.
    struct Ramp {
        at: u64,
        end: u64,
        holes: Vec<(u64, u64)>,
    }

    impl Pieces for Ramp {
        fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
            while self.at < self.end {
                let a = self.at;
                self.at += 480;
                if self.holes.iter().any(|h| a >= h.0 && a < h.1) {
                    continue;
                }
                let pcm = (a..a + 480).flat_map(|f| [(f % 30000) as i16, -((f % 30000) as i16)]).collect();
                return Ok(Some(((a as i128 * 10_000_000 / RATE as i128) as i64, pcm)));
            }
            Ok(None)
        }
    }

    fn ramp(seconds: u64) -> Ramp {
        Ramp { at: 0, end: seconds * RATE, holes: Vec::new() }
    }

    #[test]
    fn cursor_reads_any_point_forward() {
        let mut c = AudioCursor::new(Some(ramp(3)));
        let mut out = Vec::new();
        c.take(100, 10, &mut out).unwrap();
        assert_eq!(out[0], 100);
        assert_eq!(out[1], -100);
        assert_eq!(out[18], 109);
        c.take(50_000, 4, &mut out).unwrap();
        assert_eq!(out[0], (50_000 % 30000) as i16);
        // Past the end: silence.
        c.take(3 * RATE - 2, 4, &mut out).unwrap();
        assert_eq!(out, vec![(143_998 % 30000) as i16, -((143_998 % 30000) as i16), (143_999 % 30000) as i16, -((143_999 % 30000) as i16), 0, 0, 0, 0]);
        // Memory stays small.
        assert!(c.buf.len() < 2 * 48_000);
    }

    #[test]
    fn cursor_fills_gaps_with_silence() {
        let mut c = AudioCursor::new(Some(Ramp { at: 0, end: 2 * RATE, holes: vec![(48_000, 72_000)] }));
        let mut out = Vec::new();
        c.take(47_998, 4, &mut out).unwrap();
        assert_eq!(out[0], 17_998);
        assert_eq!(out[4], 0);
        c.take(72_000, 1, &mut out).unwrap();
        assert_eq!(out[0], (72_000 % 30000) as i16);
        // No sound at all.
        let mut none: AudioCursor<Ramp> = AudioCursor::new(None);
        none.take(10, 3, &mut out).unwrap();
        assert_eq!(out, vec![0; 6]);
    }

    /// A steady tone of `v` on both sides.
    struct Flat {
        at: u64,
        end: u64,
        v: i16,
    }

    impl Pieces for Flat {
        fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
            if self.at >= self.end {
                return Ok(None);
            }
            let a = self.at;
            self.at += 480;
            Ok(Some(((a as i128 * 10_000_000 / RATE as i128) as i64, vec![self.v; 960])))
        }
    }

    #[test]
    fn sound_regions_mute_and_raise_parts() {
        let s = Sound {
            regions: vec![
                Region { start_ms: 1000, end_ms: 2000, gain_db: -80.0 },
                Region { start_ms: 3000, end_ms: 4000, gain_db: 6.0 },
                Region { start_ms: 5000, end_ms: 5010, gain_db: -80.0 },
            ],
            ..Default::default()
        }
        .checked();
        assert_eq!(s.regions.len(), 2, "too short a part is dropped");
        assert_eq!(s.regions[0].gain_db, MUTE_DB);
        assert_eq!(s.region_gain(500.0), 1.0);
        assert_eq!(s.region_gain(1500.0), 0.0);
        assert!(s.region_gain(1010.0) > 0.5, "ramps in, no click");
        assert!((s.region_gain(3500.0) - 1.995).abs() < 0.01);
        assert!(!s.is_plain());
        assert!(Sound::default().is_plain());
        let wild = Sound { gain_db: f32::NAN, ..Default::default() }.checked();
        assert_eq!(wild.gain_db, 0.0);
        assert_eq!(Sound { gain_db: 40.0, ..Default::default() }.checked().gain_db, GAIN_MAX_DB);
    }

    #[test]
    fn edited_sound_takes_the_studio_volume() {
        let tl = Timeline::new(6_000, &[], 0, 0);
        let sound = Sound { gain_db: -6.0, regions: vec![Region { start_ms: 2000, end_ms: 4000, gain_db: MUTE_DB }], ..Default::default() };
        let mut a = AudioOut::new(&tl, AudioCursor::new(Some(Flat { at: 0, end: 6 * RATE, v: 10_000 }))).with_sound(Some(sound));
        let mut out = Vec::new();
        a.until(a.total(), &mut out).unwrap();
        let s = samples(&out);
        let at = |ms: u64| s[(ms * PER_MS) as usize * CH];
        assert!((at(1000) - 5012).abs() < 30, "-6 dB: {}", at(1000));
        assert_eq!(at(3000), 0, "muted part");
        assert!((at(5000) - 5012).abs() < 30);
        // Mono: both sides the same.
        let mut m = AudioOut::new(&tl, AudioCursor::new(Some(ramp(6)))).with_sound(Some(Sound { mono: true, ..Default::default() }));
        m.until(m.total(), &mut out).unwrap();
        let s = samples(&out);
        assert!(s.chunks_exact(2).all(|f| f[0] == f[1]));
        // Raised a lot, it never clips.
        let mut loud = AudioOut::new(&tl, AudioCursor::new(Some(Flat { at: 0, end: 6 * RATE, v: 30_000 }))).with_sound(Some(Sound { gain_db: 12.0, ..Default::default() }));
        loud.until(loud.total(), &mut out).unwrap();
        assert!(samples(&out).iter().all(|v| *v > -32768), "rounded off below the hard limit");
        // Plain settings change nothing.
        let mut same = AudioOut::new(&tl, AudioCursor::new(Some(ramp(6)))).with_sound(Some(Sound::default()));
        same.until(same.total(), &mut out).unwrap();
        assert_eq!(samples(&out)[200], 100);
    }

    fn samples(bytes: &[u8]) -> Vec<i16> {
        bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    #[test]
    fn edited_sound_follows_the_timeline() {
        // 10 s recording, 2 s to 4 s cut, 1 s intro and outro.
        let tl = Timeline::new(10_000, &[(2_000, 4_000)], 1_000, 1_000);
        let mut a = AudioOut::new(&tl, AudioCursor::new(Some(ramp(10))));
        assert_eq!(a.total(), 10_000 * PER_MS);
        let mut all = Vec::new();
        let mut out = Vec::new();
        // Asked for in odd steps, like one video frame at a time.
        let mut until = 0;
        while until < a.total() {
            until += 1601;
            a.until(until, &mut out).unwrap();
            all.extend_from_slice(&out);
        }
        let s = samples(&all);
        assert_eq!(s.len() as u64, a.total() * CH as u64);
        let at = |ms: u64| s[(ms * PER_MS) as usize * CH];
        assert_eq!(at(500), 0, "intro is silent");
        assert_eq!(at(1_000), 0, "recording starts at frame 0");
        assert_eq!(at(1_500), (500 * PER_MS) as i16);
        // Just before the cut: fading out; just after: fading in.
        let before = s[((3_000 * PER_MS) as usize - 1) * CH];
        assert!(before.abs() < 100, "{before}");
        let after = s[(3_000 * PER_MS) as usize * CH];
        assert_eq!(after, 0);
        // Well after the cut the recording continues at 4 s.
        assert_eq!(at(3_500), ((4_500 * PER_MS) % 30000) as i16);
        assert_eq!(at(9_500), 0, "outro is silent");
    }

    #[test]
    fn the_sound_fades_with_the_picture_at_the_end() {
        // 4 s recording with words to the end: 5 s held and dimming, 1 s outro.
        let tl = Timeline::new(4_000, &[], 0, 1_000).with_end_fade(Some(3_000));
        assert_eq!(tl.hold_ms, 4_000);
        let mut a = AudioOut::new(&tl, AudioCursor::new(Some(ramp(4))));
        assert_eq!(a.total(), 9_000 * PER_MS);
        let mut out = Vec::new();
        a.until(a.total(), &mut out).unwrap();
        let s = samples(&out);
        let at = |ms: u64| s[(ms * PER_MS) as usize * CH];
        assert_eq!(at(2_000), ((2_000 * PER_MS) % 30000) as i16, "before the last word: as recorded");
        let raw = ((3_900 * PER_MS) % 30000) as i16;
        let quieter = at(3_900);
        assert!(quieter > 0 && quieter < raw, "{quieter} vs {raw}");
        // The recording ends while dimming: it fades out, then silence.
        assert!(s[((4_000 * PER_MS) as usize - 1) * CH].abs() < 100);
        assert_eq!(at(5_000), 0);
    }

    #[test]
    fn music_plays_under_the_cards_only() {
        // 4 s recording, 1 s intro, 2 s outro, music of a constant level.
        let t = Timeline::new(4000, &[], 1000, 2000);
        let music = Music { pcm: vec![10_000i16; RATE as usize * 3 * CH], gain: 0.5 };
        let mut out = AudioOut::new(&t, AudioCursor::new(Some(ramp(4)))).with_music(Some(music));
        let mut bytes = Vec::new();
        out.until(out.total(), &mut bytes).unwrap();
        let left: Vec<i16> = bytes.chunks_exact(4).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let at = |ms: u64| left[(ms * PER_MS) as usize];
        assert_eq!(at(0), 0, "starts from silence");
        assert_eq!(at(200), 5000, "intro music at half level");
        assert!(at(900) < 5000 && at(900) > 0, "fading out before the video");
        assert_eq!(at(1500), (500 * PER_MS % 30000) as i16, "the recording itself");
        assert!(at(5100) > 0 && at(5100) < 5000, "fading in on the outro");
        assert_eq!(at(5800), 5000);
        assert!(at(6900) < 1000, "fading out at the end");
        // Without music the cards are silent.
        let mut out = AudioOut::new(&t, AudioCursor::new(Some(ramp(4))));
        out.until(out.total(), &mut bytes).unwrap();
        assert!(bytes[..(1000 * PER_MS) as usize * 4].iter().all(|&b| b == 0));
    }

    #[test]
    fn the_music_goes_down_while_someone_speaks() {
        let mut d = Duck::default();
        // Silence: full level.
        for _ in 0..RATE {
            d.step(0.0);
        }
        assert!((d.step(0.0) - 1.0).abs() < 0.01);
        // Half a second of voice: quickly down to the low level.
        let mut g = 1.0;
        for i in 0..RATE / 2 {
            g = d.step(if i % 2 == 0 { 0.3 } else { -0.0 });
        }
        assert!((g - Duck::LOW).abs() < 0.02, "{g}");
        // Just after the voice it waits, then comes back up slowly.
        for _ in 0..(RATE / 10) {
            g = d.step(0.0);
        }
        assert!(g < 0.3, "still low just after: {g}");
        for _ in 0..(RATE * 3) {
            g = d.step(0.0);
        }
        assert!(g > 0.95, "back up: {g}");
    }

    #[test]
    fn music_under_the_video_loops_and_steps_aside() {
        // 6 s of silence with a voice from 2 s to 4 s; one second of music.
        struct Voice;
        impl Pieces for Voice {
            fn next_piece(&mut self) -> Result<Option<(i64, Vec<i16>)>, String> {
                Ok(None)
            }
        }
        let t = Timeline::new(6000, &[], 0, 0);
        let bed = Bed { pcm: vec![8_000i16; RATE as usize * CH], gain: 0.5 };
        let mut out = AudioOut::new(&t, AudioCursor::<Voice>::new(None)).with_bed(Some(bed));
        let mut bytes = Vec::new();
        out.until(out.total(), &mut bytes).unwrap();
        let left: Vec<i16> = bytes.chunks_exact(4).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let at = |ms: u64| left[(ms * PER_MS) as usize];
        assert!(at(100) < at(2000), "fades in: {} {}", at(100), at(2000));
        assert_eq!(at(2000), 4000, "plays (looped) at its level");
        assert!(at(5900) < 500, "fades out at the end: {}", at(5900));

        // With a voice, the music goes down under it.
        let t = Timeline::new(12_000, &[], 0, 0);
        let mut bytes = vec![0u8; (12_000 * PER_MS) as usize * 4];
        for (i, f) in bytes.chunks_exact_mut(4).enumerate() {
            let ms = i as u64 / PER_MS;
            if (2000..4000).contains(&ms) {
                let v: i16 = if i % 2 == 0 { 9_000 } else { -9_000 };
                f[..2].copy_from_slice(&v.to_le_bytes());
                f[2..].copy_from_slice(&v.to_le_bytes());
            }
        }
        let bed = Bed { pcm: vec![8_000i16; RATE as usize * CH], gain: 0.5 };
        let mut out = AudioOut::new(&t, AudioCursor::<Voice>::new(None)).with_bed(Some(bed));
        out.mix_bed(0, &mut bytes);
        let left: Vec<i16> = bytes.chunks_exact(4).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let music_at = |ms: u64| {
            let i = (ms * PER_MS) as usize;
            // The voice alternates sign; the music adds to both.
            (left[i] as i32 + left[i + 1] as i32) / 2
        };
        assert!((music_at(1900) - 4000).abs() < 50, "before the voice: {}", music_at(1900));
        let under = music_at(3000);
        assert!(under < 1200 && under > 400, "under the voice: {under}");
        assert!(music_at(7000) > 3500, "back after the voice: {}", music_at(7000));
    }
}
