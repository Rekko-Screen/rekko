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
    const C_OFF: i32 = (128 << 18) + (1 << 17);
    let luma = |p: [i32; 3]| -> u8 { ((c.yr * p[0] + c.yg * p[1] + c.yb * p[2] + Y_OFF) >> 16) as u8 };

    for r in (0..rows).step_by(2) {
        let sy = y0 + r;
        let (row0, row1) = y[r * w..(r + 2) * w].split_at_mut(w);
        let uv_row = &mut uv[(r / 2) * w..(r / 2 + 1) * w];
        let fast_rows = sy + 1 < src_h;
        for x in (0..w).step_by(2) {
            let (a, b, d, e) = if fast_rows && x + 1 < src_w {
                let o0 = sy * src_pitch + x * 4;
                let o1 = o0 + src_pitch;
                let s0 = &src[o0..o0 + 8];
                let s1 = &src[o1..o1 + 8];
                (
                    [s0[2] as i32, s0[1] as i32, s0[0] as i32],
                    [s0[6] as i32, s0[5] as i32, s0[4] as i32],
                    [s1[2] as i32, s1[1] as i32, s1[0] as i32],
                    [s1[6] as i32, s1[5] as i32, s1[4] as i32],
                )
            } else {
                (px(x, sy), px(x + 1, sy), px(x, sy + 1), px(x + 1, sy + 1))
            };
            row0[x] = luma(a);
            row0[x + 1] = luma(b);
            row1[x] = luma(d);
            row1[x + 1] = luma(e);
            let sr = a[0] + b[0] + d[0] + e[0];
            let sg = a[1] + b[1] + d[1] + e[1];
            let sb = a[2] + b[2] + d[2] + e[2];
            uv_row[x] = ((c.ur * sr + c.ug * sg + c.ub * sb + C_OFF) >> 18).clamp(16, 240) as u8;
            uv_row[x + 1] = ((c.vr * sr + c.vg * sg + c.vb * sb + C_OFF) >> 18).clamp(16, 240) as u8;
        }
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
    let threads = if w * h >= 1_500_000 {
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
        let (w, h) = (1922, 1082);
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
