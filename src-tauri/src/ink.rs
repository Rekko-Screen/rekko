//! Drawing on the screen while recording: what was drawn (pen lines,
//! ellipses, arrows) and how it turns into pixels.
//!
//! Strokes are kept in screen pixels and shared by the on-screen drawing
//! window (which the user sees, but which is left out of the capture) and the
//! recorder (which draws the same strokes into the video). So the drawing
//! shows the same in every kind of recording, a single window included.
//! Platform independent.

use parking_lot::Mutex;
use serde::Serialize;

/// What a drag draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Pen,
    Ellipse,
    Arrow,
}

impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Pen => "Pen",
            Tool::Ellipse => "Circle",
            Tool::Arrow => "Arrow",
        }
    }
}

/// Ink colour (red, easy to see on most screens).
pub const COLOR: (u8, u8, u8) = (255, 59, 48);

/// Line width in screen pixels for a screen `height` pixels tall.
pub fn line_width(height: u32) -> f32 {
    (height as f32 / 1080.0 * 6.0).clamp(3.0, 14.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub tool: Tool,
    /// Screen pixels. Pen: the path; ellipse and arrow: start and end.
    pub points: Vec<(f32, f32)>,
    pub width: f32,
}

impl Stroke {
    /// The straight pieces that make up the stroke.
    pub fn segments(&self) -> Vec<((f32, f32), (f32, f32))> {
        let pts = &self.points;
        match self.tool {
            Tool::Pen => {
                if pts.len() == 1 {
                    return vec![(pts[0], pts[0])];
                }
                pts.windows(2).map(|p| (p[0], p[1])).collect()
            }
            Tool::Ellipse => {
                let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { return Vec::new() };
                let (cx, cy) = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let (rx, ry) = ((b.0 - a.0).abs() / 2.0, (b.1 - a.1).abs() / 2.0);
                if rx < 1.0 && ry < 1.0 {
                    return vec![(a, a)];
                }
                // Enough sides that it looks round at any size.
                let n = ((rx.max(ry) * 0.5) as usize).clamp(24, 160);
                let p = |i: usize| {
                    let t = i as f32 / n as f32 * std::f32::consts::TAU;
                    (cx + rx * t.cos(), cy + ry * t.sin())
                };
                (0..n).map(|i| (p(i), p(i + 1))).collect()
            }
            Tool::Arrow => {
                let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else { return Vec::new() };
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let len = (dx * dx + dy * dy).sqrt();
                if len < 1.0 {
                    return vec![(a, a)];
                }
                let head = (self.width * 4.5).min(len * 0.5);
                let (ux, uy) = (dx / len, dy / len);
                let wing = |s: f32| {
                    // 28 degrees either side of the shaft.
                    let (c, n) = (0.883, 0.469 * s);
                    let (wx, wy) = (ux * c - uy * n, uy * c + ux * n);
                    (b.0 - wx * head, b.1 - wy * head)
                };
                vec![(a, b), (b, wing(1.0)), (b, wing(-1.0))]
            }
        }
    }

    /// The box the stroke covers (with its width), or None when empty.
    pub fn bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let segs = self.segments();
        let r = self.width / 2.0 + 2.0;
        segs.iter().map(|&(a, b)| (a.0.min(b.0) - r, a.1.min(b.1) - r, a.0.max(b.0) + r, a.1.max(b.1) + r)).reduce(
            |x, y| (x.0.min(y.0), x.1.min(y.1), x.2.max(y.2), x.3.max(y.3)),
        )
    }
}

