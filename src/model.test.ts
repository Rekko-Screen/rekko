import { test } from "node:test";
import assert from "node:assert/strict";
import {
  isNewer,
  activeShortcuts,
  editsAfterRecording,
  effectsOf,
  screenSizeLine,
  videoSize,
  hexColor,
  shortcutClash,
  AUDIO_FORMATS,
  SHORTCUT_KEYS,
  SUBTITLE_LANGUAGES,
  DEFAULT_PREFS,
  RESOLUTIONS,
  VIDEO_FORMATS,
  areaLabel,
  availability,
  bubbleOptions,
  formatProblem,
  libraryFolders,
  launchPrefs,
  normalizePrefs,
  VIDEO_QUALITIES,
  recordOptions,
  resetPrefs,
  applyPreset,
  presetOf,
  needsWords,
  studioPlan,
  keptMs,
  studioRecordings,
  PRESET_STEPS,
  resolutionLabel,
  resolutionHint,
  cameraWeakPoints,
  cpuGoodEnough,
  resolutionTooBig,
  zoomName,
  screenshotSource,
  sourceExists,
  type Env,
  type Prefs,
  timeLeft,
  recordFinish,
  recordFinishPlan,
  zoomAtAngle,
  zoomFill,
  micTestSummary,
  micTestVoice,
  voiceOptions,
} from "./model.ts";
import type { AreaSel, Sources } from "./api.ts";
import { readFileSync } from "node:fs";

const env: Env = { busy: false, shooting: false, cameras: 1, captureSupported: true, hasSource: true };
const prefs = (p: Partial<Prefs> = {}): Prefs => ({ ...DEFAULT_PREFS, videoDir: "V", audioDir: "A", screenshotDir: "S", ...p });
/** Settings with no Studio step on. */
const plain = (p: Partial<Prefs> = {}): Prefs => prefs({ ...PRESET_STEPS.raw, ...p });
const screen = { kind: "monitor", id: "1" } as const;
const area: AreaSel = { kind: "area", monitor: "2", x: 100, y: 50, width: 1280, height: 720 };
const sources: Sources = {
  monitors: [
    { id: "1", name: "Screen 1", width: 1920, height: 1080, refresh_rate: 60, primary: true },
    { id: "2", name: "Screen 2", width: 2560, height: 1440, refresh_rate: 60, primary: false },
  ],
  windows: [{ id: "7", title: "Notes", process: "notes.exe", width: 800, height: 600 }],
};

test("defaults: everything usable", () => {
  const a = availability(prefs(), env);
  for (const k of ["source", "mic", "system", "camera", "screenshot", "record"] as const) assert.ok(a[k].on, k);
});

test("the main screen only gates its own controls", () => {
  // Video, pointer and camera setup live in Settings, which never locks them.
  assert.deepEqual(Object.keys(availability(prefs(), env)).sort(), ["camera", "mic", "record", "screenshot", "source", "system"]);
});

