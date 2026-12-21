//! BGRA → NV12 conversion (BT.601 / BT.709, limited range).
//! Platform independent so it can be unit-tested anywhere.

/// Colour matrix: BT.709 for HD sizes, BT.601 below 720 lines (this matches
/// what players assume when a file carries no colour information).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
}

impl Matrix {
    pub fn for_height(h: u32) -> Self {
        if h >= 720 {
            Matrix::Bt709
        } else {
            Matrix::Bt601
        }
    }
}

/// Fixed-point (16.16) limited-range RGB→YCbCr coefficients.
#[derive(Clone, Copy)]
struct Coeffs {
    yr: i32,
    yg: i32,
    yb: i32,
    ur: i32,
    ug: i32,
    ub: i32,
    vr: i32,
    vg: i32,
    vb: i32,
}

impl Coeffs {
    fn new(m: Matrix) -> Self {
        let (kr, kb) = match m {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
        };
        let kg = 1.0 - kr - kb;
        let ys = 219.0 / 255.0 * 65536.0;
        let cs = 224.0 / 255.0 * 65536.0;
        let r = |v: f64| v.round() as i32;
        Coeffs {
            yr: r(kr * ys),
            yg: r(kg * ys),
            yb: r(kb * ys),
            ur: r(-kr / (2.0 * (1.0 - kb)) * cs),
            ug: r(-kg / (2.0 * (1.0 - kb)) * cs),
            ub: r(0.5 * cs),
            vr: r(0.5 * cs),
            vg: r(-kg / (2.0 * (1.0 - kr)) * cs),
            vb: r(-kb / (2.0 * (1.0 - kr)) * cs),
        }
    }
}

/// The limited-range Y, U and V values of one RGB colour (for drawing
/// shapes and text straight into NV12 frames).
pub fn rgb_to_yuv(m: Matrix, r: u8, g: u8, b: u8) -> [u8; 3] {
    let c = Coeffs::new(m);
    let (r, g, b) = (r as i32, g as i32, b as i32);
    let y = (c.yr * r + c.yg * g + c.yb * b + (16 << 16) + 32768) >> 16;
    let u = (c.ur * r + c.ug * g + c.ub * b + (128 << 16) + 32768) >> 16;
    let v = (c.vr * r + c.vg * g + c.vb * b + (128 << 16) + 32768) >> 16;
    [y.clamp(16, 235) as u8, u.clamp(16, 240) as u8, v.clamp(16, 240) as u8]
}

