//! The intro and outro cards: what they say, how they look (a plain colour,
//! a bold colour with a line under the title, a gradient, or a blurred still
//! of the video), how their text comes in (fade, rise, zoom, slide or
//! typewriter), the logo's size and place, a Subscribe button and room for
//! YouTube's end screen. Also a small picture of a card for the preview in
//! Settings. Platform independent.

use crate::compose::{unit, Rgba};
use crate::effects::Effects;
use crate::nv12::{rgb_to_yuv, Matrix};
use crate::paint::{cover_crop, halve, Canvas, Yuv};
use crate::text::Fonts;

/// Intro length when none is set, and the lengths allowed.
pub const INTRO_MS: u64 = 3000;
pub const INTRO_MIN_MS: u64 = 1500;
pub const INTRO_MAX_MS: u64 = 8000;
/// Outro length when none is set, and the lengths allowed.
pub const OUTRO_MS: u64 = 4000;
pub const OUTRO_MIN_MS: u64 = 2000;
pub const OUTRO_MAX_MS: u64 = 10_000;
/// With room for YouTube's end screen, which lasts 5 to 20 seconds.
pub const END_SCREEN_MS: u64 = 20_000;
/// What the outro says when nothing else is set.
pub const OUTRO_TEXT: &str = "Thanks for watching";

const DEFAULT_COLOR: (u8, u8, u8) = (18, 18, 20);
const DEFAULT_ACCENT: (u8, u8, u8) = (59, 130, 246);
/// YouTube's Subscribe red.
const SUBSCRIBE_RED: (u8, u8, u8) = (230, 33, 23);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The text on a plain colour.
    Minimal,
    /// Bigger title with a line in the accent colour under it.
    Bold,
    /// The background colour flowing into the accent colour.
    Gradient,
    /// A blurred, darkened still of the video behind the text.
    Video,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Fade,
    Rise,
    Zoom,
    Slide,
    /// The title is typed letter by letter.
    Type,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style {
    pub look: Look,
    pub motion: Motion,
    pub color: (u8, u8, u8),
    pub accent: (u8, u8, u8),
    /// Logo size relative to the medium size.
    pub logo_scale: f32,
    /// The logo left of the text instead of above it.
    pub logo_left: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            look: Look::Minimal,
            motion: Motion::Rise,
            color: DEFAULT_COLOR,
            accent: DEFAULT_ACCENT,
            logo_scale: 1.0,
            logo_left: false,
        }
    }
}

/// "#3b82f6" (or "3b82f6", or "#38f") as a colour.
pub fn parse_hex(s: &str) -> Option<(u8, u8, u8)> {
    let s = s.trim().trim_start_matches('#');
    if !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let v = |a: &str| u8::from_str_radix(a, 16).ok();
    match s.len() {
        6 => Some((v(&s[0..2])?, v(&s[2..4])?, v(&s[4..6])?)),
        3 => {
            let d = |i: usize| v(&s[i..i + 1]).map(|x| x * 17);
            Some((d(0)?, d(1)?, d(2)?))
        }
        _ => None,
    }
}

impl Style {
    pub fn from_effects(fx: &Effects) -> Style {
        let look = match fx.card_look.trim() {
            "bold" => Look::Bold,
            "gradient" => Look::Gradient,
            "video" => Look::Video,
            _ => Look::Minimal,
        };
        let motion = match fx.card_motion.trim() {
            "fade" => Motion::Fade,
            "zoom" => Motion::Zoom,
            "slide" => Motion::Slide,
            "type" => Motion::Type,
            _ => Motion::Rise,
        };
        let logo_scale = match fx.logo_size.trim() {
            "small" => 0.6,
            "large" => 1.35,
            _ => 1.0,
        };
        Style {
            look,
            motion,
            color: parse_hex(&fx.card_color).unwrap_or(DEFAULT_COLOR),
            accent: parse_hex(&fx.card_accent).unwrap_or(DEFAULT_ACCENT),
            logo_scale,
            logo_left: fx.logo_place.trim() == "left",
        }
    }

    /// Whether the text should be dark (on a light background).
    fn dark_text(&self) -> bool {
        matches!(self.look, Look::Minimal | Look::Bold) && luma(self.color) > 150.0
    }

