//! Drawing the extras into a video frame (NV12): the camera layouts, the
//! highlighted cursor and click ripples, shortcut captions, subtitles, and
//! the intro and outro cards. Used both while recording and by the editing
//! pass after it. Platform independent.

use serde::{Deserialize, Serialize};

use crate::nv12::Matrix;
use crate::paint::{cover_crop, fit_box, Canvas, Yuv};
use crate::text::Fonts;

/// How the screen and the camera share the frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Layout {
    /// The screen, with the camera in its bubble.
    #[default]
    Screen,
    /// The camera fills the frame.
    Camera,
    /// The screen on the left, the camera in a panel on the right.
    SideBySide,
}

impl Layout {
    pub fn next(self) -> Self {
        match self {
            Layout::Screen => Layout::Camera,
            Layout::Camera => Layout::SideBySide,
            Layout::SideBySide => Layout::Screen,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Layout::Screen => "Screen",
            Layout::Camera => "Camera",
            Layout::SideBySide => "Side by side",
        }
    }
}

/// Background behind the screen and around cards.
pub const BACKDROP: (u8, u8, u8) = (18, 18, 20);

/// An NV12 picture.
#[derive(Clone, Copy)]
pub struct Nv12<'a> {
    pub data: &'a [u8],
    pub w: usize,
    pub h: usize,
}

/// Width of the camera panel in the side-by-side layout.
pub fn panel_width(w: usize) -> usize {
    ((w as f64 * 0.34) as usize & !1).max(2)
}

/// Where the screen picture (`sw × sh`) goes in a `w × h` frame: x, y,
/// width, height. None when the camera fills the frame.
pub fn screen_rect(layout: Layout, w: usize, h: usize, sw: usize, sh: usize) -> Option<(usize, usize, usize, usize)> {
    match layout {
        Layout::Screen => Some((0, 0, w, h)),
        Layout::Camera => None,
        Layout::SideBySide => Some(fit_box(sw, sh, 0, 0, w - panel_width(w), h)),
    }
}

/// Where the camera goes as a rectangle (not a bubble).
pub fn camera_rect(layout: Layout, w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    match layout {
        Layout::Screen => None,
        Layout::Camera => Some((0, 0, w, h)),
        Layout::SideBySide => {
            let p = panel_width(w);
            Some((w - p, 0, p, h))
        }
    }
}

/// Size unit for a frame: 1 at 1080p, the same look in a vertical video of
/// the same width.
pub fn unit(w: usize, h: usize) -> f32 {
    (h as f32).min(w as f32 * 16.0 / 9.0) / 1080.0
}

fn rgb(m: Matrix, c: (u8, u8, u8)) -> Yuv {
    Yuv::rgb(m, c.0, c.1, c.2)
}

/// Draws the layout into `canvas`. `screen` is the screen picture with the
/// part of it to show (`crop`, for the zoom); None keeps what the canvas
/// already holds as the screen (only for `Layout::Screen` and as a fallback).
/// `camera` is drawn mirrored when `mirror` is set. Without a camera picture
/// the screen is shown alone.
pub fn draw_layout(
    canvas: &mut Canvas,
    layout: Layout,
    screen: Option<(Nv12, (f32, f32, f32, f32))>,
    camera: Option<Nv12>,
    mirror: bool,
    m: Matrix,
) {
    let (w, h) = (canvas.w, canvas.h);
    let layout = if camera.is_none() { Layout::Screen } else { layout };
    match layout {
        Layout::Screen => {
            if let Some((s, crop)) = screen {
                canvas.draw_frame(s.data, s.w, s.h, crop, 0, 0, w, h, false);
            }
        }
        Layout::Camera => {
            if let Some(c) = camera {
                canvas.draw_frame(c.data, c.w, c.h, cover_crop(c.w, c.h, w, h), 0, 0, w, h, mirror);
            }
        }
        Layout::SideBySide => {
            canvas.clear(rgb(m, BACKDROP));
            if let Some((s, crop)) = screen {
                let (x, y, sw, sh) = fit_box(crop.2.round() as usize, crop.3.round() as usize, 0, 0, w - panel_width(w), h);
                canvas.draw_frame(s.data, s.w, s.h, crop, x, y, sw, sh, false);
            }
            if let (Some(c), Some((x, y, pw, ph))) = (camera, camera_rect(layout, w, h)) {
                canvas.draw_frame(c.data, c.w, c.h, cover_crop(c.w, c.h, pw, ph), x, y, pw, ph, mirror);
            }
        }
    }
}

