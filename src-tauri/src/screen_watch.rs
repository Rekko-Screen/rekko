//! What changes on the screen while recording, for the smart zoom and for
//! cutting dead time afterwards.
//!
//! About ten times a second the luma of the recorded picture is shrunk to
//! about 540 lines and compared with the previous look. The pixels that
//! changed are counted on a grid of cells (about 24 screen pixels each,
//! roughly one line of code), and the changed cells are grouped into
//! regions. Each region is kept with its box, how much of the screen it
//! covers, and its kind:
//! - a change in place (text typed, output printed, a menu or a dialog);
//! - a scroll (the picture moved up or down as a whole);
//! - a new scene (most of the screen changed at once: another window, tab
//!   or page).
//!
//! Around the mouse pointer nothing counts (the pointer itself is in the
//! picture). Nothing of what is on the screen is kept, only where and how
//! much it changed. Platform independent.

use serde::{Deserialize, Serialize};

/// What kind of change a region is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// Something changed in place.
    #[default]
    #[serde(rename = "c")]
    Change,
    /// The picture moved up or down as a whole.
    #[serde(rename = "s")]
    Scroll,
    /// Most of the screen changed at once.
    #[serde(rename = "n")]
    Scene,
}

/// One changed region at one moment. `t` in ms on the recording's timeline,
/// the box as shares (0 to 1) of the video, `area` the share of the grid's
/// cells that changed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub t: u64,
    #[serde(rename = "x")]
    pub x0: f32,
    #[serde(rename = "y")]
    pub y0: f32,
    #[serde(rename = "r")]
    pub x1: f32,
    #[serde(rename = "b")]
    pub y1: f32,
    #[serde(rename = "a")]
    pub area: f32,
    #[serde(rename = "k", default)]
    pub kind: Kind,
}

impl Change {
    pub fn width(&self) -> f32 {
        (self.x1 - self.x0).max(0.0)
    }
    pub fn height(&self) -> f32 {
        (self.y1 - self.y0).max(0.0)
    }
    /// Distance from `(x, y)` to the box (0 inside it).
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let dx = (self.x0 - x).max(x - self.x1).max(0.0);
        let dy = (self.y0 - y).max(y - self.y1).max(0.0);
        (dx * dx + dy * dy).sqrt()
    }
    /// A blinking text cursor, a clock or a spinner: too small to count as
    /// something happening.
    pub fn is_tiny(&self) -> bool {
        self.area < TINY_AREA
    }
}

/// Changes smaller than this share of the cells are a blink or a tick.
pub const TINY_AREA: f32 = 0.0008;
/// Least time between two looks at the screen.
pub const LOOK_EVERY_MS: u64 = 100;
/// The shrunk picture is about this many lines high.
const LINES: usize = 540;
/// Cell size in shrunk pixels.
const CELL: usize = 12;
/// A pixel changed when its luma moved by more than this.
const DIFF: i32 = 18;
/// A cell changed when at least this many of its pixels did.
const CELL_PIXELS: u32 = 3;
/// Most regions kept for one look (the biggest).
const MAX_REGIONS: usize = 4;
/// This share of the cells changed at once is a new scene.
const SCENE_AREA: f32 = 0.6;
/// Nothing counts this close to the mouse pointer (share of the height).
const POINTER_ROOM: f32 = 0.035;

/// Watches the screen. Feed it the luma of each recorded picture with
/// `look`; it looks at most every `LOOK_EVERY_MS`.
pub struct ScreenWatch {
    /// Shrink factor and the shrunk size.
    factor: usize,
    sw: usize,
    sh: usize,
    prev: Vec<u8>,
    cur: Vec<u8>,
    last_t: Option<u64>,
    size: (usize, usize),
    pub changes: Vec<Change>,
}

impl Default for ScreenWatch {
    fn default() -> Self {
        ScreenWatch { factor: 1, sw: 0, sh: 0, prev: Vec::new(), cur: Vec::new(), last_t: None, size: (0, 0), changes: Vec::new() }
    }
}

