//! Camera background: blurred, or removed ("silhouette").
//!
//! A small person-segmentation model (MediaPipe's selfie segmentation,
//! Apache 2.0, built into the app) says which pixels are the person. It runs
//! on its own thread on the newest camera picture whenever it is free, so a
//! slow computer blurs with a slightly older outline instead of slowing the
//! camera down. Each camera picture is then blended between itself and a
//! blurred copy, through the outline (smoothed over time so it doesn't
//! flicker). In silhouette mode the outline goes into the picture's alpha
//! instead: 255 on the person, 0 behind, and the bubble and the video show
//! the person alone in a square-bottomed portrait.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;

/// The model's input and output side.
pub const SIDE: usize = 256;

static MODEL: &[u8] = include_bytes!("../models/selfie_segmentation.onnx");

/// What happens behind the person, for every camera (the Settings choice).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    #[default]
    Off,
    Blur,
    /// Removed: only the person is shown.
    Silhouette,
}

static MODE: AtomicU8 = AtomicU8::new(0);

pub fn set_mode(mode: Background) {
    MODE.store(mode as u8, Ordering::SeqCst);
}

pub fn mode() -> Background {
    match MODE.load(Ordering::SeqCst) {
        1 => Background::Blur,
        2 => Background::Silhouette,
        _ => Background::Off,
    }
}

type SegPlan = Arc<tract_onnx::prelude::TypedSimplePlan>;

/// The model, read once. None if it can't be read (then nothing is blurred).
fn model() -> Option<&'static SegPlan> {
    static CELL: OnceLock<Option<SegPlan>> = OnceLock::new();
    CELL.get_or_init(|| {
        use tract_onnx::prelude::*;
        let t = std::time::Instant::now();
        let built = (|| -> TractResult<SegPlan> {
            tract_onnx::onnx()
                .model_for_read(&mut std::io::Cursor::new(MODEL))?
                .with_input_fact(0, f32::fact([1, SIDE, SIDE, 3]).into())?
                .into_optimized()?
                .into_runnable()
        })();
        match built {
            Ok(m) => {
                log::info!("background blur model ready in {:?}", t.elapsed());
                Some(m)
            }
            Err(e) => {
                log::warn!("background blur model failed to load: {e}");
                None
            }
        }
    })
    .as_ref()
}

/// The person outline for a `SIDE × SIDE` RGB input (0 to 1, row by row):
/// one value per pixel, 1 for the person.
pub fn segment(input: Vec<f32>) -> Option<Vec<f32>> {
    use tract_onnx::prelude::*;
    let model = model()?;
    let tensor: Tensor = tract_ndarray::Array4::from_shape_vec((1, SIDE, SIDE, 3), input).ok()?.into();
    let out = model.run(tvec!(tensor.into())).map_err(|e| log::warn!("background blur: {e}")).ok()?;
    let view = out.first()?.to_plain_array_view::<f32>().ok()?;
    let mask: Vec<f32> = view.iter().copied().collect();
    (mask.len() == SIDE * SIDE).then_some(mask)
}

/// A BGRA picture squeezed into the model's input (area average).
pub fn model_input(bgra: &[u8], w: usize, h: usize) -> Vec<f32> {
    let mut out = vec![0f32; SIDE * SIDE * 3];
    if w == 0 || h == 0 || bgra.len() < w * h * 4 {
        return out;
    }
    for oy in 0..SIDE {
        let (y0, y1) = (oy * h / SIDE, ((oy + 1) * h / SIDE).max(oy * h / SIDE + 1).min(h));
        for ox in 0..SIDE {
            let (x0, x1) = (ox * w / SIDE, ((ox + 1) * w / SIDE).max(ox * w / SIDE + 1).min(w));
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y * w + x) * 4;
                    sum[0] += bgra[o + 2] as u32;
                    sum[1] += bgra[o + 1] as u32;
                    sum[2] += bgra[o] as u32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as f32 * 255.0;
            let o = (oy * SIDE + ox) * 3;
            out[o] = sum[0] as f32 / n;
            out[o + 1] = sum[1] as f32 / n;
            out[o + 2] = sum[2] as f32 / n;
        }
    }
    out
}

