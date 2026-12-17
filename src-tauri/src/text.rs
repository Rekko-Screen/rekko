//! Text for videos: keystrokes, subtitles and the intro name, rendered as
//! 8-bit coverage masks (`paint::Canvas::mask` blends them in).
//!
//! Uses the fonts already on the PC (Segoe UI on Windows), with fallback
//! fonts for characters it lacks (accents are in Segoe UI; Chinese,
//! Japanese, Korean, Hindi… come from other Windows fonts, loaded only when
//! a character needs them). Platform independent apart from where the font
//! files are.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use ab_glyph::{point, Font, FontVec, GlyphId, PxScale, ScaleFont};
use parking_lot::Mutex;

/// A line of text as coverage (0 to 255 per pixel).
#[derive(Debug)]
pub struct Mask {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// A font file and, once read, the font.
struct Slot {
    path: PathBuf,
    index: u32,
    font: OnceLock<Option<FontVec>>,
}

impl Slot {
    fn get(&self) -> Option<&FontVec> {
        self.font
            .get_or_init(|| {
                let data = std::fs::read(&self.path).ok()?;
                FontVec::try_from_vec_and_index(data, self.index).ok()
            })
            .as_ref()
    }
}

pub struct Fonts {
    /// The main font first, then fallbacks in order.
    slots: Vec<Slot>,
    cache: Mutex<HashMap<(String, u32), Arc<Mask>>>,
}

/// Font files to try, in order: the first that exists is the main font.
fn candidates() -> Vec<(PathBuf, u32)> {
    let mut out = Vec::new();
    if cfg!(windows) {
        let dir = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
        for (name, index) in [
            ("seguisb.ttf", 0),  // Segoe UI Semibold
            ("segoeuib.ttf", 0), // Segoe UI Bold
            ("segoeui.ttf", 0),
            ("arial.ttf", 0),
            ("seguisym.ttf", 0), // symbols and arrows
            ("msyh.ttc", 0),     // Chinese
            ("YuGothM.ttc", 0),  // Japanese
            ("malgun.ttf", 0),   // Korean
            ("Nirmala.ttf", 0),  // Indian scripts
            ("tahoma.ttf", 0),   // Arabic, Hebrew, Thai
            ("ebrima.ttf", 0),   // African scripts
        ] {
            out.push((dir.join(name), index));
        }
    } else {
        for p in [
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/System/Library/Fonts/Helvetica.ttc",
        ] {
            out.push((PathBuf::from(p), 0));
        }
    }
    out
}

impl Fonts {
    /// The fonts of this PC; `None` if none could be read.
    pub fn system() -> Option<Arc<Fonts>> {
        static FONTS: OnceLock<Option<Arc<Fonts>>> = OnceLock::new();
        FONTS.get_or_init(|| Fonts::from_files(candidates())).clone()
    }

    pub fn from_files(files: Vec<(PathBuf, u32)>) -> Option<Arc<Fonts>> {
        let slots: Vec<Slot> = files
            .into_iter()
            .filter(|(p, _)| p.is_file())
            .map(|(path, index)| Slot { path, index, font: OnceLock::new() })
            .collect();
        // The main font must load.
        let first = slots.iter().position(|s| s.get().is_some())?;
        let slots = slots.into_iter().skip(first).collect();
        Some(Arc::new(Fonts { slots, cache: Mutex::new(HashMap::new()) }))
    }

    fn main(&self) -> &FontVec {
        self.slots[0].get().expect("checked when loaded")
    }

    /// The font that has `c` (the main font if none has it).
    fn font_for(&self, c: char) -> (&FontVec, GlyphId) {
        for s in &self.slots {
            if let Some(f) = s.get() {
                let id = f.glyph_id(c);
                if id.0 != 0 {
                    return (f, id);
                }
            }
        }
        let f = self.main();
        (f, f.glyph_id(c))
    }

    /// Height of a line at `px`, and where its baseline is.
    fn line(&self, px: f32) -> (f32, f32) {
        let s = self.main().as_scaled(PxScale::from(px));
        (s.ascent() - s.descent(), s.ascent())
    }

    /// Width of `text` at `px` pixels.
    pub fn width(&self, text: &str, px: f32) -> f32 {
        let mut x = 0.0;
        let mut prev: Option<(GlyphId, *const FontVec)> = None;
        for c in text.chars() {
            let (f, id) = self.font_for(c);
            let s = f.as_scaled(PxScale::from(px));
            if let Some((p, pf)) = prev {
                if std::ptr::eq(pf, f) {
                    x += s.kern(p, id);
                }
            }
            x += s.h_advance(id);
            prev = Some((id, f as *const FontVec));
        }
        x
    }