impl ScreenWatch {
    /// True if a picture at `t` would be looked at (so the caller can skip
    /// reading it otherwise).
    pub fn wants(&self, t: u64) -> bool {
        self.last_t.is_none_or(|l| t >= l + LOOK_EVERY_MS || t < l)
    }

    /// Looks at the luma plane `y` (`w × h`, rows `stride` bytes apart) at
    /// `t` ms. `pointer`: the mouse, as shares of the picture.
    pub fn look(&mut self, t: u64, y: &[u8], stride: usize, w: usize, h: usize, pointer: Option<(f32, f32)>) {
        if w < 16 || h < 16 || stride < w || y.len() < stride * (h - 1) + w || !self.wants(t) {
            return;
        }
        self.last_t = Some(t);
        if self.size != (w, h) {
            // A new size: start again (nothing to compare with).
            self.size = (w, h);
            self.factor = (h / LINES).max(1);
            self.sw = w / self.factor;
            self.sh = h / self.factor;
            self.prev.clear();
        }
        let (f, sw, sh) = (self.factor, self.sw, self.sh);
        self.cur.resize(sw * sh, 0);
        // Two pixels of each f × f block (on its diagonal): cheap, and a
        // thin line still moves the value.
        let off = f / 2;
        for oy in 0..sh {
            let r0 = &y[(oy * f) * stride..];
            let r1 = &y[(oy * f + off) * stride..];
            let row = &mut self.cur[oy * sw..(oy + 1) * sw];
            for (ox, v) in row.iter_mut().enumerate() {
                let x = ox * f;
                *v = ((r0[x] as u16 + r1[x + off] as u16) / 2) as u8;
            }
        }
        if self.prev.len() == self.cur.len() {
            self.compare(t, pointer);
        }
        std::mem::swap(&mut self.prev, &mut self.cur);
    }

    fn compare(&mut self, t: u64, pointer: Option<(f32, f32)>) {
        let (sw, sh) = (self.sw, self.sh);
        let (gw, gh) = (sw.div_ceil(CELL), sh.div_ceil(CELL));
        let mut counts = vec![0u32; gw * gh];
        let mut any = false;
        for yy in 0..sh {
            let a = &self.prev[yy * sw..(yy + 1) * sw];
            let b = &self.cur[yy * sw..(yy + 1) * sw];
            let gy = yy / CELL;
            for (xx, (&p, &c)) in a.iter().zip(b).enumerate() {
                if (p as i32 - c as i32).abs() > DIFF {
                    counts[gy * gw + xx / CELL] += 1;
                    any = true;
                }
            }
        }
        if !any {
            return;
        }
        let mut on: Vec<bool> = counts.iter().map(|&c| c >= CELL_PIXELS).collect();
        // The pointer moves with the mouse: not a change on the screen.
        if let Some((px, py)) = pointer.filter(|p| p.0.is_finite() && p.1.is_finite()) {
            let room = POINTER_ROOM * sh as f32;
            let (cx, cy) = (px * sw as f32, py * sh as f32);
            let gx0 = (((cx - room) / CELL as f32).floor().max(0.0)) as usize;
            let gx1 = (((cx + room * 1.6) / CELL as f32).ceil().max(0.0) as usize).min(gw);
            let gy0 = (((cy - room) / CELL as f32).floor().max(0.0)) as usize;
            let gy1 = (((cy + room * 2.0) / CELL as f32).ceil().max(0.0) as usize).min(gh);
            for gy in gy0..gy1 {
                for gx in gx0..gx1 {
                    on[gy * gw + gx] = false;
                }
            }
        }
        let total = (gw * gh) as f32;
        let changed = on.iter().filter(|&&c| c).count();
        if changed == 0 {
            return;
        }
        let share = changed as f32 / total;
        let to_change = |x0: usize, y0: usize, x1: usize, y1: usize, cells: usize, kind: Kind| Change {
            t,
            x0: (x0 * CELL) as f32 / sw as f32,
            y0: (y0 * CELL) as f32 / sh as f32,
            x1: ((x1 * CELL) as f32 / sw as f32).min(1.0),
            y1: ((y1 * CELL) as f32 / sh as f32).min(1.0),
            area: cells as f32 / total,
            kind,
        };
        if share >= SCENE_AREA {
            let kind = if self.scrolled(0, sh) { Kind::Scroll } else { Kind::Scene };
            self.changes.push(to_change(0, 0, gw, gh, changed, kind));
            return;
        }
        let mut regions = regions(&on, gw, gh);
        regions.sort_by(|a, b| b.4.cmp(&a.4));
        regions.truncate(MAX_REGIONS);
        for (x0, y0, x1, y1, cells) in regions {
            // A tall region that moved as a whole is a scroll.
            let tall = (y1 - y0) * CELL >= sh / 4 && (x1 - x0) * CELL >= sw / 5;
            let kind = if tall && self.scrolled_in(x0 * CELL, (x1 * CELL).min(sw), y0 * CELL, (y1 * CELL).min(sh)) {
                Kind::Scroll
            } else {
                Kind::Change
            };
            self.changes.push(to_change(x0, y0, x1, y1, cells, kind));
        }
    }

