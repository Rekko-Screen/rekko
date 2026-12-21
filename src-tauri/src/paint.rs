//! Drawing straight into NV12 frames: soft shapes (cursor halo, click
//! ripples, the boxes behind keystrokes and subtitles), text masks, RGBA
//! pictures (the intro logo) and scaled copies of other frames (layouts,
//! automatic zoom, the vertical Shorts copy).
//!
//! Platform independent so it can be unit-tested anywhere. Every shape is
//! anti-aliased from its exact geometry; chroma (one U/V pair per 2 × 2
//! pixels) takes the average coverage of its four pixels.

use crate::nv12::{rgb_to_yuv, Matrix};

/// A colour in the frame's own limited-range YUV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Yuv(pub [u8; 3]);

impl Yuv {
    pub fn rgb(m: Matrix, r: u8, g: u8, b: u8) -> Self {
        Yuv(rgb_to_yuv(m, r, g, b))
    }
}

/// Blends `over` into `base` with `a` in 0..=256.
#[inline]
fn mix(base: u8, over: u8, a: u32) -> u8 {
    let (b, o) = (base as i32, over as i32);
    (b + (((o - b) * a as i32) >> 8)) as u8
}

#[inline]
fn to_a(c: f32) -> u32 {
    (c.clamp(0.0, 1.0) * 256.0) as u32
}

/// An NV12 frame being drawn into.
pub struct Canvas<'a> {
    pub data: &'a mut [u8],
    pub w: usize,
    pub h: usize,
}

impl<'a> Canvas<'a> {
    /// `None` unless `data` holds a whole `w × h` NV12 frame with even sides.
    pub fn new(data: &'a mut [u8], w: usize, h: usize) -> Option<Self> {
        (w >= 2 && h >= 2 && w % 2 == 0 && h % 2 == 0 && data.len() >= w * h * 3 / 2).then_some(Canvas { data, w, h })
    }

    /// Fills the rectangle `x, y, w × h` (clipped; rounded to even edges).
    pub fn fill_rect(&mut self, x: i64, y: i64, w: i64, h: i64, c: Yuv) {
        let x0 = (x.max(0) as usize & !1).min(self.w);
        let y0 = (y.max(0) as usize & !1).min(self.h);
        let x1 = (((x + w).max(0) as usize + 1) & !1).min(self.w);
        let y1 = (((y + h).max(0) as usize + 1) & !1).min(self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let (fw, fh) = (self.w, self.h);
        let (yp, uvp) = self.data[..fw * fh * 3 / 2].split_at_mut(fw * fh);
        for r in y0..y1 {
            yp[r * fw + x0..r * fw + x1].fill(c.0[0]);
        }
        for r in y0 / 2..y1 / 2 {
            for px in uvp[r * fw + x0..r * fw + x1].chunks_exact_mut(2) {
                px[0] = c.0[1];
                px[1] = c.0[2];
            }
        }
    }

    /// Fills the whole frame.
    pub fn clear(&mut self, c: Yuv) {
        let (w, h) = (self.w as i64, self.h as i64);
        self.fill_rect(0, 0, w, h, c);
    }

    /// Blends `c` at `alpha` wherever `cover(x, y)` (0 to 1, at pixel
    /// centres) says, inside the box `x0..x1, y0..y1`.
    pub fn shape(&mut self, bbox: (f32, f32, f32, f32), c: Yuv, alpha: f32, cover: impl Fn(f32, f32) -> f32) {
        if alpha <= 0.0 {
            return;
        }
        let clampx = |v: f32| (v.max(0.0) as usize).min(self.w);
        let clampy = |v: f32| (v.max(0.0) as usize).min(self.h);
        let x0 = clampx(bbox.0.floor()) & !1;
        let y0 = clampy(bbox.1.floor()) & !1;
        let x1 = (clampx(bbox.2.ceil()) + 1).min(self.w) & !1;
        let y1 = (clampy(bbox.3.ceil()) + 1).min(self.h) & !1;
        let fw = self.w;
        let (yp, uvp) = self.data[..self.w * self.h * 3 / 2].split_at_mut(self.w * self.h);
        for by in (y0..y1).step_by(2) {
            for bx in (x0..x1).step_by(2) {
                let mut sum = 0u32;
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let (px, py) = (bx + dx, by + dy);
                    let a = to_a(cover(px as f32 + 0.5, py as f32 + 0.5).clamp(0.0, 1.0) * alpha);
                    if a > 0 {
                        let p = &mut yp[py * fw + px];
                        *p = mix(*p, c.0[0], a);
                    }
                    sum += a;
                }
                if sum > 0 {
                    let a = (sum + 2) / 4;
                    let o = (by / 2) * fw + bx;
                    uvp[o] = mix(uvp[o], c.0[1], a);
                    uvp[o + 1] = mix(uvp[o + 1], c.0[2], a);
                }
            }
        }
    }

