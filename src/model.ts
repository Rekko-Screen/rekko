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
  CursorStyle,
  Effects,
  EncoderPref,
  FormatStatus,
  RecordOptions,
  Resolution,
  ShortcutAction,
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
  /**
   * Colours of the app: dark, light, or the same as Windows (default).
   * Saved as `appTheme`: 0.11.0 saved `theme` as dark by default.
   */
  appTheme: Theme;
  /** Sound bitrate in kbps. */
  audioKbps: AudioKbps;
  /** Video quality level; `videoKbps` overrides it when not 0. */
  videoQuality: VideoQuality;
  /** Exact video bitrate in kbps (advanced); 0 lets `videoQuality` decide. */
  videoKbps: number;

  // While recording (each off by default, each with its own switch).
  /** A soft halo around the mouse and a ripple on every click. */
  cursorHighlight: boolean;
  /** Halo and ripples, ripples only, or the halo only. */
  cursorStyle: CursorStyle;
  /** Colour of the halo and the left-click ripples. */
  cursorColor: string;
  /** Keyboard shortcuts pressed (Ctrl+S…) shown at the bottom of the video. */
  keystrokes: boolean;
  /** Draw on the screen (pen, arrows, circles) with `drawShortcut`. */
  drawing: boolean;
  drawShortcut: string;
  /** Switch the layout (screen, camera, side by side) with `layoutShortcut`. */
  layouts: boolean;
  layoutShortcut: string;
  /** Mark a chapter with `chapterShortcut`; a list for YouTube comes with the video. */
  chapters: boolean;
  chapterShortcut: string;
  /** Cut the last sentence out with `redoShortcut`, to say it again. */
  redo: boolean;
  redoShortcut: string;
  /** A notes window you see but the recording doesn't, opened with `notesShortcut`. */
  notes: boolean;
  notesShortcut: string;
  /** What happens behind you in the camera: nothing, blur, or removed (silhouette). */
  cameraBackground: CameraBackground;

  // After recording (each off by default).
  /** Zoom in where you click and type. */
  autoZoom: boolean;
  zoomLevel: ZoomLevel;
  /** Cut the silent pauses out of the video. */
  removeSilences: boolean;
  /** Subtitles from your voice, written into the video. */
  subtitles: boolean;
  /** Language spoken in the recordings ("auto" lets the speech model find it). */
  subtitleLanguage: SubtitleLanguage;
  /** Names and terms to spell right, one per line or "heard = written". */
  subtitleWords: string;
  /** Language of the subtitles: "" for the one spoken, "en" translated into English (Wizard). */
  subtitleTarget: SubtitleTarget;
  /** Cut the "um"s and words said twice in a row (Wizard). */
  cutFillers: boolean;
  /** A YouTube chapter list found from what was said (Wizard). */
  autoChapters: boolean;
  /** The 2 or 3 best moments as vertical Shorts, from what was said (Wizard). */
  autoShorts: boolean;
  /** A YouTube title, description and tags from what was said (Wizard). */
  youtubeText: boolean;
  /** Subtitle files (.srt) saved next to the video, with or without subtitles in it (Wizard). */
  subtitleFiles: boolean;
  /** A file in the language spoken. */
  subtitleFileSpoken: boolean;
  /** A file in English. */
  subtitleFileEnglish: boolean;
  /** A card before the video: title, name and logo. */
  intro: boolean;
  /** The video's title on the intro; "" for the name alone. */
  introTitle: string;
  /** Name or channel, on both cards. */
  introName: string;
  /** Path of the logo picture (PNG or JPG); "" for none. */
  introLogo: string;
  /** Intro length in ms. */
  introMs: number;
  /** A card after the last word. */
  outro: boolean;
  /** What the outro says; "" for "Thanks for watching". */
  outroText: string;
  /** Outro length in ms (the end screen makes it 20 s). */
  outroMs: number;
  /** A 20 s outro with the text on the left, for YouTube's end screen. */
  endScreen: boolean;
  /** A Subscribe button on the outro. */
  subscribe: boolean;
  cardLook: CardLook;
  cardMotion: CardMotion;
  /** Background and accent colours, "#rrggbb". */
  cardColor: string;
  cardAccent: string;
  logoSize: LogoSize;
  logoPlace: LogoPlace;
  /** Music under both cards; "" for none. */
  cardMusic: string;
  /** Music volume, 0 to 100. */
  musicVolume: number;
  /** Also save a vertical 9:16 copy for Shorts, Reels and TikTok, following the mouse. */
  shortExport: boolean;
  /** Which settings show and apply: the essentials, or every helper too. */
  experience: Experience;
};

