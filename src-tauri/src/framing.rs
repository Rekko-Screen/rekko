//! Frame geometry for recordings: which part of the captured frame is
//! recorded (the whole frame, or a selected area), the size of the video
//! (the resolution preset), and the video bitrate for that size.
//!
//! Platform independent and free of dependencies so it can be unit-tested
//! anywhere; `recorder.rs` decides, `mf_writer::FrameReader` crops and scales.

/// A rectangle in pixels, with its top-left corner at (`x`, `y`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// What a recording reads from each captured frame and the video size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framing {
    /// The part of the captured frame that is recorded. Its size stays fixed
    /// for the whole recording (fixing the scale); a later frame that doesn't
    /// cover it (e.g. a recorded window got smaller) is padded with black.
    pub region: Area,
    /// Video size: even, never larger than `region`.
    pub width: u32,
    pub height: u32,
}

impl Framing {
    /// True when the region is recorded pixel for pixel (no scaling).
    pub fn is_unscaled(&self) -> bool {
        self.width == self.region.width && self.height == self.region.height
    }
}

fn even(v: u32) -> u32 {
    v & !1
}

/// The part of a `frame_w × frame_h` frame to record: the whole frame, or
/// `area` clipped to the frame. Width and height are rounded down to even
/// numbers (NV12 needs that). `None` when less than 2 × 2 pixels are left.
pub fn crop(frame_w: u32, frame_h: u32, area: Option<Area>) -> Option<Area> {
    let a = area.unwrap_or(Area { x: 0, y: 0, width: frame_w, height: frame_h });
    let x = a.x.min(frame_w);
    let y = a.y.min(frame_h);
    let width = even(a.width.min(frame_w - x));
    let height = even(a.height.min(frame_h - y));
    (width >= 2 && height >= 2).then_some(Area { x, y, width, height })
}

/// Video size for a `src_w × src_h` picture. `target_height` is the chosen
/// resolution preset (`None` = the source resolution): the height becomes
/// the preset, the width follows the source's aspect ratio. Never scales up,
/// and keeps both sides within `max_dim` (scaling down further if needed).
/// Both results are even and at least 2.
pub fn output_size(src_w: u32, src_h: u32, target_height: Option<u32>, max_dim: u32) -> (u32, u32) {
    let (full_w, full_h) = (even(src_w).max(2), even(src_h).max(2));
    let (sw, sh) = (full_w as f64, full_h as f64);
    // The preset applies only when it is smaller than the source.
    let preset = target_height.map(even).filter(|&t| t >= 2 && t < full_h);
    let max = max_dim.max(2) as f64;
    let fit = (max / sw).min(max / sh);
    let scale = preset.map_or(1.0, |t| t as f64 / sh).min(fit);
    if scale >= 1.0 {
        return (full_w, full_h);
    }
    // Nearest even number, at least 2.
    let side = |v: f64| (((v * scale / 2.0).round() as u32) * 2).max(2);
    // The preset height is used exactly unless the size limit lowered it.
    let h = match preset {
        Some(t) if fit * sh >= t as f64 => t,
        _ => side(sh),
    };
    (side(sw).min(full_w), h.min(full_h))
}

/// Everything about the first frame of a recording: crop it to `area` (if
/// any), then size the video for the preset.
pub fn plan(frame_w: u32, frame_h: u32, area: Option<Area>, target_height: Option<u32>, max_dim: u32) -> Option<Framing> {
    let region = crop(frame_w, frame_h, area)?;
    let (width, height) = output_size(region.width, region.height, target_height, max_dim);
    Some(Framing { region, width, height })
}

/// The part of `region` that a `frame_w × frame_h` frame actually covers, as
/// `(left, top, right, bottom)` in frame pixels. `None` when it covers none.
pub fn copy_box(region: Area, frame_w: u32, frame_h: u32) -> Option<(u32, u32, u32, u32)> {
    let right = region.x.saturating_add(region.width).min(frame_w);
    let bottom = region.y.saturating_add(region.height).min(frame_h);
    (right > region.x && bottom > region.y).then_some((region.x, region.y, right, bottom))
}

/// The four bars of a `thickness`-pixel outline drawn just outside an
/// `x, y, w × h` rectangle (top, bottom, left, right), each as
/// `(x, y, width, height)`. Nothing of it covers the rectangle itself.
pub fn outline_bars(x: i32, y: i32, w: u32, h: u32, thickness: u32) -> [(i32, i32, u32, u32); 4] {
    let t = thickness as i32;
    [
        (x - t, y - t, w + 2 * thickness, thickness),
        (x - t, y + h as i32, w + 2 * thickness, thickness),
        (x - t, y, thickness, h),
        (x + w as i32, y, thickness, h),
    ]
}

