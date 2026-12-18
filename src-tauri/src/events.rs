//! What happened during a recording, for editing it afterwards: clicks,
//! typing, shortcuts, mouse path, chapter and "redo" marks, layout changes
//! and where the camera bubble was. Times are in ms on the recording's
//! timeline (pauses left out), places are shares (0 to 1) of the video.
//! Platform independent.

use serde::{Deserialize, Serialize};

use crate::compose::Layout;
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
}

/// Mouse samples closer together than this are skipped.
const MOVE_EVERY_MS: u64 = 100;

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

    pub fn layout(&mut self, t: u64, layout: Layout) {
        if self.layouts.last().map(|l| l.1) != Some(layout) {
            self.layouts.push((t, layout));
        }
    }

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