/**
 * Normal shows the essentials. Artisan adds the helpers that make recording
 * and editing easier (effects, editing after recording, camera background).
 * Wizard adds what makes the video ready for YouTube on its own (translated
 * subtitles, "um"s cut, chapters).
 */
export type Experience = "normal" | "artisan" | "wizard";
export const EXPERIENCES = ["normal", "artisan", "wizard"] as const;
/** "" keeps the language spoken; "en" translates into English. */
export type SubtitleTarget = "" | "en";
/** Longest "Custom words" text kept. */
export const SUBTITLE_WORDS_MAX = 2000;

export type Theme = "dark" | "light" | "system";
export type CameraBackground = "off" | "blur" | "silhouette";
export const AUDIO_KBPS = [128, 192, 256, 320] as const;
export type AudioKbps = (typeof AUDIO_KBPS)[number];
export type VideoQuality = "good" | "high" | "max";
/** Video quality levels, smallest files first. */
export const VIDEO_QUALITIES: readonly { id: VideoQuality; label: string }[] = [
  { id: "good", label: "Good" },
  { id: "high", label: "High" },
  { id: "max", label: "Maximum" },
];
/** The highest kbps M4A and MP4 sound (AAC) can use on Windows. */
export const AAC_MAX_KBPS = 192;

/** Languages the subtitles can be in (same list as the backend's). */
export const SUBTITLE_LANGUAGES = [
  ["auto", "Detect it"],
  ["en", "English"],
  ["fr", "French"],
  ["es", "Spanish"],
  ["de", "German"],
  ["pt", "Portuguese"],
  ["it", "Italian"],
  ["nl", "Dutch"],
  ["ar", "Arabic"],
  ["zh", "Chinese"],
  ["ja", "Japanese"],
  ["ko", "Korean"],
  ["ru", "Russian"],
  ["hi", "Hindi"],
  ["tr", "Turkish"],
] as const;
export type SubtitleLanguage = (typeof SUBTITLE_LANGUAGES)[number][0];

/** How close the automatic zoom goes. */
/** Auto zoom strength: 1.25× to 3× in steps of 0.25. */
export const ZOOM_MIN = 1.25;
export const ZOOM_MAX = 3;
export const ZOOM_STEP = 0.25;
/** Named points on the zoom slider. */
export const ZOOM_MARKS: readonly { value: number; label: string }[] = [
  { value: 1.5, label: "Light" },
  { value: 2, label: "Medium" },
  { value: 2.5, label: "Strong" },
  { value: 3, label: "Max" },
];
export type ZoomLevel = number;

/** A zoom level on the slider's steps, or `fallback` when it isn't a number. */
export function zoomLevel(v: unknown, fallback: number): number {
  if (typeof v !== "number" || !Number.isFinite(v)) return fallback;
  const c = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, v));
  return Math.round(c / ZOOM_STEP) * ZOOM_STEP;
}

/** The name of the slider mark at or just below `v`. */
export function zoomName(v: number): string {
  let name = "Subtle";
  for (const m of ZOOM_MARKS) if (v >= m.value - 1e-6) name = m.label;
  return name;
}

/** The shortcut settings, each with what it does (Settings → Shortcuts). */
export const SHORTCUT_KEYS = [
  "recordShortcut",
  "screenshotShortcut",
  "drawShortcut",
  "layoutShortcut",
  "chapterShortcut",
  "redoShortcut",
  "notesShortcut",
] as const;
export type ShortcutKey = (typeof SHORTCUT_KEYS)[number];