    fn text_color(&self) -> (u8, u8, u8) {
        if self.dark_text() {
            (22, 22, 26)
        } else {
            (245, 245, 247)
        }
    }

    /// The colour the end of the video dims to before the outro.
    pub fn dim_color(&self) -> (u8, u8, u8) {
        match self.look {
            Look::Video => (10, 10, 12),
            _ => self.color,
        }
    }
}

fn luma(c: (u8, u8, u8)) -> f32 {
    0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32
}

fn lerp(a: (u8, u8, u8), b: (u8, u8, u8), k: f32) -> (u8, u8, u8) {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round().clamp(0.0, 255.0) as u8;
    (l(a.0, b.0), l(a.1, b.1), l(a.2, b.2))
}

fn yuv(m: Matrix, c: (u8, u8, u8)) -> Yuv {
    Yuv::rgb(m, c.0, c.1, c.2)
}

/// What one card says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    /// The big line (title, or the outro's words).
    pub big: String,
    /// The line under it (name or channel).
    pub small: String,
    /// A Subscribe button under the text (outro).
    pub subscribe: bool,
    /// The text keeps to the left, leaving the right for YouTube's end
    /// screen (outro).
    pub end_screen: bool,
}

impl Text {
    pub fn intro(fx: &Effects) -> Text {
        let (title, name) = (fx.intro_title.trim(), fx.intro_name.trim());
        let (big, small) = if title.is_empty() { (name, "") } else { (title, name) };
        Text { big: big.into(), small: small.into(), subscribe: false, end_screen: false }
    }

    pub fn outro(fx: &Effects) -> Text {
        let text = fx.outro_text.trim();
        let big = if text.is_empty() { OUTRO_TEXT } else { text };
        Text { big: big.into(), small: fx.intro_name.trim().into(), subscribe: fx.subscribe, end_screen: fx.end_screen }
    }
}

/// The largest logo box on a `w × h` card.
pub fn logo_box(w: usize, h: usize, style: &Style, end_screen: bool) -> (usize, usize) {
    let (bw, bh) = crate::compose::card_logo_box(w, h);
    let mut s = style.logo_scale;
    if end_screen {
        s *= 0.75;
    }
    if style.logo_left {
        s *= 0.8;
    }
    (((bw as f32 * s) as usize).max(2), ((bh as f32 * s) as usize).max(2))
}

/// A blurred, darkened copy of an NV12 picture filling `w × h`.
pub fn blurred_still(src: &[u8], sw: usize, sh: usize, w: usize, h: usize) -> Option<Vec<u8>> {
    if sw < 4 || sh < 4 || src.len() < sw * sh * 3 / 2 || w < 2 || h < 2 {
        return None;
    }
    // Small first: halving and then scaling back up is most of the blur.
    let (mut small, mut tw, mut th) = (src[..sw * sh * 3 / 2].to_vec(), sw, sh);
    while tw > 96 && th > 96 {
        let (s, a, b) = halve(&small, tw, th);
        small = s;
        tw = a;
        th = b;
    }
    for _ in 0..3 {
        box_blur(&mut small, tw, th);
    }
    let mut out = vec![0u8; w * h * 3 / 2];
    let mut c = Canvas::new(&mut out, w, h)?;
    c.draw_frame(&small, tw, th, cover_crop(tw, th, w, h), 0, 0, w, h, false);
    // Darker, and a bit less colourful, so white text reads on anything.
    let (luma, chroma) = out.split_at_mut(w * h);
    for p in luma {
        *p = (16.0 + (*p as f32 - 16.0) * 0.5).round() as u8;
    }
    for p in chroma {
        *p = (128.0 + (*p as f32 - 128.0) * 0.7).round() as u8;
    }
    Some(out)
}

