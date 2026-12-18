//! What a recording is about, from what was said: its sentences, the words
//! and phrases that matter, and the "today I'll show you how to ..."
//! sentence that tells its subject. Used for chapter names, the YouTube
//! title, description and tags, and to pick the moments for Shorts.
//! Works offline in French and English, with no model. Platform independent.

use std::collections::HashMap;

use crate::edit_plan::Timed;
use crate::smart_edit::is_filler;

/// One sentence: when it starts and ends (ms) and its words as said.
#[derive(Clone, Debug, PartialEq)]
pub struct Sentence {
    pub start: u64,
    pub end: u64,
    pub words: Vec<String>,
}

impl Sentence {
    pub fn text(&self) -> String {
        self.words.join(" ")
    }
}

/// The words cut into sentences at their end marks, without the "um"s.
pub fn sentences(words: &[Timed]) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    let mut open = false;
    for (a, b, t) in words {
        if is_filler(t) || t.trim().is_empty() {
            continue;
        }
        if !open {
            out.push(Sentence { start: *a, end: *b, words: Vec::new() });
            open = true;
        }
        let s = out.last_mut().unwrap();
        s.end = *b;
        s.words.push(t.trim().to_string());
        if ends_sentence(t) {
            open = false;
        }
    }
    out
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…'])
}

fn ends_clause(word: &str) -> bool {
    word.trim_end().ends_with(['.', '!', '?', '…', ',', ';', ':'])
}

/// Lowercase letters and digits of a word, without a French elision
/// ("l'installation" is "installation").
pub fn key(word: &str) -> String {
    let w = word.trim().replace('’', "'");
    let w = match w.split_once('\'') {
        Some((head, tail)) if head.chars().count() <= 2 && !tail.is_empty() => tail.to_string(),
        _ => w,
    };
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Words that carry no subject, in French and English.
const STOP: &[&str] = &[
    // French
    "a", "à", "ai", "aie", "ainsi", "alors", "allez", "aller", "allons", "après", "as", "au", "aucun", "aujourd", "aujourdhui",
    "aussi", "autre", "autres", "aux", "avait", "avant", "avec", "avez", "avoir", "avons", "bah", "beaucoup", "ben", "bien", "bon",
    "bonjour", "c", "ça", "car", "ce", "ceci", "cela", "celle", "celui", "ces", "cet", "cette", "chaque", "chose", "choses", "ci",
    "clique", "cliquer", "cliquez", "comme", "comment", "d", "dans", "de", "déjà", "des", "deux", "dire", "dit", "dois", "doit",
    "donc", "dont", "du", "elle", "elles", "en", "encore", "ensemble", "ensuite", "entre", "est", "et", "étaient", "était", "été",
    "être", "eu", "fait", "faire", "faites", "fais", "faut", "fois", "hein", "ici", "il", "ils", "j", "je", "jusqu", "juste", "l",
    "la", "là", "le", "les", "leur", "leurs", "lui", "m", "ma", "mais", "maintenant", "me", "même", "mes", "met", "mettre", "moi",
    "mon", "montrer", "n", "ne", "ni", "non", "nos", "notre", "nous", "ok", "okay", "on", "ont", "ou", "où", "oui", "par", "parce",
    "parler", "pas", "petit", "petite", "peu", "peut", "peux", "pouvez", "pouvons", "plus", "pour", "pourquoi", "premier",
    "première", "puis", "qu", "quand", "que", "quel", "quelle", "quelque", "qui", "quoi", "rien", "s", "sa", "sans", "se", "ses",
    "si", "simplement", "son", "sont", "sous", "suis", "sur", "t", "ta", "te", "tes", "toi", "ton", "tous", "tout", "toute",
    "toutes", "très", "trois", "truc", "tu", "un", "une", "va", "vais", "vas", "veux", "voici", "voilà", "voir", "vont", "vos",
    "votre", "vous", "voulez", "vraiment", "y", "vidéo", "vidéos", "salut", "merci", "besoin", "abonnez", "abonner", "chaîne", "commence", "commencer", "termine", "terminer", "regarder", "regardez", "allé", "fallait", "aime",
    // English
    "about", "after", "again", "all", "also", "am", "an", "and", "any", "are", "as", "at", "be", "because", "been", "before",
    "being", "but", "by", "can", "click", "come", "could", "did", "do", "does", "doing", "done", "don't", "down", "each", "even",
    "every", "for", "from", "get", "gets", "go", "goes", "going", "gonna", "got", "guys", "had", "has", "have", "he", "hello",
    "her", "here", "hey", "him", "his", "how", "i", "if", "in", "into", "is", "it", "its", "just", "know", "let", "lets", "like",
    "look", "make", "me", "more", "my", "need", "next", "no", "not", "now", "of", "off", "ok", "on", "one", "only", "or", "our",
    "out", "over", "really", "right", "see", "she", "should", "show", "so", "some", "something", "that", "thats", "the", "their",
    "them", "then", "there", "these", "they", "thing", "things", "this", "those", "through", "to", "today", "too", "up", "us",
    "very", "video", "videos", "want", "wanna", "was", "way", "we", "well", "were", "what", "when", "where", "which", "while",
    "who", "why", "will", "with", "would", "yeah", "yes", "you", "your", "youre", "were", "well", "ill", "im", "ive", "weve",
    "theres", "its", "dont", "cant", "first", "also", "use", "using", "here's", "heres", "basically", "actually", "pretty", "thanks", "thank", "subscribe", "channel", "start", "started",
];

pub fn is_stop(k: &str) -> bool {
    k.is_empty() || STOP.contains(&k) || k.chars().all(|c| c.is_numeric()) || k.chars().count() < 3
}

/// The language most of the words are in: "fr" or "en".
pub fn guess_language(sentences: &[Sentence]) -> &'static str {
    const FR: &[&str] = &["le", "la", "les", "et", "est", "je", "vous", "nous", "une", "des", "pour", "dans", "pas", "que", "on"];
    const EN: &[&str] = &["the", "and", "is", "you", "we", "to", "of", "this", "that", "it", "for", "in", "with", "are", "on"];
    let (mut fr, mut en) = (0, 0);
    for w in sentences.iter().flat_map(|s| s.words.iter()) {
        let k = key(w);
        fr += FR.contains(&k.as_str()) as u32;
        en += EN.contains(&k.as_str()) as u32;
    }
    if en > fr {
        "en"
    } else {
        "fr"
    }
}

