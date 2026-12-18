//! The best moments of a recording for Shorts: stretches of 20 to 58 s that
//! start and end with a sentence, where something is said and done, picked
//! by how much they say about the subject, whether they open with a hook,
//! and how much happens on screen. Times are in the edited video (ms).
//! Platform independent.

use crate::topics::{key, phrases, Sentence};

/// Shortest and longest Short, and the length that works best.
pub const MIN_MS: u64 = 20_000;
pub const MAX_MS: u64 = 58_000;
const BEST_MS: f32 = 40_000.0;
/// One Short for about every this much of the video, three at most.
const EVERY_MS: u64 = 90_000;
const MOST: usize = 3;

/// One moment to cut out: from, to (ms) and its sentences' text.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub start: u64,
    pub end: u64,
    pub text: String,
}

/// Words that open a sentence that makes people stay.
const HOOKS: &[&str] = &[
    "attention", "astuce", "secret", "erreur", "erreurs", "jamais", "toujours", "important", "voici", "regardez", "imaginez",
    "pourquoi", "comment", "problème", "gratuit", "gratuitement", "facile", "rapide", "simple", "incroyable", "meilleur", "meilleure",
    "tip", "trick", "secret", "mistake", "mistakes", "never", "always", "important", "here's", "heres", "imagine", "why", "how",
    "problem", "free", "easy", "fast", "quick", "simple", "best", "watch",
];

fn is_hook(s: &Sentence) -> bool {
    let first = s.words.iter().take(4).any(|w| HOOKS.contains(&key(w).as_str()));
    first || s.words.last().is_some_and(|w| w.trim_end().ends_with('?'))
}

/// The moments, in time order. `said` in output time; `activity` the times
/// of clicks and typing in output time; `from`..`to` the part of the video
/// that is the recording itself (without intro and outro cards); `custom`
/// the person's own words. A video whose content fits in one Short gives one
/// moment, all of it.
pub fn pick(said: &[Sentence], activity: &[u64], from: u64, to: u64, custom: &[String]) -> Vec<Moment> {
    let ss: Vec<&Sentence> = said.iter().filter(|s| s.start >= from && s.end <= to && !s.words.is_empty()).collect();
    if ss.is_empty() || to <= from {
        return Vec::new();
    }
    let content = to - from;
    if content <= MAX_MS {
        let text = ss.iter().map(|s| s.text()).collect::<Vec<_>>().join(" ");
        return vec![Moment { start: from, end: to, text }];
    }
    let owned: Vec<Sentence> = ss.iter().map(|s| (*s).clone()).collect();
    let subject: Vec<(String, f32)> = phrases(&owned, custom, None).into_iter().take(8).flat_map(|p| p.keys.into_iter().map(move |k| (k, p.score))).collect();
    let top = subject.iter().map(|x| x.1).fold(0.0f32, f32::max).max(1e-3);

    // Every stretch from the start of one sentence to the end of another
    // that fits a Short.
    let mut candidates: Vec<(f32, u64, u64, usize, usize)> = Vec::new();
    for i in 0..ss.len() {
        // Lead in a little before the first word, unless the sentence
        // before is still going.
        let lead = ss[i].start.saturating_sub(300).max(if i > 0 { ss[i - 1].end } else { from });
        for j in i..ss.len() {
            let tail = (ss[j].end + 500).min(ss.get(j + 1).map_or(to, |n| n.start)).min(to);
            let len = tail.saturating_sub(lead);
            if len > MAX_MS {
                break;
            }
            if len < MIN_MS {
                continue;
            }
            let part = &ss[i..=j];
            let spoken: u64 = part.iter().map(|s| s.end - s.start).sum();
            let density = (spoken as f32 / len as f32).min(1.0);
            let done = activity.iter().filter(|t| **t >= lead && **t <= tail).count();
            let busy = (done as f32 / 8.0).min(1.0);
            let hook = if is_hook(part[0]) { 0.3 } else { 0.0 } + if part[0].words.len() <= 10 { 0.1 } else { 0.0 };
            let ends = if part[part.len() - 1].words.last().is_some_and(|w| w.trim_end().ends_with(['.', '!', '?'])) { 0.1 } else { 0.0 };
            let size = -((len as f32 - BEST_MS).abs() / BEST_MS) * 0.3;
            let mut about = 0.0f32;
            let mut words = 0usize;
            for s in part {
                for w in &s.words {
                    let k = key(w);
                    words += 1;
                    if let Some((_, score)) = subject.iter().find(|x| x.0 == k) {
                        about += score / top;
                    }
                }
            }
            let centre = (about / words.max(1) as f32 * 4.0).min(1.0) * 0.3;
            let score = density + busy * 0.5 + hook + ends + size + centre;
            candidates.push((score, lead, tail, i, j));
        }
    }
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let most = ((content / EVERY_MS) as usize).clamp(1, MOST);
    let mut chosen: Vec<(u64, u64, usize, usize)> = Vec::new();
    for (_, a, b, i, j) in candidates {
        if chosen.len() >= most {
            break;
        }
        // Apart from the others by a few seconds, so no two Shorts repeat.
        if chosen.iter().any(|c| a < c.1 + 3000 && c.0 < b + 3000) {
            continue;
        }
        chosen.push((a, b, i, j));
    }
    chosen.sort();
    chosen
        .into_iter()
        .map(|(start, end, i, j)| Moment { start, end, text: ss[i..=j].iter().map(|s| s.text()).collect::<Vec<_>>().join(" ") })
        .collect()
}

