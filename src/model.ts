// Settings and the rules that decide which options can be used together.
// Pure functions (no Tauri, no DOM) so they can be unit-tested.

import type {
  AreaSel,
  AudioFormat,
  BubbleOptions,
  CameraCorner,
  CameraOptions,
  CameraPosition,
  CameraSize,
  EncoderPref,
  FormatStatus,
  RecordOptions,
  Resolution,
  SourceSel,
  Sources,
  VideoFormat,
} from "./api";
import { DEFAULT_SHORTCUTS, normalizeShortcut } from "./shortcuts.ts";

/** Screen (video with sound) or audio only. */
export type Mode = "screen" | "audio";

export type Prefs = {
  mode: Mode;
  fps: number;
  /** Video resolution; "original" records at the source's size. */
  resolution: Resolution;
  mic: boolean;
  system: boolean;
  cursor: boolean;
  camera: boolean;
  /** Camera device id; "" = the first camera. */
  cameraId: string;
  cameraCorner: CameraCorner;
  cameraSize: CameraSize;
  /** Where the user dragged the camera bubble; null keeps it in its corner. */
  cameraPosition: CameraPosition | null;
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
  /** File format of video recordings. */
  videoFormat: VideoFormat;
  /** File format of audio-only recordings. */
  audioFormat: AudioFormat;
  /**
   * Seconds to count down before a recording starts; 0 starts at once.
   * Saved as `recordCountdown`: 0.9.0's `countdown` was off by default, so
   * only a countdown someone picked there carries over.
   */
  recordCountdown: Countdown;
  /** Delete recordings and screenshots without asking first. */
  deleteWithoutAsking: boolean;
  /** Download and install new versions on their own (when not recording). Off: only say a new version is out. */
  autoUpdate: boolean;
};

/** Countdown choices before recording, in seconds; 0 is off. */
export const COUNTDOWNS = [0, 3, 5, 10] as const;
export type Countdown = (typeof COUNTDOWNS)[number];

/** A screenshot of the whole screen (or window), or of an area the user drags out. */
export type ShotKind = "full" | "area";

export const PREFS_KEY = "rekko.prefs.v1";

export const DEFAULT_PREFS: Prefs = {
  mode: "screen",
  fps: 30,
  resolution: "original",
  mic: false,
  system: false,
  cursor: true,
  camera: false,
  cameraId: "",
  cameraCorner: "bottom-right",
  cameraSize: "medium",
  cameraPosition: null,
  hideSelf: true,
  videoDir: "",
  audioDir: "",
  screenshotDir: "",
  encoder: "auto",
  gpuBad: false,
  recordShortcut: DEFAULT_SHORTCUTS.record,
  screenshotShortcut: DEFAULT_SHORTCUTS.screenshot,
  shotShortcut: "full",
  micEnhance: false,
  videoFormat: "mp4",
  audioFormat: "m4a",
  recordCountdown: 3,
  deleteWithoutAsking: false,
  autoUpdate: false,
};

type FormatInfo<T> = { id: T; label: string; note: string };

/** Video formats, the default (plays everywhere) first. */
export const VIDEO_FORMATS: readonly FormatInfo<VideoFormat>[] = [
  { id: "mp4", label: "MP4 (H.264)", note: "Plays everywhere. Stays playable if the app stops while recording." },
  { id: "mp4-hevc", label: "MP4 (HEVC)", note: "About half the size at the same quality; some older players can't open it." },
  { id: "wmv", label: "WMV", note: "Windows Media Video, for older Windows programs. Larger files." },
];

/** Audio-only formats, the default first. */
export const AUDIO_FORMATS: readonly FormatInfo<AudioFormat>[] = [
  { id: "m4a", label: "M4A (AAC)", note: "Small and clear, plays everywhere." },
  { id: "mp3", label: "MP3", note: "192 kbps, works on every device." },
  { id: "wav", label: "WAV", note: "Uncompressed: best for editing, about 11 MB per minute." },
  { id: "flac", label: "FLAC", note: "Lossless and about half the size of WAV." },
  { id: "wma", label: "WMA", note: "Windows Media Audio." },
];

/** Why a format can't be used on this PC, or null if it can (or isn't checked yet). */
export function formatProblem(id: VideoFormat | AudioFormat, formats: FormatStatus[] | null | undefined): string | null {
  const f = formats?.find((x) => x.id === id);
  return f && !f.ok ? f.reason || "Not available on this PC." : null;
}

