import { test } from "node:test";
import assert from "node:assert/strict";
import { normalizedRect } from "./snipRect.ts";

test("the dragged area has its top-left first whichever way it was dragged", () => {
  assert.deepEqual(normalizedRect({ x0: 50, y0: 40, x1: 10, y1: 20 }), { x: 10, y: 20, width: 40, height: 20 });
  assert.deepEqual(normalizedRect({ x0: 10, y0: 20, x1: 50, y1: 40 }), { x: 10, y: 20, width: 40, height: 20 });
});
