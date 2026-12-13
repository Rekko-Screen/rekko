import { test } from "node:test";
import assert from "node:assert/strict";
import { isUsable, labelPosition, MIN_SIZE, rectFromPoints, sizeLabel, toPhysical } from "./snipGeometry.ts";

const screen = { width: 1280, height: 720 };

test("normalises drags in any direction", () => {
  const want = { x: 10, y: 20, width: 90, height: 80 };
  assert.deepEqual(rectFromPoints({ x: 10, y: 20 }, { x: 100, y: 100 }, screen), want);
  assert.deepEqual(rectFromPoints({ x: 100, y: 100 }, { x: 10, y: 20 }, screen), want);
  assert.deepEqual(rectFromPoints({ x: 10, y: 100 }, { x: 100, y: 20 }, screen), want);
  assert.deepEqual(rectFromPoints({ x: 5, y: 5 }, { x: 5, y: 5 }, screen), { x: 5, y: 5, width: 0, height: 0 });
});

test("clamps drags to the screen", () => {
  assert.deepEqual(rectFromPoints({ x: -20, y: -5 }, { x: 50, y: 40 }, screen), { x: 0, y: 0, width: 50, height: 40 });
  assert.deepEqual(rectFromPoints({ x: 1200, y: 700 }, { x: 1500, y: 900 }, screen), {
    x: 1200,
    y: 700,
    width: 80,
    height: 20,
  });
  assert.deepEqual(rectFromPoints({ x: 1400, y: 10 }, { x: 1500, y: 50 }, screen).width, 0);
});

test("scales CSS pixels to physical pixels", () => {
  // 150 % scaling: 1280×720 CSS on a 1920×1080 screen.
  const image = { width: 1920, height: 1080 };
  assert.deepEqual(toPhysical({ x: 10, y: 20, width: 100, height: 50 }, screen, image), {
    x: 15,
    y: 30,
    width: 150,
    height: 75,
  });
  // Fractional CSS values round to whole pixels and stay inside the image.
  assert.deepEqual(toPhysical({ x: 0.4, y: 0.4, width: 1280, height: 720 }, screen, image), {
    x: 1,
    y: 1,
    width: 1919,
    height: 1079,
  });
  assert.deepEqual(toPhysical({ x: 0, y: 0, width: 1280, height: 720 }, screen, image), { x: 0, y: 0, ...image });
  // 100 %: unchanged.
  assert.deepEqual(toPhysical({ x: 3, y: 4, width: 5, height: 6 }, screen, screen), { x: 3, y: 4, width: 5, height: 6 });
});

test("rejects tiny selections", () => {
  assert.equal(isUsable(null), false);
  assert.equal(isUsable({ x: 0, y: 0, width: MIN_SIZE, height: MIN_SIZE }), true);
  assert.equal(isUsable({ x: 0, y: 0, width: MIN_SIZE - 1, height: 100 }), false);
  assert.equal(isUsable({ x: 0, y: 0, width: 100, height: 0 }), false);
});

test("formats the size label", () => {
  assert.equal(sizeLabel({ x: 0, y: 0, width: 640, height: 480 }), "640 × 480");
});

test("places the size label where it fits", () => {
  const label = { width: 80, height: 20 };
  // Below.
  assert.deepEqual(labelPosition({ x: 100, y: 100, width: 200, height: 100 }, label, screen), { x: 100, y: 206 });
  // No room below: above.
  assert.deepEqual(labelPosition({ x: 100, y: 600, width: 200, height: 110 }, label, screen), { x: 100, y: 574 });
  // Full height: inside.
  assert.deepEqual(labelPosition({ x: 0, y: 0, width: 1280, height: 720 }, label, screen), { x: 6, y: 6 });
  // Kept inside horizontally.
  assert.deepEqual(labelPosition({ x: 1250, y: 100, width: 30, height: 30 }, label, screen).x, 1200);
});