/// How a moment's Short is laid out, in pixels of the Short (`sw × sh`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stack {
    /// Height of the band on top that holds the camera (0 without one).
    pub band: usize,
    /// The camera in the band: x, y, side.
    pub camera: Option<(usize, usize, usize)>,
    /// Where the screen goes: x, y, width, height.
    pub screen: (usize, usize, usize, usize),
    /// Size of the part of the recording shown there, width and height in
    /// recording pixels (it follows what happens); the whole frame when still.
    pub crop: (f32, f32),
    /// The bottom edge of the subtitles and their size.
    pub subtitle_bottom: f32,
    pub subtitle_px: f32,
    /// The whole screen, fitted to the width, on a blurred copy of itself.
    pub still: bool,
}

const fn even(v: usize) -> usize {
    v & !1
}

/// The layout of a Short of `sw × sh` made from a `w × h` recording of the
/// screen. With a camera: the camera on top, big subtitles under it, the
/// screen below. `still` when little happens on screen: then the whole
/// screen shows, fitted to the width, instead of a part that follows the
/// mouse. `px` the usual subtitle size of the Short.
pub fn stack(w: usize, h: usize, sw: usize, sh: usize, camera: bool, still: bool, px: f32) -> Stack {
    let px = px * 1.3;
    let band = if camera { even(sh * 38 / 100) } else { 0 };
    let cam = camera.then(|| {
        let d = even(((band as f32 * 0.62) as usize).min(sw * 7 / 10)).max(2);
        (even((sw - d) / 2), even(band * 6 / 100), d)
    });
    let area = (0, band, sw, sh - band);
    if still {
        let dh = even((sw * h / w.max(1)).min(area.3)).max(2);
        let y = even(band + (area.3 - dh) * if camera { 1 } else { 9 } / if camera { 2 } else { 20 });
        let bottom = if camera { band as f32 - sh as f32 * 0.03 } else { (y + dh) as f32 + px * 3.4 };
        return Stack {
            band,
            camera: cam,
            screen: (0, y, sw, dh),
            crop: (w as f32, h as f32),
            subtitle_bottom: bottom.min(sh as f32 * 0.9),
            subtitle_px: px,
            still: true,
        };
    }
    // About one recording pixel for each pixel of the Short, so text stays
    // as sharp as on screen.
    let cw = (sw as f32 * h as f32 / sh as f32).min(w as f32);
    let ch = (cw * area.3 as f32 / sw as f32).min(h as f32);
    let cw = ch * sw as f32 / area.3 as f32;
    let bottom = if camera { band as f32 - sh as f32 * 0.03 } else { sh as f32 * 0.8 };
    Stack { band, camera: cam, screen: area, crop: (cw, ch), subtitle_bottom: bottom, subtitle_px: px, still: false }
}

/// Whether little happens on screen between `start` and `end`: few clicks
/// or keys and a mouse that stays in one area. `moves` and `done` in output
/// time; positions as shares of the frame.
pub fn is_still(moves: &[(u64, f32, f32)], done: &[u64], start: u64, end: u64) -> bool {
    let acts = done.iter().filter(|t| **t >= start && **t <= end).count();
    if acts >= 3 {
        return false;
    }
    let inside: Vec<_> = moves.iter().filter(|m| m.0 >= start && m.0 <= end).collect();
    let spread = |f: fn(&&(u64, f32, f32)) -> f32| {
        let (lo, hi) = inside.iter().map(f).fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)));
        if inside.is_empty() { 0.0 } else { hi - lo }
    };
    spread(|m| m.1) < 0.3 && spread(|m| m.2) < 0.3
}

