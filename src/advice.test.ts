import { test } from "node:test";
import assert from "node:assert/strict";
import { adviceFor, listOf, needsMic } from "./advice.ts";
import { DEFAULT_PREFS, type Prefs } from "./model.ts";

const base = (o: Partial<Prefs> = {}): Prefs => ({ ...DEFAULT_PREFS, experience: "artisan", ...o });

test("defaults give no advice", () => {
  assert.deepEqual(adviceFor(base(), base()), []);
});

test("the mouse halo without the mouse", () => {
  const a = adviceFor(base({ cursor: false }), base({ cursor: false, cursorHighlight: true }));
  assert.equal(a.length, 1);
  assert.deepEqual(a[0].fix.changes, { cursor: true });
  // Already there: not said again.
  assert.deepEqual(adviceFor(base({ cursor: false, cursorHighlight: true }), base({ cursor: false, cursorHighlight: true, fps: 15 })), []);
});

test("camera background with a heavy recording", () => {
  const a = adviceFor(base({ fps: 60 }), base({ fps: 60, cameraBackground: "blur" }));
  assert.equal(a[0].id, "camera-background-heavy");
  assert.deepEqual(a[0].fix.changes, { fps: 30 });
  assert.match(a[0].title, /60 fps/);
  const b = adviceFor(base({ cameraBackground: "silhouette" }), base({ cameraBackground: "silhouette", resolution: "2160" }));
  assert.deepEqual(b[0].fix.changes, { resolution: "1080" });
  assert.match(b[0].title, /Silhouette with 4K/);
  assert.deepEqual(adviceFor(base(), base({ cameraBackground: "blur" })), []);
});

test("the processor with 4K at 60 fps", () => {
  const a = adviceFor(base({ fps: 60, resolution: "2160" }), base({ fps: 60, resolution: "2160", encoder: "cpu" }));
  assert.deepEqual(a.map((x) => x.id), ["processor-heavy"]);
});

test("features that need the microphone", () => {
  assert.deepEqual(needsMic(base()), []);
  assert.deepEqual(needsMic(base({ subtitles: true, removeSilences: true })), ["subtitles", "silence removal"]);
  assert.equal(listOf(["a"]), "a");
  assert.equal(listOf(["a", "b", "c"]), "a, b and c");
});

test("Normal mode gives no advice about the helpers it pauses", () => {
  const before = { ...DEFAULT_PREFS };
  assert.deepEqual(adviceFor(before, { ...before, cursorHighlight: true, cursor: false }), []);
  assert.deepEqual(needsMic({ ...before, subtitles: true }), []);
});
