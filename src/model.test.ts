import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_PREFS, availability, libraryFolders, normalizePrefs, recordOptions, type Env, type Prefs } from "./model.ts";

const env: Env = { busy: false, shooting: false, cameras: 1, cursorToggle: true, captureSupported: true, hasSource: true };
const prefs = (p: Partial<Prefs> = {}): Prefs => ({ ...DEFAULT_PREFS, videoDir: "V", audioDir: "A", screenshotDir: "S", ...p });
const screen = { kind: "monitor", id: "1" } as const;

test("defaults: everything usable except camera setup", () => {
  const a = availability(prefs(), env);
  for (const k of ["source", "mic", "system", "camera", "cursor", "video", "screenshot", "record"] as const) assert.ok(a[k].on, k);
  assert.equal(a.cameraSetup.on, false);
  assert.equal(a.cameraSetup.why, "Turn on Camera to set it up.");
  assert.ok(availability(prefs({ camera: true }), env).cameraSetup.on);
});

test("audio only turns off everything about video", () => {
  const a = availability(prefs({ mode: "audio", camera: true }), env);
  for (const k of ["camera", "cameraSetup", "cursor", "video", "screenshot"] as const) {
    assert.equal(a[k].on, false, k);
    assert.ok(a[k].why, k);
  }
  assert.ok(a.mic.on && a.system.on && a.record.on);
});

test("audio only needs a microphone or system sound", () => {
  const a = availability(prefs({ mode: "audio", mic: false, system: false }), env);
  assert.equal(a.record.on, false);
  assert.equal(a.record.why, "Turn on the microphone or system sound.");
  assert.ok(availability(prefs({ mode: "audio", mic: true, system: false }), env).record.on);
  // A silent screen recording is fine.
  assert.ok(availability(prefs({ mic: false, system: false }), env).record.on);
});

test("no camera, old Windows and no source", () => {
  const a = availability(prefs({ camera: true }), { ...env, cameras: 0, cursorToggle: false });
  assert.equal(a.camera.why, "No camera found.");
  assert.equal(a.cameraSetup.on, false);
  assert.equal(a.cursor.on, false);
  assert.ok(availability(prefs(), { ...env, cameras: null }).camera.on, "unknown camera count still allows the switch");
  const b = availability(prefs(), { ...env, hasSource: false, captureSupported: true });
  assert.equal(b.record.on, false);
  assert.equal(b.screenshot.on, false);
  const c = availability(prefs({ mode: "audio", mic: true }), { ...env, captureSupported: false });
  assert.ok(c.record.on, "audio recording doesn't need screen capture");
});

test("while recording, settings lock but screenshots still work", () => {
  const a = availability(prefs({ camera: true }), { ...env, busy: true });
  for (const k of ["source", "mic", "system", "camera", "cameraSetup", "cursor", "video"] as const) assert.equal(a[k].on, false, k);
  assert.ok(a.screenshot.on);
  assert.equal(availability(prefs(), { ...env, shooting: true }).screenshot.on, false);
});

test("record options only carry what applies", () => {
  const v = recordOptions(prefs({ camera: true, cameraId: "cam1", cameraCorner: "top-left" }), screen, 1);
  assert.equal(v.mode, "screen");
  assert.deepEqual(v.source, screen);
  assert.deepEqual(v.camera, { device: "cam1", corner: "top-left", size: "medium" });
  assert.equal(v.output_dir, "V");

  const noCam = recordOptions(prefs({ camera: true }), screen, 0);
  assert.equal(noCam.camera, null);
  assert.equal(recordOptions(prefs({ camera: true }), screen, null).camera?.device, null);

  const a = recordOptions(prefs({ mode: "audio", camera: true, cursor: true, mic: true }), screen, 1);
  assert.equal(a.source, null);
  assert.equal(a.camera, null);
  assert.equal(a.cursor, false);
  assert.equal(a.output_dir, "A");
});

test("loads old and broken settings", () => {
  const old = normalizePrefs({ fps: 60, quality: "low", mic: true, outputDir: "D:\\Clips", encoder: "cpu" });
  assert.equal(old.videoDir, "D:\\Clips");
  assert.equal(old.fps, 60);
  assert.equal(old.mode, "screen");
  assert.equal(old.recordShortcut, "Alt+R");
  assert.equal(old.camera, false);

  const bad = normalizePrefs({ fps: 25, mode: "video", cameraCorner: "middle", recordShortcut: "Win+X", mic: "yes" });
  assert.equal(bad.fps, 30);
  assert.equal(bad.mode, "screen");
  assert.equal(bad.cameraCorner, "bottom-right");
  assert.equal(bad.recordShortcut, "Alt+R");
  assert.equal(bad.mic, false);

  const same = normalizePrefs({ recordShortcut: "Ctrl+Alt+9", screenshotShortcut: "ctrl+alt+9" });
  assert.equal(same.recordShortcut, "Alt+R");
  assert.equal(same.screenshotShortcut, "Alt+P");
  assert.equal(normalizePrefs({ recordShortcut: "ctrl+shift+f9" }).recordShortcut, "Ctrl+Shift+F9");
  assert.deepEqual(normalizePrefs(null), DEFAULT_PREFS);
});

test("lists each save folder once", () => {
  assert.deepEqual(libraryFolders(prefs({ videoDir: "C:\\R", audioDir: "c:\\r\\", screenshotDir: "C:\\P" })), ["C:\\R", "C:\\P"]);
  assert.deepEqual(libraryFolders(prefs({ videoDir: "", audioDir: "", screenshotDir: "" })), []);
});
