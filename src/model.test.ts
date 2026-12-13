import { test } from "node:test";
import assert from "node:assert/strict";
import { DEFAULT_PREFS, availability, bubbleOptions, libraryFolders, normalizePrefs, recordOptions, screenshotSource, type Env, type Prefs } from "./model.ts";

const env: Env = { busy: false, shooting: false, cameras: 1, captureSupported: true, hasSource: true };
const prefs = (p: Partial<Prefs> = {}): Prefs => ({ ...DEFAULT_PREFS, videoDir: "V", audioDir: "A", screenshotDir: "S", ...p });
const screen = { kind: "monitor", id: "1" } as const;

test("defaults: everything usable", () => {
  const a = availability(prefs(), env);
  for (const k of ["source", "mic", "system", "camera", "screenshot", "record"] as const) assert.ok(a[k].on, k);
});

test("the main screen only gates its own controls", () => {
  // Video, pointer and camera setup live in Settings, which never locks them.
  assert.deepEqual(Object.keys(availability(prefs(), env)).sort(), ["camera", "mic", "record", "screenshot", "source", "system"]);
});

test("audio only turns off the camera but not screenshots", () => {
  const a = availability(prefs({ mode: "audio", camera: true }), env);
  assert.equal(a.camera.on, false);
  assert.equal(a.camera.why, "Audio-only recordings have no video.");
  assert.ok(a.screenshot.on, "screenshots take the primary screen in audio-only mode");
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
  const a = availability(prefs({ camera: true }), { ...env, cameras: 0 });
  assert.equal(a.camera.why, "No camera found.");
  assert.ok(availability(prefs(), { ...env, cameras: null }).camera.on, "unknown camera count still allows the switch");
  const b = availability(prefs(), { ...env, hasSource: false });
  assert.equal(b.record.on, false);
  assert.ok(b.screenshot.on, "a screenshot doesn't need a picked source");
  const c = availability(prefs({ mode: "audio", mic: true }), { ...env, captureSupported: false });
  assert.ok(c.record.on, "audio recording doesn't need screen capture");
  assert.equal(c.screenshot.on, false);
  assert.equal(c.screenshot.why, "Screenshots need Windows 10 version 1903 or newer.");
});

test("while recording, inputs lock but screenshots still work", () => {
  const a = availability(prefs({ camera: true }), { ...env, busy: true });
  for (const k of ["source", "mic", "system", "camera"] as const) assert.equal(a[k].on, false, k);
  assert.ok(a.screenshot.on);
  assert.equal(availability(prefs(), { ...env, shooting: true }).screenshot.on, false);
});

test("screenshots use the picked source, or the primary screen in audio-only mode", () => {
  const win = { kind: "window", id: "7" } as const;
  assert.deepEqual(screenshotSource(prefs(), win), win);
  assert.equal(screenshotSource(prefs(), null), null);
  assert.equal(screenshotSource(prefs({ mode: "audio" }), win), null);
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

test("microphone enhancement follows the setting", () => {
  assert.equal(recordOptions(prefs(), screen, 1).audio.enhance, true);
  assert.equal(recordOptions(prefs({ micEnhance: false, mic: true }), screen, 1).audio.enhance, false);
  assert.equal(recordOptions(prefs({ mode: "audio", micEnhance: false, mic: true }), null, 1).audio.enhance, false);
});

test("loads old and broken settings", () => {
  const old = normalizePrefs({ fps: 60, quality: "low", mic: true, outputDir: "D:\\Clips", encoder: "cpu" });
  assert.equal(old.videoDir, "D:\\Clips");
  assert.equal(old.fps, 60);
  assert.equal(old.mode, "screen");
  assert.equal(old.recordShortcut, "Alt+R");
  assert.equal(old.camera, false);
  assert.equal(old.micEnhance, true);
  assert.equal(old.shotShortcut, "full");

  const bad = normalizePrefs({ fps: 25, mode: "video", cameraCorner: "middle", recordShortcut: "Win+X", mic: "yes" });
  assert.equal(bad.fps, 30);
  assert.equal(bad.mode, "screen");
  assert.equal(bad.cameraCorner, "bottom-right");
  assert.equal(bad.recordShortcut, "Alt+R");
  assert.equal(bad.mic, false);
  assert.equal(normalizePrefs({ shotShortcut: "window", micEnhance: 1 }).shotShortcut, "full");
  assert.equal(normalizePrefs({ micEnhance: 1 }).micEnhance, true);
  assert.equal(normalizePrefs({ shotShortcut: "area", micEnhance: false }).shotShortcut, "area");
  assert.equal(normalizePrefs({ micEnhance: false }).micEnhance, false);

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

test("the camera bubble shows whenever the camera is on, recording or not", () => {
  assert.deepEqual(bubbleOptions(prefs({ camera: true, cameraId: "cam1", cameraSize: "large" }), 1, screen), {
    device: "cam1",
    corner: "bottom-right",
    size: "large",
    source: screen,
  });
  assert.equal(bubbleOptions(prefs({ camera: true }), 1, null)?.device, null);
  assert.equal(bubbleOptions(prefs({ camera: false }), 1, screen), null);
  assert.equal(bubbleOptions(prefs({ camera: true }), 0, screen), null);
  assert.equal(bubbleOptions(prefs({ mode: "audio", camera: true }), 1, screen), null);
});
