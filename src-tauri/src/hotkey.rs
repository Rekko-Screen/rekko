//! Parsing and validation of the user's global shortcuts ("Alt+R",
//! "Ctrl+Shift+F9", ...). Platform independent so it can be unit-tested
//! anywhere; `lib.rs` turns a parsed [`Combo`] into a global-shortcut key.
//!
//! The rules match `src/shortcuts.ts`, which validates in the UI first.

/// A parsed shortcut: modifiers plus one key, named as in the UI
/// ("R", "7", "F9", "Space", "PrintScreen", "Up", ...).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Combo {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

const NAMED_KEYS: &[&str] = &[
    "Space", "PrintScreen", "Insert", "Delete", "Home", "End", "PageUp", "PageDown", "Up", "Down", "Left",
    "Right",
];

/// Ctrl+<key> combinations every app uses for editing.
const EDITING_KEYS: &[&str] = &["A", "C", "S", "V", "X", "Y", "Z"];

fn function_key(key: &str) -> Option<u8> {
    let n: u8 = key.strip_prefix('F')?.parse().ok()?;
    (1..=24).contains(&n).then_some(n)
}

/// "r" → "R", "f9" → "F9", "pageup" → "PageUp". Unknown names are returned as typed.
fn canonical_key(part: &str) -> String {
    let upper = part.to_ascii_uppercase();
    if part.len() == 1 || (upper.starts_with('F') && upper.len() > 1 && upper[1..].bytes().all(|b| b.is_ascii_digit())) {
        return upper;
    }
    NAMED_KEYS.iter().find(|k| k.eq_ignore_ascii_case(part)).map(|k| k.to_string()).unwrap_or_else(|| part.to_string())
}

/// True if `key` is a key name Rekko accepts.
pub fn is_known_key(key: &str) -> bool {
    let single = key.len() == 1 && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    single || function_key(key).is_some() || NAMED_KEYS.contains(&key)
}

impl Combo {
    /// Canonical text form, e.g. "Ctrl+Alt+Shift+F9".
    pub fn label(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        parts.push(&self.key);
        parts.join("+")
    }
}

/// Parses and validates a shortcut. The error is a sentence for the user.
pub fn parse(text: &str) -> Result<Combo, String> {
    let mut combo = Combo { ctrl: false, alt: false, shift: false, key: String::new() };
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err("Shortcuts look like Alt+R or Ctrl+Shift+F9.".into());
    }
    for part in &parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => combo.ctrl = true,
            "alt" => combo.alt = true,
            "shift" => combo.shift = true,
            "win" | "super" | "meta" | "cmd" => return Err("The Windows key can't be used in shortcuts.".into()),
            _ => {
                if !combo.key.is_empty() {
                    return Err("A shortcut can have only one key besides Ctrl, Alt and Shift.".into());
                }
                let key = canonical_key(part);
                if !is_known_key(&key) {
                    return Err(format!("{part} can't be used in a shortcut."));
                }
                combo.key = key;
            }
        }
    }
    if combo.key.is_empty() {
        return Err("Add a key to Ctrl, Alt or Shift, for example Alt+R.".into());
    }
    validate(&combo)?;
    Ok(combo)
}

fn validate(c: &Combo) -> Result<(), String> {
    if c.key == "F12" {
        return Err("Windows reserves F12, so it can't be a shortcut.".into());
    }
    if c.alt && !c.ctrl && c.key == "F4" {
        return Err("Alt+F4 closes windows, so it can't be a shortcut.".into());
    }
    if c.ctrl && !c.alt && !c.shift && EDITING_KEYS.contains(&c.key.as_str()) {
        return Err(format!("Ctrl+{} is used by every app, so it can't be a shortcut.", c.key));
    }
    let lone_ok = function_key(&c.key).is_some() || c.key == "PrintScreen";
    if !lone_ok && !c.ctrl && !c.alt {
        return Err(format!("{} needs Ctrl or Alt, for example Alt+{}.", c.label(), c.key));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_names_ignore_case() {
        assert_eq!(parse("ctrl+shift+f9").unwrap().label(), "Ctrl+Shift+F9");
        assert_eq!(parse("alt+pageup").unwrap().label(), "Alt+PageUp");
        assert!(parse("alt+tab").is_err());
    }

    #[test]
    fn parses_and_normalises() {
        let c = parse("alt+r").unwrap();
        assert_eq!((c.ctrl, c.alt, c.shift, c.key.as_str()), (false, true, false, "R"));
        assert_eq!(c.label(), "Alt+R");
        assert_eq!(parse("Shift + Ctrl + F9").unwrap().label(), "Ctrl+Shift+F9");
        assert_eq!(parse("Control+Alt+7").unwrap().label(), "Ctrl+Alt+7");
        assert_eq!(parse("F9").unwrap().label(), "F9");
        assert_eq!(parse("PrintScreen").unwrap().label(), "PrintScreen");
        assert_eq!(parse("Ctrl+PageUp").unwrap().key, "PageUp");
    }

    #[test]
    fn rejects_bad_shortcuts() {
        for bad in [
            "", "+", "Alt+", "Ctrl", "Ctrl+Shift", "R", "Shift+R", "Space", "Alt+R+T", "Win+R", "Alt+Tab", "Alt+F4",
            "F12", "Ctrl+F12", "Ctrl+C", "Ctrl+v", "Alt+F25", "Alt+?",
        ] {
            assert!(parse(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn allows_editing_keys_with_extra_modifiers() {
        assert!(parse("Ctrl+Shift+S").is_ok());
        assert!(parse("Ctrl+Alt+C").is_ok());
        assert!(parse("Alt+S").is_ok());
    }

    #[test]
    fn known_keys() {
        assert!(is_known_key("A") && is_known_key("0") && is_known_key("F24") && is_known_key("Up"));
        assert!(!is_known_key("a") && !is_known_key("F0") && !is_known_key("Tab") && !is_known_key("AB"));
    }
}
