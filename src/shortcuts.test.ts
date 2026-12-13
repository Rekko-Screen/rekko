import { test } from "node:test";
import assert from "node:assert/strict";
import { conflict, fromKeyPress, keyFromCode, normalizeShortcut, parseShortcut } from "./shortcuts.ts";

const press = (code: string, mods: Partial<{ ctrl: boolean; alt: boolean; shift: boolean; meta: boolean }> = {}) =>
  fromKeyPress({ code, ctrlKey: !!mods.ctrl, altKey: !!mods.alt, shiftKey: !!mods.shift, metaKey: !!mods.meta });

test("parses and normalises shortcuts", () => {
  assert.equal(normalizeShortcut("alt+r"), "Alt+R");
  assert.equal(normalizeShortcut("Shift + Ctrl + F9"), "Ctrl+Shift+F9");
  assert.equal(normalizeShortcut("control+alt+7"), "Ctrl+Alt+7");
  assert.equal(normalizeShortcut("F9"), "F9");
  assert.equal(normalizeShortcut("PrintScreen"), "PrintScreen");
  assert.equal(normalizeShortcut("Ctrl+Shift+S"), "Ctrl+Shift+S");
});

test("rejects shortcuts that can't work", () => {
  for (const bad of ["", "Alt", "Ctrl+Shift", "R", "Shift+R", "Win+R", "Alt+R+T", "F12", "Ctrl+F12", "Alt+F4", "Ctrl+C", "Ctrl+V", "Alt+Tab", "Alt++"]) {
    assert.ok("error" in parseShortcut(bad), bad);
  }
  assert.ok("combo" in parseShortcut("Ctrl+Alt+C"));
  assert.ok("combo" in parseShortcut("Ctrl+Alt+F4"));
});

test("errors are readable sentences", () => {
  const r = parseShortcut("Shift+R");
  assert.ok("error" in r && r.error === "Shift+R needs Ctrl or Alt, for example Alt+R.");
});

test("detects two identical shortcuts", () => {
  assert.equal(conflict("Alt+R", "alt+r"), "Both shortcuts are the same.");
  assert.equal(conflict("Alt+R", "Alt+P"), null);
});

test("maps key codes", () => {
  assert.equal(keyFromCode("KeyQ"), "Q");
  assert.equal(keyFromCode("Digit4"), "4");
  assert.equal(keyFromCode("F11"), "F11");
  assert.equal(keyFromCode("ArrowLeft"), "Left");
  assert.equal(keyFromCode("PageDown"), "PageDown");
  assert.equal(keyFromCode("Numpad1"), null);
  assert.equal(keyFromCode("Escape"), null);
});

test("captures key presses", () => {
  assert.deepEqual(press("AltLeft", { alt: true }), { pending: "Alt+…" });
  assert.deepEqual(press("ControlLeft", { ctrl: true, shift: true }), { pending: "Ctrl+Shift+…" });
  assert.deepEqual(press("KeyR", { alt: true }), { done: "Alt+R" });
  assert.deepEqual(press("F8"), { done: "F8" });
  assert.ok("error" in press("KeyR"));
  assert.ok("error" in press("KeyR", { meta: true }));
  assert.ok("error" in press("Numpad5", { ctrl: true }));
});
