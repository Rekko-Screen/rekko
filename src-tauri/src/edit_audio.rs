//! The sound of an edited recording: the kept parts of the recording, with
//! short fades at each cut, and silence (or music) under the intro and outro.
//! Platform independent: the recording's sound comes from a `Pieces` source
//! (Media Foundation on Windows, anything in tests).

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

/// Writes the edited sound in order.
pub struct AudioOut<'a, P> {
    timeline: &'a Timeline,
    pub cursor: AudioCursor<P>,
    /// Frames handed out so far.
    pos: u64,
    piece: Vec<i16>,
    music: Option<Music>,
}

impl<'a, P: Pieces> AudioOut<'a, P> {
    pub fn new(timeline: &'a Timeline, cursor: AudioCursor<P>) -> Self {
        AudioOut { timeline, cursor, pos: 0, piece: Vec::new(), music: None }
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
        let until = until.min(self.total());
        let source_ms = self.timeline.source_ms;
        let keeps = &self.timeline.keeps;
        while self.pos < until {
            let p = self.pos;
            let i = keeps.partition_point(|k| k.out_start * PER_MS <= p);
            let keep = i.checked_sub(1).map(|i| &keeps[i]).filter(|k| p < (k.out_start + k.len()) * PER_MS);
            match keep {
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
}