/// A 3 × 3 box blur of both planes of a small NV12 picture.
fn box_blur(buf: &mut [u8], w: usize, h: usize) {
    fn plane(p: &mut [u8], w: usize, h: usize, step: usize) {
        let src = p.to_vec();
        let cols = w / step;
        for y in 0..h {
            for x in 0..cols {
                for c in 0..step {
                    let (mut sum, mut n) = (0u32, 0u32);
                    for dy in -1i64..=1 {
                        for dx in -1i64..=1 {
                            let (yy, xx) = (y as i64 + dy, x as i64 + dx);
                            if yy >= 0 && xx >= 0 && (yy as usize) < h && (xx as usize) < cols {
                                sum += src[yy as usize * w + xx as usize * step + c] as u32;
                                n += 1;
                            }
                        }
                    }
                    p[y * w + x * step + c] = ((sum + n / 2) / n) as u8;
                }
            }
        }
    }
    let (y, uv) = buf.split_at_mut(w * h);
    plane(y, w, h, 1);
    plane(&mut uv[..w * h / 2], w, h / 2, 2);
}

/// The card's background (`w × h` NV12), drawn once per card and size.
/// `still`: the picture the Video look blurs (the gradient stands in when
/// there is none).
pub fn backdrop(style: &Style, still: Option<(&[u8], usize, usize)>, w: usize, h: usize, m: Matrix) -> Vec<u8> {
    if style.look == Look::Video {
        if let Some(b) = still.and_then(|(s, sw, sh)| blurred_still(s, sw, sh, w, h)) {
            return b;
        }
    }
    let mut out = vec![0u8; w * h * 3 / 2];
    let Some(mut c) = Canvas::new(&mut out, w, h) else { return out };
    match style.look {
        Look::Minimal | Look::Bold => c.clear(yuv(m, style.color)),
        Look::Gradient | Look::Video => {
            // Diagonal, from the background colour (top left) to a darker
            // accent (bottom right).
            let to = lerp(style.accent, (0, 0, 0), 0.35);
            let from = if style.look == Look::Video { lerp(style.color, (0, 0, 0), 0.3) } else { style.color };
            let (yp, uvp) = out.split_at_mut(w * h);
            let k = |x: usize, y: usize| (x as f32 / w as f32 * 0.65 + y as f32 / h as f32 * 0.35).clamp(0.0, 1.0);
            for y in 0..h {
                for x in 0..w {
                    let c = lerp(from, to, k(x, y));
                    yp[y * w + x] = rgb_to_yuv(m, c.0, c.1, c.2)[0];
                }
            }
            for y in 0..h / 2 {
                for x in 0..w / 2 {
                    let c = lerp(from, to, k(2 * x + 1, 2 * y + 1));
                    let [_, u, v] = rgb_to_yuv(m, c.0, c.1, c.2);
                    uvp[y * w + 2 * x] = u;
                    uvp[y * w + 2 * x + 1] = v;
                }
            }
        }
    }
    out
}

/// Where a card is: `t_ms` into `len_ms`, coming in and going out over
/// `fade_ms`.
#[derive(Clone, Copy, Debug)]
pub struct Moment {
    pub t_ms: f32,
    pub len_ms: f32,
    pub fade_ms: f32,
}

impl Moment {
    /// How long each part of a card fades: quick for the intro, slow for
    /// the outro, and never more than a third of the card.
    pub fn new(t_ms: f32, len_ms: f32, outro: bool) -> Moment {
        let fade: f32 = if outro { 1200.0 } else { 450.0 };
        Moment { t_ms, len_ms, fade_ms: fade.min(len_ms / 3.0).max(1.0) }
    }

