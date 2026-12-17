// Global shortcuts: parsing, validation and capture from key presses.
// The rules match src-tauri/src/hotkey.rs, which checks them again.

export const DEFAULT_SHORTCUTS = {
  record: "Alt+R",
  screenshot: "Alt+P",
  draw: "Alt+D",
  layout: "Alt+L",
  chapter: "Alt+M",
  redo: "Alt+Z",
  notes: "Alt+N",
} as const;

export type Combo = { ctrl: boolean; alt: boolean; shift: boolean; key: string };

const NAMED_KEYS = ["Space", "PrintScreen", "Insert", "Delete", "Home", "End", "PageUp", "PageDown", "Up", "Down", "Left", "Right"];

/** Ctrl+<key> combinations every app uses for editing. */
const EDITING_KEYS = ["A", "C", "S", "V", "X", "Y", "Z"];

function functionKey(key: string): number | null {
  const m = /^F(\d{1,2})$/.exec(key);
  if (!m) return null;
  const n = Number(m[1]);
  return n >= 1 && n <= 24 ? n : null;
}

export function isKnownKey(key: string): boolean {
  return /^[A-Z0-9]$/.test(key) || functionKey(key) !== null || NAMED_KEYS.includes(key);
}

/** "r" → "R", "f9" → "F9", "pageup" → "PageUp". Unknown names are returned as typed. */
function canonicalKey(part: string): string {
  const upper = part.toUpperCase();
  if (part.length === 1 || /^F\d+$/.test(upper)) return upper;
  return NAMED_KEYS.find((k) => k.toUpperCase() === upper) ?? part;
}

/** Canonical text, e.g. "Ctrl+Alt+Shift+F9". */
export function label(c: Combo): string {
  return [c.ctrl && "Ctrl", c.alt && "Alt", c.shift && "Shift", c.key].filter(Boolean).join("+");
}

/** Parses and validates a shortcut; the error is a sentence for the user. */
export function parseShortcut(text: string): { combo: Combo } | { error: string } {
  const combo: Combo = { ctrl: false, alt: false, shift: false, key: "" };
  const parts = text.split("+").map((p) => p.trim());
  if (parts.some((p) => !p)) return { error: "Shortcuts look like Alt+R or Ctrl+Shift+F9." };
  for (const part of parts) {
    switch (part.toLowerCase()) {
      case "ctrl":
      case "control":
        combo.ctrl = true;
        break;
      case "alt":
        combo.alt = true;
        break;
      case "shift":
        combo.shift = true;
        break;
      case "win":
      case "super":
      case "meta":
      case "cmd":
        return { error: "The Windows key can't be used in shortcuts." };
      default: {
        if (combo.key) return { error: "A shortcut can have only one key besides Ctrl, Alt and Shift." };
        const key = canonicalKey(part);
        if (!isKnownKey(key)) return { error: `${part} can't be used in a shortcut.` };
        combo.key = key;
      }
    }
  }
  if (!combo.key) return { error: "Add a key to Ctrl, Alt or Shift, for example Alt+R." };
  const error = validate(combo);
  return error ? { error } : { combo };
}

function validate(c: Combo): string | null {
  if (c.key === "F12") return "Windows reserves F12, so it can't be a shortcut.";
  if (c.alt && !c.ctrl && c.key === "F4") return "Alt+F4 closes windows, so it can't be a shortcut.";
  if (c.ctrl && !c.alt && !c.shift && EDITING_KEYS.includes(c.key)) return `Ctrl+${c.key} is used by every app, so it can't be a shortcut.`;
  const loneOk = functionKey(c.key) !== null || c.key === "PrintScreen";
  if (!loneOk && !c.ctrl && !c.alt) return `${label(c)} needs Ctrl or Alt, for example Alt+${c.key}.`;
  return null;
}

/** The canonical form of a valid shortcut, or null. */
export function normalizeShortcut(text: string): string | null {
  const r = parseShortcut(text);
  return "combo" in r ? label(r.combo) : null;
}

/** Error for a pair of shortcuts that can't both be used, or null. */
export function conflict(record: string, screenshot: string): string | null {
  const a = normalizeShortcut(record);
  return a !== null && a === normalizeShortcut(screenshot) ? "Both shortcuts are the same." : null;
}

/** Key name for a KeyboardEvent.code, or null for keys that can't be used. */
export function keyFromCode(code: string): string | null {
  let m = /^Key([A-Z])$/.exec(code);
  if (m) return m[1];
  m = /^Digit([0-9])$/.exec(code);
  if (m) return m[1];
  if (functionKey(code) !== null) return code;
  const arrows: Record<string, string> = { ArrowUp: "Up", ArrowDown: "Down", ArrowLeft: "Left", ArrowRight: "Right" };
  if (arrows[code]) return arrows[code];
  return NAMED_KEYS.includes(code) ? code : null;
}

export type KeyPress = { code: string; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; metaKey: boolean };

/**
 * Turns a key press in the shortcut field into a result:
 * `pending` while only modifiers are held (shows e.g. "Ctrl+Alt+…"),
 * `done` with the new shortcut, or `error`.
 */
export function fromKeyPress(e: KeyPress): { pending: string } | { done: string } | { error: string } {
  const mods = { ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey };
  const modifier = /^(Control|Alt|Shift|Meta|OS)(Left|Right)?$/.test(e.code);
  if (e.metaKey || e.code.startsWith("Meta") || e.code.startsWith("OS")) return { error: "The Windows key can't be used in shortcuts." };
  if (modifier) {
    const held = label({ ...mods, key: "" }).replace(/\+$/, "");
    return { pending: held ? `${held}+…` : "" };
  }
  const key = keyFromCode(e.code);
  if (!key) return { error: "That key can't be used in a shortcut." };
  const r = parseShortcut(label({ ...mods, key }));
  return "combo" in r ? { done: label(r.combo) } : r;
}
