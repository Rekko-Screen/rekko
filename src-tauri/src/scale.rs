//! Downscaling BGRA pictures for the resolution presets.
//!
//! Area averaging: every output pixel is the average of the source pixels it
//! covers (with partial weights at its edges). That is the right filter for
//! shrinking screen content: text and thin lines blend smoothly instead of
//! flickering or disappearing the way they do with point or bilinear
//! sampling. The filter is separable (rows, then columns) in fixed point, so
//! it reads each source pixel about once.
//!
//! Platform independent so it can be unit-tested anywhere; used by
//! `mf_writer::FrameReader` between the GPU readback and NV12 conversion.

/// Fixed-point weight precision: weights of one output pixel sum to `1 << W_BITS`.
const W_BITS: u32 = 12;
const W_ONE: u32 = 1 << W_BITS;
/// The horizontal pass keeps `W_BITS - H_SHIFT` fractional bits so the
/// vertical sums fit in 32 bits (255 << 8 times 4096 < 2^32).
const H_SHIFT: u32 = 4;
const FRAC_BITS: u32 = 2 * W_BITS - H_SHIFT;

/// Source pixels and weights for each output pixel along one axis.
#[derive(Debug)]
struct Axis {
    /// First source pixel of output pixel `o`.
    first: Vec<usize>,
    /// Weights of output pixel `o` are `weights[offs[o]..offs[o + 1]]`.
    offs: Vec<usize>,
    weights: Vec<u32>,
}

impl Axis {
    fn new(src: usize, dst: usize) -> Self {
        let s = src as f64 / dst as f64;
        let mut first = Vec::with_capacity(dst);
        let mut offs = Vec::with_capacity(dst + 1);
        let mut weights = Vec::new();
        offs.push(0);
        for o in 0..dst {
            let a = o as f64 * s;
            let b = ((o + 1) as f64 * s).min(src as f64);
            let i0 = (a.floor() as usize).min(src - 1);
            let i1 = (b.ceil() as usize).clamp(i0 + 1, src);
            let start = weights.len();
            for i in i0..i1 {
                let overlap = (b.min(i as f64 + 1.0) - a.max(i as f64)).max(0.0);
                weights.push((overlap / (b - a) * W_ONE as f64).round() as u32);
            }
            // Make the weights sum to exactly one, so flat areas stay exact.
            let taps = &mut weights[start..];
            let sum: u32 = taps.iter().sum();
            let big = (0..taps.len()).max_by_key(|&k| taps[k]).unwrap_or(0);
            taps[big] = (taps[big] + W_ONE).saturating_sub(sum);
            first.push(i0);
            offs.push(weights.len());
        }
        Axis { first, offs, weights }
    }

    fn taps(&self, o: usize) -> impl Iterator<Item = (usize, u32)> + '_ {
        let w = &self.weights[self.offs[o]..self.offs[o + 1]];
        w.iter().enumerate().map(move |(k, &w)| (self.first[o] + k, w))
    }
}

/// Shrinks `src_w × src_h` BGRA pictures to `dst_w × dst_h`. Build it once
/// per size pair and reuse it for every frame.
#[derive(Debug)]
pub struct Scaler {
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    cols: Axis,
    rows: Axis,
}

