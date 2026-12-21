import { test } from "node:test";
import assert from "node:assert/strict";
import { adviceFor, listOf, needsMic } from "./advice.ts";
import { DEFAULT_PREFS, type Prefs } from "./model.ts";

const base = (o: Partial<Prefs> = {}): Prefs => ({ ...DEFAULT_PREFS, ...o });

test("defaults give no advice", () => {
  assert.deepEqual(adviceFor(base(), base()), []);
});

test("the mouse halo without the mouse", () => {
  const a = adviceFor(base({ cursor: false }), base({ cursor: false, cursorHighlight: true }));
  assert.equal(a.length, 1);
  assert.deepEqual(a[0].fix.changes, { cursor: true });
  // Already there: not said again.
  assert.deepEqual(adviceFor(base({ cursor: false, cursorHighlight: true }), base({ cursor: false, cursorHighlight: true, fps: 15 })), []);
});

test("camera background with a heavy recording", () => {
  const a = adviceFor(base({ fps: 60 }), base({ fps: 60, cameraBackground: "blur" }));
  assert.equal(a[0].id, "camera-background-heavy");
  assert.deepEqual(a[0].fix.changes, { fps: 30 });
  assert.match(a[0].title, /60 fps/);
  const b = adviceFor(base({ cameraBackground: "silhouette" }), base({ cameraBackground: "silhouette", resolution: "2160" }));
  assert.deepEqual(b[0].fix.changes, { resolution: "1080" });
  assert.match(b[0].title, /Silhouette with 4K/);
  assert.deepEqual(adviceFor(base(), base({ cameraBackground: "blur" })), []);
});

test("the processor with 4K at 60 fps", () => {
  const a = adviceFor(base({ fps: 60, resolution: "2160" }), base({ fps: 60, resolution: "2160", encoder: "cpu" }));
  assert.deepEqual(a.map((x) => x.id), ["processor-heavy"]);
});

test("features that need the microphone", () => {
  assert.deepEqual(needsMic(base({ cutRetakes: true })), []);
  assert.deepEqual(needsMic(base({ subtitles: true, removeSilences: true })), [], "Studio steps only count when they run after recording");
  const after = needsMic(base({ editAfterRecording: true, subtitles: true, removeSilences: true, cutRetakes: true }));
  assert.ok(after.includes("cutting retakes"));
  assert.ok(after.includes("subtitles") && after.includes("silence removal"));
  assert.equal(listOf(["a"]), "a");
  assert.equal(listOf(["a", "b", "c"]), "a, b and c");
});

test("60 fps edited copy: already 60, 15 fps, big recordings", () => {
  const a = adviceFor(base({ fps: 60 }), base({ fps: 60, smooth60: true }));
  assert.deepEqual(a.map((x) => x.id), ["smooth60-already"]);
  assert.deepEqual(a[0].fix.changes, { smooth60: false });
  // Going to 60 fps later warns too.
  assert.deepEqual(adviceFor(base({ smooth60: true }), base({ smooth60: true, fps: 60 })).map((x) => x.id), ["smooth60-already"]);
  assert.deepEqual(adviceFor(base({ fps: 15 }), base({ fps: 15, smooth60: true })).map((x) => x.id), ["smooth60-low-fps"]);
  assert.ok(adviceFor(base({ resolution: "2160" }), base({ resolution: "2160", smooth60: true })).some((x) => x.id === "smooth60-heavy"));
  assert.deepEqual(adviceFor(base(), base({ smooth60: true })), []);
});

test("smooth cursor: needs the mouse, and the recording itself has none", () => {
  const off = adviceFor(base({ cursor: false }), base({ cursor: false, smoothCursor: true }));
  assert.deepEqual(off.map((x) => x.id), ["smooth-cursor-no-mouse"]);
  const on = adviceFor(base(), base({ smoothCursor: true }));
  assert.deepEqual(on.map((x) => x.id), ["smooth-cursor-recording"]);
  assert.deepEqual(on[0].fix.changes, { smoothCursor: false });
});

test("full-size recording for zooms", () => {
  const a = adviceFor(base(), base({ zoomFullSize: true }));
  assert.deepEqual(a.map((x) => x.id), ["full-size-changes-recording"]);
  assert.match(a[0].body, /1080/);
  assert.deepEqual(adviceFor(base({ resolution: "original" }), base({ resolution: "original", zoomFullSize: true })), [], "already full size");
  const heavy = adviceFor(base({ zoomFullSize: true }), base({ zoomFullSize: true, fps: 60 }));
  assert.ok(heavy.some((x) => x.id === "full-size-heavy" && x.fix.changes.fps === 30), JSON.stringify(heavy));
  assert.deepEqual(adviceFor(base({ zoomFullSize: true }), base({ zoomFullSize: true, smartZoom: false })).map((x) => x.id), ["full-size-no-zoom"]);
});

