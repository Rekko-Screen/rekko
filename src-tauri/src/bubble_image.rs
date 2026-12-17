//! Picture of the on-screen camera bubble: the centre square of a camera
//! picture, mirrored like a mirror, scaled to a round `d × d` image with a
//! smooth edge and a thin light ring. A silhouette (the picture's alpha is
//! the person's outline) shows the person alone instead, in a portrait
//! frame: straight sides and bottom, rounded top corners, no ring.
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
    /// The alpha is the person's outline (silhouette).
    pub cutout: bool,
}

/// Renders the bubble as `d × d` premultiplied BGRA (what a layered window
/// wants). Outside the circle everything is fully transparent. `src` `None`
/// (no picture yet, or a broken one) draws a dark placeholder.
#[cfg(test)]
fn render(src: Option<Source>, d: usize) -> Vec<u8> {
    let mut out = Vec::new();
    Renderer::default().render(src, d, &mut out);
    out
}

/// One pixel of the bubble: where it samples the picture and how opaque it is.
#[derive(Clone, Copy)]
struct Tap {
    out: u32,
    /// Top-left source pixel offsets (bytes) of the 2×2 block.
    i00: u32,
    i01: u32,
    i10: u32,
    i11: u32,
    tx: f32,
    ty: f32,
    cover: f32,
    ring: f32,
}

/// Renders bubbles, keeping the per-pixel geometry between pictures of the
/// same size (the camera sends ~30 a second; only the colours change).
#[derive(Default)]
pub struct Renderer {
    key: Option<(usize, usize, usize, bool)>,
    taps: Vec<Tap>,
    /// Edge pixels for the placeholder: (out offset, cover, ring).
    shape: Vec<(u32, f32, f32)>,
    shape_key: (usize, bool),
}

