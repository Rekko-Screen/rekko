//! A title, a description and tags for YouTube, written from what was said,
//! with no model: the sentence that announces the subject gives the title,
//! the sentences that say most about it the description, and the words that
//! come back most the tags. Platform independent.

use crate::topics::{capital, fit, guess_language, intent, key, name, phrases, Kind, Sentence};

const TITLE_MAX: usize = 80;
const SHORT_TITLE_MAX: usize = 70;
const SUMMARY_MAX: usize = 400;
/// YouTube takes 500 characters of tags, commas included.
const TAGS_MAX: usize = 450;
const TAGS_MOST: usize = 12;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Copy {
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    /// A title for each Short, in order.
    pub shorts: Vec<String>,
}

impl Copy {
    /// The text file saved next to the video.
    pub fn text(&self) -> String {
        let mut t = format!("Title\n{}\n\nDescription\n{}\n\nTags\n{}\n", self.title, self.description.trim_end(), self.tags.join(", "));
        if !self.shorts.is_empty() {
            t.push_str("\nShorts\n");
            for (i, s) in self.shorts.iter().enumerate() {
                t.push_str(&format!("{}. {s}\n", i + 1));
            }
        }
        t
    }
}

/// Greetings and sign-offs, which say nothing about the video.
fn is_greeting(s: &Sentence) -> bool {
    const OPENERS: &[&str] = &["salut", "bonjour", "bonsoir", "hello", "hi", "hey", "coucou", "welcome", "bienvenue", "merci", "thanks", "thank"];
    s.words.first().is_some_and(|w| OPENERS.contains(&key(w).as_str())) && s.words.len() <= 8
}