    /// A filled circle.
    pub fn disc(&mut self, cx: f32, cy: f32, r: f32, c: Yuv, alpha: f32) {
        if r <= 0.0 {
            return;
        }
        self.shape((cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0), c, alpha, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            r - d + 0.5
        });
    }

    /// A circle outline of `width` pixels centred on radius `r`.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Yuv, alpha: f32) {
        if r <= 0.0 || width <= 0.0 {
            return;
        }
        let o = r + width / 2.0 + 1.0;
        self.shape((cx - o, cy - o, cx + o, cy + o), c, alpha, |x, y| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            width / 2.0 - (d - r).abs() + 0.5
        });
    }

    /// A filled rectangle with round corners of `radius`.
    #[allow(clippy::too_many_arguments)]
    pub fn round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, c: Yuv, alpha: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = radius.clamp(0.0, w.min(h) / 2.0);
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        let (hx, hy) = (w / 2.0 - r, h / 2.0 - r);
        self.shape((x - 1.0, y - 1.0, x + w + 1.0, y + h + 1.0), c, alpha, |px, py| {
            // Signed distance to a rounded box.
            let qx = (px - cx).abs() - hx;
            let qy = (py - cy).abs() - hy;
            let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
            let inside = qx.max(qy).min(0.0);
            0.5 - (outside + inside - r)
        });
    }

    /// Blends an 8-bit coverage mask (`mw × mh`, e.g. text) in colour `c`
    /// with its top-left corner at `x, y` (any position, clipped).
    #[allow(clippy::too_many_arguments)]
    pub fn mask(&mut self, x: i64, y: i64, mask: &[u8], mw: usize, mh: usize, c: Yuv, alpha: f32) {
        if mask.len() < mw * mh || alpha <= 0.0 {
            return;
        }
        let k = to_a(alpha);
        let at = |px: i64, py: i64| -> u32 {
            let (mx, my) = (px - x, py - y);
            if mx < 0 || my < 0 || mx >= mw as i64 || my >= mh as i64 {
                0
            } else {
                (mask[my as usize * mw + mx as usize] as u32 * k + 127) / 255
            }
        };
        self.blend_blocks(x, y, mw, mh, |px, py| (at(px, py), c));
    }

    /// Blends an RGBA picture (`rw × rh`, straight alpha) with its top-left
    /// corner at `x, y`, at `alpha` overall.
    #[allow(clippy::too_many_arguments)]
    pub fn rgba(&mut self, x: i64, y: i64, rgba: &[u8], rw: usize, rh: usize, m: Matrix, alpha: f32) {
        if rgba.len() < rw * rh * 4 || alpha <= 0.0 {
            return;
        }
        let k = to_a(alpha);
        self.blend_blocks(x, y, rw, rh, |px, py| {
            let (mx, my) = (px - x, py - y);
            if mx < 0 || my < 0 || mx >= rw as i64 || my >= rh as i64 {
                return (0, Yuv([16, 128, 128]));
            }
            let o = (my as usize * rw + mx as usize) * 4;
            let p = &rgba[o..o + 4];
            ((p[3] as u32 * k + 127) / 255, Yuv::rgb(m, p[0], p[1], p[2]))
        });
    }

    /// Shared loop of `mask` and `rgba`: `pixel(x, y)` gives the coverage
    /// (0..=256) and colour of each frame pixel in the box.
    fn blend_blocks(&mut self, x: i64, y: i64, bw: usize, bh: usize, pixel: impl Fn(i64, i64) -> (u32, Yuv)) {
        let x0 = (x.max(0) as usize & !1).min(self.w);
        let y0 = (y.max(0) as usize & !1).min(self.h);
        let x1 = (((x + bw as i64).max(0) as usize + 1) & !1).min(self.w);
        let y1 = (((y + bh as i64).max(0) as usize + 1) & !1).min(self.h);
        let fw = self.w;
        let (yp, uvp) = self.data[..self.w * self.h * 3 / 2].split_at_mut(self.w * self.h);
        for by in (y0..y1).step_by(2) {
            for bx in (x0..x1).step_by(2) {
                let (mut sa, mut su, mut sv) = (0u32, 0u32, 0u32);
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let (px, py) = (bx + dx, by + dy);
                    let (a, c) = pixel(px as i64, py as i64);
                    if a > 0 {
                        let p = &mut yp[py * fw + px];
                        *p = mix(*p, c.0[0], a);
                        sa += a;
                        su += a * c.0[1] as u32;
                        sv += a * c.0[2] as u32;
                    }
                }
                if sa > 0 {
                    let o = (by / 2) * fw + bx;
                    let a = (sa + 2) / 4;
                    uvp[o] = mix(uvp[o], ((su + sa / 2) / sa) as u8, a);
                    uvp[o + 1] = mix(uvp[o + 1], ((sv + sa / 2) / sa) as u8, a);
                }
            }
        }
    }

    /// Draws the part `crop` (x, y, width, height in source pixels) of the
    /// NV12 frame `src` (`sw × sh`) into the box `dx, dy, dw × dh` of this
    /// frame (even values), with bilinear filtering. `mirror` flips it left
    /// to right. Parts of the box outside this frame are skipped.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame(
        &mut self,
        src: &[u8],
        sw: usize,
        sh: usize,
        crop: (f32, f32, f32, f32),
        dx: usize,
        dy: usize,
        dw: usize,
        dh: usize,
        mirror: bool,
    ) {
        if sw < 2 || sh < 2 || src.len() < sw * sh * 3 / 2 || dw < 2 || dh < 2 || crop.2 <= 0.0 || crop.3 <= 0.0 {
            return;
        }
        // Shrinking a lot: halve the source first so no pixel is skipped.
        if crop.2 / dw as f32 > 2.0 && crop.3 / dh as f32 > 2.0 && sw >= 4 && sh >= 4 {
            let (half, hw, hh) = halve(src, sw, sh);
            let c = (crop.0 / 2.0, crop.1 / 2.0, crop.2 / 2.0, crop.3 / 2.0);
            return self.draw_frame(&half, hw, hh, c, dx, dy, dw, dh, mirror);
        }
        let (dx, dy) = (dx & !1, dy & !1);
        if dx >= self.w || dy >= self.h {
            return;
        }
        let vw = (dw & !1).min(self.w - dx);
        let vh = (dh & !1).min(self.h - dy);
        let fw = self.w;
        let (yp, uvp) = self.data[..self.w * self.h * 3 / 2].split_at_mut(self.w * self.h);
        let (sy, suv) = src[..sw * sh * 3 / 2].split_at(sw * sh);

        // Luma, then chroma at half resolution (pairs of U and V).
        let ytab = Taps::new(crop.0, crop.2, sw, dw, vw, mirror);
        let yrows = Taps::new(crop.1, crop.3, sh, dh, vh, false);
        scale_plane(sy, sw, 1, &ytab, &yrows, &mut yp[dy * fw..(dy + vh) * fw], fw, dx);
        let ctab = Taps::new(crop.0 / 2.0, crop.2 / 2.0, sw / 2, dw / 2, vw / 2, mirror);
        let crows = Taps::new(crop.1 / 2.0, crop.3 / 2.0, sh / 2, dh / 2, vh / 2, false);
        scale_plane(suv, sw, 2, &ctab, &crows, &mut uvp[dy / 2 * fw..(dy + vh) / 2 * fw], fw, dx);
    }

    /// Like `draw_frame`, but a part shown bigger than it was is enlarged
    /// with a sharper filter and made a little crisper, so text stays
    /// readable in a zoom. Shrinking works as in `draw_frame`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame_sharp(
        &mut self,
        src: &[u8],
        sw: usize,
        sh: usize,
        crop: (f32, f32, f32, f32),
        dx: usize,
        dy: usize,
        dw: usize,
        dh: usize,
        mirror: bool,
    ) {
        let enlarge = dw as f32 / crop.2.max(1e-3);
        if enlarge < 1.05 || sw < 4 || sh < 4 || src.len() < sw * sh * 3 / 2 || dw < 2 || dh < 2 {
            return self.draw_frame(src, sw, sh, crop, dx, dy, dw, dh, mirror);
        }
        let (dx, dy) = (dx & !1, dy & !1);
        if dx >= self.w || dy >= self.h {
            return;
        }
        let vw = (dw & !1).min(self.w - dx);
        let vh = (dh & !1).min(self.h - dy);
        let fw = self.w;
        let (yp, uvp) = self.data[..self.w * self.h * 3 / 2].split_at_mut(self.w * self.h);
        let (sy, suv) = src[..sw * sh * 3 / 2].split_at(sw * sh);
        let cols = cubic_taps(crop.0, crop.2, sw, dw, vw, mirror);
        let rows = cubic_taps(crop.1, crop.3, sh, dh, vh, false);
        // Crisper the more it is enlarged, never harsh: stronger sharpening
        // draws light and dark halos around letters.
        let amount = ((enlarge - 1.0) * 0.25).clamp(0.0, 0.3);
        scale_luma_sharp(sy, sw, &cols, &rows, &mut yp[dy * fw..(dy + vh) * fw], fw, dx, amount);
        let ctab = Taps::new(crop.0 / 2.0, crop.2 / 2.0, sw / 2, dw / 2, vw / 2, mirror);
        let crows = Taps::new(crop.1 / 2.0, crop.3 / 2.0, sh / 2, dh / 2, vh / 2, false);
        scale_plane(suv, sw, 2, &ctab, &crows, &mut uvp[dy / 2 * fw..(dy + vh) / 2 * fw], fw, dx);
    }
}

