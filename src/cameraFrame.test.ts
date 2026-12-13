import { test } from "node:test";
import assert from "node:assert/strict";
import { FRAME_HEADER_BYTES, cornerAlign, parseFrame, parseNote } from "./cameraFrame.ts";

function frame(width: number, height: number, id: number, extra = 0): ArrayBuffer {
  const buf = new ArrayBuffer(FRAME_HEADER_BYTES + width * height * 4 + extra);
  const v = new DataView(buf);
  v.setUint32(0, width, true);
  v.setUint32(4, height, true);
  v.setUint32(8, id, true);
  new Uint8Array(buf, FRAME_HEADER_BYTES).fill(7);
  return buf;
}

test("parses a frame header and its pixels", () => {
  const f = parseFrame(frame(3, 2, 42));
  assert.ok(f);
  assert.equal(f.width, 3);
  assert.equal(f.height, 2);
  assert.equal(f.id, 42);
  assert.equal(f.pixels.length, 3 * 2 * 4);
  assert.ok(f.pixels.every((p) => p === 7));
});

test("ids use the full u32 range", () => {
  assert.equal(parseFrame(frame(1, 1, 0xffffffff))?.id, 0xffffffff);
});

test("refuses buffers that aren't frames", () => {
  assert.equal(parseFrame(new ArrayBuffer(4)), null);
  assert.equal(parseFrame(frame(0, 2, 1)), null);
  assert.equal(parseFrame(frame(2, 2, 1, 1)), null);
  assert.equal(parseFrame(frame(2, 2, 1).slice(0, FRAME_HEADER_BYTES + 3)), null);
  const huge = new ArrayBuffer(FRAME_HEADER_BYTES);
  new DataView(huge).setUint32(0, 100000, true);
  new DataView(huge).setUint32(4, 1, true);
  assert.equal(parseFrame(huge), null);
});

test("status notes", () => {
  assert.deepEqual(parseNote({ error: "busy" }), { error: "busy" });
  assert.deepEqual(parseNote({ live: "Cam" }), { live: "Cam" });
  assert.equal(parseNote({ other: 1 }), null);
  assert.equal(parseNote(null), null);
  assert.equal(parseNote("x"), null);
});

test("corner alignment", () => {
  assert.equal(cornerAlign("top-left"), "flex-start");
  assert.equal(cornerAlign("bottom-right"), "flex-end");
  assert.equal(cornerAlign(undefined), "center");
});
