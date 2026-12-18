//! The size of the main window at launch: a medium square, made smaller on
//! screens where it wouldn't fit. Platform independent.

/// Side of the main window, in logical pixels (as in tauri.conf.json).
pub const SIDE: f64 = 700.0;
/// Room kept for the title bar and around the window.
const TITLE_BAR: f64 = 32.0;
const MARGIN: f64 = 24.0;
/// Smallest the window may be (tauri.conf.json's minimum height).
const MIN_SIDE: f64 = 500.0;

/// The square side that fits a work area (logical pixels), or None when the
/// default fits as it is.
pub fn fitted_side(work_w: f64, work_h: f64) -> Option<f64> {
    if !(work_w.is_finite() && work_h.is_finite()) || work_w <= 0.0 || work_h <= 0.0 {
        return None;
    }
    let room = (work_h - TITLE_BAR - MARGIN).min(work_w - MARGIN);
    (room < SIDE).then(|| room.floor().max(MIN_SIDE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_screens_keep_the_default() {
        assert_eq!(fitted_side(1920.0, 1040.0), None);
        assert_eq!(fitted_side(1600.0, 860.0), None);
        assert_eq!(fitted_side(f64::NAN, 800.0), None);
    }

    #[test]
    fn small_laptops_get_a_smaller_square() {
        // 1366 × 768 with the taskbar.
        assert_eq!(fitted_side(1366.0, 728.0), Some(672.0));
        // 1366 × 768 at 125 %.
        assert_eq!(fitted_side(1092.8, 582.4), Some(526.0));
        assert_eq!(fitted_side(800.0, 400.0), Some(500.0));
    }
}