/// Bilinear sample positions along one axis: for output index `o`, the two
/// source indices and the weight (0..=256) of the second.
struct Taps {
    i0: Vec<u32>,
    i1: Vec<u32>,
    f: Vec<u32>,
}

impl Taps {
    /// `start, len`: the source span; `n`: the full output length the span
    /// maps onto; only the first `visible` outputs are computed.
    fn new(start: f32, len: f32, src_len: usize, n: usize, visible: usize, mirror: bool) -> Self {
        let last = src_len.saturating_sub(1) as f32;
        let step = len / n.max(1) as f32;
        let mut t = Taps { i0: Vec::with_capacity(visible), i1: Vec::with_capacity(visible), f: Vec::with_capacity(visible) };
        for o in 0..visible {
            let k = if mirror { n - 1 - o } else { o };
            let s = (start + (k as f32 + 0.5) * step - 0.5).clamp(0.0, last);
            let i0 = s.floor();
            let f = ((s - i0) * 256.0) as u32;
            let i0 = i0 as u32;
            t.i0.push(i0);
            t.i1.push((i0 + 1).min(last as u32));
            t.f.push(f);
        }
        t
    }
}

/// Catmull-Rom weights for a sample `t` (0 to 1) past the second of four
/// pixels: sharp edges without the ringing of stronger filters.
fn catmull_rom(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        0.5 * (-t3 + 2.0 * t2 - t),
        0.5 * (3.0 * t3 - 5.0 * t2 + 2.0),
        0.5 * (-3.0 * t3 + 4.0 * t2 + t),
        0.5 * (t3 - t2),
    ]
}