/** True when any change made after recording is on (the video is processed when it stops). */
export function editsAfterRecording(prefs: Prefs): boolean {
  const p = inUse(prefs);
  return (
    p.mode === "screen" &&
    (p.autoZoom || p.removeSilences || p.subtitles || p.intro || p.outro || p.shortExport || p.keystrokes || p.redo || p.chapters || p.cutFillers || p.autoChapters || p.autoShorts || p.youtubeText || (p.subtitleFiles && (p.subtitleFileSpoken || p.subtitleFileEnglish)))
  );
}

/** How the intro and outro look. */
export const CARD_LOOKS = ["minimal", "bold", "gradient", "video"] as const;
export type CardLook = (typeof CARD_LOOKS)[number];
/** How their text comes in. */
export const CARD_MOTIONS = ["rise", "fade", "zoom", "slide", "type"] as const;
export type CardMotion = (typeof CARD_MOTIONS)[number];
export const LOGO_SIZES = ["small", "medium", "large"] as const;
export type LogoSize = (typeof LOGO_SIZES)[number];
export const LOGO_PLACES = ["above", "left"] as const;
export type LogoPlace = (typeof LOGO_PLACES)[number];
/** Card lengths the sliders offer, in ms. */
export const INTRO_MS = { min: 1500, max: 8000, def: 3000 } as const;
export const OUTRO_MS = { min: 2000, max: 10000, def: 4000 } as const;
export const END_SCREEN_MS = 20000;

/** Countdown choices before recording, in seconds; 0 is off. */
export const COUNTDOWNS = [0, 3, 5, 10] as const;
export type Countdown = (typeof COUNTDOWNS)[number];

/** A screenshot of the whole screen (or window), or of an area the user drags out. */
export type ShotKind = "full" | "area";

export const PREFS_KEY = "rekko.prefs.v1";

/** The usual colour of the cursor halo. */
export const CURSOR_YELLOW = "#ffd60a";

/** What the cursor highlight shows. */
export const CURSOR_STYLES: { id: CursorStyle; label: string; title: string }[] = [
  { id: "both", label: "Circle and clicks", title: "A circle follows the mouse, and each click makes a ripple" },
  { id: "clicks", label: "Clicks only", title: "Only a ripple on each click, nothing while the mouse rests" },
  { id: "circle", label: "Circle only", title: "A circle follows the mouse, with no ripples" },
];

/** Ready-made colours for the cursor highlight. */
export const CURSOR_COLORS = ["#ffd60a", "#ff453a", "#30d158", "#0a84ff", "#bf5af2", "#ffffff"];

export const DEFAULT_PREFS: Prefs = {
  mode: "screen",
  fps: 30,
  resolution: "1080",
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
  appTheme: "system",
  audioKbps: 192,
  videoQuality: "high",
  videoKbps: 0,
  cursorHighlight: false,
  cursorStyle: "both",
  cursorColor: CURSOR_YELLOW,
  keystrokes: false,
  drawing: false,
  drawShortcut: DEFAULT_SHORTCUTS.draw,
  layouts: false,
  layoutShortcut: DEFAULT_SHORTCUTS.layout,
  chapters: false,
  chapterShortcut: DEFAULT_SHORTCUTS.chapter,
  redo: false,
  redoShortcut: DEFAULT_SHORTCUTS.redo,
  notes: false,
  notesShortcut: DEFAULT_SHORTCUTS.notes,
  cameraBackground: "off",
  autoZoom: false,
  zoomLevel: 2,
  removeSilences: false,
  subtitles: false,
  subtitleLanguage: "auto",
  subtitleWords: "",
  subtitleTarget: "",
  cutFillers: false,
  autoChapters: false,
  autoShorts: false,
  youtubeText: false,
  subtitleFiles: false,
  subtitleFileSpoken: true,
  subtitleFileEnglish: false,
  intro: false,
  introTitle: "",
  introName: "",
  introLogo: "",
  introMs: INTRO_MS.def,
  outro: false,
  outroText: "",
  outroMs: OUTRO_MS.def,
  endScreen: false,
  subscribe: false,
  cardLook: "minimal",
  cardMotion: "rise",
  cardColor: "#121214",
  cardAccent: "#3b82f6",
  logoSize: "medium",
  logoPlace: "above",
  cardMusic: "",
  musicVolume: 40,
  shortExport: false,
  experience: "normal",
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
  { id: "mp3", label: "MP3", note: "Works on every device." },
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
  const names: Partial<Record<Resolution, string>> = { "2160": "4K", "1440": "2K", "1080": "Full HD", "720": "HD" };
  if (r === "original") return "Original";
  return names[r] ? `${names[r]} (${r}p)` : `${r}p`;
}

