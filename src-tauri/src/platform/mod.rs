//! What differs between systems lives here, one folder per system, behind the
//! same interface. Everything else in `src/` (editing, zoom, sound mixing,
//! settings, updates…) is shared and doesn't know which system it runs on.
//!
//! ```text
//! platform/
//!   windows/   Windows: Graphics Capture, Media Foundation, Win32 windows
//!   posix/     shared by Linux and macOS: xcap, FFmpeg, Tauri windows
//!   linux/     Linux only: X11 pointer and keys, Wayland, PulseAudio
//!   macos/     macOS only: ScreenCaptureKit, CoreGraphics, CoreAudio
//! ```
//!
//! Each backend provides the same modules, which the rest of the app uses
//! by these names (`crate::recorder`, `crate::mf_writer`…):
//!
//! | module      | what it does                                              |
//! |-------------|-----------------------------------------------------------|
//! | `recorder`  | `Session` (start, pause, stop…), sources, encoder checks |
//! | `mf_writer` | `Mp4Writer`, `VideoFrame`, `WriterConfig`, durations      |
//! | `mf_reader` | `VideoIn`, `AudioIn`, `probe` (reading a recording back)  |
//! | `screenshot`| screenshots and picking an area                           |
//! | `camera`    | the cameras and the camera bubble                         |
//! | `countdown` | the countdown before a recording                          |
//! | `sound`     | which sound system and which device is "system sound"     |
//!
//! The types they share (what the window sends and gets back) are in
//! `rec_types.rs`, so they can't drift apart.

#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
pub use self::windows as os;

#[cfg(not(windows))]
pub mod posix;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "linux")]
pub use linux as os;

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "macos")]
pub use macos as os;

#[cfg(windows)]
pub use self::windows::{camera, mf_reader, mf_writer, recorder, screenshot, sound};
#[cfg(windows)]
pub use self::windows::countdown_overlay as countdown;

#[cfg(not(windows))]
pub use posix::{camera, countdown, mf_reader, mf_writer, recorder, screenshot};
#[cfg(not(windows))]
pub use os::sound;