    fn ease(x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    /// 0 to 1 as the card comes in.
    fn coming_in(&self) -> f32 {
        Self::ease(self.t_ms / self.fade_ms)
    }

    /// 1 to 0 as the card goes out.
    fn going_out(&self) -> f32 {
        Self::ease((self.len_ms - self.t_ms) / self.fade_ms)
    }
}

/// How much of the title the typewriter shows (0 to 1).
fn typed(mo: &Moment, chars: usize) -> f32 {
    // About 45 ms a letter, done by 45% of the card at the latest.
    let span = (chars as f32 * 45.0).min(mo.len_ms * 0.45).max(1.0);
    ((mo.t_ms - mo.fade_ms * 0.3) / span).clamp(0.0, 1.0)
}

/// Draws one card frame: `backdrop` (from [`backdrop`], same size) is copied
/// in, then the logo, the text and the button over it.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    canvas: &mut Canvas,
    backdrop: &[u8],
    fonts: Option<&Fonts>,
    style: &Style,
    text: &Text,
    logo: Option<&Rgba>,
    mo: Moment,
    m: Matrix,
) {
    let (w, h) = (canvas.w, canvas.h);
    let n = w * h * 3 / 2;
    if backdrop.len() >= n {
        canvas.data[..n].copy_from_slice(&backdrop[..n]);
    }
    let in_ = mo.coming_in();
    let alpha = in_.min(mo.going_out());
    if alpha <= 0.0 {
        return;
    }
    let u = unit(w, h);
    let (mut dx, mut dy, mut scale) = (0.0f32, 0.0f32, 1.0f32);
    match style.motion {
        Motion::Rise => dy = (1.0 - in_) * 26.0 * u,
        Motion::Slide => dx = -(1.0 - in_) * 0.06 * w as f32,
        Motion::Zoom => scale = 0.86 + 0.14 * in_,
        Motion::Fade | Motion::Type => {}
    }

    // The area the text keeps to.
    let (area_x, area_w) = if text.end_screen { (0.06 * w as f32, 0.40 * w as f32) } else { (0.0, w as f32) };
    let text_w = area_w * 0.85;

    let big_px = match style.look {
        Look::Minimal => 60.0,
        Look::Bold => 78.0,
        Look::Gradient | Look::Video => 66.0,
    } * u
        * if text.end_screen { 0.8 } else { 1.0 };
    // Text sizes move in whole pixels so the zoom reuses rendered lines.
    let big_px = (big_px * scale).round().max(14.0);
    let small_px = (30.0 * u * scale).round().max(11.0);
    let button_px = (26.0 * u * scale).round().max(10.0);

    let wrap = |s: &str, px: f32, max: usize| -> Vec<String> {
        match fonts {
            Some(f) if !s.trim().is_empty() => {
                let mut l = f.wrap(s.trim(), px, text_w);
                l.truncate(max);
                l
            }
            _ => Vec::new(),
        }
    };
    let big_lines = wrap(&text.big, big_px, 2);
    let small_lines = wrap(&text.small, small_px, 1);
    let big_h = fonts.map_or(0.0, |f| big_lines.iter().map(|l| f.render(l, big_px).h as f32).sum());
    let small_h = fonts.map_or(0.0, |f| small_lines.iter().map(|l| f.render(l, small_px).h as f32).sum());
    let bar = style.look == Look::Bold && !big_lines.is_empty();
    let bar_h = if bar { (8.0 * u).max(3.0) } else { 0.0 };
    let gap = 18.0 * u;
    let button = text.subscribe && fonts.is_some();
    let button_h = if button { button_px * 1.9 } else { 0.0 };
    let mut block_h = big_h;
    if bar {
        block_h += gap + bar_h;
    }
    if small_h > 0.0 {
        block_h += gap + small_h;
    }
    if button {
        block_h += gap * 1.6 + button_h;
    }

    // Logo beside or above the text block.
    let logo_gap = 36.0 * u;
    let (lw, lh) = logo.map_or((0.0, 0.0), |l| (l.w as f32, l.h as f32));
    let has_text = block_h > 0.0;
    let (total_w, total_h) = if style.logo_left && logo.is_some() && has_text {
        let widest = big_lines
            .iter()
            .map(|l| fonts.map_or(0.0, |f| f.width(l, big_px)))
            .chain(small_lines.iter().map(|l| fonts.map_or(0.0, |f| f.width(l, small_px))))
            .fold(0.0f32, f32::max);
        (lw + logo_gap + widest, lh.max(block_h))
    } else {
        let g = if logo.is_some() && has_text { logo_gap } else { 0.0 };
        (lw.max(1.0), lh + g + block_h)
    };
    let top = (h as f32 - total_h) / 2.0 + dy;
    let ink = yuv(m, style.text_color());
    let soft = yuv(m, lerp(style.text_color(), style.color, if style.dark_text() { 0.35 } else { 0.28 }));
    let accent = yuv(m, style.accent);

    // Where the text block is centred, and where it starts.
    let (text_cx, mut y) = if style.logo_left && logo.is_some() && has_text {
        let left = area_x + (area_w - total_w) / 2.0 + dx;
        if let Some(l) = logo {
            canvas.rgba(left.round() as i64, (top + (total_h - lh) / 2.0).round() as i64, &l.data, l.w, l.h, m, alpha);
        }
        // Beside a logo the text lines up on its left edge.
        (None, top + (total_h - block_h) / 2.0)
    } else {
        let cx = area_x + area_w / 2.0 + dx;
        let mut y = top;
        if let Some(l) = logo {
            canvas.rgba((cx - lw / 2.0).round() as i64, y.round() as i64, &l.data, l.w, l.h, m, alpha);
            y += lh + if has_text { logo_gap } else { 0.0 };
        }
        (Some(cx), y)
    };
    let text_left = area_x + (area_w - total_w) / 2.0 + dx + lw + logo_gap;
    let x_for = |line_w: f32| match text_cx {
        Some(cx) => cx - line_w / 2.0,
        None => text_left,
    };

    let Some(f) = fonts else { return };
    // The big line, typed or whole.
    let all: usize = big_lines.iter().map(|l| l.chars().count()).sum();
    let mut left_to_type = if style.motion == Motion::Type { (typed(&mo, all) * all as f32).ceil() as usize } else { all };
    let big_alpha = if style.motion == Motion::Type { mo.going_out() } else { alpha };
    let mut widest = 0.0f32;
    for l in &big_lines {
        let full = f.render(l, big_px);
        let (fw, fh) = (full.w as f32, full.h as f32);
        let x = x_for(fw);
        widest = widest.max(fw);
        let count = l.chars().count();
        let shown: String = l.chars().take(left_to_type.min(count)).collect();
        left_to_type = left_to_type.saturating_sub(count);
        if !shown.is_empty() {
            let k = if shown.len() == l.len() { full } else { f.render(&shown, big_px) };
            canvas.mask(x.round() as i64, y.round() as i64, &k.data, k.w, k.h, ink, big_alpha);
        }
        y += fh;
    }
    if bar {
        y += gap;
        let bw = (widest * 0.35).clamp(40.0 * u, 260.0 * u);
        canvas.round_rect(x_for(bw), y, bw, bar_h, bar_h / 2.0, accent, alpha);
        y += bar_h;
    }
    for l in &small_lines {
        y += gap;
        let k = f.render(l, small_px);
        let c = if style.look == Look::Bold { accent } else { soft };
        canvas.mask(x_for(k.w as f32).round() as i64, y.round() as i64, &k.data, k.w, k.h, c, alpha);
        y += k.h as f32;
    }
    if button {
        y += gap * 1.6;
        let k = f.render("Subscribe", button_px);
        let (bw, bh) = (k.w as f32 + button_px * 1.6, button_h);
        let bx = x_for(bw);
        canvas.round_rect(bx, y, bw, bh, bh / 2.0, yuv(m, SUBSCRIBE_RED), alpha);
        let ty = y + (bh - k.h as f32) / 2.0;
        canvas.mask((bx + (bw - k.w as f32) / 2.0).round() as i64, ty.round() as i64, &k.data, k.w, k.h, yuv(m, (255, 255, 255)), alpha);
    }
}

