//! The mouse and keyboard while recording on Linux and macOS, for the
//! edited copy: where the pointer is, clicks, typing and Enter. Their state
//! is read about 60 times a second (no hook into other programs, and on macOS
//! no permission needed for the mouse). Only that keys were pressed is kept,
//! never which letters.
//!
//! Wayland lets no program see the pointer outside its own windows, so there
//! the edited copy follows what changes on the screen alone.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What happened, in the units of the system's screen coordinates (pixels on
/// X11, points on macOS).
#[derive(Clone, Copy, Debug)]
pub enum Input {
    Move { x: f64, y: f64 },
    Click { x: f64, y: f64, right: bool },
    /// A key that types (no Ctrl, Alt or Command held).
    Type,
    Enter,
    /// A key pressed with Ctrl, Alt or Command: its label, like "Ctrl+S".
    Shortcut(&'static str, char),
}

pub use crate::platform::os::input::Source;

/// What the keyboard and mouse look like at one moment (read by the
/// system's own `Source`: `linux/input.rs` or `macos/input.rs`).
#[derive(Default, Clone)]
pub struct State {
    pub x: f64,
    pub y: f64,
    pub left: bool,
    pub right: bool,
    /// Keys down (system key codes).
    pub keys: Vec<u16>,
}

/// Watches the mouse and keyboard on a thread of its own until dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// Calls `each` with what happened and when. Fails where the system
    /// doesn't show the pointer (Wayland).
    pub fn start(mut each: impl FnMut(Instant, Input) + Send + 'static) -> Result<Watcher, String> {
        let mut source = Source::open()?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("rekko-input".into())
            .spawn(move || {
                let mut last = State::default();
                let mut first = true;
                while !flag.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(16));
                    let Some(now) = source.read() else { continue };
                    let at = Instant::now();
                    if first || (now.x - last.x).abs() > 0.5 || (now.y - last.y).abs() > 0.5 {
                        each(at, Input::Move { x: now.x, y: now.y });
                    }
                    if !first {
                        if now.left && !last.left {
                            each(at, Input::Click { x: now.x, y: now.y, right: false });
                        }
                        if now.right && !last.right {
                            each(at, Input::Click { x: now.x, y: now.y, right: true });
                        }
                        let held = |k: &[u16]| k.iter().any(|c| now.keys.contains(c));
                        let (ctrl, alt, cmd) = (held(source.ctrl()), held(source.alt()), held(source.cmd()));
                        for k in now.keys.iter().filter(|k| !last.keys.contains(k)) {
                            if source.is_modifier(*k) {
                                continue;
                            }
                            if source.enter().contains(k) {
                                each(at, Input::Enter);
                            } else if ctrl || alt || cmd {
                                if let Some(c) = source.letter(*k) {
                                    let label = if cmd {
                                        "Cmd"
                                    } else if ctrl {
                                        "Ctrl"
                                    } else {
                                        "Alt"
                                    };
                                    each(at, Input::Shortcut(label, c));
                                }
                            } else {
                                each(at, Input::Type);
                            }
                        }
                    }
                    first = false;
                    last = now;
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Watcher { stop, thread: Some(thread) })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