/// The copy for a video. `said` in output time, `chapters` its chapter
/// list as YouTube reads it ("0:00 Intro" lines), `shorts` the sentences
/// of each Short, `custom` the person's own words. None when nothing useful
/// was said.
pub fn write(said: &[Sentence], chapters: Option<&str>, shorts: &[Vec<Sentence>], custom: &[String]) -> Option<Copy> {
    let ss: Vec<Sentence> = said.iter().filter(|s| !s.words.is_empty()).cloned().collect();
    let words: usize = ss.iter().map(|s| s.words.len()).sum();
    if words < 8 {
        return None;
    }
    let language = guess_language(&ss);
    let top = phrases(&ss, custom, None);

    // The sentence that announces the subject, early in the video.
    let early = (ss.len() / 3).clamp(4, 15).min(ss.len());
    let announce = ss[..early].iter().filter_map(|s| intent(s).map(|i| (s, i))).min_by_key(|(_, (k, _))| match k {
        Kind::How => 0,
        Kind::About => 1,
        Kind::Do => 2,
    });
    let how = if language == "en" { "How to" } else { "Comment" };
    let title = match &announce {
        Some((_, (Kind::How, clause))) => fit(&format!("{how} {clause}"), TITLE_MAX),
        Some((_, (_, clause))) => fit(&capital(clause), TITLE_MAX),
        None => name(&ss, custom, None, language, TITLE_MAX)?,
    };

    // The description: the announcing sentence, then the early sentences
    // that say most about the subject.
    let subject: Vec<&str> = top.iter().take(10).flat_map(|p| p.keys.iter().map(String::as_str)).collect();
    let about = |s: &Sentence| s.words.iter().filter(|w| subject.contains(&key(w).as_str())).count() as f32 / s.words.len().max(1) as f32;
    let mut picked: Vec<&Sentence> = Vec::new();
    if let Some((s, _)) = &announce {
        picked.push(s);
    }
    let mut others: Vec<(usize, &Sentence)> = ss[..early.max(ss.len().min(20))]
        .iter()
        .enumerate()
        .filter(|(_, s)| !is_greeting(s) && s.words.len() >= 5 && !picked.iter().any(|p| p.start == s.start) && about(s) > 0.0)
        .collect();
    others.sort_by(|a, b| about(b.1).total_cmp(&about(a.1)).then(a.0.cmp(&b.0)));
    for (_, s) in others.into_iter().take(2) {
        picked.push(s);
    }
    picked.sort_by_key(|s| s.start);
    let mut summary = String::new();
    for s in picked {
        let mut t = capital(&s.text());
        if !t.ends_with(['.', '!', '?', '…']) {
            t.push('.');
        }
        if summary.chars().count() + t.chars().count() + 1 > SUMMARY_MAX {
            break;
        }
        if !summary.is_empty() {
            summary.push(' ');
        }
        summary.push_str(&t);
    }
    if summary.is_empty() {
        summary = format!("{title}.");
    }

    // Tags: the person's own words first, then the phrases that come back.
    let mut tags: Vec<String> = Vec::new();
    let mut length = 0;
    // A tag is a name or a phrase said more than once.
    let candidates = custom.iter().map(|c| c.trim().to_string()).chain(top.iter().filter(|p| p.named || p.count >= 2.0).map(|p| p.text.clone()));
    for t in candidates {
        let t = t.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
        if t.chars().count() < 2 || tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
            continue;
        }
        if tags.len() >= TAGS_MOST || length + t.chars().count() + 1 > TAGS_MAX {
            break;
        }
        length += t.chars().count() + 1;
        tags.push(t);
    }

    let mut description = summary;
    if let Some(list) = chapters.filter(|c| !c.trim().is_empty()) {
        description.push_str("\n\n");
        description.push_str(list.trim_end());
        description.push('\n');
    }
    let hashtags: Vec<String> = tags
        .iter()
        .filter(|t| !t.contains(' '))
        .take(3)
        .map(|t| format!("#{}", t.chars().filter(|c| c.is_alphanumeric()).collect::<String>()))
        .collect();
    if !hashtags.is_empty() {
        description = format!("{}\n\n{}\n", description.trim_end(), hashtags.join(" "));
    }

    let shorts = shorts
        .iter()
        .enumerate()
        .map(|(i, part)| name(part, custom, Some(&ss), language, SHORT_TITLE_MAX).unwrap_or_else(|| format!("{title} ({})", i + 1)))
        .collect();
    Some(Copy { title, description, tags, shorts })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::topics::sentences;

    fn said(text: &str) -> Vec<Sentence> {
        let words: Vec<(u64, u64, String)> = text.split_whitespace().enumerate().map(|(i, w)| (i as u64 * 400, i as u64 * 400 + 350, w.to_string())).collect();
        sentences(&words)
    }

    const TALK: &str = "Salut tout le monde. Aujourd'hui je vais vous montrer comment installer WordPress sur un VPS. \
        On commence par ouvrir le terminal du VPS. Ensuite on installe Nginx et PHP pour WordPress. \
        WordPress a besoin d'une base MySQL. On crée la base MySQL puis on lance l'installation de WordPress. \
        Voilà, votre site WordPress tourne sur le VPS. Merci d'avoir regardé.";

    #[test]
    fn the_title_comes_from_what_is_announced() {
        let c = write(&said(TALK), None, &[], &[]).unwrap();
        assert_eq!(c.title, "Comment installer WordPress sur un VPS");
        assert!(c.description.starts_with("Aujourd'hui je vais vous montrer comment installer WordPress sur un VPS."), "{}", c.description);
        assert!(!c.description.contains("Salut") && !c.description.contains("Merci"), "{}", c.description);
        assert!(c.description.chars().count() < 600);
    }

    #[test]
    fn tags_are_the_words_that_come_back_with_the_persons_own_first() {
        let c = write(&said(TALK), None, &[], &["KmerHosting".into()]).unwrap();
        assert_eq!(c.tags[0], "KmerHosting");
        assert!(c.tags.iter().any(|t| t.contains("WordPress")), "{:?}", c.tags);
        assert!(c.tags.iter().any(|t| t.contains("VPS")), "{:?}", c.tags);
        assert!(!c.tags.iter().any(|t| t == "Merci" || t == "besoin"), "{:?}", c.tags);
        assert!(c.tags.len() <= TAGS_MOST && c.tags.join(",").chars().count() <= TAGS_MAX);
        assert!(c.description.contains("#KmerHosting") && c.description.contains("#WordPress"), "{}", c.description);
    }

    #[test]
    fn chapters_go_in_the_description_and_shorts_get_titles() {
        let ss = said(TALK);
        let list = crate::smart_edit::chapter_text(&[(0, "Intro".to_string()), (65_000, "Installer Nginx".to_string()), (130_000, "La base MySQL".to_string())]);
        let shorts = vec![ss[3..5].to_vec()];
        let c = write(&ss, list.as_deref(), &shorts, &[]).unwrap();
        assert!(c.description.contains("\n0:00 Intro\n1:05 Installer Nginx\n2:10 La base MySQL\n"), "{}", c.description);
        assert_eq!(c.shorts.len(), 1);
        assert!(!c.shorts[0].is_empty());
        let file = c.text();
        assert!(file.starts_with("Title\nComment installer WordPress sur un VPS\n\nDescription\n"), "{file}");
        assert!(file.contains("\nTags\n") && file.contains("\nShorts\n1. "), "{file}");
    }

    #[test]
    fn english_and_no_announcement() {
        let c = write(&said("We open the Docker dashboard. Docker shows every container. The Docker logs tell what failed."), None, &[], &[]).unwrap();
        assert!(c.title.contains("Docker"), "{}", c.title);
        let none = write(&said("Okay. Yes."), None, &[], &[]);
        assert_eq!(none, None);
    }
}