/// RGB of one limited-range YUV pixel (for the preview picture).
fn to_rgb(m: Matrix, y: u8, u: u8, v: u8) -> [u8; 3] {
    let (kr, kb) = match m {
        Matrix::Bt601 => (0.299f32, 0.114f32),
        Matrix::Bt709 => (0.2126, 0.0722),
    };
    let kg = 1.0 - kr - kb;
    let yy = (y as f32 - 16.0) * 255.0 / 219.0;
    let cb = (u as f32 - 128.0) * 255.0 / 224.0;
    let cr = (v as f32 - 128.0) * 255.0 / 224.0;
    let r = yy + 2.0 * (1.0 - kr) * cr;
    let b = yy + 2.0 * (1.0 - kb) * cb;
    let g = (yy - kr * r - kb * b) / kg;
    [r, g, b].map(|c| c.round().clamp(0.0, 255.0) as u8)
}

/// An NV12 frame as RGB bytes.
pub fn nv12_to_rgb(buf: &[u8], w: usize, h: usize, m: Matrix) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 3);
    let (yp, uvp) = buf.split_at(w * h);
    for y in 0..h {
        for x in 0..w {
            let c = (y / 2) * w + (x / 2) * 2;
            out.extend_from_slice(&to_rgb(m, yp[y * w + x], uvp[c], uvp[c + 1]));
        }
    }
    out
}

