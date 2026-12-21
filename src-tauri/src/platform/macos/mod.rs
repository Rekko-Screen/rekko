//! macOS only: what `posix` needs that differs from Linux. Screen pictures
//! from ScreenCaptureKit (which can leave the pointer and Rekko's own windows
//! out), the mouse and keys from CoreGraphics, and system sound from a
//! CoreAudio tap on the speakers (macOS 14.2 and later).

pub mod capture;
pub mod cursor;
pub mod input;
pub mod sound;

/// No Wayland on macOS.
pub fn is_wayland() -> bool {
    false
}

/// "Hide Rekko in recordings" (Settings): ScreenCaptureKit leaves Rekko's
/// own windows out of the picture.
static HIDE_OWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn hide_own() -> bool {
    HIDE_OWN.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_hide_own(hide: bool) -> bool {
    HIDE_OWN.store(hide, std::sync::atomic::Ordering::SeqCst);
    true
}

/// What macOS can do when recording, for the window (the settings it greys out).
pub fn notes() -> crate::rec_types::PlatformNotes {
    crate::rec_types::PlatformNotes {
        windows_listed: true,
        pointer_hidden: true,
        smooth_cursor: false,
        input_watched: true,
        hide_own: true,
        camera: false,
        drawing: false,
        gpu_encoder: true,
    }
}
