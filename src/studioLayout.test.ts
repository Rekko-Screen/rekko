import { test } from "node:test";
import assert from "node:assert/strict";
import { AUDIO_MAX, AUDIO_MIN, BIN_MAX, INSP_MIN, VIEW_MIN, VIEW_MIN_H, dragAudio, dragWidth, dropKind, normalizeLayout, timeAtX } from "./studioLayout.ts";

test("saved sizes are kept within bounds, and junk is dropped", () => {
  assert.deepEqual(normalizeLayout({ bin: 9999, insp: 10, audio: 100, x: 3 }), { bin: BIN_MAX, insp: INSP_MIN, audio: 100 });
  assert.deepEqual(normalizeLayout({ bin: "wide", audio: Number.NaN }), {});
  assert.deepEqual(normalizeLayout(null), {});
});

test("dragging a side panel leaves the video its room", () => {
  // The recordings grow with the mouse.
  assert.equal(dragWidth(210, 40, 1, 150, 420, 800), 250);
  // The tabs on the right grow when dragged left.
  assert.equal(dragWidth(320, -50, -1, 260, 620, 800), 370);
  // The video is already small: the panel can't take more than it leaves.
  assert.equal(dragWidth(300, 400, 1, 150, 420, VIEW_MIN + 30), 330);
  assert.equal(dragWidth(300, -400, 1, 150, 420, 800), 150);
});

test("the audio track grows when its edge is dragged up", () => {
  assert.equal(dragAudio(64, -100, 600), 164);
  assert.equal(dragAudio(64, 50, 600), AUDIO_MIN);
  assert.equal(dragAudio(64, -1000, 2000), AUDIO_MAX);
  assert.equal(dragAudio(100, -300, VIEW_MIN_H + 40), 140);
});

test("dropped files become pictures, videos or music", () => {
  assert.equal(dropKind("C:\\Pics\\Logo.PNG"), "image");
  assert.equal(dropKind("clip.mp4"), "video");
  assert.equal(dropKind("song.mp3"), "music");
  assert.equal(dropKind("notes.txt"), null);
  assert.equal(dropKind("noext"), null);
});

test("a drop lands at the moment under the mouse", () => {
  assert.equal(timeAtX(150, 100, 200, 60_000), 15_000);
  assert.equal(timeAtX(50, 100, 200, 60_000), 0);
  assert.equal(timeAtX(500, 100, 200, 60_000), 60_000);
  assert.equal(timeAtX(150, 100, 0, 60_000), 0);
});
