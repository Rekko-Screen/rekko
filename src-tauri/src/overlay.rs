//! Camera bubble: scales a webcam picture into a round NV12 tile and blends
//! it into a corner of each recorded frame.
//!
//! Platform independent so it can be unit-tested anywhere; `camera.rs`
//! delivers the webcam pictures and `recorder.rs` decides when to blend.

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::nv12::{bgra_to_nv12, Matrix};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BubbleSize {
    Small,
    Medium,
    Large,
}

impl BubbleSize {
    /// Diameter as a share of the frame's shorter side.
    fn fraction(self) -> f64 {
        match self {
            BubbleSize::Small => 0.18,
            BubbleSize::Medium => 0.25,
            BubbleSize::Large => 0.33,
        }
    }
}

/// Smallest bubble worth drawing, in pixels.
const MIN_DIAMETER: usize = 48;

/// Where the bubble goes in a frame. All values are even (NV12 needs that).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub x: usize,
    pub y: usize,
    pub d: usize,
}

/// Bubble position and diameter for a `w × h` frame, or `None` if the frame
/// is too small for a camera bubble.
pub fn placement(w: usize, h: usize, corner: Corner, size: BubbleSize) -> Option<Placement> {
    let short = w.min(h);
    let d = ((short as f64 * size.fraction()) as usize) & !1;
    let margin = (((short as f64 * 0.03) as usize).max(8)) & !1;
    if d < MIN_DIAMETER || d + 2 * margin > short {
        return None;
    }
    let (left, top) = match corner {
        Corner::TopLeft => (true, true),
        Corner::TopRight => (false, true),
        Corner::BottomLeft => (true, false),
        Corner::BottomRight => (false, false),
    };
    let x = if left { margin } else { (w - margin - d) & !1 };
    let y = if top { margin } else { (h - margin - d) & !1 };
    Some(Placement { x, y, d })
}

/// Where the user dragged the bubble: its top-left corner as a share (0 to 1)
/// of the room the bubble can move in, across and down. 0 is flush with the
/// left or top edge, 1 with the right or bottom edge, so the bubble lands in
/// the same spot at any frame size and always stays fully inside.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
}

impl Spot {
    /// Both shares in 0..=1 (a bad value counts as 0).
    pub fn clamped(self) -> Self {
        let c = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        Spot { x: c(self.x), y: c(self.y) }
    }

    /// The spot of a bubble of diameter `d` whose top-left is `(x, y)` pixels
    /// inside a `w × h` frame (values outside the frame are pulled in).
    pub fn from_pixels(w: usize, h: usize, d: usize, x: f64, y: f64) -> Self {
        let share = |v: f64, room: usize| if room == 0 { 0.0 } else { v / room as f64 };
        Spot { x: share(x, w.saturating_sub(d)), y: share(y, h.saturating_sub(d)) }.clamped()
    }
}

/// The spot the user dragged the bubble to, shared by the on-screen bubble
/// and the recorder so the video always matches the screen. `None`: the
/// bubble sits in its corner.
static SPOT: Mutex<Option<Spot>> = Mutex::new(None);

pub fn spot() -> Option<Spot> {
    *SPOT.lock()
}

pub fn set_spot(spot: Option<Spot>) {
    *SPOT.lock() = spot.map(Spot::clamped);
}

/// Like [`placement`], but at `spot` when the user dragged the bubble there.
pub fn placement_at(w: usize, h: usize, corner: Corner, size: BubbleSize, spot: Option<Spot>) -> Option<Placement> {
    let p = placement(w, h, corner, size)?;
    let Some(s) = spot.map(Spot::clamped) else { return Some(p) };
    let at = |share: f64, room: usize| ((share * room as f64).round() as usize).min(room) & !1;
    Some(Placement { x: at(s.x, w - p.d), y: at(s.y, h - p.d), d: p.d })
}

