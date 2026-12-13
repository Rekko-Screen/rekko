//! Area screenshots, platform independent parts: the selected rectangle,
//! cropping a captured BGRA image and encoding the frozen preview.
//!
//! `screenshot.rs` does the capturing and runs the selection overlay.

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

/// Wraps a tightly packed `w × h` BGRA image in an uncompressed 32-bit BMP.
/// Much faster than PNG for the full-screen preview, and lossless.
pub fn bmp_from_bgra(src: &[u8], w: u32, h: u32) -> Vec<u8> {
    const HEADER: u32 = 14 + 40;
    let data = w * h * 4;
    let mut out = Vec::with_capacity((HEADER + data) as usize);
    // BITMAPFILEHEADER
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(HEADER + data).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&HEADER.to_le_bytes());
    // BITMAPINFOHEADER; a negative height means rows go top to bottom.
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(w as i32).to_le_bytes());
    out.extend_from_slice(&(-(h as i32)).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // planes
    out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&data.to_le_bytes());
    out.extend_from_slice(&2835i32.to_le_bytes()); // 72 dpi
    out.extend_from_slice(&2835i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&src[..data as usize]);
    out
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
    fn bmp_header_and_pixels() {
        let src = [1u8, 2, 3, 255, 4, 5, 6, 255];
        let bmp = bmp_from_bgra(&src, 2, 1);
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(bmp.len(), 54 + 8);
        assert_eq!(u32::from_le_bytes(bmp[2..6].try_into().unwrap()), 62);
        assert_eq!(u32::from_le_bytes(bmp[10..14].try_into().unwrap()), 54);
        assert_eq!(i32::from_le_bytes(bmp[18..22].try_into().unwrap()), 2);
        assert_eq!(i32::from_le_bytes(bmp[22..26].try_into().unwrap()), -1);
        assert_eq!(u16::from_le_bytes(bmp[28..30].try_into().unwrap()), 32);
        assert_eq!(&bmp[54..], &src);
    }
}
