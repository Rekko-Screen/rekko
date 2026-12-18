// Studio's timeline: what the player skips, where the ticks go, which word plays.

/** Sorted, merged copies of `ranges` (each [startMs, endMs]); empty ones go. */
export function mergeRanges(ranges: [number, number][]): [number, number][] {
  const sorted = ranges.filter(([a, b]) => b > a).map(([a, b]) => [a, b] as [number, number]).sort((x, y) => x[0] - y[0]);
  const out: [number, number][] = [];
  for (const r of sorted) {
    const last = out[out.length - 1];
    if (last && r[0] <= last[1]) last[1] = Math.max(last[1], r[1]);
    else out.push(r);
  }
  return out;
}

/** Everything the new video leaves out: before the start, the words cut and after the end. */
export function cutRanges(durationMs: number, trim: [number, number], removed: [number, number][]): [number, number][] {
  const end = Math.min(trim[1] || durationMs, durationMs);
  return mergeRanges([[0, trim[0]], ...removed, [end, durationMs]]);
}

/**
 * Where playback jumps to when it just went from `prevMs` to `nowMs`: the end
 * of a cut it entered while playing, or null. A cut that a click put the
 * playhead into plays, so you can hear what you cut.
 */
export function skipTarget(prevMs: number, nowMs: number, cuts: [number, number][]): number | null {
  if (nowMs < prevMs) return null;
  for (const [a, b] of cuts) {
    if (nowMs >= a && nowMs < b && prevMs <= a + 30) return b;
  }
  return null;
}

const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600].map((s) => s * 1000);

/** The time between two labelled ticks so labels stay at least `minPx` apart. */
export function tickStep(durationMs: number, widthPx: number, minPx = 72): number {
  if (durationMs <= 0 || widthPx <= 0) return STEPS[STEPS.length - 1];
  for (const s of STEPS) if ((s / durationMs) * widthPx >= minPx) return s;
  return STEPS[STEPS.length - 1];
}

/** The ticks' times, from 0 to the end. */
export function ticks(durationMs: number, widthPx: number): number[] {
  const step = tickStep(durationMs, widthPx);
  const out: number[] = [];
  for (let t = 0; t <= durationMs && out.length < 500; t += step) out.push(t);
  return out;
}

/** The word being said at `ms` as "sentence:word", or null. Words are [startMs, endMs, text]. */
export function wordAt(words: [number, number, string][][] | null, ms: number): string | null {
  if (!words) return null;
  for (let i = 0; i < words.length; i++) {
    const s = words[i];
    if (!s.length || ms < s[0][0] || ms >= s[s.length - 1][1]) continue;
    for (let j = 0; j < s.length; j++) if (ms >= s[j][0] && ms < s[j][1]) return `${i}:${j}`;
  }
  return null;
}

/** A time where `x` (0 to 1) falls on the timeline, kept inside the recording. */
export function timeAt(fraction: number, durationMs: number): number {
  return Math.round(Math.min(1, Math.max(0, fraction)) * durationMs);
}

/** Moves one end of the part kept to `ms`, keeping at least `gapMs` between the two ends. */
export function moveTrim(trim: [number, number], end: "start" | "end", ms: number, durationMs: number, gapMs = 1000): [number, number] {
  if (end === "start") return [Math.max(0, Math.min(ms, trim[1] - gapMs)), trim[1]];
  return [trim[0], Math.min(durationMs, Math.max(ms, trim[0] + gapMs))];
}
