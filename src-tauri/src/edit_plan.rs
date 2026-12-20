//! What the editing pass after a recording cuts, and how times move.
//!
//! - `Envelope`: loudness of the microphone, 10 ms at a time.
//! - `silence_cuts`: long pauses, kept short instead of removed, and never
//!   while something happens on screen.
//! - `redo_cuts`: the sentence before each "Redo last sentence" mark.
//! - `Timeline`: the kept parts of the recording, plus the intro and outro,
//!   and the mapping between recording time and video time.
//! - `chapters_text`, `Cue`, `split_cues`, `srt`: chapters and subtitles.
//!
//! Platform independent; all times are milliseconds.

/// Length of one envelope step.
pub const STEP_MS: u64 = 10;
/// Loudness of digital silence.
pub const FLOOR_DB: f32 = -100.0;

/// Loudness (dB, full scale) of 16-bit stereo audio at 48 kHz, one value per
/// 10 ms, built from chunks of any size.
pub struct Envelope {
    db: Vec<f32>,
    sum: f64,
    count: usize,
    per_step: usize,
    /// A left sample waiting for its right one when a chunk ends mid-pair.
    half: Option<i16>,
}

impl Default for Envelope {
    fn default() -> Self {
        Self::new()
    }
}

impl Envelope {
    pub fn new() -> Self {
        Envelope { db: Vec::new(), sum: 0.0, count: 0, per_step: 48_000 * STEP_MS as usize / 1000, half: None }
    }

    /// Adds interleaved stereo samples.
    pub fn push(&mut self, stereo: &[i16]) {
        let mut rest = stereo;
        if let (Some(l), Some((&r, tail))) = (self.half, rest.split_first()) {
            self.half = None;
            self.add(l, r);
            rest = tail;
        }
        let mut pairs = rest.chunks_exact(2);
        for pair in &mut pairs {
            self.add(pair[0], pair[1]);
        }
        if let [l] = pairs.remainder() {
            self.half = Some(*l);
        }
    }

    fn add(&mut self, l: i16, r: i16) {
        let m = (l as f64 + r as f64) / 2.0;
        self.sum += m * m;
        self.count += 1;
        if self.count == self.per_step {
            self.close();
        }
    }

    fn close(&mut self) {
        let rms = (self.sum / self.count.max(1) as f64).sqrt() / 32768.0;
        self.db.push(if rms > 0.0 { (20.0 * rms.log10()) as f32 } else { FLOOR_DB }.max(FLOOR_DB));
        self.sum = 0.0;
        self.count = 0;
    }

    pub fn finish(mut self) -> Vec<f32> {
        if self.count > 0 {
            self.close();
        }
        self.db
    }
}

/// The level under which the microphone counts as quiet: 10 dB over the
/// background noise (the quietest tenth of the recording), kept between
/// -55 and -32 dB so a very quiet or very noisy room still works.
pub fn quiet_threshold(env: &[f32]) -> f32 {
    if env.is_empty() {
        return -45.0;
    }
    let mut sorted: Vec<f32> = env.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return -45.0;
    }
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p10 = sorted[sorted.len() / 10];
    (p10 + 10.0).clamp(-55.0, -32.0)
}

/// Quiet stretches: (start, end) in ms, at least `min_ms` long. A burst
/// shorter than 60 ms (a click, a breath) does not break a quiet stretch.
pub fn quiet_runs(env: &[f32], threshold: f32, min_ms: u64) -> Vec<(u64, u64)> {
    let loud: Vec<bool> = env.iter().map(|v| *v >= threshold).collect();
    let mut cleaned = loud.clone();
    let mut i = 0;
    while i < loud.len() {
        if loud[i] {
            let start = i;
            while i < loud.len() && loud[i] {
                i += 1;
            }
            let short = (i - start) as u64 * STEP_MS <= 60;
            let quiet_around = start > 0 && i < loud.len();
            if short && quiet_around {
                cleaned[start..i].iter_mut().for_each(|v| *v = false);
            }
        } else {
            i += 1;
        }
    }
    let mut runs = Vec::new();
    let mut i = 0;
    while i < cleaned.len() {
        if cleaned[i] {
            i += 1;
            continue;
        }
        let start = i;
        while i < cleaned.len() && !cleaned[i] {
            i += 1;
        }
        let (a, b) = (start as u64 * STEP_MS, i as u64 * STEP_MS);
        if b - a >= min_ms {
            runs.push((a, b));
        }
    }
    runs
}

/// Pauses of at least this long are shortened.
pub const SILENCE_MIN_MS: u64 = 1500;
/// What is left of a pause at each side (a shortened pause lasts 0.7 s, a
/// natural breath, not a jump).
pub const SILENCE_PAD_MS: u64 = 350;
/// At least this much of the recording plays between two cuts, so cuts never
/// come in quick bursts.
pub const MIN_KEEP_MS: u64 = 2000;
/// A cut blends the picture before it into the picture after it this long.
pub const CROSSFADE_MS: u64 = 160;
/// Nothing is cut this close to a click, a keystroke or scrolling.
pub const ACTIVITY_GUARD_MS: u64 = 1000;
/// Pieces of a cut shorter than this are kept.
const MIN_CUT_MS: u64 = 300;

/// Parts to remove because nobody speaks: pauses of a second or more, minus
/// a quarter second at each end, and never within a second of something
/// happening on screen (`activity`, ms).
pub fn silence_cuts(env: &[f32], activity: &[u64], duration_ms: u64) -> Vec<(u64, u64)> {
    let threshold = quiet_threshold(env);
    let mut guards: Vec<(u64, u64)> = activity
        .iter()
        .map(|t| (t.saturating_sub(ACTIVITY_GUARD_MS), t + ACTIVITY_GUARD_MS))
        .collect();
    guards = merge(guards);
    let mut cuts = Vec::new();
    for (a, b) in quiet_runs(env, threshold, SILENCE_MIN_MS) {
        let b = b.min(duration_ms);
        // At the very start and end nothing needs to be kept of the pause.
        let a = if a == 0 { 0 } else { a + SILENCE_PAD_MS };
        let b = if b >= duration_ms { duration_ms } else { b.saturating_sub(SILENCE_PAD_MS) };
        if b <= a {
            continue;
        }
        for piece in subtract((a, b), &guards) {
            if piece.1 - piece.0 >= MIN_CUT_MS {
                cuts.push(piece);
            }
        }
    }
    spaced(cuts)
}

/// What "Cut dead time" does after a recording.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DeadTime {
    /// Cut pauses where nobody speaks and nothing happens.
    pub pauses: bool,
    /// Play faster the waits where nobody speaks but the screen moves (an
    /// install, a build, a page loading).
    pub waits: bool,
    /// How much faster (2 to 8; 4 when 0).
    pub speed: u32,
}

