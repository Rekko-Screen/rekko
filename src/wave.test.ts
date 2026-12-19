import { test } from "node:test";
import assert from "node:assert/strict";
import { clampZoom, columns, scrollKeeping, stripCount, waveHeight, wavePeak, ZOOM_MAX } from "./wave.ts";

test("a quiet voice still shows clearly", () => {
  // A voice at 1/20 of full scale, the loudest moment of its recording.
  assert.equal(waveHeight(12, 12), 1, "the loudest fills the track");
  assert.ok(waveHeight(6, 12) > 0.85, "half as loud is still big");
  assert.ok(waveHeight(1, 255) > 0, "very quiet is a thin line");
  assert.equal(waveHeight(0, 12), 0);
  assert.equal(waveHeight(5, 0), 0);
  assert.ok(waveHeight(12, 12, -12) < 0.8, "a lower volume draws lower");
  assert.equal(waveHeight(12, 12, 6), 1);
});

test("the loudest point ignores a single bump", () => {
  const s = new Array(5000).fill(20);
  s[100] = 250;
  assert.equal(wavePeak(s), 20);
  assert.equal(wavePeak([0, 0]), 0);
  assert.equal(wavePeak([3, 9], [40]), 40);
});

test("columns cover the part shown at any stretch", () => {
  const slices = Array.from({ length: 1000 }, (_, i) => (i === 500 ? 200 : 10));
  // The whole sound in 100 pixels: the loud slice shows in one of them.
  const all = columns(slices, 10_000, 0, 10_000, 100);
  assert.equal(all.length, 100);
  assert.equal(all[50], 200);
  assert.equal(all.filter((v) => v === 200).length, 1);
  // Stretched a lot: 1 s over 400 pixels, several pixels per slice.
  const near = columns(slices, 10_000, 4_900, 5_100, 400);
  assert.ok(near.filter((v) => v === 200).length >= 15);
  assert.deepEqual(columns([], 1000, 0, 1000, 3), [0, 0, 0]);
});

test("zooming keeps the moment under the mouse", () => {
  assert.equal(clampZoom(1000), ZOOM_MAX);
  assert.equal(clampZoom(0.2), 1);
  assert.equal(clampZoom(NaN), 1);
  // 10 s drawn 4000 px wide in an 800 px view: 5 s stays 300 px from the left.
  assert.equal(scrollKeeping(5000, 300, 4000, 10_000, 800), 1700);
  assert.equal(scrollKeeping(100, 300, 4000, 10_000, 800), 0);
  assert.equal(scrollKeeping(10_000, 0, 4000, 10_000, 800), 3200);
  assert.equal(stripCount(1), 14);
  assert.equal(stripCount(256), 120);
});
