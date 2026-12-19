// What you do to one recording in Studio, kept with it between visits: the
// trim, the words and parts cut, the layouts, chapters, pictures and videos
// on the video track and the changes to the sound.

import type { Insert, Layout, SoundRegion } from "./api.ts";

export type Project = {
  /** The part kept by the trim handles ([0, 0] keeps it all). */
  trim: [number, number];
  /** Words struck out, by sentence and word index ("3:7"). */
  struck: string[];
  /** Parts cut from the timeline by hand (recording time). */
  cuts: [number, number][];
  /** The layout from each time on; empty keeps the recording's own. */
  layouts: [number, Layout][];
  /** Chapter starts; null keeps the marks made while recording. */
  chapters: number[] | null;
  inserts: Insert[];
  /** Volume of the whole sound, in dB. */
  gainDb: number;
  /** Both sides mixed into one. */
  mono: boolean;
  regions: SoundRegion[];
};

export const LAYOUTS: readonly { id: Layout; label: string; title: string }[] = [
  { id: "screen", label: "Screen", title: "The screen, with the camera in its bubble" },
  { id: "camera", label: "Camera", title: "Only the camera, big in the middle" },
  { id: "sideBySide", label: "Side by side", title: "The screen on the left, the camera on the right" },
];

/** Volume limits of the whole sound and of a part (dB); MUTE_DB is silence. */
export const GAIN_MIN_DB = -24;
export const GAIN_MAX_DB = 12;
export const MUTE_DB = -60;
/** Shortest part, insert and chapter gap (ms). */
export const MIN_PART_MS = 300;
export const CHAPTER_GAP_MS = 1000;
/** Most inserts in one video. */
export const MAX_INSERTS = 50;
/** How long a picture shows when it is put on the track. */
export const IMAGE_MS = 5000;

export function emptyProject(): Project {
  return { trim: [0, 0], struck: [], cuts: [], layouts: [], chapters: null, inserts: [], gainDb: 0, mono: false, regions: [] };
}

/** Where a recording's project is kept. */
export function projectKey(path: string): string {
  return `rekko.studio.v1.${path.toLowerCase()}`;
}

