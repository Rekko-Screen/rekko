//! The smooth cursor: the mouse pointer drawn back into the edited video
//! from where it went while recording (sampled about 120 times a second),
//! instead of the pointer the screen capture saw at 30 frames a second.
//! It glides between samples and follows the zoom. Platform independent.

use crate::events::{EventLog, PointerShape};
use crate::nv12::{rgb_to_yuv, Matrix};

/// A pointer pixel that inverts what is under it (the text I-beam), marked
/// in the RGBA picture as magenta with alpha 1.
pub const INVERT: [u8; 4] = [255, 0, 255, 1];

/// True for a pixel that inverts what is under it.
fn inverts(p: &[u8]) -> bool {
    p[3] == 1 && p[0] == 255 && p[2] == 255 && p[1] == 0
}

/// The pointer picture from two drawings of it (BGRA, `w × h`): on black
/// and on white. What shows the same on both is its colour, what lets the
/// background through is see-through, and what turns dark on white but
/// light on black inverts what is under it.
pub fn shape_from_pair(on_black: &[u8], on_white: &[u8], w: u32, h: u32, hot_x: u32, hot_y: u32) -> Option<PointerShape> {
    let n = w as usize * h as usize;
    if n == 0 || on_black.len() < n * 4 || on_white.len() < n * 4 {
        return None;
    }
    let mut rgba = Vec::with_capacity(n * 4);
    let mut seen = false;
    for i in 0..n {
        let (b, wh) = (&on_black[i * 4..i * 4 + 3], &on_white[i * 4..i * 4 + 3]);
        let lb = b.iter().map(|&v| v as i32).sum::<i32>() / 3;
        let lw = wh.iter().map(|&v| v as i32).sum::<i32>() / 3;
        if lb - lw > 96 {
            rgba.extend_from_slice(&INVERT);
            seen = true;
            continue;
        }
        let a = (255 - (lw - lb)).clamp(0, 255);
        if a < 3 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        seen = true;
        // On black, each channel is the colour times its coverage.
        let c = |v: u8| ((v as i32 * 255 + a / 2) / a).clamp(0, 255) as u8;
        rgba.extend_from_slice(&[c(b[2]), c(b[1]), c(b[0]), a as u8]);
    }
    seen.then(|| PointerShape { w, h, hot_x: hot_x.min(w.saturating_sub(1)), hot_y: hot_y.min(h.saturating_sub(1)), rgba })
}

/// Where the pointer is at `t` ms (recording time), smoothed a little over
/// the last few samples so a shaky hand doesn't show, as shares of the
/// picture. None before the first sample or while it is hidden.
pub fn smooth_at(log: &EventLog, t: f64) -> Option<(f32, f32, &PointerShape)> {
    let (x, y, shape) = log.pointer_at(t)?;
    let mut sx = x * 0.5;
    let mut sy = y * 0.5;
    let mut n = 0.5;
    for (back, wgt) in [(8.0, 0.3), (16.0, 0.2)] {
        if let Some((bx, by, _)) = log.pointer_at(t - back) {
            sx += bx * wgt;
            sy += by * wgt;
            n += wgt;
        }
    }
    Some((sx / n, sy / n, shape))
}

