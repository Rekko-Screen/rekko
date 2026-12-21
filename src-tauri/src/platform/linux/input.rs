//! The mouse and keyboard on Linux, for the edited copy: X11's pointer and
//! key map, read about 60 times a second (`posix/input.rs` turns them into
//! clicks and typing). Wayland shows neither to other programs.

use crate::platform::posix::input::State;

// ---------------------------------------------------------------------------

pub struct Source {
    conn: x11rb::rust_connection::RustConnection,
    root: u32,
    ctrl: Vec<u16>,
    alt: Vec<u16>,
    cmd: Vec<u16>,
    shift: Vec<u16>,
    enter: Vec<u16>,
    /// Key code → the letter or digit it types, for shortcut labels.
    letters: std::collections::HashMap<u16, char>,
}

impl Source {
    pub fn open() -> Result<Source, String> {
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::ConnectionExt;
        if crate::platform::os::is_wayland() {
            return Err("Wayland doesn't show the mouse to other programs".into());
        }
        let (conn, screen) = x11rb::connect(None).map_err(|e| format!("no X display: {e}"))?;
        let root = conn.setup().roots[screen].root;
        let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
        let map = conn
            .get_keyboard_mapping(min, max - min + 1)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let per = map.keysyms_per_keycode.max(1) as usize;
        let mut s = Source {
            conn,
            root,
            ctrl: vec![],
            alt: vec![],
            cmd: vec![],
            shift: vec![],
            enter: vec![],
            letters: Default::default(),
        };
        for (i, syms) in map.keysyms.chunks(per).enumerate() {
            let code = min as u16 + i as u16;
            let sym = syms.first().copied().unwrap_or(0);
            match sym {
                0xffe3 | 0xffe4 => s.ctrl.push(code),
                0xffe9 | 0xffea | 0xfe03 => s.alt.push(code),
                0xffeb | 0xffec => s.cmd.push(code),
                0xffe1 | 0xffe2 | 0xffe5 => s.shift.push(code),
                0xff0d | 0xff8d => s.enter.push(code),
                0x61..=0x7a => {
                    s.letters.insert(code, (sym as u8 - 0x20) as char);
                }
                0x30..=0x39 => {
                    s.letters.insert(code, sym as u8 as char);
                }
                _ => {}
            }
        }
        Ok(s)
    }

    pub fn is_modifier(&self, k: u16) -> bool {
        self.ctrl.contains(&k) || self.alt.contains(&k) || self.cmd.contains(&k) || self.shift.contains(&k)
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
        self.letters.get(&k).copied()
    }

    pub fn read(&mut self) -> Option<State> {
        use x11rb::protocol::xproto::{ConnectionExt, KeyButMask};
        let p = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
        let keymap = self.conn.query_keymap().ok()?.reply().ok()?;
        let mut keys = Vec::new();
        for (byte, bits) in keymap.keys.iter().enumerate() {
            for bit in 0..8 {
                if bits & (1 << bit) != 0 {
                    keys.push((byte * 8 + bit) as u16);
                }
            }
        }
        let mask = u16::from(p.mask);
        Some(State {
            x: p.root_x as f64,
            y: p.root_y as f64,
            left: mask & u16::from(KeyButMask::BUTTON1) != 0,
            right: mask & u16::from(KeyButMask::BUTTON3) != 0,
            keys,
        })
    }
}