/// A round camera picture, ready to blend: `d × d` NV12 plus coverage.
pub struct Tile {
    pub d: usize,
    nv12: Vec<u8>,
    /// Coverage per luma pixel (255 inside the circle, 0 outside).
    alpha: Vec<u8>,
}

impl Tile {
    /// The same picture in the silhouette's frame: a square with rounded top
    /// corners and a straight bottom, instead of a circle.
    pub fn portrait(mut self) -> Self {
        self.alpha = portrait_alpha(self.d);
        self
    }
}

/// Builds a tile from a BGRA picture (`src` rows of `pitch` bytes). The
/// centre square is used, scaled with a box filter; `mirror` flips it like a
/// mirror, which is how people expect to see themselves.
#[cfg(test)]
pub fn build_tile(src: &[u8], pitch: usize, w: usize, h: usize, d: usize, m: Matrix, mirror: bool) -> Option<Tile> {
    build_tile_with(src, pitch, w, h, d, m, mirror, false)
}

/// Builds a tile from a BGRA picture (`src` rows of `pitch` bytes), the
/// centre square scaled with a box filter, `mirror`ed like a mirror. With `cutout` the picture's alpha is the person's
/// outline (see `blur.rs`): only the person is drawn, in a portrait frame.
#[allow(clippy::too_many_arguments)]
pub fn build_tile_with(src: &[u8], pitch: usize, w: usize, h: usize, d: usize, m: Matrix, mirror: bool, cutout: bool) -> Option<Tile> {
    if w == 0 || h == 0 || d < 2 || d % 2 != 0 || pitch < w * 4 || src.len() < pitch * (h - 1) + w * 4 {
        return None;
    }
    let (ox, oy, side) = source_square(w, h, cutout);
    // Source span [a, b) of output index i along the square's side.
    let span = |i: usize| {
        let a = i * side / d;
        let b = ((i + 1) * side / d).max(a + 1).min(side);
        (a, b)
    };

    let mut scaled = vec![0u8; d * d * 4];
    for ty in 0..d {
        let (y0, y1) = span(ty);
        for tx in 0..d {
            let (x0, x1) = span(if mirror { d - 1 - tx } else { tx });
            // Outside the picture (a silhouette's room) is see-through.
            let mut sum = [0u32; 4];
            let mut inside = 0u32;
            for sy in y0..y1 {
                let Ok(y) = usize::try_from(oy + sy as isize) else { continue };
                if y >= h {
                    continue;
                }
                let row = y * pitch;
                for sx in x0..x1 {
                    let Ok(x) = usize::try_from(ox + sx as isize) else { continue };
                    if x >= w {
                        continue;
                    }
                    let o = row + x * 4;
                    sum[0] += src[o] as u32;
                    sum[1] += src[o + 1] as u32;
                    sum[2] += src[o + 2] as u32;
                    sum[3] += src[o + 3] as u32;
                    inside += 1;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (ty * d + tx) * 4;
            for c in 0..3 {
                if let Some(v) = (sum[c] + inside / 2).checked_div(inside) {
                    scaled[o + c] = v as u8;
                }
            }
            scaled[o + 3] = ((sum[3] + n / 2) / n) as u8;
        }
    }

    let mut nv12 = vec![0u8; d * d * 3 / 2];
    bgra_to_nv12(&scaled, d * 4, d, d, d, d, &mut nv12, m);
    let alpha = if cutout {
        let mut a = portrait_alpha(d);
        for (v, px) in a.iter_mut().zip(scaled.chunks_exact(4)) {
            *v = ((*v as u32 * px[3] as u32 + 127) / 255) as u8;
        }
        a
    } else {
        circle_alpha(d)
    };
    Some(Tile { d, nv12, alpha })
}

/// Builds a tile from an NV12 picture (`w × h`, e.g. a decoded camera
/// video): the centre square, scaled to `d × d`.
pub fn tile_from_nv12(src: &[u8], w: usize, h: usize, d: usize, mirror: bool) -> Option<Tile> {
    if w < 2 || h < 2 || d < 2 || d % 2 != 0 || w % 2 != 0 || h % 2 != 0 || src.len() < w * h * 3 / 2 {
        return None;
    }
    let mut nv12 = vec![0u8; d * d * 3 / 2];
    let mut canvas = crate::paint::Canvas::new(&mut nv12, d, d)?;
    canvas.draw_frame(src, w, h, crate::paint::cover_crop(w, h, d, d), 0, 0, d, d, mirror);
    Some(Tile { d, nv12, alpha: circle_alpha(d) })
}

/// How much more of the camera a silhouette shows than the round bubble,
/// so there is room around the person.
const PORTRAIT_ROOM: f32 = 1.35;
/// The silhouette's sides and bottom fade out over this share of its size,
/// so nothing of the person ends in a hard straight cut or square corner.
const SIDE_FADE: f64 = 0.12;
const BOTTOM_FADE: f64 = 0.05;

/// The square of a `w × h` camera picture that a tile shows, in its pixels:
/// left, top (both may be outside the picture) and side. Round bubble: the
/// centre square. Silhouette: a wider square resting on the picture's
/// bottom, so the person has room around them; beyond the picture is
/// see-through.
pub fn source_square(w: usize, h: usize, portrait: bool) -> (isize, isize, usize) {
    let small = w.min(h);
    if !portrait {
        return (((w - small) / 2) as isize, ((h - small) / 2) as isize, small);
    }
    let side = ((small as f32 * PORTRAIT_ROOM) as usize).min(w.max(h) * 11 / 10).max(small);
    ((w as isize - side as isize) / 2, h as isize - side as isize, side)
}

/// The silhouette's frame, `d × d`: a portrait with rounded top corners
/// whose sides and bottom fade out softly.
pub fn portrait_alpha(d: usize) -> Vec<u8> {
    let smooth = |t: f64| {
        let t = t.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let side_fade = (d as f64 * SIDE_FADE).max(1.0);
    let bottom_fade = (d as f64 * BOTTOM_FADE).max(1.0);
    let r = (d as f64 / 6.0).max(1.0);
    let mut alpha = vec![0u8; d * d];
    for y in 0..d {
        for x in 0..d {
            let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
            // Distance inside the rounded top corners, if in one.
            let cx = if px < r { Some(r) } else if px > d as f64 - r { Some(d as f64 - r) } else { None };
            let cover = match cx {
                Some(cx) if py < r => {
                    let (dx, dy) = (px - cx, py - r);
                    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
                }
                _ => 1.0,
            };
            let edge = smooth(px.min(d as f64 - px) / side_fade) * smooth((d as f64 - py) / bottom_fade);
            alpha[y * d + x] = (cover * edge * 255.0).round() as u8;
        }
    }
    alpha
}

/// Anti-aliased circle: about one pixel of soft edge.
fn circle_alpha(d: usize) -> Vec<u8> {
    let r = d as f64 / 2.0;
    let mut alpha = vec![0u8; d * d];
    for y in 0..d {
        for x in 0..d {
            let (dx, dy) = (x as f64 + 0.5 - r, y as f64 + 0.5 - r);
            let cover = (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            alpha[y * d + x] = (cover * 255.0).round() as u8;
        }
    }
    alpha
}

fn blend(base: u8, over: u8, a: u32) -> u8 {
    ((base as u32 * (255 - a) + over as u32 * a + 127) / 255) as u8
}

/// Blends `tile` into an NV12 frame (`fw × fh`) with its top-left corner at
/// `(x, y)`. Parts outside the frame are skipped. `x` and `y` must be even.
pub fn composite(dst: &mut [u8], fw: usize, fh: usize, tile: &Tile, x: usize, y: usize) {
    let d = tile.d;
    if dst.len() < fw * fh * 3 / 2 || x % 2 != 0 || y % 2 != 0 {
        return;
    }
    let (yp, uvp) = dst.split_at_mut(fw * fh);
    let w = d.min(fw.saturating_sub(x));
    let h = d.min(fh.saturating_sub(y));

    for ty in 0..h {
        let row = &mut yp[(y + ty) * fw + x..][..w];
        for (tx, px) in row.iter_mut().enumerate() {
            let a = tile.alpha[ty * d + tx] as u32;
            if a > 0 {
                *px = blend(*px, tile.nv12[ty * d + tx], a);
            }
        }
    }

    let tile_uv = &tile.nv12[d * d..];
    for cy in 0..h / 2 {
        let row = &mut uvp[(y / 2 + cy) * fw + x..][..w / 2 * 2];
        for cx in 0..w / 2 {
            let (i, j) = (cy * 2 * d + cx * 2, (cy * 2 + 1) * d + cx * 2);
            let a = (tile.alpha[i] as u32 + tile.alpha[i + 1] as u32 + tile.alpha[j] as u32 + tile.alpha[j + 1] as u32 + 2) / 4;
            if a > 0 {
                let t = cy * d + cx * 2;
                row[cx * 2] = blend(row[cx * 2], tile_uv[t], a);
                row[cx * 2 + 1] = blend(row[cx * 2 + 1], tile_uv[t + 1], a);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: usize, h: usize, bgr: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [bgr[0], bgr[1], bgr[2], 255]).collect()
    }

    #[test]
    fn silhouette_tile_shows_only_the_person_in_a_portrait() {
        // Left half is the person (opaque), right half see-through.
        let (w, h) = (32, 32);
        let src: Vec<u8> = (0..w * h).flat_map(|i| [200, 100, 50, if i % w < w / 2 { 255 } else { 0 }]).collect();
        let t = build_tile_with(&src, w * 4, w, h, 64, Matrix::Bt601, false, true).unwrap();
        let a = |x: usize, y: usize| t.alpha[y * 64 + x];
        assert!(a(0, 0) < 64, "top-left corner rounded away");
        assert_eq!(a(60, 50), 0, "background removed");
        assert_eq!(a(20, 50), 255, "person shown");
        // The sides and bottom fade: no hard square corner or straight cut.
        assert!(a(0, 63) < 40, "bottom-left corner faded");
        assert!(a(0, 50) < 40, "side faded");
        assert!(a(20, 63) < 128 && a(20, 60) > 200, "bottom fades over a few pixels: {} {}", a(20, 63), a(20, 60));
        // Room around the person: the top of the frame is above the picture.
        assert_eq!(a(20, 2), 0);
        // Without the outline it is the usual circle.
        let round = build_tile_with(&src, w * 4, w, h, 16, Matrix::Bt601, false, false).unwrap();
        assert_eq!(round.alpha, circle_alpha(16));
        assert_eq!(round.portrait().alpha, portrait_alpha(16));
    }

    #[test]
    fn silhouette_shows_more_of_the_camera() {
        assert_eq!(source_square(1280, 720, false), (280, 0, 720));
        let (x, y, side) = source_square(1280, 720, true);
        assert_eq!((x, y, side), (154, -252, 972));
        // Square cameras: a little wider than the picture, on its bottom.
        let (x, y, side) = source_square(480, 480, true);
        assert!(side > 480 && x < 0 && y + side as isize == 480);
    }

    #[test]
    fn placement_corners_are_even_and_inside() {
        for corner in [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight] {
            for size in [BubbleSize::Small, BubbleSize::Medium, BubbleSize::Large] {
                for (w, h) in [(1920, 1080), (1366, 768), (640, 480), (802, 1202)] {
                    let p = placement(w, h, corner, size).unwrap();
                    assert!(p.x % 2 == 0 && p.y % 2 == 0 && p.d % 2 == 0, "{p:?}");
                    assert!(p.x + p.d <= w && p.y + p.d <= h, "{p:?} in {w}x{h}");
                }
            }
        }
        let p = placement(1920, 1080, Corner::BottomRight, BubbleSize::Medium).unwrap();
        assert_eq!(p.d, 270);
        assert!(p.x > 1500 && p.y > 700);
        let p = placement(1920, 1080, Corner::TopLeft, BubbleSize::Medium).unwrap();
        assert_eq!((p.x, p.y), (32, 32));
        // Too small for a bubble.
        assert!(placement(200, 150, Corner::TopLeft, BubbleSize::Small).is_none());
    }

    #[test]
    fn placement_at_follows_the_spot_and_stays_inside() {
        let corner = Corner::BottomRight;
        let size = BubbleSize::Medium;
        assert_eq!(placement_at(1920, 1080, corner, size, None), placement(1920, 1080, corner, size));
        let p = placement_at(1920, 1080, corner, size, Some(Spot { x: 0.0, y: 0.0 })).unwrap();
        assert_eq!((p.x, p.y, p.d), (0, 0, 270));
        let p = placement_at(1920, 1080, corner, size, Some(Spot { x: 1.0, y: 1.0 })).unwrap();
        assert_eq!((p.x + p.d, p.y + p.d), (1920, 1080));
        for s in [Spot { x: -3.0, y: 9.0 }, Spot { x: f64::NAN, y: 0.5 }, Spot { x: 0.37, y: 0.81 }] {
            for (w, h) in [(1920, 1080), (1366, 768), (802, 1202)] {
                let p = placement_at(w, h, corner, size, Some(s)).unwrap();
                assert!(p.x % 2 == 0 && p.y % 2 == 0, "{p:?}");
                assert!(p.x + p.d <= w && p.y + p.d <= h, "{p:?} in {w}x{h}");
            }
        }
        // The same spot is the same place at another frame size (a scaled video).
        let big = placement_at(1920, 1080, corner, size, Some(Spot { x: 0.5, y: 0.25 })).unwrap();
        let small = placement_at(960, 540, corner, size, Some(Spot { x: 0.5, y: 0.25 })).unwrap();
        assert!((big.x as i64 - 2 * small.x as i64).abs() <= 2 && (big.y as i64 - 2 * small.y as i64).abs() <= 2);
    }

    #[test]
    fn spot_from_pixels_round_trips() {
        let s = Spot::from_pixels(1920, 1080, 270, 825.0, 405.0);
        assert!((s.x - 0.5).abs() < 1e-9 && (s.y - 0.5).abs() < 1e-9);
        let p = placement_at(1920, 1080, Corner::TopLeft, BubbleSize::Medium, Some(s)).unwrap();
        assert_eq!((p.x, p.y), (824, 404));
        // Dragged past the edges: pulled back inside.
        assert_eq!(Spot::from_pixels(1920, 1080, 270, -500.0, 5000.0), Spot { x: 0.0, y: 1.0 });
        // No room to move: stays at 0.
        assert_eq!(Spot::from_pixels(270, 270, 270, 10.0, 10.0), Spot { x: 0.0, y: 0.0 });
    }

    #[test]
    fn tile_colour_and_circle() {
        let src = solid(64, 48, [0, 0, 255]); // red
        let t = build_tile(&src, 64 * 4, 64, 48, 32, Matrix::Bt709, true).unwrap();
        assert_eq!(t.d, 32);
        // Red in BT.709 limited range: Y≈63.
        assert!((t.nv12[16 * 32 + 16] as i32 - 63).abs() <= 1);
        assert_eq!(t.alpha[16 * 32 + 16], 255);
        assert_eq!(t.alpha[0], 0);
        assert_eq!(t.alpha[31 * 32 + 31], 0);
        // Soft edge somewhere on the rim.
        assert!(t.alpha[16 * 32..17 * 32].iter().any(|&a| a > 0 && a < 255));
    }

    #[test]
    fn tile_mirrors_and_crops_centre() {
        // 80×40: left 20 px green (cropped away), centre square half white /
        // half black, right 20 px green.
        let (w, h) = (80, 40);
        let mut src = solid(w, h, [0, 255, 0]);
        for y in 0..h {
            for x in 20..60 {
                let v = if x < 40 { 255 } else { 0 };
                src[(y * w + x) * 4..][..3].copy_from_slice(&[v, v, v]);
            }
        }
        let plain = build_tile(&src, w * 4, w, h, 20, Matrix::Bt601, false).unwrap();
        let mirrored = build_tile(&src, w * 4, w, h, 20, Matrix::Bt601, true).unwrap();
        let y = |t: &Tile, x: usize| t.nv12[10 * 20 + x];
        assert_eq!((y(&plain, 4), y(&plain, 15)), (235, 16));
        assert_eq!((y(&mirrored, 4), y(&mirrored, 15)), (16, 235));
    }

    #[test]
    fn tile_from_nv12_crops_the_centre_and_mirrors() {
        // 64 x 32 NV12: left half dark, right half light.
        let (w, h) = (64, 32);
        let mut src = vec![128u8; w * h * 3 / 2];
        for y in 0..h {
            for x in 0..w {
                src[y * w + x] = if x < w / 2 { 30 } else { 220 };
            }
        }
        let t = tile_from_nv12(&src, w, h, 16, false).unwrap();
        assert!(t.nv12[8 * 16 + 2] < 60 && t.nv12[8 * 16 + 13] > 190);
        assert_eq!(t.alpha, circle_alpha(16));
        let m = tile_from_nv12(&src, w, h, 16, true).unwrap();
        assert!(m.nv12[8 * 16 + 2] > 190 && m.nv12[8 * 16 + 13] < 60);
        assert!(tile_from_nv12(&src, w, h, 15, false).is_none());
        assert!(tile_from_nv12(&src[..10], w, h, 16, false).is_none());
    }

    #[test]
    fn rejects_bad_input() {
        let src = solid(4, 4, [1, 2, 3]);
        assert!(build_tile(&src, 16, 4, 4, 3, Matrix::Bt601, false).is_none()); // odd size
        assert!(build_tile(&src, 16, 0, 4, 2, Matrix::Bt601, false).is_none());
        assert!(build_tile(&src[..20], 16, 4, 4, 2, Matrix::Bt601, false).is_none()); // short buffer
    }

    #[test]
    fn composite_blends_inside_circle_only() {
        let (fw, fh) = (64, 48);
        let mut frame = vec![16u8; fw * fh];
        frame.extend(std::iter::repeat_n(128u8, fw * fh / 2));
        let src = solid(32, 32, [255, 255, 255]);
        let tile = build_tile(&src, 32 * 4, 32, 32, 16, Matrix::Bt601, false).unwrap();
        composite(&mut frame, fw, fh, &tile, 10, 8);
        assert_eq!(frame[(8 + 8) * fw + 10 + 8], 235); // centre of the bubble
        assert_eq!(frame[8 * fw + 10], 16); // bubble's corner stays untouched
        assert_eq!(frame[0], 16);
        assert!(frame[fw * fh..].iter().all(|&c| c == 128)); // white has neutral chroma
    }

    #[test]
    fn composite_clips_at_frame_edge() {
        let (fw, fh) = (20, 20);
        let mut frame = vec![0u8; fw * fh * 3 / 2];
        let src = solid(8, 8, [255, 255, 255]);
        let tile = build_tile(&src, 32, 8, 8, 16, Matrix::Bt601, false).unwrap();
        composite(&mut frame, fw, fh, &tile, 12, 12); // mostly outside: must not panic
        assert!(frame[..fw * fh].iter().any(|&p| p > 0));
        composite(&mut frame, fw, fh, &tile, 30, 30); // fully outside
        composite(&mut frame, fw, fh, &tile, 3, 4); // odd x: ignored
    }
}
