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

use crate::topics::{sentences, Sentence};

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

/// A short name for a chapter: what it announces ("now let's set up the
/// domain"), else the words that set it apart from the rest of the video,
/// else its first words.
fn title(part: &[Sentence], all: &[Sentence], custom: &[String], language: &str) -> String {
    if let Some(name) = crate::topics::name(part, custom, Some(all), language, 50) {
        return name;
    }
    let Some(s) = part.first() else { return String::new() };
    let words: Vec<&str> = s.words.iter().map(String::as_str).take(7).collect();
    let t = words.join(" ");
    crate::topics::capital(t.trim_end_matches(|c: char| !c.is_alphanumeric()))
}

/// The chapter list for YouTube, found from what was said: where the
/// subject changes (or at the marks made while recording, if any), each named
/// by what it is about. `words` in recording time; `custom` the person's own
/// words, which count more. Each chapter as (output ms, name); none when
/// there would be fewer than three (YouTube then shows none).
pub fn chapter_list(words: &[Timed], marks: &[u64], timeline: &Timeline, custom: &[String]) -> Vec<(u64, String)> {
    let ss = sentences(words);
    if ss.is_empty() {
        return Vec::new();
    }
    let language = crate::topics::guess_language(&ss);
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
                let before: Vec<_> = ss[..i].iter().filter(|s| s.start + WINDOW_MS >= t).cloned().collect();
                let after: Vec<_> = ss[i..].iter().filter(|s| s.start <= t + WINDOW_MS).cloned().collect();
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
    let mut kept: Vec<usize> = Vec::new();
    let mut last = 0;
    for i in starts {
        let t = out(ss[i].start);
        if t < last + CHAPTER_MIN_MS || t + CHAPTER_MIN_MS > end {
            continue;
        }
        kept.push(i);
        last = t;
    }
    if kept.len() < 2 {
        return Vec::new();
    }
    let mut list = vec![(0, "Intro".to_string())];
    for (n, i) in kept.iter().enumerate() {
        let until = kept.get(n + 1).copied().unwrap_or(ss.len());
        let name = title(&ss[*i..until], &ss, custom, language);
        let name = if name.is_empty() { format!("Part {}", n + 2) } else { name };
        list.push((out(ss[*i].start), name));
    }
    list
}

/// The chapter list as YouTube reads it in a description: "0:00 Intro".
pub fn chapter_text(list: &[(u64, String)]) -> Option<String> {
    let long = list.last().is_some_and(|c| c.0 >= 3_600_000);
    (list.len() >= 3).then(|| list.iter().map(|(t, n)| format!("{} {n}", timestamp(*t, long))).collect::<Vec<_>>().join("\n") + "\n")
}

/// The chapter list for YouTube, found from what was said (see
/// [`chapter_list`]).
pub fn chapters(words: &[Timed], marks: &[u64], timeline: &Timeline, custom: &[String]) -> Option<String> {
    chapter_text(&chapter_list(words, marks, timeline, custom))
}

/// A sentence said again this soon after the first try counts as a retake.
const RETAKE_GAP_MS: u64 = 12_000;

/// The words of a sentence for comparing, "um"s left out.
fn retake_words(sentence: &[Timed]) -> Vec<String> {
    sentence.iter().filter(|w| !is_filler(&w.2)).map(|w| key(&w.2)).filter(|k| !k.is_empty()).collect()
}

