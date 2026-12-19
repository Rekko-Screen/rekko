import { test } from "node:test";
import assert from "node:assert/strict";
import {
  addChapter,
  cleanLayouts,
  emptyProject,
  gainLabel,
  isEmptyProject,
  layoutAt,
  layoutSpans,
  moveInsert,
  MUTE_DB,
  normalizeProject,
  placeInsert,
  removedOf,
  setLayout,
  setRegion,
} from "./project.ts";

test("a layout is set over a part and the rest stays", () => {
  let l = setLayout([], 5000, 8000, "camera", 20000);
  assert.deepEqual(l, [
    [0, "screen"],
    [5000, "camera"],
    [8000, "screen"],
  ]);
  assert.equal(layoutAt(l, 6000), "camera");
  assert.equal(layoutAt(l, 9000), "screen");
  l = setLayout(l, 6000, 30000, "sideBySide", 20000);
  assert.deepEqual(l, [
    [0, "screen"],
    [5000, "camera"],
    [6000, "sideBySide"],
  ]);
  assert.deepEqual(layoutSpans(l, 20000).at(-1), { start: 6000, end: 20000, layout: "sideBySide" });
  // Back to the screen everywhere: nothing left to keep.
  assert.deepEqual(setLayout(l, 0, 20000, "screen", 20000), []);
  assert.deepEqual(cleanLayouts([[3000, "camera"], [3000, "sideBySide"]]), [
    [0, "screen"],
    [3000, "sideBySide"],
  ]);
});

test("chapters keep a second apart and in order", () => {
  let c = addChapter([], 5000);
  c = addChapter(c, 1000);
  c = addChapter(c, 5400);
  assert.deepEqual(c, [1000, 5000]);
});

test("sound parts replace what they cover", () => {
  let r = setRegion([], 1000, 5000, MUTE_DB);
  r = setRegion(r, 2000, 3000, 6);
  assert.deepEqual(r, [
    { startMs: 1000, endMs: 2000, gainDb: MUTE_DB },
    { startMs: 2000, endMs: 3000, gainDb: 6 },
    { startMs: 3000, endMs: 5000, gainDb: MUTE_DB },
  ]);
  // 0 dB clears that part.
  assert.deepEqual(setRegion(r, 0, 2500, 0).map((x) => x.startMs), [2500, 3000]);
  assert.equal(gainLabel(MUTE_DB), "Muted");
  assert.equal(gainLabel(6), "+6 dB");
  assert.equal(gainLabel(-3.04), "−3 dB");
});

test("inserts stay inside the recording", () => {
  const pic = { path: "C:\\a.png", kind: "image" as const, lenMs: 5000, fromMs: 0 };
  let ins = placeInsert([], pic, 18000, 20000);
  assert.equal(ins[0].startMs, 18000);
  assert.equal(ins[0].lenMs, 2000, "cut at the end");
  ins = moveInsert(ins, 0, -500, null, 20000);
  assert.equal(ins[0].startMs, 0);
  ins = moveInsert(ins, 0, 0, 100, 20000);
  assert.equal(ins[0].lenMs, 300, "never too short to see");
});

test("saved projects are checked before use", () => {
  const p = normalizeProject(
    {
      trim: [1000, 9000],
      struck: ["0:1", "x", 3],
      cuts: [[100, 120], [2000, 3000]],
      layouts: [[0, "screen"], [4000, "nope"], [5000, "camera"]],
      chapters: [0, 300, 50000],
      inserts: [{ path: "C:\\v.mp4", kind: "video", startMs: 2000, lenMs: 4000, fromMs: 500 }, { path: "", kind: "image", startMs: 0, lenMs: 1 }],
      gainDb: 99,
      mono: true,
      regions: [{ startMs: 0, endMs: 10, gainDb: -6 }, { startMs: 100, endMs: 900, gainDb: -200 }],
    },
    10000,
  );
  assert.deepEqual(p.trim, [1000, 9000]);
  assert.deepEqual(p.struck, ["0:1"]);
  assert.deepEqual(p.cuts, [[2000, 3000]]);
  assert.deepEqual(p.layouts, [
    [0, "screen"],
    [5000, "camera"],
  ]);
  assert.deepEqual(p.chapters, [0], "300 ms is too close, 50 s is past the end");
  assert.equal(p.inserts.length, 1);
  assert.equal(p.gainDb, 12);
  assert.equal(p.mono, true);
  assert.deepEqual(p.regions, [{ startMs: 100, endMs: 900, gainDb: MUTE_DB }]);
  assert.deepEqual(normalizeProject("junk", 1000), emptyProject());
  assert.ok(isEmptyProject(normalizeProject(null, 1000)));
  assert.ok(!isEmptyProject(p));
});

test("the plan cuts struck words and parts cut by hand", () => {
  const p = { ...emptyProject(), struck: ["0:1"], cuts: [[5000, 6000]] as [number, number][] };
  const words: [number, number, string][][] = [
    [
      [0, 400, "Hello"],
      [500, 800, "um"],
    ],
  ];
  assert.deepEqual(removedOf(p, words), [
    [500, 800],
    [5000, 6000],
  ]);
  assert.deepEqual(removedOf(p, null), [[5000, 6000]]);
});