/// A phrase that tells the subject, as said, and how much it counts.
#[derive(Clone, Debug, PartialEq)]
pub struct Phrase {
    pub text: String,
    pub keys: Vec<String>,
    pub score: f32,
    /// How many times it was said.
    pub count: f32,
    /// Written with a capital inside a sentence (a name), or one of the
    /// person's own words.
    pub named: bool,
}

/// The phrases that matter most in `sentences`, best first: runs of up to
/// three words that aren't small words, scored by how often their words
/// come back. Names (written with a capital inside a sentence) and the
/// person's own custom words count more. `against`, when given, is the
/// whole recording: a phrase common everywhere counts less in a part of it.
pub fn phrases(sentences: &[Sentence], custom: &[String], against: Option<&[Sentence]>) -> Vec<Phrase> {
    let custom: Vec<String> = custom.iter().map(|c| key(c)).filter(|k| !k.is_empty()).collect();
    let mut freq: HashMap<String, f32> = HashMap::new();
    let mut named: HashMap<String, bool> = HashMap::new();
    // Runs of subject words, with the words as said.
    let mut runs: Vec<Vec<(String, String)>> = Vec::new();
    for s in sentences {
        let mut run: Vec<(String, String)> = Vec::new();
        for (i, w) in s.words.iter().enumerate() {
            let k = key(w);
            let clean = w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
            if is_stop(&k) {
                if !run.is_empty() {
                    runs.push(std::mem::take(&mut run));
                }
                continue;
            }
            *freq.entry(k.clone()).or_default() += 1.0;
            let capital = clean.chars().next().is_some_and(char::is_uppercase);
            if i > 0 && capital {
                named.insert(k.clone(), true);
            }
            run.push((k, clean));
            if ends_clause(w) {
                runs.push(std::mem::take(&mut run));
            }
        }
        if !run.is_empty() {
            runs.push(run);
        }
    }
    let whole: Option<HashMap<String, f32>> = against.map(|all| {
        let mut m: HashMap<String, f32> = HashMap::new();
        for w in all.iter().flat_map(|s| s.words.iter()) {
            *m.entry(key(w)).or_default() += 1.0;
        }
        m
    });
    let total_words: f32 = whole.as_ref().map_or(0.0, |m| m.values().sum());
    let part_words: f32 = freq.values().sum::<f32>().max(1.0);
    let weight = |k: &str| -> f32 {
        let f = freq.get(k).copied().unwrap_or(0.0);
        let mut s = f;
        if named.get(k).copied().unwrap_or(false) {
            s *= 1.6;
        }
        if custom.iter().any(|c| c == k) {
            s *= 2.5;
        }
        if let Some(m) = &whole {
            // Lift: how much more often the word comes here than overall.
            let overall = m.get(k).copied().unwrap_or(f) / total_words.max(1.0);
            let here = f / part_words;
            s *= (here / overall.max(1e-6)).clamp(0.3, 4.0);
        }
        s
    };
    // Each phrase (one to three words in a row), with how often it comes
    // and the way it was said most.
    let mut found: HashMap<Vec<String>, (f32, HashMap<String, u32>)> = HashMap::new();
    for run in &runs {
        for len in 1..=3.min(run.len()) {
            for chunk in run.windows(len) {
                let keys: Vec<String> = chunk.iter().map(|p| p.0.clone()).collect();
                let said = chunk.iter().map(|p| p.1.as_str()).collect::<Vec<_>>().join(" ");
                let e = found.entry(keys).or_default();
                e.0 += 1.0;
                *e.1.entry(said).or_default() += 1;
            }
        }
    }
    let mut out: Vec<Phrase> = found
        .into_iter()
        .map(|(keys, (count, forms))| {
            let text = forms.into_iter().max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0))).map(|f| f.0).unwrap_or_default();
            let mean = keys.iter().map(|k| weight(k)).sum::<f32>() / keys.len() as f32;
            // A phrase said again is a name for the subject ("certificat SSL").
            let together = if keys.len() > 1 && count >= 2.0 { 0.15 * mean * keys.len() as f32 } else { 0.0 };
            let score = mean * (1.0 + 0.35 * (count - 1.0)) + together;
            let own = keys.iter().any(|k| custom.contains(k));
            let named = own || keys.iter().any(|k| named.get(k).copied().unwrap_or(false));
            Phrase { text, keys, score: if own { score + 1000.0 } else { score }, count, named }
        })
        .filter(|p| !p.text.is_empty())
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.text.cmp(&b.text)));
    for p in &mut out {
        if p.score >= 1000.0 {
            p.score -= 1000.0;
        }
    }
    // A phrase whose words are all in a better one says nothing new.
    let mut kept: Vec<Phrase> = Vec::new();
    for p in out {
        if kept.iter().any(|k| p.keys.iter().all(|w| k.keys.contains(w)) || k.keys.iter().all(|w| p.keys.contains(w))) {
            continue;
        }
        kept.push(p);
    }
    kept
}