test("audio only turns off the camera but not screenshots", () => {
  const a = availability(prefs({ mode: "audio", camera: true, system: true }), env);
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

test("a full screenshot of an area takes its whole screen", () => {
  assert.deepEqual(screenshotSource(prefs(), area), { kind: "monitor", id: "2" });
  assert.equal(screenshotSource(prefs({ mode: "audio" }), area), null);
});

test("areas are recorded as picked and named by their screen", () => {
  const o = recordOptions(prefs(), area, 1);
  assert.deepEqual(o.source, area);
  assert.equal(areaLabel(area, sources), "Area 1280 × 720 on Screen 2");
  assert.equal(areaLabel(area, { monitors: [], windows: [] }), "Area 1280 × 720");
});

test("a picked source is gone when its screen or window is", () => {
  assert.ok(sourceExists(screen, sources));
  assert.ok(sourceExists({ kind: "window", id: "7" }, sources));
  assert.ok(sourceExists(area, sources));
  assert.equal(sourceExists({ kind: "window", id: "8" }, sources), false);
  assert.equal(sourceExists({ ...area, monitor: "3" }, sources), false);
  assert.equal(sourceExists({ kind: "monitor", id: "7" }, sources), false);
});

test("resolution presets", () => {
  // Full HD by default, the usual size for tutorials (a smaller screen stays as it is).
  assert.equal(DEFAULT_PREFS.resolution, "1080");
  assert.equal(DEFAULT_PREFS.fps, 30);
  assert.equal(recordOptions(prefs(), screen, 1).resolution, "1080");
  assert.equal(recordOptions(prefs({ resolution: "720" }), screen, 1).resolution, "720");
  assert.deepEqual(RESOLUTIONS.map(resolutionLabel), ["Original", "4K (2160p)", "2K (1440p)", "Full HD (1080p)", "HD (720p)", "480p", "360p", "240p", "144p"]);
  assert.equal(normalizePrefs({ resolution: "1080" }).resolution, "1080");
  assert.equal(normalizePrefs({ resolution: "1081" }).resolution, "1080");
  assert.equal(normalizePrefs({ resolution: 720 }).resolution, "1080");
  assert.equal(normalizePrefs({ resolution: "original" }).resolution, "original", "a saved choice stays");
});

test("record options only carry what applies", () => {
  const v = recordOptions(prefs({ camera: true, cameraId: "cam1", cameraCorner: "top-left" }), screen, 1);
  assert.equal(v.mode, "screen");
  assert.deepEqual(v.source, screen);
  assert.deepEqual(v.camera, { device: "cam1", corner: "top-left", size: "medium", position: null });
  const moved = recordOptions(prefs({ camera: true, cameraPosition: { x: 0.25, y: 1 } }), screen, 1);
  assert.deepEqual(moved.camera?.position, { x: 0.25, y: 1 });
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

test("the voice is recorded as it is and cleaned up in Studio", () => {
  assert.equal(recordOptions(prefs(), screen, 1).audio.enhance, false);
  assert.equal(recordOptions(prefs({ cleanVoice: true, mic: true }), screen, 1).audio.enhance, false);
  assert.equal(recordOptions(prefs({ mode: "audio", cleanVoice: true, mic: true }), null, 1).audio.enhance, false);
  // The old switch carries over to Studio.
  assert.equal(normalizePrefs({ micEnhance: true }).cleanVoice, true);
  assert.equal(normalizePrefs({ micEnhance: true, cleanVoice: false }).cleanVoice, false);
  assert.equal(studioPlan(prefs({ cleanVoice: true }), [0, 0], null, new Set()).sound.enhance, true);
});

test("live effects stay out of the recording, the retakes follow the old redo switch", () => {
  const p = prefs({ cursorHighlight: true, keystrokes: true, cutRetakes: true, drawing: true });
  const fx = recordOptions(p, screen, 1).effects!;
  assert.deepEqual([fx.cursorHighlight, fx.keystrokes, fx.cutRetakes, fx.drawing], [false, false, false, true]);
  assert.equal(effectsOf(p).cursorHighlight, true, "Studio draws it");
  // Saved before 0.21: the redo switch became the retakes; a preset keeps matching.
  const before = (preset: "raw" | "youtube", more: Record<string, unknown> = {}) => {
    const o: Record<string, unknown> = { ...applyPreset(preset), ...more };
    delete o.cutRetakes;
    return normalizePrefs(o);
  };
  assert.equal(before("raw", { redo: true }).cutRetakes, true);
  const yt = before("youtube");
  assert.equal(yt.cutRetakes, true);
  assert.equal(presetOf(yt), "youtube");
  assert.equal(before("raw").cutRetakes, false);
  assert.equal(presetOf(before("raw")), "raw");
  // The layout, chapter and redo shortcuts are gone.
  assert.deepEqual(Object.keys(activeShortcuts(prefs())).sort(), ["draw", "notes", "record", "screenshot"]);
});

test("loads old and broken settings", () => {
  const old = normalizePrefs({ fps: 60, quality: "low", mic: true, outputDir: "D:\\Clips", encoder: "cpu" });
  assert.equal(old.videoDir, "D:\\Clips");
  assert.equal(old.fps, 60);
  assert.equal(old.mode, "screen");
  assert.equal(old.recordShortcut, "Alt+R");
  assert.equal(old.camera, false);
  // Voice clean-up is off unless turned on.
  assert.equal(old.cleanVoice, false);
  assert.equal(old.cameraPosition, null);
  assert.equal(old.shotShortcut, "full");
  // The old quality setting is gone: every value becomes the original resolution.
  assert.equal(old.resolution, "original");
  assert.equal("quality" in old, false);
  for (const quality of ["low", "medium", "high"]) assert.equal(normalizePrefs({ quality }).resolution, "original");

  const bad = normalizePrefs({ fps: 25, mode: "video", cameraCorner: "middle", recordShortcut: "Win+X", mic: "yes" });
  assert.equal(bad.fps, 30);
  assert.equal(bad.mode, "screen");
  assert.equal(bad.cameraCorner, "bottom-right");
  assert.equal(bad.recordShortcut, "Alt+R");
  assert.equal(bad.mic, false);
  assert.equal(normalizePrefs({ shotShortcut: "window", micEnhance: 1 }).shotShortcut, "full");
  assert.equal(normalizePrefs({ micEnhance: 1 }).cleanVoice, false);
  assert.equal(normalizePrefs({ shotShortcut: "area", micEnhance: false }).shotShortcut, "area");
  assert.equal(normalizePrefs({ cleanVoice: true }).cleanVoice, true);
  // A dragged camera position is kept inside 0..1; anything else puts the camera back in its corner.
  assert.deepEqual(normalizePrefs({ cameraPosition: { x: 0.3, y: 0.7 } }).cameraPosition, { x: 0.3, y: 0.7 });
  assert.deepEqual(normalizePrefs({ cameraPosition: { x: -2, y: 4 } }).cameraPosition, { x: 0, y: 1 });
  for (const cameraPosition of [null, "top", { x: "1", y: 0 }, { x: NaN, y: 0 }, { x: 0.5 }]) {
    assert.equal(normalizePrefs({ cameraPosition }).cameraPosition, null);
  }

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
    position: null,
    source: screen,
  });
  assert.deepEqual(bubbleOptions(prefs({ camera: true, cameraPosition: { x: 0.5, y: 0.1 } }), 1, screen)?.position, { x: 0.5, y: 0.1 });
  assert.equal(bubbleOptions(prefs({ camera: true }), 1, null)?.device, null);
  assert.equal(bubbleOptions(prefs({ camera: false }), 1, screen), null);
  assert.equal(bubbleOptions(prefs({ camera: true }), 0, screen), null);
  assert.equal(bubbleOptions(prefs({ mode: "audio", camera: true }), 1, screen), null);
});

test("output formats default to MP4 and M4A and fall back when this PC can't write them", () => {
  assert.equal(DEFAULT_PREFS.videoFormat, "mp4");
  assert.equal(DEFAULT_PREFS.audioFormat, "m4a");
  assert.equal(VIDEO_FORMATS[0].id, "mp4");
  assert.equal(AUDIO_FORMATS[0].id, "m4a");
  const o = recordOptions(prefs({ videoFormat: "wmv", audioFormat: "flac" }), screen, 1);
  assert.equal(o.video_format, "wmv");
  assert.equal(o.audio_format, "flac");
  const formats = [
    { id: "wmv" as const, ok: false, reason: "Needs the Windows Media encoders." },
    { id: "flac" as const, ok: true, reason: null },
  ];
  const f = recordOptions(prefs({ videoFormat: "wmv", audioFormat: "flac" }), screen, 1, formats);
  assert.equal(f.video_format, "mp4");
  assert.equal(f.audio_format, "flac");
  assert.equal(formatProblem("wmv", formats), "Needs the Windows Media encoders.");
  assert.equal(formatProblem("flac", formats), null);
  assert.equal(formatProblem("mp3", null), null, "unknown while checking");
});

test("saved formats are read back, bad ones become the defaults", () => {
  assert.equal(normalizePrefs({ videoFormat: "mp4-hevc", audioFormat: "wav" }).videoFormat, "mp4-hevc");
  assert.equal(normalizePrefs({ videoFormat: "mp4-hevc", audioFormat: "wav" }).audioFormat, "wav");
  assert.equal(normalizePrefs({ videoFormat: "avi", audioFormat: 3 }).videoFormat, "mp4");
  assert.equal(normalizePrefs({ videoFormat: "avi", audioFormat: 3 }).audioFormat, "m4a");
  assert.equal(normalizePrefs({}).videoFormat, "mp4");
});

test("reset all settings keeps the default folders and the GPU finding", () => {
  const changed = prefs({ fps: 60, mode: "audio", camera: true, videoFormat: "wmv", recordShortcut: "Ctrl+Shift+X", gpuBad: true });
  const r = resetPrefs(changed, { video: "D:\\V", audio: "D:\\A", screenshot: "D:\\S" });
  assert.deepEqual(r, { ...DEFAULT_PREFS, videoDir: "D:\\V", audioDir: "D:\\A", screenshotDir: "D:\\S", gpuBad: true });
  const kept = resetPrefs(changed, null);
  assert.equal(kept.videoDir, "V");
  assert.equal(kept.fps, DEFAULT_PREFS.fps);
});

test("reset puts Studio back on the YouTube preset", () => {
  const r = resetPrefs(prefs({ ...PRESET_STEPS.raw, zoomLevel: 3, drawing: true, subtitleWords: "Rekko", mic: true, camera: true, editAfterRecording: true, studioPreset: "raw" }), null);
  assert.equal(r.studioPreset, "youtube");
  assert.equal(presetOf(r), "youtube");
  assert.equal(r.autoZoom && r.removeSilences && r.subtitles && r.cutFillers && r.autoChapters && r.youtubeText, true);
  assert.equal(r.autoShorts, false, "Shorts take longer, so they stay off");
  assert.equal(r.editAfterRecording, false, "Studio makes the video only when asked");
  assert.equal(r.zoomLevel, 2, "Medium");
  assert.equal(r.drawing, false);
  assert.equal(r.subtitleWords, "");
  assert.equal(r.mic || r.system || r.camera, false, "sound and camera off");
  assert.equal(r.resolution, "1080");
  assert.equal(r.recordCountdown, 3);
  assert.equal(r.subtitleTarget, "", "no translation unless picked");
});

test("isNewer compares a release tag with the app version", () => {
  assert.equal(isNewer("v0.7.0", "0.6.0"), true);
  assert.equal(isNewer("v0.6.0", "0.6.0"), false);
  assert.equal(isNewer("v0.5.9", "0.6.0"), false);
  assert.equal(isNewer("v1.0.0", "0.10.3"), true);
  assert.equal(isNewer("", "0.6.0"), false);
});

test("countdown and delete-without-asking settings", () => {
  // A 3-second countdown by default; deleting asks first by default.
  assert.equal(DEFAULT_PREFS.recordCountdown, 3);
  assert.equal(DEFAULT_PREFS.deleteWithoutAsking, false);
  assert.equal(normalizePrefs({ fps: 60 }).recordCountdown, 3);
  assert.equal(normalizePrefs({ fps: 60 }).deleteWithoutAsking, false);
  for (const s of [0, 3, 5, 10]) assert.equal(normalizePrefs({ recordCountdown: s }).recordCountdown, s);
  for (const bad of [4, -3, "5", null, 99]) assert.equal(normalizePrefs({ recordCountdown: bad }).recordCountdown, 3);
  // 0.9.0 saved "countdown", off by default: off becomes the new 3 s default, a picked count carries over.
  assert.equal(normalizePrefs({ countdown: 0 }).recordCountdown, 3);
  assert.equal(normalizePrefs({ countdown: 10 }).recordCountdown, 10);
  assert.equal(normalizePrefs({ countdown: 5, recordCountdown: 0 }).recordCountdown, 0);
  assert.equal("countdown" in normalizePrefs({ countdown: 5 }), false);
  assert.equal(normalizePrefs({ deleteWithoutAsking: true }).deleteWithoutAsking, true);
  assert.equal(normalizePrefs({ deleteWithoutAsking: "yes" }).deleteWithoutAsking, false);
});

test("automatic updates are off unless turned on", () => {
  assert.equal(DEFAULT_PREFS.autoUpdate, false);
  assert.equal(normalizePrefs({ fps: 60 }).autoUpdate, false);
  assert.equal(normalizePrefs({ autoUpdate: true }).autoUpdate, true);
  assert.equal(normalizePrefs({ autoUpdate: 1 }).autoUpdate, false);
});

test("recording waits for a microphone that is still starting, only when it is on", () => {
  assert.equal(availability(prefs({ mic: true }), { ...env, micStarting: true }).record.on, false);
  assert.equal(availability(prefs({ mic: false }), { ...env, micStarting: true }).record.on, true);
  assert.equal(availability(prefs({ mic: true }), { ...env, micStarting: false }).record.on, true);
});

test("the app starts with the microphone, system sound and camera off", () => {
  assert.equal(DEFAULT_PREFS.mic, false);
  assert.equal(DEFAULT_PREFS.system, false);
  assert.equal(DEFAULT_PREFS.camera, false);
  const p = launchPrefs({ mic: true, system: true, camera: true, fps: 60 });
  assert.deepEqual([p.mic, p.system, p.camera], [false, false, false]);
  assert.equal(p.fps, 60, "other saved settings are kept");
});

const FEATURES = [
  "cursorHighlight",
  "keystrokes",
  "drawing",
  "notes",
  "intro",
  "outro",
] as const;

test("every new feature is off by default and keeps its own saved switch", () => {
  for (const f of FEATURES) assert.equal(DEFAULT_PREFS[f], false, f);
  for (const f of FEATURES) {
    const on = normalizePrefs({ [f]: true });
    assert.equal(on[f], true, f);
    for (const g of FEATURES) {
      // An intro saved before 0.16 also meant an outro.
      if (g !== f && !(f === "intro" && g === "outro")) assert.equal(on[g], false, `${f} turned ${g} on`);
    }
    assert.equal(normalizePrefs({ [f]: "yes" })[f], false, `${f} ignores a bad value`);
  }
  assert.equal(normalizePrefs({ shortExport: true }).shortExport, false, "Studio's export replaces the Shorts copy");
  // The Studio steps start on the YouTube preset; a step saved on stays on.
  for (const f of ["autoZoom", "removeSilences", "subtitles"] as const) {
    assert.equal(DEFAULT_PREFS[f], true, f);
    assert.equal(normalizePrefs({ [f]: true, studioPreset: "youtube" })[f], true, f);
    assert.equal(normalizePrefs({ [f]: false, studioPreset: "raw" })[f], false, f);
    assert.equal(normalizePrefs({ [f]: "yes", studioPreset: "youtube" })[f], true, `${f} ignores a bad value`);
  }
  assert.equal(DEFAULT_PREFS.appTheme, "system");
  assert.equal(normalizePrefs({ appTheme: "light" }).appTheme, "light");
  assert.equal(normalizePrefs({ appTheme: "pink" }).appTheme, "system");
  // 0.11.0 saved its dark default as `theme`: the theme now follows Windows.
  assert.equal(normalizePrefs({ theme: "dark" }).appTheme, "system");
});

test("camera background is off by default, and 0.11.0's blur switch carries over", () => {
  assert.equal(DEFAULT_PREFS.cameraBackground, "off");
  assert.equal(normalizePrefs({ cameraBlur: true }).cameraBackground, "blur");
  assert.equal(normalizePrefs({ cameraBlur: false }).cameraBackground, "off");
  assert.equal(normalizePrefs({ cameraBackground: "silhouette", cameraBlur: true }).cameraBackground, "silhouette");
  assert.equal(normalizePrefs({ cameraBackground: "green" }).cameraBackground, "off");
});

test("sound kbps and video quality are checked and sent with a recording", () => {
  assert.equal(DEFAULT_PREFS.audioKbps, 192);
  assert.equal(DEFAULT_PREFS.videoQuality, "high");
  assert.equal(DEFAULT_PREFS.videoKbps, 0);
  assert.equal(normalizePrefs({ audioKbps: 320 }).audioKbps, 320);
  assert.equal(normalizePrefs({ audioKbps: 200 }).audioKbps, 192);
  assert.equal(normalizePrefs({ videoQuality: "max" }).videoQuality, "max");
  assert.equal(normalizePrefs({ videoQuality: "ultra" }).videoQuality, "high");
  // 0.27: six levels; saved Good, High and Maximum load as they were.
  for (const q of ["lowest", "low", "good", "high", "veryhigh", "max"]) assert.equal(normalizePrefs({ videoQuality: q }).videoQuality, q);
  assert.deepEqual(VIDEO_QUALITIES.map((q) => q.label), ["Lowest", "Low", "Good", "High", "Very high", "Maximum"]);
  const shares = VIDEO_QUALITIES.map((q) => q.share);
  assert.ok(shares.every((v, i) => i === 0 || v > shares[i - 1]));
  assert.equal(VIDEO_QUALITIES.find((q) => q.id === "high")?.share, 1);
  assert.equal(normalizePrefs({ videoKbps: 12000 }).videoKbps, 12000);
  assert.equal(normalizePrefs({ videoKbps: "9000" }).videoKbps, 9000);
  assert.equal(normalizePrefs({ videoKbps: 10 }).videoKbps, 500);
  assert.equal(normalizePrefs({ videoKbps: 999999 }).videoKbps, 80000);
  assert.equal(normalizePrefs({ videoKbps: -3 }).videoKbps, 0);
  const o = recordOptions({ ...DEFAULT_PREFS, audioKbps: 256, videoQuality: "good", videoKbps: 0 }, null, 0);
  assert.deepEqual(o.quality, { audioKbps: 256, video: "good", videoKbps: 0 });
});

test("subtitle language and zoom level are checked when loaded", () => {
  assert.equal(DEFAULT_PREFS.subtitleLanguage, "auto");
  assert.equal(normalizePrefs({ subtitleLanguage: "fr" }).subtitleLanguage, "fr");
  assert.equal(normalizePrefs({ subtitleLanguage: "xx" }).subtitleLanguage, "auto");
  assert.equal(normalizePrefs({ zoomLevel: 2.5 }).zoomLevel, 2.5);
  assert.equal(normalizePrefs({ zoomLevel: 9 }).zoomLevel, 3);
  assert.equal(normalizePrefs({ zoomLevel: 1.1 }).zoomLevel, 1.25);
  assert.equal(normalizePrefs({ zoomLevel: 2.6 }).zoomLevel, 2.5);
  assert.equal(normalizePrefs({ zoomLevel: "2" }).zoomLevel, DEFAULT_PREFS.zoomLevel);
  assert.equal(zoomName(1.25), "Subtle");
  assert.equal(zoomName(1.75), "Light");
  assert.equal(zoomName(2), "Medium");
  assert.equal(zoomName(3), "Max");
  assert.equal(normalizePrefs({ introName: "x".repeat(200) }).introName.length, 60);
});

test("subtitle languages are the ones the backend accepts", () => {
  const rust = readFileSync(new URL("../src-tauri/src/speech.rs", import.meta.url), "utf8");
  const m = /pub const LANGUAGES: &\[&str\] = &\[([^\]]*)\]/.exec(rust);
  assert.ok(m, "LANGUAGES found in speech.rs");
  const backend = [...m[1].matchAll(/"([a-z]+)"/g)].map((x) => x[1]);
  assert.deepEqual(SUBTITLE_LANGUAGES.map(([c]) => c), backend);
});

test("effects sent with a recording match the backend's fields", () => {
  const rust = readFileSync(new URL("../src-tauri/src/effects.rs", import.meta.url), "utf8");
  const body = /pub struct Effects \{([\s\S]*?)\n\}/.exec(rust)?.[1] ?? "";
  const fields = [...body.matchAll(/pub (\w+):/g)].map((x) => x[1].replace(/_(\w)/g, (_, c: string) => c.toUpperCase()));
  assert.ok(fields.length >= 10);
  // Set by Studio itself from the plan, not by the app; and the ones only
  // the copy made after recording sets (recordFinish).
  const internal = ["chapters", "redo", "smartZoom", "deadTime", "sharpZoom", "smoothCursor", "screenTuned"];
  const finish = recordFinish(DEFAULT_PREFS);
  for (const k of internal.slice(2)) assert.ok(finish && k in finish, `recordFinish sets ${k}`);
  assert.deepEqual(Object.keys(effectsOf(DEFAULT_PREFS)).sort(), fields.filter((f) => !internal.includes(f)).sort());
});

test("record options carry the effects of screen recordings only", () => {
  const p = plain({ drawing: true, subtitles: true, subtitleLanguage: "fr", introName: "  Toscani  ", zoomLevel: 1.5 });
  const v = recordOptions(p, screen, 1);
  assert.equal(v.effects?.drawing, true);
  assert.equal(v.effects?.subtitles, true);
  assert.equal(v.effects?.subtitleLanguage, "fr");
  assert.equal(v.effects?.introName, "Toscani");
  assert.equal(v.effects?.zoomLevel, 1.5);
  assert.equal(v.effects?.autoZoom, false);
  assert.equal(recordOptions({ ...p, mode: "audio", mic: true }, screen, 1).effects, undefined);
});

test("a shortcut is registered only while its feature is on", () => {
  const off = activeShortcuts(plain());
  assert.equal(off.record, DEFAULT_PREFS.recordShortcut);
  assert.equal(off.screenshot, DEFAULT_PREFS.screenshotShortcut);
  for (const a of ["draw", "notes"] as const) assert.equal(off[a], null, a);
  const on = activeShortcuts(plain({ drawing: true, notes: true }));
  assert.equal(on.draw, DEFAULT_PREFS.drawShortcut);
  assert.equal(on.notes, DEFAULT_PREFS.notesShortcut);
});

test("two actions can't share a shortcut", () => {
  const p = prefs();
  const defaults = SHORTCUT_KEYS.map((k) => p[k]);
  assert.equal(new Set(defaults).size, defaults.length, "defaults are all different");
  assert.match(shortcutClash(p, "drawShortcut", p.recordShortcut) ?? "", /Record/);
  assert.equal(shortcutClash(p, "recordShortcut", p.recordShortcut), null, "its own shortcut is fine");
  assert.equal(shortcutClash(p, "drawShortcut", "Ctrl+Alt+F9"), null);
  // A saved clash puts every shortcut back to its default.
  const loaded = normalizePrefs({ drawShortcut: DEFAULT_PREFS.recordShortcut });
  assert.equal(loaded.drawShortcut, DEFAULT_PREFS.drawShortcut);
});

test("Studio makes the video after recording only when that is on", () => {
  assert.equal(editsAfterRecording(prefs()), false, "off by default");
  assert.equal(editsAfterRecording(prefs({ editAfterRecording: true })), true);
  assert.equal(editsAfterRecording(prefs({ editAfterRecording: true, mode: "audio" })), false);
});

test("settings from before Studio keep what each mode did", () => {
  assert.equal(normalizePrefs({}).studioPreset, "youtube", "a first launch gets the defaults");
  assert.equal(normalizePrefs({}).editAfterRecording, false);
  // Normal paused every helper: nothing ran after recording, Studio starts on YouTube.
  const normal = normalizePrefs({ mode: "screen", experience: "normal", autoZoom: true, drawing: true, cameraBackground: "blur" });
  assert.equal(normal.editAfterRecording, false);
  assert.equal(normal.drawing, false);
  assert.equal(normal.cameraBackground, "off");
  assert.equal(presetOf(normal), "youtube");
  // Artisan kept its helpers and edited after each recording; Wizard steps stay off.
  const artisan = normalizePrefs({ mode: "screen", experience: "artisan", autoZoom: true, cutFillers: true, shortExport: true });
  assert.equal(artisan.editAfterRecording, true);
  assert.equal(artisan.autoZoom, true);
  assert.equal(artisan.cutFillers, false);
  assert.equal(artisan.shortExport, false, "the Shorts copy is gone");
  assert.equal(presetOf(artisan), null, "steps picked one by one");
  // Wizard kept everything.
  const wizard = normalizePrefs({ mode: "screen", experience: "wizard", subtitles: true, autoChapters: true, subtitleTarget: "en" });
  assert.equal(wizard.editAfterRecording, true);
  assert.equal(wizard.autoChapters && wizard.subtitles, true);
  assert.equal(wizard.subtitleTarget, "en");
  // No mode saved: a helper on meant Artisan.
  assert.equal(normalizePrefs({ mode: "screen", autoZoom: true }).editAfterRecording, true);
  assert.equal(normalizePrefs({ mode: "screen", fps: 60 }).editAfterRecording, false);
  assert.equal(normalizePrefs({ mode: "screen", fps: 60 }).autoZoom, true, "Studio starts on YouTube");
  // Saved with Studio: read as is.
  const saved = normalizePrefs({ studioPreset: "raw", ...PRESET_STEPS.raw, studioExport: "original" });
  assert.equal(saved.studioPreset, "raw");
  assert.equal(saved.autoZoom, false);
});

test("presets set the steps and the export", () => {
  for (const k of ["youtube", "short", "raw"] as const) {
    const p = prefs(applyPreset(k));
    assert.equal(p.studioPreset, k);
    assert.equal(presetOf(p), k);
  }
  assert.equal(prefs(applyPreset("short")).studioExport, "vertical");
  assert.equal(prefs(applyPreset("raw")).autoZoom, false);
  assert.equal(presetOf(prefs({ ...applyPreset("youtube"), autoShorts: true })), null);
  assert.equal(needsWords(prefs(applyPreset("raw"))), false);
  assert.equal(needsWords(prefs(applyPreset("short"))), true);
  assert.equal(needsWords(prefs({ ...applyPreset("raw"), autoZoom: true })), false, "zoom needs no words");
});

test("the Studio plan carries the trim, the struck words and the music", () => {
  const words: [number, number, string][][] = [
    [[0, 400, "So"], [400, 900, "um"], [900, 1500, "hello"]],
    [[2000, 2500, "bye"]],
  ];
  const p = prefs({ studioExport: "light", studioMusic: "C:\\m.mp3", studioMusicVolume: 30 });
  const plan = studioPlan(p, [250.4, 2600.6], words, new Set(["0:1", "1:0"]));
  assert.deepEqual(plan, {
    trimStartMs: 250,
    trimEndMs: 2601,
    removed: [[400, 900], [2000, 2500]],
    export: "light",
    music: "C:\\m.mp3",
    musicVolume: 30,
    layouts: [],
    chapters: null,
    inserts: [],
    sound: { gainDb: 0, mono: false, enhance: false, regions: [] },
  });
  assert.deepEqual(studioPlan(p, [-5, 0], null, new Set(["0:1"])).removed, []);
  assert.equal(studioPlan(p, [-5, 0], null, new Set()).trimStartMs, 0);
  assert.equal(keptMs(10_000, [0, 0], []), 10_000);
  assert.equal(keptMs(10_000, [1000, 4000], [[500, 1500], [3000, 3500], [9000, 9500]]), 2000);
  assert.equal(keptMs(10_000, [2000, 0], []), 8000, "no end set keeps up to the end");
  assert.equal(keptMs(1000, [0, 0], [[0, 5000]]), 0);
});

test("Studio lists the videos Rekko recorded, not the ones it made", () => {
  const items = [
    { kind: "video", name: "a" },
    { kind: "video", name: "a youtube", made: true },
    { kind: "audio", name: "b" },
    { kind: "screenshot", name: "c" },
  ];
  assert.deepEqual(studioRecordings(items).map((x) => x.name), ["a"]);
});

test("intro and outro: saved settings from before 0.16 keep both cards", () => {
  const old = normalizePrefs({ intro: true, introName: "Toscani" });
  assert.equal(old.intro, true);
  assert.equal(old.outro, true, "one switch used to make both");
  assert.equal(normalizePrefs({ intro: true, outro: false }).outro, false);
  assert.equal(DEFAULT_PREFS.outro, false);
});

test("intro and outro settings are checked when loaded", () => {
  const p = normalizePrefs({
    introMs: 99_000,
    outroMs: 10,
    cardLook: "neon",
    cardMotion: "spin",
    cardColor: "#ABC",
    cardAccent: "blue",
    musicVolume: 140,
    introTitle: "t".repeat(200),
  });
  assert.equal(p.introMs, 8000);
  assert.equal(p.outroMs, 2000);
  assert.equal(p.cardLook, "minimal");
  assert.equal(p.cardMotion, "rise");
  assert.equal(p.cardColor, "#aabbcc");
  assert.equal(p.cardAccent, DEFAULT_PREFS.cardAccent);
  assert.equal(p.musicVolume, 100);
  assert.equal(p.introTitle.length, 80);
  assert.equal(hexColor("#12aB3f", "#000000"), "#12ab3f");
  assert.equal(hexColor("12ab3f", "#000000"), "#000000");
});

test("the intro and outro go to the editing pass as set", () => {
  const p = plain({ outro: true, outroText: "  See you  ", cardLook: "video", cardMotion: "type", subscribe: true, endScreen: true, cardMusic: "C:\\m.mp3", musicVolume: 30 });
  const fx = recordOptions(p, screen, 1).effects!;
  assert.equal(fx.outro, true);
  assert.equal(fx.outroText, "See you");
  assert.equal(fx.cardLook, "video");
  assert.equal(fx.cardMotion, "type");
  assert.equal(fx.subscribe, true);
  assert.equal(fx.endScreen, true);
  assert.equal(fx.musicVolume, 30);
});

test("subtitle files, apart from the subtitles in the video", () => {
  assert.equal(DEFAULT_PREFS.subtitleFiles, false);
  const p = prefs({ subtitleFiles: true, subtitleFileEnglish: true, subtitles: false, subtitleTarget: "en", cutFillers: true, subtitleWords: "KmerHosting" });
  const fx = recordOptions(p, screen, 1).effects!;
  assert.equal(fx.subtitleFiles, true);
  assert.equal(fx.subtitleFileSpoken, true);
  assert.equal(fx.subtitleFileEnglish, true);
  assert.equal(fx.subtitles, false);
  assert.equal(fx.subtitleTarget, "en");
  assert.equal(fx.cutFillers, true);
  assert.equal(fx.subtitleWords, "KmerHosting");
  assert.equal(normalizePrefs({ autoShorts: "yes" }).autoShorts, false);
  assert.equal(normalizePrefs({ subtitleTarget: "de" }).subtitleTarget, "");
  assert.equal(normalizePrefs({ subtitleWords: "x".repeat(5000) }).subtitleWords.length, 2000);
});

test("time left reads plainly", () => {
  assert.equal(timeLeft(null), "");
  assert.equal(timeLeft(undefined), "");
  assert.equal(timeLeft(-1), "");
  assert.equal(timeLeft(4), "a few seconds left");
  assert.equal(timeLeft(14), "about 10 s left");
  assert.equal(timeLeft(46), "about 50 s left");
  assert.equal(timeLeft(150), "about 3 min left");
  assert.equal(timeLeft(3 * 3600 + 25 * 60), "about 3 h 25 min left");
});

test("the cursor highlight keeps its style and colour", () => {
  assert.equal(DEFAULT_PREFS.cursorStyle, "both");
  assert.equal(DEFAULT_PREFS.cursorColor, "#ffd60a");
  const p = normalizePrefs({ cursorHighlight: true, cursorStyle: "clicks", cursorColor: "#FF0080" });
  assert.equal(p.cursorStyle, "clicks");
  assert.equal(p.cursorColor, "#ff0080");
  const bad = normalizePrefs({ cursorStyle: "spin", cursorColor: "red" });
  assert.equal(bad.cursorStyle, "both");
  assert.equal(bad.cursorColor, "#ffd60a");
  const e = effectsOf(p);
  assert.equal(e.cursorStyle, "clicks");
  assert.equal(e.cursorColor, "#ff0080");
});

test("the video size follows the recorder: smaller presets scale, bigger ones don't", () => {
  assert.deepEqual(videoSize(1600, 900, "original"), { width: 1600, height: 900 });
  assert.deepEqual(videoSize(1600, 900, "720"), { width: 1280, height: 720 });
  assert.deepEqual(videoSize(1600, 900, "1080"), { width: 1600, height: 900 });
  assert.deepEqual(videoSize(1366, 768, "480"), { width: 854, height: 480 });
  assert.deepEqual(videoSize(1367, 769, "original"), { width: 1366, height: 768 });
  assert.deepEqual(videoSize(7680, 4320, "original"), { width: 4096, height: 2304 });
});

test("the screen line shows the video size when it differs", () => {
  assert.equal(screenSizeLine(1600, 900, true, "original"), "1600 × 900 · main");
  assert.equal(screenSizeLine(1600, 900, true, "720"), "1600 × 900 → 1280 × 720 · main");
  assert.equal(screenSizeLine(1600, 900, false, "1080"), "1600 × 900");
  assert.equal(screenSizeLine(1920, 1080, true, "1080"), "1920 × 1080 · main");
  assert.equal(screenSizeLine(1600, 900, true, "2160"), "1600 × 900 · main");
});

test("resolutions bigger than the picture are greyed out, with a hint naming them", () => {
  assert.equal(resolutionTooBig("2160", 900), true);
  assert.equal(resolutionTooBig("1440", 900), true);
  assert.equal(resolutionTooBig("1080", 900), true);
  assert.equal(resolutionTooBig("720", 900), false);
  assert.equal(resolutionTooBig("original", 900), false);
  assert.equal(resolutionTooBig("2160", null), false);
  assert.equal(resolutionHint("720", { width: 1600, height: 900 }, "screen"), "4K, 2K and Full HD are greyed out: bigger than this 1600 × 900 screen.");
  assert.equal(resolutionHint("720", { width: 3840, height: 2160 }, "screen"), "The video height; the width keeps the shape.");
  assert.equal(resolutionHint("720", { width: 2560, height: 1440 }, "window"), "4K is greyed out: bigger than this 2560 × 1440 window.");
});

test("processors of the i5 / Ryzen 5 class are good enough for the camera", () => {
  const ok = [
    "Intel(R) Core(TM) i5-8250U CPU @ 1.60GHz",
    "Intel(R) Core(TM) i7-1165G7 @ 2.80GHz",
    "11th Gen Intel(R) Core(TM) i9-11900K @ 3.50GHz",
    "Intel(R) Core(TM) Ultra 7 155H",
    "Intel(R) Core(TM) 5 120U",
    "AMD Ryzen 5 5600H with Radeon Graphics",
    "AMD Ryzen AI 9 HX 370 w/ Radeon 890M",
    "AMD Ryzen 7 7840HS w/ Radeon 780M Graphics",
  ];
  const weak = [
    "AMD Athlon Silver 3050U with Radeon Graphics",
    "Intel(R) Core(TM) i3-1005G1 CPU @ 1.20GHz",
    "Intel(R) Celeron(R) N4020 CPU @ 1.10GHz",
    "Intel(R) Pentium(R) Silver N5000 CPU @ 1.10GHz",
    "AMD Ryzen 3 3250U with Radeon Graphics",
    "AMD A9-9425 RADEON R5, 5 COMPUTE CORES 2C+3G",
    "Intel(R) Core(TM) 3 100U",
  ];
  for (const n of ok) assert.equal(cpuGoodEnough(n, 8), true, n);
  for (const n of weak) assert.equal(cpuGoodEnough(n, 4), false, n);
  assert.equal(cpuGoodEnough("Some New Chip", 12), true);
  assert.equal(cpuGoodEnough("Some New Chip", 4), false);
});

test("the camera notice names only what the PC lacks", () => {
  assert.deepEqual(cameraWeakPoints({ ram_gb: 15.8, vram_gb: 6, cpu: "AMD Ryzen 5 5600H", threads: 12 }), []);
  assert.deepEqual(cameraWeakPoints({ ram_gb: 11.8, vram_gb: 4, cpu: "Intel(R) Core(TM) i5-8250U", threads: 8 }), []);
  assert.deepEqual(cameraWeakPoints(null), []);
  assert.deepEqual(cameraWeakPoints({ ram_gb: 0, vram_gb: 0, cpu: "", threads: 0 }), []);
  assert.deepEqual(cameraWeakPoints({ ram_gb: 7.8, vram_gb: 0.5, cpu: "AMD Athlon Silver 3050U with Radeon Graphics", threads: 2 }), [
    "8 GB of memory (12 GB advised)",
    "0.5 GB of video memory (4 GB advised)",
    "the processor AMD Athlon Silver 3050U (Intel Core i5 or AMD Ryzen 5 advised)",
  ]);
});

test("smart zoom and cursor highlight from Settings: only those two, after a screen recording", () => {
  assert.equal(recordFinish(prefs({ smartZoom: false })), null, "nothing when both are off");
  assert.equal(normalizePrefs({}).smartZoom, true, "smart zoom on by default");
  assert.equal(normalizePrefs({}).smartZoomLevel, 1.25, "at its lowest");
  assert.equal(normalizePrefs({ recordZoom: false }).smartZoom, true, "0.24.0's switch is left behind");
  assert.equal(recordFinish(prefs())?.zoomLevel, 1.25);
  assert.equal(normalizePrefs({}).recordCursor, false);
  assert.equal(recordFinish(prefs({ mode: "audio" })), null, "never for sound only");
  const fx = recordFinish(prefs({ smartZoomLevel: 1.5, zoomLevel: 3, subtitles: true, removeSilences: true, intro: true, cutRetakes: true, cleanVoice: true }));
  assert.ok(fx);
  assert.equal(fx.autoZoom, true);
  assert.equal(fx.zoomLevel, 1.5);
  assert.equal(fx.cursorHighlight, false);
  for (const [k, v] of Object.entries(fx)) if (typeof v === "boolean" && !["autoZoom", "sharpZoom"].includes(k)) assert.equal(v, false, `${k} stays off`);
  const c = recordFinish(prefs({ smartZoom: false, recordCursor: true, cursorStyle: "both", cursorColor: "#30d158", autoZoom: true }));
  assert.ok(c);
  assert.equal(c.cursorHighlight, true);
  assert.equal(c.autoZoom, false, "the Editor's own zoom step doesn't count");
  assert.equal(c.cursorStyle, "clicks", "no circle following the mouse");
  assert.equal(c.cursorColor, "#30d158");
  const plan = recordFinishPlan();
  assert.equal(plan.export, "original");
  assert.equal(plan.music, "");
  assert.equal(plan.sound.enhance, false);
  const r = resetPrefs(prefs({ smartZoom: false, smartZoomLevel: 3, recordCursor: true }), null);
  assert.equal(r.smartZoom, true);
  assert.equal(r.smartZoomLevel, 1.25);
  assert.equal(r.recordCursor, false);
});

test("0.25: smart zoom rules, dead time and smooth video reach the editing after recording", () => {
  const d = normalizePrefs({});
  assert.equal(d.zoomTyping && d.zoomClicks && d.zoomReadScreen && d.zoomOutput && d.zoomHover && d.zoomSharp, true, "the smart zoom's rules start on");
  assert.equal(d.zoomFullSize || d.cutDeadTime || d.smooth60 || d.smoothCursor || d.screenTuned, false, "the rest starts off");
  assert.equal(d.waitSpeed, 4);
  assert.equal(normalizePrefs({ waitSpeed: 5 }).waitSpeed, 4);
  const fx = recordFinish(prefs({ zoomHover: false, cutDeadTime: true, speedUpWaits: false, waitSpeed: 8, smoothCursor: true, screenTuned: true }));
  assert.ok(fx);
  assert.deepEqual(fx.smartZoom, { typing: true, clicks: true, screen: true, output: true, hover: false });
  assert.deepEqual(fx.deadTime, { pauses: true, waits: false, speed: 8 });
  assert.equal(fx.sharpZoom, true);
  assert.equal(fx.smoothCursor, true);
  assert.equal(fx.screenTuned, true);
  assert.equal(recordFinish(prefs({ smartZoom: false }))?.deadTime, undefined, "nothing at all when everything is off");
  assert.ok(recordFinish(prefs({ smartZoom: false, cutDeadTime: true })), "dead time alone makes the copy");
  assert.ok(recordFinish(prefs({ smartZoom: false, smooth60: true })), "60 fps alone makes the copy");
  assert.equal(recordFinish(prefs({ smartZoom: false, cutDeadTime: true, cutPauses: false, speedUpWaits: false })), null);
  // Full size: recorded at Original, the copy at the chosen height.
  const full = prefs({ zoomFullSize: true, resolution: "1080", smooth60: true, screenTuned: true });
  assert.equal(recordOptions(full, null, null).resolution, "original");
  assert.deepEqual(recordFinishPlan(full).finish, { height: 1080, fps: 60, boost: true });
  assert.equal(recordOptions(prefs({ zoomFullSize: true, smartZoom: false, resolution: "1080" }), null, null).resolution, "1080");
  assert.equal(recordFinishPlan().finish, null);
  // What the recorder is asked for.
  const o = recordOptions(prefs({ smoothCursor: true }), null, null);
  assert.equal(o.watch_screen, true);
  assert.equal(o.smooth_cursor, true);
  // 0.27: Convert on the graphics card is gone; a saved "on" is dropped (the processor converts).
  const old = normalizePrefs({ gpuConvert: true }) as unknown as Record<string, unknown>;
  assert.equal("gpuConvert" in old, false);
  assert.equal("gpu_convert" in recordOptions(prefs({}), null, null), false);
  assert.equal(recordOptions(prefs({ smartZoom: false }), null, null).watch_screen, false, "nothing uses the screen");
  assert.equal(recordOptions(prefs({ mode: "audio", smoothCursor: true }), null, null).smooth_cursor, false);
});

test("the zoom circle: empty at the lowest zoom, full at the highest, dragged clockwise from the top", () => {
  assert.equal(zoomFill(1.25), 0);
  assert.equal(zoomFill(3), 1);
  assert.equal(zoomFill(2.125), 0.5);
  assert.equal(zoomAtAngle(0, 10, 1.25), 2.25, "bottom is half way (rounded to the step)");
  assert.equal(zoomAtAngle(10, 0, 1.25), 1.75, "right is a quarter (rounded to the step)");
  assert.equal(zoomAtAngle(-10, 0, 2), 2.5, "left is three quarters");
  assert.equal(zoomAtAngle(1, -10, 3), 3, "past the top from full stays full");
  assert.equal(zoomAtAngle(-1, -10, 1.25), 1.25, "back past the top from empty stays empty");
});

test("voice clean-up while recording: off by default, only with the microphone", () => {
  const screen = { kind: "monitor" as const, id: "m" };
  assert.deepEqual(recordOptions(prefs({ mic: true }), screen, 1).audio.voice, { noise: "off", level: "off" });
  const on = prefs({ mic: true, noiseRemoval: true, noiseStrength: "strong", steadyVoice: true, steadyStrength: "gentle" });
  assert.deepEqual(recordOptions(on, screen, 1).audio.voice, { noise: "strong", level: "gentle" });
  assert.deepEqual(recordOptions({ ...on, mode: "audio" }, null, 1).audio.voice, { noise: "strong", level: "gentle" });
  assert.deepEqual(voiceOptions({ ...on, mic: false }), { noise: "off", level: "off" });
  // The old clean-up is never sent.
  assert.equal(recordOptions(on, screen, 1).audio.enhance, false);
});

test("voice settings are kept and checked", () => {
  const p = normalizePrefs({ noiseRemoval: true, noiseStrength: "light", steadyVoice: true, steadyStrength: "strong" });
  assert.equal(p.noiseRemoval, true);
  assert.equal(p.noiseStrength, "light");
  assert.equal(p.steadyStrength, "strong");
  const bad = normalizePrefs({ noiseRemoval: "yes", noiseStrength: "max", steadyStrength: 3 });
  assert.equal(bad.noiseRemoval, false);
  assert.equal(bad.noiseStrength, "medium");
  assert.equal(bad.steadyStrength, "normal");
});

test("the microphone test uses the settings, or the suggested ones when both are off", () => {
  assert.deepEqual(micTestVoice(prefs()), { voice: { noise: "medium", level: "normal" }, suggested: true });
  assert.deepEqual(micTestVoice(prefs({ noiseRemoval: true, noiseStrength: "light" })), { voice: { noise: "light", level: "off" }, suggested: false });
  // Works with the microphone switch off too.
  assert.deepEqual(micTestVoice(prefs({ mic: false, steadyVoice: true })).voice, { noise: "off", level: "normal" });
  const t = { before: "", after: "", room_before: -52.4, room_after: -78.1, voice_before: -26, voice_after: -20.2 };
  assert.equal(micTestSummary(t, false), "Room noise -52 dB → -78 dB (26 dB quieter). Voice -26 dB → -20 dB.");
  assert.match(micTestSummary({ ...t, room_after: -53 }, true), /about the same\. .* Turn on the options above/);
});
