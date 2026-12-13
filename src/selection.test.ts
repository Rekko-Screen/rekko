import { test } from "node:test";
import assert from "node:assert/strict";
import { allSelected, prune, selectAll, selectedPaths, toggle } from "./selection.ts";

const list = ["a.mp4", "b.m4a", "c.png"];

test("toggles one item at a time without changing the original", () => {
  const empty = new Set<string>();
  const one = toggle(empty, "b.m4a");
  assert.deepEqual([...one], ["b.m4a"]);
  assert.equal(empty.size, 0);
  assert.deepEqual([...toggle(one, "b.m4a")], []);
  assert.deepEqual(selectedPaths(toggle(toggle(one, "c.png"), "a.mp4"), list), list);
});

test("select all and all selected", () => {
  const all = selectAll(list);
  assert.ok(allSelected(all, list));
  assert.equal(allSelected(toggle(all, "a.mp4"), list), false);
  assert.equal(allSelected(new Set(), []), false, "an empty list is never all selected");
});

test("prunes paths that are gone", () => {
  const sel = selectAll(list);
  assert.deepEqual(selectedPaths(prune(sel, ["c.png", "d.png"]), ["c.png", "d.png"]), ["c.png"]);
  assert.equal(prune(sel, []).size, 0);
});

test("selected paths keep list order", () => {
  assert.deepEqual(selectedPaths(new Set(["c.png", "a.mp4", "gone"]), list), ["a.mp4", "c.png"]);
});
