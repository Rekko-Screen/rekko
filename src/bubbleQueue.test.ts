import { test } from "node:test";
import assert from "node:assert/strict";
import { bubbleQueue } from "./bubbleQueue.ts";

test("sends wishes one at a time, newest only, without repeats", async () => {
  const calls: (string | null)[] = [];
  let release: () => void = () => {};
  const q = bubbleQueue<string>(
    (v) => {
      calls.push(v);
      return v === "slow" ? new Promise((r) => (release = r)) : Promise.resolve();
    },
    () => {},
  );
  const first = q.push("slow");
  q.push("a");
  q.push("b");
  const last = q.push("c");
  assert.deepEqual(calls, ["slow"]);
  release();
  await first;
  await last;
  assert.deepEqual(calls, ["slow", "c"]);
  await q.push("c");
  assert.deepEqual(calls, ["slow", "c"]);
  await q.push(null);
  assert.deepEqual(calls, ["slow", "c", null]);
});

test("reports a failure once and tries again after an off and on", async () => {
  const errors: string[] = [];
  let calls = 0;
  const q = bubbleQueue<string>(
    async (v) => {
      calls++;
      if (v) throw new Error("Camera: busy");
    },
    (m) => errors.push(m),
  );
  await q.push("cam");
  await q.push("cam");
  assert.deepEqual(errors, ["Camera: busy"]);
  assert.equal(calls, 1);
  await q.push(null);
  await q.push("cam");
  assert.equal(calls, 3);
  assert.deepEqual(errors, ["Camera: busy", "Camera: busy"]);
});