    /// Renders one line of `text` at `px` pixels (cached).
    pub fn render(&self, text: &str, px: f32) -> Arc<Mask> {
        let key = (text.to_string(), px.to_bits());
        if let Some(m) = self.cache.lock().get(&key) {
            return m.clone();
        }
        let (line_h, ascent) = self.line(px);
        let w = (self.width(text, px).ceil() as usize + 2).max(1);
        let h = (line_h.ceil() as usize).max(1);
        let mut data = vec![0u8; w * h];
        let mut x = 1.0f32;
        let mut prev: Option<(GlyphId, *const FontVec)> = None;
        for c in text.chars() {
            let (f, id) = self.font_for(c);
            let s = f.as_scaled(PxScale::from(px));
            if let Some((p, pf)) = prev {
                if std::ptr::eq(pf, f) {
                    x += s.kern(p, id);
                }
            }
            let glyph = id.with_scale_and_position(PxScale::from(px), point(x, ascent));
            if let Some(o) = f.outline_glyph(glyph) {
                let b = o.px_bounds();
                o.draw(|gx, gy, cov| {
                    let (px_, py_) = (b.min.x as i64 + gx as i64, b.min.y as i64 + gy as i64);
                    if px_ >= 0 && py_ >= 0 && (px_ as usize) < w && (py_ as usize) < h {
                        let v = &mut data[py_ as usize * w + px_ as usize];
                        *v = (*v).max((cov.clamp(0.0, 1.0) * 255.0).round() as u8);
                    }
                });
            }
            x += s.h_advance(id);
            prev = Some((id, f as *const FontVec));
        }
        let mask = Arc::new(Mask { w, h, data });
        let mut cache = self.cache.lock();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(key, mask.clone());
        mask
    }

    /// Splits `text` into lines no wider than `max_w` at `px`, at spaces
    /// (a word longer than a line is cut where it must).
    pub fn wrap(&self, text: &str, px: f32, max_w: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        for word in text.split_whitespace() {
            let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if self.width(&candidate, px) <= max_w {
                line = candidate;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word on its own still too wide: cut it.
            let mut piece = String::new();
            for c in word.chars() {
                piece.push(c);
                if self.width(&piece, px) > max_w && piece.chars().count() > 1 {
                    piece.pop();
                    lines.push(std::mem::take(&mut piece));
                    piece.push(c);
                }
            }
            line = piece;
        }
        if !line.is_empty() {
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fonts() -> Option<Arc<Fonts>> {
        let f = Fonts::system();
        if f.is_none() {
            eprintln!("no system font: text tests skipped");
        }
        f
    }

    #[test]
    fn renders_text_with_ink_and_size() {
        let Some(f) = fonts() else { return };
        let m = f.render("Ctrl + S", 40.0);
        assert!(m.w > 80 && m.w < 400, "{}", m.w);
        assert!(m.h >= 40 && m.h <= 70, "{}", m.h);
        let ink = m.data.iter().filter(|&&v| v > 128).count();
        assert!(ink > 200, "{ink}");
        // Wider text, wider mask; empty text, empty mask.
        assert!(f.render("Ctrl + Shift + S", 40.0).w > m.w);
        assert!(f.render("", 40.0).data.iter().all(|&v| v == 0));
        // Cached: same mask object.
        assert!(Arc::ptr_eq(&m, &f.render("Ctrl + S", 40.0)));
    }

    #[test]
    fn accents_render() {
        let Some(f) = fonts() else { return };
        let plain = f.render("e", 40.0);
        let acc = f.render("é", 40.0);
        let ink = |m: &Mask| m.data.iter().map(|&v| v as u32).sum::<u32>();
        assert!(ink(&acc) > ink(&plain));
    }

    #[test]
    fn wraps_at_spaces_and_cuts_long_words() {
        let Some(f) = fonts() else { return };
        let text = "the quick brown fox jumps over the lazy dog again and again";
        let lines = f.wrap(text, 30.0, 300.0);
        assert!(lines.len() >= 2);
        for l in &lines {
            assert!(f.width(l, 30.0) <= 300.0, "{l}");
        }
        assert_eq!(lines.join(" "), text);
        let long = f.wrap("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 30.0, 100.0);
        assert!(long.len() > 2);
        for l in &long {
            assert!(f.width(l, 30.0) <= 100.0);
        }
        assert!(f.wrap("   ", 30.0, 100.0).is_empty());
    }

    #[test]
    fn missing_fonts_mean_none() {
        assert!(Fonts::from_files(vec![(PathBuf::from("/nope/none.ttf"), 0)]).is_none());
    }
}
