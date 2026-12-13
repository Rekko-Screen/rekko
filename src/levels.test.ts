import { test } from "node:test";
import assert from "node:assert/strict";
import { FLOOR_DB, TRACE_LENGTH, clampLevel, levelToHeight, maskLevels, pushLevel, traceBars } from "./levels.ts";

test("pushLevel keeps the newest values on the right", () => {
  let h: number[] = [];
  for (let i = 1; i <= 5; i++) h = pushLevel(h, i / 10, 3);
  assert.deepEqual(h, [0.3, 0.4, 0.5]);
  assert.equal(pushLevel([], 0.2).length, 1);
  let full: number[] = [];
  for (let i = 0; i < TRACE_LENGTH + 10; i++) full = pushLevel(full, 0.5);
  assert.equal(full.length, TRACE_LENGTH);
});

test("pushLevel does not change its input and cleans bad values", () => {
  const h = [0.1];
  const next = pushLevel(h, Number.NaN);
  assert.deepEqual(h, [0.1]);
  assert.deepEqual(next, [0.1, 0]);
  assert.deepEqual(pushLevel([], 3), [1]);
  assert.deepEqual(pushLevel([], -1), [0]);
  assert.deepEqual(pushLevel([0.1], 0.2, 0), []);
});

test("levelToHeight is a decibel scale from the floor to full scale", () => {
  assert.equal(levelToHeight(0), 0);
  assert.equal(levelToHeight(1), 1);
  assert.equal(levelToHeight(2), 1);
  assert.equal(levelToHeight(Number.NaN), 0);
  assert.equal(levelToHeight(10 ** (FLOOR_DB / 20) / 2), 0);
  // -6 dBFS is near the top, -30 dBFS (quiet speech) still clearly visible.
  assert.ok(Math.abs(levelToHeight(0.5) - (1 - 20 * Math.log10(0.5) / FLOOR_DB)) < 1e-9);
  assert.ok(levelToHeight(0.0316) > 0.4);
  let last = -1;
  for (let l = 0.0005; l <= 1; l *= 1.3) {
    const h = levelToHeight(l);
    assert.ok(h >= last, `not monotonic at ${l}`);
    last = h;
  }
});

test("traceBars pads with silence and keeps the newest on the right", () => {
  const bars = traceBars([1, 0.5], 4);
  assert.equal(bars.length, 4);
  assert.deepEqual(bars.slice(0, 2), [0, 0]);
  assert.equal(bars[2], 1);
  assert.equal(bars[3], levelToHeight(0.5));
  assert.deepEqual(traceBars([0.1, 0.2, 1], 2), [levelToHeight(0.2), 1]);
  assert.deepEqual(traceBars([], 3), [0, 0, 0]);
});

test("maskLevels zeroes what is off", () => {
  assert.deepEqual(maskLevels({ mic: 0.4, system: 0.7 }, { mic: true, system: false }), { mic: 0.4, system: 0 });
  assert.deepEqual(maskLevels({ mic: 2, system: 0.7 }, { mic: true, system: true }), { mic: 1, system: 0.7 });
  assert.equal(clampLevel(Infinity), 0);
});