    fn scrolled(&self, y0: usize, y1: usize) -> bool {
        self.scrolled_in(0, self.sw, y0, y1)
    }

    /// True if rows `y0..y1` (columns `x0..x1`) of the new look are the old
    /// ones moved up or down.
    fn scrolled_in(&self, x0: usize, x1: usize, y0: usize, y1: usize) -> bool {
        let sw = self.sw;
        let h = y1.saturating_sub(y0);
        if h < 24 || x1 <= x0 {
            return false;
        }
        let max_shift = (h / 2).min(self.sh / 3) as i64;
        let step_x = ((x1 - x0) / 160).max(1);
        let diff_at = |dy: i64| -> (u64, u64) {
            let (mut sum, mut n) = (0u64, 0u64);
            let mut yy = y0 as i64 + max_shift.max(0);
            let end = y1 as i64 - max_shift.max(0);
            while yy < end {
                let py = yy + dy;
                if py >= 0 && (py as usize) < self.sh {
                    let a = &self.cur[yy as usize * sw..];
                    let b = &self.prev[py as usize * sw..];
                    let mut x = x0;
                    while x < x1 {
                        sum += (a[x] as i32 - b[x] as i32).unsigned_abs() as u64;
                        n += 1;
                        x += step_x;
                    }
                }
                yy += 3;
            }
            (sum, n.max(1))
        };
        let (still_sum, n0) = diff_at(0);
        let still = still_sum as f64 / n0 as f64;
        if still < 2.0 {
            return false;
        }
        let mut best = f64::MAX;
        for dy in (-max_shift..=max_shift).filter(|d| *d != 0) {
            let (s, n) = diff_at(dy);
            best = best.min(s as f64 / n as f64);
        }
        best < still * 0.35 && best < 6.0
    }
}

