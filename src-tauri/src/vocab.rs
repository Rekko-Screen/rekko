//! The "Custom words" of the subtitles: names and terms the speech model
//! should spell right. Platform independent.
//!
//! Each line (or comma-separated item) is either a word to know, like
//! `KmerHosting`, or a fix, `heard = written`, like `camer hosting =
//! KmerHosting`. The words go to the model as a hint before it listens, and
//! afterwards what it wrote is corrected: fixes first, then any word or run
//! of up to three words that is spelled almost like a known word.

/// Most words kept, and longest hint given to the model (in characters).
const MAX_TERMS: usize = 100;
const MAX_PROMPT: usize = 600;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vocab {
    /// Words to know, as they should be written.
    pub terms: Vec<String>,
    /// (heard, written) pairs.
    pub fixes: Vec<(String, String)>,
}

impl Vocab {
    pub fn parse(text: &str) -> Vocab {
        let mut v = Vocab::default();
        for item in text.split(['\n', ',', ';']) {
            let item = item.trim();
            if item.is_empty() {
                continue;
            }
            if let Some((heard, written)) = item.split_once('=') {
                let (heard, written) = (squash(heard), squash(written));
                if !heard.is_empty() && !written.is_empty() && v.fixes.len() < MAX_TERMS {
                    v.fixes.push((heard, written.clone()));
                    v.add_term(written);
                }
            } else {
                v.add_term(squash(item));
            }
        }
        v
    }

    fn add_term(&mut self, t: String) {
        if !t.is_empty() && self.terms.len() < MAX_TERMS && !self.terms.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            self.terms.push(t);
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty() && self.fixes.is_empty()
    }

    /// The hint given to the speech model before it listens: the words, as
    /// a list, so it knows how they are spelled.
    pub fn prompt(&self) -> Option<String> {
        let mut p = String::new();
        for t in &self.terms {
            if p.chars().count() + t.chars().count() + 2 > MAX_PROMPT {
                break;
            }
            if !p.is_empty() {
                p.push_str(", ");
            }
            p.push_str(t);
        }
        (!p.is_empty()).then(|| format!("{p}."))
    }

    /// Corrects one line the model wrote.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn apply(&self, text: &str) -> String {
        let words: Vec<(u64, u64, String)> = text.split_whitespace().map(|w| (0, 0, w.to_string())).collect();
        self.apply_timed(&words).into_iter().map(|w| w.2).collect::<Vec<_>>().join(" ")
    }

    /// Corrects timed words (start, end, text). Words joined into one keep
    /// the start of the first and the end of the last.
    pub fn apply_timed(&self, timed: &[(u64, u64, String)]) -> Vec<(u64, u64, String)> {
        let mut words: Vec<Word> = timed.iter().flat_map(|(a, b, t)| t.split_whitespace().map(move |w| Word::new(w, *a, *b))).collect();
        for (heard, written) in &self.fixes {
            replace_run(&mut words, &key(heard), written, |a, b| a == b);
        }
        for t in &self.terms {
            let k = key(t);
            // Short words are too easy to mistake for ordinary ones.
            if k.chars().count() < 5 {
                replace_run(&mut words, &k, t, |a, b| a == b);
            } else {
                replace_run(&mut words, &k, t, close);
            }
        }
        words.into_iter().map(|w| (w.start, w.end, format!("{}{}{}", w.lead, w.core, w.tail))).collect()
    }
}

/// One word of a line, with the punctuation around it kept apart.
struct Word {
    lead: String,
    core: String,
    tail: String,
    start: u64,
    end: u64,
}

