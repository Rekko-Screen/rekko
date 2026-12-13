//! Small camera preview frames for the UI (pure code, tested on any OS).
//!
//! A frame is a 12-byte header (width, height, frame id; each u32
//! little-endian) followed by `width * height` RGBA pixels, top-down. The UI
//! parses it in `src/cameraFrame.ts`.

/// Bytes before the pixels.
pub const HEADER_BYTES: usize = 12;

/// Size of a preview of a `w × h` picture that fits in `max_w × max_h`,
/// keeping the aspect ratio. Never upscales; never returns a zero side.
pub fn preview_size(w: usize, h: usize, max_w: usize, max_h: usize) -> (usize, usize) {
    if w == 0 || h == 0 {
        return (0, 0);
    }
    let (max_w, max_h) = (max_w.max(1), max_h.max(1));
    if w <= max_w && h <= max_h {
        return (w, h);
    }
    // Scale by the tighter of the two limits.
    if w * max_h >= h * max_w {
        (max_w, (h * max_w / w).max(1))
    } else {
        ((w * max_h / h).max(1), max_h)
    }
}

/// Encodes a BGRA picture (`pitch` bytes per row, top-down) as a preview
/// frame no larger than `max_w × max_h`, downscaled with a box filter.
/// Returns `None` when the picture is empty or `bgra` is too short.
pub fn encode(bgra: &[u8], pitch: usize, w: usize, h: usize, max_w: usize, max_h: usize, id: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || pitch < w * 4 || bgra.len() < pitch * (h - 1) + w * 4 {
        return None;
    }
    let (dw, dh) = preview_size(w, h, max_w, max_h);
    let mut out = Vec::with_capacity(HEADER_BYTES + dw * dh * 4);
    out.extend_from_slice(&(dw as u32).to_le_bytes());
    out.extend_from_slice(&(dh as u32).to_le_bytes());
    out.extend_from_slice(&id.to_le_bytes());

    // Source span [a, b) covered by output index `i` of `n` over `len`.
    let span = |i: usize, n: usize, len: usize| {
        let a = i * len / n;
        let b = ((i + 1) * len / n).max(a + 1).min(len);
        (a, b)
    };
    let xs: Vec<(usize, usize)> = (0..dw).map(|x| span(x, dw, w)).collect();
    for oy in 0..dh {
        let (y0, y1) = span(oy, dh, h);
        for &(x0, x1) in &xs {
            let (mut b, mut g, mut r) = (0u32, 0u32, 0u32);
            for y in y0..y1 {
                let row = &bgra[y * pitch + x0 * 4..y * pitch + x1 * 4];
                for px in row.chunks_exact(4) {
                    b += px[0] as u32;
                    g += px[1] as u32;
                    r += px[2] as u32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend_from_slice(&[((r + n / 2) / n) as u8, ((g + n / 2) / n) as u8, ((b + n / 2) / n) as u8, 255]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_keeps_aspect_and_never_upscales() {
        assert_eq!(preview_size(1280, 720, 320, 320), (320, 180));
        assert_eq!(preview_size(640, 480, 320, 320), (320, 240));
        assert_eq!(preview_size(720, 1280, 320, 320), (180, 320));
        assert_eq!(preview_size(200, 100, 320, 320), (200, 100));
        assert_eq!(preview_size(4000, 1, 320, 320), (320, 1));
        assert_eq!(preview_size(0, 720, 320, 320), (0, 0));
    }

    #[test]
    fn header_and_rgba_order() {
        // 2×1 BGRA: blue, red.
        let src = [255, 0, 0, 255, 0, 0, 255, 255];
        let f = encode(&src, 8, 2, 1, 320, 320, 7).unwrap();
        assert_eq!(&f[..HEADER_BYTES], &[2, 0, 0, 0, 1, 0, 0, 0, 7, 0, 0, 0]);
        assert_eq!(&f[HEADER_BYTES..], &[0, 0, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn box_filter_averages_and_respects_pitch() {
        // 4×2 grey levels with 4 bytes of padding per row; halved to 2×1.
        let mut src = Vec::new();
        for row in [[0u8, 100, 200, 40], [20, 60, 0, 0]] {
            for v in row {
                src.extend_from_slice(&[v, v, v, 255]);
            }
            src.extend_from_slice(&[9, 9, 9, 9]);
        }
        let f = encode(&src, 20, 4, 2, 2, 2, 0).unwrap();
        let px = &f[HEADER_BYTES..];
        assert_eq!(px.len(), 2 * 4);
        assert_eq!(px[0], 45); // (0 + 100 + 20 + 60) / 4
        assert_eq!(px[4], 60); // (200 + 40 + 0 + 0) / 4
        assert_eq!(px[3], 255);
    }

    #[test]
    fn short_or_empty_input_is_refused() {
        assert!(encode(&[0; 7], 8, 2, 1, 320, 320, 0).is_none());
        assert!(encode(&[], 0, 0, 0, 320, 320, 0).is_none());
        assert!(encode(&[0; 8], 4, 2, 1, 320, 320, 0).is_none());
    }

    #[test]
    fn typical_camera_frame_is_small() {
        let src = vec![128u8; 1280 * 720 * 4];
        let f = encode(&src, 1280 * 4, 1280, 720, 320, 320, 1).unwrap();
        assert_eq!(f.len(), HEADER_BYTES + 320 * 180 * 4);
        assert!(f[HEADER_BYTES..].chunks_exact(4).all(|p| p == [128, 128, 128, 255]));
    }
}
