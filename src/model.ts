// Settings and the rules that decide which options can be used together.
// Pure functions (no Tauri, no DOM) so they can be unit-tested.

import type { BubbleOptions, CameraCorner, CameraSize, EncoderPref, Quality, RecordOptions, SourceSel } from "./api";
import { DEFAULT_SHORTCUTS, normalizeShortcut } from "./shortcuts.ts";

/** Screen (video with sound) or audio only. */
export type Mode = "screen" | "audio";

export type Prefs = {
  mode: Mode;
  fps: number;
  quality: Quality;
  mic: boolean;
  system: boolean;
  cursor: boolean;
  camera: boolean;
  /** Camera device id; "" = the first camera. */
  cameraId: string;
  cameraCorner: CameraCorner;
  cameraSize: CameraSize;
  hideSelf: boolean;
  videoDir: string;
  audioDir: string;
  screenshotDir: string;
  encoder: EncoderPref;
  /** The GPU encoder failed on this PC; Auto uses the CPU until retried. */
  gpuBad: boolean;
  recordShortcut: string;
  screenshotShortcut: string;
  /** What the screenshot shortcut captures: the last kind picked in the screenshot menu. */
  shotShortcut: ShotKind;
  /** Microphone clean-up: noise reduction and level control. */
  micEnhance: boolean;
};

/** A screenshot of the whole screen (or window), or of an area the user drags out. */
export type ShotKind = "full" | "area";

export const PREFS_KEY = "rekko.prefs.v1";

export const DEFAULT_PREFS: Prefs = {
  mode: "screen",
  fps: 30,
  quality: "high",
  mic: false,
  system: true,
  cursor: true,
  camera: false,
  cameraId: "",
  cameraCorner: "bottom-right",
  cameraSize: "medium",
  hideSelf: true,
  videoDir: "",
  audioDir: "",
  screenshotDir: "",
  encoder: "auto",
  gpuBad: false,
  recordShortcut: DEFAULT_SHORTCUTS.record,
  screenshotShortcut: DEFAULT_SHORTCUTS.screenshot,
  shotShortcut: "full",
  micEnhance: true,
};

const oneOf = <T>(v: unknown, allowed: readonly T[], fallback: T): T => (allowed.includes(v as T) ? (v as T) : fallback);
const bool = (v: unknown, fallback: boolean) => (typeof v === "boolean" ? v : fallback);
const str = (v: unknown, fallback: string) => (typeof v === "string" ? v : fallback);

/**
 * Reads saved settings, filling gaps with defaults and dropping bad values.
 * Settings saved by 0.2 (one `outputDir`) become the video folder.
 */
export function normalizePrefs(raw: unknown): Prefs {
  const o = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const d = DEFAULT_PREFS;
  const shortcut = (v: unknown, fallback: string) => (typeof v === "string" && normalizeShortcut(v)) || fallback;
  const p: Prefs = {
    mode: oneOf(o.mode, ["screen", "audio"] as const, d.mode),
    fps: oneOf(o.fps, [15, 30, 60], d.fps),
    quality: oneOf(o.quality, ["low", "medium", "high"] as const, d.quality),
    mic: bool(o.mic, d.mic),
    system: bool(o.system, d.system),
    cursor: bool(o.cursor, d.cursor),
    camera: bool(o.camera, d.camera),
    cameraId: str(o.cameraId, d.cameraId),
    cameraCorner: oneOf(o.cameraCorner, ["top-left", "top-right", "bottom-left", "bottom-right"] as const, d.cameraCorner),
    cameraSize: oneOf(o.cameraSize, ["small", "medium", "large"] as const, d.cameraSize),
    hideSelf: bool(o.hideSelf, d.hideSelf),
    videoDir: str(o.videoDir, str(o.outputDir, d.videoDir)),
    audioDir: str(o.audioDir, d.audioDir),
    screenshotDir: str(o.screenshotDir, d.screenshotDir),
    encoder: oneOf(o.encoder, ["auto", "gpu", "cpu"] as const, d.encoder),
    gpuBad: bool(o.gpuBad, d.gpuBad),
    recordShortcut: shortcut(o.recordShortcut, d.recordShortcut),
    screenshotShortcut: shortcut(o.screenshotShortcut, d.screenshotShortcut),
    shotShortcut: oneOf(o.shotShortcut, ["full", "area"] as const, d.shotShortcut),
    micEnhance: bool(o.micEnhance, d.micEnhance),
  };
  if (normalizeShortcut(p.recordShortcut) === normalizeShortcut(p.screenshotShortcut)) {
    p.recordShortcut = d.recordShortcut;
    p.screenshotShortcut = d.screenshotShortcut;
  }
  return p;
}