/// A made-up screen (a window with lines of text) for previewing the Video
/// look before anything is recorded.
pub fn sample_screen(w: usize, h: usize, m: Matrix) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 3 / 2];
    if let Some(mut c) = Canvas::new(&mut out, w, h) {
        let (wf, hf) = (w as f32, h as f32);
        c.clear(yuv(m, (40, 70, 120)));
        c.round_rect(wf * 0.08, hf * 0.1, wf * 0.84, hf * 0.8, 10.0, yuv(m, (238, 240, 244)), 1.0);
        c.fill_rect((wf * 0.08) as i64, (hf * 0.1) as i64, (wf * 0.84) as i64, (hf * 0.08) as i64, yuv(m, (60, 64, 72)));
        for i in 0..8 {
            let y = hf * (0.25 + i as f32 * 0.07);
            let len = 0.3 + ((i * 37) % 40) as f32 / 100.0;
            let c2 = if i % 3 == 0 { (59, 130, 246) } else { (120, 126, 138) };
            c.round_rect(wf * 0.14, y, wf * 0.7 * len, hf * 0.025, 4.0, yuv(m, c2), 1.0);
        }
    }
    out
}

/// A `w × h` RGB picture of the intro (or the outro) in the middle of its
/// time, as it will look in the video. None when that card is off or empty.
pub fn preview(fx: &Effects, outro: bool, logo: Option<&Rgba>, w: usize, h: usize, fonts: Option<&Fonts>) -> Option<Vec<u8>> {
    let m = Matrix::for_height(h as u32);
    let style = Style::from_effects(fx);
    let text = if outro { Text::outro(fx) } else { Text::intro(fx) };
    if text.big.trim().is_empty() && text.small.trim().is_empty() && logo.is_none() {
        return None;
    }
    let (bw, bh) = logo_box(w, h, &style, text.end_screen);
    let logo = logo.map(|l| l.fit(bw, bh));
    let screen = sample_screen(w, h, m);
    let bg = backdrop(&style, Some((&screen, w, h)), w, h, m);
    let len = if outro { fx.outro_len_ms() } else { fx.intro_len_ms() }.max(1000) as f32;
    // Once everything is in (the typewriter done too).
    let t = if style.motion == Motion::Type { len * 0.6 } else { len / 2.0 };
    let mut buf = vec![0u8; w * h * 3 / 2];
    let mut c = Canvas::new(&mut buf, w, h)?;
    draw(&mut c, &bg, fonts, &style, &text, logo.as_ref(), Moment::new(t, len, outro), m);
    Some(nv12_to_rgb(&buf, w, h, m))
}

