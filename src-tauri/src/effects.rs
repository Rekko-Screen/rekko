//! The recording effects the user turned on in Settings, and what each one
//! needs (live drawing, an editing pass afterwards…). Platform independent.

use serde::Deserialize;

use crate::edit_plan::DeadTime;
use crate::events::EventLog;
use crate::zoom::ZoomOptions;

/// Zoom levels offered in Settings.
pub const ZOOM_MIN: f32 = 1.25;
pub const ZOOM_MAX: f32 = 3.0;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Effects {
    /// Halo around the cursor and a ripple on each click (live).
    pub cursor_highlight: bool,
    /// What the highlight shows: "clicks" (ripples only), "circle" (the
    /// halo only), anything else both.
    pub cursor_style: String,
    /// Colour of the halo and left-click ripples, like "#ffd60a"; empty or
    /// wrong for the usual yellow.
    pub cursor_color: String,
    /// Shortcuts shown at the bottom of the video.
    pub keystrokes: bool,
    /// Drawing on the screen with a hotkey (live).
    pub drawing: bool,
    /// Chapter marks are listed for YouTube afterwards (set by Studio, not
    /// sent by the app).
    pub chapters: bool,
    /// "Redo last sentence" marks (made while recording, before 0.21) cut
    /// the sentence afterwards (set by Studio with the retakes).
    pub redo: bool,
    /// Sentences started again are found from the words, and the first
    /// try is cut (Studio).
    pub cut_retakes: bool,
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
    /// Subtitle files (.srt) saved next to the video, whether or not the
    /// subtitles are written into it (Wizard mode).
    pub subtitle_files: bool,
    /// A file in the language spoken.
    pub subtitle_file_spoken: bool,
    /// A file in English (translated unless English is spoken).
    pub subtitle_file_english: bool,
    /// A card before the video: title, name and logo.
    pub intro: bool,
    /// The video's title on the intro (optional).
    pub intro_title: String,
    /// Name or channel, on both cards.
    pub intro_name: String,
    /// Path of a PNG or JPEG logo, empty for none.
    pub intro_logo: String,
    /// Intro length; 0 for the usual 3 s.
    pub intro_ms: u64,
    /// A card after the last word.
    pub outro: bool,
    /// What the outro says; empty for "Thanks for watching".
    pub outro_text: String,
    /// Outro length; 0 for the usual 4 s.
    pub outro_ms: u64,
    /// A 20 s outro with the text on the left, for YouTube's end screen.
    pub end_screen: bool,
    /// A Subscribe button on the outro.
    pub subscribe: bool,
    /// "minimal", "bold", "gradient" or "video".
    pub card_look: String,
    /// "fade", "rise", "zoom", "slide" or "type".
    pub card_motion: String,
    /// Background and accent colours, like "#121214".
    pub card_color: String,
    pub card_accent: String,
    /// "small", "medium" or "large".
    pub logo_size: String,
    /// "above" or "left".
    pub logo_place: String,
    /// Path of a music file played under both cards, empty for none.
    pub card_music: String,
    /// 0 to 100.
    pub music_volume: u32,
    /// A vertical 9:16 copy for Shorts, Reels and TikTok.
    pub short_export: bool,
    /// The best two or three moments as vertical Shorts (Wizard mode).
    pub auto_shorts: bool,
    /// A YouTube title, description and tags from what was said (Wizard).
    pub youtube_text: bool,
    /// What the smart zoom follows (0.25). None does what the zoom did
    /// before: typing and clicks.
    pub smart_zoom: Option<SmartZoom>,
    /// Cut dead time: silent pauses cut, waits sped up (0.25).
    pub dead_time: DeadTime,
    /// A zoom enlarges with a sharper filter that brings out text.
    pub sharp_zoom: bool,
    /// The pointer is drawn back by the editing, smoothly, from where it
    /// went (the recording is made without it).
    pub smooth_cursor: bool,
    /// The edited copy uses the encoder settings made for screens.
    pub screen_tuned: bool,
}

/// The smart zoom's rules, each with its own switch.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct SmartZoom {
    pub typing: bool,
    pub clicks: bool,
    /// Typing is found on the screen (the line that changes).
    pub screen: bool,
    /// Output after a command.
    pub output: bool,
    /// The mouse resting on something while you speak.
    pub hover: bool,
}

