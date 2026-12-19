// Drawing the sound on Studio's audio track, and stretching the timeline.

/** The quietest level drawn (dB under the recording's loudest moment). */
export const WAVE_FLOOR_DB = 54;
/** How far the timeline stretches: from the whole recording (1) to 256 times. */
export const ZOOM_MIN = 1;
export const ZOOM_MAX = 256;

/**
 * How tall a slice is drawn, 0 to 1: `v` (0 to 255) on a decibel scale under
 * the loudest slice `peak`, so a quiet voice still shows clearly and the
 * loudest moment fills the track. `gainDb` is the volume set in Studio.
 */
export function waveHeight(v: number, peak: number, gainDb = 0): number {
  if (v <= 0 || peak <= 0) return 0;
  const db = 20 * Math.log10(v / peak) + Math.min(0, gainDb);
  return Math.max(0, Math.min(1, 1 + db / WAVE_FLOOR_DB));
}

/** The loudest of `slices`, ignoring the very loudest 0.1 % (a click or a bump). */
export function wavePeak(...slices: number[][]): number {
  const all: number[] = [];
  for (const s of slices) for (const v of s) if (v > 0) all.push(v);
  if (!all.length) return 0;
  all.sort((a, b) => a - b);
  return all[Math.min(all.length - 1, Math.floor(all.length * 0.999))];
}

/** For each of `width` pixels covering `t0..t1` ms of a `dur` ms sound held in `slices`, the loudest slice. */
export function columns(slices: number[], dur: number, t0: number, t1: number, width: number): number[] {
  const n = slices.length;
  const out = new Array<number>(Math.max(0, width)).fill(0);
  if (!n || dur <= 0 || width <= 0 || t1 <= t0) return out;
  for (let x = 0; x < width; x++) {
    const a = t0 + ((t1 - t0) * x) / width;
    const b = t0 + ((t1 - t0) * (x + 1)) / width;
    let i0 = Math.floor((a / dur) * n);
    const i1 = Math.max(i0 + 1, Math.ceil((b / dur) * n));
    i0 = Math.max(0, i0);
    let m = 0;
    for (let i = i0; i < i1 && i < n; i++) m = Math.max(m, slices[i]);
    out[x] = m;
  }
  return out;
}

export function clampZoom(z: number): number {
  return Number.isFinite(z) ? Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z)) : ZOOM_MIN;
}

/**
 * Where to scroll after zooming so the moment `ms` stays under the same spot,
 * `px` from the left of the view: the new scroll position, for a recording of
 * `dur` ms drawn `width` px wide.
 */
export function scrollKeeping(ms: number, px: number, width: number, dur: number, view: number): number {
  if (dur <= 0) return 0;
  const x = (ms / dur) * width - px;
  return Math.max(0, Math.min(Math.max(0, width - view), x));
}

/** How many pictures the video track shows: more as it stretches. */
export function stripCount(zoom: number): number {
  return Math.min(120, Math.round(14 * Math.sqrt(clampZoom(zoom))));
}