/// Draws `shape` into the NV12 frame (`w × h`) with its hotspot at
/// `(px, py)` (frame pixels), `scale` times its size.
pub fn draw(frame: &mut [u8], w: usize, h: usize, shape: &PointerShape, px: f32, py: f32, scale: f32, m: Matrix) {
    let (sw, sh) = (shape.w as usize, shape.h as usize);
    if sw == 0 || sh == 0 || shape.rgba.len() < sw * sh * 4 || frame.len() < w * h * 3 / 2 || !px.is_finite() || !py.is_finite() {
        return;
    }
    let scale = if scale.is_finite() { scale.clamp(0.25, 8.0) } else { 1.0 };
    let left = px - shape.hot_x as f32 * scale;
    let top = py - shape.hot_y as f32 * scale;
    let x0 = left.floor().max(0.0) as usize;
    let y0 = top.floor().max(0.0) as usize;
    let x1 = ((left + sw as f32 * scale).ceil().max(0.0) as usize).min(w);
    let y1 = ((top + sh as f32 * scale).ceil().max(0.0) as usize).min(h);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let px_at = |x: usize, y: usize| &shape.rgba[(y * sw + x) * 4..(y * sw + x) * 4 + 4];
    // Bilinear for the picture, nearest for inverting pixels.
    let sample = |fx: f32, fy: f32| -> Option<([f32; 3], f32, bool)> {
        if fx < -0.5 || fy < -0.5 || fx > sw as f32 - 0.5 || fy > sh as f32 - 0.5 {
            return None;
        }
        let (nx, ny) = ((fx.round().max(0.0) as usize).min(sw - 1), (fy.round().max(0.0) as usize).min(sh - 1));
        if inverts(px_at(nx, ny)) {
            return Some(([0.0; 3], 1.0, true));
        }
        let (fx, fy) = (fx.clamp(0.0, (sw - 1) as f32), fy.clamp(0.0, (sh - 1) as f32));
        let (ix, iy) = (fx as usize, fy as usize);
        let (jx, jy) = ((ix + 1).min(sw - 1), (iy + 1).min(sh - 1));
        let (tx, ty) = (fx - ix as f32, fy - iy as f32);
        let mut rgb = [0f32; 3];
        let mut alpha = 0f32;
        for (x, y, k) in [(ix, iy, (1.0 - tx) * (1.0 - ty)), (jx, iy, tx * (1.0 - ty)), (ix, jy, (1.0 - tx) * ty), (jx, jy, tx * ty)] {
            let p = px_at(x, y);
            if inverts(p) {
                continue;
            }
            let a = p[3] as f32 / 255.0 * k;
            for c in 0..3 {
                rgb[c] += p[c] as f32 * a;
            }
            alpha += a;
        }
        if alpha <= 0.002 {
            return None;
        }
        Some((rgb.map(|v| v / alpha), alpha.min(1.0), false))
    };
    let (yp, uvp) = frame[..w * h * 3 / 2].split_at_mut(w * h);
    for y in y0..y1 {
        for x in x0..x1 {
            let fx = (x as f32 + 0.5 - left) / scale - 0.5;
            let fy = (y as f32 + 0.5 - top) / scale - 0.5;
            let Some((rgb, a, inv)) = sample(fx, fy) else { continue };
            let i = y * w + x;
            let uv = (y / 2) * w + (x / 2) * 2;
            if inv {
                yp[i] = 255 - yp[i];
                continue;
            }
            let [yy, u, v] = rgb_to_yuv(m, rgb[0] as u8, rgb[1] as u8, rgb[2] as u8);
            yp[i] = (yp[i] as f32 * (1.0 - a) + yy as f32 * a).round() as u8;
            // Chroma at the top-left pixel of each 2 × 2 block.
            if x % 2 == 0 && y % 2 == 0 {
                uvp[uv] = (uvp[uv] as f32 * (1.0 - a) + u as f32 * a).round() as u8;
                uvp[uv + 1] = (uvp[uv + 1] as f32 * (1.0 - a) + v as f32 * a).round() as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrow() -> PointerShape {
        // 4 × 4: a white square with a black border, hotspot top-left; one
        // inverting pixel.
        let mut rgba = Vec::new();
        for y in 0..4 {
            for x in 0..4 {
                let edge = x == 0 || y == 0 || x == 3 || y == 3;
                rgba.extend_from_slice(&if edge { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
            }
        }
        rgba[(1 * 4 + 1) * 4..(1 * 4 + 1) * 4 + 4].copy_from_slice(&INVERT);
        PointerShape { w: 4, h: 4, hot_x: 0, hot_y: 0, rgba }
    }

    fn grey(w: usize, h: usize, y: u8) -> Vec<u8> {
        let mut f = vec![y; w * h];
        f.extend(std::iter::repeat_n(128, w * h / 2));
        f
    }

    #[test]
    fn the_pointer_is_drawn_at_its_hotspot_and_size() {
        let (w, h) = (32, 32);
        let mut f = grey(w, h, 100);
        draw(&mut f, w, h, &arrow(), 10.0, 10.0, 2.0, Matrix::Bt709);
        // Border dark, middle light, the inverting pixel inverted, outside untouched.
        assert!(f[10 * w + 10] < 40, "{}", f[10 * w + 10]);
        assert!(f[14 * w + 14] > 200, "{}", f[14 * w + 14]);
        assert_eq!(f[12 * w + 12], 255 - 100);
        assert_eq!(f[5 * w + 5], 100);
        assert_eq!(f[20 * w + 20], 100);
        // Off the frame: nothing breaks.
        draw(&mut f, w, h, &arrow(), -50.0, 400.0, 1.0, Matrix::Bt709);
        draw(&mut f, w, h, &arrow(), f32::NAN, 0.0, 1.0, Matrix::Bt709);
    }

    #[test]
    fn a_pointer_picture_is_read_from_two_drawings() {
        // Pixel 0: opaque red. 1: see-through. 2: half-covered white. 3: inverting.
        let black = [0, 0, 255, 255, 0, 0, 0, 255, 128, 128, 128, 255, 255, 255, 255, 255];
        let white = [0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        let s = shape_from_pair(&black, &white, 4, 1, 9, 0).unwrap();
        assert_eq!(&s.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(s.rgba[7], 0);
        assert!((120..=135).contains(&s.rgba[11]), "{:?}", &s.rgba[8..12]);
        assert!(s.rgba[8] > 245);
        assert_eq!(&s.rgba[12..16], &INVERT);
        assert_eq!(s.hot_x, 3, "kept inside");
        assert!(shape_from_pair(&[0; 4], &[255; 4], 1, 1, 0, 0).is_none(), "nothing to see");
    }

    #[test]
    fn the_smooth_pointer_follows_with_a_little_lag() {
        let mut log = EventLog::default();
        log.pointer_shapes.push(arrow());
        for i in 0..20 {
            log.pointer(i * 8, i as f32 * 0.01, 0.5, 0);
        }
        let (x, y, _) = smooth_at(&log, 80.0).unwrap();
        assert!((y - 0.5).abs() < 1e-4);
        assert!(x < 0.1 && x > 0.08, "{x}");
        log.pointer(200, 0.5, 0.5, u16::MAX);
        assert!(smooth_at(&log, 210.0).is_none(), "hidden");
        assert!(smooth_at(&EventLog::default(), 10.0).is_none());
    }
}
