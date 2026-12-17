//! Names of keyboard shortcuts shown in the video ("Ctrl + C").
//!
//! Only shortcuts and special keys are shown. Plain typing (letters, digits,
//! with or without Shift) is never named, so passwords and messages typed
//! during a recording don't end up in the video. Platform independent.

/// Modifier keys held with a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
}

/// What a key press means for the video.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Press {
    /// Show this shortcut.
    Shortcut(String),
    /// Ordinary typing: counts as activity, shows nothing.
    Typing,
    /// A modifier on its own, or a key to ignore.
    Ignore,
}

/// Windows virtual-key codes used here.
mod vk {
    pub const BACK: u32 = 0x08;
    pub const TAB: u32 = 0x09;
    pub const RETURN: u32 = 0x0D;
    pub const SHIFT: u32 = 0x10;
    pub const CONTROL: u32 = 0x11;
    pub const MENU: u32 = 0x12;
    pub const PAUSE: u32 = 0x13;
    pub const CAPITAL: u32 = 0x14;
    pub const ESCAPE: u32 = 0x1B;
    pub const SPACE: u32 = 0x20;
    pub const PRIOR: u32 = 0x21;
    pub const NEXT: u32 = 0x22;
    pub const END: u32 = 0x23;
    pub const HOME: u32 = 0x24;
    pub const LEFT: u32 = 0x25;
    pub const UP: u32 = 0x26;
    pub const RIGHT: u32 = 0x27;
    pub const DOWN: u32 = 0x28;
    pub const SNAPSHOT: u32 = 0x2C;
    pub const INSERT: u32 = 0x2D;
    pub const DELETE: u32 = 0x2E;
    pub const LWIN: u32 = 0x5B;
    pub const RWIN: u32 = 0x5C;
    pub const APPS: u32 = 0x5D;
    pub const NUMPAD0: u32 = 0x60;
    pub const DIVIDE: u32 = 0x6F;
    pub const F1: u32 = 0x70;
    pub const F24: u32 = 0x87;
    pub const LSHIFT: u32 = 0xA0;
    pub const RMENU: u32 = 0xA5;
    pub const OEM_1: u32 = 0xBA;
    pub const OEM_PLUS: u32 = 0xBB;
    pub const OEM_COMMA: u32 = 0xBC;
    pub const OEM_MINUS: u32 = 0xBD;
    pub const OEM_PERIOD: u32 = 0xBE;
    pub const OEM_2: u32 = 0xBF;
    pub const OEM_3: u32 = 0xC0;
    pub const OEM_4: u32 = 0xDB;
    pub const OEM_5: u32 = 0xDC;
    pub const OEM_6: u32 = 0xDD;
    pub const OEM_7: u32 = 0xDE;
}

fn is_modifier(code: u32) -> bool {
    matches!(code, vk::SHIFT | vk::CONTROL | vk::MENU | vk::LWIN | vk::RWIN | vk::CAPITAL) || (vk::LSHIFT..=vk::RMENU).contains(&code)
}

/// A key that is named even without Ctrl, Alt or Windows.
fn special(code: u32) -> Option<&'static str> {
    Some(match code {
        vk::RETURN => "Enter",
        vk::ESCAPE => "Esc",
        vk::TAB => "Tab",
        vk::BACK => "Backspace",
        vk::DELETE => "Delete",
        vk::INSERT => "Insert",
        vk::HOME => "Home",
        vk::END => "End",
        vk::PRIOR => "Page Up",
        vk::NEXT => "Page Down",
        vk::LEFT => "←",
        vk::UP => "↑",
        vk::RIGHT => "→",
        vk::DOWN => "↓",
        vk::SNAPSHOT => "Print Screen",
        vk::PAUSE => "Pause",
        vk::APPS => "Menu",
        _ => return None,
    })
}

/// Name of a key that only shows within a shortcut.
fn plain(code: u32) -> Option<String> {
    Some(match code {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(code)?.to_string(),
        vk::SPACE => "Space".into(),
        vk::NUMPAD0..=0x69 => format!("Num {}", code - vk::NUMPAD0),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num .".into(),
        vk::DIVIDE => "Num /".into(),
        vk::OEM_1 => ";".into(),
        vk::OEM_PLUS => "=".into(),
        vk::OEM_COMMA => ",".into(),
        vk::OEM_MINUS => "-".into(),
        vk::OEM_PERIOD => ".".into(),
        vk::OEM_2 => "/".into(),
        vk::OEM_3 => "`".into(),
        vk::OEM_4 => "[".into(),
        vk::OEM_5 => "\\".into(),
        vk::OEM_6 => "]".into(),
        vk::OEM_7 => "'".into(),
        _ => return None,
    })
}