/// Video bitrate (bits per second) for a `w × h` video at `fps`.
///
/// One fixed quality level for screen content: about 8 Mbps at 1080p30,
/// proportional to the pixel count, and growing more slowly than the frame
/// rate (consecutive frames differ less at higher rates): ×1.5 at 60 fps.
/// Small videos get at least 500 kbps; the top is 80 Mbps.
pub fn bitrate(w: u32, h: u32, fps: u32) -> u32 {
    const BPS_1080P30: f64 = 8_000_000.0;
    let pixels = w as f64 * h as f64 / (1920.0 * 1080.0);
    let rate = (fps.max(1) as f64 / 30.0).powf(0.585);
    (BPS_1080P30 * pixels * rate).clamp(500_000.0, 80_000_000.0) as u32
}

/// The video bitrate for a quality choice: an exact kbps when one is set,
/// otherwise `bitrate` scaled by the level.
pub fn bitrate_for(w: u32, h: u32, fps: u32, q: &crate::formats::Quality) -> u32 {
    if q.video_kbps > 0 {
        return (q.video_kbps as u64 * 1000).clamp(500_000, 80_000_000) as u32;
    }
    (bitrate(w, h, fps) as f64 * q.video.factor()).clamp(500_000.0, 80_000_000.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: u32, y: u32, width: u32, height: u32) -> Area {
        Area { x, y, width, height }
    }

    #[test]
    fn crop_whole_frame_and_areas() {
        assert_eq!(crop(1920, 1080, None), Some(area(0, 0, 1920, 1080)));
        assert_eq!(crop(1367, 769, None), Some(area(0, 0, 1366, 768)));
        assert_eq!(crop(1920, 1080, Some(area(100, 50, 1280, 720))), Some(area(100, 50, 1280, 720)));
        // Odd sizes are rounded down to even.
        assert_eq!(crop(1920, 1080, Some(area(1, 3, 641, 481))), Some(area(1, 3, 640, 480)));
        // Clipped to the frame.
        assert_eq!(crop(1920, 1080, Some(area(1800, 1000, 400, 400))), Some(area(1800, 1000, 120, 80)));
        assert_eq!(crop(1920, 1080, Some(area(0, 0, u32::MAX, u32::MAX))), Some(area(0, 0, 1920, 1080)));
    }

    #[test]
    fn crop_rejects_empty() {
        assert_eq!(crop(1920, 1080, Some(area(1920, 0, 100, 100))), None);
        assert_eq!(crop(1920, 1080, Some(area(1919, 0, 100, 100))), None);
        assert_eq!(crop(1920, 1080, Some(area(10, 10, 1, 100))), None);
        assert_eq!(crop(0, 0, None), None);
        assert_eq!(crop(1, 1, None), None);
    }

    #[test]
    fn original_keeps_the_source_size() {
        assert_eq!(output_size(1920, 1080, None, 4096), (1920, 1080));
        assert_eq!(output_size(1280, 720, None, 4096), (1280, 720));
        assert_eq!(output_size(1367, 769, None, 4096), (1366, 768));
    }

    #[test]
    fn presets_set_the_height_and_keep_the_shape() {
        assert_eq!(output_size(3840, 2160, Some(1080), 4096), (1920, 1080));
        assert_eq!(output_size(3840, 2160, Some(720), 4096), (1280, 720));
        assert_eq!(output_size(1920, 1080, Some(480), 4096), (854, 480));
        assert_eq!(output_size(1920, 1080, Some(360), 4096), (640, 360));
        assert_eq!(output_size(1920, 1080, Some(240), 4096), (426, 240));
        assert_eq!(output_size(1920, 1080, Some(144), 4096), (256, 144));
        // 16:10 and ultrawide screens, and a tall area.
        assert_eq!(output_size(2560, 1600, Some(1080), 4096), (1728, 1080));
        assert_eq!(output_size(3440, 1440, Some(720), 4096), (1720, 720));
        assert_eq!(output_size(600, 1000, Some(480), 4096), (288, 480));
        // Every result is even.
        for t in [2160, 1440, 1080, 720, 480, 360, 240, 144] {
            for (w, h) in [(1366, 768), (1000, 999), (777, 555), (2256, 1504)] {
                let (ow, oh) = output_size(w, h, Some(t), 4096);
                assert!(ow % 2 == 0 && oh % 2 == 0, "{w}x{h} @ {t} -> {ow}x{oh}");
                assert!(ow <= w && oh <= h, "{w}x{h} @ {t} -> {ow}x{oh} upscaled");
            }
        }
    }

    #[test]
    fn presets_never_upscale() {
        assert_eq!(output_size(1280, 720, Some(1080), 4096), (1280, 720));
        assert_eq!(output_size(1280, 720, Some(720), 4096), (1280, 720));
        assert_eq!(output_size(640, 200, Some(2160), 4096), (640, 200));
    }

    #[test]
    fn stays_within_the_encoder_limit() {
        // 5120 × 1440 is wider than H.264 allows: scaled down to fit.
        assert_eq!(output_size(5120, 1440, None, 4096), (4096, 1152));
        assert_eq!(output_size(5120, 1440, Some(1440), 4096), (4096, 1152));
        assert_eq!(output_size(5120, 1440, Some(720), 4096), (2560, 720));
        assert_eq!(output_size(7680, 4320, Some(2160), 4096), (3840, 2160));
    }

    #[test]
    fn plan_crops_then_scales() {
        let f = plan(3840, 2160, Some(area(100, 100, 1921, 1081)), Some(720), 4096).unwrap();
        assert_eq!(f.region, area(100, 100, 1920, 1080));
        assert_eq!((f.width, f.height), (1280, 720));
        assert!(!f.is_unscaled());
        let f = plan(1920, 1080, None, None, 4096).unwrap();
        assert!(f.is_unscaled());
        assert_eq!(plan(1920, 1080, Some(area(2000, 0, 10, 10)), None, 4096), None);
    }

    #[test]
    fn copy_box_clips_to_the_frame() {
        let r = area(100, 50, 640, 480);
        assert_eq!(copy_box(r, 1920, 1080), Some((100, 50, 740, 530)));
        assert_eq!(copy_box(r, 700, 500), Some((100, 50, 700, 500)));
        assert_eq!(copy_box(r, 100, 1080), None);
        assert_eq!(copy_box(r, 1920, 50), None);
    }

    #[test]
    fn outline_surrounds_the_area() {
        let bars = outline_bars(100, 50, 640, 480, 2);
        assert_eq!(bars, [(98, 48, 644, 2), (98, 530, 644, 2), (98, 50, 2, 480), (740, 50, 2, 480)]);
        // No bar overlaps the area.
        for (bx, by, bw, bh) in bars {
            let apart = bx + bw as i32 <= 100 || bx >= 740 || by + bh as i32 <= 50 || by >= 530;
            assert!(apart, "{bx},{by} {bw}x{bh}");
        }
    }

    #[test]
    fn bitrates() {
        let mbps = |w, h, fps| bitrate(w, h, fps) as f64 / 1e6;
        assert!((mbps(1920, 1080, 30) - 8.0).abs() < 0.01);
        assert!((mbps(1920, 1080, 60) - 12.0).abs() < 0.1);
        assert!((mbps(1280, 720, 30) - 3.56).abs() < 0.01);
        assert!((mbps(3840, 2160, 30) - 32.0).abs() < 0.01);
        assert!(mbps(1920, 1080, 15) < 8.0);
        assert_eq!(bitrate(256, 144, 30), 500_000);
        assert_eq!(bitrate(4096, 4096, 120), 80_000_000);
        // Larger or faster never costs fewer bits.
        assert!(bitrate(1280, 720, 60) > bitrate(1280, 720, 30));
        assert!(bitrate(1920, 1080, 30) > bitrate(1280, 720, 30));
    }

    #[test]
    fn quality_levels_scale_the_bitrate() {
        use crate::formats::{Quality, VideoQuality};
        let high = bitrate_for(1920, 1080, 30, &Quality::default());
        assert_eq!(high, bitrate(1920, 1080, 30));
        let good = bitrate_for(1920, 1080, 30, &Quality { video: VideoQuality::Good, ..Quality::default() });
        let max = bitrate_for(1920, 1080, 30, &Quality { video: VideoQuality::Max, ..Quality::default() });
        assert!(good < high && high < max);
        // Every level gives more than the one below it.
        use VideoQuality::*;
        let all = [Lowest, Low, Good, High, VeryHigh, Max].map(|video| bitrate_for(1920, 1080, 30, &Quality { video, ..Quality::default() }));
        assert!(all.windows(2).all(|w| w[0] < w[1]), "{all:?}");
        assert_eq!(all[0], 2_000_000);
        // Small videos still get at least 500 kbps.
        assert_eq!(bitrate_for(640, 360, 15, &Quality { video: Lowest, ..Quality::default() }), 500_000);
        // The saved names stay the same.
        assert_eq!(serde_json::to_string(&VeryHigh).unwrap(), "\"veryhigh\"");
        assert_eq!(serde_json::from_str::<VideoQuality>("\"good\"").unwrap(), Good);
        let exact = Quality { video_kbps: 12_000, video: VideoQuality::Good, ..Quality::default() };
        assert_eq!(bitrate_for(1280, 720, 30, &exact), 12_000_000);
        assert_eq!(bitrate_for(1280, 720, 30, &Quality { video_kbps: 1, ..Quality::default() }), 500_000);
        assert_eq!(Quality::default().audio_kbps(), 192);
        assert_eq!(Quality { audio_kbps: 320, ..Quality::default() }.audio_kbps(), 320);
    }
}