test("smart zoom rules and dead time that do nothing, or clash", () => {
  const none = base({ zoomTyping: false, zoomClicks: false, zoomOutput: false });
  assert.deepEqual(adviceFor(none, { ...none, zoomHover: false }).map((x) => x.id), ["zoom-nothing-followed"]);
  assert.deepEqual(adviceFor(base({ smartZoomLevel: 3 }), base({ smartZoomLevel: 3, zoomSharp: false })).map((x) => x.id), ["strong-zoom-soft"]);
  const dt = base({ cutDeadTime: true, mic: true, speedUpWaits: false });
  assert.deepEqual(adviceFor(dt, { ...dt, cutPauses: false }).map((x) => x.id), ["dead-time-nothing"]);
  const noMic = adviceFor(base({ mic: false }), base({ mic: false, cutDeadTime: true }));
  assert.deepEqual(noMic.map((x) => x.id), ["dead-time-no-mic"]);
  assert.deepEqual(noMic[0].fix.changes, { mic: true });
});

test("encoder settings that don't fit", () => {
  assert.deepEqual(adviceFor(base({ videoFormat: "wmv" }), base({ videoFormat: "wmv", screenTuned: true })).map((x) => x.id), ["screen-tuned-format"]);
  assert.deepEqual(adviceFor(base(), base({ gpuConvert: true })).map((x) => x.id), ["gpu-convert-scaled"]);
  assert.deepEqual(adviceFor(base({ resolution: "original" }), base({ resolution: "original", gpuConvert: true })), []);
});

test("a steady voice without noise removal", () => {
  const a = adviceFor(base({ mic: true }), base({ mic: true, steadyVoice: true }));
  assert.deepEqual(a.map((x) => x.id), ["steady-voice-raises-noise"]);
  assert.deepEqual(a[0].fix.changes, { noiseRemoval: true });
  // With noise removal on, or the microphone off: nothing to say.
  assert.deepEqual(adviceFor(base({ mic: true, noiseRemoval: true }), base({ mic: true, noiseRemoval: true, steadyVoice: true })), []);
  assert.deepEqual(adviceFor(base({ mic: false }), base({ mic: false, steadyVoice: true })), []);
  // Strong: one warning, not two.
  const strong = adviceFor(base({ mic: true, steadyVoice: true }), base({ mic: true, steadyVoice: true, steadyStrength: "strong" }));
  assert.deepEqual(strong.map((x) => x.id), ["strong-steady-breaths"]);
});

test("the voice cleaned twice", () => {
  const a = adviceFor(base({ mic: true, cleanVoice: true }), base({ mic: true, cleanVoice: true, noiseRemoval: true }));
  assert.deepEqual(a.map((x) => x.id), ["voice-cleaned-twice"]);
  assert.deepEqual(a[0].fix.changes, { cleanVoice: false });
});

test("strong noise removal", () => {
  const a = adviceFor(base({ mic: true, noiseRemoval: true }), base({ mic: true, noiseRemoval: true, noiseStrength: "strong" }));
  assert.deepEqual(a.map((x) => x.id), ["strong-noise-music"]);
  assert.deepEqual(a[0].fix.changes, { noiseStrength: "medium" });
});

test("low quality with Smart zoom", () => {
  const a = adviceFor(base(), base({ videoQuality: "lowest" }));
  assert.deepEqual(a.map((x) => x.id), ["low-quality-zoom"]);
  assert.deepEqual(a[0].fix.changes, { videoQuality: "good" });
  assert.equal(a[0].keep, "Keep Lowest");
  // Low is fine with a gentle zoom, not with a strong one.
  assert.deepEqual(adviceFor(base(), base({ videoQuality: "low" })), []);
  assert.deepEqual(adviceFor(base({ smartZoomLevel: 2.5 }), base({ smartZoomLevel: 2.5, videoQuality: "low" })).map((x) => x.id), ["low-quality-zoom"]);
  // No zoom, or an exact bitrate: nothing to say.
  assert.deepEqual(adviceFor(base({ smartZoom: false }), base({ smartZoom: false, videoQuality: "lowest" })), []);
  assert.deepEqual(adviceFor(base({ videoKbps: 9000 }), base({ videoKbps: 9000, videoQuality: "lowest" })), []);
});

test("low quality at 4K or 2K", () => {
  const a = adviceFor(base({ smartZoom: false, resolution: "2160" }), base({ smartZoom: false, resolution: "2160", videoQuality: "low" }));
  assert.deepEqual(a.map((x) => x.id), ["low-quality-big"]);
  assert.deepEqual(a[0].fix.changes, { resolution: "1080" });
  assert.match(a[0].title, /^4K at Low/);
  assert.deepEqual(adviceFor(base({ smartZoom: false }), base({ smartZoom: false, videoQuality: "low" })), []);
});