/// What pressing `code` with `mods` held shows.
pub fn press(code: u32, mods: Mods) -> Press {
    if is_modifier(code) {
        return Press::Ignore;
    }
    let function = (vk::F1..=vk::F24).contains(&code).then(|| format!("F{}", code - vk::F1 + 1));
    let name = function.or_else(|| special(code).map(str::to_string));
    let chord = mods.ctrl || mods.alt || mods.win;
    let name = match name {
        Some(n) => n,
        None if chord => match plain(code) {
            Some(n) => n,
            None => return Press::Ignore,
        },
        // Typing (Shift + letter included).
        None if plain(code).is_some() => return Press::Typing,
        None => return Press::Ignore,
    };
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if mods.shift {
        parts.push("Shift");
    }
    if mods.win {
        parts.push("Win");
    }
    parts.push(&name);
    Press::Shortcut(parts.join(" + "))
}

/// Rekko's own hotkeys (drawing, layout, chapter…): never shown in the
/// video, since they are how the recording is controlled.
static HIDDEN: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

/// A shortcut name in one spelling: "Alt + D", "alt+d" and "Alt+D" match.
fn squash(label: &str) -> String {
    let s: String = label.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    s.replace('←', "left").replace('↑', "up").replace('→', "right").replace('↓', "down")
}

/// Sets Rekko's own hotkeys (any spelling, like "Alt+D").
pub fn set_hidden(labels: &[String]) {
    *HIDDEN.lock() = labels.iter().map(|l| squash(l)).collect();
}

/// True for one of Rekko's own hotkeys.
pub fn is_hidden(label: &str) -> bool {
    let s = squash(label);
    HIDDEN.lock().contains(&s)
}

/// The shortcuts on screen at a moment: a repeated shortcut counts up
/// ("Ctrl + Z ×3") instead of stacking.
#[derive(Default, Debug)]
pub struct KeyFeed {
    /// (time ms, label, count), oldest first.
    pub shown: Vec<(u64, String, u32)>,
}

/// How many shortcuts show at once.
const MAX_SHOWN: usize = 3;

impl KeyFeed {
    pub fn push(&mut self, t: u64, label: &str) {
        if let Some(last) = self.shown.last_mut() {
            if last.1 == label && t.saturating_sub(last.0) < 1500 {
                last.0 = t;
                last.2 += 1;
                return;
            }
        }
        self.shown.push((t, label.to_string(), 1));
        if self.shown.len() > MAX_SHOWN {
            self.shown.remove(0);
        }
    }

    /// The line to show at `t` and how opaque (None when nothing shows).
    pub fn line(&self, t: u64, show_ms: u64) -> Option<(String, u64)> {
        let live: Vec<&(u64, String, u32)> = self.shown.iter().filter(|k| t >= k.0 && t - k.0 < show_ms).collect();
        let newest = live.iter().map(|k| k.0).max()?;
        let text = live
            .iter()
            .map(|k| if k.2 > 1 { format!("{} ×{}", k.1, k.2) } else { k.1.clone() })
            .collect::<Vec<_>>()
            .join("   ");
        Some((text, t - newest))
    }
}

