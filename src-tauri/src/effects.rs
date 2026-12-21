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
    /// "Redo last sentence" marks (made while recording, before 0.21) cut
    /// the sentence afterwards.
    pub redo: bool,
    pub auto_zoom: bool,
    pub zoom_level: f32,
    pub remove_silences: bool,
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
        parse_hex(&self.cursor_color).unwrap_or(crate::compose::HALO)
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

    /// Shortcuts drawn into the frames while recording (not when a zoom
    /// would enlarge them).
    pub fn keys_live(&self) -> bool {
        self.keystrokes && !self.auto_zoom
    }

    /// Anything live drawn on the frames, so a still screen must still be
    /// redrawn at the frame rate.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn draws_live(&self) -> bool {
        self.cursor_highlight || self.keys_live() || self.drawing
    }

    /// The video is edited after the recording (re-encoded).
    pub fn needs_edit(&self, log: &EventLog) -> bool {
        self.auto_zoom
            || self.remove_silences
            || (self.redo && !log.redos.is_empty())
            || self.dead_time.is_on()
            || (self.smooth_cursor && !log.pointer.is_empty())
    }
}

/// A colour like "#ffd60a" or "#fd0".
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim().trim_start_matches('#');
    if !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |a: &str| u8::from_str_radix(a, 16).ok();
    match s.len() {
        6 => Some((v(&s[0..2])?, v(&s[2..4])?, v(&s[4..6])?)),
        3 => {
            let d = |i: usize| v(&s[i..i + 1]).map(|x| x * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_left_to_the_zoom() {
        let mut e = Effects {
            keystrokes: true,
            ..Default::default()
        };
        assert!(e.keys_live());
        assert!(!e.needs_edit(&EventLog::default()));
        e.auto_zoom = true;
        assert!(!e.keys_live() && e.needs_edit(&EventLog::default()));
    }

    #[test]
    fn what_needs_an_edit_afterwards() {
        let mut log = EventLog::default();
        let mut e = Effects {
            cursor_highlight: true,
            drawing: true,
            ..Default::default()
        };
        assert!(!e.needs_edit(&log) && e.draws_live());
        e.redo = true;
        assert!(!e.needs_edit(&log));
        log.redos.push(5_000);
        assert!(e.needs_edit(&log));
    }

    #[test]
    fn settings_are_checked() {
        let e: Effects = serde_json::from_str(r#"{"zoomLevel": 9, "subtitleLanguage": "xx", "autoZoom": true}"#).unwrap();
        assert_eq!(e.zoom(), ZOOM_MAX);
        assert!(e.auto_zoom);
        let e: Effects = serde_json::from_str(r#"{"zoomLevel": 1}"#).unwrap();
        assert_eq!(e.zoom(), ZOOM_MIN);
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