/// Converts a band of BGRA rows into NV12.
///
/// `src` holds `src_h` rows of `src_pitch` bytes (only `src_w * 4` used);
/// `y` / `uv` are the destination planes for `w × rows` pixels starting at
/// source row `y0`. Pixels outside the source are black. `w`, `rows` and
/// `y0` must be even.
///
/// Colour is kept at half size (NV12), one value for each 2 × 2 block. On
/// text drawn with ClearType, black letters have orange edges on one side
/// and blue edges on the other, which the eye blends back to black on the
/// screen. A plain 2 × 2 average keeps one of the two colours, so letters
/// in the video get orange, brown or blue patches. Where the colours
/// around a block disagree like that (see `CohesiveChroma`), the colour is
/// taken from six columns instead of two, so the two edges cancel out as
/// they do on the screen. Flat areas and coloured text, whose colours
/// agree, keep the plain average.
#[allow(clippy::too_many_arguments)]
fn bgra_to_nv12_band(
    src: &[u8],
    src_pitch: usize,
    src_w: usize,
    src_h: usize,
    y0: usize,
    w: usize,
    y: &mut [u8],
    uv: &mut [u8],
    c: Coeffs,
) {
    let rows = y.len() / w;
    let px = |sx: usize, sy: usize| -> [i32; 3] {
        if sx < src_w && sy < src_h {
            let o = sy * src_pitch + sx * 4;
            let p = &src[o..o + 4];
            [p[2] as i32, p[1] as i32, p[0] as i32]
        } else {
            [0, 0, 0]
        }
    };
    const Y_OFF: i32 = (16 << 16) + 32768;
    let luma = |p: [i32; 3]| -> u8 { ((c.yr * p[0] + c.yg * p[1] + c.yb * p[2] + Y_OFF) >> 16) as u8 };
    // Colour of each column of the row pair (two pixels, 16.16 fixed
    // point, without the 128 offset).
    let mut cu = vec![0i32; w];
    let mut cv = vec![0i32; w];

    for r in (0..rows).step_by(2) {
        let sy = y0 + r;
        let (row0, row1) = y[r * w..(r + 2) * w].split_at_mut(w);
        let uv_row = &mut uv[(r / 2) * w..(r / 2 + 1) * w];
        let fast_rows = sy + 1 < src_h;
        for x in 0..w {
            let (a, d) = if fast_rows && x < src_w {
                let o0 = sy * src_pitch + x * 4;
                let o1 = o0 + src_pitch;
                (
                    [src[o0 + 2] as i32, src[o0 + 1] as i32, src[o0] as i32],
                    [src[o1 + 2] as i32, src[o1 + 1] as i32, src[o1] as i32],
                )
            } else {
                (px(x, sy), px(x, sy + 1))
            };
            row0[x] = luma(a);
            row1[x] = luma(d);
            let (sr, sg, sb) = (a[0] + d[0], a[1] + d[1], a[2] + d[2]);
            cu[x] = c.ur * sr + c.ug * sg + c.ub * sb;
            cv[x] = c.vr * sr + c.vg * sg + c.vb * sb;
        }
        let chroma = CohesiveChroma { cu: &cu, cv: &cv };
        for x in (0..w).step_by(2) {
            let (u, v) = chroma.at(x);
            uv_row[x] = u;
            uv_row[x + 1] = v;
        }
    }
}

/// The colour of 2 × 2 blocks from the colour of the columns of a row pair
/// (see `bgra_to_nv12_band`).
struct CohesiveChroma<'a> {
    cu: &'a [i32],
    cv: &'a [i32],
}

impl CohesiveChroma<'_> {
    /// Weights of the six columns around a block (they sum to 12).
    const WIDE: [i64; 6] = [1, 2, 3, 3, 2, 1];

    /// U and V of the block whose left column is `x` (even).
    fn at(&self, x: usize) -> (u8, u8) {
        let n = self.cu.len();
        let (u2, v2) = (self.cu[x] as i64 + self.cu[x + 1] as i64, self.cv[x] as i64 + self.cv[x + 1] as i64);
        let to = |c: i64| -> u8 {
            let one = 24i64 << 16;
            ((c + 128 * one + one / 2).div_euclid(one)).clamp(16, 240) as u8
        };
        // Both columns alike: part of a flat area or of a wider shape (a
        // colour edge stays sharp).
        if self.cu[x] == self.cu[x + 1] && self.cv[x] == self.cv[x + 1] {
            return (to(u2 * 6), to(v2 * 6));
        }
        let col = |k: usize| -> usize { (x + k).saturating_sub(2).min(n - 1) };
        let (mut u6, mut v6, mut m6) = (0i64, 0i64, 0i64);
        for (k, &wt) in Self::WIDE.iter().enumerate() {
            let (u, v) = (self.cu[col(k)] as i64, self.cv[col(k)] as i64);
            u6 += wt * u;
            v6 += wt * v;
            m6 += wt * (u.abs() + v.abs());
        }
        let agree = u6.abs() + v6.abs();
        // Units of 24 pixels (2 rows × 12): the plain average of the four
        // pixels counts six times.
        let (u, v) = if agree >= m6 {
            // The colours all go the same way (or there is none): the
            // plain average, as for any flat area.
            (u2 * 6, v2 * 6)
        } else {
            // How much they agree (0 to 256). Above 0.9 the plain average,
            // below 0.6 the wide one, faded by how much the colours cancel.
            let coh = agree * 256 / m6.max(1);
            let keep = ((coh - 154) * 256 / 77).clamp(0, 256);
            let fade = (coh * 3 / 2).min(256);
            let wide = |c6: i64| c6 * fade / 256;
            ((keep * u2 * 6 + (256 - keep) * wide(u6)) / 256, (keep * v2 * 6 + (256 - keep) * wide(v6)) / 256)
        };
        (to(u), to(v))
    }
}