/// Moves a point of the screen picture into the frame, through the zoom
/// `crop` and the layout's screen rectangle `rect`. Also gives the scale
/// (frame pixels per screen pixel). None when it is outside what is shown.
pub fn map_point(
    rect: (usize, usize, usize, usize),
    crop: (f32, f32, f32, f32),
    x: f32,
    y: f32,
) -> Option<(f32, f32, f32)> {
    if crop.2 <= 0.0 || crop.3 <= 0.0 {
        return None;
    }
    let s = rect.2 as f32 / crop.2;
    let fx = rect.0 as f32 + (x - crop.0) * s;
    let fy = rect.1 as f32 + (y - crop.1) * rect.3 as f32 / crop.3;
    let inside = fx >= rect.0 as f32 - 60.0
        && fy >= rect.1 as f32 - 60.0
        && fx <= (rect.0 + rect.2) as f32 + 60.0
        && fy <= (rect.1 + rect.3) as f32 + 60.0;
    inside.then_some((fx, fy, s))
}

/// Halo colour of the highlighted cursor.
const HALO: (u8, u8, u8) = (255, 214, 10);
/// How long a click ripple lasts.
pub const RIPPLE_MS: u64 = 450;

/// A soft yellow circle around the cursor at `x, y` (frame pixels); `size`
/// is `unit` times any zoom.
pub fn draw_halo(canvas: &mut Canvas, x: f32, y: f32, size: f32, m: Matrix) {
    let r = 26.0 * size;
    let c = rgb(m, HALO);
    canvas.disc(x, y, r, c, 0.28);
    canvas.ring(x, y, r, (2.0 * size).max(1.0), c, 0.55);
}

/// A ring that grows and fades where a click happened `age_ms` ago.
pub fn draw_ripple(canvas: &mut Canvas, x: f32, y: f32, age_ms: u64, size: f32, right: bool, m: Matrix) {
    if age_ms >= RIPPLE_MS {
        return;
    }
    let p = age_ms as f32 / RIPPLE_MS as f32;
    let grow = 1.0 - (1.0 - p) * (1.0 - p);
    let r = (10.0 + 34.0 * grow) * size;
    let c = if right { rgb(m, (90, 170, 255)) } else { rgb(m, HALO) };
    canvas.ring(x, y, r, (3.5 * size).max(1.5), c, 0.9 * (1.0 - p));
}

/// Draws centred lines of text on a dark rounded box whose bottom edge is
/// at `bottom`. Returns the box's top edge.
#[allow(clippy::too_many_arguments)]
pub fn draw_caption(
    canvas: &mut Canvas,
    fonts: &Fonts,
    lines: &[String],
    px: f32,
    cx: f32,
    bottom: f32,
    alpha: f32,
    m: Matrix,
) -> f32 {
    draw_caption_marked(canvas, fonts, lines, px, cx, bottom, alpha, None, m)
}

/// Colour of the word being said in a subtitle.
pub const SAID_BLUE: (u8, u8, u8) = (64, 156, 255);