/// The start of what a sentence announces: "je vais vous montrer comment
/// installer WordPress" gives (`How`, "installer WordPress").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// "how to ...", "comment ..."
    How,
    /// "talk about ...", "parler de ..."
    About,
    /// "today we'll ...", "on va ..."
    Do,
}

/// What people say to announce the subject, lowercase, and the kind of
/// clause that follows. Longer ones first, so the most precise one wins.
const INTENTS: &[(&str, Kind)] = &[
    // French
    ("je vais vous montrer comment", Kind::How),
    ("je vais te montrer comment", Kind::How),
    ("je vais vous expliquer comment", Kind::How),
    ("je vais t'expliquer comment", Kind::How),
    ("on va voir ensemble comment", Kind::How),
    ("nous allons voir comment", Kind::How),
    ("on va voir comment", Kind::How),
    ("vous allez apprendre à", Kind::How),
    ("tu vas apprendre à", Kind::How),
    ("on va apprendre à", Kind::How),
    ("voici comment", Kind::How),
    ("je vais vous parler de", Kind::About),
    ("je vais vous parler du", Kind::About),
    ("je vais vous parler des", Kind::About),
    ("on va parler de", Kind::About),
    ("on va parler du", Kind::About),
    ("on va parler des", Kind::About),
    ("nous allons parler de", Kind::About),
    ("je vais vous présenter", Kind::About),
    ("je vais te présenter", Kind::About),
    ("on va découvrir", Kind::About),
    ("je vais vous montrer", Kind::Do),
    ("je vais te montrer", Kind::Do),
    ("aujourd'hui on va", Kind::Do),
    ("aujourd'hui nous allons", Kind::Do),
    ("aujourd'hui je vais", Kind::Do),
    ("dans cette vidéo on va", Kind::Do),
    ("dans cette vidéo je vais", Kind::Do),
    ("maintenant on va", Kind::Do),
    ("maintenant nous allons", Kind::Do),
    ("ensuite on va", Kind::Do),
    ("on passe à", Kind::About),
    ("passons à", Kind::About),
    ("passons maintenant à", Kind::About),
    // English
    ("i'm going to show you how to", Kind::How),
    ("i am going to show you how to", Kind::How),
    ("i'll show you how to", Kind::How),
    ("i will show you how to", Kind::How),
    ("let me show you how to", Kind::How),
    ("we're going to see how to", Kind::How),
    ("we are going to see how to", Kind::How),
    ("we'll see how to", Kind::How),
    ("you'll learn how to", Kind::How),
    ("you will learn how to", Kind::How),
    ("here's how to", Kind::How),
    ("this is how to", Kind::How),
    ("i'm going to talk about", Kind::About),
    ("we're going to talk about", Kind::About),
    ("let's talk about", Kind::About),
    ("i'm going to show you", Kind::Do),
    ("i'll show you", Kind::Do),
    ("today we're going to", Kind::Do),
    ("today i'm going to", Kind::Do),
    ("in this video we're going to", Kind::Do),
    ("in this video i'm going to", Kind::Do),
    ("in this video i'll", Kind::Do),
    ("now let's", Kind::Do),
    ("next let's", Kind::Do),
    ("let's move on to", Kind::About),
];