/// Groups of touching changed cells (a gap of one cell still joins them):
/// (x0, y0, x1, y1, cells) in cells, x1 and y1 exclusive.
fn regions(on: &[bool], gw: usize, gh: usize) -> Vec<(usize, usize, usize, usize, usize)> {
    let mut seen = vec![false; on.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..on.len() {
        if !on[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1, mut cells) = (usize::MAX, usize::MAX, 0, 0, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % gw, i / gw);
            cells += 1;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + 1);
            y1 = y1.max(y + 1);
            for ny in y.saturating_sub(2)..(y + 3).min(gh) {
                for nx in x.saturating_sub(2)..(x + 3).min(gw) {
                    let j = ny * gw + nx;
                    if on[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        out.push((x0, y0, x1, y1, cells));
    }
    out
}

/// Times (ms) when something worth seeing happened on the screen: changes
/// that aren't a blink or a tick.
pub fn busy_times(changes: &[Change]) -> Vec<u64> {
    let mut v: Vec<u64> = changes.iter().filter(|c| !c.is_tiny()).map(|c| c.t).collect();
    v.sort_unstable();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 1920;
    const H: usize = 1080;

    /// A light screen with dark "text" lines.
    fn page(lines: usize, offset: usize) -> Vec<u8> {
        let mut y = vec![230u8; W * H];
        for l in 0..lines {
            let top = 60 + l * 30 + offset;
            for row in top..(top + 14).min(H) {
                for x in 100..(100 + (l * 37) % 900 + 300) {
                    if (x / 9) % 2 == 0 {
                        y[row * W + x] = 30;
                    }
                }
            }
        }
        y
    }

    fn type_at(y: &mut [u8], row: usize, x0: usize, x1: usize) {
        for r in row..row + 14 {
            for x in x0..x1 {
                y[r * W + x] = 20;
            }
        }
    }

    #[test]
    fn a_still_screen_changes_nothing() {
        let mut w = ScreenWatch::default();
        let p = page(20, 0);
        for i in 0..10 {
            w.look(i * 100, &p, W, W, H, None);
        }
        assert!(w.changes.is_empty());
    }

    #[test]
    fn typing_shows_where_the_text_appears() {
        let mut w = ScreenWatch::default();
        let mut p = page(20, 0);
        w.look(0, &p, W, W, H, None);
        // A word typed on line 10, from x = 1200.
        type_at(&mut p, 360, 1200, 1320);
        w.look(100, &p, W, W, H, None);
        assert_eq!(w.changes.len(), 1);
        let c = w.changes[0];
        assert_eq!(c.kind, Kind::Change);
        assert!(c.x0 <= 1200.0 / W as f32 && c.x1 >= 1320.0 / W as f32, "{c:?}");
        assert!(c.y0 <= 360.0 / H as f32 && c.y1 >= 374.0 / H as f32, "{c:?}");
        assert!(c.width() < 0.09 && c.height() < 0.06, "{c:?}");
        assert!(!c.is_tiny());
    }

    #[test]
    fn the_pointer_does_not_count() {
        let mut w = ScreenWatch::default();
        let mut p = page(5, 0);
        w.look(0, &p, W, W, H, Some((0.8, 0.8)));
        // A pointer-sized change right at the mouse.
        type_at(&mut p, 864, 1536, 1550);
        w.look(100, &p, W, W, H, Some((0.8, 0.8)));
        assert!(w.changes.is_empty(), "{:?}", w.changes);
    }

    #[test]
    fn scrolling_and_new_scenes_are_told_apart() {
        let mut w = ScreenWatch::default();
        w.look(0, &page(32, 0), W, W, H, None);
        w.look(100, &page(32, 60), W, W, H, None);
        assert!(w.changes.iter().any(|c| c.kind == Kind::Scroll), "{:?}", w.changes);

        let mut w = ScreenWatch::default();
        w.look(0, &page(32, 0), W, W, H, None);
        let dark = vec![20u8; W * H];
        w.look(100, &dark, W, W, H, None);
        assert_eq!(w.changes.len(), 1);
        assert_eq!(w.changes[0].kind, Kind::Scene);
    }

    #[test]
    fn looks_are_spaced() {
        let mut w = ScreenWatch::default();
        let mut p = page(5, 0);
        w.look(0, &p, W, W, H, None);
        type_at(&mut p, 300, 400, 430);
        w.look(40, &p, W, W, H, None); // too soon: not looked at
        assert!(w.changes.is_empty());
        w.look(120, &p, W, W, H, None);
        assert_eq!(w.changes.len(), 1);
        // A new size starts again without a change.
        w.look(300, &vec![0u8; 1280 * 720], 1280, 1280, 720, None);
        assert_eq!(w.changes.len(), 1);
    }

    #[test]
    fn a_blink_is_tiny() {
        let mut w = ScreenWatch::default();
        let mut p = page(5, 0);
        w.look(0, &p, W, W, H, None);
        // A text cursor: 2 px wide, one line high.
        type_at(&mut p, 500, 700, 702);
        w.look(100, &p, W, W, H, None);
        assert!(w.changes.iter().all(|c| c.is_tiny()), "{:?}", w.changes);
        assert!(busy_times(&w.changes).is_empty());
    }
}