/// Shrinks a BGRA picture by `f` (area average), blurs it, and returns it
/// with its size.
fn blurred_small(bgra: &[u8], w: usize, h: usize, f: usize) -> (Vec<[f32; 3]>, usize, usize) {
    let (sw, sh) = ((w / f).max(1), (h / f).max(1));
    let mut small = vec![[0f32; 3]; sw * sh];
    for sy in 0..sh {
        let (y0, y1) = (sy * h / sh, ((sy + 1) * h / sh).min(h));
        for sx in 0..sw {
            let (x0, x1) = (sx * w / sw, ((sx + 1) * w / sw).min(w));
            let mut acc = [0f32; 3];
            for y in y0..y1 {
                for x in x0..x1 {
                    let o = (y * w + x) * 4;
                    acc[0] += bgra[o] as f32;
                    acc[1] += bgra[o + 1] as f32;
                    acc[2] += bgra[o + 2] as f32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)).max(1) as f32;
            small[sy * sw + sx] = acc.map(|v| v / n);
        }
    }
    // Three box passes each way: close to a gaussian.
    let r = 2usize;
    for _ in 0..3 {
        small = box_pass(&small, sw, sh, r, true);
        small = box_pass(&small, sw, sh, r, false);
    }
    (small, sw, sh)
}

fn box_pass(src: &[[f32; 3]], w: usize, h: usize, r: usize, horizontal: bool) -> Vec<[f32; 3]> {
    let mut out = vec![[0f32; 3]; w * h];
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if horizontal { line * w + i } else { i * w + line };
    for line in 0..lines {
        for i in 0..len {
            let (a, b) = (i.saturating_sub(r), (i + r).min(len - 1));
            let mut acc = [0f32; 3];
            for j in a..=b {
                let p = src[at(line, j)];
                acc[0] += p[0];
                acc[1] += p[1];
                acc[2] += p[2];
            }
            let n = (b - a + 1) as f32;
            out[at(line, i)] = acc.map(|v| v / n);
        }
    }
    out
}

/// Bilinear taps along one axis: for each output index, the two grid
/// indices and the weight of the second, mapping `n` outputs onto `len`.
fn taps(n: usize, len: usize) -> Vec<(usize, usize, f32)> {
    let scale = len as f32 / n as f32;
    (0..n)
        .map(|i| {
            let f = ((i as f32 + 0.5) * scale - 0.5).clamp(0.0, (len - 1) as f32);
            let a = f as usize;
            (a, (a + 1).min(len - 1), f - a as f32)
        })
        .collect()
}