/// Like `draw_caption`, with the word number `mark` (counting the words of
/// all lines) drawn in blue.
#[allow(clippy::too_many_arguments)]
fn draw_caption_marked(
    canvas: &mut Canvas,
    fonts: &Fonts,
    lines: &[String],
    px: f32,
    cx: f32,
    bottom: f32,
    alpha: f32,
    mark: Option<usize>,
    m: Matrix,
) -> f32 {
    if lines.is_empty() || alpha <= 0.0 {
        return bottom;
    }
    let masks: Vec<_> = lines.iter().map(|l| fonts.render(l, px)).collect();
    let line_h = masks.iter().map(|k| k.h).max().unwrap_or(0) as f32;
    let text_w = masks.iter().map(|k| k.w).max().unwrap_or(0) as f32;
    let (pad_x, pad_y) = (px * 0.55, px * 0.28);
    let bw = text_w + 2.0 * pad_x;
    let bh = line_h * lines.len() as f32 + 2.0 * pad_y;
    let top = bottom - bh;
    canvas.round_rect(cx - bw / 2.0, top, bw, bh, px * 0.35, rgb(m, (16, 16, 18)), 0.78 * alpha);
    let white = rgb(m, (255, 255, 255));
    let blue = rgb(m, SAID_BLUE);
    let mut first_word = 0;
    for (i, (k, line)) in masks.iter().zip(lines).enumerate() {
        let x = (cx - k.w as f32 / 2.0).round() as i64;
        let y = (top + pad_y + i as f32 * line_h).round() as i64;
        let words: Vec<&str> = line.split_whitespace().collect();
        let here = mark.and_then(|n| n.checked_sub(first_word)).filter(|&j| j < words.len());
        first_word += words.len();
        let Some(j) = here else {
            canvas.mask(x, y, &k.data, k.w, k.h, white, alpha);
            continue;
        };
        // The whole line is drawn once, cut in three column bands (before,
        // the word, after), so every letter stays exactly where it was.
        let before = words[..j].join(" ");
        let upto = words[..=j].join(" ");
        let cut = |t: &str| (fonts.width(t, px).round().max(0.0) as usize).min(k.w);
        let start = if j == 0 { 0 } else { cut(&format!("{before} ")) };
        let end = cut(&upto).max(start);
        for (c0, c1, colour) in [(0, start, white), (start, end, blue), (end, k.w, white)] {
            if c1 > c0 {
                canvas.mask(x + c0 as i64, y, &columns(&k.data, k.w, k.h, c0, c1), c1 - c0, k.h, colour, alpha);
            }
        }
    }
    top
}

/// Columns `c0..c1` of a `w` by `h` mask.
fn columns(data: &[u8], w: usize, h: usize, c0: usize, c1: usize) -> Vec<u8> {
    (0..h).flat_map(|r| data[r * w + c0..r * w + c1].iter().copied()).collect()
}

/// How long a shortcut caption stays.
pub const KEY_SHOW_MS: u64 = 1200;
const KEY_FADE_MS: u64 = 200;

/// Opacity of a shortcut caption `age_ms` after the keys were pressed.
pub fn key_alpha(age_ms: u64) -> f32 {
    if age_ms >= KEY_SHOW_MS {
        0.0
    } else if age_ms + KEY_FADE_MS > KEY_SHOW_MS {
        (KEY_SHOW_MS - age_ms) as f32 / KEY_FADE_MS as f32
    } else {
        1.0
    }
}

/// Subtitle text size for a `w × h` frame.
pub fn subtitle_px(w: usize, h: usize) -> f32 {
    (44.0 * unit(w, h)).max(16.0)
}

/// Shortcut caption text size.
pub fn key_px(w: usize, h: usize) -> f32 {
    (34.0 * unit(w, h)).max(14.0)
}

/// Space under the captions.
pub fn caption_margin(h: usize) -> f32 {
    h as f32 * 0.06
}

/// Draws a subtitle at the bottom of the frame, made to fit its width, with
/// word number `said` (the one being spoken) in blue.
/// Returns the top of the subtitle box (where a shortcut caption can go).
pub fn draw_subtitle(canvas: &mut Canvas, fonts: &Fonts, text: &str, said: Option<usize>, m: Matrix) -> f32 {
    let (w, h) = (canvas.w, canvas.h);
    let bottom = h as f32 - caption_margin(h);
    if text.trim().is_empty() {
        return bottom;
    }
    let max_w = w as f32 * 0.88;
    let mut px = subtitle_px(w, h);
    let mut lines = fonts.wrap(text, px, max_w);
    for _ in 0..4 {
        if lines.len() <= 2 {
            break;
        }
        px *= 0.85;
        lines = fonts.wrap(text, px, max_w);
    }
    draw_caption_marked(canvas, fonts, &lines, px, w as f32 / 2.0, bottom, 1.0, said, m)
}

