//! The size of the main window at launch: a medium 16:9 window, made smaller
//! (same ratio) on screens where it wouldn't fit. Platform independent.

/// Size of the main window, in logical pixels (as in tauri.conf.json).
pub const WIDTH: f64 = 1024.0;
pub const HEIGHT: f64 = 576.0;
/// Room kept for the title bar and around the window.
const TITLE_BAR: f64 = 32.0;
const MARGIN: f64 = 24.0;
/// Smallest width it is made: still wide enough for the two-column layout.
const MIN_WIDTH: f64 = 640.0;

/// The 16:9 size that fits a work area (logical pixels), or None when the
/// default fits as it is.
pub fn fitted_size(work_w: f64, work_h: f64) -> Option<(f64, f64)> {
    if !(work_w.is_finite() && work_h.is_finite()) || work_w <= 0.0 || work_h <= 0.0 {
        return None;
    }
    let room_w = work_w - MARGIN;
    let room_h = work_h - TITLE_BAR - MARGIN;
    if room_w >= WIDTH && room_h >= HEIGHT {
        return None;
    }
    let w = room_w.min(room_h * WIDTH / HEIGHT).floor().max(MIN_WIDTH);
    Some((w, (w * HEIGHT / WIDTH).round()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_screens_keep_the_default() {
        assert_eq!(fitted_size(1920.0, 1040.0), None);
        assert_eq!(fitted_size(1600.0, 860.0), None);
        // 1366 × 768 with the taskbar.
        assert_eq!(fitted_size(1366.0, 728.0), None);
        assert_eq!(fitted_size(f64::NAN, 800.0), None);
    }

    #[test]
    fn small_screens_get_a_smaller_16_by_9() {
        // 1366 × 768 at 125 %.
        assert_eq!(fitted_size(1092.8, 582.4), Some((935.0, 526.0)));
        // 1024 × 600 netbook.
        assert_eq!(fitted_size(1024.0, 560.0), Some((896.0, 504.0)));
        assert_eq!(fitted_size(700.0, 400.0), Some((640.0, 360.0)));
    }

    #[test]
    fn the_default_is_16_by_9() {
        assert!((WIDTH / HEIGHT - 16.0 / 9.0).abs() < 1e-9);
    }
}