const num = (v: unknown, lo: number, hi: number, fallback: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : fallback;
const pair = (v: unknown, dur: number): [number, number] | null =>
  Array.isArray(v) && v.length === 2 && typeof v[0] === "number" && typeof v[1] === "number" && Number.isFinite(v[0]) && Number.isFinite(v[1])
    ? [num(v[0], 0, dur, 0), num(v[1], 0, dur, 0)]
    : null;

/** A saved project made safe for a recording `dur` ms long (anything odd is dropped). */
export function normalizeProject(raw: unknown, dur: number): Project {
  const o = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const p = emptyProject();
  const t = pair(o.trim, dur);
  if (t && t[1] > t[0]) p.trim = t;
  if (Array.isArray(o.struck)) p.struck = o.struck.filter((k): k is string => typeof k === "string" && /^\d+:\d+$/.test(k)).slice(0, 20000);
  if (Array.isArray(o.cuts)) p.cuts = o.cuts.map((c) => pair(c, dur)).filter((c): c is [number, number] => !!c && c[1] - c[0] >= 50);
  if (Array.isArray(o.layouts)) {
    const ok = new Set(LAYOUTS.map((l) => l.id));
    p.layouts = cleanLayouts(
      o.layouts.filter((l): l is [number, Layout] => Array.isArray(l) && typeof l[0] === "number" && Number.isFinite(l[0]) && ok.has(l[1])).map(([a, l]) => [num(a, 0, dur, 0), l]),
    );
  }
  if (Array.isArray(o.chapters)) p.chapters = cleanChapters(o.chapters.filter((c): c is number => typeof c === "number" && Number.isFinite(c) && c >= 0 && c < dur));
  if (Array.isArray(o.inserts))
    p.inserts = o.inserts
      .filter((i): i is Insert => !!i && typeof i === "object" && typeof (i as Insert).path === "string" && ((i as Insert).kind === "image" || (i as Insert).kind === "video"))
      .map((i) => ({
        path: i.path,
        kind: i.kind,
        startMs: num(i.startMs, 0, dur, 0),
        lenMs: num(i.lenMs, MIN_PART_MS, dur, IMAGE_MS),
        fromMs: num(i.fromMs, 0, Number.MAX_SAFE_INTEGER, 0),
      }))
      .filter((i) => i.path.trim() && i.startMs < dur)
      .slice(0, MAX_INSERTS);
  p.gainDb = num(o.gainDb, GAIN_MIN_DB, GAIN_MAX_DB, 0);
  p.mono = o.mono === true;
  if (Array.isArray(o.regions))
    p.regions = o.regions
      .filter((r): r is SoundRegion => !!r && typeof r === "object")
      .map((r) => ({ startMs: num(r.startMs, 0, dur, 0), endMs: num(r.endMs, 0, dur, 0), gainDb: num(r.gainDb, MUTE_DB, GAIN_MAX_DB, 0) }))
      .filter((r) => r.endMs - r.startMs >= 50)
      .sort((a, b) => a.startMs - b.startMs);
  return p;
}

/** Nothing changed from the recording as it came. */
export function isEmptyProject(p: Project): boolean {
  const e = emptyProject();
  return JSON.stringify({ ...p, trim: p.trim[1] > 0 ? p.trim : [0, 0] }) === JSON.stringify(e);
}

/* ----- layouts ----- */

/** Sorted, no repeat of the same layout, and nothing when it is all the screen. */
export function cleanLayouts(list: [number, Layout][]): [number, Layout][] {
  const sorted = [...list].sort((a, b) => a[0] - b[0]);
  const out: [number, Layout][] = [];
  for (const [t, l] of sorted) {
    if (out.length && out[out.length - 1][0] === t) out[out.length - 1] = [t, l];
    else if (!out.length ? true : out[out.length - 1][1] !== l) out.push([t, l]);
  }
  if (out.length && out[0][0] > 0) out.unshift([0, "screen"]);
  // Repeats again after the screen was put first.
  const merged = out.filter((e, i) => i === 0 || e[1] !== out[i - 1][1]);
  return merged.every((e) => e[1] === "screen") ? [] : merged;
}

export function layoutAt(list: [number, Layout][], t: number): Layout {
  let l: Layout = "screen";
  for (const [a, x] of list) if (a <= t) l = x;
  return l;
}

/** The layout from `from` to `to` (to the end when `to` is past it). */
export function setLayout(list: [number, Layout][], from: number, to: number, layout: Layout, dur: number): [number, Layout][] {
  const a = Math.max(0, Math.min(from, dur));
  const b = Math.max(a, Math.min(to, dur));
  const after = layoutAt(list, b);
  const kept = list.filter(([t]) => t < a || t > b);
  const next: [number, Layout][] = [...kept, [a, layout]];
  if (b < dur) next.push([b, after]);
  return cleanLayouts(next);
}

/** The layouts as spans [start, end, layout] over a recording of `dur` ms. */
export function layoutSpans(list: [number, Layout][], dur: number): { start: number; end: number; layout: Layout }[] {
  const clean = cleanLayouts(list);
  if (!clean.length) return [];
  return clean.map(([t, l], i) => ({ start: t, end: i + 1 < clean.length ? clean[i + 1][0] : dur, layout: l })).filter((s) => s.end > s.start);
}

/* ----- chapters ----- */

export function cleanChapters(list: number[]): number[] {
  const sorted = [...new Set(list.map((t) => Math.round(t)))].sort((a, b) => a - b);
  return sorted.filter((t, i) => i === 0 || t - sorted[i - 1] >= CHAPTER_GAP_MS);
}

/** A chapter starts at `t` (none is added within a second of another). */
export function addChapter(list: number[], t: number): number[] {
  if (list.some((c) => Math.abs(c - t) < CHAPTER_GAP_MS)) return list;
  return cleanChapters([...list, t]);
}

/* ----- the sound ----- */

/** `gainDb` from `from` to `to`: the parts there are replaced (0 dB clears them). */
export function setRegion(list: SoundRegion[], from: number, to: number, gainDb: number): SoundRegion[] {
  const [a, b] = from <= to ? [from, to] : [to, from];
  const out: SoundRegion[] = [];
  for (const r of list) {
    if (r.endMs <= a || r.startMs >= b) out.push(r);
    else {
      if (r.startMs < a) out.push({ ...r, endMs: a });
      if (r.endMs > b) out.push({ ...r, startMs: b });
    }
  }
  if (Math.abs(gainDb) >= 0.05 && b - a >= 50) out.push({ startMs: a, endMs: b, gainDb: Math.max(MUTE_DB, Math.min(GAIN_MAX_DB, gainDb)) });
  return out.filter((r) => r.endMs - r.startMs >= 50).sort((x, y) => x.startMs - y.startMs);
}

/** How a part's volume reads: "Muted", "+6 dB", "-3 dB". */
export function gainLabel(db: number): string {
  if (db <= MUTE_DB) return "Muted";
  const r = Math.round(db * 10) / 10;
  return `${r > 0 ? "+" : r < 0 ? "−" : ""}${Math.abs(r)} dB`;
}

/* ----- the video track ----- */

/** `insert` put at `at` (a picture shows for 5 s, a video for its length, cut at the end of the recording). */
export function placeInsert(list: Insert[], insert: Omit<Insert, "startMs">, at: number, dur: number): Insert[] {
  const start = Math.max(0, Math.min(at, Math.max(0, dur - MIN_PART_MS)));
  const len = Math.max(MIN_PART_MS, Math.min(insert.lenMs, dur - start));
  return [...list, { ...insert, startMs: Math.round(start), lenMs: Math.round(len) }].slice(0, MAX_INSERTS);
}

/** Moves insert `i` to start at `start`, or sets its length (kept inside the recording). */
export function moveInsert(list: Insert[], i: number, start: number, len: number | null, dur: number): Insert[] {
  return list.map((x, k) => {
    if (k !== i) return x;
    const l = Math.max(MIN_PART_MS, Math.min(len ?? x.lenMs, dur));
    const s = Math.max(0, Math.min(start, dur - Math.min(l, dur)));
    return { ...x, startMs: Math.round(s), lenMs: Math.round(Math.min(l, dur - s)) };
  });
}

/* ----- the plan ----- */

/** What the parts cut by hand and the struck words remove, for the plan. */
export function removedOf(p: Project, words: [number, number, string][][] | null): [number, number][] {
  const out: [number, number][] = [];
  const struck = new Set(p.struck);
  if (words)
    words.forEach((sentence, i) =>
      sentence.forEach(([a, b], j) => {
        if (struck.has(`${i}:${j}`)) out.push([a, b]);
      }),
    );
  return [...out, ...p.cuts];
}