/// Loudness of the sound at `at` samples into a Short of `total` samples:
/// a quick fade in and a slightly longer fade out, so it starts and stops
/// cleanly.
pub fn sound_gain(at: u64, total: u64, rate: u64) -> f32 {
    let fade_in = rate * 15 / 100;
    let fade_out = rate * 35 / 100;
    let a = if at < fade_in { at as f32 / fade_in as f32 } else { 1.0 };
    let left = total.saturating_sub(at);
    let b = if left < fade_out { left as f32 / fade_out as f32 } else { 1.0 };
    a.min(b).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topics::sentences;

    /// Sentences of `n` words every `gap` ms from `at`.
    fn talk(text: &str, at: u64, word_ms: u64) -> Vec<(u64, u64, String)> {
        text.split_whitespace().enumerate().map(|(i, w)| (at + i as u64 * word_ms, at + i as u64 * word_ms + word_ms - 50, w.to_string())).collect()
    }

    #[test]
    fn a_short_video_is_one_moment() {
        let ss = sentences(&talk("On installe le serveur. Puis on lance le site.", 2000, 400));
        let m = pick(&ss, &[], 0, 50_000, &[]);
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].start, m[0].end), (0, 50_000));
    }

    #[test]
    fn nothing_said_gives_nothing() {
        assert!(pick(&[], &[1000, 2000], 0, 300_000, &[]).is_empty());
    }

    #[test]
    fn the_lively_part_with_a_hook_wins_and_moments_dont_overlap() {
        // Five minutes: slow talk, then a lively minute with a hook and many
        // clicks, then slow talk again.
        let mut w = Vec::new();
        for k in 0..12 {
            w.extend(talk("Bon on continue ici tranquillement avec la suite du projet.", k * 10_000, 600));
        }
        w.extend(talk("Attention voici l'astuce pour déployer WordPress gratuitement.", 125_000, 350));
        for k in 0..10 {
            w.extend(talk("On clique sur déployer WordPress et le site WordPress répond.", 130_000 + k * 4_000, 330));
        }
        for k in 0..12 {
            w.extend(talk("Bon on continue ici tranquillement avec la suite du projet.", 175_000 + k * 10_000, 600));
        }
        let ss = sentences(&w);
        let clicks: Vec<u64> = (0..20).map(|k| 130_000 + k * 2_000).collect();
        let m = pick(&ss, &clicks, 0, 300_000, &[]);
        assert_eq!(m.len(), 3, "{m:?}");
        assert!(m.iter().any(|x| x.start <= 126_000 && x.end >= 150_000 && x.text.starts_with("Attention")), "{m:?}");
        for x in &m {
            assert!(x.end - x.start >= MIN_MS && x.end - x.start <= MAX_MS, "{x:?}");
        }
        for p in m.windows(2) {
            assert!(p[0].end + 3000 <= p[1].start, "{m:?}");
        }
    }

    #[test]
    fn the_short_stacks_camera_subtitles_and_screen() {
        let (sw, sh) = (606, 1080);
        let st = stack(1920, 1080, sw, sh, true, false, 24.0);
        assert_eq!(st.band, 410);
        let (cx, cy, d) = st.camera.unwrap();
        assert!(d % 2 == 0 && cx + d <= sw && cy + d < st.band - 100, "{st:?}");
        assert_eq!(st.screen, (0, 410, 606, 670));
        // One recording pixel per Short pixel, the shape of the screen area.
        assert!((st.crop.0 - 606.0).abs() < 1.0 && (st.crop.1 - 670.0).abs() < 1.0, "{st:?}");
        assert!(st.subtitle_bottom < st.band as f32 && st.subtitle_bottom > (cy + d) as f32 + 60.0, "{st:?}");
        // No camera: the screen takes the whole height.
        let solo = stack(1920, 1080, sw, sh, false, false, 24.0);
        assert_eq!((solo.band, solo.camera, solo.screen), (0, None, (0, 0, 606, 1080)));
        assert!((solo.crop.1 - 1080.0).abs() < 1.0);
        // Still: the whole screen fitted to the width, under the camera.
        let still = stack(1920, 1080, sw, sh, true, true, 24.0);
        assert_eq!(still.screen.2, 606);
        assert_eq!(still.screen.3, 340);
        assert!(still.screen.1 >= 410 && still.screen.1 + still.screen.3 <= sh);
        assert_eq!(still.crop, (1920.0, 1080.0));
        // A recording narrower than the Short's shape still fits.
        let narrow = stack(800, 1080, sw, sh, false, false, 24.0);
        assert!(narrow.crop.0 <= 800.0 && narrow.crop.1 <= 1080.0, "{narrow:?}");
    }

    #[test]
    fn still_means_little_happens() {
        let calm = [(1000, 0.4, 0.5), (5000, 0.45, 0.55)];
        assert!(is_still(&calm, &[2000], 0, 10_000));
        assert!(!is_still(&calm, &[1000, 2000, 3000], 0, 10_000));
        assert!(!is_still(&[(1000, 0.1, 0.5), (2000, 0.9, 0.5)], &[], 0, 10_000));
    }

    #[test]
    fn sound_fades_at_both_ends() {
        let r = 48_000;
        assert_eq!(sound_gain(0, r * 30, r), 0.0);
        assert_eq!(sound_gain(r, r * 30, r), 1.0);
        assert!(sound_gain(r * 30 - 100, r * 30, r) < 0.01);
    }

    #[test]
    fn intro_and_outro_cards_are_left_out() {
        let mut w = Vec::new();
        for k in 0..30 {
            w.extend(talk("On regarde le tableau Supabase et ses données.", k * 6_000, 400));
        }
        let ss = sentences(&w);
        let m = pick(&ss, &[], 4_000, 170_000, &[]);
        assert!(!m.is_empty());
        assert!(m.iter().all(|x| x.start >= 4_000 && x.end <= 170_000), "{m:?}");
    }
}