/// Converts a BGRA image to NV12 (`w × h`, both even), cropping or padding
/// with black. Large frames are split across a few threads.
#[allow(clippy::too_many_arguments)]
pub fn bgra_to_nv12(
    src: &[u8],
    src_pitch: usize,
    src_w: usize,
    src_h: usize,
    w: usize,
    h: usize,
    dst: &mut [u8],
    m: Matrix,
) {
    let c = Coeffs::new(m);
    let (yp, uvp) = dst[..w * h * 3 / 2].split_at_mut(w * h);
    let threads = if w * h >= 1_000_000 {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 4)
    } else {
        1
    };
    if threads == 1 {
        bgra_to_nv12_band(src, src_pitch, src_w, src_h, 0, w, yp, uvp, c);
        return;
    }
    // Bands of an even number of rows.
    let band = (h / threads + 2) & !1;
    std::thread::scope(|s| {
        for (i, (yb, uvb)) in yp.chunks_mut(band * w).zip(uvp.chunks_mut(band / 2 * w)).enumerate() {
            s.spawn(move || bgra_to_nv12_band(src, src_pitch, src_w, src_h, i * band, w, yb, uvb, c));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bgra(w: usize, h: usize, rgb: [u8; 3]) -> Vec<u8> {
        let mut v = Vec::with_capacity(w * h * 4);
        for _ in 0..w * h {
            v.extend_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
        }
        v
    }

    #[test]
    fn colours_bt709() {
        let (w, h) = (8, 4);
        for (rgb, y, u, v) in [
            ([0, 0, 0], 16, 128, 128),
            ([255, 255, 255], 235, 128, 128),
            ([255, 0, 0], 63, 102, 240),
            ([0, 255, 0], 173, 42, 26),
            ([0, 0, 255], 32, 240, 118),
        ] {
            let src = bgra(w, h, rgb);
            let mut dst = vec![0u8; w * h * 3 / 2];
            bgra_to_nv12(&src, w * 4, w, h, w, h, &mut dst, Matrix::Bt709);
            assert!(dst[..w * h].iter().all(|&p| (p as i32 - y).abs() <= 1), "{rgb:?} Y={}", dst[0]);
            let uv = &dst[w * h..];
            assert!((uv[0] as i32 - u).abs() <= 1, "{rgb:?} U={}", uv[0]);
            assert!((uv[1] as i32 - v).abs() <= 1, "{rgb:?} V={}", uv[1]);
        }
    }

    #[test]
    fn pad_and_crop_and_threads() {
        // Source smaller than output: right/bottom padded with black.
        let src = bgra(3, 3, [255, 255, 255]);
        let mut dst = vec![0u8; 6 * 4 * 3 / 2];
        bgra_to_nv12(&src, 12, 3, 3, 6, 4, &mut dst, Matrix::Bt601);
        assert_eq!(dst[0], 235);
        assert_eq!(dst[5], 16);
        assert_eq!(dst[3 * 6], 16);

        // Large frame (threaded path) matches the single-threaded result.
        let (w, h) = (1602, 902);
        let mut src = vec![0u8; w * h * 4];
        for (i, b) in src.iter_mut().enumerate() {
            *b = (i * 31 % 251) as u8;
        }
        let mut a = vec![0u8; w * h * 3 / 2];
        bgra_to_nv12(&src, w * 4, w, h, w, h, &mut a, Matrix::Bt709);
        let mut b = vec![0u8; w * h * 3 / 2];
        let (yp, uvp) = b.split_at_mut(w * h);
        bgra_to_nv12_band(&src, w * 4, w, h, 0, w, yp, uvp, Coeffs::new(Matrix::Bt709));
        assert!(a == b);
    }

    /// One row of text-like pixels repeated over 2 rows, as BGRA.
    fn row_picture(row: &[[u8; 3]]) -> Vec<u8> {
        let mut v = Vec::new();
        for _ in 0..2 {
            for p in row {
                v.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        v
    }

    fn chroma_of(row: &[[u8; 3]]) -> Vec<(i32, i32)> {
        let w = row.len();
        let src = row_picture(row);
        let mut dst = vec![0u8; w * 2 * 3 / 2];
        bgra_to_nv12(&src, w * 4, w, 2, w, 2, &mut dst, Matrix::Bt709);
        dst[w * 2..].chunks_exact(2).map(|p| (p[0] as i32 - 128, p[1] as i32 - 128)).collect()
    }

    #[test]
    fn cleartype_letters_stay_neutral() {
        // Black strokes with ClearType's orange edge on the left and blue
        // edge on the right, on white, at every position.
        let (bg, orange, black, blue) = ([248, 248, 248], [250, 170, 90], [20, 20, 30], [90, 150, 250]);
        for start in 2..8 {
            let mut row = vec![bg; 24];
            row[start] = orange;
            row[start + 1] = black;
            row[start + 2] = blue;
            let worst = chroma_of(&row).iter().map(|&(u, v)| u.abs().max(v.abs())).max().unwrap();
            assert!(worst <= 8, "stroke at {start}: colour off by {worst}");
        }
    }

    #[test]
    fn coloured_text_and_flat_colours_keep_their_colour() {
        // A blue stroke two pixels wide on white keeps its colour.
        let mut row = vec![[255, 255, 255]; 16];
        row[6] = [30, 90, 210];
        row[7] = [30, 90, 210];
        let blue = rgb_to_yuv(Matrix::Bt709, 30, 90, 210);
        let (u, v) = chroma_of(&row)[3];
        assert!((u - (blue[1] as i32 - 128)).abs() <= 1 && (v - (blue[2] as i32 - 128)).abs() <= 1, "{u},{v}");
        // A colour edge between two flat areas stays where it was.
        let mut row = vec![[220, 40, 40]; 8];
        row.extend(vec![[40, 180, 70]; 8]);
        let got = chroma_of(&row);
        let (red, green) = (rgb_to_yuv(Matrix::Bt709, 220, 40, 40), rgb_to_yuv(Matrix::Bt709, 40, 180, 70));
        assert_eq!(got[3], (red[1] as i32 - 128, red[2] as i32 - 128));
        assert_eq!(got[4], (green[1] as i32 - 128, green[2] as i32 - 128));
    }

    #[test]
    fn rgb_to_yuv_matches_frame_conversion() {
        for m in [Matrix::Bt601, Matrix::Bt709] {
            assert_eq!(rgb_to_yuv(m, 0, 0, 0), [16, 128, 128]);
            assert_eq!(rgb_to_yuv(m, 255, 255, 255), [235, 128, 128]);
            for &(r, g, b) in &[(255u8, 0u8, 0u8), (0, 255, 0), (0, 0, 255), (250, 200, 40), (12, 34, 56)] {
                let src: Vec<u8> = [b, g, r, 255].repeat(4);
                let mut dst = vec![0u8; 6];
                bgra_to_nv12(&src, 8, 2, 2, 2, 2, &mut dst, m);
                let yuv = rgb_to_yuv(m, r, g, b);
                assert_eq!(dst[0], yuv[0]);
                assert!((dst[4] as i32 - yuv[1] as i32).abs() <= 1, "{m:?} {r},{g},{b}: {dst:?} {yuv:?}");
                assert!((dst[5] as i32 - yuv[2] as i32).abs() <= 1, "{m:?} {r},{g},{b}: {dst:?} {yuv:?}");
            }
        }
    }
}
