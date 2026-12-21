import { test } from "node:test";
import assert from "node:assert/strict";
import { platformOf, words } from "./platform.ts";

test("an unknown or missing platform is Windows (older backends send none)", () => {
  assert.equal(platformOf(undefined), "windows");
  assert.equal(platformOf("linux"), "linux");
  assert.equal(platformOf("macos"), "macos");
});

test("each system has its own words", () => {
  assert.equal(words("windows").bin, "the Recycle Bin");
  assert.equal(words("macos").bin, "the Trash");
  assert.equal(words("linux").system, "Linux");
  assert.match(words("macos").captureBlocked, /Screen Recording/);
  assert.match(words("linux", true).captureBlocked, /screen sharing/);
  assert.equal(words("windows").hideOwnMissing, null);
});
