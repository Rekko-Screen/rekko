import { test } from "node:test";
import assert from "node:assert/strict";
import { tabKeyTarget, tabSlug } from "./tabs.ts";

test("arrow keys move between tabs and wrap around", () => {
  assert.equal(tabKeyTarget("ArrowRight", 0, 6), 1);
  assert.equal(tabKeyTarget("ArrowRight", 5, 6), 0);
  assert.equal(tabKeyTarget("ArrowLeft", 3, 6), 2);
  assert.equal(tabKeyTarget("ArrowLeft", 0, 6), 5);
});

test("Home and End go to the first and last tab", () => {
  assert.equal(tabKeyTarget("Home", 4, 6), 0);
  assert.equal(tabKeyTarget("End", 1, 6), 5);
});

test("other keys and empty lists don't move", () => {
  assert.equal(tabKeyTarget("Enter", 2, 6), null);
  assert.equal(tabKeyTarget("ArrowDown", 2, 6), null);
  assert.equal(tabKeyTarget("ArrowRight", 0, 0), null);
  assert.equal(tabKeyTarget("ArrowRight", -1, 3), 1);
});

test("slugs are safe id fragments", () => {
  assert.equal(tabSlug("Recording"), "recording");
  assert.equal(tabSlug("Save to"), "save-to");
});
