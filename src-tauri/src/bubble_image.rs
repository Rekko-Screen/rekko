//! Picture of the on-screen camera bubble: the centre square of a camera
//! picture, mirrored like a mirror, scaled to a round `d × d` image with a
//! smooth edge and a thin light ring.
//!
//! Platform independent so it can be unit-tested anywhere; `camera_bubble.rs`
//! shows the result in a layered window.

/// Colour of the bubble before the first camera picture (BGR).
const PLACEHOLDER: [u8; 3] = [0x2a, 0x26, 0x26];
/// Light ring around the bubble: width in pixels and opacity.
const RING_WIDTH: f32 = 2.0;
const RING_ALPHA: f32 = 0.85;

/// A camera picture: top-down BGRA rows of `width * 4` bytes.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub bgra: &'a [u8],
    pub width: usize,
    pub height: usize,
}

/// Renders the bubble as `d × d` premultiplied BGRA (what a layered window
/// wants). Outside the circle everything is fully transparent. `src` `None`
/// (no picture yet, or a broken one) draws a dark placeholder.
pub fn render(src: Option<Source>, d: usize) -> Vec<u8> {
    let mut out = vec![0u8; d * d * 4];
    if d == 0 {
        return out;
    }
    let src = src.filter(|s| s.width >= 2 && s.height >= 2 && s.bgra.len() >= s.width * s.height * 4);
    // The centre square of the picture.
    let (side, x0, y0) = match src {
        Some(s) => {
            let side = s.width.min(s.height);
            (side as f32, ((s.width - side) / 2) as f32, ((s.height - side) / 2) as f32)
        }
        None => (0.0, 0.0, 0.0),
    };
    let r = d as f32 / 2.0;
    let scale = side / d as f32;
    for y in 0..d {
        for x in 0..d {
            let (cx, cy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
            let dist = (cx * cx + cy * cy).sqrt();
            // Anti-aliased edge: 1 inside, 0 outside, a one-pixel ramp between.
            let cover = (r - dist + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let mut bgr = match src {
                Some(s) => {
                    // Mirrored: the bubble's left shows the picture's right.
                    let sx = x0 + (d as f32 - (x as f32 + 0.5)) * scale - 0.5;
                    let sy = y0 + (y as f32 + 0.5) * scale - 0.5;
                    bilinear(s, sx, sy)
                }
                None => PLACEHOLDER.map(f32::from),
            };
            // Light ring along the edge.
            let ring = ((dist - (r - RING_WIDTH)) / 1.0).clamp(0.0, 1.0) * RING_ALPHA;
            for c in bgr.iter_mut() {
                *c = *c * (1.0 - ring) + 255.0 * ring;
            }
            let i = (y * d + x) * 4;
            for (k, c) in bgr.iter().enumerate() {
                out[i + k] = (c * cover).round().clamp(0.0, 255.0) as u8;
            }
            out[i + 3] = (cover * 255.0).round() as u8;
        }
    }
    out
}

fn bilinear(s: Source, x: f32, y: f32) -> [f32; 3] {
    let x = x.clamp(0.0, (s.width - 1) as f32);
    let y = y.clamp(0.0, (s.height - 1) as f32);
    let (xi, yi) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((xi + 1).min(s.width - 1), (yi + 1).min(s.height - 1));
    let (tx, ty) = (x - xi as f32, y - yi as f32);
    let px = |px: usize, py: usize, c: usize| f32::from(s.bgra[(py * s.width + px) * 4 + c]);
    let mut out = [0f32; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let top = px(xi, yi, c) * (1.0 - tx) + px(x1, yi, c) * tx;
        let bottom = px(xi, y1, c) * (1.0 - tx) + px(x1, y1, c) * tx;
        *o = top * (1.0 - ty) + bottom * ty;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(img: &[u8], d: usize, x: usize, y: usize) -> [u8; 4] {
        let i = (y * d + x) * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    }

    fn solid(w: usize, h: usize, bgra: [u8; 4]) -> Vec<u8> {
        bgra.iter().copied().cycle().take(w * h * 4).collect()
    }

    #[test]
    fn round_with_transparent_corners() {
        let pic = solid(64, 48, [10, 20, 200, 255]);
        let img = render(Some(Source { bgra: &pic, width: 64, height: 48 }), 100);
        assert_eq!(img.len(), 100 * 100 * 4);
        assert_eq!(px(&img, 100, 0, 0), [0, 0, 0, 0]);
        assert_eq!(px(&img, 100, 99, 99), [0, 0, 0, 0]);
        // The centre is the picture's colour, opaque.
        assert_eq!(px(&img, 100, 50, 50), [10, 20, 200, 255]);
        // The edge is light (the ring) and premultiplied (colour ≤ alpha).
        let edge = px(&img, 100, 50, 1);
        assert!(edge[3] > 0 && edge[0] > 100, "{edge:?}");
        for y in 0..100 {
            for x in 0..100 {
                let p = px(&img, 100, x, y);
                assert!(p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]);
            }
        }
    }

    #[test]
    fn mirrored_and_centre_cropped() {
        // Left half blue, right half red; extra black columns on both sides
        // that the centre crop must drop.
        let (w, h) = (40, 20);
        let mut pic = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let c = if !(10..30).contains(&x) {
                    [0, 0, 0, 255]
                } else if x < 20 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                pic[(y * w + x) * 4..][..4].copy_from_slice(&c);
            }
        }
        let img = render(Some(Source { bgra: &pic, width: w, height: h }), 40);
        // Mirrored: red (picture right) on the bubble's left.
        assert_eq!(px(&img, 40, 10, 20), [0, 0, 255, 255]);
        assert_eq!(px(&img, 40, 30, 20), [255, 0, 0, 255]);
    }

    #[test]
    fn placeholder_without_a_picture() {
        let img = render(None, 20);
        assert_eq!(px(&img, 20, 10, 10), [0x2a, 0x26, 0x26, 255]);
        // A truncated buffer counts as no picture.
        let img = render(Some(Source { bgra: &[0; 8], width: 4, height: 4 }), 20);
        assert_eq!(px(&img, 20, 10, 10), [0x2a, 0x26, 0x26, 255]);
        assert!(render(None, 0).is_empty());
    }
}
