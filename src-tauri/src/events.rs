//! What happened during a recording, for editing it afterwards: clicks,
//! typing, shortcuts, mouse path, chapter and "redo" marks, layout changes
//! and where the camera bubble was. Times are in ms on the recording's
//! timeline (pauses left out), places are shares (0 to 1) of the video.
//! Platform independent.

use serde::{Deserialize, Serialize};

use crate::compose::Layout;
use crate::screen_watch::Change;
use crate::zoom::Focus;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Click {
    pub t: u64,
    pub x: f32,
    pub y: f32,
    pub right: bool,
}

/// Camera bubble in the video from `t` on: top-left and diameter in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BubbleAt {
    pub t: u64,
    pub x: usize,
    pub y: usize,
    pub d: usize,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct EventLog {
    pub clicks: Vec<Click>,
    /// Typing, where it happened (the text cursor, or the mouse).
    pub typing: Vec<Focus>,
    pub shortcuts: Vec<(u64, String)>,
    /// Mouse position, about ten times a second.
    pub moves: Vec<Focus>,
    pub chapters: Vec<u64>,
    pub redos: Vec<u64>,
    /// Layout from `t` on (the first entry is the start).
    pub layouts: Vec<(u64, Layout)>,
    /// None: no bubble from `t` on.
    pub bubble: Vec<(u64, Option<BubbleAt>)>,
    /// The camera showed the person alone (silhouette), in a portrait frame.
    pub silhouette: bool,
    /// The screen was watched while recording (0.25 on): `screen` holds
    /// what changed, and an empty list means nothing did.
    pub screen_watched: bool,
    /// Where and how much the screen changed (see `screen_watch`).
    pub screen: Vec<Change>,
    /// Mouse wheel turns.
    pub wheel: Vec<u64>,
    /// Enter presses.
    pub enters: Vec<u64>,
    /// The mouse pointer for the smooth cursor: recorded without it in the
    /// picture, drawn back by the editing. Empty when it was in the picture.
    pub pointer: Vec<PointerAt>,
    /// The pointer's pictures (arrow, hand, text beam…), by index, in
    /// screen pixels.
    pub pointer_shapes: Vec<PointerShape>,
    /// Video pixels per screen pixel (to draw the pointer as big as it was).
    pub pointer_scale: f32,
}

/// Where the pointer was at `t`, and which shape it had (index in
/// `EventLog::pointer_shapes`, or `u16::MAX` when it was hidden).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointerAt {
    pub t: u64,
    pub x: f32,
    pub y: f32,
    pub shape: u16,
}

/// One pointer picture: premultiplied-free RGBA, its size in video pixels
/// and the point that clicks (hotspot).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PointerShape {
    pub w: u32,
    pub h: u32,
    pub hot_x: u32,
    pub hot_y: u32,
    #[serde(with = "hex")]
    pub rgba: Vec<u8>,
}

/// Bytes as a hex string (half the size of a JSON number list).
mod hex {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        const D: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::with_capacity(v.len() * 2);
        for b in v {
            out.push(D[(b >> 4) as usize] as char);
            out.push(D[(b & 15) as usize] as char);
        }
        s.serialize_str(&out)
    }

    pub fn deserialize<'de, De: Deserializer<'de>>(d: De) -> Result<Vec<u8>, De::Error> {
        let text = String::deserialize(d)?;
        let val = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        text.as_bytes()
            .chunks(2)
            .map(|p| match (p.first().and_then(|&c| val(c)), p.get(1).and_then(|&c| val(c))) {
                (Some(a), Some(b)) => Ok(a << 4 | b),
                _ => Err(serde::de::Error::custom("bad hex")),
            })
            .collect()
    }
}

/// Mouse samples closer together than this are skipped.
const MOVE_EVERY_MS: u64 = 100;
/// Pointer samples for the smooth cursor: about 120 a second.
const POINTER_EVERY_MS: u64 = 8;

impl EventLog {
    pub fn click(&mut self, t: u64, x: f32, y: f32, right: bool) {
        self.clicks.push(Click { t, x, y, right });
    }

    /// Typing at `t`; bursts of key presses count once every 250 ms.
    pub fn typing(&mut self, t: u64, x: f32, y: f32) {
        if self.typing.last().is_some_and(|f| t < f.t + 250) {
            return;
        }
        self.typing.push(Focus { t, x, y });
    }

    pub fn shortcut(&mut self, t: u64, label: String) {
        self.shortcuts.push((t, label));
    }