impl Effects {
    /// Whether the halo follows the mouse all the time.
    pub fn cursor_circle(&self) -> bool {
        self.cursor_highlight && self.cursor_style != "clicks"
    }

    /// Whether each click makes a ripple.
    pub fn click_ripples(&self) -> bool {
        self.cursor_highlight && self.cursor_style != "circle"
    }

    /// Colour of the halo and the left-click ripples.
    pub fn cursor_rgb(&self) -> (u8, u8, u8) {
        crate::cards::parse_hex(&self.cursor_color).unwrap_or(crate::compose::HALO)
    }

    pub fn zoom(&self) -> f32 {
        if self.zoom_level.is_finite() {
            self.zoom_level.clamp(ZOOM_MIN, ZOOM_MAX)
        } else {
            2.0
        }
    }

    /// What the zoom follows.
    pub fn zoom_options(&self) -> ZoomOptions {
        match self.smart_zoom {
            Some(z) => ZoomOptions { level: self.zoom(), typing: z.typing, clicks: z.clicks, screen: z.screen, output: z.output, hover: z.hover },
            None => ZoomOptions::basic(self.zoom()),
        }
    }

    /// The zoom needs to hear when you speak.
    pub fn zoom_hears(&self) -> bool {
        self.auto_zoom && self.smart_zoom.is_some_and(|z| z.hover)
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

    /// An intro card with something on it.
    pub fn has_intro(&self) -> bool {
        self.intro
            && (!self.intro_title.trim().is_empty() || !self.intro_name.trim().is_empty() || !self.intro_logo.trim().is_empty())
    }

    /// An outro card (it always says something).
    pub fn has_outro(&self) -> bool {
        self.outro
    }

    pub fn has_cards(&self) -> bool {
        self.has_intro() || self.has_outro()
    }

    /// How long the intro lasts in the video (0 without one).
    pub fn intro_len_ms(&self) -> u64 {
        if !self.has_intro() {
            return 0;
        }
        let ms = if self.intro_ms == 0 { crate::cards::INTRO_MS } else { self.intro_ms };
        ms.clamp(crate::cards::INTRO_MIN_MS, crate::cards::INTRO_MAX_MS)
    }

    /// How long the outro lasts in the video (0 without one).
    pub fn outro_len_ms(&self) -> u64 {
        if !self.has_outro() {
            0
        } else if self.end_screen {
            crate::cards::END_SCREEN_MS
        } else {
            let ms = if self.outro_ms == 0 { crate::cards::OUTRO_MS } else { self.outro_ms };
            ms.clamp(crate::cards::OUTRO_MIN_MS, crate::cards::OUTRO_MAX_MS)
        }
    }

    /// Music under the cards, at 0 to 1.
    pub fn music(&self) -> Option<(&str, f32)> {
        let path = self.card_music.trim();
        (self.has_cards() && !path.is_empty() && self.music_volume > 0).then(|| (path, self.music_volume.min(100) as f32 / 100.0))
    }

    /// Mouse, clicks and keys are needed by the editing (they are always
    /// watched while recording a video).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn watches_input(&self) -> bool {
        self.cursor_highlight || self.keystrokes || self.auto_zoom || self.short_export || self.auto_shorts || self.remove_silences || self.dead_time.is_on()
    }

    /// Anything live drawn on the frames, so a still screen must still be
    /// redrawn at the frame rate.
    pub fn draws_live(&self) -> bool {
        self.cursor_highlight || self.keys_live() || self.drawing
    }

    /// The video is edited after the recording (re-encoded).
    pub fn needs_edit(&self, log: &EventLog) -> bool {
        self.auto_zoom
            || self.remove_silences
            || self.subtitles
            || self.cut_fillers
            || self.has_cards()
            || self.short_export
            || self.auto_shorts
            || self.keys_in_edit()
            || (self.redo && !log.redos.is_empty())
            || self.cut_retakes
            || self.dead_time.is_on()
            || (self.smooth_cursor && !log.pointer.is_empty())
    }