impl DeadTime {
    pub fn is_on(&self) -> bool {
        self.pauses || self.waits
    }
    pub fn factor(&self) -> u32 {
        if self.speed == 0 {
            4
        } else {
            self.speed.clamp(2, 8)
        }
    }
}

/// A wait shorter than this plays as recorded.
pub const WAIT_MIN_MS: u64 = 3000;
/// The screen counts as moving this long around each change.
const BUSY_AROUND_MS: u64 = 400;
/// Changes this close together are one moving stretch.
const BUSY_JOIN_MS: u64 = 1200;
/// Without a voice track, only a still screen this long is cut.
const STILL_MIN_MS: u64 = SILENCE_MIN_MS;
/// With a voice track, a still part of a pause must be this long to cut.
const STILL_PART_MIN_MS: u64 = 800;
/// A sped-up wait keeps this much at each end at normal speed.
const WAIT_EDGE_MS: u64 = 300;

/// When the voice is heard: (from, to) in ms, the loud stretches between
/// pauses of 300 ms or more.
pub fn voice_spans(env: &[f32]) -> Vec<(u64, u64)> {
    if env.is_empty() {
        return Vec::new();
    }
    let end = env.len() as u64 * STEP_MS;
    subtract((0, end), &quiet_runs(env, quiet_threshold(env), 300))
}

/// Dead time to remove from a recording: the parts to cut and the parts to
/// play `opts.factor()` times faster, in recording ms.
///
/// A pause is where the voice is quiet for `SILENCE_MIN_MS` or more (the
/// whole recording when `env` is empty: no voice track). Nothing within
/// `ACTIVITY_GUARD_MS` of a click, a key or the mouse moving (`inputs`) is
/// touched. When the screen was watched (`screen`), a pause is cut only
/// where the screen is still too, and where it keeps moving (output
/// printing, a page loading) it is sped up instead. Without the screen,
/// pauses are cut as before and none is sped up; without a voice track
/// either, nothing is cut.
pub fn dead_time(env: &[f32], inputs: &[u64], screen: Option<&[crate::screen_watch::Change]>, duration_ms: u64, opts: DeadTime) -> (Vec<(u64, u64)>, Vec<(u64, u64)>) {
    let (mut cuts, mut waits) = (Vec::new(), Vec::new());
    if !opts.is_on() || duration_ms == 0 || (env.is_empty() && screen.is_none()) {
        return (cuts, waits);
    }
    let quiet = if env.is_empty() { vec![(0, duration_ms)] } else { quiet_runs(env, quiet_threshold(env), SILENCE_MIN_MS) };
    let guards = merge(inputs.iter().map(|t| (t.saturating_sub(ACTIVITY_GUARD_MS), t + ACTIVITY_GUARD_MS)).collect());
    let busy: Vec<(u64, u64)> = match screen {
        Some(changes) => {
            let times = crate::screen_watch::busy_times(changes);
            let mut spans: Vec<(u64, u64)> = Vec::new();
            for t in times {
                let (a, b) = (t.saturating_sub(BUSY_AROUND_MS), t + BUSY_AROUND_MS);
                match spans.last_mut() {
                    Some(last) if a <= last.1 + BUSY_JOIN_MS => last.1 = last.1.max(b),
                    _ => spans.push((a, b)),
                }
            }
            spans
        }
        None => Vec::new(),
    };
    let still_min = if env.is_empty() { STILL_MIN_MS } else { STILL_PART_MIN_MS };
    for (a, b) in quiet {
        let b = b.min(duration_ms);
        let a = if a == 0 { 0 } else { a + SILENCE_PAD_MS };
        let b = if b >= duration_ms { duration_ms } else { b.saturating_sub(SILENCE_PAD_MS) };
        if b <= a {
            continue;
        }
        for piece in subtract((a, b), &guards) {
            if screen.is_none() {
                if opts.pauses && piece.1 - piece.0 >= MIN_CUT_MS {
                    cuts.push(piece);
                }
                continue;
            }
            // Still parts are cut, moving parts sped up.
            if opts.pauses {
                let padded: Vec<(u64, u64)> = busy.iter().map(|&(x, y)| (x.saturating_sub(SILENCE_PAD_MS), y + SILENCE_PAD_MS)).collect();
                for still in subtract(piece, &merge(padded)) {
                    let edge = still.0 == 0 || still.1 >= duration_ms;
                    if still.1 - still.0 >= still_min || (edge && still.1 - still.0 >= MIN_CUT_MS) {
                        cuts.push(still);
                    }
                }
            }
            if opts.waits {
                for &(x, y) in &busy {
                    let (x, y) = (x.max(piece.0) + WAIT_EDGE_MS, y.min(piece.1).saturating_sub(WAIT_EDGE_MS));
                    if y > x && y - x >= WAIT_MIN_MS {
                        waits.push((x, y));
                    }
                }
            }
        }
    }
    let cuts = spaced(merge(cuts));
    let waits = merge(waits).into_iter().filter(|w| !cuts.iter().any(|c| c.0 < w.1 && c.1 > w.0)).collect();
    (cuts, waits)
}

/// Leaves out cuts that would follow the previous one too closely (less than
/// `MIN_KEEP_MS` of recording between them). `cuts` are sorted.
fn spaced(cuts: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    let mut out: Vec<(u64, u64)> = Vec::new();
    for c in cuts {
        match out.last() {
            Some(last) if c.0 < last.1 + MIN_KEEP_MS => {}
            _ => out.push(c),
        }
    }
    out
}

/// How far back "Redo last sentence" looks for the start of the sentence.
pub const REDO_LOOKBACK_MS: u64 = 15_000;
/// Without a pause to go by, this much is removed.
pub const REDO_FALLBACK_MS: u64 = 5_000;
/// The pause between two sentences is at least this long.
const SENTENCE_PAUSE_MS: u64 = 350;
/// The sentence is at least this long.
const MIN_SENTENCE_MS: u64 = 600;
/// A little after the key press is removed too (the key sound).
const REDO_AFTER_MS: u64 = 250;

/// Parts to remove for each "Redo last sentence" press at `marks` (ms):
/// from the middle of the last pause before the sentence to just after the
/// press. `env` is empty when no microphone was recorded.
pub fn redo_cuts(env: &[f32], marks: &[u64], duration_ms: u64) -> Vec<(u64, u64)> {
    let pauses = if env.is_empty() {
        Vec::new()
    } else {
        quiet_runs(env, quiet_threshold(env), SENTENCE_PAUSE_MS)
    };
    let mut cuts = Vec::new();
    for &m in marks {
        if m > duration_ms {
            continue;
        }
        let earliest = m.saturating_sub(REDO_LOOKBACK_MS);
        let start = pauses
            .iter()
            .rev()
            .find(|(a, b)| *b + MIN_SENTENCE_MS <= m && *a >= earliest)
            .map(|(a, b)| (a + b) / 2)
            .unwrap_or_else(|| m.saturating_sub(REDO_FALLBACK_MS));
        let end = (m + REDO_AFTER_MS).min(duration_ms);
        if end > start {
            cuts.push((start, end));
        }
    }
    cuts
}