    pub fn mouse(&mut self, t: u64, x: f32, y: f32) {
        if let Some(last) = self.moves.last() {
            if t < last.t + MOVE_EVERY_MS || ((last.x - x).abs() < 0.002 && (last.y - y).abs() < 0.002) {
                return;
            }
        }
        self.moves.push(Focus { t, x, y });
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn wheel(&mut self, t: u64) {
        if self.wheel.last().is_none_or(|&w| t >= w + 50) {
            self.wheel.push(t);
        }
    }

    pub fn enter(&mut self, t: u64) {
        self.enters.push(t);
    }

    /// The pointer at `t` for the smooth cursor.
    pub fn pointer(&mut self, t: u64, x: f32, y: f32, shape: u16) {
        if let Some(last) = self.pointer.last() {
            let same = (last.x - x).abs() < 0.0002 && (last.y - y).abs() < 0.0002 && last.shape == shape;
            if t < last.t + POINTER_EVERY_MS || same {
                return;
            }
        }
        self.pointer.push(PointerAt { t, x, y, shape });
    }

    /// Where the pointer was at `t` (between samples, as it moved) and its
    /// shape. None before the first sample or while hidden.
    pub fn pointer_at(&self, t: f64) -> Option<(f32, f32, &PointerShape)> {
        let i = self.pointer.partition_point(|p| (p.t as f64) <= t);
        let a = self.pointer.get(i.checked_sub(1)?)?;
        let shape = self.pointer_shapes.get(a.shape as usize)?;
        match self.pointer.get(i) {
            Some(b) if b.t > a.t && b.t - a.t <= 60 => {
                let k = ((t - a.t as f64) / (b.t - a.t) as f64) as f32;
                Some((a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k, shape))
            }
            _ => Some((a.x, a.y, shape)),
        }
    }

    /// Changes on the screen while it fills the video (for the zoom).
    pub fn screen_changes(&self) -> Vec<Change> {
        self.screen.iter().copied().filter(|c| self.layout_at(c.t) == Layout::Screen).collect()
    }

    /// The screen changes, or None when the screen wasn't watched.
    pub fn watched_screen(&self) -> Option<&[Change]> {
        self.screen_watched.then_some(self.screen.as_slice())
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn layout(&mut self, t: u64, layout: Layout) {
        if self.layouts.last().map(|l| l.1) != Some(layout) {
            self.layouts.push((t, layout));
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn bubble_at(&mut self, t: u64, at: Option<BubbleAt>) {
        let at = at.map(|b| BubbleAt { t, ..b });
        if self.bubble.last().map(|b| b.1.map(|p| (p.x, p.y, p.d))) != Some(at.map(|p| (p.x, p.y, p.d))) {
            self.bubble.push((t, at));
        }
    }

    /// When the user did something (a silence is not cut right next to it).
    pub fn activity(&self) -> Vec<u64> {
        let mut a: Vec<u64> = self
            .clicks
            .iter()
            .map(|c| c.t)
            .chain(self.typing.iter().map(|f| f.t))
            .chain(self.shortcuts.iter().map(|s| s.0))
            .chain(self.wheel.iter().copied())
            // A pause while the mouse moves shows something happening too.
            .chain(self.moves.iter().map(|m| m.t))
            .collect();
        a.sort_unstable();
        a
    }

    /// The layout at `t`.
    pub fn layout_at(&self, t: u64) -> Layout {
        self.layouts.iter().rev().find(|l| l.0 <= t).map(|l| l.1).unwrap_or_default()
    }

    /// True if the screen fills the video during the whole of `from..to`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn screen_only(&self, from: u64, to: u64) -> bool {
        self.layout_at(from) == Layout::Screen && !self.layouts.iter().any(|l| l.0 > from && l.0 < to && l.1 != Layout::Screen)
    }

    pub fn bubble_at_time(&self, t: u64) -> Option<BubbleAt> {
        self.bubble.iter().rev().find(|b| b.0 <= t).and_then(|b| b.1)
    }

    /// Where the mouse was at `t`, between the samples around it. None
    /// before the first one.
    pub fn mouse_at(&self, t: u64) -> Option<(f32, f32)> {
        let i = self.moves.partition_point(|m| m.t <= t);
        let a = self.moves.get(i.checked_sub(1)?)?;
        // Clicks are exact: right after one, the mouse is where it clicked.
        if let Some(c) = self.clicks.iter().rev().find(|c| c.t <= t && c.t >= a.t) {
            return Some((c.x, c.y));
        }
        match self.moves.get(i) {
            // Samples are about 100 ms apart while it moves; a longer gap
            // means it stood still until the next one.
            Some(b) if b.t > a.t && b.t - a.t <= 250 => {
                let k = (t - a.t) as f32 / (b.t - a.t) as f32;
                Some((a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k))
            }
            _ => Some((a.x, a.y)),
        }
    }

    /// Clicks from `from` up to `t` (for the ripples still showing at `t`).
    pub fn clicks_since(&self, from: u64, t: u64) -> impl Iterator<Item = &Click> {
        self.clicks.iter().filter(move |c| c.t >= from && c.t <= t)
    }

    /// Clicks and typing for the zoom, while the screen fills the video.
    pub fn zoom_actions(&self) -> (Vec<Focus>, Vec<Focus>) {
        let screen = |f: &Focus| self.layout_at(f.t) == Layout::Screen;
        let clicks = self.clicks.iter().map(|c| Focus { t: c.t, x: c.x, y: c.y }).filter(screen).collect();
        let typing = self.typing.iter().copied().filter(screen).collect();
        (clicks, typing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_shapes_round_trip_and_glide() {
        let mut log = EventLog::default();
        log.pointer_shapes.push(PointerShape { w: 2, h: 1, hot_x: 0, hot_y: 0, rgba: vec![0, 255, 16, 171, 1, 2, 3, 4] });
        log.pointer(0, 0.1, 0.1, 0);
        log.pointer(4, 0.2, 0.2, 0); // too soon
        log.pointer(10, 0.3, 0.1, 0);
        assert_eq!(log.pointer.len(), 2);
        let (x, _, s) = log.pointer_at(5.0).unwrap();
        assert!((x - 0.2).abs() < 1e-4 && s.w == 2);
        assert!(log.pointer_at(-1.0).is_none());
        let json = serde_json::to_string(&log).unwrap();
        assert!(json.contains("00ff10ab01020304"), "{json}");
        let back: EventLog = serde_json::from_str(&json).unwrap();
        assert_eq!(back.pointer_shapes, log.pointer_shapes);
        // Older logs read fine.
        let old: EventLog = serde_json::from_str("{\"clicks\":[]}").unwrap();
        assert!(!old.screen_watched && old.watched_screen().is_none());
    }

    #[test]
    fn the_mouse_glides_between_samples() {
        let mut log = EventLog::default();
        assert_eq!(log.mouse_at(10), None);
        log.mouse(1000, 0.2, 0.5);
        log.mouse(1100, 0.4, 0.5);
        log.mouse(5000, 0.9, 0.9);
        assert_eq!(log.mouse_at(900), None);
        let (x, _) = log.mouse_at(1050).unwrap();
        assert!((x - 0.3).abs() < 1e-4);
        // Still between 1100 and 5000.
        assert_eq!(log.mouse_at(3000), Some((0.4, 0.5)));
        assert_eq!(log.mouse_at(9000), Some((0.9, 0.9)));
        log.click(1060, 0.33, 0.6, false);
        assert_eq!(log.mouse_at(1080), Some((0.33, 0.6)));
        assert_eq!(log.clicks_since(1000, 1080).count(), 1);
        assert_eq!(log.clicks_since(1070, 1080).count(), 0);
    }

    #[test]
    fn samples_are_thinned() {
        let mut log = EventLog::default();
        for t in (0..1000).step_by(10) {
            log.mouse(t, t as f32 / 1000.0, 0.5);
            log.typing(t, 0.1, 0.1);
        }
        assert_eq!(log.moves.len(), 10);
        assert_eq!(log.typing.len(), 4);
        // A still mouse isn't logged again.
        log.mouse(2000, 0.99, 0.5);
        log.mouse(2200, 0.9905, 0.5);
        assert_eq!(log.moves.len(), 11);
    }

    #[test]
    fn layout_timeline() {
        let mut log = EventLog::default();
        log.layout(0, Layout::Screen);
        log.layout(500, Layout::Screen);
        log.layout(1000, Layout::Camera);
        log.layout(3000, Layout::Screen);
        assert_eq!(log.layouts.len(), 3);
        assert_eq!(log.layout_at(999), Layout::Screen);
        assert_eq!(log.layout_at(1000), Layout::Camera);
        assert_eq!(log.layout_at(5000), Layout::Screen);
        assert!(log.screen_only(0, 999));
        assert!(!log.screen_only(0, 1500));
        assert!(log.screen_only(3000, 9000));
        log.click(100, 0.2, 0.2, false);
        log.click(2000, 0.5, 0.5, false);
        log.typing(4000, 0.7, 0.7);
        let (clicks, typing) = log.zoom_actions();
        assert_eq!(clicks.iter().map(|f| f.t).collect::<Vec<_>>(), vec![100]);
        assert_eq!(typing.iter().map(|f| f.t).collect::<Vec<_>>(), vec![4000]);
        log.shortcut(50, "Ctrl + C".into());
        assert_eq!(log.activity(), vec![50, 100, 2000, 4000]);
        log.mouse(3000, 0.1, 0.1);
        assert_eq!(log.activity(), vec![50, 100, 2000, 3000, 4000]);
    }

    #[test]
    fn bubble_changes_only() {
        let mut log = EventLog::default();
        let b = BubbleAt { t: 0, x: 10, y: 10, d: 100 };
        log.bubble_at(0, Some(b));
        log.bubble_at(40, Some(b));
        log.bubble_at(80, Some(BubbleAt { x: 20, ..b }));
        log.bubble_at(120, None);
        assert_eq!(log.bubble.len(), 3);
        assert_eq!(log.bubble_at_time(50).unwrap().x, 10);
        assert_eq!(log.bubble_at_time(100).unwrap().x, 20);
        assert_eq!(log.bubble_at_time(130), None);
        assert_eq!(EventLog::default().bubble_at_time(5), None);
    }
}