impl Word {
    fn new(s: &str, t0: u64, t1: u64) -> Word {
        let start = s.find(|c: char| c.is_alphanumeric()).unwrap_or(s.len());
        let end = s.rfind(|c: char| c.is_alphanumeric()).map_or(start, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
        let end = end.max(start);
        Word { lead: s[..start].to_string(), core: s[start..end].to_string(), tail: s[end..].to_string(), start: t0, end: t1 }
    }
}

/// Replaces each run of one to three words whose letters match `target`
/// (by `same`) with `written`, keeping the punctuation around the run.
fn replace_run(words: &mut Vec<Word>, target: &str, written: &str, same: impl Fn(&str, &str) -> bool) {
    if target.is_empty() {
        return;
    }
    let mut i = 0;
    while i < words.len() {
        let mut hit = None;
        let mut joined = String::new();
        for n in 1..=3 {
            let Some(w) = words.get(i + n - 1) else { break };
            if w.core.is_empty() || (n > 1 && !words[i + n - 2].tail.is_empty()) {
                break;
            }
            joined.push_str(&key(&w.core));
            if same(&joined, target) {
                hit = Some(n);
                break;
            }
        }
        // A longer run only counts when its first word is needed: "à
        // kmerhosting" must not swallow the "à".
        if let Some(n) = hit.filter(|&n| n == 1 || !same(&words[i + 1..i + n].iter().map(|w| key(&w.core)).collect::<String>(), target)) {
            if words[i].core != written || n > 1 {
                let tail = words[i + n - 1].tail.clone();
                let lead = words[i].lead.clone();
                let (start, end) = (words[i].start, words[i + n - 1].end);
                words.splice(i..i + n, [Word { lead, core: written.to_string(), tail, start, end }]);
            }
        }
        i += 1;
    }
}

/// Letters and digits only, in lower case: "Kmer-Hosting" → "kmerhosting".
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Spaces tidied: "  Kmer   Hosting " → "Kmer Hosting".
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Spelled almost the same: at most one mistake per five letters.
fn close(a: &str, b: &str) -> bool {
    let (la, lb) = (a.chars().count(), b.chars().count());
    let allowed = lb / 5;
    la.abs_diff(lb) <= allowed && distance(a, b) <= allowed
}

/// Edit distance between two strings, by characters.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_words_and_fixes() {
        let v = Vocab::parse("KmerHosting, Rekko\n camer  hosting = KmerHosting \n\n;Toscani; rekko");
        assert_eq!(v.terms, vec!["KmerHosting", "Rekko", "Toscani"]);
        assert_eq!(v.fixes, vec![("camer hosting".to_string(), "KmerHosting".to_string())]);
        assert_eq!(v.prompt().as_deref(), Some("KmerHosting, Rekko, Toscani."));
        assert!(Vocab::parse("  \n , ").is_empty());
        assert_eq!(Vocab::parse("").prompt(), None);
    }

    #[test]
    fn fixes_near_misses() {
        let v = Vocab::parse("KmerHosting\nRekko\nToscani");
        assert_eq!(v.apply("Bienvenue sur Kmer Hosting, le meilleur."), "Bienvenue sur KmerHosting, le meilleur.");
        assert_eq!(v.apply("Merci à kmerhosting!"), "Merci à KmerHosting!");
        assert_eq!(v.apply("Avec Kmer-Hosting aussi"), "Avec KmerHosting aussi");
        assert_eq!(v.apply("C'est Camerhosting"), "C'est KmerHosting");
        assert_eq!(v.apply("Ouvre Recko puis enregistre."), "Ouvre Rekko puis enregistre.");
        assert_eq!(v.apply("Je suis Toscanni."), "Je suis Toscani.");
        // Ordinary words stay as they are.
        assert_eq!(v.apply("Il faut un record et du recul."), "Il faut un record et du recul.");
        assert_eq!(v.apply("Kmer, hosting"), "Kmer, hosting");
    }

    #[test]
    fn fixes_heard_words() {
        let v = Vocab::parse("caméra osting = KmerHosting\nflow = Flou");
        assert_eq!(v.apply("Sur caméra osting."), "Sur KmerHosting.");
        assert_eq!(v.apply("Le flow, puis le reste"), "Le Flou, puis le reste");
        assert_eq!(v.apply("Le flower"), "Le flower");
    }

    #[test]
    fn joined_words_keep_their_time() {
        let v = Vocab::parse("KmerHosting");
        let t = |a, b, s: &str| (a, b, s.to_string());
        let got = v.apply_timed(&[t(0, 300, "Sur"), t(300, 600, "Kmer"), t(600, 1000, "Hosting."), t(1000, 1200, "Oui")]);
        assert_eq!(got, [t(0, 300, "Sur"), t(300, 1000, "KmerHosting."), t(1000, 1200, "Oui")]);
    }

    #[test]
    fn short_words_need_an_exact_match() {
        let v = Vocab::parse("Zed");
        assert_eq!(v.apply("zed et red"), "Zed et red");
    }

    #[test]
    fn hint_stays_short() {
        let long: Vec<String> = (0..300).map(|i| format!("Mot{i:03}")).collect();
        let v = Vocab::parse(&long.join(","));
        assert_eq!(v.terms.len(), MAX_TERMS);
        assert!(v.prompt().unwrap().chars().count() <= MAX_PROMPT + 1);
    }

    #[test]
    fn edit_distance() {
        assert_eq!(distance("rekko", "recko"), 1);
        assert_eq!(distance("", "abc"), 3);
        assert_eq!(distance("kmerhosting", "camerhosting"), 2);
    }
}