/** Largest side a recording can have (the video encoder's limit). */
const MAX_VIDEO_SIDE = 4096;

/**
 * The size of the video recorded from a `w × h` picture at resolution `r`,
 * as the recorder works it out: the preset sets the height, the width follows
 * the shape, never bigger than the picture, both sides even.
 */
export function videoSize(w: number, h: number, r: Resolution): { width: number; height: number } {
  const even = (v: number) => Math.max(2, Math.floor(v / 2) * 2);
  const fullW = even(w);
  const fullH = even(h);
  const t = r === "original" ? null : Math.floor(Number(r) / 2) * 2;
  const preset = t !== null && t >= 2 && t < fullH ? t : null;
  const fit = Math.min(MAX_VIDEO_SIDE / fullW, MAX_VIDEO_SIDE / fullH);
  const scale = Math.min(preset === null ? 1 : preset / fullH, fit);
  if (scale >= 1) return { width: fullW, height: fullH };
  const side = (v: number) => Math.max(2, Math.round((v * scale) / 2) * 2);
  const height = preset !== null && fit * fullH >= preset ? preset : side(fullH);
  return { width: Math.min(side(fullW), fullW), height: Math.min(height, fullH) };
}

/**
 * The screen line under the source: its size, and the video's size when the
 * chosen resolution changes it ("1600 × 900 → 1280 × 720"). A resolution
 * bigger than the screen is not used, and the line says so.
 */
export function screenSizeLine(w: number, h: number, primary: boolean, r: Resolution): string {
  const main = primary ? " · main" : "";
  const out = videoSize(w, h, r);
  const same = out.width === Math.max(2, Math.floor(w / 2) * 2) && out.height === Math.max(2, Math.floor(h / 2) * 2);
  if (!same) return `${w} × ${h} → ${out.width} × ${out.height}${main}`;
  if (r !== "original" && Number(r) > h) return `${w} × ${h}${main} · not enlarged to ${resolutionLabel(r).replace(/ \(.*\)$/, "")}`;
  return `${w} × ${h}${main}`;
}