    /// Something to do after the recording, even if only a chapter list.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn needs_post(&self, log: &EventLog) -> bool {
        self.needs_edit(log)
            || (self.chapters && !log.chapters.is_empty())
            || self.auto_chapters
            || self.writes_subtitle_files()
            || self.youtube_text
    }

    /// A subtitle file in the language spoken is saved.
    pub fn file_spoken(&self) -> bool {
        self.subtitle_files && self.subtitle_file_spoken
    }

    /// A subtitle file in English is saved.
    pub fn file_english(&self) -> bool {
        self.subtitle_files && self.subtitle_file_english
    }

    pub fn writes_subtitle_files(&self) -> bool {
        self.file_spoken() || self.file_english()
    }

    /// English is spoken (as set), so the English file needs no translation.
    pub fn speaks_english(&self) -> bool {
        self.language() == "en"
    }

    /// What was said is needed before the cuts are final: the "um"s and
    /// the chapters come from it.
    pub fn listens_first(&self) -> bool {
        self.cut_fillers || self.cut_retakes || self.auto_chapters || self.auto_shorts || self.youtube_text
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
    fn subtitle_files_need_a_pass_but_no_edit() {
        let log = EventLog::default();
        let mut e = Effects { subtitle_files: true, ..Default::default() };
        assert!(!e.writes_subtitle_files() && !e.needs_post(&log), "no language picked");
        e.subtitle_file_english = true;
        assert!(e.file_english() && !e.file_spoken());
        assert!(e.needs_post(&log) && !e.needs_edit(&log), "the video stays as recorded");
        e.subtitle_files = false;
        assert!(!e.writes_subtitle_files(), "the main switch turns both off");
    }

    #[test]
    fn what_needs_a_pass_afterwards() {
        let mut log = EventLog::default();
        let mut e = Effects { cursor_highlight: true, drawing: true, ..Default::default() };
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
        let i = Effects { intro: true, intro_title: "Deploy".into(), ..Default::default() };
        assert!(i.has_intro() && !i.has_outro());
        let w = Effects { auto_chapters: true, ..Default::default() };
        assert!(w.needs_post(&EventLog::default()) && !w.needs_edit(&EventLog::default()) && w.listens_first());
        let w = Effects { cut_fillers: true, ..Default::default() };
        assert!(w.needs_edit(&EventLog::default()) && w.listens_first());
        let w = Effects { youtube_text: true, ..Default::default() };
        assert!(w.needs_post(&EventLog::default()) && !w.needs_edit(&EventLog::default()) && w.listens_first());
        let w = Effects { auto_shorts: true, ..Default::default() };
        assert!(w.needs_edit(&EventLog::default()) && w.listens_first() && w.watches_input());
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

    #[test]
    fn card_lengths_and_music() {
        let mut e = Effects::default();
        assert_eq!((e.intro_len_ms(), e.outro_len_ms()), (0, 0));
        e.intro = true;
        assert_eq!(e.intro_len_ms(), 0, "an empty intro is left out");
        e.intro_name = "Rekko".into();
        e.outro = true;
        assert_eq!((e.intro_len_ms(), e.outro_len_ms()), (3000, 4000));
        e.intro_ms = 100;
        e.outro_ms = 60_000;
        assert_eq!((e.intro_len_ms(), e.outro_len_ms()), (1500, 10_000));
        e.end_screen = true;
        assert_eq!(e.outro_len_ms(), 20_000);
        assert_eq!(e.music(), None);
        e.card_music = "C:\\music.mp3".into();
        e.music_volume = 150;
        assert_eq!(e.music(), Some(("C:\\music.mp3", 1.0)));
        e.music_volume = 0;
        assert_eq!(e.music(), None);
        e.music_volume = 40;
        e.intro = false;
        e.outro = false;
        assert_eq!(e.music(), None, "no cards, no music");
    }

    #[test]
    fn the_cursor_highlight_can_show_only_the_clicks() {
        let mut e = Effects { cursor_highlight: true, ..Default::default() };
        assert!(e.cursor_circle() && e.click_ripples(), "both by default");
        e.cursor_style = "clicks".into();
        assert!(!e.cursor_circle() && e.click_ripples());
        e.cursor_style = "circle".into();
        assert!(e.cursor_circle() && !e.click_ripples());
        e.cursor_highlight = false;
        assert!(!e.cursor_circle() && !e.click_ripples());
        assert_eq!(e.cursor_rgb(), crate::compose::HALO);
        e.cursor_color = "#ff0080".into();
        assert_eq!(e.cursor_rgb(), (255, 0, 128));
        e.cursor_color = "nope".into();
        assert_eq!(e.cursor_rgb(), crate::compose::HALO);
    }
}