/** The format a recording uses: the chosen one, or the default when this PC can't write it. */
export function usableFormat<T extends VideoFormat | AudioFormat>(chosen: T, fallback: T, formats: FormatStatus[] | null | undefined): T {
  return formatProblem(chosen, formats) ? fallback : chosen;
}

/** The resolution presets, largest first. */
export const RESOLUTIONS: readonly Resolution[] = ["original", "2160", "1440", "1080", "720", "480", "360", "240", "144"];

/** How a resolution is named in Settings. */
export function resolutionLabel(r: Resolution): string {
  return r === "original" ? "Original" : `${r}p`;
}

const oneOf = <T>(v: unknown, allowed: readonly T[], fallback: T): T => (allowed.includes(v as T) ? (v as T) : fallback);
const bool = (v: unknown, fallback: boolean) => (typeof v === "boolean" ? v : fallback);
const str = (v: unknown, fallback: string) => (typeof v === "string" ? v : fallback);

/** A dragged camera position with both shares in 0..1, or null when it isn't one. */
export function cameraPosition(v: unknown): CameraPosition | null {
  if (!v || typeof v !== "object") return null;
  const { x, y } = v as Record<string, unknown>;
  if (typeof x !== "number" || typeof y !== "number" || !Number.isFinite(x) || !Number.isFinite(y)) return null;
  const share = (n: number) => Math.min(1, Math.max(0, n));
  return { x: share(x), y: share(y) };
}

/**
 * Settings for a fresh start of the app: the saved ones, with the microphone,
 * system sound and camera off. Nothing listens or films until it is turned on.
 */
export function launchPrefs(raw: unknown): Prefs {
  return { ...normalizePrefs(raw), mic: false, system: false, camera: false };
}

/**
 * Reads saved settings, filling gaps with defaults and dropping bad values.
 * Settings saved by 0.2 (one `outputDir`) become the video folder; the old
 * `quality` setting (before resolution presets) becomes the original resolution.
 */