const oneOf = <T>(v: unknown, allowed: readonly T[], fallback: T): T => (allowed.includes(v as T) ? (v as T) : fallback);
const bool = (v: unknown, fallback: boolean) => (typeof v === "boolean" ? v : fallback);
const str = (v: unknown, fallback: string) => (typeof v === "string" ? v : fallback);
/** A whole number in [min, max], or the fallback. */
const between = (v: unknown, min: number, max: number, fallback: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(max, Math.max(min, Math.round(v))) : fallback;
/** A colour as "#rrggbb" (lower case), or the fallback. */
export function hexColor(v: unknown, fallback: string): string {
  if (typeof v !== "string") return fallback;
  const t = v.trim().toLowerCase();
  if (/^#[0-9a-f]{6}$/.test(t)) return t;
  const m = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(t);
  return m ? `#${m[1]}${m[1]}${m[2]}${m[2]}${m[3]}${m[3]}` : fallback;
}

/** An exact video bitrate in kbps between 500 and 80,000, or 0 (automatic). */
export function videoKbps(v: unknown): number {
  const n = typeof v === "number" ? v : typeof v === "string" ? Number(v.trim()) : NaN;
  if (!Number.isFinite(n) || n <= 0) return 0;
  return Math.round(Math.min(80000, Math.max(500, n)));
}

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
    // Settings saved before the presets keep recording at the screen's size.
    resolution: oneOf(o.resolution, RESOLUTIONS, "quality" in o ? "original" : d.resolution),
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
    appTheme: oneOf(o.appTheme, ["dark", "light", "system"] as const, d.appTheme),
    audioKbps: oneOf(o.audioKbps, AUDIO_KBPS, d.audioKbps),
    videoQuality: oneOf(o.videoQuality, VIDEO_QUALITIES.map((q) => q.id), d.videoQuality),
    videoKbps: videoKbps(o.videoKbps),
    cursorHighlight: bool(o.cursorHighlight, d.cursorHighlight),
    cursorStyle: oneOf(o.cursorStyle, CURSOR_STYLES.map((c) => c.id), d.cursorStyle),
    cursorColor: hexColor(o.cursorColor, d.cursorColor),
    keystrokes: bool(o.keystrokes, d.keystrokes),
    drawing: bool(o.drawing, d.drawing),
    drawShortcut: shortcut(o.drawShortcut, d.drawShortcut),
    layouts: bool(o.layouts, d.layouts),
    layoutShortcut: shortcut(o.layoutShortcut, d.layoutShortcut),
    chapters: bool(o.chapters, d.chapters),
    chapterShortcut: shortcut(o.chapterShortcut, d.chapterShortcut),
    redo: bool(o.redo, d.redo),
    redoShortcut: shortcut(o.redoShortcut, d.redoShortcut),
    notes: bool(o.notes, d.notes),
    notesShortcut: shortcut(o.notesShortcut, d.notesShortcut),
    cameraBackground: oneOf(o.cameraBackground, ["off", "blur", "silhouette"] as const, o.cameraBlur === true ? "blur" : d.cameraBackground),
    autoZoom: bool(o.autoZoom, d.autoZoom),
    zoomLevel: zoomLevel(o.zoomLevel, d.zoomLevel),
    removeSilences: bool(o.removeSilences, d.removeSilences),
    subtitles: bool(o.subtitles, d.subtitles),
    subtitleLanguage: oneOf(o.subtitleLanguage, SUBTITLE_LANGUAGES.map(([c]) => c), d.subtitleLanguage),
    subtitleWords: str(o.subtitleWords, d.subtitleWords).slice(0, SUBTITLE_WORDS_MAX),
    subtitleTarget: oneOf(o.subtitleTarget, ["", "en"] as const, d.subtitleTarget),
    cutFillers: bool(o.cutFillers, d.cutFillers),
    autoChapters: bool(o.autoChapters, d.autoChapters),
    autoShorts: bool(o.autoShorts, d.autoShorts),
    youtubeText: bool(o.youtubeText, d.youtubeText),
    subtitleFiles: bool(o.subtitleFiles, d.subtitleFiles),
    subtitleFileSpoken: bool(o.subtitleFileSpoken, d.subtitleFileSpoken),
    subtitleFileEnglish: bool(o.subtitleFileEnglish, d.subtitleFileEnglish),
    intro: bool(o.intro, d.intro),
    introTitle: str(o.introTitle, d.introTitle).slice(0, 80),
    introName: str(o.introName, d.introName).slice(0, 60),
    introLogo: str(o.introLogo, d.introLogo),
    introMs: between(o.introMs, INTRO_MS.min, INTRO_MS.max, d.introMs),
    // Before 0.16 one switch made both cards.
    outro: bool(o.outro, bool(o.intro, d.intro)),
    outroText: str(o.outroText, d.outroText).slice(0, 60),
    outroMs: between(o.outroMs, OUTRO_MS.min, OUTRO_MS.max, d.outroMs),
    endScreen: bool(o.endScreen, d.endScreen),
    subscribe: bool(o.subscribe, d.subscribe),
    cardLook: oneOf(o.cardLook, CARD_LOOKS, d.cardLook),
    cardMotion: oneOf(o.cardMotion, CARD_MOTIONS, d.cardMotion),
    cardColor: hexColor(o.cardColor, d.cardColor),
    cardAccent: hexColor(o.cardAccent, d.cardAccent),
    logoSize: oneOf(o.logoSize, LOGO_SIZES, d.logoSize),
    logoPlace: oneOf(o.logoPlace, LOGO_PLACES, d.logoPlace),
    cardMusic: str(o.cardMusic, d.cardMusic),
    musicVolume: between(o.musicVolume, 0, 100, d.musicVolume),
    shortExport: bool(o.shortExport, d.shortExport),
    experience: d.experience,
  };
  // Two actions can't share a shortcut: any clash puts every shortcut back to its default.
  const seen = new Set<string>();
  const clash = SHORTCUT_KEYS.some((k) => {
    const n = normalizeShortcut(p[k]) ?? p[k];
    if (seen.has(n)) return true;
    seen.add(n);
    return false;
  });
  if (clash) for (const k of SHORTCUT_KEYS) p[k] = d[k];
  // Before 0.14 there were no modes: anyone who turned on a helper keeps it.
  p.experience = oneOf(o.experience, EXPERIENCES, usesArtisan(p) ? "artisan" : "normal");
  return p;
}

