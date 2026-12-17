// The notes window: what you want to say, in a window the recording doesn't
// show (the backend hides it from capture). Notes stay on this PC.

import { createEffect, createSignal, onCleanup } from "solid-js";
import { PREFS_KEY } from "./model.ts";

export const NOTES_KEY = "rekko.notes";
const SIZE_KEY = "rekko.notes.size";
const SIZES = [12, 14, 16, 19, 23, 28] as const;

/** The app's theme as Settings has it ("system" follows Windows). */
function themeOf(): "dark" | "light" {
  let t: unknown = "dark";
  try {
    t = (JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") as { theme?: unknown }).theme;
  } catch {
    /* default */
  }
  if (t === "light" || t === "dark") return t;
  if (t === "system") return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  return "dark";
}

export default function Notes() {
  const [text, setText] = createSignal(localStorage.getItem(NOTES_KEY) ?? "");
  const stored = Number(localStorage.getItem(SIZE_KEY));
  const [size, setSize] = createSignal(SIZES.findIndex((s) => s === stored) >= 0 ? SIZES.findIndex((s) => s === stored) : 2);
  const [theme, setTheme] = createSignal(themeOf());

  createEffect(() => {
    document.documentElement.dataset.theme = theme();
  });
  // Follow changes made in the main window (theme) and in another notes window.
  const onStorage = (e: StorageEvent) => {
    if (e.key === PREFS_KEY) setTheme(themeOf());
    if (e.key === NOTES_KEY && e.newValue !== null && e.newValue !== text()) setText(e.newValue);
  };
  window.addEventListener("storage", onStorage);
  onCleanup(() => window.removeEventListener("storage", onStorage));

  let saveTimer: number | undefined;
  const edit = (v: string) => {
    setText(v);
    window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => localStorage.setItem(NOTES_KEY, v), 300);
  };
  const flush = () => localStorage.setItem(NOTES_KEY, text());
  window.addEventListener("beforeunload", flush);
  onCleanup(() => window.removeEventListener("beforeunload", flush));

  const grow = (d: number) => {
    const i = Math.min(SIZES.length - 1, Math.max(0, size() + d));
    setSize(i);
    localStorage.setItem(SIZE_KEY, String(SIZES[i]));
  };

  return (
    <div class="notes">
      <div class="notes-bar">
        <span class="note">Only you see this window.</span>
        <button type="button" class="icon-btn" title="Smaller text" aria-label="Smaller text" disabled={size() === 0} onClick={() => grow(-1)}>
          A−
        </button>
        <button type="button" class="icon-btn" title="Bigger text" aria-label="Bigger text" disabled={size() === SIZES.length - 1} onClick={() => grow(1)}>
          A+
        </button>
      </div>
      <textarea
        class="notes-text"
        style={{ "font-size": `${SIZES[size()]}px` }}
        placeholder="Write what you want to say…"
        aria-label="Notes"
        spellcheck={false}
        value={text()}
        onInput={(e) => edit(e.currentTarget.value)}
        onBlur={flush}
      />
    </div>
  );
}