/// How much of the pixel centred on `(x, y)` a round-ended line from `a` to
/// `b` of radius `r` covers (0 to 1).
pub fn capsule_cover(x: f32, y: f32, a: (f32, f32), b: (f32, f32), r: f32) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((x - a.0) * dx + (y - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (px, py) = (a.0 + t * dx, a.1 + t * dy);
    let d = ((x - px).powi(2) + (y - py).powi(2)).sqrt();
    (r - d + 0.5).clamp(0.0, 1.0)
}

/// Every pixel a segment touches with its coverage, through `plot(x, y, c)`,
/// after moving it with `map` (screen pixels to target pixels) and scaling
/// its radius by `scale`. Pixels outside `0..w × 0..h` are skipped.
#[allow(clippy::too_many_arguments)]
pub fn rasterize(
    stroke: &Stroke,
    map: impl Fn(f32, f32) -> (f32, f32),
    scale: f32,
    w: usize,
    h: usize,
    mut plot: impl FnMut(usize, usize, f32),
) {
    let r = (stroke.width * scale / 2.0).max(0.75);
    for (a, b) in stroke.segments() {
        let (a, b) = (map(a.0, a.1), map(b.0, b.1));
        let x0 = (a.0.min(b.0) - r - 1.0).floor().max(0.0) as usize;
        let y0 = (a.1.min(b.1) - r - 1.0).floor().max(0.0) as usize;
        let x1 = ((a.0.max(b.0) + r + 1.0).ceil().max(0.0) as usize).min(w);
        let y1 = ((a.1.max(b.1) + r + 1.0).ceil().max(0.0) as usize).min(h);
        for py in y0..y1 {
            for px in x0..x1 {
                let c = capsule_cover(px as f32 + 0.5, py as f32 + 0.5, a, b, r);
                if c > 0.0 {
                    plot(px, py, c);
                }
            }
        }
    }
}

/// A stroke turned into an 8-bit coverage mask with its top-left corner at
/// `x, y` in the target picture.
#[derive(Clone, Debug, PartialEq)]
pub struct InkMask {
    pub x: i64,
    pub y: i64,
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// Coverage masks of `strokes` in a `w × h` picture, after moving them with
/// `map` (screen pixels to picture pixels) and scaling widths by `scale`.
/// Strokes wholly outside the picture give no mask.
pub fn masks(strokes: &[Stroke], map: impl Fn(f32, f32) -> (f32, f32), scale: f32, w: usize, h: usize) -> Vec<InkMask> {
    let mut out = Vec::new();
    for s in strokes {
        let Some((x0, y0, x1, y1)) = s.bounds() else { continue };
        let (a, b) = (map(x0, y0), map(x1, y1));
        let r = (s.width * scale / 2.0).max(0.75) + 2.0;
        let left = (a.0.min(b.0) - r).floor().max(0.0) as usize;
        let top = (a.1.min(b.1) - r).floor().max(0.0) as usize;
        let right = ((a.0.max(b.0) + r).ceil().max(0.0) as usize).min(w);
        let bottom = ((a.1.max(b.1) + r).ceil().max(0.0) as usize).min(h);
        if right <= left || bottom <= top {
            continue;
        }
        let (mw, mh) = (right - left, bottom - top);
        let mut data = vec![0u8; mw * mh];
        rasterize(s, &map, scale, right, bottom, |px, py, c| {
            if px >= left && py >= top {
                let v = &mut data[(py - top) * mw + (px - left)];
                *v = (*v).max((c * 255.0).round() as u8);
            }
        });
        if data.iter().any(|&v| v > 0) {
            out.push(InkMask { x: left as i64, y: top as i64, w: mw, h: mh, data });
        }
    }
    out
}

/// What is drawn on the screen right now.
#[derive(Default)]
pub struct Ink {
    pub strokes: Vec<Stroke>,
    /// Bumped on every change, so drawers know when to redraw.
    pub version: u64,
    /// Drawing mode is on (the drawing window takes the mouse).
    pub active: bool,
    pub tool: Tool,
}

impl Ink {
    fn changed(&mut self) {
        self.version += 1;
    }

    pub fn begin(&mut self, x: f32, y: f32, width: f32) {
        self.strokes.push(Stroke { tool: self.tool, points: vec![(x, y)], width });
        self.changed();
    }

    /// Continues the stroke being drawn. Pen points closer than a pixel to
    /// the last one are skipped.
    pub fn extend(&mut self, x: f32, y: f32) {
        let Some(s) = self.strokes.last_mut() else { return };
        match s.tool {
            Tool::Pen => {
                if let Some(&(lx, ly)) = s.points.last() {
                    if (lx - x).abs() < 1.0 && (ly - y).abs() < 1.0 {
                        return;
                    }
                }
                s.points.push((x, y));
            }
            _ => {
                s.points.truncate(1);
                s.points.push((x, y));
            }
        }
        self.changed();
    }

    pub fn undo(&mut self) {
        if self.strokes.pop().is_some() {
            self.changed();
        }
    }

    /// Picks what the next drag draws (bumps the version so the drawing
    /// window redraws its hint).
    pub fn set_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.tool = tool;
            self.changed();
        }
    }

    /// Drawing mode on or off. Leaving it wipes the drawing.
    pub fn set_active(&mut self, on: bool) {
        if !on {
            self.strokes.clear();
            self.tool = Tool::Pen;
        }
        if self.active != on || !on {
            self.active = on;
            self.changed();
        }
    }

    pub fn clear(&mut self) {
        if !self.strokes.is_empty() {
            self.strokes.clear();
            self.changed();
        }
    }

    /// The whole drawing at once (the drawing window on Linux and macOS
    /// sends it as it stands, so nothing depends on the order of messages).
    pub fn replace(&mut self, strokes: Vec<Stroke>) {
        if self.strokes != strokes {
            self.strokes = strokes;
            self.changed();
        }
    }
}