/** The helpers only Artisan mode shows, as they are when off. */
export const ARTISAN_OFF = {
  cursorHighlight: false,
  keystrokes: false,
  drawing: false,
  layouts: false,
  chapters: false,
  redo: false,
  notes: false,
  cameraBackground: "off",
  autoZoom: false,
  removeSilences: false,
  subtitles: false,
  intro: false,
  outro: false,
  shortExport: false,
} as const satisfies Partial<Prefs>;

/** What only Wizard mode shows, as it is when off. */
export const WIZARD_OFF = {
  subtitleTarget: "",
  cutFillers: false,
  autoChapters: false,
  autoShorts: false,
  youtubeText: false,
  subtitleFiles: false,
} as const satisfies Partial<Prefs>;

/** True when any Artisan helper is switched on in these settings. */
export function usesArtisan(p: Prefs): boolean {
  return (Object.keys(ARTISAN_OFF) as (keyof typeof ARTISAN_OFF)[]).some((k) => p[k] !== ARTISAN_OFF[k]);
}

/**
 * The settings that apply: in Normal mode the Artisan helpers are off, but
 * their own settings are kept for when Artisan is picked again.
 */
export function inUse(p: Prefs): Prefs {
  if (p.experience === "wizard") return p;
  if (p.experience === "artisan") return { ...p, ...WIZARD_OFF };
  return { ...p, ...ARTISAN_OFF, ...WIZARD_OFF };
}

/** The shortcuts to register: an action whose feature is off gets none, so its keys stay free for other apps. */
export function activeShortcuts(prefs: Prefs): Record<ShortcutAction, string | null> {
  const p = inUse(prefs);
  return {
    record: p.recordShortcut,
    screenshot: p.screenshotShortcut,
    draw: p.drawing ? p.drawShortcut : null,
    layout: p.layouts && p.mode === "screen" ? p.layoutShortcut : null,
    chapter: p.chapters ? p.chapterShortcut : null,
    redo: p.redo ? p.redoShortcut : null,
    notes: p.notes ? p.notesShortcut : null,
  };
}

export type { ShortcutAction };

/** The shortcut setting of an action. */
export const SHORTCUT_OF: Record<ShortcutAction, ShortcutKey> = {
  record: "recordShortcut",
  screenshot: "screenshotShortcut",
  draw: "drawShortcut",
  layout: "layoutShortcut",
  chapter: "chapterShortcut",
  redo: "redoShortcut",
  notes: "notesShortcut",
};

/** Why `value` can't be the shortcut of `key` (another action already has it), or null. */
export function shortcutClash(p: Prefs, key: ShortcutKey, value: string): string | null {
  const n = normalizeShortcut(value);
  if (n === null) return null;
  const other = SHORTCUT_KEYS.find((k) => k !== key && normalizeShortcut(p[k]) === n);
  return other ? `${n} is already the ${SHORTCUT_NAMES[other]} shortcut.` : null;
}

