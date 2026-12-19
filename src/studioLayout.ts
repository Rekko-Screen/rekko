/** How the Studio window is shared out, and what a file dropped on it becomes. */

export type StudioLayout = {
  /** Width of the recordings list, in pixels. */
  bin: number;
  /** Width of the tabs on the right, in pixels. */
  insp: number;
  /** Height of the audio track, in pixels: a taller track leaves less room to the video. */
  audio: number;
};

export const LAYOUT_KEY = "rekko.studio.layout.v1";
export const BIN_MIN = 150;
export const BIN_MAX = 420;
export const INSP_MIN = 260;
export const INSP_MAX = 620;
export const AUDIO_MIN = 64;
export const AUDIO_MAX = 360;
/** The video keeps at least this much room when the others grow. */
export const VIEW_MIN = 220;
export const VIEW_MIN_H = 140;

const clamp = (v: number, lo: number, hi: number) => Math.round(Math.min(hi, Math.max(lo, v)));

/** Sizes kept as they are where valid; null means the default from the stylesheet. */
export function normalizeLayout(v: unknown): Partial<StudioLayout> {
  const o = (v && typeof v === "object" ? v : {}) as Record<string, unknown>;
  const out: Partial<StudioLayout> = {};
  const take = (k: keyof StudioLayout, lo: number, hi: number) => {
    const n = o[k];
    if (typeof n === "number" && Number.isFinite(n)) out[k] = clamp(n, lo, hi);
  };
  take("bin", BIN_MIN, BIN_MAX);
  take("insp", INSP_MIN, INSP_MAX);
  take("audio", AUDIO_MIN, AUDIO_MAX);
  return out;
}

/**
 * A side panel dragged by `dx` pixels. `grows` is +1 when dragging right makes it wider (the
 * recordings), -1 when it makes it narrower (the tabs). The video keeps `VIEW_MIN` pixels.
 */
export function dragWidth(start: number, dx: number, grows: 1 | -1, lo: number, hi: number, viewWidth: number): number {
  const want = start + grows * dx;
  const room = start + Math.max(0, viewWidth - VIEW_MIN);
  return clamp(want, lo, Math.max(lo, Math.min(hi, room)));
}

/** The audio track dragged by `dy` pixels (up makes it taller); the video keeps `VIEW_MIN_H`. */
export function dragAudio(start: number, dy: number, viewHeight: number): number {
  const want = start - dy;
  const room = start + Math.max(0, viewHeight - VIEW_MIN_H);
  return clamp(want, AUDIO_MIN, Math.max(AUDIO_MIN, Math.min(AUDIO_MAX, room)));
}

export type DropKind = "image" | "video" | "music";
const KINDS: Record<string, DropKind> = {
  png: "image",
  jpg: "image",
  jpeg: "image",
  mp4: "video",
  mp3: "music",
  m4a: "music",
  aac: "music",
  wav: "music",
  wma: "music",
};

/** What a file can become in Studio, by its extension, or null when it can't be used. */
export function dropKind(path: string): DropKind | null {
  const m = /\.([a-z0-9]+)$/i.exec(path.trim());
  return m ? (KINDS[m[1].toLowerCase()] ?? null) : null;
}

/** The moment under `x` on a timeline whose full length spans `left` to `left + width`. */
export function timeAtX(x: number, left: number, width: number, durationMs: number): number {
  if (!(width > 0) || !(durationMs > 0)) return 0;
  return Math.round(Math.min(1, Math.max(0, (x - left) / width)) * durationMs);
}