/// Retakes: a sentence started again within a few seconds (the next one or
/// the one after begins with the same words). The earlier try is cut, from
/// its first word to the start of the one said again. `sentences` in
/// recording order.
pub fn retake_cuts(sentences: &[Vec<Timed>]) -> Vec<(u64, u64)> {
    let said: Vec<(&Vec<Timed>, Vec<String>)> = sentences.iter().filter(|s| !s.is_empty()).map(|s| (s, retake_words(s))).collect();
    let mut cuts: Vec<(u64, u64)> = Vec::new();
    for i in 0..said.len() {
        let (first, a) = (&said[i].0, &said[i].1);
        if a.len() < 2 || cuts.last().is_some_and(|c| c.1 > first[0].0) {
            continue;
        }
        let end = first.last().map_or(0, |w| w.1);
        for (again, b) in said.iter().skip(i + 1).take(2) {
            let start = again[0].0;
            if start > end + RETAKE_GAP_MS {
                break;
            }
            let same = a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count();
            // Three words alike, or a short try said again whole.
            let retake = same >= 3 || (a.len() <= 3 && same == a.len());
            if retake && b.len() >= 2 {
                cuts.push((first[0].0, start));
                break;
            }
        }
    }
    cuts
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
        let text = chapters(&w, &[], &t, &[]).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(lines[0], "0:00 Intro");
        // Named by the words that set each part apart, not "configure".
        assert!(lines[1].starts_with("2:00 ") && lines[1].to_lowercase().contains("supabase") || lines[1].to_lowercase().contains("donnees"), "{text}");
        assert!(lines[2].starts_with("4:00 ") && !lines[2].contains("onfigure"), "{text}");
    }

    #[test]
    fn marks_win_and_get_names() {
        let mut w = talk(&["serveur", "linux", "terminal"], 0, 40);
        w.extend(talk(&["supabase", "tableau", "donnees"], 120_000, 40));
        let t = Timeline::new(240_000, &[], 0, 0);
        let text = chapters(&w, &[60_000, 130_000], &t, &[]).unwrap();
        assert!(text.contains("\n1:00 ") && text.contains("\n2:09 ") && text.to_lowercase().contains("supabase"), "{text}");
    }

    #[test]
    fn a_chapter_that_announces_itself_is_named_by_it() {
        let mut w = talk(&["serveur", "linux", "terminal"], 0, 40);
        let said = "Maintenant on va configurer le nom de domaine. Le domaine pointe vers le serveur.";
        w.extend(said.split_whitespace().enumerate().map(|(i, x)| (120_000 + i as u64 * 400, 120_000 + i as u64 * 400 + 350, x.to_string())));
        w.extend(talk(&["domaine", "certificat", "navigateur"], 126_000, 38));
        w.extend(talk(&["supabase", "tableau", "donnees"], 240_000, 40));
        let t = Timeline::new(360_000, &[], 0, 0);
        let text = chapters(&w, &[], &t, &[]).unwrap();
        assert!(text.contains("\n2:00 Configurer le nom de domaine\n"), "{text}");
    }

    #[test]
    fn one_subject_has_no_chapters() {
        let w = talk(&["serveur", "linux", "terminal"], 0, 100);
        assert_eq!(chapters(&w, &[], &Timeline::new(300_000, &[], 0, 0), &[]), None);
        assert_eq!(chapters(&[], &[], &Timeline::new(300_000, &[], 0, 0), &[]), None);
    }

    fn sentence(at: u64, text: &str) -> Vec<Timed> {
        text.split(' ').enumerate().map(|(i, w)| (at + i as u64 * 300, at + i as u64 * 300 + 250, w.to_string())).collect()
    }

    #[test]
    fn a_sentence_said_again_cuts_the_first_try() {
        let s = vec![
            sentence(0, "Bonjour à tous."),
            sentence(2_000, "Aujourd'hui on va installer, euh"),
            sentence(4_500, "Aujourd'hui on va installer Supabase sur le VPS."),
            sentence(9_000, "Ensuite on ouvre le terminal."),
            sentence(12_000, "Ensuite on lance la commande."),
        ];
        let cuts = retake_cuts(&s);
        assert_eq!(cuts, vec![(2_000, 4_500)], "only the false start; two words alike isn't a retake");
        // A short try said again whole, with another sentence in between.
        let s = vec![sentence(0, "Click Save."), sentence(1_500, "No wait."), sentence(3_000, "Click Save at the top.")];
        assert_eq!(retake_cuts(&s), vec![(0, 3_000)]);
        // Too far apart: a new sentence, not a retake.
        let s = vec![sentence(0, "Open the settings page now."), sentence(30_000, "Open the settings page again.")];
        assert!(retake_cuts(&s).is_empty());
        assert!(retake_cuts(&[]).is_empty());
    }
}