/// The subject a sentence announces, if it does: its kind and the clause
/// after the announcing words (as said, without the end mark).
pub fn intent(s: &Sentence) -> Option<(Kind, String)> {
    let said = s.text().replace('’', "'");
    let lower = said.to_lowercase();
    // "How to" says the most, then "about", then a plain "we'll ...".
    let rank = |k: Kind| match k {
        Kind::How => 0,
        Kind::About => 1,
        Kind::Do => 2,
    };
    let (at, len, kind) = INTENTS.iter().filter_map(|(p, k)| find_words(&lower, p).map(|i| (i, p.len(), *k))).min_by_key(|x| (rank(x.2), x.0))?;
    // Byte offsets are the same in `said` and `lower` for these characters
    // only when lowercasing keeps lengths; check before slicing.
    let rest = if said.len() == lower.len() { &said[at + len..] } else { &lower[at + len..] };
    let clause = clause_of(rest);
    let words = clause.split_whitespace().filter(|w| !is_stop(&key(w))).count();
    (words >= 1 && clause.chars().count() >= 4).then_some((kind, clause))
}

/// Where `phrase` starts in `text` as whole words.
fn find_words(text: &str, phrase: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = text[from..].find(phrase).map(|i| i + from) {
        let before = text[..i].chars().next_back();
        let after = text[i + phrase.len()..].chars().next();
        if before.is_none_or(|c| !c.is_alphanumeric()) && after.is_none_or(|c| !c.is_alphanumeric()) {
            return Some(i);
        }
        from = i + phrase.len();
    }
    None
}

/// The clause at the start of `rest`: up to the first end mark, without
/// what usually trails ("ensemble", "dans cette vidéo"), at most 12 words.
fn clause_of(rest: &str) -> String {
    let mut words = Vec::new();
    for w in rest.split_whitespace() {
        let end = ends_clause(w) && !w.ends_with(':');
        let clean = w.trim_end_matches(['.', '!', '?', '…', ',', ';', ':']);
        if !clean.is_empty() {
            words.push(clean.to_string());
        }
        if end || words.len() >= 12 {
            break;
        }
    }
    const TRAILING: &[&str] = &["ensemble", "aujourd'hui", "today", "together", "here", "ici", "rapidement", "quickly"];
    while words.last().is_some_and(|w| TRAILING.contains(&w.to_lowercase().as_str()) || is_stop(&key(w)) && words.len() > 1) {
        words.pop();
    }
    words.join(" ")
}