impl Renderer {
    fn build_shape(&mut self, d: usize, portrait: bool) {
        if self.shape_key == (d, portrait) && !self.shape.is_empty() {
            return;
        }
        self.shape.clear();
        if portrait {
            for (i, a) in crate::overlay::portrait_alpha(d).into_iter().enumerate() {
                if a > 0 {
                    self.shape.push(((i * 4) as u32, a as f32 / 255.0, 0.0));
                }
            }
        } else {
            let r = d as f32 / 2.0;
            for y in 0..d {
                for x in 0..d {
                    let (cx, cy) = (x as f32 + 0.5 - r, y as f32 + 0.5 - r);
                    let dist = (cx * cx + cy * cy).sqrt();
                    let cover = (r - dist + 0.5).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        let ring = (dist - (r - RING_WIDTH)).clamp(0.0, 1.0) * RING_ALPHA;
                        self.shape.push((((y * d + x) * 4) as u32, cover, ring));
                    }
                }
            }
        }
        self.shape_key = (d, portrait);
    }

    fn build_taps(&mut self, w: usize, h: usize, d: usize, portrait: bool) {
        if self.key == Some((w, h, d, portrait)) {
            return;
        }
        self.build_shape(d, portrait);
        let (ox, oy, side) = crate::overlay::source_square(w, h, portrait);
        let (x0, y0) = (ox as f32, oy as f32);
        let scale = side as f32 / d as f32;
        self.taps.clear();
        for &(out, cover, ring) in &self.shape {
            let p = out as usize / 4;
            let (x, y) = (p % d, p / d);
            // Mirrored: the bubble's left shows the picture's right.
            let sx = x0 + (d as f32 - (x as f32 + 0.5)) * scale - 0.5;
            let sy = y0 + (y as f32 + 0.5) * scale - 0.5;
            // Beyond the picture (a silhouette's room) stays see-through.
            if sx < -0.5 || sy < -0.5 || sx > w as f32 - 0.5 || sy > h as f32 - 0.5 {
                continue;
            }
            let (sx, sy) = (sx.clamp(0.0, (w - 1) as f32), sy.clamp(0.0, (h - 1) as f32));
            let (xi, yi) = (sx.floor() as usize, sy.floor() as usize);
            let (x1, y1) = ((xi + 1).min(w - 1), (yi + 1).min(h - 1));
            let at = |px: usize, py: usize| ((py * w + px) * 4) as u32;
            self.taps.push(Tap {
                out,
                i00: at(xi, yi),
                i01: at(x1, yi),
                i10: at(xi, y1),
                i11: at(x1, y1),
                tx: sx - xi as f32,
                ty: sy - yi as f32,
                cover,
                ring,
            });
        }
        self.key = Some((w, h, d, portrait));
    }

    /// Renders into `out` (resized to `d × d × 4`).
    pub fn render(&mut self, src: Option<Source>, d: usize, out: &mut Vec<u8>) {
        out.clear();
        out.resize(d * d * 4, 0);
        if d == 0 {
            return;
        }
        let src = src.filter(|s| s.width >= 2 && s.height >= 2 && s.bgra.len() >= s.width * s.height * 4);
        let put = |out: &mut [u8], at: usize, bgr: [f32; 3], cover: f32, ring: f32| {
            for (k, c) in bgr.iter().enumerate() {
                let c = c * (1.0 - ring) + 255.0 * ring;
                out[at + k] = (c * cover).round().clamp(0.0, 255.0) as u8;
            }
            out[at + 3] = (cover * 255.0).round() as u8;
        };
        match src {
            Some(s) => {
                self.build_taps(s.width, s.height, d, s.cutout);
                let px = s.bgra;
                for t in &self.taps {
                    let mut bgra = [0f32; 4];
                    let channels = if s.cutout { 4 } else { 3 };
                    for (c, v) in bgra.iter_mut().enumerate().take(channels) {
                        let g = |i: u32| f32::from(px[i as usize + c]);
                        let top = g(t.i00) + (g(t.i01) - g(t.i00)) * t.tx;
                        let bottom = g(t.i10) + (g(t.i11) - g(t.i10)) * t.tx;
                        *v = top + (bottom - top) * t.ty;
                    }
                    let cover = if s.cutout { t.cover * bgra[3] / 255.0 } else { t.cover };
                    put(out, t.out as usize, [bgra[0], bgra[1], bgra[2]], cover, t.ring);
                }
            }
            None => {
                self.build_shape(d, false);
                for &(at, cover, ring) in &self.shape {
                    put(out, at as usize, PLACEHOLDER.map(f32::from), cover, ring);
                }
            }
        }
    }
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
        let img = render(Some(Source { bgra: &pic, width: 64, height: 48, cutout: false }), 100);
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
        let img = render(Some(Source { bgra: &pic, width: w, height: h, cutout: false }), 40);
        // Mirrored: red (picture right) on the bubble's left.
        assert_eq!(px(&img, 40, 10, 20), [0, 0, 255, 255]);
        assert_eq!(px(&img, 40, 30, 20), [255, 0, 0, 255]);
    }

    #[test]
    fn silhouette_is_the_person_alone_in_a_portrait() {
        // The person on the picture's left; mirrored, on the bubble's right.
        let (w, h) = (40, 40);
        let mut pic = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let a = if x < 20 { 255 } else { 0 };
                pic[(y * w + x) * 4..][..4].copy_from_slice(&[10, 20, 200, a]);
            }
        }
        let img = render(Some(Source { bgra: &pic, width: w, height: h, cutout: true }), 40);
        assert_eq!(px(&img, 40, 28, 30), [10, 20, 200, 255], "person, no ring");
        assert_eq!(px(&img, 40, 5, 30)[3], 0, "background gone");
        // Soft sides and bottom: no hard square corner.
        assert!(px(&img, 40, 39, 39)[3] < 40, "bottom corner faded");
        assert!(px(&img, 40, 28, 37)[3] > 200 && px(&img, 40, 28, 39)[3] < 128, "bottom fades softly");
        // Room around the person: the top is above the picture.
        assert_eq!(px(&img, 40, 28, 2)[3], 0);
    }

    #[test]
    fn placeholder_without_a_picture() {
        let img = render(None, 20);
        assert_eq!(px(&img, 20, 10, 10), [0x2a, 0x26, 0x26, 255]);
        // A truncated buffer counts as no picture.
        let img = render(Some(Source { bgra: &[0; 8], width: 4, height: 4, cutout: false }), 20);
        assert_eq!(px(&img, 20, 10, 10), [0x2a, 0x26, 0x26, 255]);
        assert!(render(None, 0).is_empty());
    }
}
