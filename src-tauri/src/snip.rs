//! Area selection, platform independent parts: the selected rectangle, the
//! dimmed picture the overlay shows, cropping a captured BGRA image.
//!
//! `screenshot.rs` does the capturing and `snip_overlay.rs` runs the
//! selection overlay on screen.

use serde::Deserialize;

/// A selection in physical pixels of the captured image.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

/// Bounds of `rect` clipped to a `w × h` image as `(x, y, width, height)`,
/// or `None` when nothing of it is left.
pub fn clamp(rect: Rect, w: u32, h: u32) -> Option<(u32, u32, u32, u32)> {
    let (w, h) = (i64::from(w), i64::from(h));
    let x0 = rect.x.clamp(0, w);
    let y0 = rect.y.clamp(0, h);
    let x1 = rect.x.saturating_add(rect.width).clamp(0, w);
    let y1 = rect.y.saturating_add(rect.height).clamp(0, h);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    // All values are within 0..=u32::MAX here.
    Some((x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
}

/// Copies the `(x, y, cw, ch)` part out of a tightly packed `w × h` BGRA image.
/// The area must lie inside the image (see [`clamp`]).
pub fn crop_bgra(src: &[u8], w: u32, (x, y, cw, ch): (u32, u32, u32, u32)) -> Vec<u8> {
    let (w, x, y, cw, ch) = (w as usize, x as usize, y as usize, cw as usize, ch as usize);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for row in y..y + ch {
        let start = (row * w + x) * 4;
        out.extend_from_slice(&src[start..start + cw * 4]);
    }
    out
}

/// Smallest selection worth keeping, in pixels per side (a click is not a drag).
pub const MIN_SIZE: i64 = 4;

/// How bright the screen stays outside the selection (0 = black, 256 = unchanged).
pub const DIM: u32 = 100;

impl Rect {
    pub fn right(&self) -> i64 {
        self.x + self.width
    }
    pub fn bottom(&self) -> i64 {
        self.y + self.height
    }
    pub fn is_empty(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }
    /// Big enough to keep.
    pub fn is_usable(&self) -> bool {
        self.width >= MIN_SIZE && self.height >= MIN_SIZE
    }
    /// The smallest rectangle holding both (an empty one adds nothing).
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect { x, y, width: self.right().max(other.right()) - x, height: self.bottom().max(other.bottom()) - y }
    }
    /// Grown by `n` on every side, then clipped to `w × h`.
    pub fn grow(self, n: i64, w: i64, h: i64) -> Rect {
        let x0 = (self.x - n).clamp(0, w);
        let y0 = (self.y - n).clamp(0, h);
        let x1 = (self.right() + n).clamp(0, w);
        let y1 = (self.bottom() + n).clamp(0, h);
        Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
    }
}

/// The normalised rectangle between two drag points, clamped to `w × h`.
pub fn rect_from_points(a: (i64, i64), b: (i64, i64), w: i64, h: i64) -> Rect {
    let x0 = a.0.min(b.0).clamp(0, w);
    let y0 = a.1.min(b.1).clamp(0, h);
    let x1 = a.0.max(b.0).clamp(0, w);
    let y1 = a.1.max(b.1).clamp(0, h);
    Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

/// Scales a point from a `from_w × from_h` space to a `to_w × to_h` one
/// (window pixels to picture pixels and back; usually the same size).
pub fn scale_point(p: (i64, i64), from: (i64, i64), to: (i64, i64)) -> (i64, i64) {
    if from == to || from.0 <= 0 || from.1 <= 0 {
        return p;
    }
    (p.0 * to.0 / from.0, p.1 * to.1 / from.1)
}

/// Scales a rectangle like [`scale_point`], rounding outwards.
pub fn scale_rect(r: Rect, from: (i64, i64), to: (i64, i64)) -> Rect {
    if from == to || from.0 <= 0 || from.1 <= 0 {
        return r;
    }
    let x0 = r.x * to.0 / from.0;
    let y0 = r.y * to.1 / from.1;
    let x1 = (r.right() * to.0 + from.0 - 1) / from.0;
    let y1 = (r.bottom() * to.1 + from.1 - 1) / from.1;
    Rect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 }
}

/// A darker copy of a BGRA picture (alpha left opaque).
pub fn dim_bgra(src: &[u8]) -> Vec<u8> {
    src.chunks_exact(4)
        .flat_map(|p| {
            let f = |c: u8| ((u32::from(c) * DIM) >> 8) as u8;
            [f(p[0]), f(p[1]), f(p[2]), 255]
        })
        .collect()
}

/// Redraws `region` of the overlay picture `out` (`w` pixels wide, BGRA):
/// dimmed everywhere, the selection `sel` at full brightness with an
/// `outline` pixels wide red border just inside it. All rectangles are in
/// picture pixels and must lie inside it.
pub fn compose(out: &mut [u8], dimmed: &[u8], original: &[u8], w: usize, region: Rect, sel: Option<Rect>, outline: i64) {
    if region.is_empty() {
        return;
    }
    const RED: [u8; 4] = [0x3b, 0x3b, 0xff, 255]; // BGRA
    let sel = sel.filter(|s| !s.is_empty());
    for y in region.y..region.bottom() {
        let row = y as usize * w * 4;
        let a = row + region.x as usize * 4;
        let b = row + region.right() as usize * 4;
        out[a..b].copy_from_slice(&dimmed[a..b]);
        let Some(s) = sel else { continue };
        if y < s.y || y >= s.bottom() {
            continue;
        }
        let x0 = s.x.max(region.x);
        let x1 = s.right().min(region.right());
        if x1 <= x0 {
            continue;
        }
        let (a, b) = (row + x0 as usize * 4, row + x1 as usize * 4);
        out[a..b].copy_from_slice(&original[a..b]);
        let edge_row = y < s.y + outline || y >= s.bottom() - outline;
        for x in x0..x1 {
            if edge_row || x < s.x + outline || x >= s.right() - outline {
                let i = row + x as usize * 4;
                out[i..i + 4].copy_from_slice(&RED);
            }
        }
    }
}

/// Where the size label goes (its top-left corner): just below the
/// selection, above it when there is no room below, inside it as a last
/// resort. Kept inside `w × h`.
pub fn label_position(sel: Rect, label: (i64, i64), w: i64, h: i64, gap: i64) -> (i64, i64) {
    let x = sel.x.clamp(0, (w - label.0).max(0));
    let below = sel.bottom() + gap;
    if below + label.1 <= h {
        return (x, below);
    }
    let above = sel.y - gap - label.1;
    if above >= 0 {
        return (x, above);
    }
    ((x + gap).min((w - label.0).max(0)), sel.y + gap)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i64, y: i64, width: i64, height: i64) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn clamp_keeps_inside_rects() {
        assert_eq!(clamp(rect(10, 20, 30, 40), 100, 100), Some((10, 20, 30, 40)));
        assert_eq!(clamp(rect(0, 0, 100, 100), 100, 100), Some((0, 0, 100, 100)));
    }

    #[test]
    fn clamp_clips_to_the_image() {
        assert_eq!(clamp(rect(-5, -5, 20, 20), 100, 100), Some((0, 0, 15, 15)));
        assert_eq!(clamp(rect(90, 95, 50, 50), 100, 100), Some((90, 95, 10, 5)));
        assert_eq!(clamp(rect(0, 0, i64::MAX, i64::MAX), 8, 6), Some((0, 0, 8, 6)));
    }

    #[test]
    fn clamp_rejects_empty_or_outside() {
        assert_eq!(clamp(rect(10, 10, 0, 5), 100, 100), None);
        assert_eq!(clamp(rect(10, 10, -5, 5), 100, 100), None);
        assert_eq!(clamp(rect(100, 0, 10, 10), 100, 100), None);
        assert_eq!(clamp(rect(-20, 0, 10, 10), 100, 100), None);
    }

    #[test]
    fn crop_copies_the_right_pixels() {
        // 4×3 image, each pixel's blue channel = index.
        let (w, h) = (4u32, 3u32);
        let src: Vec<u8> = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        let out = crop_bgra(&src, w, (1, 1, 2, 2));
        let blues: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(blues, [5, 6, 9, 10]);
        assert_eq!(crop_bgra(&src, w, (0, 0, 4, 3)), src);
    }

    #[test]
    fn drag_points_make_a_normalised_clamped_rect() {
        assert_eq!(rect_from_points((50, 60), (10, 20), 100, 100), rect(10, 20, 40, 40));
        assert_eq!(rect_from_points((-5, 90), (120, 110), 100, 100), rect(0, 90, 100, 10));
        assert!(rect_from_points((5, 5), (5, 5), 100, 100).is_empty());
        assert!(!rect_from_points((5, 5), (8, 30), 100, 100).is_usable());
        assert!(rect_from_points((5, 5), (9, 9), 100, 100).is_usable());
    }

    #[test]
    fn union_and_grow() {
        let a = rect(10, 10, 10, 10);
        assert_eq!(a.union(rect(30, 5, 5, 5)), rect(10, 5, 25, 15));
        assert_eq!(a.union(rect(0, 0, 0, 0)), a);
        assert_eq!(rect(0, 0, 0, 0).union(a), a);
        assert_eq!(a.grow(3, 100, 100), rect(7, 7, 16, 16));
        assert_eq!(rect(0, 0, 10, 10).grow(5, 12, 12), rect(0, 0, 12, 12));
    }

    #[test]
    fn scaling_between_window_and_picture() {
        assert_eq!(scale_point((50, 30), (100, 60), (100, 60)), (50, 30));
        assert_eq!(scale_point((50, 30), (100, 60), (200, 120)), (100, 60));
        assert_eq!(scale_rect(rect(1, 1, 1, 1), (200, 200), (100, 100)), rect(0, 0, 1, 1));
        assert_eq!(scale_rect(rect(10, 20, 30, 40), (100, 100), (100, 100)), rect(10, 20, 30, 40));
    }

    #[test]
    fn dim_darkens_and_keeps_alpha_opaque() {
        let out = dim_bgra(&[255, 128, 0, 7]);
        assert_eq!(out, [((255 * DIM) >> 8) as u8, ((128 * DIM) >> 8) as u8, 0, 255]);
    }

    #[test]
    fn compose_dims_outside_and_outlines_the_selection() {
        let (w, h) = (8usize, 6usize);
        let original = vec![200u8; w * h * 4];
        let dimmed = vec![50u8; w * h * 4];
        let mut out = vec![0u8; w * h * 4];
        let all = rect(0, 0, w as i64, h as i64);
        let sel = rect(2, 1, 4, 4);
        compose(&mut out, &dimmed, &original, w, all, Some(sel), 1);
        let px = |out: &[u8], x: usize, y: usize| out[(y * w + x) * 4];
        assert_eq!(px(&out, 0, 0), 50); // outside: dimmed
        assert_eq!(px(&out, 7, 5), 50);
        assert_eq!(px(&out, 2, 1), 0x3b); // the red border
        assert_eq!(px(&out, 5, 4), 0x3b);
        assert_eq!(px(&out, 3, 2), 200); // inside: full brightness
        assert_eq!(px(&out, 4, 3), 200);
        // Moving the selection away and redrawing the old spot dims it again.
        compose(&mut out, &dimmed, &original, w, sel, None, 1);
        assert_eq!(px(&out, 3, 2), 50);
        assert_eq!(px(&out, 2, 1), 50);
    }

    #[test]
    fn label_goes_below_then_above_then_inside() {
        assert_eq!(label_position(rect(10, 10, 50, 20), (40, 10), 200, 100, 6), (10, 36));
        assert_eq!(label_position(rect(10, 70, 50, 20), (40, 10), 200, 100, 6), (10, 54));
        assert_eq!(label_position(rect(10, 2, 50, 96), (40, 10), 200, 100, 6), (16, 8));
        assert_eq!(label_position(rect(190, 10, 10, 10), (40, 10), 200, 100, 6), (160, 26));
    }
}
