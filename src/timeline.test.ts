import { test } from "node:test";
import assert from "node:assert/strict";
import { cutRanges, mergeRanges, moveTrim, skipTarget, tickStep, ticks, timeAt, wordAt } from "./timeline.ts";

test("ranges merge and sort", () => {
  assert.deepEqual(mergeRanges([[5, 8], [0, 2], [1, 3], [9, 9]]), [[0, 3], [5, 8]]);
});

test("cuts hold the trimmed ends and the struck words", () => {
  assert.deepEqual(cutRanges(10000, [1000, 9000], [[4000, 5000]]), [[0, 1000], [4000, 5000], [9000, 10000]]);
  assert.deepEqual(cutRanges(10000, [0, 10000], []), []);
});

test("playback jumps over a cut it plays into, not one it was put in", () => {
  const cuts: [number, number][] = [[2000, 3000]];
  assert.equal(skipTarget(1990, 2010, cuts), 3000);
  assert.equal(skipTarget(2400, 2420, cuts), null);
  assert.equal(skipTarget(3000, 3016, cuts), null);
  assert.equal(skipTarget(0, 16, [[0, 1500]]), 1500);
});

test("ticks stay readable", () => {
  assert.equal(tickStep(60000, 600), 10000);
  assert.equal(tickStep(3600000, 600), 600000);
  assert.deepEqual(ticks(30000, 300), [0, 10000, 20000, 30000]);
});

test("the word at a moment", () => {
  const w: [number, number, string][][] = [[[0, 400, "Hi"], [400, 900, "there"]], [[2000, 2500, "Next"]]];
  assert.equal(wordAt(w, 500), "0:1");
  assert.equal(wordAt(w, 2100), "1:0");
  assert.equal(wordAt(w, 1500), null);
  assert.equal(wordAt(null, 0), null);
});

test("trim ends stay apart and inside", () => {
  assert.deepEqual(moveTrim([0, 10000], "start", 9800, 10000), [9000, 10000]);
  assert.deepEqual(moveTrim([2000, 10000], "end", 20000, 10000), [2000, 10000]);
  assert.equal(timeAt(1.5, 1000), 1000);
});
