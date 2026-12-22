//! Shared by Linux and macOS: screen pictures from xcap, encoding and
//! reading with FFmpeg (`ffmpeg.rs`), and the windows over the screen (area
//! picker, countdown) as Tauri windows. What differs between the two is in
//! `platform/linux` and `platform/macos` (`crate::platform::os`), behind the
//! same few functions: `capture::monitor_source`, `cursor`, `input::Source`,
//! `sound`, `is_wayland`, `set_hide_own`.

pub mod camera;
pub mod camera_bubble;
pub mod capture;
pub mod countdown;
pub mod draw;
pub mod ffmpeg;
pub mod input;
pub mod mf_reader;
pub mod mf_writer;
pub mod recorder;
pub mod screenshot;

/// One picture of the screen: RGBA rows, `width × height`.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where screen pictures come from while recording.
pub trait FrameSource: Send {
    /// The next picture, or None when none came in `timeout`. An error ends
    /// the recording (the window closed, the system stopped the sharing).
    fn next(&mut self, timeout: std::time::Duration) -> Result<Option<Picture>, String>;
}

/// The pointer at one moment, for systems whose screen pictures leave it out.
pub struct Pointer {
    /// Where the hot spot is, in screen pixels.
    pub x: i32,
    pub y: i32,
    pub hot_x: u32,
    pub hot_y: u32,
    pub width: u32,
    pub height: u32,
    /// Straight (not premultiplied) RGBA.
    pub rgba: std::sync::Arc<Vec<u8>>,
    /// Changes when the picture changes (arrow, hand, text beam…).
    pub serial: u32,
}

/// Draws the pointer into an RGBA picture whose top-left is at screen
/// pixel (`ox`, `oy`).
pub fn draw_pointer(p: &Pointer, ox: i32, oy: i32, rgba: &mut [u8], w: u32, h: u32) {
    let left = p.x - p.hot_x as i32 - ox;
    let top = p.y - p.hot_y as i32 - oy;
    for row in 0..p.height as i32 {
        let y = top + row;
        if y < 0 || y >= h as i32 {
            continue;
        }
        for col in 0..p.width as i32 {
            let x = left + col;
            if x < 0 || x >= w as i32 {
                continue;
            }
            let s = ((row * p.width as i32 + col) * 4) as usize;
            let a = p.rgba[s + 3] as u32;
            if a == 0 {
                continue;
            }
            let d = ((y as u32 * w + x as u32) * 4) as usize;
            for c in 0..3 {
                let v = (p.rgba[s + c] as u32 * a + rgba[d + c] as u32 * (255 - a) + 127) / 255;
                rgba[d + c] = v as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_drawn_where_its_hot_spot_is() {
        // A 2×1 pointer, opaque white then transparent, hot spot at its left.
        let p = Pointer {
            x: 11,
            y: 20,
            hot_x: 0,
            hot_y: 0,
            width: 2,
            height: 1,
            rgba: std::sync::Arc::new(vec![255, 255, 255, 255, 0, 0, 0, 0]),
            serial: 1,
        };
        // A 4×1 black picture whose left edge is at screen x 10.
        let mut img = vec![0u8; 16];
        draw_pointer(&p, 10, 20, &mut img, 4, 1);
        assert_eq!(&img[..4], &[0, 0, 0, 0]);
        assert_eq!(&img[4..7], &[255, 255, 255]);
        assert_eq!(&img[8..11], &[0, 0, 0]);
    }
}