/** How each shortcut is named in Settings. */
export const SHORTCUT_NAMES: Record<ShortcutKey, string> = {
  recordShortcut: "Record",
  screenshotShortcut: "Screenshot",
  drawShortcut: "Draw on screen",
  layoutShortcut: "Switch layout",
  chapterShortcut: "Add a chapter",
  redoShortcut: "Redo last sentence",
  notesShortcut: "Notes",
};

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
export function recordOptions(prefs: Prefs, source: SourceSel | null, cameras: number | null, formats?: FormatStatus[] | null): RecordOptions {
  const p = inUse(prefs);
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
    effects: audio ? undefined : effectsOf(p),
    quality: { audioKbps: p.audioKbps, video: p.videoQuality, videoKbps: p.videoKbps },
  };
}

/** The effects switched on in Settings, for a screen recording. */
export function effectsOf(p: Prefs): Effects {
  return {
    cursorHighlight: p.cursorHighlight,
    cursorStyle: p.cursorStyle,
    cursorColor: p.cursorColor,
    keystrokes: p.keystrokes,
    drawing: p.drawing,
    layouts: p.layouts,
    chapters: p.chapters,
    redo: p.redo,
    autoZoom: p.autoZoom,
    zoomLevel: p.zoomLevel,
    removeSilences: p.removeSilences,
    subtitles: p.subtitles,
    subtitleLanguage: p.subtitleLanguage,
    subtitleWords: p.subtitleWords,
    subtitleTarget: p.subtitleTarget,
    cutFillers: p.cutFillers,
    autoChapters: p.autoChapters,
    autoShorts: p.autoShorts,
    youtubeText: p.youtubeText,
    subtitleFiles: p.subtitleFiles,
    subtitleFileSpoken: p.subtitleFileSpoken,
    subtitleFileEnglish: p.subtitleFileEnglish,
    intro: p.intro,
    introTitle: p.introTitle.trim(),
    introName: p.introName.trim(),
    introLogo: p.introLogo,
    introMs: p.introMs,
    outro: p.outro,
    outroText: p.outroText.trim(),
    outroMs: p.outroMs,
    endScreen: p.endScreen,
    subscribe: p.subscribe,
    cardLook: p.cardLook,
    cardMotion: p.cardMotion,
    cardColor: p.cardColor,
    cardAccent: p.cardAccent,
    logoSize: p.logoSize,
    logoPlace: p.logoPlace,
    cardMusic: p.cardMusic,
    musicVolume: p.musicVolume,
    shortExport: p.shortExport,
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

/** The helpers Artisan and Wizard turn on after a reset: the ones most tutorials want. */
export const ARTISAN_RECOMMENDED = {
  autoZoom: true,
  zoomLevel: 2,
  removeSilences: true,
  subtitles: true,
  cursorHighlight: true,
} as const satisfies Partial<Prefs>;

/** Wizard also cuts the "um"s, finds the chapters and writes the YouTube text. */
export const WIZARD_RECOMMENDED = {
  ...ARTISAN_RECOMMENDED,
  cutFillers: true,
  autoChapters: true,
  youtubeText: true,
} as const satisfies Partial<Prefs>;

/**
 * Settings after "Reset all settings": the recommended settings of the mode
 * in use (the mode stays), except the save folders (set again to Rekko's
 * default folders by the caller) and what Rekko learned about this PC (a GPU
 * encoder that failed).
 */
export function resetPrefs(p: Prefs, dirs: { video: string; audio: string; screenshot: string } | null): Prefs {
  const helpers = p.experience === "wizard" ? WIZARD_RECOMMENDED : p.experience === "artisan" ? ARTISAN_RECOMMENDED : {};
  return {
    ...DEFAULT_PREFS,
    ...helpers,
    experience: p.experience,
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

/** "about 2 min left", from seconds; empty while unknown. */
export function timeLeft(s: number | null | undefined): string {
  if (s == null || !Number.isFinite(s) || s < 0) return "";
  if (s < 10) return "a few seconds left";
  if (s < 60) return `about ${Math.max(10, Math.round(s / 10) * 10)} s left`;
  const m = Math.round(s / 60);
  return m < 60 ? `about ${m} min left` : `about ${Math.floor(m / 60)} h ${m % 60} min left`;
}
