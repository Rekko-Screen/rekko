// Pure helpers for the live level traces (no DOM, unit-tested).

/** Bars in a trace (the newest on the right). */
export const TRACE_LENGTH = 60;
/** How often levels are polled and the trace scrolls, in ms. */
export const POLL_MS = 50;
/** Quietest level shown, in dBFS; anything below draws as silence. */
export const FLOOR_DB = -54;
/** Peaks at or above this (-1 dBFS) are about to be limited. */
export const HOT_LEVEL = 0.89;

/** A level as a finite number in 0..1. */
export function clampLevel(level: number): number {
  return Number.isFinite(level) ? Math.min(1, Math.max(0, level)) : 0;
}

/** Appends `level` and keeps the last `length` values (returns a new array). */
export function pushLevel(history: readonly number[], level: number, length = TRACE_LENGTH): number[] {
  const next = history.length >= length ? history.slice(history.length - length + 1) : history.slice();
  if (length > 0) next.push(clampLevel(level));
  return next;
}

/**
 * Bar height (0..1) for a peak level (0..1): on a decibel scale, so speech
 * (around -30..-10 dBFS) moves visibly instead of hugging the bottom.
 */
export function levelToHeight(level: number): number {
  const l = clampLevel(level);
  if (l <= 0) return 0;
  const db = 20 * Math.log10(l);
  return Math.min(1, Math.max(0, 1 - db / FLOOR_DB));
}

/** Bar heights for a trace of `length` slots, oldest first, padded with silence on the left. */
export function traceBars(history: readonly number[], length = TRACE_LENGTH): number[] {
  const recent = history.slice(Math.max(0, history.length - length));
  return [...Array<number>(length - recent.length).fill(0), ...recent.map(levelToHeight)];
}

/** Which inputs the preview should keep open. */
export type PreviewWant = { mic: boolean; system: boolean };

/** Levels to show for what is turned on (others read 0). */
export function maskLevels(levels: { mic: number; system: number }, want: PreviewWant): { mic: number; system: number } {
  return { mic: want.mic ? clampLevel(levels.mic) : 0, system: want.system ? clampLevel(levels.system) : 0 };
}