/// Standard base64 with padding (for a data URL).
pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Matrix = Matrix::Bt709;

    fn fx() -> Effects {
        Effects { intro: true, outro: true, intro_name: "Toscani TENEKEU".into(), ..Default::default() }
    }

    fn luma_at(buf: &[u8], w: usize, x: usize, y: usize) -> u8 {
        buf[y * w + x]
    }

    #[test]
    fn colours_are_read_from_hex() {
        assert_eq!(parse_hex("#3b82f6"), Some((0x3b, 0x82, 0xf6)));
        assert_eq!(parse_hex("FFF"), Some((255, 255, 255)));
        assert_eq!(parse_hex(" #000000 "), Some((0, 0, 0)));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("red"), None);
        assert_eq!(parse_hex("#ggg"), None);
    }

    #[test]
    fn style_comes_from_the_settings() {
        let mut e = fx();
        assert_eq!(Style::from_effects(&e), Style::default());
        e.card_look = "bold".into();
        e.card_motion = "type".into();
        e.card_color = "#ffffff".into();
        e.logo_size = "large".into();
        e.logo_place = "left".into();
        let s = Style::from_effects(&e);
        assert_eq!((s.look, s.motion, s.color, s.logo_left), (Look::Bold, Motion::Type, (255, 255, 255), true));
        assert!(s.logo_scale > 1.0);
        // Dark text on a light background, white on a dark one.
        assert!(s.dark_text());
        assert!(!Style::default().dark_text());
        // Unknown words fall back to the defaults.
        e.card_look = "neon".into();
        e.card_color = "nope".into();
        let s = Style::from_effects(&e);
        assert_eq!((s.look, s.color), (Look::Minimal, DEFAULT_COLOR));
    }

    #[test]
    fn what_each_card_says() {
        let mut e = fx();
        assert_eq!(Text::intro(&e).big, "Toscani TENEKEU");
        assert_eq!(Text::intro(&e).small, "");
        e.intro_title = "  Deploy with Supabase ".into();
        let t = Text::intro(&e);
        assert_eq!((t.big.as_str(), t.small.as_str()), ("Deploy with Supabase", "Toscani TENEKEU"));
        let o = Text::outro(&e);
        assert_eq!((o.big.as_str(), o.small.as_str()), (OUTRO_TEXT, "Toscani TENEKEU"));
        e.outro_text = "See you next week".into();
        e.subscribe = true;
        e.end_screen = true;
        let o = Text::outro(&e);
        assert_eq!(o.big, "See you next week");
        assert!(o.subscribe && o.end_screen);
    }

    #[test]
    fn backdrops_follow_the_look() {
        let (w, h) = (64, 36);
        let mut s = Style { color: (200, 30, 30), ..Default::default() };
        let plain = backdrop(&s, None, w, h, M);
        let red = rgb_to_yuv(M, 200, 30, 30);
        assert!(plain[..w * h].iter().all(|&y| y == red[0]));
        s.look = Look::Gradient;
        let g = backdrop(&s, None, w, h, M);
        assert_ne!(luma_at(&g, w, 0, 0), luma_at(&g, w, w - 1, h - 1), "a gradient changes across the frame");
        // The Video look blurs and darkens the still it's given.
        s.look = Look::Video;
        let mut still = vec![0u8; 256 * 144 * 3 / 2];
        let mut c = Canvas::new(&mut still, 256, 144).unwrap();
        c.clear(Yuv([235, 128, 128]));
        c.fill_rect(0, 0, 128, 144, Yuv([16, 128, 128]));
        let v = backdrop(&s, Some((&still, 256, 144)), w, h, M);
        let (left, mid, right) = (luma_at(&v, w, 2, 18), luma_at(&v, w, 32, 18), luma_at(&v, w, 61, 18));
        assert!(left < mid && mid < right, "soft edge: {left} {mid} {right}");
        assert!(right < 140, "darkened: {right}");
        // No still: the gradient stands in.
        let none = backdrop(&s, None, w, h, M);
        assert_ne!(luma_at(&none, w, 0, 0), luma_at(&none, w, w - 1, h - 1));
    }

    #[test]
    fn cards_fade_in_and_out_over_their_backdrop() {
        let (w, h) = (320, 180);
        let style = Style::default();
        let bg = backdrop(&style, None, w, h, M);
        let logo = Rgba { data: [255u8, 255, 255, 255].repeat(40 * 20), w: 40, h: 20 };
        let text = Text { big: "Rekko".into(), small: "Toscani".into(), ..Default::default() };
        let mut buf = vec![0u8; w * h * 3 / 2];
        let fonts = Fonts::system();
        for motion in [Motion::Fade, Motion::Rise, Motion::Zoom, Motion::Slide, Motion::Type] {
            let s = Style { motion, ..style };
            let mut c = Canvas::new(&mut buf, w, h).unwrap();
            draw(&mut c, &bg, fonts.as_deref(), &s, &text, Some(&logo), Moment::new(0.0, 3000.0, false), M);
            assert_eq!(buf, bg, "nothing at the very start ({motion:?})");
            let mut c = Canvas::new(&mut buf, w, h).unwrap();
            draw(&mut c, &bg, fonts.as_deref(), &s, &text, Some(&logo), Moment::new(1800.0, 3000.0, false), M);
            assert_ne!(buf, bg, "something shows in the middle ({motion:?})");
            let mut c = Canvas::new(&mut buf, w, h).unwrap();
            draw(&mut c, &bg, fonts.as_deref(), &s, &text, Some(&logo), Moment::new(3000.0, 3000.0, false), M);
            assert_eq!(buf, bg, "nothing at the very end ({motion:?})");
        }
    }

    #[test]
    fn a_logo_alone_is_centred() {
        let (w, h) = (320, 180);
        let logo = Rgba { data: [255u8, 255, 255, 255].repeat(40 * 40), w: 40, h: 40 };
        let text = Text { big: "Rekko".into(), ..Default::default() };
        let mid = Moment::new(1500.0, 3000.0, false);
        let lit = |style: &Style| {
            let bg = backdrop(style, None, w, h, M);
            let mut buf = vec![0u8; w * h * 3 / 2];
            let mut c = Canvas::new(&mut buf, w, h).unwrap();
            // No fonts: only the logo is drawn, so its place is easy to see.
            draw(&mut c, &bg, None, style, &text, Some(&logo), mid, M);
            let xs: Vec<usize> = (0..w).filter(|&x| buf[(h / 2) * w + x] > 200).collect();
            (xs.first().copied(), xs.last().copied())
        };
        let (a, b) = lit(&Style { motion: Motion::Fade, ..Default::default() });
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!((a + b) / 2 >= w / 2 - 4 && (a + b) / 2 <= w / 2 + 4, "centred: {a}..{b}");
    }

    #[test]
    fn the_end_screen_keeps_the_text_left() {
        let Some(fonts) = Fonts::system() else { return };
        let (w, h) = (640, 360);
        let style = Style { motion: Motion::Fade, ..Default::default() };
        let bg = backdrop(&style, None, w, h, M);
        let mut buf = vec![0u8; w * h * 3 / 2];
        let text = Text { big: "Thanks for watching".into(), end_screen: true, subscribe: true, ..Default::default() };
        let mut c = Canvas::new(&mut buf, w, h).unwrap();
        draw(&mut c, &bg, Some(&fonts), &style, &text, None, Moment::new(2000.0, 20_000.0, true), M);
        let changed = |x0: usize, x1: usize| (0..h).any(|y| (x0..x1).any(|x| buf[y * w + x] != bg[y * w + x]));
        assert!(changed(0, w / 2));
        assert!(!changed(w * 6 / 10, w), "the right side stays free");
    }

    #[test]
    fn typewriter_types_then_holds() {
        let mo = |t: f32| Moment::new(t, 3000.0, false);
        assert_eq!(typed(&mo(0.0), 10), 0.0);
        assert!(typed(&mo(300.0), 10) > 0.0 && typed(&mo(300.0), 10) < 1.0);
        assert_eq!(typed(&mo(1400.0), 10), 1.0);
        // A long title is done by 45% of the card even so.
        assert_eq!(typed(&mo(1500.0), 500), 1.0);
    }

    #[test]
    fn preview_is_a_picture_of_the_card() {
        let e = fx();
        let rgb = preview(&e, false, None, 320, 180, Fonts::system().as_deref()).unwrap();
        assert_eq!(rgb.len(), 320 * 180 * 3);
        // Nothing to show: no picture.
        let empty = Effects { intro: true, ..Default::default() };
        assert!(preview(&empty, false, None, 320, 180, None).is_none());
        // The outro always says something.
        assert!(preview(&empty, true, None, 320, 180, None).is_some());
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn yuv_and_back() {
        for m in [Matrix::Bt601, Matrix::Bt709] {
            for c in [(0u8, 0u8, 0u8), (255, 255, 255), (200, 30, 30), (59, 130, 246)] {
                let [y, u, v] = rgb_to_yuv(m, c.0, c.1, c.2);
                let back = to_rgb(m, y, u, v);
                for (a, b) in [c.0, c.1, c.2].iter().zip(back) {
                    assert!((*a as i32 - b as i32).abs() <= 3, "{c:?} -> {back:?}");
                }
            }
        }
    }
}