export function normalizePrefs(raw: unknown): Prefs {
  const o = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  const d = DEFAULT_PREFS;
  const shortcut = (v: unknown, fallback: string) => (typeof v === "string" && normalizeShortcut(v)) || fallback;
  const p: Prefs = {
    mode: oneOf(o.mode, ["screen", "audio"] as const, d.mode),
    fps: oneOf(o.fps, [15, 30, 60], d.fps),
    resolution: oneOf(o.resolution, RESOLUTIONS, d.resolution),
    mic: bool(o.mic, d.mic),
    system: bool(o.system, d.system),
    cursor: bool(o.cursor, d.cursor),
    camera: bool(o.camera, d.camera),
    cameraId: str(o.cameraId, d.cameraId),
    cameraCorner: oneOf(o.cameraCorner, ["top-left", "top-right", "bottom-left", "bottom-right"] as const, d.cameraCorner),
    cameraSize: oneOf(o.cameraSize, ["small", "medium", "large"] as const, d.cameraSize),
    cameraPosition: cameraPosition(o.cameraPosition),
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
    videoFormat: oneOf(o.videoFormat, VIDEO_FORMATS.map((f) => f.id), d.videoFormat),
    audioFormat: oneOf(o.audioFormat, AUDIO_FORMATS.map((f) => f.id), d.audioFormat),
    recordCountdown: oneOf(o.recordCountdown, COUNTDOWNS, o.countdown ? oneOf(o.countdown, COUNTDOWNS, d.recordCountdown) : d.recordCountdown),
    deleteWithoutAsking: bool(o.deleteWithoutAsking, d.deleteWithoutAsking),
    autoUpdate: bool(o.autoUpdate, d.autoUpdate),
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
  /** A screen, window or area is picked. */
  hasSource: boolean;
  /** The microphone is on and still starting up. */
  micStarting?: boolean;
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
  else if (!audio && !env.hasSource) record = no("Choose a screen, window or area to record.");
  else if (p.mic && env.micStarting) record = no("The microphone is starting…");

  return {
    source: env.busy ? no(RECORDING) : yes,
    mic: env.busy ? no(RECORDING) : yes,
    system: env.busy ? no(RECORDING) : yes,
    camera,
    screenshot,
    record,
  };
}

/**
 * What a full screenshot captures: the picked screen or window, the whole
 * screen of a picked area; null = the primary screen (audio-only mode).
 */
export function screenshotSource(p: Prefs, selected: SourceSel | null): SourceSel | null {
  if (p.mode === "audio") return null;
  return selected?.kind === "area" ? { kind: "monitor", id: selected.monitor } : selected;
}

/** Whether a picked source still exists (an area needs its screen). */
export function sourceExists(s: SourceSel, sources: Sources): boolean {
  if (s.kind === "window") return sources.windows.some((w) => w.id === s.id);
  const id = s.kind === "area" ? s.monitor : s.id;
  return sources.monitors.some((m) => m.id === id);
}

/** How a picked area is shown in the source picker, e.g. "Area 1280 × 720 on Screen 1". */
export function areaLabel(a: AreaSel, sources: Sources): string {
  const screen = sources.monitors.find((m) => m.id === a.monitor)?.name;
  return `Area ${a.width} × ${a.height}${screen ? ` on ${screen}` : ""}`;
}

/** True when the camera bubble will actually be recorded. */
export function cameraInUse(p: Prefs, cameras: number | null): boolean {
  return p.mode === "screen" && p.camera && cameras !== 0;
}

/** The on-screen camera bubble to show, or null to hide it: on whenever the camera is, recording or not. */
export function bubbleOptions(p: Prefs, cameras: number | null, source: SourceSel | null): BubbleOptions | null {
  if (!cameraInUse(p, cameras)) return null;
  return { ...cameraOptions(p), source };
}

/** The camera bubble's settings, as the recorder and the on-screen bubble take them. */
function cameraOptions(p: Prefs): CameraOptions {
  return { device: p.cameraId || null, corner: p.cameraCorner, size: p.cameraSize, position: p.cameraPosition };
}

/** Where a new file of this kind is saved. */
export function folderFor(p: Prefs, kind: "video" | "audio" | "screenshot"): string {
  return kind === "video" ? p.videoDir : kind === "audio" ? p.audioDir : p.screenshotDir;
}

/** Options sent to the recorder: only what applies to the chosen mode. */
export function recordOptions(p: Prefs, source: SourceSel | null, cameras: number | null, formats?: FormatStatus[] | null): RecordOptions {
  const audio = p.mode === "audio";
  return {
    mode: p.mode,
    source: audio ? null : source,
    fps: p.fps,
    resolution: p.resolution,
    audio: { mic: p.mic, system: p.system, enhance: p.micEnhance },
    cursor: audio ? false : p.cursor,
    camera: cameraInUse(p, cameras) ? cameraOptions(p) : null,
    output_dir: folderFor(p, audio ? "audio" : "video"),
    encoder: p.encoder,
    gpu_known_bad: p.gpuBad,
    video_format: usableFormat(p.videoFormat, DEFAULT_PREFS.videoFormat, formats),
    audio_format: usableFormat(p.audioFormat, DEFAULT_PREFS.audioFormat, formats),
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

/**
 * Settings after "Reset all settings": every setting back to its default,
 * except the save folders (set again to Rekko's default folders by the
 * caller) and what Rekko learned about this PC (a GPU encoder that failed).
 */
export function resetPrefs(p: Prefs, dirs: { video: string; audio: string; screenshot: string } | null): Prefs {
  return {
    ...DEFAULT_PREFS,
    videoDir: dirs?.video ?? p.videoDir,
    audioDir: dirs?.audio ?? p.audioDir,
    screenshotDir: dirs?.screenshot ?? p.screenshotDir,
    gpuBad: p.gpuBad,
  };
}

/** True when `latest` (a release tag like "v0.7.0") is newer than `current` (like "0.6.0"). */
export function isNewer(latest: string, current: string): boolean {
  if (!latest.trim() || !current.trim()) return false;
  const parts = (v: string) => v.trim().replace(/^v/i, "").split(/[.-]/).slice(0, 3).map((n) => parseInt(n, 10) || 0);
  const a = parts(latest);
  const b = parts(current);
  for (let i = 0; i < 3; i++) {
    if ((a[i] ?? 0) !== (b[i] ?? 0)) return (a[i] ?? 0) > (b[i] ?? 0);
  }
  return false;
}