/// Sorts and joins overlapping or touching ranges.
pub fn merge(mut ranges: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    ranges.retain(|(a, b)| b > a);
    ranges.sort();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (a, b) in ranges {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// `range` minus every range of `holes` (sorted, not overlapping).
fn subtract(range: (u64, u64), holes: &[(u64, u64)]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut start = range.0;
    for &(a, b) in holes {
        if b <= start || a >= range.1 {
            continue;
        }
        if a > start {
            out.push((start, a));
        }
        start = start.max(b);
    }
    if start < range.1 {
        out.push((start, range.1));
    }
    out
}

/// A kept part of the recording and where it lands in the video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Keep {
    pub src_start: u64,
    pub src_end: u64,
    pub out_start: u64,
    /// 1 as recorded; 4 plays it four times faster (a wait sped up).
    pub speed: u32,
}

impl Keep {
    /// Length in the recording.
    pub fn len(&self) -> u64 {
        self.src_end - self.src_start
    }
    /// Length in the video.
    pub fn out_len(&self) -> u64 {
        (self.len() / self.speed.max(1) as u64).max(1)
    }
    /// Played faster than recorded.
    pub fn sped_up(&self) -> bool {
        self.speed > 1
    }
    #[allow(dead_code)] // pairs with len()
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// After the last word, the picture dims slowly into the outro over this long.
pub const END_FADE_MS: u64 = 5000;

/// When the last word ends (recording ms): the end of the last loud stretch
/// that is more than a click or a breath. None if nobody speaks.
pub fn last_voice_ms(env: &[f32]) -> Option<u64> {
    if env.is_empty() {
        return None;
    }
    let end = env.len() as u64 * STEP_MS;
    let quiet = quiet_runs(env, quiet_threshold(env), 0);
    match quiet.last() {
        Some(&(0, b)) if b >= end => None,
        Some(&(a, b)) if b >= end => Some(a),
        _ => Some(end),
    }
}

/// What is shown at a moment of the edited video.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// The intro, `ms` into it.
    Intro(f64),
    /// The recording at `ms`.
    Source(f64),
    /// The outro, `ms` into it.
    Outro(f64),
}

/// The edited video: intro, kept parts, the last picture held while it
/// dims, outro.
#[derive(Clone, Debug)]
pub struct Timeline {
    pub keeps: Vec<Keep>,
    pub intro_ms: u64,
    pub outro_ms: u64,
    pub source_ms: u64,
    /// The last picture stays this long after the recording ends.
    pub hold_ms: u64,
    /// Video time where the picture starts to dim before the outro.
    pub dim_from: Option<u64>,
}

impl Timeline {
    pub fn new(source_ms: u64, cuts: &[(u64, u64)], intro_ms: u64, outro_ms: u64) -> Self {
        Self::with_speeds(source_ms, cuts, &[], intro_ms, outro_ms)
    }

    /// Like `new`, with parts played faster: (from, to, speed) in recording
    /// time. A part also cut stays cut.
    pub fn with_speeds(source_ms: u64, cuts: &[(u64, u64)], speeds: &[(u64, u64, u32)], intro_ms: u64, outro_ms: u64) -> Self {
        let cuts = merge(cuts.iter().map(|&(a, b)| (a.min(source_ms), b.min(source_ms))).collect());
        let mut fast: Vec<(u64, u64, u32)> =
            speeds.iter().filter(|s| s.2 > 1 && s.1 > s.0).map(|&(a, b, k)| (a.min(source_ms), b.min(source_ms), k.min(16))).collect();
        fast.sort();
        let mut keeps = Vec::new();
        let mut out = intro_ms;
        let mut push = |a: u64, b: u64, speed: u32, keeps: &mut Vec<Keep>| {
            if b > a {
                let k = Keep { src_start: a, src_end: b, out_start: out, speed };
                out += k.out_len();
                keeps.push(k);
            }
        };
        for (a, b) in subtract((0, source_ms), &cuts) {
            let mut at = a;
            for &(fa, fb, k) in fast.iter().filter(|f| f.1 > a && f.0 < b) {
                let (fa, fb) = (fa.max(at), fb.min(b));
                if fb <= fa {
                    continue;
                }
                push(at, fa, 1, &mut keeps);
                push(fa, fb, k, &mut keeps);
                at = fb;
            }
            push(at, b, 1, &mut keeps);
        }
        Timeline { keeps, intro_ms, outro_ms, source_ms, hold_ms: 0, dim_from: None }
    }

    /// Dims the picture slowly for `END_FADE_MS` from the last word
    /// (recording ms), holding the last picture if the recording ends sooner.
    /// Without a word, the last `END_FADE_MS` dim.
    pub fn with_end_fade(mut self, last_voice: Option<u64>) -> Self {
        let body_end = self.intro_ms + self.kept_ms();
        let from = match last_voice {
            Some(v) => self.to_output_clamped(v.min(self.source_ms)),
            None => body_end.saturating_sub(END_FADE_MS).max(self.intro_ms),
        };
        self.hold_ms = (from + END_FADE_MS).saturating_sub(body_end);
        self.dim_from = Some(from);
        self
    }

    /// How dim the picture is at `out` ms: 0 (as recorded) to 1 (gone), with
    /// a gentle start and end.
    pub fn dim_at(&self, out: f64) -> f32 {
        let Some(from) = self.dim_from else { return 0.0 };
        if !out.is_finite() {
            return 0.0;
        }
        let x = ((out - from as f64) / END_FADE_MS as f64).clamp(0.0, 1.0) as f32;
        x * x * (3.0 - 2.0 * x)
    }

    /// Length of the recording part of the video.
    pub fn kept_ms(&self) -> u64 {
        self.keeps.iter().map(Keep::out_len).sum()
    }

    /// How much of the recording is kept (sped-up parts at their recorded length).
    pub fn kept_source_ms(&self) -> u64 {
        self.keeps.iter().map(Keep::len).sum()
    }

    /// Length of the whole video.
    pub fn output_ms(&self) -> u64 {
        self.intro_ms + self.kept_ms() + self.hold_ms + self.outro_ms
    }

    /// True if nothing is cut and there is no intro or outro.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_identity(&self) -> bool {
        self.intro_ms == 0 && self.outro_ms == 0 && self.hold_ms == 0 && self.kept_ms() == self.source_ms && !self.keeps.iter().any(Keep::sped_up)
    }

    /// What the video shows at `out` ms.
    pub fn at(&self, out: f64) -> At {
        let out = if out.is_finite() { out.max(0.0) } else { 0.0 };
        if out < self.intro_ms as f64 {
            return At::Intro(out);
        }
        let body_end = (self.intro_ms + self.kept_ms()) as f64;
        if out >= body_end {
            let outro_start = body_end + self.hold_ms as f64;
            if self.outro_ms > 0 && out >= outro_start {
                return At::Outro((out - outro_start).min(self.outro_ms as f64));
            }
            return At::Source(self.keeps.last().map_or(0.0, |k| k.src_end as f64));
        }
        let i = self.keeps.partition_point(|k| (k.out_start as f64) <= out).saturating_sub(1);
        let k = self.keeps[i];
        let into = (out - k.out_start as f64).min(k.out_len() as f64) * k.speed.max(1) as f64;
        At::Source(k.src_start as f64 + into.min(k.len() as f64))
    }

    /// Where recording time `src` lands in the video, or None if it was cut.
    pub fn to_output(&self, src: u64) -> Option<u64> {
        let i = self.keeps.partition_point(|k| k.src_start <= src).checked_sub(1)?;
        let k = self.keeps[i];
        (src < k.src_end || (src == k.src_end && i + 1 == self.keeps.len()))
            .then(|| k.out_start + ((src - k.src_start) / k.speed.max(1) as u64).min(k.out_len()))
    }

    /// How long ago (ms) the video passed a cut, at `out` ms: None in the
    /// intro, the outro and the first part.
    pub fn since_cut(&self, out: f64) -> Option<f64> {
        if !out.is_finite() || out < self.intro_ms as f64 || out >= (self.intro_ms + self.kept_ms()) as f64 {
            return None;
        }
        let i = self.keeps.partition_point(|k| (k.out_start as f64) <= out).checked_sub(1)?;
        (i > 0).then(|| out - self.keeps[i].out_start as f64)
    }

    /// Recording time of `t` ms into the kept sound (all kept parts end to
    /// end, as the speech model hears them).
    pub fn kept_to_source(&self, t: u64) -> u64 {
        let mut left = t;
        for k in &self.keeps {
            if left < k.len() {
                return k.src_start + left;
            }
            left -= k.len();
        }
        self.keeps.last().map_or(0, |k| k.src_end)
    }

    /// Words heard in the recording (recording ms) placed in the video:
    /// a word that starts in a cut part is left out.
    pub fn words_to_output(&self, words: &[Timed]) -> Vec<Timed> {
        words
            .iter()
            .filter_map(|(a, b, t)| {
                let start = self.to_output(*a)?;
                let end = self.to_output_clamped(*b).max(start + 1);
                Some((start, end, t.clone()))
            })
            .collect()
    }

    /// Like `to_output`, but a cut time moves to where the video goes on.
    pub fn to_output_clamped(&self, src: u64) -> u64 {
        if let Some(t) = self.to_output(src) {
            return t;
        }
        match self.keeps.iter().find(|k| k.src_start >= src) {
            Some(k) => k.out_start,
            None => self.intro_ms + self.kept_ms(),
        }
    }
}