/// Blends a BGRA picture with a blurred copy of itself: the person (`mask`,
/// `SIDE × SIDE`, 1 = person) stays sharp, the rest is blurred.
pub fn apply(bgra: &mut [u8], w: usize, h: usize, mask: &[f32]) {
    if w == 0 || h == 0 || bgra.len() < w * h * 4 || mask.len() < SIDE * SIDE {
        return;
    }
    let f = (w.max(h) / 80).max(2);
    let (bg, bw, bh) = blurred_small(bgra, w, h, f);
    let (mxs, mys) = (taps(w, SIDE), taps(h, SIDE));
    let (bxs, bys) = (taps(w, bw), taps(h, bh));
    let mut keep_row = vec![0f32; w];
    for y in 0..h {
        let (ma, mb, mt) = mys[y];
        let (r0, r1) = (&mask[ma * SIDE..][..SIDE], &mask[mb * SIDE..][..SIDE]);
        let mut any = false;
        for (x, k) in keep_row.iter_mut().enumerate() {
            let (a, b, t) = mxs[x];
            let top = r0[a] + (r0[b] - r0[a]) * t;
            let bottom = r1[a] + (r1[b] - r1[a]) * t;
            let raw = top + (bottom - top) * mt;
            // Firm up the edge a little: smoothstep between 0.3 and 0.7.
            let s = ((raw - 0.3) * 2.5).clamp(0.0, 1.0);
            *k = s * s * (3.0 - 2.0 * s);
            any |= *k < 0.999;
        }
        if !any {
            continue;
        }
        let (ba, bb, bt) = bys[y];
        let (g0, g1) = (&bg[ba * bw..][..bw], &bg[bb * bw..][..bw]);
        let row = &mut bgra[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let keep = keep_row[x];
            if keep >= 0.999 {
                continue;
            }
            let (a, b, t) = bxs[x];
            let o = x * 4;
            for c in 0..3 {
                let top = g0[a][c] + (g0[b][c] - g0[a][c]) * t;
                let bottom = g1[a][c] + (g1[b][c] - g1[a][c]) * t;
                let blurred = top + (bottom - top) * bt;
                let v = row[o + c] as f32 * keep + blurred * (1.0 - keep);
                row[o + c] = (v + 0.5) as u8;
            }
        }
    }
}

/// Writes the person outline (`mask`, `SIDE × SIDE`, 1 = person) into the
/// alpha of a BGRA picture: opaque on the person, see-through behind. The
/// colours are left as they are.
pub fn cut_out(bgra: &mut [u8], w: usize, h: usize, mask: &[f32]) {
    if w == 0 || h == 0 || bgra.len() < w * h * 4 || mask.len() < SIDE * SIDE {
        return;
    }
    let (mxs, mys) = (taps(w, SIDE), taps(h, SIDE));
    for y in 0..h {
        let (ma, mb, mt) = mys[y];
        let (r0, r1) = (&mask[ma * SIDE..][..SIDE], &mask[mb * SIDE..][..SIDE]);
        let row = &mut bgra[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let (a, b, t) = mxs[x];
            let top = r0[a] + (r0[b] - r0[a]) * t;
            let bottom = r1[a] + (r1[b] - r1[a]) * t;
            let raw = top + (bottom - top) * mt;
            // A slightly firmer edge than the blur's: hair stays, halos go.
            let s = ((raw - 0.35) * 3.0).clamp(0.0, 1.0);
            row[x * 4 + 3] = (s * s * (3.0 - 2.0 * s) * 255.0 + 0.5) as u8;
        }
    }
}

/// Sets every alpha of a BGRA picture to opaque (cameras may send anything there).
pub fn opaque(bgra: &mut [u8]) {
    bgra.chunks_exact_mut(4).for_each(|p| p[3] = 255);
}

/// Blurs or cuts out the background of the pictures of one camera.
pub struct Blur {
    to_worker: Option<SyncSender<Vec<f32>>>,
    latest: Arc<Mutex<Option<Arc<Vec<f32>>>>>,
    smoothed: Vec<f32>,
    seen: Option<Arc<Vec<f32>>>,
}

impl Default for Blur {
    fn default() -> Self {
        Self::new()
    }
}

impl Blur {
    pub fn new() -> Self {
        Blur { to_worker: None, latest: Arc::new(Mutex::new(None)), smoothed: Vec::new(), seen: None }
    }

    fn worker(&mut self) -> Option<&SyncSender<Vec<f32>>> {
        if self.to_worker.is_none() {
            let (tx, rx) = sync_channel::<Vec<f32>>(1);
            let latest = self.latest.clone();
            let spawned = std::thread::Builder::new().name("rekko-blur".into()).spawn(move || {
                // Ends when the camera (and so the sender) goes away.
                while let Ok(input) = rx.recv() {
                    let started = std::time::Instant::now();
                    let found = segment(input);
                    // At most about 8 outlines a second: enough for a person
                    // moving, and it leaves the computer room to record.
                    let rest = std::time::Duration::from_millis(120).saturating_sub(started.elapsed());
                    std::thread::sleep(rest);
                    match found {
                        Some(mask) => *latest.lock() = Some(Arc::new(mask)),
                        None => {
                            if model().is_none() {
                                break;
                            }
                        }
                    }
                }
            });
            if spawned.is_err() {
                return None;
            }
            self.to_worker = Some(tx);
        }
        self.to_worker.as_ref()
    }

