//! Wizard mode's editing from what was said: cutting the "um"s and repeated
//! words, and chapters found by themselves. Works on words with their times
//! in the recording (ms). Platform independent.

use crate::edit_plan::{timestamp, Timed, Timeline, CHAPTER_MIN_MS};

/// Sounds that are only hesitation, in the languages people use most.
const FILLERS: &[&str] = &[
    "euh", "euuh", "heu", "heuu", "hum", "humm", "hmm", "hmmm", "mmh", "mhm", "um", "umm", "uh", "uhh", "uhm", "er", "erm",
    "eh", "ehm", "ähm", "äh", "eeh", "ehh", "emm",
];

/// Words that are said twice on purpose ("nous nous", "vous vous").
const DOUBLED_ON_PURPOSE: &[&str] = &["nous", "vous", "que", "very", "so", "bye", "had", "that", "là", "si", "très"];

/// A word said again this soon after itself is a stumble.
const REPEAT_GAP_MS: u64 = 700;

/// Hint given to the speech model so it writes the "um"s down instead of
/// leaving them out (it is trained to write clean text).
pub fn filler_hint(language: &str) -> &'static str {
    match language {
        "fr" => "Euh, alors, euh… hum, voilà.",
        "es" => "Eh, bueno, eh… este, mm.",
        "de" => "Äh, also, ähm… hm, ja.",
        "pt" => "Éh, então, hum… tipo, né.",
        "it" => "Ehm, allora, eh… cioè, mh.",
        _ => "Um, so, uh… hmm, like, okay.",
    }
}

/// Lowercase letters and digits of a word, for comparing.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// True for a word that is only hesitation.
pub fn is_filler(word: &str) -> bool {
    let k = key(word);
    !k.is_empty() && FILLERS.contains(&k.as_str())
}

/// The parts of the recording to cut: every "um", and the first of a word
/// said twice in a row. `words` in recording order.
pub fn filler_cuts(words: &[Timed]) -> Vec<(u64, u64)> {
    let mut cuts = Vec::new();
    for (i, (start, end, text)) in words.iter().enumerate() {
        let next = words.get(i + 1);
        let next_start = next.map_or(*end, |n| n.0);
        if is_filler(text) {
            // To the next word when it follows closely, so no "um" tail stays.
            let to = if next_start > *end && next_start - *end < 300 { next_start } else { *end };
            if to > *start {
                cuts.push((*start, to));
            }
            continue;
        }
        let Some(n) = next else { continue };
        let k = key(text);
        // The stumble keeps no punctuation: "le le" yes, "Non. Non." no.
        let plain = !text.trim_end().ends_with(['.', '!', '?', ',', ';', ':', '…']);
        if plain
            && k.chars().count() >= 2
            && k == key(&n.2)
            && !DOUBLED_ON_PURPOSE.contains(&k.as_str())
            && n.0 >= *start
            && n.0 - start <= REPEAT_GAP_MS + (end - start)
        {
            cuts.push((*start, n.0));
        }
    }
    cuts
}

/// One sentence: when it starts and ends (recording ms) and its words.
struct Sentence {
    start: u64,
    end: u64,
    words: Vec<String>,
}

fn sentences(words: &[Timed]) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    let mut open = false;
    for (a, b, t) in words {
        if is_filler(t) {
            continue;
        }
        if !open {
            out.push(Sentence { start: *a, end: *b, words: Vec::new() });
            open = true;
        }
        let s = out.last_mut().unwrap();
        s.end = *b;
        s.words.push(t.clone());
        if t.trim_end().ends_with(['.', '!', '?', '…']) {
            open = false;
        }
    }
    out
}

/// Small words that say nothing about the subject.
const STOP: &[&str] = &[
    // French
    "alors", "après", "aussi", "avec", "avoir", "bien", "cela", "cette", "comme", "dans", "donc", "elle", "encore", "être", "faire",
    "fait", "faut", "ici", "juste", "leur", "maintenant", "mais", "même", "nous", "pour", "peut", "plus", "pouvez", "quand", "quoi",
    "sans", "sont", "suis", "sur", "tout", "tous", "très", "vais", "voilà", "vous", "votre", "vraiment", "allez", "aller", "voir",
    "ceci", "chose", "comment", "parce", "petit", "premier", "ensuite", "était", "avez", "avons", "veux", "voulez", "simplement",
    // English
    "about", "after", "again", "also", "because", "been", "being", "come", "could", "does", "doing", "from", "going", "have", "here",
    "into", "just", "know", "like", "look", "make", "more", "need", "next", "now", "okay", "really", "right", "should", "some",
    "that", "their", "them", "then", "there", "these", "they", "thing", "this", "want", "well", "were", "what", "when", "where",
    "which", "will", "with", "would", "your", "you're", "we're", "let's", "click", "going",
];