/// Audio fade at the edges of a kept part, so a cut never clicks.
pub const FADE_MS: f64 = 10.0;

/// Volume (0 to 1) at `t` ms into a kept part of `len` ms. `fade_in` and
/// `fade_out` say which edges are cuts.
pub fn edge_gain(t: f64, len: f64, fade_in: bool, fade_out: bool) -> f32 {
    let mut g = 1.0f64;
    if fade_in {
        g = g.min(t / FADE_MS);
    }
    if fade_out {
        g = g.min((len - t) / FADE_MS);
    }
    g.clamp(0.0, 1.0) as f32
}

/// A time as YouTube wants it in a description: 1:05, or 1:02:03 for a
/// video of an hour or more.
pub fn timestamp(ms: u64, long: bool) -> String {
    let s = ms / 1000;
    if long {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Chapters are at least this far apart (YouTube's own rule).
pub const CHAPTER_MIN_MS: u64 = 10_000;

/// The chapter list for a video description: "0:00 Start", then one line
/// per mark (recording ms), moved through the cuts and the intro. Marks
/// less than 10 s after the previous chapter or before the end are left out.
pub fn chapters_text(marks: &[u64], timeline: &Timeline) -> String {
    let end = timeline.output_ms();
    let long = end >= 3_600_000;
    let mut times = vec![0u64];
    let mut sorted = marks.to_vec();
    sorted.sort();
    for m in sorted {
        let t = timeline.to_output_clamped(m);
        if t >= times.last().unwrap() + CHAPTER_MIN_MS && t + CHAPTER_MIN_MS <= end {
            times.push(t);
        }
    }
    let mut out = String::new();
    for (i, t) in times.iter().enumerate() {
        let name = if i == 0 { "Start".to_string() } else { format!("Chapter {i}") };
        out.push_str(&format!("{} {}\n", timestamp(*t, long), name));
    }
    out
}

/// One subtitle on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: u64,
    pub end: u64,
    /// One or two lines.
    pub lines: Vec<String>,
    /// When each word of the lines starts and ends, in order.
    pub words: Vec<(u64, u64)>,
}

/// Longest subtitle line, in characters.
pub const LINE_CHARS: usize = 42;

/// A word heard and its time (start, end, text).
pub type Timed = (u64, u64, String);

/// Splits what the speech model heard (`start`, `end`, text) into cues of at
/// most two lines of 42 characters, sharing the time by length of text.
#[cfg_attr(not(test), allow(dead_code))]
pub fn split_cues(segments: &[(u64, u64, String)]) -> Vec<Cue> {
    let timed: Vec<Vec<Timed>> = segments.iter().map(|(a, b, t)| spread_words(*a, *b, t)).collect();
    cues_from_words(&timed)
}

/// The words of `text`, sharing `start..end` by their length (for text
/// heard without times per word).
pub fn spread_words(start: u64, end: u64, text: &str) -> Vec<Timed> {
    let end = end.max(start);
    let words: Vec<&str> = text.split_whitespace().collect();
    let total = words.iter().map(|w| w.chars().count()).sum::<usize>().max(1) as f64;
    let span = (end - start) as f64;
    let mut done = 0usize;
    words
        .into_iter()
        .map(|w| {
            let a = start + (span * done as f64 / total).round() as u64;
            done += w.chars().count();
            let b = start + (span * done as f64 / total).round() as u64;
            (a, b, w.to_string())
        })
        .collect()
}

/// Puts timed words into cues of at most two lines of 42 characters. Each
/// list is one passage the model heard; a cue never mixes two. A cue shows
/// from its first word to the end of its last.
pub fn cues_from_words(segments: &[Vec<Timed>]) -> Vec<Cue> {
    let mut cues: Vec<Cue> = Vec::new();
    for seg in segments {
        // A word longer than a line is cut, its pieces sharing its time.
        let mut words: Vec<Timed> = Vec::new();
        for (a, b, w) in seg {
            for w in w.split_whitespace() {
                let chars: Vec<char> = w.chars().collect();
                let n = chars.len().div_ceil(LINE_CHARS) as u64;
                let span = b.saturating_sub(*a);
                for (i, piece) in chars.chunks(LINE_CHARS).enumerate() {
                    let i = i as u64;
                    words.push((a + span * i / n, a + span * (i + 1) / n, piece.iter().collect()));
                }
            }
        }
        let mut lines: Vec<Vec<Timed>> = Vec::new();
        let mut len = 0;
        for w in words {
            let n = w.2.chars().count();
            match lines.last_mut() {
                Some(line) if len + 1 + n <= LINE_CHARS => {
                    len += 1 + n;
                    line.push(w);
                }
                _ => {
                    len = n;
                    lines.push(vec![w]);
                }
            }
        }
        for pair in lines.chunks(2) {
            let all: Vec<&Timed> = pair.iter().flatten().collect();
            let (Some(first), Some(last)) = (all.first(), all.last()) else { continue };
            cues.push(Cue {
                start: first.0,
                end: last.1.max(first.0),
                lines: pair.iter().map(|l| l.iter().map(|w| w.2.as_str()).collect::<Vec<_>>().join(" ")).collect(),
                words: all.iter().map(|w| (w.0, w.1.max(w.0))).collect(),
            });
        }
    }
    for i in 1..cues.len() {
        let next = cues[i].start;
        let c = &mut cues[i - 1];
        if c.end > next {
            c.end = next.max(c.start);
        }
    }
    cues
}

/// The word of `cue` being said at `t`: the last one started (it stays
/// marked through the pause after it).
pub fn word_at(cue: &Cue, t: u64) -> Option<usize> {
    cue.words.partition_point(|w| w.0 <= t).checked_sub(1)
}

/// Words into lines of at most `max` characters; a longer word (or text
/// without spaces) is broken.
#[cfg_attr(not(test), allow(dead_code))]
pub fn wrap_chars(text: &str, max: usize) -> Vec<String> {
    let max = max.max(1);
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        while word.len() > max {
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            lines.push(word[..max].iter().collect());
            word.drain(..max);
        }
        if word.is_empty() {
            continue;
        }
        let w: String = word.iter().collect();
        let need = line.chars().count() + usize::from(!line.is_empty()) + word.len();
        if need > max && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&w);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// The cue on screen at `t` ms.
pub fn cue_at(cues: &[Cue], t: u64) -> Option<&Cue> {
    let i = cues.partition_point(|c| c.start <= t).checked_sub(1)?;
    let c = &cues[i];
    (t < c.end).then_some(c)
}

fn srt_time(ms: u64) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// Subtitles as an .srt file.
pub fn srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!("{}\n{} --> {}\n{}\n\n", i + 1, srt_time(c.start), srt_time(c.end), c.lines.join("\n")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An envelope from (dB, ms) pieces.
    fn env(parts: &[(f32, u64)]) -> Vec<f32> {
        parts.iter().flat_map(|&(db, ms)| std::iter::repeat_n(db, (ms / STEP_MS) as usize)).collect()
    }

    #[test]
    fn envelope_measures_loudness() {
        let mut e = Envelope::new();
        // 20 ms of silence, then 20 ms of a full-scale square wave, in odd chunks.
        let mut pcm = vec![0i16; 960 * 2];
        pcm.extend((0..960 * 2).map(|i| if (i / 2) % 2 == 0 { 32767i16 } else { -32767 }));
        for chunk in pcm.chunks(777) {
            e.push(chunk);
        }
        let db = e.finish();
        assert_eq!(db.len(), 4);
        assert_eq!(db[0], FLOOR_DB);
        assert!(db[3] > -0.1 && db[3] <= 0.0, "{}", db[3]);
        // A half step at the end still counts.
        let mut e = Envelope::new();
        e.push(&[1000i16; 480]);
        assert_eq!(e.finish().len(), 1);
    }

    #[test]
    fn threshold_follows_the_room() {
        let quiet_room = env(&[(-70.0, 2000), (-20.0, 8000)]);
        assert_eq!(quiet_threshold(&quiet_room), -55.0);
        let normal = env(&[(-50.0, 2000), (-20.0, 8000)]);
        assert_eq!(quiet_threshold(&normal), -40.0);
        let noisy = env(&[(-30.0, 10000)]);
        assert_eq!(quiet_threshold(&noisy), -32.0);
        assert_eq!(quiet_threshold(&[]), -45.0);
    }

    #[test]
    fn short_bursts_do_not_break_a_pause() {
        let e = env(&[(-20.0, 1000), (-60.0, 800), (-10.0, 50), (-60.0, 800), (-20.0, 1000)]);
        assert_eq!(quiet_runs(&e, -40.0, 1000), vec![(1000, 2650)]);
        // A real word does.
        let e = env(&[(-20.0, 1000), (-60.0, 800), (-10.0, 200), (-60.0, 800), (-20.0, 1000)]);
        assert!(quiet_runs(&e, -40.0, 1000).is_empty());
    }

    #[test]
    fn long_pauses_are_shortened() {
        // 2 s speech, 3 s pause, 2 s speech, 0.8 s pause, 2 s speech, 2 s pause at the end.
        let e = env(&[(-15.0, 2000), (-60.0, 3000), (-15.0, 2000), (-60.0, 800), (-15.0, 2000), (-60.0, 2000)]);
        let cuts = silence_cuts(&e, &[], 11_800);
        assert_eq!(cuts, vec![(2350, 4650), (9800 + 350, 11_800)]);
    }

    #[test]
    fn pauses_shorter_than_a_second_and_a_half_stay() {
        let e = env(&[(-15.0, 2000), (-60.0, 1400), (-15.0, 2000)]);
        assert!(silence_cuts(&e, &[], 5400).is_empty());
    }

    #[test]
    fn cuts_never_come_in_bursts() {
        // Pauses of 2 s with only 1 s of speech between them: every other one is cut.
        let e = env(&[
            (-15.0, 2000),
            (-60.0, 2000),
            (-15.0, 1000),
            (-60.0, 2000),
            (-15.0, 1000),
            (-60.0, 2000),
            (-15.0, 2000),
        ]);
        let cuts = silence_cuts(&e, &[], 12_000);
        assert_eq!(cuts, vec![(2350, 3650), (8350, 9650)]);
        for w in cuts.windows(2) {
            assert!(w[1].0 >= w[0].1 + MIN_KEEP_MS);
        }
    }

    #[test]
    fn leading_silence_goes_completely() {
        let e = env(&[(-60.0, 3000), (-15.0, 2000)]);
        assert_eq!(silence_cuts(&e, &[], 5000), vec![(0, 2650)]);
    }

    #[test]
    fn nothing_is_cut_near_clicks() {
        let e = env(&[(-15.0, 1000), (-60.0, 6000), (-15.0, 1000)]);
        // A click in the middle of the pause at 4 s keeps 3 s to 5 s.
        let cuts = silence_cuts(&e, &[4000], 8000);
        assert_eq!(cuts, vec![(1350, 3000), (5000, 6650)]);
        // Clicks all along keep everything.
        let cuts = silence_cuts(&e, &[1500, 3000, 4500, 6000], 8000);
        assert!(cuts.is_empty(), "{cuts:?}");
    }

    #[test]
    fn redo_removes_the_last_sentence() {
        // Sentence 1, pause 600 ms, bad sentence 3 s, pause, press at 6.5 s.
        let e = env(&[(-15.0, 2000), (-60.0, 600), (-15.0, 3000), (-60.0, 1500), (-15.0, 2000)]);
        let cuts = redo_cuts(&e, &[6500], 9100);
        assert_eq!(cuts, vec![(2300, 6750)]);
        // Short gaps between words are not sentence breaks.
        let e = env(&[(-15.0, 2000), (-60.0, 200), (-15.0, 3000), (-60.0, 1500)]);
        let cuts = redo_cuts(&e, &[6000], 6700);
        assert_eq!(cuts, vec![(1000, 6250)]);
    }

    #[test]
    fn redo_without_microphone_takes_five_seconds() {
        assert_eq!(redo_cuts(&[], &[8000], 20_000), vec![(3000, 8250)]);
        assert_eq!(redo_cuts(&[], &[2000], 20_000), vec![(0, 2250)]);
        assert_eq!(redo_cuts(&[], &[19_900], 20_000), vec![(14_900, 20_000)]);
        assert!(redo_cuts(&[], &[30_000], 20_000).is_empty());
    }

    #[test]
    fn redo_looks_back_at_most_15_seconds() {
        let e = env(&[(-15.0, 1000), (-60.0, 1000), (-15.0, 20_000)]);
        assert_eq!(redo_cuts(&e, &[21_000], 22_000), vec![(16_000, 21_250)]);
    }

    #[test]
    fn merge_joins_overlaps() {
        assert_eq!(merge(vec![(5, 10), (0, 3), (3, 4), (8, 12), (20, 20)]), vec![(0, 4), (5, 12)]);
        assert_eq!(subtract((0, 10), &[(2, 3), (5, 20)]), vec![(0, 2), (3, 5)]);
        assert_eq!(subtract((0, 10), &[]), vec![(0, 10)]);
    }

    #[test]
    fn timeline_maps_both_ways() {
        let t = Timeline::new(10_000, &[(2000, 3000), (5000, 6000)], 2500, 2500);
        assert_eq!(t.kept_ms(), 8000);
        assert_eq!(t.output_ms(), 13_000);
        assert!(!t.is_identity());
        assert_eq!(t.at(0.0), At::Intro(0.0));
        assert_eq!(t.at(2500.0), At::Source(0.0));
        assert_eq!(t.at(4499.0), At::Source(1999.0));
        assert_eq!(t.at(4500.0), At::Source(3000.0));
        assert_eq!(t.at(10_500.0), At::Outro(0.0));
        assert_eq!(t.at(1e9), At::Outro(2500.0));
        assert_eq!(t.to_output(0), Some(2500));
        assert_eq!(t.to_output(2500), None);
        assert_eq!(t.to_output(3000), Some(4500));
        assert_eq!(t.to_output(10_000), Some(10_500));
        assert_eq!(t.to_output_clamped(2500), 4500);
        assert_eq!(t.to_output_clamped(5500), 6500);
        // Time since the last cut: none before the first one, nor in the cards.
        assert_eq!(t.since_cut(1000.0), None);
        assert_eq!(t.since_cut(3000.0), None);
        assert_eq!(t.since_cut(4500.0), Some(0.0));
        assert_eq!(t.since_cut(4600.0), Some(100.0));
        assert_eq!(t.since_cut(6500.0), Some(0.0));
        assert_eq!(t.since_cut(10_600.0), None);
        // Every output time maps back to a source time that maps forward again.
        for out in (2500..10_500).step_by(7) {
            if let At::Source(s) = t.at(out as f64) {
                assert_eq!(t.to_output(s as u64), Some(out));
            } else {
                panic!("{out}");
            }
        }
    }

    #[test]
    fn the_end_dims_slowly_after_the_last_word() {
        // 20 s recording, last word at 12 s: 5 s of it dim, the rest goes.
        let t = Timeline::new(20_000, &[(17_000, 20_000)], 2500, 4000).with_end_fade(Some(12_000));
        assert_eq!(t.hold_ms, 0);
        assert_eq!(t.dim_from, Some(14_500));
        assert_eq!(t.output_ms(), 2500 + 17_000 + 4000);
        assert_eq!(t.dim_at(14_000.0), 0.0);
        assert!((t.dim_at(17_000.0) - 0.5).abs() < 1e-6);
        assert_eq!(t.dim_at(19_500.0), 1.0);
        assert_eq!(t.at(19_600.0), At::Outro(100.0));
        let mut last = 0.0;
        for out in (14_500..19_500).step_by(40) {
            let d = t.dim_at(out as f64);
            assert!(d >= last && d - last < 0.02, "{out}: {last} → {d}");
            last = d;
        }

        // Speaking to the very end: the last picture is held while it dims.
        let t = Timeline::new(8000, &[], 2500, 4000).with_end_fade(Some(8000));
        assert_eq!(t.hold_ms, 5000);
        assert_eq!(t.output_ms(), 2500 + 8000 + 5000 + 4000);
        assert_eq!(t.at(12_000.0), At::Source(8000.0));
        assert_eq!(t.at(15_499.0), At::Source(8000.0));
        assert_eq!(t.at(15_500.0), At::Outro(0.0));
        assert_eq!(t.since_cut(12_000.0), None);
        assert!(t.dim_at(13_000.0) > 0.0 && t.dim_at(13_000.0) < 1.0);

        // Nobody speaks: the last 5 s dim, or a short recording and a hold.
        let t = Timeline::new(20_000, &[], 0, 4000).with_end_fade(None);
        assert_eq!((t.dim_from, t.hold_ms), (Some(15_000), 0));
        let t = Timeline::new(3000, &[], 1000, 4000).with_end_fade(None);
        assert_eq!((t.dim_from, t.hold_ms), (Some(1000), 2000));

        // Without the end fade nothing dims.
        assert_eq!(Timeline::new(5000, &[], 0, 0).dim_at(4000.0), 0.0);
    }

    #[test]
    fn finds_the_last_word() {
        assert_eq!(last_voice_ms(&[]), None);
        assert_eq!(last_voice_ms(&env(&[(-80.0, 5000)])), None);
        assert_eq!(last_voice_ms(&env(&[(-80.0, 1000), (-15.0, 3000), (-80.0, 4000)])), Some(4000));
        assert_eq!(last_voice_ms(&env(&[(-80.0, 1000), (-15.0, 3000)])), Some(4000));
        // A click after the last word is not a word.
        assert_eq!(last_voice_ms(&env(&[(-80.0, 1000), (-15.0, 3000), (-80.0, 2000), (-15.0, 40), (-80.0, 2000)])), Some(4000));
    }

    #[test]
    fn timeline_without_edits_is_identity() {
        let t = Timeline::new(5000, &[], 0, 0);
        assert!(t.is_identity());
        assert_eq!(t.at(1234.0), At::Source(1234.0));
        assert_eq!(t.at(9999.0), At::Source(5000.0));
        // Cuts past the end are clamped; a cut of everything leaves nothing.
        let t = Timeline::new(5000, &[(4000, 9000)], 0, 0);
        assert_eq!(t.output_ms(), 4000);
        let t = Timeline::new(5000, &[(0, 5000)], 1000, 0);
        assert_eq!(t.output_ms(), 1000);
        assert_eq!(t.to_output_clamped(100), 1000);
    }

    #[test]
    fn fades_at_cut_edges() {
        assert_eq!(edge_gain(0.0, 1000.0, true, true), 0.0);
        assert!((edge_gain(5.0, 1000.0, true, true) - 0.5).abs() < 1e-6);
        assert_eq!(edge_gain(500.0, 1000.0, true, true), 1.0);
        assert_eq!(edge_gain(0.0, 1000.0, false, true), 1.0);
        assert!((edge_gain(995.0, 1000.0, true, true) - 0.5).abs() < 1e-6);
        // A piece shorter than two fades never gets loud, and never jumps.
        assert!(edge_gain(5.0, 10.0, true, true) <= 0.5);
    }

    #[test]
    fn kept_time_and_words_go_back_and_forth() {
        let t = Timeline::new(10_000, &[(2000, 5000)], 3000, 0);
        assert_eq!(t.kept_to_source(0), 0);
        assert_eq!(t.kept_to_source(1999), 1999);
        assert_eq!(t.kept_to_source(2000), 5000);
        assert_eq!(t.kept_to_source(6500), 9500);
        assert_eq!(t.kept_to_source(99_999), 10_000);
        let w = vec![(1000, 1500, "a".to_string()), (3000, 3500, "cut".to_string()), (1800, 5200, "over".to_string()), (6000, 6400, "b".to_string())];
        assert_eq!(
            t.words_to_output(&w),
            vec![(4000, 4500, "a".to_string()), (4800, 5200, "over".to_string()), (6000, 6400, "b".to_string())]
        );
    }

    #[test]
    fn timestamps() {
        assert_eq!(timestamp(0, false), "0:00");
        assert_eq!(timestamp(65_999, false), "1:05");
        assert_eq!(timestamp(3_723_000, true), "1:02:03");
        assert_eq!(timestamp(5_000, true), "0:00:05");
    }

    #[test]
    fn chapters_follow_the_edit() {
        let t = Timeline::new(120_000, &[(10_000, 20_000)], 2500, 0);
        let text = chapters_text(&[30_000, 35_000, 60_000, 15_000, 115_000], &t);
        // 15 s was cut: it moves to 12.5 s. 35 s is too close to 30 s; 115 s too close to the end.
        assert_eq!(text, "0:00 Start\n0:12 Chapter 1\n0:22 Chapter 2\n0:52 Chapter 3\n");
        assert_eq!(chapters_text(&[], &t), "0:00 Start\n");
        let long = Timeline::new(4_000_000, &[], 0, 0);
        assert_eq!(chapters_text(&[3_700_000], &long), "0:00:00 Start\n1:01:40 Chapter 1\n");
    }

    #[test]
    fn wrapping_keeps_words_whole() {
        let l = wrap_chars("the quick brown fox jumps over the lazy dog and keeps running far away", 20);
        assert!(l.iter().all(|x| x.chars().count() <= 20), "{l:?}");
        assert_eq!(l.join(" "), "the quick brown fox jumps over the lazy dog and keeps running far away");
        let cjk = wrap_chars("这是一个没有空格的很长的句子这是一个没有空格的很长的句子", 10);
        assert!(cjk.iter().all(|x| x.chars().count() <= 10));
        assert_eq!(cjk.concat(), "这是一个没有空格的很长的句子这是一个没有空格的很长的句子");
        assert!(wrap_chars("   ", 10).is_empty());
    }

    #[test]
    fn cues_are_two_lines_at_most_and_share_time() {
        let text = "Bonjour à tous, aujourd'hui on va voir comment enregistrer son écran facilement avec Rekko sur Windows.";
        let cues = split_cues(&[(1000, 7000, text.to_string()), (8000, 9000, "  ".into()), (9000, 10_000, "Ok.".into())]);
        assert!(cues.len() >= 2);
        for c in &cues {
            assert!(!c.lines.is_empty() && c.lines.len() <= 2);
            assert!(c.lines.iter().all(|l| l.chars().count() <= LINE_CHARS));
            assert!(c.end >= c.start);
        }
        assert_eq!(cues[0].start, 1000);
        assert_eq!(cues[cues.len() - 2].end, 7000);
        for w in cues.windows(2) {
            assert!(w[0].end <= w[1].start);
        }
        let last = cues.last().unwrap();
        assert_eq!((last.start, last.end, last.lines.clone()), (9000, 10_000, vec!["Ok.".to_string()]));
        assert_eq!(cue_at(&cues, 9500).unwrap().lines[0], "Ok.");
        assert!(cue_at(&cues, 7500).is_none());
        assert!(cue_at(&cues, 0).is_none());
    }

    #[test]
    fn cues_follow_the_words() {
        let w = |a, b, t: &str| (a, b, t.to_string());
        let seg = vec![
            w(1000, 1300, "Bonjour"),
            w(1300, 1500, "à"),
            w(1500, 2000, "tous,"),
            w(2000, 2600, "aujourd'hui"),
            w(2600, 2800, "on"),
            w(2800, 3000, "va"),
            w(3000, 3400, "enregistrer"),
            w(3400, 3700, "l'écran"),
            w(3700, 4000, "avec"),
            w(4000, 4600, "KmerHosting"),
            w(4600, 4900, "et"),
            w(4900, 5600, "Rekko."),
        ];
        let cues = cues_from_words(&[seg.clone(), vec![w(5500, 6000, "Merci.")]]);
        assert_eq!(cues[0].lines, ["Bonjour à tous, aujourd'hui on va", "enregistrer l'écran avec KmerHosting et"]);
        assert_eq!((cues[0].start, cues[0].end), (1000, 4900));
        assert_eq!(cues[0].words.len(), 12 - 1);
        assert_eq!(cues[1].lines, ["Rekko."]);
        // The second passage starts before the first ended: no overlap.
        assert_eq!((cues[1].start, cues[1].end, cues[2].start), (4900, 5500, 5500));
        // The word being said.
        assert_eq!(word_at(&cues[0], 1000), Some(0));
        assert_eq!(word_at(&cues[0], 2100), Some(3));
        assert_eq!(word_at(&cues[0], 4700), Some(10));
        assert_eq!(word_at(&cues[0], 999), None);
        // A word longer than a line is cut and its time shared.
        let long = "a".repeat(LINE_CHARS + 8);
        let c = cues_from_words(&[vec![w(0, 1000, &long)]]);
        assert_eq!(c[0].lines.iter().map(|l| l.len()).collect::<Vec<_>>(), [LINE_CHARS, 8]);
        assert_eq!(c[0].words, [(0, 500), (500, 1000)]);
        assert!(cues_from_words(&[vec![], vec![w(0, 1, "  ")]]).is_empty());
    }

    #[test]
    fn srt_format() {
        let cues = vec![Cue { start: 1500, end: 3_723_004, lines: vec!["a".into(), "b".into()], words: vec![] }];
        assert_eq!(srt(&cues), "1\n00:00:01,500 --> 01:02:03,004\na\nb\n\n");
    }

    fn moving(from: u64, to: u64) -> Vec<crate::screen_watch::Change> {
        (from..to)
            .step_by(200)
            .map(|t| crate::screen_watch::Change { t, x0: 0.1, y0: 0.4, x1: 0.6, y1: 0.8, area: 0.05, kind: crate::screen_watch::Kind::Change })
            .collect()
    }

    const ON: DeadTime = DeadTime { pauses: true, waits: true, speed: 4 };

    #[test]
    fn dead_time_cuts_still_pauses_and_speeds_up_waits() {
        // Speech, 12 s without a word, speech. The screen moves from 4 s to 10 s.
        let e = env(&[(-20.0, 2000), (-70.0, 12_000), (-20.0, 3000)]);
        let screen = moving(4000, 10_000);
        let (cuts, waits) = dead_time(&e, &[], Some(&screen), 17_000, ON);
        // Still from 2 s to about 3.6 s and from about 10.4 s to 14 s: cut.
        assert!(cuts.iter().any(|c| c.0 >= 2000 && c.1 <= 4000), "{cuts:?}");
        assert!(cuts.iter().any(|c| c.0 >= 10_000 && c.1 <= 14_000), "{cuts:?}");
        // Nothing cut while the screen moves.
        assert!(cuts.iter().all(|c| c.1 <= 3700 || c.0 >= 10_300), "{cuts:?}");
        assert_eq!(waits.len(), 1, "{waits:?}");
        assert!(waits[0].0 >= 3600 && waits[0].0 <= 4200 && waits[0].1 >= 9600 && waits[0].1 <= 10_400, "{waits:?}");
        // Each part can be left out.
        let (c, w) = dead_time(&e, &[], Some(&screen), 17_000, DeadTime { waits: false, ..ON });
        assert!(w.is_empty() && !c.is_empty());
        let (c, w) = dead_time(&e, &[], Some(&screen), 17_000, DeadTime { pauses: false, ..ON });
        assert!(c.is_empty() && w.len() == 1);
        assert_eq!(dead_time(&e, &[], Some(&screen), 17_000, DeadTime::default()), (vec![], vec![]));
    }

    #[test]
    fn dead_time_leaves_activity_and_speech_alone() {
        let e = env(&[(-20.0, 2000), (-70.0, 8000), (-20.0, 3000)]);
        // A click in the middle of the pause, and a still screen.
        let (cuts, waits) = dead_time(&e, &[6000], Some(&[]), 13_000, ON);
        assert!(waits.is_empty());
        assert!(cuts.iter().all(|c| c.1 <= 5000 || c.0 >= 7000), "{cuts:?}");
        assert!(cuts.iter().all(|c| c.0 >= 2000 && c.1 <= 10_000), "{cuts:?}");
        // A short wait plays as it was.
        let (_, waits) = dead_time(&e, &[], Some(&moving(4000, 5500)), 13_000, ON);
        assert!(waits.is_empty(), "{waits:?}");
    }

    #[test]
    fn without_a_voice_track_only_a_still_screen_is_cut() {
        // No microphone: the screen moves 0-3 s, is still 3-9 s, moves 9-20 s.
        let mut screen = moving(0, 3000);
        screen.extend(moving(9000, 20_000));
        let (cuts, waits) = dead_time(&[], &[], Some(&screen), 20_000, ON);
        assert_eq!(cuts.len(), 1, "{cuts:?}");
        assert!(cuts[0].0 >= 3000 && cuts[0].1 <= 9000, "{cuts:?}");
        assert!(!waits.is_empty());
        // Neither voice nor screen: nothing to go by.
        assert_eq!(dead_time(&[], &[], None, 20_000, ON), (vec![], vec![]));
        // Old recordings (no screen): pauses cut like before, no speed-up.
        let e = env(&[(-20.0, 2000), (-70.0, 5000), (-20.0, 3000)]);
        let (cuts, waits) = dead_time(&e, &[], None, 10_000, ON);
        assert_eq!(cuts, silence_cuts(&e, &[], 10_000));
        assert!(waits.is_empty());
    }

    #[test]
    fn sped_up_parts_are_shorter_in_the_video() {
        let t = Timeline::with_speeds(20_000, &[(1000, 2000)], &[(5000, 13_000, 4)], 0, 0);
        // 1 s cut, 8 s played in 2 s: 13 s of video.
        assert_eq!(t.kept_ms(), 13_000);
        assert_eq!(t.kept_source_ms(), 19_000);
        assert_eq!(t.output_ms(), 13_000);
        assert!(!t.is_identity());
        // 5 s in the recording is 4 s into the video; 9 s is 1 s later.
        assert_eq!(t.to_output(5000), Some(4000));
        assert_eq!(t.to_output(9000), Some(5000));
        assert_eq!(t.to_output(13_000), Some(6000));
        assert_eq!(t.at(5000.0), At::Source(9000.0));
        assert_eq!(t.at(6500.0), At::Source(13_500.0));
        assert_eq!(t.to_output(1500), None);
        // Words go through the same way.
        assert_eq!(t.words_to_output(&[(14_000, 14_500, "hi".into())]), vec![(7000, 7500, "hi".into())]);
        // A speed of 1 changes nothing.
        let plain = Timeline::with_speeds(10_000, &[], &[(1000, 2000, 1)], 0, 0);
        assert!(plain.is_identity());
        // A sped-up part that is also cut stays cut.
        let both = Timeline::with_speeds(10_000, &[(2000, 6000)], &[(1000, 8000, 2)], 0, 0);
        assert_eq!(both.kept_ms(), 1000 + 500 + 1000 + 2000);
    }

    #[test]
    fn voice_spans_are_the_loud_parts() {
        let e = env(&[(-70.0, 1000), (-20.0, 2000), (-70.0, 1000), (-20.0, 1000)]);
        assert_eq!(voice_spans(&e), vec![(1000, 3000), (4000, 5000)]);
        assert!(voice_spans(&[]).is_empty());
    }

}