    /// Blurs or removes the background of `bgra` (`mode` is normally
    /// [`mode()`]). Returns true when the alpha holds the person's outline
    /// (silhouette); otherwise the picture is opaque. The first pictures
    /// pass through whole until the first outline is ready.
    pub fn process(&mut self, bgra: &mut [u8], w: usize, h: usize, mode: Background) -> bool {
        opaque(bgra);
        if mode == Background::Off {
            self.smoothed.clear();
            self.seen = None;
            return false;
        }
        if let Some(tx) = self.worker() {
            match tx.try_send(model_input(bgra, w, h)) {
                Ok(()) | Err(TrySendError::Full(_)) => {}
                Err(TrySendError::Disconnected(_)) => self.to_worker = None,
            }
        }
        let newest = self.latest.lock().clone();
        if let Some(mask) = newest {
            if !self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, &mask)) {
                if self.smoothed.len() != mask.len() {
                    self.smoothed = mask.to_vec();
                } else {
                    for (s, m) in self.smoothed.iter_mut().zip(mask.iter()) {
                        *s = *s * 0.35 + m * 0.65;
                    }
                }
                self.seen = Some(mask);
            }
        }
        if self.smoothed.len() != SIDE * SIDE {
            return false;
        }
        if mode == Background::Silhouette {
            cut_out(bgra, w, h, &self.smoothed);
            true
        } else {
            apply(bgra, w, h, &self.smoothed);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let mut out = Vec::with_capacity(w * h * 4);
        for y in 0..h {
            for x in 0..w {
                let [b, g, r] = f(x, y);
                out.extend_from_slice(&[b, g, r, 255]);
            }
        }
        out
    }

    #[test]
    fn input_is_rgb_from_0_to_1() {
        let pic = picture(512, 300, |_, _| [0, 128, 255]);
        let input = model_input(&pic, 512, 300);
        assert_eq!(input.len(), SIDE * SIDE * 3);
        assert!((input[0] - 1.0).abs() < 1e-6 && (input[1] - 128.0 / 255.0).abs() < 1e-6 && input[2] == 0.0);
        let small = picture(100, 80, |x, _| if x < 50 { [0, 0, 0] } else { [255, 255, 255] });
        let input = model_input(&small, 100, 80);
        assert_eq!(input[0], 0.0);
        assert_eq!(input[(SIDE - 1) * 3], 1.0);
    }

    #[test]
    fn person_stays_sharp_and_background_blurs() {
        let (w, h) = (160, 120);
        // Fine checkerboard everywhere: blurring turns it grey.
        let mut pic = picture(w, h, |x, y| if (x + y) % 2 == 0 { [0, 0, 0] } else { [255, 255, 255] });
        let original = pic.clone();
        // Person in the left half.
        let mask: Vec<f32> = (0..SIDE * SIDE).map(|i| if i % SIDE < SIDE / 2 - 20 { 1.0 } else { 0.0 }).collect();
        apply(&mut pic, w, h, &mask);
        let o = (60 * w + 10) * 4;
        assert_eq!(&pic[o..o + 4], &original[o..o + 4], "person untouched");
        let o = (60 * w + 150) * 4;
        assert!((pic[o] as i32 - 128).abs() < 30, "background blurred to grey: {}", pic[o]);
        assert_eq!(pic[o + 3], 255);
    }

    #[test]
    fn nothing_happens_when_off_or_on_bad_input() {
        let mut pic = picture(8, 8, |_, _| [1, 2, 3]);
        let copy = pic.clone();
        assert!(!Blur::new().process(&mut pic, 8, 8, Background::Off));
        assert_eq!(pic, copy);
        apply(&mut pic, 8, 8, &[0.0; 3]);
        assert_eq!(pic, copy);
    }

    #[test]
    fn silhouette_keeps_the_person_and_clears_the_rest() {
        let (w, h) = (160, 120);
        let mut pic = picture(w, h, |x, y| if (x + y) % 2 == 0 { [0, 0, 0] } else { [255, 255, 255] });
        let original = pic.clone();
        let mask: Vec<f32> = (0..SIDE * SIDE).map(|i| if i % SIDE < SIDE / 2 - 20 { 1.0 } else { 0.0 }).collect();
        cut_out(&mut pic, w, h, &mask);
        let o = (60 * w + 10) * 4;
        assert_eq!(&pic[o..o + 4], &original[o..o + 4], "person untouched and opaque");
        let o = (60 * w + 150) * 4;
        assert_eq!(&pic[o..o + 3], &original[o..o + 3], "colours kept");
        assert_eq!(pic[o + 3], 0, "background see-through");
    }

    #[test]
    fn cameras_alpha_is_made_opaque() {
        let mut pic: Vec<u8> = (0..4 * 4).flat_map(|_| [1, 2, 3, 0]).collect();
        assert!(!Blur::new().process(&mut pic, 4, 4, Background::Off));
        assert!(pic.chunks_exact(4).all(|p| p == [1, 2, 3, 255]));
    }

    #[test]
    fn model_loads_and_finds_nobody_in_a_flat_picture() {
        let input = model_input(&picture(64, 64, |_, _| [128, 128, 128]), 64, 64);
        let mask = segment(input).expect("model runs");
        assert_eq!(mask.len(), SIDE * SIDE);
        assert!(mask.iter().all(|v| v.is_finite() && *v >= 0.0 && *v <= 1.0));
        assert!(mask.iter().filter(|v| **v > 0.5).count() < SIDE * SIDE / 20);
    }

    #[test]
    fn model_finds_a_person_in_a_real_photo() {
        // Only where the test photo is on disk (it isn't part of the project).
        let Ok(img) = std::env::var("REKKO_BLUR_PHOTO") else { return };
        let img = image::open(img).unwrap().to_rgba8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let mut bgra = img.into_raw();
        bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        let mask = segment(model_input(&bgra, w, h)).unwrap();
        let share = mask.iter().filter(|v| **v > 0.5).count() as f32 / mask.len() as f32;
        assert!(share > 0.2 && share < 0.9, "{share}");
    }

    #[test]
    fn blur_switches_on_with_the_first_outline() {
        set_mode(Background::Silhouette);
        assert_eq!(mode(), Background::Silhouette);
        set_mode(Background::Off);
        assert_eq!(mode(), Background::Off);
        let (w, h) = (96, 64);
        let pic0 = picture(w, h, |x, y| if (x + y) % 2 == 0 { [0, 0, 0] } else { [255, 255, 255] });
        let mut b = Blur::new();
        let mut first = pic0.clone();
        b.process(&mut first, w, h, Background::Blur);
        // Wait for the worker's outline, then the background is blurred.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut pic = pic0.clone();
        while std::time::Instant::now() < deadline {
            pic = pic0.clone();
            b.process(&mut pic, w, h, Background::Blur);
            if pic != pic0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_ne!(pic, pic0, "nobody in a checkerboard: it gets blurred");
        // Silhouette with the same outline: see-through, colours kept.
        let mut cut = pic0.clone();
        assert!(b.process(&mut cut, w, h, Background::Silhouette));
        assert!(cut.chunks_exact(4).all(|p| p[3] < 128));
    }
}