/// The four source pixels and their weights for each output pixel.
fn cubic_taps(start: f32, len: f32, src_len: usize, n: usize, visible: usize, mirror: bool) -> Vec<([u32; 4], [f32; 4])> {
    let last = src_len.saturating_sub(1) as i64;
    let step = len / n.max(1) as f32;
    (0..visible)
        .map(|o| {
            let k = if mirror { n - 1 - o } else { o };
            let s = (start + (k as f32 + 0.5) * step - 0.5).clamp(0.0, last as f32);
            let i = s.floor() as i64;
            let idx = [i - 1, i, i + 1, i + 2].map(|v| v.clamp(0, last) as u32);
            (idx, catmull_rom(s - i as f32))
        })
        .collect()
}

/// Luma of `src` (`sw` wide) scaled up with Catmull-Rom, then made a
/// little crisper (`amount` of unsharp masking), into `dst` rows (`dp` apart)
/// from column `dx`.
#[allow(clippy::too_many_arguments)]
fn scale_luma_sharp(src: &[u8], sw: usize, cols: &[([u32; 4], [f32; 4])], rows: &[([u32; 4], [f32; 4])], dst: &mut [u8], dp: usize, dx: usize, amount: f32) {
    let (vw, vh) = (cols.len(), rows.len());
    if vw == 0 || vh == 0 {
        return;
    }
    let r0 = rows.iter().map(|r| r.0[0]).min().unwrap_or(0) as usize;
    let r1 = rows.iter().map(|r| r.0[3]).max().unwrap_or(0) as usize;
    // Rows across, once each.
    let mut across = vec![0f32; (r1 - r0 + 1) * vw];
    for (ry, line) in across.chunks_exact_mut(vw).enumerate() {
        let row = &src[(r0 + ry) * sw..(r0 + ry + 1) * sw];
        for (o, (idx, wt)) in cols.iter().enumerate() {
            line[o] = row[idx[0] as usize] as f32 * wt[0]
                + row[idx[1] as usize] as f32 * wt[1]
                + row[idx[2] as usize] as f32 * wt[2]
                + row[idx[3] as usize] as f32 * wt[3];
        }
    }
    // Then down.
    let mut out = vec![0u8; vw * vh];
    for (y, (idx, wt)) in rows.iter().enumerate() {
        let lines = idx.map(|i| &across[(i as usize - r0) * vw..(i as usize - r0 + 1) * vw]);
        for x in 0..vw {
            let v = lines[0][x] * wt[0] + lines[1][x] * wt[1] + lines[2][x] * wt[2] + lines[3][x] * wt[3];
            out[y * vw + x] = v.round().clamp(0.0, 255.0) as u8;
        }
    }
    // Unsharp mask on a 3 × 3 average.
    let amount = amount.clamp(0.0, 1.0);
    for y in 0..vh {
        let line = &mut dst[y * dp + dx..y * dp + dx + vw];
        if amount <= 0.0 || y == 0 || y + 1 == vh {
            line.copy_from_slice(&out[y * vw..(y + 1) * vw]);
            continue;
        }
        for x in 0..vw {
            let v = out[y * vw + x] as f32;
            if x == 0 || x + 1 == vw {
                line[x] = v as u8;
                continue;
            }
            let mut sum = 0u32;
            for yy in y - 1..=y + 1 {
                for xx in x - 1..=x + 1 {
                    sum += out[yy * vw + xx] as u32;
                }
            }
            let blur = sum as f32 / 9.0;
            line[x] = (v + (v - blur) * amount).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Scales one plane. `ch`: 1 for luma, 2 for interleaved chroma (then the
/// column taps count pairs). `dst` holds the destination rows (pitch `dp`),
/// written from byte column `dx`.
#[allow(clippy::too_many_arguments)]
fn scale_plane(src: &[u8], sp: usize, ch: usize, cols: &Taps, rows: &Taps, dst: &mut [u8], dp: usize, dx: usize) {
    let width = cols.i0.len() * ch;
    let row = |r: usize, out: &mut [u8]| {
        let (a, b, fy) = (rows.i0[r] as usize * sp, rows.i1[r] as usize * sp, rows.f[r]);
        let (ra, rb) = (&src[a..a + sp], &src[b..b + sp]);
        for (o, px) in out[..width].chunks_exact_mut(ch).enumerate() {
            let (x0, x1, fx) = (cols.i0[o] as usize * ch, cols.i1[o] as usize * ch, cols.f[o]);
            for c in 0..ch {
                let top = ra[x0 + c] as u32 * (256 - fx) + ra[x1 + c] as u32 * fx;
                let bot = rb[x0 + c] as u32 * (256 - fx) + rb[x1 + c] as u32 * fx;
                px[c] = ((top * (256 - fy) + bot * fy + (1 << 15)) >> 16) as u8;
            }
        }
    };
    let n = rows.i0.len();
    let threads = if width * n >= 400_000 { std::thread::available_parallelism().map_or(1, |p| p.get()).min(4) } else { 1 };
    if threads <= 1 {
        for (r, line) in dst.chunks_mut(dp).take(n).enumerate() {
            row(r, &mut line[dx..]);
        }
        return;
    }
    let band = n.div_ceil(threads);
    std::thread::scope(|s| {
        for (b, chunk) in dst.chunks_mut(band * dp).enumerate() {
            let row = &row;
            s.spawn(move || {
                for (i, line) in chunk.chunks_mut(dp).enumerate() {
                    let r = b * band + i;
                    if r < n {
                        row(r, &mut line[dx..]);
                    }
                }
            });
        }
    });
}

/// The frame at half size (2 × 2 box average), with even sides.
pub fn halve(src: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (hw, hh) = ((w / 2) & !1, (h / 2) & !1);
    let mut out = vec![0u8; hw * hh * 3 / 2];
    let (sy, suv) = src.split_at(w * h);
    let (dy, duv) = out.split_at_mut(hw * hh);
    for y in 0..hh {
        for x in 0..hw {
            let (a, b) = ((2 * y) * w + 2 * x, (2 * y + 1) * w + 2 * x);
            dy[y * hw + x] = ((sy[a] as u32 + sy[a + 1] as u32 + sy[b] as u32 + sy[b + 1] as u32 + 2) / 4) as u8;
        }
    }
    for y in 0..hh / 2 {
        for x in 0..hw / 2 {
            for c in 0..2 {
                let (a, b) = ((2 * y) * w + 4 * x + c, (2 * y + 1) * w + 4 * x + c);
                duv[y * hw + 2 * x + c] =
                    ((suv[a] as u32 + suv[a + 2] as u32 + suv[b] as u32 + suv[b + 2] as u32 + 2) / 4) as u8;
            }
        }
    }
    (out, hw, hh)
}

/// The part of a `sw × sh` picture that fills a `dw × dh` box without bars
/// (centred, cut at the sides or top and bottom): x, y, width, height.
pub fn cover_crop(sw: usize, sh: usize, dw: usize, dh: usize) -> (f32, f32, f32, f32) {
    let (sw, sh, dw, dh) = (sw as f32, sh as f32, dw.max(1) as f32, dh.max(1) as f32);
    if sw / sh > dw / dh {
        let w = sh * dw / dh;
        ((sw - w) / 2.0, 0.0, w, sh)
    } else {
        let h = sw * dh / dw;
        (0.0, (sh - h) / 2.0, sw, h)
    }
}

/// The box (x, y, width, height; even values) a `sw × sh` picture takes when
/// it is fitted whole into `bw × bh` at `bx, by`, centred.
pub fn fit_box(sw: usize, sh: usize, bx: usize, by: usize, bw: usize, bh: usize) -> (usize, usize, usize, usize) {
    if sw == 0 || sh == 0 {
        return (bx, by, 0, 0);
    }
    let scale = (bw as f64 / sw as f64).min(bh as f64 / sh as f64);
    let w = ((sw as f64 * scale) as usize & !1).min(bw);
    let h = ((sh as f64 * scale) as usize & !1).min(bh);
    (bx + (((bw - w) / 2) & !1), by + (((bh - h) / 2) & !1), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: Yuv = Yuv([16, 128, 128]);
    const WHITE: Yuv = Yuv([235, 128, 128]);

    fn frame(w: usize, h: usize, c: Yuv) -> Vec<u8> {
        let mut f = vec![0u8; w * h * 3 / 2];
        Canvas::new(&mut f, w, h).unwrap().clear(c);
        f
    }

    fn y(f: &[u8], w: usize, x: usize, yy: usize) -> u8 {
        f[yy * w + x]
    }

    #[test]
    fn rejects_odd_or_short_frames() {
        let mut f = vec![0u8; 10];
        assert!(Canvas::new(&mut f, 4, 4).is_none());
        let mut f = vec![0u8; 100];
        assert!(Canvas::new(&mut f, 3, 4).is_none());
        assert!(Canvas::new(&mut f, 4, 4).is_some());
    }

    #[test]
    fn fill_rect_clips_and_sets_both_planes() {
        let (w, h) = (16, 8);
        let mut f = frame(w, h, BLACK);
        let red = Yuv::rgb(Matrix::Bt601, 255, 0, 0);
        Canvas::new(&mut f, w, h).unwrap().fill_rect(-4, 2, 10, 100, red);
        assert_eq!(y(&f, w, 0, 2), red.0[0]);
        assert_eq!(y(&f, w, 5, 7), red.0[0]);
        assert_eq!(y(&f, w, 6, 7), 16);
        assert_eq!(y(&f, w, 0, 1), 16);
        let uv = &f[w * h..];
        assert_eq!(&uv[w..w + 2], &red.0[1..]);
        assert_eq!(&uv[0..2], &[128, 128]);
    }

    #[test]
    fn disc_is_solid_inside_soft_at_edge_and_absent_outside() {
        let (w, h) = (40, 40);
        let mut f = frame(w, h, BLACK);
        Canvas::new(&mut f, w, h).unwrap().disc(20.0, 20.0, 10.5, WHITE, 1.0);
        assert_eq!(y(&f, w, 20, 20), 235);
        assert_eq!(y(&f, w, 12, 20), 235);
        assert_eq!(y(&f, w, 20, 33), 16);
        assert_eq!(y(&f, w, 2, 2), 16);
        let edge = y(&f, w, 30, 20); // pixel centre 30.5: half covered
        assert!(edge > 60 && edge < 190, "{edge}");
        // Half alpha: half way between black and white.
        let mut g = frame(w, h, BLACK);
        Canvas::new(&mut g, w, h).unwrap().disc(20.0, 20.0, 10.0, WHITE, 0.5);
        let mid = y(&g, w, 20, 20);
        assert!((mid as i32 - 125).abs() <= 2, "{mid}");
    }

    #[test]
    fn ring_leaves_its_centre_alone() {
        let (w, h) = (40, 40);
        let mut f = frame(w, h, BLACK);
        Canvas::new(&mut f, w, h).unwrap().ring(20.0, 20.0, 12.0, 3.0, WHITE, 1.0);
        assert_eq!(y(&f, w, 20, 20), 16);
        assert_eq!(y(&f, w, 32, 20), 235);
        assert_eq!(y(&f, w, 38, 20), 16);
    }

    #[test]
    fn round_rect_has_round_corners() {
        let (w, h) = (60, 40);
        let mut f = frame(w, h, BLACK);
        Canvas::new(&mut f, w, h).unwrap().round_rect(10.0, 10.0, 40.0, 20.0, 8.0, WHITE, 1.0);
        assert_eq!(y(&f, w, 30, 20), 235);
        assert_eq!(y(&f, w, 10, 20), 235);
        assert_eq!(y(&f, w, 10, 10), 16); // the very corner is cut off
        assert_eq!(y(&f, w, 9, 20), 16);
    }

    #[test]
    fn shapes_clip_at_frame_edges() {
        let (w, h) = (20, 20);
        let mut f = frame(w, h, BLACK);
        let mut c = Canvas::new(&mut f, w, h).unwrap();
        c.disc(-5.0, -5.0, 30.0, WHITE, 1.0);
        c.round_rect(15.0, 15.0, 100.0, 100.0, 4.0, WHITE, 1.0);
        c.mask(18, 18, &[255; 16], 4, 4, WHITE, 1.0);
        c.rgba(-3, -3, &[255; 64], 4, 4, Matrix::Bt601, 1.0);
        assert_eq!(y(&f, w, 0, 0), 235);
    }

    #[test]
    fn mask_blends_its_coverage() {
        let (w, h) = (8, 8);
        let mut f = frame(w, h, BLACK);
        let mask = [255, 0, 128, 255];
        Canvas::new(&mut f, w, h).unwrap().mask(3, 3, &mask, 2, 2, WHITE, 1.0);
        assert_eq!(y(&f, w, 3, 3), 235);
        assert_eq!(y(&f, w, 4, 3), 16);
        assert!((y(&f, w, 3, 4) as i32 - 126).abs() <= 2);
        assert_eq!(y(&f, w, 2, 3), 16);
    }

    #[test]
    fn rgba_uses_colour_and_alpha() {
        let (w, h) = (8, 8);
        let mut f = frame(w, h, BLACK);
        let red = Yuv::rgb(Matrix::Bt709, 255, 0, 0);
        let pic = [255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255, 255, 0, 0, 255];
        Canvas::new(&mut f, w, h).unwrap().rgba(2, 2, &pic, 2, 2, Matrix::Bt709, 1.0);
        assert_eq!(y(&f, w, 2, 2), red.0[0]);
        assert_eq!(&f[w * h + w..w * h + w + 4], &[128, 128, red.0[1], red.0[2]]);
        // Transparent pictures change nothing.
        let mut g = frame(w, h, BLACK);
        Canvas::new(&mut g, w, h).unwrap().rgba(2, 2, &[255, 255, 255, 0].repeat(4), 2, 2, Matrix::Bt709, 1.0);
        assert_eq!(g, frame(w, h, BLACK));
    }

    /// A frame whose luma is its column number and chroma its row number.
    fn ramp(w: usize, h: usize) -> Vec<u8> {
        let mut f = vec![0u8; w * h * 3 / 2];
        for yy in 0..h {
            for x in 0..w {
                f[yy * w + x] = (x % 256) as u8;
            }
        }
        for yy in 0..h / 2 {
            for x in 0..w {
                f[w * h + yy * w + x] = (yy % 256) as u8;
            }
        }
        f
    }

    #[test]
    fn draw_frame_copies_at_same_size() {
        let (w, h) = (64, 32);
        let src = ramp(w, h);
        let mut dst = frame(w, h, BLACK);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, w, h, false);
        assert_eq!(dst, src);
    }

    #[test]
    fn draw_frame_mirrors() {
        let (w, h) = (64, 32);
        let src = ramp(w, h);
        let mut dst = frame(w, h, BLACK);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, w, h, true);
        assert_eq!(y(&dst, w, 0, 5), 63);
        assert_eq!(y(&dst, w, 63, 5), 0);
    }

    #[test]
    fn draw_frame_zooms_into_a_crop() {
        let (w, h) = (64, 32);
        let src = ramp(w, h);
        let mut dst = frame(w, h, BLACK);
        // The middle half, twice as big: luma goes 16..48 across the frame.
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, w, h, (16.0, 8.0, 32.0, 16.0), 0, 0, w, h, false);
        assert!((y(&dst, w, 0, 0) as i32 - 16).abs() <= 1);
        assert!((y(&dst, w, 32, 10) as i32 - 32).abs() <= 1);
        assert!((y(&dst, w, 63, 31) as i32 - 47).abs() <= 1);
        // Chroma rows: the crop starts at chroma row 4.
        assert!((dst[w * h] as i32 - 4).abs() <= 1);
    }

    #[test]
    fn draw_frame_into_a_box_leaves_the_rest() {
        let (w, h) = (64, 32);
        let src = frame(16, 16, WHITE);
        let mut dst = frame(w, h, BLACK);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, 16, 16, (0.0, 0.0, 16.0, 16.0), 10, 4, 20, 20, false);
        assert_eq!(y(&dst, w, 10, 4), 235);
        assert_eq!(y(&dst, w, 29, 23), 235);
        assert_eq!(y(&dst, w, 30, 23), 16);
        assert_eq!(y(&dst, w, 9, 4), 16);
        assert_eq!(y(&dst, w, 10, 24), 16);
    }

    #[test]
    fn draw_frame_clips_boxes_past_the_edge() {
        let (w, h) = (32, 32);
        let src = frame(16, 16, WHITE);
        let mut dst = frame(w, h, BLACK);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, 16, 16, (0.0, 0.0, 16.0, 16.0), 24, 24, 40, 40, false);
        assert_eq!(y(&dst, w, 31, 31), 235);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, 16, 16, (0.0, 0.0, 16.0, 16.0), 40, 40, 4, 4, false);
    }

    #[test]
    fn draw_frame_shrinks_smoothly() {
        // Fine stripes shrunk 8× average to grey instead of aliasing.
        let (w, h) = (256, 64);
        let mut src = frame(w, h, BLACK);
        for yy in 0..h {
            for x in (0..w).step_by(2) {
                src[yy * w + x] = 235;
            }
        }
        let mut dst = frame(32, 8, BLACK);
        Canvas::new(&mut dst, 32, 8).unwrap().draw_frame(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, 32, 8, false);
        for x in 0..32 {
            let v = y(&dst, 32, x, 4) as i32;
            assert!((v - 125).abs() <= 3, "{v}");
        }
    }

    #[test]
    fn big_frames_use_threads_and_match() {
        let (w, h) = (1280, 720);
        let src = ramp(w, h);
        let mut dst = frame(w, h, BLACK);
        Canvas::new(&mut dst, w, h).unwrap().draw_frame(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, w, h, false);
        assert_eq!(dst, src);
    }

    #[test]
    fn cover_and_fit() {
        assert_eq!(cover_crop(640, 480, 100, 100), (80.0, 0.0, 480.0, 480.0));
        assert_eq!(cover_crop(640, 480, 640, 240), (0.0, 120.0, 640.0, 240.0));
        assert_eq!(fit_box(1920, 1080, 0, 0, 1280, 1080), (0, 180, 1280, 720));
        assert_eq!(fit_box(1080, 1920, 100, 0, 400, 400), (188, 0, 224, 400));
        assert_eq!(fit_box(0, 10, 4, 4, 10, 10), (4, 4, 0, 0));
    }

    #[test]
    fn sharp_zoom_keeps_edges_crisper() {
        // A hard black/white edge in the middle, enlarged 3 times.
        let (w, h) = (64, 32);
        let mut src = frame(w, h, BLACK);
        for y in 0..h {
            for x in w / 2..w {
                src[y * w + x] = 235;
            }
        }
        let crop = (24.0, 8.0, 16.0, 16.0);
        let mut soft = frame(48, 48, BLACK);
        Canvas::new(&mut soft, 48, 48).unwrap().draw_frame(&src, w, h, crop, 0, 0, 48, 48, false);
        let mut sharp = frame(48, 48, BLACK);
        Canvas::new(&mut sharp, 48, 48).unwrap().draw_frame_sharp(&src, w, h, crop, 0, 0, 48, 48, false);
        // The edge is steeper: a bigger step between neighbours.
        let step = |f: &[u8]| (1..48).map(|x| f[24 * 48 + x].abs_diff(f[24 * 48 + x - 1])).max().unwrap();
        assert!(step(&sharp) > step(&soft), "{} {}", step(&sharp), step(&soft));
        // Flat areas stay flat.
        assert_eq!(y(&sharp, 48, 2, 24), y(&soft, 48, 2, 24));
        assert_eq!(y(&sharp, 48, 45, 24), 235);
        // Not enlarged: the same as draw_frame.
        let mut a = frame(w, h, BLACK);
        let mut b = frame(w, h, BLACK);
        Canvas::new(&mut a, w, h).unwrap().draw_frame(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, w, h, false);
        Canvas::new(&mut b, w, h).unwrap().draw_frame_sharp(&src, w, h, (0.0, 0.0, w as f32, h as f32), 0, 0, w, h, false);
        assert_eq!(a, b);
    }

}
