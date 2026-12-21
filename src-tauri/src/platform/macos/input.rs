//! The mouse and keyboard on macOS, for the edited copy: CoreGraphics'
//! event state (the pointer, the buttons and the keys down), read about 60
//! times a second with no hook into other programs (`posix/input.rs` turns
//! them into clicks and typing). Reading keys may need Input Monitoring; when
//! it isn't granted, only the mouse is seen.

use crate::platform::posix::input::State;

// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceKeyState(state: i32, key: u16) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
}

pub struct Source {
    ctrl: Vec<u16>,
    alt: Vec<u16>,
    cmd: Vec<u16>,
    enter: Vec<u16>,
}

impl Source {
    /// kCGEventSourceStateCombinedSessionState.
    const STATE: i32 = 0;

    pub fn open() -> Result<Source, String> {
        Ok(Source { ctrl: vec![59, 62], alt: vec![58, 61], cmd: vec![55, 54], enter: vec![36, 76] })
    }

    pub fn is_modifier(&self, k: u16) -> bool {
        // Command, Shift, Caps Lock, Option, Control and their right-hand keys, and Fn.
        matches!(k, 54..=63)
    }

    pub fn ctrl(&self) -> &[u16] {
        &self.ctrl
    }

    pub fn alt(&self) -> &[u16] {
        &self.alt
    }

    pub fn cmd(&self) -> &[u16] {
        &self.cmd
    }

    pub fn enter(&self) -> &[u16] {
        &self.enter
    }

    pub fn letter(&self, k: u16) -> Option<char> {
        // US layout positions of the letters and digits (ANSI key codes).
        const KEYS: &[(u16, char)] = &[
            (0, 'A'), (11, 'B'), (8, 'C'), (2, 'D'), (14, 'E'), (3, 'F'), (5, 'G'), (4, 'H'), (34, 'I'),
            (38, 'J'), (40, 'K'), (37, 'L'), (46, 'M'), (45, 'N'), (31, 'O'), (35, 'P'), (12, 'Q'),
            (15, 'R'), (1, 'S'), (17, 'T'), (32, 'U'), (9, 'V'), (13, 'W'), (7, 'X'), (16, 'Y'), (6, 'Z'),
            (29, '0'), (18, '1'), (19, '2'), (20, '3'), (21, '4'), (23, '5'), (22, '6'), (26, '7'),
            (28, '8'), (25, '9'),
        ];
        KEYS.iter().find(|(c, _)| *c == k).map(|(_, l)| *l)
    }

    pub fn read(&mut self) -> Option<State> {
        // SAFETY: plain CoreGraphics calls; the event is released.
        unsafe {
            let ev = CGEventCreate(std::ptr::null());
            if ev.is_null() {
                return None;
            }
            let p = CGEventGetLocation(ev);
            CFRelease(ev as *const _);
            let keys = (0u16..128).filter(|&k| CGEventSourceKeyState(Self::STATE, k)).collect();
            Some(State {
                x: p.x,
                y: p.y,
                left: CGEventSourceButtonState(Self::STATE, 0),
                right: CGEventSourceButtonState(Self::STATE, 1),
                keys,
            })
        }
    }
}