/** What the app knows about this PC and the current state. */
export type Env = {
  /** A recording is starting, running or being saved. */
  busy: boolean;
  /** A screenshot is being taken. */
  shooting: boolean;
  /** Number of cameras, or null while unknown. */
  cameras: number | null;
  /** Windows can capture the screen (Windows 10 1903+). */
  captureSupported: boolean;
  /** A screen or window is picked. */
  hasSource: boolean;
};

/** Whether a control can be used and, if not, a short reason. */
export type Gate = { on: boolean; why?: string };

const yes: Gate = { on: true };
const no = (why: string): Gate => ({ on: false, why });

/**
 * What can be used on the main screen. Settings are never locked by these
 * rules: every option there can be changed at any time (except while
 * recording, when Settings can't be opened).
 */
export type Availability = {
  /** Screen/window/audio-only picker. */
  source: Gate;
  mic: Gate;
  system: Gate;
  /** The camera switch. */
  camera: Gate;
  screenshot: Gate;
  /** The record button (when not recording). */
  record: Gate;
};

const RECORDING = "Can't change this while recording.";

/** The single place that decides which options can be used together. */
export function availability(p: Prefs, env: Env): Availability {
  const audio = p.mode === "audio";

  let camera: Gate = yes;
  if (audio) camera = no("Audio-only recordings have no video.");
  else if (env.busy) camera = no(RECORDING);
  else if (env.cameras === 0) camera = no("No camera found.");

  let screenshot: Gate = yes;
  if (!env.captureSupported) screenshot = no("Screenshots need Windows 10 version 1903 or newer.");
  else if (env.shooting) screenshot = no("Taking a screenshot…");

  let record: Gate = yes;
  if (audio && !p.mic && !p.system) record = no("Turn on the microphone or system sound.");
  else if (!audio && !env.captureSupported) record = no("Screen capture needs Windows 10 version 1903 or newer.");
  else if (!audio && !env.hasSource) record = no("Choose a screen or window to record.");

  return {
    source: env.busy ? no(RECORDING) : yes,
    mic: env.busy ? no(RECORDING) : yes,
    system: env.busy ? no(RECORDING) : yes,
    camera,
    screenshot,
    record,
  };
}

/** What a screenshot captures: the picked screen or window; null = the primary screen (audio-only mode). */
export function screenshotSource(p: Prefs, selected: SourceSel | null): SourceSel | null {
  return p.mode === "audio" ? null : selected;
}

/** True when the camera bubble will actually be recorded. */
export function cameraInUse(p: Prefs, cameras: number | null): boolean {
  return p.mode === "screen" && p.camera && cameras !== 0;
}

/** The on-screen camera bubble to show, or null to hide it: on whenever the camera is, recording or not. */
export function bubbleOptions(p: Prefs, cameras: number | null, source: SourceSel | null): BubbleOptions | null {
  if (!cameraInUse(p, cameras)) return null;
  return { device: p.cameraId || null, corner: p.cameraCorner, size: p.cameraSize, source };
}

/** Where a new file of this kind is saved. */
export function folderFor(p: Prefs, kind: "video" | "audio" | "screenshot"): string {
  return kind === "video" ? p.videoDir : kind === "audio" ? p.audioDir : p.screenshotDir;
}

/** Options sent to the recorder: only what applies to the chosen mode. */
export function recordOptions(p: Prefs, source: SourceSel | null, cameras: number | null): RecordOptions {
  const audio = p.mode === "audio";
  return {
    mode: p.mode,
    source: audio ? null : source,
    fps: p.fps,
    quality: p.quality,
    audio: { mic: p.mic, system: p.system, enhance: p.micEnhance },
    cursor: audio ? false : p.cursor,
    camera: cameraInUse(p, cameras) ? { device: p.cameraId || null, corner: p.cameraCorner, size: p.cameraSize } : null,
    output_dir: folderFor(p, audio ? "audio" : "video"),
    encoder: p.encoder,
    gpu_known_bad: p.gpuBad,
  };
}

/** The save folders, without repeats (for the recordings list). */
export function libraryFolders(p: Prefs): string[] {
  const seen = new Set<string>();
  return [p.videoDir, p.audioDir, p.screenshotDir].filter((d) => {
    const k = d.replace(/[\\/]+$/, "").toLowerCase();
    if (!k || seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}