/// `text` with a capital first letter.
pub fn capital(text: &str) -> String {
    let mut c = text.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// `text` cut to at most `max` characters at a word boundary.
pub fn fit(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let mut out = String::new();
    for w in text.split_whitespace() {
        if out.chars().count() + w.chars().count() + 1 > max {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out.trim_end_matches([',', ';', ':']).to_string()
}

/// A short name for what `sentences` say: what they announce, or else
/// their best phrases. `against` is the whole recording when naming a part.
pub fn name(sentences: &[Sentence], custom: &[String], against: Option<&[Sentence]>, language: &str, max: usize) -> Option<String> {
    let how = if language == "en" { "How to" } else { "Comment" };
    for s in sentences.iter().take(3) {
        if let Some((kind, clause)) = intent(s) {
            let t = match kind {
                Kind::How => format!("{how} {clause}"),
                Kind::About | Kind::Do => capital(&clause),
            };
            return Some(fit(&t, max));
        }
    }
    let ps = phrases(sentences, custom, against);
    let first = ps.first()?;
    let and = if language == "en" { "and" } else { "et" };
    let t = match ps.get(1) {
        Some(second) if second.score > first.score * 0.45 => format!("{} {and} {}", capital(&first.text), second.text),
        _ => capital(&first.text),
    };
    Some(fit(&t, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> Vec<Sentence> {
        let words: Vec<Timed> = text.split_whitespace().enumerate().map(|(i, w)| (i as u64 * 400, i as u64 * 400 + 350, w.to_string())).collect();
        sentences(&words)
    }

    #[test]
    fn sentences_end_at_their_marks_and_skip_the_ums() {
        let ss = said("Bonjour euh tout le monde. On commence ? Oui.");
        assert_eq!(ss.len(), 3);
        assert_eq!(ss[0].text(), "Bonjour tout le monde.");
        assert_eq!(ss[1].start, 5 * 400);
    }

    #[test]
    fn keys_drop_french_elisions() {
        assert_eq!(key("l'installation,"), "installation");
        assert_eq!(key("d’abord"), "abord");
        assert_eq!(key("WordPress."), "wordpress");
        assert_eq!(key("aujourd'hui"), "aujourdhui");
    }

    #[test]
    fn the_subject_is_found_in_what_is_announced() {
        let ss = said("Salut tout le monde. Aujourd'hui je vais vous montrer comment installer WordPress sur un VPS. C'est parti.");
        assert_eq!(intent(&ss[1]), Some((Kind::How, "installer WordPress sur un VPS".into())));
        assert_eq!(name(&ss, &[], None, "fr", 70).as_deref(), Some("Comment installer WordPress sur un VPS"));
        let en = said("Hey guys. In this video I'll show you how to deploy a Rust app on Fly. Let's go.");
        assert_eq!(name(&en, &[], None, "en", 70).as_deref(), Some("How to deploy a Rust app on Fly"));
    }

    #[test]
    fn without_an_announcement_the_best_phrases_name_it() {
        let ss = said(
            "Le serveur Nginx reçoit la requête. Nginx transmet au serveur PHP. Le cache Redis garde les pages. Redis répond vite. Nginx et Redis travaillent ensemble.",
        );
        let ps = phrases(&ss, &[], None);
        let top: Vec<&str> = ps.iter().take(2).map(|p| p.text.as_str()).collect();
        assert!(top.contains(&"Nginx") && top.contains(&"Redis"), "{top:?}");
        let n = name(&ss, &[], None, "fr", 70).unwrap();
        assert!(n.contains("Nginx") || n.contains("Redis"), "{n}");
    }

    #[test]
    fn custom_words_come_first() {
        let ss = said("On ouvre le tableau de bord. Le tableau de bord montre KmerHosting. Le tableau de bord est simple.");
        let ps = phrases(&ss, &["KmerHosting".into()], None);
        assert_eq!(ps[0].text, "KmerHosting");
    }

    #[test]
    fn a_part_is_named_by_what_sets_it_apart() {
        let all = said("Docker installe tout. Docker lance le conteneur. Docker garde les volumes. Le pare-feu bloque les ports. Le pare-feu protège le serveur.");
        let part = &all[3..];
        let n = name(part, &[], Some(&all), "fr", 50).unwrap();
        assert!(n.to_lowercase().contains("pare-feu"), "{n}");
    }

    #[test]
    fn language_is_guessed() {
        assert_eq!(guess_language(&said("We open the file and you see the code.")), "en");
        assert_eq!(guess_language(&said("On ouvre le fichier et vous voyez le code.")), "fr");
    }

    #[test]
    fn long_names_are_cut_at_a_word() {
        assert_eq!(fit("Comment installer WordPress sur un serveur", 25), "Comment installer");
        assert_eq!(fit("Court", 25), "Court");
    }
}