/// Bottom edge of the shortcut caption. With subtitles on, it stays above
/// the room two subtitle lines take, so the two never cover each other.
pub fn key_bottom(w: usize, h: usize, subtitles: bool) -> f32 {
    let bottom = h as f32 - caption_margin(h);
    if subtitles {
        bottom - subtitle_px(w, h) * 3.0 - 12.0 * unit(w, h)
    } else {
        bottom
    }
}

/// Draws the shortcut caption `text`, pressed `age_ms` ago.
pub fn draw_keys(canvas: &mut Canvas, fonts: &Fonts, text: &str, age_ms: u64, subtitles: bool, m: Matrix) {
    let (w, h) = (canvas.w, canvas.h);
    let alpha = key_alpha(age_ms);
    if alpha <= 0.0 || text.is_empty() {
        return;
    }
    let px = key_px(w, h);
    let mut lines = fonts.wrap(text, px, w as f32 * 0.9);
    lines.truncate(2);
    draw_caption(canvas, fonts, &lines, px, w as f32 / 2.0, key_bottom(w, h, subtitles), alpha, m);
}

/// An RGBA picture (straight alpha).
#[derive(Clone, Debug)]
pub struct Rgba {
    pub data: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

impl Rgba {
    /// A copy that fits in `max_w × max_h` (never enlarged more than twice).
    pub fn fit(&self, max_w: usize, max_h: usize) -> Rgba {
        if self.w == 0 || self.h == 0 {
            return self.clone();
        }
        let s = (max_w as f64 / self.w as f64).min(max_h as f64 / self.h as f64).min(2.0);
        let (dw, dh) = (((self.w as f64 * s).round() as usize).max(1), ((self.h as f64 * s).round() as usize).max(1));
        resize_rgba(self, dw, dh)
    }
}

/// Resizes with premultiplied alpha (no dark fringes): area averaging when
/// shrinking, bilinear when enlarging.
pub fn resize_rgba(src: &Rgba, dw: usize, dh: usize) -> Rgba {
    let (sw, sh) = (src.w, src.h);
    let mut out = vec![0u8; dw * dh * 4];
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 {
        return Rgba { data: out, w: dw, h: dh };
    }
    let pre: Vec<[f32; 4]> = src
        .data
        .chunks_exact(4)
        .map(|p| {
            let a = p[3] as f32 / 255.0;
            [p[0] as f32 * a, p[1] as f32 * a, p[2] as f32 * a, p[3] as f32]
        })
        .collect();
    let sample = |x: f32, y: f32| -> [f32; 4] {
        if dw <= sw && dh <= sh {
            // Area: average every source pixel the output pixel covers.
            let (x0, x1) = (x * sw as f32 / dw as f32, (x + 1.0) * sw as f32 / dw as f32);
            let (y0, y1) = (y * sh as f32 / dh as f32, (y + 1.0) * sh as f32 / dh as f32);
            let mut acc = [0f32; 4];
            let mut total = 0.0;
            for sy in y0.floor() as usize..(y1.ceil() as usize).min(sh) {
                let wy = (y1.min(sy as f32 + 1.0) - y0.max(sy as f32)).max(0.0);
                for sx in x0.floor() as usize..(x1.ceil() as usize).min(sw) {
                    let wx = (x1.min(sx as f32 + 1.0) - x0.max(sx as f32)).max(0.0);
                    let wgt = wx * wy;
                    let p = pre[sy * sw + sx];
                    for k in 0..4 {
                        acc[k] += p[k] * wgt;
                    }
                    total += wgt;
                }
            }
            acc.map(|v| v / total.max(1e-6))
        } else {
            let fx = ((x + 0.5) * sw as f32 / dw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let fy = ((y + 0.5) * sh as f32 / dh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
            let (ix, iy) = (fx as usize, fy as usize);
            let (jx, jy) = ((ix + 1).min(sw - 1), (iy + 1).min(sh - 1));
            let (tx, ty) = (fx - ix as f32, fy - iy as f32);
            let mut acc = [0f32; 4];
            for k in 0..4 {
                let top = pre[iy * sw + ix][k] * (1.0 - tx) + pre[iy * sw + jx][k] * tx;
                let bot = pre[jy * sw + ix][k] * (1.0 - tx) + pre[jy * sw + jx][k] * tx;
                acc[k] = top * (1.0 - ty) + bot * ty;
            }
            acc
        }
    };
    for y in 0..dh {
        for x in 0..dw {
            let p = sample(x as f32, y as f32);
            let a = p[3];
            let o = (y * dw + x) * 4;
            if a > 0.0 {
                let k = 255.0 / a;
                out[o] = (p[0] * k).round().clamp(0.0, 255.0) as u8;
                out[o + 1] = (p[1] * k).round().clamp(0.0, 255.0) as u8;
                out[o + 2] = (p[2] * k).round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = a.round().clamp(0.0, 255.0) as u8;
        }
    }
    Rgba { data: out, w: dw, h: dh }
}

/// Reads a PNG or JPEG logo. Very large pictures are refused.
pub fn load_logo(path: &std::path::Path) -> Result<Rgba, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Couldn't read the logo: {e}"))?;
    if meta.len() > 25 * 1024 * 1024 {
        return Err("The logo file is too big (over 25 MB).".into());
    }
    let mut reader = image::ImageReader::open(path)
        .map_err(|e| format!("Couldn't read the logo: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Couldn't read the logo: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(300 * 1024 * 1024);
    reader.limits(limits);
    let img = reader.decode().map_err(|e| format!("The logo isn't a picture Rekko can read: {e}"))?;
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    Ok(Rgba { data: rgba.into_raw(), w, h })
}

/// Intro and outro card content.
pub struct Card<'a> {
    pub name: &'a str,
    /// Already fitted to the frame with `card_logo_box`.
    pub logo: Option<&'a Rgba>,
}

/// Length of the intro.
pub const CARD_MS: u64 = 2500;
/// Length of the outro: it comes in and goes out slowly.
pub const OUTRO_MS: u64 = 4000;
/// How long the intro card fades in and out.
pub const CARD_FADE_MS: f32 = 450.0;
/// How long the outro card fades in and out.
pub const OUTRO_FADE_MS: f32 = 1200.0;

/// The largest size of the logo on a `w × h` card.
pub fn card_logo_box(w: usize, h: usize) -> (usize, usize) {
    ((w as f32 * 0.42) as usize, (h as f32 * 0.32) as usize)
}

/// Draws the card `t_ms` into its `len_ms`: logo above the name, fading in
/// and out over the backdrop in `fade_ms`.
pub fn draw_card(canvas: &mut Canvas, fonts: Option<&Fonts>, card: &Card, t_ms: f32, len_ms: f32, fade_ms: f32, m: Matrix) {
    let (w, h) = (canvas.w, canvas.h);
    canvas.clear(rgb(m, BACKDROP));
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let fade_ms = fade_ms.max(1.0);
    let fade_in = ease((t_ms / fade_ms).clamp(0.0, 1.0));
    let fade_out = ease(((len_ms - t_ms) / fade_ms).clamp(0.0, 1.0));
    let alpha = fade_in.min(fade_out);
    if alpha <= 0.0 {
        return;
    }
    let u = unit(w, h);
    let rise = (1.0 - fade_in) * 14.0 * u;
    let name_px = (60.0 * u).max(18.0);
    let name = card.name.trim();
    let lines = match fonts {
        Some(f) if !name.is_empty() => {
            let mut lines = f.wrap(name, name_px, w as f32 * 0.85);
            lines.truncate(2);
            lines
        }
        _ => Vec::new(),
    };
    let masks: Vec<_> = lines.iter().filter_map(|l| fonts.map(|f| f.render(l, name_px))).collect();
    let text_h: f32 = masks.iter().map(|k| k.h as f32).sum();
    let gap = if card.logo.is_some() && !masks.is_empty() { 36.0 * u } else { 0.0 };
    let logo_h = card.logo.map_or(0.0, |l| l.h as f32);
    let mut y = (h as f32 - (logo_h + gap + text_h)) / 2.0 + rise;
    if let Some(l) = card.logo {
        canvas.rgba(((w - l.w.min(w)) / 2) as i64, y.round() as i64, &l.data, l.w, l.h, m, alpha);
        y += logo_h + gap;
    }
    let white = rgb(m, (245, 245, 247));
    for k in masks {
        canvas.mask(((w as f32 - k.w as f32) / 2.0).round() as i64, y.round() as i64, &k.data, k.w, k.h, white, alpha);
        y += k.h as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Matrix = Matrix::Bt709;

    fn frame(w: usize, h: usize, y: u8) -> Vec<u8> {
        let mut f = vec![128u8; w * h * 3 / 2];
        f[..w * h].iter_mut().for_each(|v| *v = y);
        f
    }

    fn fonts() -> Option<std::sync::Arc<Fonts>> {
        Fonts::system()
    }

    #[test]
    fn layouts_cycle() {
        assert_eq!(Layout::Screen.next(), Layout::Camera);
        assert_eq!(Layout::Camera.next(), Layout::SideBySide);
        assert_eq!(Layout::SideBySide.next(), Layout::Screen);
        assert_eq!(serde_json::to_string(&Layout::SideBySide).unwrap(), "\"sideBySide\"");
    }

    #[test]
    fn side_by_side_geometry() {
        let (w, h) = (1920, 1080);
        let p = panel_width(w);
        assert_eq!(p % 2, 0);
        assert_eq!(camera_rect(Layout::SideBySide, w, h), Some((w - p, 0, p, h)));
        let (x, y, sw, sh) = screen_rect(Layout::SideBySide, w, h, 1920, 1080).unwrap();
        assert!(x + sw <= w - p && y + sh <= h);
        assert!((sw as f32 / sh as f32 - 16.0 / 9.0).abs() < 0.02);
        assert_eq!(screen_rect(Layout::Camera, w, h, 1920, 1080), None);
        assert_eq!(camera_rect(Layout::Screen, w, h), None);
    }

    #[test]
    fn camera_layout_fills_the_frame() {
        let (w, h) = (64, 36);
        let mut out = frame(w, h, 16);
        let cam = frame(32, 24, 200);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_layout(&mut c, Layout::Camera, None, Some(Nv12 { data: &cam, w: 32, h: 24 }), true, M);
        assert!(out[..w * h].iter().all(|&v| v == 200));
    }

    #[test]
    fn side_by_side_puts_screen_left_and_camera_right() {
        let (w, h) = (100, 40);
        let mut out = frame(w, h, 50);
        let screen = frame(80, 40, 100);
        let cam = frame(40, 40, 200);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_layout(
            &mut c,
            Layout::SideBySide,
            Some((Nv12 { data: &screen, w: 80, h: 40 }, (0.0, 0.0, 80.0, 40.0))),
            Some(Nv12 { data: &cam, w: 40, h: 40 }),
            false,
            M,
        );
        let p = panel_width(w);
        let back = Yuv::rgb(M, BACKDROP.0, BACKDROP.1, BACKDROP.2).0[0];
        let (sx, sy, sw, sh) = screen_rect(Layout::SideBySide, w, h, 80, 40).unwrap();
        assert_eq!(out[(sy + sh / 2) * w + sx + sw / 2], 100);
        assert_eq!(out[(h / 2) * w + w - p / 2], 200);
        // Above and below the fitted screen: backdrop.
        assert_eq!(out[sx + sw / 2], back);
    }

    #[test]
    fn without_a_camera_the_screen_stays() {
        let (w, h) = (32, 16);
        let mut out = frame(w, h, 77);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_layout(&mut c, Layout::SideBySide, None, None, false, M);
        assert!(out[..w * h].iter().all(|&v| v == 77));
    }

    #[test]
    fn zoomed_screen_is_cropped() {
        let (w, h) = (40, 20);
        let mut screen = frame(w, h, 20);
        // Right half bright.
        for y in 0..h {
            for x in w / 2..w {
                screen[y * w + x] = 220;
            }
        }
        let mut out = frame(w, h, 0);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_layout(&mut c, Layout::Screen, Some((Nv12 { data: &screen, w, h }, (20.0, 0.0, 20.0, 10.0))), None, false, M);
        // Bilinear sampling may touch the pixel just left of the crop at the edge.
        for y in 0..h {
            assert!(out[y * w + 2..(y + 1) * w].iter().all(|&v| v == 220), "{y}");
        }
    }

    #[test]
    fn points_follow_zoom_and_layout() {
        let (x, y, s) = map_point((0, 0, 1920, 1080), (0.0, 0.0, 1920.0, 1080.0), 100.0, 200.0).unwrap();
        assert_eq!((x, y, s), (100.0, 200.0, 1.0));
        let (x, y, s) = map_point((0, 0, 1920, 1080), (960.0, 540.0, 960.0, 540.0), 1000.0, 600.0).unwrap();
        assert_eq!((x, y, s), (80.0, 120.0, 2.0));
        assert!(map_point((0, 0, 1920, 1080), (960.0, 540.0, 960.0, 540.0), 100.0, 100.0).is_none());
        let (x, _, s) = map_point((10, 100, 960, 540), (0.0, 0.0, 1920.0, 1080.0), 1920.0, 0.0).unwrap();
        assert_eq!((x, s), (970.0, 0.5));
    }

    #[test]
    fn halo_and_ripple_draw_around_the_point() {
        let (w, h) = (200, 200);
        let mut out = frame(w, h, 16);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_halo(&mut c, 100.0, 100.0, 1.0, M);
        assert!(out[100 * w + 100] > 16);
        assert_eq!(out[10 * w + 10], 16);
        let mut out = frame(w, h, 16);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_ripple(&mut c, 100.0, 100.0, 200, 1.0, false, M);
        // The middle is untouched: it's a ring.
        assert_eq!(out[100 * w + 100], 16);
        assert!(out[..w * h].iter().any(|&v| v > 16));
        let mut out2 = frame(w, h, 16);
        let mut c = Canvas::new(&mut out2, w, h).unwrap();
        draw_ripple(&mut c, 100.0, 100.0, RIPPLE_MS, 1.0, false, M);
        assert!(out2[..w * h].iter().all(|&v| v == 16));
    }

    #[test]
    fn key_caption_fades() {
        assert_eq!(key_alpha(0), 1.0);
        assert_eq!(key_alpha(900), 1.0);
        assert!((key_alpha(1100) - 0.5).abs() < 1e-6);
        assert_eq!(key_alpha(KEY_SHOW_MS), 0.0);
    }

    #[test]
    fn sizes_scale_with_the_frame() {
        assert_eq!(unit(1920, 1080), 1.0);
        assert_eq!(unit(1280, 720), 720.0 / 1080.0);
        assert_eq!(unit(608, 1080), 1.0);
        assert!((unit(540, 960) - 960.0 / 1080.0).abs() < 1e-6);
        assert_eq!(subtitle_px(1920, 1080), 44.0);
        assert_eq!(key_px(320, 180), 14.0);
    }

    #[test]
    fn captions_and_subtitles_draw_inside_the_frame() {
        let Some(f) = fonts() else { return };
        let (w, h) = (640, 360);
        let mut out = frame(w, h, 128);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        let top = draw_subtitle(&mut c, &f, "Hello there, this is a fairly long subtitle that has to wrap onto two lines", None, M);
        assert!(top > h as f32 / 2.0 && top < h as f32);
        let top2 = draw_caption(&mut c, &f, &["Ctrl + S".into()], key_px(w, h), w as f32 / 2.0, top - 8.0, 1.0, M);
        assert!(top2 < top);
        // Something dark (the box) and something bright (the text) were drawn.
        assert!(out[..w * h].iter().any(|&v| v < 60));
        assert!(out[..w * h].iter().any(|&v| v > 200));
        // A very long subtitle on a narrow frame still fits.
        let (w, h) = (200, 356);
        let mut out = frame(w, h, 128);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_subtitle(&mut c, &f, "Bonjour à tous et bienvenue dans cette nouvelle vidéo sur Rekko pour Windows", Some(30), M);
    }

    #[test]
    fn the_word_being_said_turns_blue_and_nothing_moves() {
        let Some(f) = fonts() else { return };
        let (w, h) = (640, 360);
        let text = "Bonjour à tous sur KmerHosting";
        let draw = |said| {
            let mut out = frame(w, h, 128);
            let mut c = Canvas::new(&mut out, w, h).unwrap();
            draw_subtitle(&mut c, &f, text, said, M);
            out
        };
        let plain = draw(None);
        let marked = draw(Some(3));
        // Same brightness where the text is (only the colour changes)...
        let (y, uv) = (w * h, w * h..);
        let bright = |o: &[u8]| o[..y].iter().filter(|&&v| v > 200).count();
        assert!(bright(&marked) < bright(&plain));
        // ...and some colour appears (blue pushes U up).
        assert!(plain[uv.clone()].iter().all(|&v| (120..=136).contains(&v)));
        assert!(marked[uv].iter().any(|&v| v > 150));
        // Only white letters get darker (blue): no new ink, nothing moves.
        let changed: Vec<usize> = (0..y).filter(|&i| plain[i] != marked[i]).collect();
        assert!(!changed.is_empty());
        assert!(changed.iter().all(|&i| plain[i] > marked[i]));
        // A mark past the last word changes nothing.
        assert_eq!(draw(Some(99)), plain);
    }

    #[test]
    fn resize_keeps_colours_without_fringes() {
        // Red opaque left half, transparent black right half.
        let mut data = Vec::new();
        for _y in 0..8 {
            for x in 0..8 {
                data.extend_from_slice(if x < 4 { &[255, 0, 0, 255] } else { &[0, 0, 0, 0] });
            }
        }
        let src = Rgba { data, w: 8, h: 8 };
        let small = resize_rgba(&src, 3, 3);
        // The middle column is half covered: still pure red, half alpha.
        let p = &small.data[(3 + 1) * 4..(3 + 1) * 4 + 4];
        assert_eq!(&p[..3], &[255, 0, 0]);
        assert!(p[3] > 100 && p[3] < 150, "{p:?}");
        let big = resize_rgba(&src, 16, 16);
        assert_eq!(&big.data[..4], &[255, 0, 0, 255]);
        let fitted = src.fit(100, 4);
        assert_eq!((fitted.w, fitted.h), (4, 4));
        let capped = src.fit(1000, 1000);
        assert_eq!((capped.w, capped.h), (16, 16));
    }

    #[test]
    fn logo_loading() {
        let dir = std::env::temp_dir().join(format!("rekko-logo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("logo.png");
        let img = image::RgbaImage::from_fn(30, 20, |x, _| if x < 15 { image::Rgba([0, 128, 255, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        img.save(&png).unwrap();
        let l = load_logo(&png).unwrap();
        assert_eq!((l.w, l.h), (30, 20));
        assert_eq!(&l.data[..4], &[0, 128, 255, 255]);
        let bad = dir.join("bad.png");
        std::fs::write(&bad, b"not a picture").unwrap();
        assert!(load_logo(&bad).is_err());
        assert!(load_logo(&dir.join("missing.png")).is_err());
        std::fs::remove_file(&png).ok();
        std::fs::remove_file(&bad).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn card_fades_and_shows_logo_and_name() {
        let (w, h) = (320, 180);
        let logo = Rgba { data: [255u8, 255, 255, 255].repeat(40 * 20), w: 40, h: 20 };
        let f = fonts();
        let card = Card { name: "Toscani TENEKEU", logo: Some(&logo) };
        let mut out = frame(w, h, 16);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_card(&mut c, f.as_deref(), &card, 0.0, 2500.0, CARD_FADE_MS, M);
        let back = Yuv::rgb(M, BACKDROP.0, BACKDROP.1, BACKDROP.2).0[0];
        assert!(out[..w * h].iter().all(|&v| v == back), "nothing shows at the first instant");
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_card(&mut c, f.as_deref(), &card, 1250.0, 2500.0, CARD_FADE_MS, M);
        assert!(out[..w * h].iter().filter(|&&v| v > 200).count() >= 40 * 20 / 2);
        // A name alone, and an empty card, are fine too.
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_card(&mut c, f.as_deref(), &Card { name: "Rekko", logo: None }, 1000.0, 2500.0, CARD_FADE_MS, M);
        let mut c = Canvas::new(&mut out, w, h).unwrap();
        draw_card(&mut c, None, &Card { name: "", logo: None }, 1000.0, 2500.0, CARD_FADE_MS, M);
    }
}