/// The drawing, shared by the drawing window and the recorder.
pub static INK: Mutex<Ink> = Mutex::new(Ink { strokes: Vec::new(), version: 0, active: false, tool: Tool::Pen });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_drawing_wipes_it_and_tools_redraw() {
        let mut ink = Ink::default();
        ink.set_active(true);
        assert!(ink.active);
        ink.set_tool(Tool::Arrow);
        let v = ink.version;
        ink.set_tool(Tool::Arrow);
        assert_eq!(ink.version, v, "same tool: nothing to redraw");
        ink.set_tool(Tool::Ellipse);
        assert!(ink.version > v);
        ink.begin(1.0, 1.0, 4.0);
        ink.extend(30.0, 30.0);
        assert_eq!(ink.strokes[0].tool, Tool::Ellipse);
        let v = ink.version;
        ink.set_active(false);
        assert!(!ink.active && ink.strokes.is_empty() && ink.tool == Tool::Pen && ink.version > v);
    }

    #[test]
    fn masks_follow_the_mapping() {
        let s = Stroke { tool: Tool::Pen, points: vec![(100.0, 100.0), (140.0, 100.0)], width: 4.0 };
        // Half size, shifted left by 10.
        let m = masks(std::slice::from_ref(&s), |x, y| (x / 2.0 - 10.0, y / 2.0), 0.5, 200, 200);
        assert_eq!(m.len(), 1);
        let k = &m[0];
        let at = |x: i64, y: i64| k.data[((y - k.y) as usize) * k.w + (x - k.x) as usize];
        assert!(at(50, 50) > 200, "middle of the line");
        assert_eq!(at(k.x, k.y), 0, "corner of the box");
        // Outside the picture: nothing.
        assert!(masks(&[s], |x, y| (x + 1000.0, y), 1.0, 200, 200).is_empty());
    }

    fn pen(points: Vec<(f32, f32)>) -> Stroke {
        Stroke { tool: Tool::Pen, points, width: 6.0 }
    }

    #[test]
    fn capsule_coverage() {
        let (a, b) = ((10.0, 10.0), (50.0, 10.0));
        assert_eq!(capsule_cover(30.0, 10.0, a, b, 3.0), 1.0);
        assert_eq!(capsule_cover(30.0, 20.0, a, b, 3.0), 0.0);
        // Half a pixel over the edge: half covered.
        assert!((capsule_cover(30.0, 13.0, a, b, 3.0) - 0.5).abs() < 1e-5);
        // Round ends.
        assert_eq!(capsule_cover(8.0, 10.0, a, b, 3.0), 1.0);
        assert_eq!(capsule_cover(5.0, 15.0, a, b, 3.0), 0.0);
        // A dot.
        assert_eq!(capsule_cover(10.0, 10.0, a, a, 3.0), 1.0);
    }

    #[test]
    fn segments_per_tool() {
        assert_eq!(pen(vec![(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)]).segments().len(), 2);
        assert_eq!(pen(vec![(3.0, 3.0)]).segments(), vec![((3.0, 3.0), (3.0, 3.0))]);

        let e = Stroke { tool: Tool::Ellipse, points: vec![(0.0, 0.0), (200.0, 100.0)], width: 6.0 };
        let segs = e.segments();
        assert!(segs.len() >= 24);
        // Every point lies on the ellipse centred at (100, 50), radii 100 × 50.
        for (a, _) in &segs {
            let v = ((a.0 - 100.0) / 100.0).powi(2) + ((a.1 - 50.0) / 50.0).powi(2);
            assert!((v - 1.0).abs() < 1e-3, "{a:?}");
        }
        // Closed.
        assert!((segs.last().unwrap().1 .0 - segs[0].0 .0).abs() < 1e-3);

        let arrow = Stroke { tool: Tool::Arrow, points: vec![(0.0, 0.0), (100.0, 0.0)], width: 6.0 };
        let segs = arrow.segments();
        assert_eq!(segs.len(), 3);
        // The head points back from the tip, one wing each side.
        let (w1, w2) = (segs[1].1, segs[2].1);
        assert!(w1.0 < 100.0 && w2.0 < 100.0);
        assert!(w1.1 * w2.1 < 0.0);
        assert!((w1.1.abs() - w2.1.abs()).abs() < 1e-4);
    }

    #[test]
    fn rasterize_maps_and_clips() {
        let s = Stroke { tool: Tool::Pen, points: vec![(100.0, 100.0), (300.0, 100.0)], width: 4.0 };
        let mut hits = Vec::new();
        // Half size, moved 50 left: the line lands at y=50, x 0..100.
        rasterize(&s, |x, y| (x / 2.0 - 50.0, y / 2.0), 0.5, 120, 80, |x, y, c| hits.push((x, y, c)));
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|&(x, y, _)| x < 120 && y < 80));
        assert!(hits.iter().any(|&(x, y, c)| x == 50 && y == 49 && c == 1.0));
        assert!(hits.iter().all(|&(_, y, _)| (46..=53).contains(&y)));
        let xs: Vec<usize> = hits.iter().map(|h| h.0).collect();
        assert_eq!(*xs.iter().min().unwrap(), 0);
        assert!(*xs.iter().max().unwrap() <= 102);
    }

    #[test]
    fn ink_editing() {
        let mut ink = Ink::default();
        ink.begin(0.0, 0.0, 6.0);
        ink.extend(0.3, 0.2); // too close: skipped
        ink.extend(10.0, 0.0);
        assert_eq!(ink.strokes[0].points.len(), 2);
        ink.tool = Tool::Arrow;
        ink.begin(5.0, 5.0, 6.0);
        ink.extend(10.0, 5.0);
        ink.extend(20.0, 5.0);
        assert_eq!(ink.strokes[1].points, vec![(5.0, 5.0), (20.0, 5.0)]);
        let v = ink.version;
        ink.undo();
        assert_eq!(ink.strokes.len(), 1);
        assert!(ink.version > v);
        ink.clear();
        assert!(ink.strokes.is_empty());
        let v = ink.version;
        ink.clear();
        assert_eq!(ink.version, v);
    }

    #[test]
    fn bounds_include_width() {
        let s = pen(vec![(10.0, 10.0), (20.0, 30.0)]);
        let b = s.bounds().unwrap();
        assert!(b.0 <= 5.0 && b.1 <= 5.0 && b.2 >= 25.0 && b.3 >= 35.0);
        assert!(line_width(1080) == 6.0 && line_width(400) == 3.0 && line_width(4320) == 14.0);
    }
}
