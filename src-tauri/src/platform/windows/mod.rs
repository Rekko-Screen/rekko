//! Windows: frames from Windows Graphics Capture, encoding and reading with
//! Media Foundation, and the windows drawn over the screen (area picker,
//! countdown, outline, camera bubble, drawing) as plain Win32 windows.

pub mod area_outline;
pub mod camera;
pub mod camera_bubble;
pub mod clipboard;
pub mod countdown_overlay;
pub mod draw_overlay;
pub mod input_hook;
pub mod install;
pub mod live;
pub mod mf_reader;
pub mod mf_writer;
pub mod recorder;
pub mod screenshot;
pub mod snip_overlay;
pub mod sound;

/// What Windows can do when recording (everything; the pointer settings
/// need Windows 10 2004).
pub fn notes() -> crate::rec_types::PlatformNotes {
    let pointer = recorder::capabilities().cursor_toggle;
    crate::rec_types::PlatformNotes {
        windows_listed: true,
        pointer_hidden: pointer,
        smooth_cursor: pointer,
        input_watched: true,
        hide_own: true,
        camera: true,
        drawing: true,
        gpu_encoder: true,
    }
}
