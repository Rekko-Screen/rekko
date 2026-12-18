//! The recording effects the user turned on in Settings, and what each one
//! needs (live drawing, an editing pass afterwards…). Platform independent.

use serde::Deserialize;

use crate::events::EventLog;

/// Zoom levels offered in Settings.
pub const ZOOM_MIN: f32 = 1.25;
pub const ZOOM_MAX: f32 = 3.0;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Effects {
    /// Halo around the cursor and a ripple on each click (live).
    pub cursor_highlight: bool,
    /// Shortcuts shown at the bottom of the video.
    pub keystrokes: bool,
    /// Drawing on the screen with a hotkey (live).
    pub drawing: bool,
    /// Layout switching with a hotkey (live).
    pub layouts: bool,
    /// Chapter marks with a hotkey, listed for YouTube afterwards.
    pub chapters: bool,
    /// "Redo last sentence" hotkey: cuts the sentence afterwards.
    pub redo: bool,
    pub auto_zoom: bool,
    pub zoom_level: f32,
    pub remove_silences: bool,
    pub subtitles: bool,
    /// Whisper language code, or "auto".
    pub subtitle_language: String,
    /// Names and terms to spell right ("Custom words" in Settings).
    pub subtitle_words: String,
    /// Language of the subtitles: "" for the one spoken, "en" to translate
    /// into English (Wizard mode).
    pub subtitle_target: String,
    /// Cut the "um"s and words said twice in a row (Wizard mode).
    pub cut_fillers: bool,
    /// A chapter list found from what was said (Wizard mode).
    pub auto_chapters: bool,
    pub intro: bool,
    pub intro_name: String,
    /// Path of a PNG or JPEG logo, empty for none.
    pub intro_logo: String,
    /// A vertical 9:16 copy for Shorts, Reels and TikTok.
    pub short_export: bool,
}

impl Effects {
    pub fn zoom(&self) -> f32 {
        if self.zoom_level.is_finite() {
            self.zoom_level.clamp(ZOOM_MIN, ZOOM_MAX)
        } else {
            2.0
        }
    }

    /// The editing changes the framing, so things drawn live would move.
    pub fn reframes(&self) -> bool {
        self.auto_zoom || self.short_export
    }

    /// Shortcuts drawn into the frames while recording.
    pub fn keys_live(&self) -> bool {
        self.keystrokes && !self.reframes()
    }

    /// Shortcuts drawn by the editing pass instead (so a zoom doesn't
    /// enlarge them and the Short shows them too).
    pub fn keys_in_edit(&self) -> bool {
        self.keystrokes && self.reframes()
    }

    /// An intro and outro card with something on it.
    pub fn has_intro(&self) -> bool {
        self.intro && (!self.intro_name.trim().is_empty() || !self.intro_logo.trim().is_empty())
    }

    /// Mouse, clicks and keys must be watched during the recording.
    pub fn watches_input(&self) -> bool {
        self.cursor_highlight || self.keystrokes || self.auto_zoom || self.short_export || self.remove_silences
    }

    /// Anything live drawn on the frames, so a still screen must still be
    /// redrawn at the frame rate.
    pub fn draws_live(&self) -> bool {
        self.cursor_highlight || self.keys_live() || self.drawing || self.layouts
    }

    /// The video is edited after the recording (re-encoded).
    pub fn needs_edit(&self, log: &EventLog) -> bool {
        self.auto_zoom
            || self.remove_silences
            || self.subtitles
            || self.cut_fillers
            || self.has_intro()
            || self.short_export
            || self.keys_in_edit()
            || (self.redo && !log.redos.is_empty())
    }

    /// Something to do after the recording, even if only a chapter list.
    pub fn needs_post(&self, log: &EventLog) -> bool {
        self.needs_edit(log) || (self.chapters && !log.chapters.is_empty()) || self.auto_chapters
    }

    /// What was said is needed before the cuts are final: the "um"s and
    /// the chapters come from it.
    pub fn listens_first(&self) -> bool {
        self.cut_fillers || self.auto_chapters
    }

    /// The subtitles are translated into English.
    pub fn translates(&self) -> bool {
        self.subtitle_target.trim() == "en" && self.language() != "en"
    }

    pub fn language(&self) -> &str {
        let l = self.subtitle_language.trim();
        if crate::speech::LANGUAGES.contains(&l) {
            l
        } else {
            "auto"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_to_the_edit_when_it_reframes() {
        let mut e = Effects { keystrokes: true, ..Default::default() };
        assert!(e.keys_live() && !e.keys_in_edit());
        assert!(!e.needs_edit(&EventLog::default()));
        e.auto_zoom = true;
        assert!(!e.keys_live() && e.keys_in_edit());
        e.auto_zoom = false;
        e.short_export = true;
        assert!(e.keys_in_edit() && e.needs_edit(&EventLog::default()));
    }

    #[test]
    fn what_needs_a_pass_afterwards() {
        let mut log = EventLog::default();
        let mut e = Effects { cursor_highlight: true, drawing: true, layouts: true, ..Default::default() };
        assert!(!e.needs_post(&log) && e.draws_live());
        e.chapters = true;
        assert!(!e.needs_post(&log));
        log.chapters.push(12_000);
        assert!(e.needs_post(&log) && !e.needs_edit(&log));
        e.redo = true;
        assert!(!e.needs_edit(&log));
        log.redos.push(5_000);
        assert!(e.needs_edit(&log));
        let i = Effects { intro: true, intro_name: "  ".into(), ..Default::default() };
        assert!(!i.has_intro());
        let i = Effects { intro: true, intro_logo: "C:\\logo.png".into(), ..Default::default() };
        assert!(i.has_intro());
        let w = Effects { auto_chapters: true, ..Default::default() };
        assert!(w.needs_post(&EventLog::default()) && !w.needs_edit(&EventLog::default()) && w.listens_first());
        let w = Effects { cut_fillers: true, ..Default::default() };
        assert!(w.needs_edit(&EventLog::default()) && w.listens_first());
    }

    #[test]
    fn settings_are_checked() {
        let e: Effects = serde_json::from_str(r#"{"zoomLevel": 9, "subtitleLanguage": "xx", "autoZoom": true}"#).unwrap();
        assert_eq!(e.zoom(), ZOOM_MAX);
        assert_eq!(e.language(), "auto");
        assert!(e.auto_zoom);
        let e: Effects = serde_json::from_str(r#"{"subtitleLanguage": "fr"}"#).unwrap();
        assert_eq!(e.language(), "fr");
        assert!(!e.translates());
        let e: Effects = serde_json::from_str(r#"{"subtitleLanguage": "fr", "subtitleTarget": "en", "subtitleWords": "KmerHosting"}"#).unwrap();
        assert!(e.translates() && e.subtitle_words == "KmerHosting");
        // Nothing to translate when English is spoken.
        let e: Effects = serde_json::from_str(r#"{"subtitleLanguage": "en", "subtitleTarget": "en"}"#).unwrap();
        assert!(!e.translates());
        assert_eq!(e.zoom(), ZOOM_MIN);
    }
}