/// Words that tell what a stretch is about.
fn topic_words(s: &Sentence) -> impl Iterator<Item = String> + '_ {
    s.words.iter().map(|w| key(w)).filter(|k| k.chars().count() >= 4 && !STOP.contains(&k.as_str()) && !k.chars().all(|c| c.is_numeric()))
}

/// How different two stretches are, 0 (same words) to 1 (nothing shared).
fn difference(a: &[Sentence], b: &[Sentence]) -> f32 {
    use std::collections::HashMap;
    let count = |ss: &[Sentence]| {
        let mut m: HashMap<String, f32> = HashMap::new();
        for s in ss {
            for w in topic_words(s) {
                *m.entry(w).or_default() += 1.0;
            }
        }
        m
    };
    let (x, y) = (count(a), count(b));
    if x.is_empty() || y.is_empty() {
        return 0.0;
    }
    let dot: f32 = x.iter().filter_map(|(k, v)| y.get(k).map(|w| v * w)).sum();
    let norm = |m: &HashMap<String, f32>| m.values().map(|v| v * v).sum::<f32>().sqrt();
    1.0 - dot / (norm(&x) * norm(&y))
}

/// The look before and after a possible chapter start.
const WINDOW_MS: u64 = 45_000;
/// Shortest automatic chapter (YouTube needs 10 s; shorter feels choppy).
const AUTO_CHAPTER_MIN_MS: u64 = 40_000;
/// About one chapter every this long at most.
const AUTO_CHAPTER_EVERY_MS: u64 = 75_000;
/// A change of subject at least this large.
const MIN_SCORE: f32 = 0.55;

/// A short name from the start of a chapter: its first words, without the
/// "um"s, with a capital letter.
fn title(s: &Sentence) -> String {
    let words: Vec<&str> = s.words.iter().map(String::as_str).take(7).collect();
    let mut t = words.join(" ");
    t = t.trim_end_matches(|c: char| !c.is_alphanumeric()).to_string();
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => t,
    }
}

