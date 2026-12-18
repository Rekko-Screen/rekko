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
