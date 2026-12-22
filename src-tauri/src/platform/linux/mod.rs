//! Linux only: what `posix` needs that differs from macOS. Screen pictures
//! from X11 (polled) or Wayland (PipeWire through the desktop portal), the
//! pointer from XFixes (X11 pictures leave it out), the mouse and keys from
//! X11, and system sound from the speakers' PulseAudio monitor.

pub mod capture;
pub mod cursor;
pub mod input;
pub mod sound;

/// A Wayland session (no X11 for screen pictures, the mouse or windows).
pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").map(|t| t == "wayland").unwrap_or(false)
}

/// "Hide Rekko in recordings": X11 and Wayland can't leave a window out of a
/// screen picture, so it can't be done here.
pub fn set_hide_own(_hide: bool) -> bool {
    false
}

/// What Linux can do when recording, for the window (the settings it greys out).
pub fn notes() -> crate::rec_types::PlatformNotes {
    crate::rec_types::PlatformNotes {
        windows_listed: !is_wayland(),
        pointer_hidden: !is_wayland(),
        smooth_cursor: !is_wayland(),
        input_watched: !is_wayland(),
        hide_own: false,
        camera: true,
        drawing: !is_wayland(),
        gpu_encoder: false,
    }
}