/// The chapter list for YouTube, found from what was said: where the
/// subject changes (or at the marks made while recording, if any), each named
/// by how it starts. `words` in recording time. None when there would be
/// fewer than three chapters (YouTube then shows none).
pub fn chapters(words: &[Timed], marks: &[u64], timeline: &Timeline) -> Option<String> {
    let ss = sentences(words);
    if ss.is_empty() {
        return None;
    }
    let end = timeline.output_ms();
    let out = |src: u64| timeline.to_output_clamped(src);
    // (sentence index) of each chapter start after the first.
    let mut starts: Vec<usize> = Vec::new();
    if !marks.is_empty() {
        let mut m = marks.to_vec();
        m.sort();
        for mark in m {
            if let Some(i) = ss.iter().position(|s| s.end > mark) {
                starts.push(i);
            }
        }
        starts.dedup();
    } else {
        // Score each sentence start by how much the words change around it,
        // plus a little for a pause before it.
        let mut scored: Vec<(f32, usize)> = (1..ss.len())
            .map(|i| {
                let t = ss[i].start;
                let before: Vec<_> = ss[..i].iter().filter(|s| s.start + WINDOW_MS >= t).map(|s| Sentence { start: s.start, end: s.end, words: s.words.clone() }).collect();
                let after: Vec<_> = ss[i..].iter().filter(|s| s.start <= t + WINDOW_MS).map(|s| Sentence { start: s.start, end: s.end, words: s.words.clone() }).collect();
                let pause = (t.saturating_sub(ss[i - 1].end) as f32 / 3000.0).min(1.0) * 0.15;
                (difference(&before, &after) + pause, i)
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        let most = (end / AUTO_CHAPTER_EVERY_MS) as usize;
        for (score, i) in scored {
            if score < MIN_SCORE || starts.len() >= most {
                break;
            }
            let t = out(ss[i].start);
            let near = |j: &usize| out(ss[*j].start).abs_diff(t) < AUTO_CHAPTER_MIN_MS;
            if t < AUTO_CHAPTER_MIN_MS || t + AUTO_CHAPTER_MIN_MS > end || starts.iter().any(near) {
                continue;
            }
            starts.push(i);
        }
        starts.sort();
    }
    let long = end >= 3_600_000;
    let mut lines = vec![format!("{} Intro", timestamp(0, long))];
    let mut last = 0;
    for i in starts {
        let t = out(ss[i].start);
        if t < last + CHAPTER_MIN_MS || t + CHAPTER_MIN_MS > end {
            continue;
        }
        let name = title(&ss[i]);
        lines.push(format!("{} {}", timestamp(t, long), if name.is_empty() { format!("Part {}", lines.len()) } else { name }));
        last = t;
    }
    (lines.len() >= 3).then(|| lines.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str, from: u64, step: u64) -> Vec<Timed> {
        text.split_whitespace().enumerate().map(|(i, w)| (from + i as u64 * step, from + i as u64 * step + step - 50, w.to_string())).collect()
    }

    #[test]
    fn fillers_and_stumbles_are_cut() {
        let w = words("Alors euh on va le le installer. Nous nous lançons. Non. Non.", 1000, 300);
        let cuts = filler_cuts(&w);
        // "euh" (to the next word) and the first "le".
        assert_eq!(cuts, vec![(1300, 1600), (2200, 2500)]);
        assert!(is_filler("Euh,") && is_filler("hmm...") && !is_filler("eux") && !is_filler("") && !is_filler("Um-brella"));
    }

    #[test]
    fn words_far_apart_are_not_a_stumble() {
        let w = vec![(0, 200, "test".to_string()), (3000, 3200, "test".to_string())];
        assert!(filler_cuts(&w).is_empty());
    }

    #[test]
    fn hints_ask_for_the_ums() {
        assert!(filler_hint("fr").contains("Euh"));
        assert!(filler_hint("xx").contains("Um"));
    }

    fn talk(topic: &[&str], from: u64, n: usize) -> Vec<Timed> {
        // Sentences of five words every 3 s about one topic.
        let mut out = Vec::new();
        for s in 0..n {
            let t = from + s as u64 * 3000;
            let ws = [topic[s % topic.len()], "configure", topic[(s + 1) % topic.len()], "ensemble", topic[(s + 2) % topic.len()]];
            for (i, w) in ws.iter().enumerate() {
                let text = if i == 4 { format!("{w}.") } else { w.to_string() };
                out.push((t + i as u64 * 400, t + i as u64 * 400 + 350, text));
            }
        }
        out
    }

    #[test]
    fn chapters_follow_the_subject() {
        let mut w = talk(&["serveur", "linux", "terminal"], 0, 40);
        w.extend(talk(&["supabase", "tableau", "donnees"], 120_000, 40));
        w.extend(talk(&["domaine", "certificat", "navigateur"], 240_000, 40));
        let t = Timeline::new(360_000, &[], 0, 0);
        let text = chapters(&w, &[], &t).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(lines[0], "0:00 Intro");
        assert!(lines[1].starts_with("2:00 Supabase"), "{text}");
        assert!(lines[2].starts_with("4:00 Domaine"), "{text}");
    }

    #[test]
    fn marks_win_and_get_names() {
        let mut w = talk(&["serveur", "linux", "terminal"], 0, 40);
        w.extend(talk(&["supabase", "tableau", "donnees"], 120_000, 40));
        let t = Timeline::new(240_000, &[], 0, 0);
        let text = chapters(&w, &[60_000, 130_000], &t).unwrap();
        assert!(text.contains("\n1:00 ") && text.contains("\n2:09 Supabase"), "{text}");
    }

    #[test]
    fn one_subject_has_no_chapters() {
        let w = talk(&["serveur", "linux", "terminal"], 0, 100);
        assert_eq!(chapters(&w, &[], &Timeline::new(300_000, &[], 0, 0)), None);
        assert_eq!(chapters(&[], &[], &Timeline::new(300_000, &[], 0, 0)), None);
    }
}