impl Scaler {
    /// `None` if any size is zero.
    pub fn new(src_w: usize, src_h: usize, dst_w: usize, dst_h: usize) -> Option<Self> {
        if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
            return None;
        }
        Some(Self { src_w, src_h, dst_w, dst_h, cols: Axis::new(src_w, dst_w), rows: Axis::new(src_h, dst_h) })
    }

    /// The sizes this scaler was built for: `(src_w, src_h, dst_w, dst_h)`.
    pub fn sizes(&self) -> (usize, usize, usize, usize) {
        (self.src_w, self.src_h, self.dst_w, self.dst_h)
    }

    /// Scales one picture into `dst` (tightly packed `dst_w × dst_h` BGRA,
    /// alpha 255). `src` holds rows of `pitch` bytes; only its top-left
    /// `valid_w × valid_h` pixels are real, the rest of the `src_w × src_h`
    /// picture counts as black (e.g. a recorded window that got smaller).
    /// Large pictures are split across a few threads.
    pub fn run(&self, src: &[u8], pitch: usize, valid_w: usize, valid_h: usize, dst: &mut [u8]) {
        let (valid_w, valid_h) = (valid_w.min(self.src_w), valid_h.min(self.src_h));
        let dst = &mut dst[..self.dst_w * self.dst_h * 4];
        if valid_w == 0 || valid_h == 0 || src.len() < pitch * (valid_h - 1) + valid_w * 4 {
            for px in dst.chunks_exact_mut(4) {
                px.copy_from_slice(&[0, 0, 0, 255]);
            }
            return;
        }
        let threads = if self.src_w * self.src_h >= 1_500_000 && self.dst_h >= 8 {
            std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 4)
        } else {
            1
        };
        if threads == 1 {
            self.band(src, pitch, valid_w, valid_h, 0, dst);
            return;
        }
        let band = self.dst_h.div_ceil(threads);
        std::thread::scope(|s| {
            for (i, rows) in dst.chunks_mut(band * self.dst_w * 4).enumerate() {
                s.spawn(move || self.band(src, pitch, valid_w, valid_h, i * band, rows));
            }
        });
    }

    /// Output rows from `o0` on, into `out` (whole rows).
    fn band(&self, src: &[u8], pitch: usize, valid_w: usize, valid_h: usize, o0: usize, out: &mut [u8]) {
        let dw = self.dst_w;
        let mut acc = vec![0u32; dw * 3];
        // The last source row scaled horizontally: neighbouring output rows
        // share their edge row, so it is computed once.
        let mut line = vec![0u32; dw * 3];
        let mut line_row: Option<usize> = None;
        for (r, out_row) in out.chunks_exact_mut(dw * 4).enumerate() {
            acc.fill(0);
            for (sy, wy) in self.rows.taps(o0 + r) {
                if sy >= valid_h || wy == 0 {
                    continue; // black
                }
                if line_row != Some(sy) {
                    self.horizontal(&src[sy * pitch..sy * pitch + valid_w * 4], valid_w, &mut line);
                    line_row = Some(sy);
                }
                for (a, &l) in acc.iter_mut().zip(&line) {
                    *a += l * wy;
                }
            }
            const ROUND: u32 = 1 << (FRAC_BITS - 1);
            for (px, a) in out_row.chunks_exact_mut(4).zip(acc.chunks_exact(3)) {
                px[0] = ((a[0] + ROUND) >> FRAC_BITS).min(255) as u8;
                px[1] = ((a[1] + ROUND) >> FRAC_BITS).min(255) as u8;
                px[2] = ((a[2] + ROUND) >> FRAC_BITS).min(255) as u8;
                px[3] = 255;
            }
        }
    }

    /// One source row (`valid_w` real pixels) scaled to `dst_w` pixels of
    /// B, G, R sums with `W_BITS - H_SHIFT` fractional bits.
    fn horizontal(&self, row: &[u8], valid_w: usize, line: &mut [u32]) {
        for (o, l) in line.chunks_exact_mut(3).enumerate() {
            let (mut b, mut g, mut r) = (0u32, 0u32, 0u32);
            for (sx, wx) in self.cols.taps(o) {
                if sx >= valid_w {
                    break; // black from here on
                }
                let p = &row[sx * 4..sx * 4 + 3];
                b += p[0] as u32 * wx;
                g += p[1] as u32 * wx;
                r += p[2] as u32 * wx;
            }
            l[0] = b >> H_SHIFT;
            l[1] = g >> H_SHIFT;
            l[2] = r >> H_SHIFT;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: usize, h: usize, bgr: [u8; 3]) -> Vec<u8> {
        (0..w * h).flat_map(|_| [bgr[0], bgr[1], bgr[2], 255]).collect()
    }

    fn scale(src: &[u8], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
        let mut dst = vec![7u8; dw * dh * 4];
        Scaler::new(sw, sh, dw, dh).unwrap().run(src, sw * 4, sw, sh, &mut dst);
        dst
    }

    #[test]
    fn weights_sum_to_one() {
        for (src, dst) in [(1920, 1280), (1080, 144), (7, 3), (5, 5), (3, 7), (2160, 720)] {
            let a = Axis::new(src, dst);
            for o in 0..dst {
                let sum: u32 = a.taps(o).map(|(_, w)| w).sum();
                assert_eq!(sum, W_ONE, "{src}->{dst} pixel {o}");
                assert!(a.taps(o).all(|(i, _)| i < src));
            }
        }
    }

    #[test]
    fn flat_colours_stay_exact() {
        for bgr in [[0, 0, 0], [255, 255, 255], [12, 200, 99]] {
            let src = flat(1920, 1080, bgr);
            let dst = scale(&src, 1920, 1080, 854, 480);
            assert!(dst.chunks(4).all(|p| p == [bgr[0], bgr[1], bgr[2], 255]), "{bgr:?}");
        }
    }

    #[test]
    fn halving_averages_blocks() {
        // 4×2 source: two 2×2 blocks, 0/100/200/60 and 255/255/0/0 (blue).
        let blues = [0u8, 100, 255, 255, 200, 60, 0, 0];
        let src: Vec<u8> = blues.iter().flat_map(|&b| [b, 0, 0, 255]).collect();
        let dst = scale(&src, 4, 2, 2, 1);
        assert_eq!(dst, [90, 0, 0, 255, 128, 0, 0, 255]);
    }

    #[test]
    fn same_size_is_a_copy() {
        let src: Vec<u8> = (0..6 * 4).flat_map(|i| [i as u8, (i * 3) as u8, (i * 7) as u8, 255]).collect();
        assert_eq!(scale(&src, 6, 4, 6, 4), src);
    }

    #[test]
    fn missing_pixels_are_black() {
        // A 4×4 picture of which only the left 2×4 is real (white).
        let src = flat(4, 4, [255, 255, 255]);
        let mut dst = vec![0u8; 2 * 2 * 4];
        Scaler::new(4, 4, 2, 2).unwrap().run(&src, 16, 2, 4, &mut dst);
        assert_eq!(dst, [255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255]);
        // Nothing real at all.
        Scaler::new(4, 4, 2, 2).unwrap().run(&src, 16, 0, 0, &mut dst);
        assert!(dst.chunks(4).all(|p| p == [0, 0, 0, 255]));
    }

    #[test]
    fn threaded_matches_single() {
        let (sw, sh, dw, dh) = (1922, 1082, 1280, 720);
        let src: Vec<u8> = (0..sw * sh * 4).map(|i| (i * 31 % 251) as u8).collect();
        let s = Scaler::new(sw, sh, dw, dh).unwrap();
        let mut a = vec![0u8; dw * dh * 4];
        s.run(&src, sw * 4, sw, sh, &mut a);
        let mut b = vec![0u8; dw * dh * 4];
        s.band(&src, sw * 4, sw, sh, 0, &mut b);
        assert!(a == b);
        assert_eq!(s.sizes(), (sw, sh, dw, dh));
    }
}