/// Replays a list of (time, label) to what shows at `t` (for editing after
/// the recording, where shortcuts are drawn from the log).
pub fn feed_at(log: &[(u64, String)], t: u64, show_ms: u64) -> Option<(String, u64)> {
    let mut feed = KeyFeed::default();
    // Only the last few seconds matter (the log is in time order).
    let window = show_ms + 1500 * MAX_SHOWN as u64;
    let from = log.partition_point(|k| k.0 + window <= t);
    for (at, label) in log[from..].iter().take_while(|k| k.0 <= t) {
        feed.push(*at, label);
    }
    feed.line(t, show_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_hotkeys_are_hidden() {
        set_hidden(&["Alt+D".to_string(), "Ctrl+Shift+F9".to_string()]);
        assert!(is_hidden("Alt + D"));
        assert!(is_hidden("Ctrl + Shift + F9"));
        assert!(!is_hidden("Alt + L"));
        set_hidden(&["Alt+Up".to_string(), "Alt+PageDown".to_string()]);
        assert!(is_hidden("Alt + ↑") && is_hidden("Alt + Page Down"));
        set_hidden(&[]);
        assert!(!is_hidden("Alt + D"));
    }

    const CTRL: Mods = Mods { ctrl: true, alt: false, shift: false, win: false };
    const SHIFT: Mods = Mods { ctrl: false, alt: false, shift: true, win: false };

    #[test]
    fn typing_is_never_named() {
        assert_eq!(press(0x41, Mods::default()), Press::Typing);
        assert_eq!(press(0x41, SHIFT), Press::Typing);
        assert_eq!(press(0x35, Mods::default()), Press::Typing);
        assert_eq!(press(vk::SPACE, Mods::default()), Press::Typing);
        assert_eq!(press(vk::OEM_PERIOD, SHIFT), Press::Typing);
        assert_eq!(press(vk::LSHIFT, Mods::default()), Press::Ignore);
        assert_eq!(press(vk::CONTROL, CTRL), Press::Ignore);
        assert_eq!(press(0xFF, Mods::default()), Press::Ignore);
    }

    #[test]
    fn shortcuts_are_named() {
        assert_eq!(press(0x43, CTRL), Press::Shortcut("Ctrl + C".into()));
        let all = Mods { ctrl: true, alt: true, shift: true, win: true };
        assert_eq!(press(0x53, all), Press::Shortcut("Ctrl + Alt + Shift + Win + S".into()));
        assert_eq!(press(vk::RETURN, Mods::default()), Press::Shortcut("Enter".into()));
        assert_eq!(press(vk::TAB, SHIFT), Press::Shortcut("Shift + Tab".into()));
        assert_eq!(press(vk::F1 + 4, Mods::default()), Press::Shortcut("F5".into()));
        assert_eq!(press(vk::F24, Mods::default()), Press::Shortcut("F24".into()));
        assert_eq!(press(vk::LEFT, CTRL), Press::Shortcut("Ctrl + ←".into()));
        assert_eq!(press(vk::OEM_MINUS, CTRL), Press::Shortcut("Ctrl + -".into()));
        assert_eq!(press(vk::NUMPAD0 + 3, CTRL), Press::Shortcut("Ctrl + Num 3".into()));
    }

    #[test]
    fn feed_counts_repeats_and_fades() {
        let mut f = KeyFeed::default();
        f.push(0, "Ctrl + Z");
        f.push(300, "Ctrl + Z");
        f.push(600, "Ctrl + Z");
        assert_eq!(f.line(700, 1200), Some(("Ctrl + Z ×3".into(), 100)));
        f.push(900, "Ctrl + S");
        assert_eq!(f.line(1000, 1200).unwrap().0, "Ctrl + Z ×3   Ctrl + S");
        // Ctrl + Z (last at 600) gone at 1800; Ctrl + S stays till 2100.
        assert_eq!(f.line(1850, 1200).unwrap().0, "Ctrl + S");
        assert_eq!(f.line(2200, 1200), None);
        // At most three at once.
        for (i, k) in ["A", "B", "C", "D"].iter().enumerate() {
            f.push(5000 + i as u64 * 10, k);
        }
        assert_eq!(f.line(5050, 1200).unwrap().0, "B   C   D");
        // A repeat after a pause starts over.
        f.push(9000, "D");
        assert_eq!(f.line(9010, 1200).unwrap().0, "D");
    }

    #[test]
    fn replay_matches_live() {
        let log: Vec<(u64, String)> =
            vec![(0, "Ctrl + Z".into()), (300, "Ctrl + Z".into()), (900, "Ctrl + S".into()), (20_000, "Enter".into())];
        assert_eq!(feed_at(&log, 1000, 1200).unwrap().0, "Ctrl + Z ×2   Ctrl + S");
        assert_eq!(feed_at(&log, 5000, 1200), None);
        assert_eq!(feed_at(&log, 20_100, 1200), Some(("Enter".into(), 100)));
    }
}
