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
  Insert,
  Layout,
  PcSpecs,
  RecordOptions,
  Resolution,
  ShortcutAction,
  Sound,
  SourceSel,
  Sources,
  VideoFormat,
  VoiceSel,
  MicTest,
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
  /**
   * Studio's voice clean-up: rumble, room noise between sentences and an
   * even level. Until 0.21 it ran while recording, as `micEnhance`.
   */
  cleanVoice: boolean;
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

  // Studio, drawn from the mouse and keys saved while recording (each off
  // by default). Until 0.21 they were drawn while recording.
  /** A soft halo around the mouse and a ripple on every click. */
  cursorHighlight: boolean;
  /** Halo and ripples, ripples only, or the halo only. */
  cursorStyle: CursorStyle;
  /** Colour of the halo and the left-click ripples. */
  cursorColor: string;
  /** Keyboard shortcuts pressed (Ctrl+S…) shown at the bottom of the video. */
  keystrokes: boolean;

  // Tools while recording (each off by default, each with its own switch).
  /** Draw on the screen (pen, arrows, circles) with `drawShortcut`. */
  drawing: boolean;
  drawShortcut: string;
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
  /** A sentence started again: the first try is cut (replaces 0.20's "Redo sentence" shortcut). */
  cutRetakes: boolean;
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

  // Studio.
  /** The preset last picked; the steps can then be changed one by one. */
  studioPreset: StudioPreset;
  /** The kind of video Studio makes. */
  studioExport: StudioExport;
  /** Music under the whole video (lowered while you speak); "" for none. */
  studioMusic: string;
  /** Its volume, 0 to 100. */
  studioMusicVolume: number;
  /** Make the video in Studio as soon as a recording stops, with these steps. */
  editAfterRecording: boolean;

  // Settings → Tools → After recording: done to each screen recording as soon as it stops.
  /** Smart zoom on the recording (on by default since 0.24.1). */
  smartZoom: boolean;
  /** Its strength, lowest by default (separate from the Editor's zoom level). */
  smartZoomLevel: number;
  /** Click ripples on the recording, in cursorColor (no circle following the mouse). */
  recordCursor: boolean;

  // What the smart zoom follows (0.25), each with its own switch.
  /** Typing for a while. */
  zoomTyping: boolean;
  /** Several clicks in one place. */
  zoomClicks: boolean;
  /** Typing is found on the screen: the line that changes (editors, browsers, terminals). */
  zoomReadScreen: boolean;
  /** A block of output after a command. */
  zoomOutput: boolean;
  /** The mouse resting on something while you speak. */
  zoomHover: boolean;
  /** Zooms are enlarged with a sharper filter that keeps text crisp. */
  zoomSharp: boolean;
  /** With the smart zoom, the recording is made at the screen's full size and the edited copy at the chosen resolution. */
  zoomFullSize: boolean;

  // Cut dead time (0.25).
  /** Cut dead time after each screen recording. */
  cutDeadTime: boolean;
  /** Cut pauses where you don't speak and nothing happens. */
  cutPauses: boolean;
  /** Play faster the waits where nothing is said but the screen moves. */
  speedUpWaits: boolean;
  /** How much faster: 2, 4 or 8. */
  waitSpeed: WaitSpeed;

  // Smooth and sharp video (0.25).
  /** The edited copy is made at 60 fps, so zooms and the cursor glide. */
  smooth60: boolean;
  /** The pointer is drawn back smoothly in the edited copy (the recording is made without it). */
  smoothCursor: boolean;
  /** Encoder settings made for screens (High profile, more bits for busy moments, best quality). */
  screenTuned: boolean;
  /** The picture is converted on the graphics card. */
  gpuConvert: boolean;

  // Voice while recording (0.26), on the microphone only.
  /** Fans, hum, keyboard and room noise removed from the microphone. */
  noiseRemoval: boolean;
  noiseStrength: NoiseStrength;
  /** The voice raised when it gets quieter and lowered when it gets louder. */
  steadyVoice: boolean;
  steadyStrength: SteadyStrength;
};

/** How much background noise is removed. */
export const NOISE_STRENGTHS = ["light", "medium", "strong"] as const;
export type NoiseStrength = (typeof NOISE_STRENGTHS)[number];
/** How firmly the voice is held at one volume. */
export const STEADY_STRENGTHS = ["gentle", "normal", "strong"] as const;
export type SteadyStrength = (typeof STEADY_STRENGTHS)[number];

/** How much faster a wait plays. */
export const WAIT_SPEEDS = [2, 4, 8] as const;
export type WaitSpeed = (typeof WAIT_SPEEDS)[number];

/** Ready-made sets of Studio steps. */
export type StudioPreset = "youtube" | "short" | "raw";
export const STUDIO_PRESETS = ["youtube", "short", "raw"] as const;
/** What Studio makes: a video for YouTube (up to 1080p), a vertical Short,
 *  a light copy for WhatsApp, or the recording's own size and quality. */
export type StudioExport = "youtube" | "vertical" | "light" | "original";
export const STUDIO_EXPORTS = ["youtube", "vertical", "light", "original"] as const;
/** "" keeps the language spoken; "en" translates into English. */
export type SubtitleTarget = "" | "en";
/** Longest "Custom words" text kept. */
export const SUBTITLE_WORDS_MAX = 2000;

export type Theme = "dark" | "light" | "system";
export type CameraBackground = "off" | "blur" | "silhouette";
export const AUDIO_KBPS = [128, 192, 256, 320] as const;
export type AudioKbps = (typeof AUDIO_KBPS)[number];
export type VideoQuality = "lowest" | "low" | "good" | "high" | "veryhigh" | "max";
/** Video quality levels, smallest files first. `share` is the part of the
 *  bitrate Rekko picks for the size and frame rate (same as the Rust
 *  `VideoQuality::factor`). */
export const VIDEO_QUALITIES: readonly { id: VideoQuality; label: string; share: number; title: string }[] = [
  { id: "lowest", label: "Lowest", share: 0.25, title: "The smallest files. Small text gets soft." },
  { id: "low", label: "Low", share: 0.4, title: "Small files, fine when little moves on screen." },
  { id: "good", label: "Good", share: 0.6, title: "Smaller files that still look clean." },
  { id: "high", label: "High", share: 1, title: "Sharp for most recordings (default)." },
  { id: "veryhigh", label: "Very high", share: 1.4, title: "Sharper fast motion, bigger files." },
  { id: "max", label: "Maximum", share: 2, title: "Small text and fast motion stay sharp, with the largest files." },
];
/** The levels that make small text soft. */
export const lowQuality = (q: VideoQuality) => q === "lowest" || q === "low";
/** The name of a quality level. */
export const qualityLabel = (q: VideoQuality) => VIDEO_QUALITIES.find((v) => v.id === q)?.label ?? q;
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

/** How full the zoom circle is for `v`: 0 at the lowest zoom, 1 at the highest. */
export function zoomFill(v: number): number {
  return Math.min(1, Math.max(0, (v - ZOOM_MIN) / (ZOOM_MAX - ZOOM_MIN)));
}

/**
 * The zoom level for a point on the zoom circle: `dx`, `dy` from its centre
 * (screen axes, y down), going clockwise from the top. `prev` keeps a drag
 * from jumping across the top, from full to empty or back.
 */
export function zoomAtAngle(dx: number, dy: number, prev: number): number {
  let turn = Math.atan2(dx, -dy) / (2 * Math.PI);
  if (turn < 0) turn += 1;
  const before = zoomFill(prev);
  if (before > 0.75 && turn < 0.25) turn = 1;
  else if (before < 0.25 && turn > 0.75) turn = 0;
  return zoomLevel(ZOOM_MIN + turn * (ZOOM_MAX - ZOOM_MIN), prev);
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
  "notesShortcut",
] as const;
export type ShortcutKey = (typeof SHORTCUT_KEYS)[number];

/** True when Studio makes the video as soon as a recording stops. */
export function editsAfterRecording(p: Prefs): boolean {
  return p.mode === "screen" && p.editAfterRecording;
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
  cleanVoice: false,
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
  notes: false,
  notesShortcut: DEFAULT_SHORTCUTS.notes,
  cameraBackground: "off",
  autoZoom: true,
  zoomLevel: 2,
  removeSilences: true,
  subtitles: true,
  subtitleLanguage: "auto",
  subtitleWords: "",
  subtitleTarget: "",
  cutFillers: true,
  cutRetakes: true,
  autoChapters: true,
  autoShorts: false,
  youtubeText: true,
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
  studioPreset: "youtube",
  studioExport: "youtube",
  studioMusic: "",
  studioMusicVolume: 25,
  editAfterRecording: false,
  smartZoom: true,
  smartZoomLevel: ZOOM_MIN,
  recordCursor: false,
  zoomTyping: true,
  zoomClicks: true,
  zoomReadScreen: true,
  zoomOutput: true,
  zoomHover: true,
  zoomSharp: true,
  zoomFullSize: false,
  cutDeadTime: false,
  cutPauses: true,
  speedUpWaits: true,
  waitSpeed: 4,
  smooth60: false,
  smoothCursor: false,
  screenTuned: false,
  gpuConvert: false,
  noiseRemoval: false,
  noiseStrength: "medium",
  steadyVoice: false,
  steadyStrength: "normal",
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

/** What the camera asks of a PC for a smooth recording. */
export const CAMERA_NEEDS = { ramGb: 12, vramGb: 4, cpu: "Intel Core i5 or AMD Ryzen 5" };

/**
 * Whether a processor is at least of the Intel Core i5 / AMD Ryzen 5 class, by its name.
 * Unknown names count as good enough when they have 8 threads or more.
 */
export function cpuGoodEnough(name: string, threads: number): boolean {
  const n = name.toLowerCase();
  if (/\b(celeron|pentium|atom|athlon|sempron|duron|e-\d|a\d+-|a\d+ )/.test(n) || /\bcore\(tm\)? (2|m3)\b|\bcore 2\b/.test(n)) return false;
  const intel = n.match(/\bi([3579])-?\s?\d/) ?? n.match(/core\(tm\)? i([3579])\b/);
  if (intel) return Number(intel[1]) >= 5;
  const ultra = n.match(/core(\(tm\))? (ultra )?([3579])\b/);
  if (ultra) return Number(ultra[3]) >= 5;
  const ryzen = n.match(/ryzen(\(tm\))?\s+(ai\s+)?(\d)/);
  if (ryzen) return Number(ryzen[3]) >= 5;
  if (/xeon|threadripper|epyc|apple m\d/.test(n)) return true;
  return threads >= 8;
}

/** What this PC lacks for a smooth camera recording (empty when it has everything, or nothing could be read). */
export function cameraWeakPoints(s: PcSpecs | null): string[] {
  if (!s) return [];
  const out: string[] = [];
  // Installed memory reads a little under the size on the box (12 GB shows as ~11.8).
  if (s.ram_gb > 0 && s.ram_gb < CAMERA_NEEDS.ramGb - 0.5) out.push(`${Math.round(s.ram_gb)} GB of memory (${CAMERA_NEEDS.ramGb} GB advised)`);
  if (s.vram_gb > 0 && s.vram_gb < CAMERA_NEEDS.vramGb - 0.25) out.push(`${s.vram_gb < 1 ? s.vram_gb.toFixed(1) : Math.round(s.vram_gb)} GB of video memory (${CAMERA_NEEDS.vramGb} GB advised)`);
  if (s.cpu && !cpuGoodEnough(s.cpu, s.threads)) out.push(`the processor ${s.cpu.replace(/\s*\(\w+\)/g, "").replace(/ with .*$/i, "")} (${CAMERA_NEEDS.cpu} advised)`);
  return out;
}

/** The resolution presets, largest first. */
export const RESOLUTIONS: readonly Resolution[] = ["original", "2160", "1440", "1080", "720", "480", "360", "240", "144"];

/** How a resolution is named in Settings. */
export function resolutionLabel(r: Resolution): string {
  const names: Partial<Record<Resolution, string>> = { "2160": "4K", "1440": "2K", "1080": "Full HD", "720": "HD" };
  if (r === "original") return "Original";
  return names[r] ? `${names[r]} (${r}p)` : `${r}p`;
}

/** A resolution preset that is taller than the picture: the recorder never enlarges, so Settings greys it out. */
export function resolutionTooBig(r: Resolution, height: number | null | undefined): boolean {
  return r !== "original" && !!height && height > 0 && Number(r) > height;
}

/** The hint under Resolution when some presets are greyed out ("4K and 2K are bigger than this 1600 × 900 screen."). */
export function resolutionHint(r: Resolution, size: { width: number; height: number } | null, what: string): string {
  const base = r === "original" ? "The size of the screen, window or area." : "The video height; the width keeps the shape.";
  if (!size) return base;
  const big = RESOLUTIONS.filter((x) => resolutionTooBig(x, size.height)).map((x) => resolutionLabel(x).replace(/ \(.*\)$/, ""));
  if (!big.length) return base;
  const names = big.length === 1 ? big[0] : `${big.slice(0, -1).join(", ")} and ${big[big.length - 1]}`;
  return `${names} ${big.length === 1 ? "is" : "are"} greyed out: bigger than this ${size.width} × ${size.height} ${what}.`;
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
 * chosen resolution changes it ("1600 × 900 → 1280 × 720"). Resolutions
 * bigger than the screen are greyed out in Settings, so the line says nothing of them.
 */
export function screenSizeLine(w: number, h: number, primary: boolean, r: Resolution): string {
  const main = primary ? " · main" : "";
  const out = videoSize(w, h, r);
  const same = out.width === Math.max(2, Math.floor(w / 2) * 2) && out.height === Math.max(2, Math.floor(h / 2) * 2);
  if (!same) return `${w} × ${h} → ${out.width} × ${out.height}${main}`;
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
    // The microphone clean-up moved from recording to Studio.
    cleanVoice: bool(o.cleanVoice, bool(o.micEnhance, d.cleanVoice)),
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
    cutRetakes: bool(o.cutRetakes, d.cutRetakes),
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
    studioPreset: oneOf(o.studioPreset, STUDIO_PRESETS, d.studioPreset),
    studioExport: oneOf(o.studioExport, STUDIO_EXPORTS, d.studioExport),
    studioMusic: str(o.studioMusic, d.studioMusic),
    studioMusicVolume: between(o.studioMusicVolume, 0, 100, d.studioMusicVolume),
    editAfterRecording: bool(o.editAfterRecording, d.editAfterRecording),
    // 0.24.0's recordZoom (off by default) is left behind: smart zoom starts on, at its lowest.
    smartZoom: bool(o.smartZoom, d.smartZoom),
    smartZoomLevel: zoomLevel(o.smartZoomLevel, d.smartZoomLevel),
    recordCursor: bool(o.recordCursor, d.recordCursor),
    zoomTyping: bool(o.zoomTyping, d.zoomTyping),
    zoomClicks: bool(o.zoomClicks, d.zoomClicks),
    zoomReadScreen: bool(o.zoomReadScreen, d.zoomReadScreen),
    zoomOutput: bool(o.zoomOutput, d.zoomOutput),
    zoomHover: bool(o.zoomHover, d.zoomHover),
    zoomSharp: bool(o.zoomSharp, d.zoomSharp),
    zoomFullSize: bool(o.zoomFullSize, d.zoomFullSize),
    cutDeadTime: bool(o.cutDeadTime, d.cutDeadTime),
    cutPauses: bool(o.cutPauses, d.cutPauses),
    speedUpWaits: bool(o.speedUpWaits, d.speedUpWaits),
    waitSpeed: oneOf(o.waitSpeed, WAIT_SPEEDS, d.waitSpeed),
    smooth60: bool(o.smooth60, d.smooth60),
    smoothCursor: bool(o.smoothCursor, d.smoothCursor),
    screenTuned: bool(o.screenTuned, d.screenTuned),
    gpuConvert: bool(o.gpuConvert, d.gpuConvert),
    noiseRemoval: bool(o.noiseRemoval, d.noiseRemoval),
    noiseStrength: oneOf(o.noiseStrength, NOISE_STRENGTHS, d.noiseStrength),
    steadyVoice: bool(o.steadyVoice, d.steadyVoice),
    steadyStrength: oneOf(o.steadyStrength, STEADY_STRENGTHS, d.steadyStrength),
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
  // Before 0.19 the editing ran after each recording, in the Normal,
  // Artisan or Wizard mode picked. What that mode left off stays off, and
  // whoever had the editing on gets it after each recording still.
  if (!("studioPreset" in o) && Object.keys(o).length > 0) {
    // The steps were off by default then (now the YouTube preset): one never saved was off.
    for (const k of STEP_KEYS) if (!(k in o)) p[k] = false;
    const old = oneOf(o.experience, ["normal", "artisan", "wizard"] as const, usesArtisan(p) ? "artisan" : "normal");
    if (old !== "wizard") Object.assign(p, WIZARD_OFF);
    if (old === "normal") Object.assign(p, ARTISAN_OFF);
    p.editAfterRecording = p.mode === "screen" && hasSteps(p);
    p.shortExport = false;
    if (!hasSteps(p)) Object.assign(p, PRESET_STEPS.youtube);
    p.studioPreset = presetOf(p) ?? "youtube";
  }
  // 0.21: the "Redo sentence" shortcut became Studio's retake cut. Settings
  // saved before keep their preset: the retakes follow it, or the old switch.
  if (!("cutRetakes" in o) && Object.keys(o).length > 0) {
    const was = STUDIO_PRESETS.find((k) => STEP_KEYS.every((s) => s === "cutRetakes" || p[s] === PRESET_STEPS[k][s]) && p.studioExport === PRESET_STEPS[k].studioExport);
    p.cutRetakes = o.redo === true || (was ? PRESET_STEPS[was].cutRetakes : false);
  }
  return p;
}

/** Any step Studio would do (the recording would not come out as it was). */
export function hasSteps(p: Prefs): boolean {
  return (
    p.autoZoom ||
    p.removeSilences ||
    p.subtitles ||
    p.intro ||
    p.outro ||
    p.cutFillers ||
    p.cutRetakes ||
    p.autoChapters ||
    p.autoShorts ||
    p.youtubeText ||
    p.cleanVoice ||
    p.cursorHighlight ||
    p.keystrokes ||
    (p.subtitleFiles && (p.subtitleFileSpoken || p.subtitleFileEnglish))
  );
}

/** What the old Normal mode left off (before 0.19). */
const ARTISAN_OFF = {
  cursorHighlight: false,
  keystrokes: false,
  drawing: false,
  notes: false,
  cameraBackground: "off",
  autoZoom: false,
  removeSilences: false,
  subtitles: false,
  intro: false,
  outro: false,
  shortExport: false,
} as const satisfies Partial<Prefs>;

/** What only the old Wizard mode used (before 0.19). */
const WIZARD_OFF = {
  subtitleTarget: "",
  cutFillers: false,
  autoChapters: false,
  autoShorts: false,
  youtubeText: false,
  subtitleFiles: false,
} as const satisfies Partial<Prefs>;

function usesArtisan(p: Prefs): boolean {
  return (Object.keys(ARTISAN_OFF) as (keyof typeof ARTISAN_OFF)[]).some((k) => p[k] !== ARTISAN_OFF[k]);
}

/** The shortcuts to register: an action whose feature is off gets none, so its keys stay free for other apps. */
export function activeShortcuts(p: Prefs): Record<ShortcutAction, string | null> {
  return {
    record: p.recordShortcut,
    screenshot: p.screenshotShortcut,
    draw: p.drawing ? p.drawShortcut : null,
    notes: p.notes ? p.notesShortcut : null,
  };
}

export type { ShortcutAction };

/** The shortcut setting of an action. */
export const SHORTCUT_OF: Record<ShortcutAction, ShortcutKey> = {
  record: "recordShortcut",
  screenshot: "screenshotShortcut",
  draw: "drawShortcut",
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
export function recordOptions(p: Prefs, source: SourceSel | null, cameras: number | null, formats?: FormatStatus[] | null): RecordOptions {
  const audio = p.mode === "audio";
  return {
    mode: p.mode,
    source: audio ? null : source,
    fps: p.fps,
    resolution: recordResolution(p),
    // Studio's old clean-up stays off; noise removal and the steady level
    // work on the microphone while recording.
    audio: { mic: p.mic, system: p.system, enhance: false, voice: voiceOptions(p) },
    cursor: audio ? false : p.cursor,
    camera: cameraInUse(p, cameras) ? cameraOptions(p) : null,
    output_dir: folderFor(p, audio ? "audio" : "video"),
    encoder: p.encoder,
    gpu_known_bad: p.gpuBad,
    video_format: usableFormat(p.videoFormat, DEFAULT_PREFS.videoFormat, formats),
    audio_format: usableFormat(p.audioFormat, DEFAULT_PREFS.audioFormat, formats),
    effects: audio ? undefined : recordEffects(p),
    quality: { audioKbps: p.audioKbps, video: p.videoQuality, videoKbps: p.videoKbps },
    watch_screen: !audio && watchesScreen(p),
    smooth_cursor: !audio && p.smoothCursor,
    screen_tuned: !audio && p.screenTuned,
    gpu_convert: !audio && p.gpuConvert,
  };
}

/** What the microphone gets while recording (nothing without the microphone). */
export function voiceOptions(p: Prefs): VoiceSel {
  return {
    noise: p.mic && p.noiseRemoval ? p.noiseStrength : "off",
    level: p.mic && p.steadyVoice ? p.steadyStrength : "off",
  };
}

/** Names of the noise removal strengths. */
export const NOISE_NAMES: Record<NoiseStrength, { label: string; title: string }> = {
  light: { label: "Light", title: "Takes out most of the noise and keeps a little of the room" },
  medium: { label: "Medium", title: "Takes out nearly all the noise, the voice stays natural" },
  strong: { label: "Strong", title: "Takes out all it can: only speech is left" },
};
/** Names of the steady volume strengths. */
export const STEADY_NAMES: Record<SteadyStrength, { label: string; title: string }> = {
  gentle: { label: "Gentle", title: "Follows slowly and changes the voice by 10 dB at most" },
  normal: { label: "Normal", title: "Evens out the voice in a second or two" },
  strong: { label: "Strong", title: "Catches up fast, for a voice that moves around a lot" },
};

/** Seconds the microphone test records. */
export const MIC_TEST_SECS = 6;

/** Where the microphone test is at. */
export type MicTestState = {
  step: "idle" | "opening" | "listening" | "done" | "error";
  /** Seconds left while listening. */
  left?: number;
  result?: MicTest & { beforeUrl: string; afterUrl: string };
  /** The test used the suggested settings (both options were off). */
  suggested?: boolean;
  error?: string;
};

/** What the microphone test cleans with: the settings as they are, or the
 *  suggested ones (Medium, Normal) when both are off, to hear them first. */
export function micTestVoice(p: Prefs): { voice: VoiceSel; suggested: boolean } {
  if (!cleansVoice(p)) return { voice: { noise: "medium", level: "normal" }, suggested: true };
  return { voice: { noise: p.noiseRemoval ? p.noiseStrength : "off", level: p.steadyVoice ? p.steadyStrength : "off" }, suggested: false };
}

/** One line on what the test measured. */
export function micTestSummary(t: MicTest, suggested: boolean): string {
  const r = (v: number) => `${Math.round(v)} dB`;
  const lowered = Math.round(t.room_before - t.room_after);
  const room = lowered >= 3 ? `Room noise ${r(t.room_before)} → ${r(t.room_after)} (${lowered} dB quieter).` : `Room noise ${r(t.room_before)}, about the same.`;
  const voice = `Voice ${r(t.voice_before)} → ${r(t.voice_after)}.`;
  const tip = suggested ? " Turn on the options above to record like this." : "";
  return `${room} ${voice}${tip}`;
}

/** The voice is cleaned up while recording. */
export function cleansVoice(p: Prefs): boolean {
  return p.noiseRemoval || p.steadyVoice;
}

/** The size recordings are made at: the screen's own with the full-size
 *  zoom (the edited copy then has the chosen size). */
export function recordResolution(p: Prefs): Resolution {
  return fullSizeZoom(p) ? "original" : p.resolution;
}

/** The recording is made bigger than the chosen resolution, for sharper zooms. */
export function fullSizeZoom(p: Prefs): boolean {
  return p.mode === "screen" && p.smartZoom && p.zoomFullSize && p.resolution !== "original";
}

/** What changes on the screen is watched while recording (the smart zoom and dead time use it). */
export function watchesScreen(p: Prefs): boolean {
  return (p.smartZoom && (p.zoomReadScreen || p.zoomOutput || p.zoomHover)) || (p.cutDeadTime && (p.cutPauses || p.speedUpWaits));
}

/** Dead time is cut (one of its two parts is on). */
export function cutsDeadTime(p: Prefs): boolean {
  return p.cutDeadTime && (p.cutPauses || p.speedUpWaits);
}

/**
 * What a recording does while it runs: only the live tools. Everything that
 * makes the video better (cursor highlight, shortcuts, layouts, chapters,
 * retakes, the voice) is done in Studio from what the recording saves.
 */
export function recordEffects(p: Prefs): Effects {
  return { ...effectsOf(p), cursorHighlight: false, keystrokes: false, cutRetakes: false };
}

/** The steps and their settings, for Studio. */
export function effectsOf(p: Prefs): Effects {
  return {
    cursorHighlight: p.cursorHighlight,
    cursorStyle: p.cursorStyle,
    cursorColor: p.cursorColor,
    keystrokes: p.keystrokes,
    drawing: p.drawing,
    cutRetakes: p.cutRetakes,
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

/**
 * What Rekko does to a screen recording as soon as it stops, from the Record
 * Settings: the smart zoom and the click ripples, nothing else. Null when
 * neither is on (or for sound only).
 */
export function recordFinish(p: Prefs): Effects | null {
  const any = p.smartZoom || p.recordCursor || cutsDeadTime(p) || p.smoothCursor || p.smooth60;
  if (p.mode !== "screen" || !any) return null;
  const fx = { ...effectsOf(p) } as Record<string, unknown>;
  for (const k of Object.keys(fx)) if (typeof fx[k] === "boolean") fx[k] = false;
  // Clicks only: no circle following the mouse (the user's choice for this one).
  return {
    ...(fx as Effects),
    autoZoom: p.smartZoom,
    zoomLevel: p.smartZoomLevel,
    cursorHighlight: p.recordCursor,
    cursorStyle: "clicks",
    smartZoom: { typing: p.zoomTyping, clicks: p.zoomClicks, screen: p.zoomReadScreen, output: p.zoomOutput, hover: p.zoomHover },
    deadTime: cutsDeadTime(p) ? { pauses: p.cutPauses, waits: p.speedUpWaits, speed: p.waitSpeed } : { pauses: false, waits: false, speed: 0 },
    sharpZoom: p.smartZoom && p.zoomSharp,
    smoothCursor: p.smoothCursor && p.cursor,
    screenTuned: p.screenTuned,
  };
}

/** The plan for that: the whole recording, its sound as it is; the size,
 *  frame rate and quality from Settings (the full-size zoom, 60 fps). */
export function recordFinishPlan(p?: Prefs): StudioPlan {
  const finish = p
    ? {
        height: fullSizeZoom(p) ? Number(p.resolution) : 0,
        fps: p.smooth60 ? 60 : 0,
        boost: p.screenTuned,
      }
    : null;
  return {
    finish,
    trimStartMs: 0,
    trimEndMs: 0,
    removed: [],
    export: "original",
    music: "",
    musicVolume: 0,
    layouts: [],
    chapters: null,
    inserts: [],
    sound: { gainDb: 0, mono: false, enhance: false, regions: [] },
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

/** The Studio steps of each preset, and the video it makes. */
export const PRESET_STEPS: Record<StudioPreset, Pick<Prefs, StepKey> & { studioExport: StudioExport }> = {
  youtube: {
    removeSilences: true,
    cutFillers: true,
    cutRetakes: true,
    autoZoom: true,
    subtitles: true,
    autoChapters: true,
    youtubeText: true,
    autoShorts: false,
    subtitleFiles: false,
    studioExport: "youtube",
  },
  short: {
    removeSilences: true,
    cutFillers: true,
    cutRetakes: true,
    autoZoom: false,
    subtitles: true,
    autoChapters: false,
    youtubeText: false,
    autoShorts: false,
    subtitleFiles: false,
    studioExport: "vertical",
  },
  raw: {
    removeSilences: false,
    cutFillers: false,
    cutRetakes: false,
    autoZoom: false,
    subtitles: false,
    autoChapters: false,
    youtubeText: false,
    autoShorts: false,
    subtitleFiles: false,
    studioExport: "original",
  },
};

/** The steps a preset sets (the intro and outro stay as they are). */
export const STEP_KEYS = ["removeSilences", "cutFillers", "cutRetakes", "autoZoom", "subtitles", "autoChapters", "youtubeText", "autoShorts", "subtitleFiles"] as const;
export type StepKey = (typeof STEP_KEYS)[number];

/** The settings after picking `preset`. */
export function applyPreset(preset: StudioPreset): Partial<Prefs> {
  return { ...PRESET_STEPS[preset], studioPreset: preset };
}

/** The preset these settings match, or null when steps were changed one by one. */
export function presetOf(p: Prefs): StudioPreset | null {
  const same = (k: StudioPreset) => STEP_KEYS.every((s) => p[s] === PRESET_STEPS[k][s]) && p.studioExport === PRESET_STEPS[k].studioExport;
  if (same(p.studioPreset)) return p.studioPreset;
  return STUDIO_PRESETS.find(same) ?? null;
}

/** Steps that need the speech model. */
export function needsWords(p: Prefs): boolean {
  return p.subtitles || p.cutFillers || p.cutRetakes || p.autoChapters || p.autoShorts || p.youtubeText || p.subtitleFiles;
}

/** What Studio is asked to do besides the steps (see `studio::Plan`). */
export type StudioPlan = {
  trimStartMs: number;
  trimEndMs: number;
  removed: [number, number][];
  export: StudioExport;
  music: string;
  musicVolume: number;
  layouts: [number, Layout][];
  chapters: number[] | null;
  inserts: Insert[];
  sound: Sound;
  /** The copy made right after a recording: its height and frame rate (0 keeps the recording's) and a higher bitrate. */
  finish?: { height: number; fps: number; boost: boolean } | null;
};

/** One word heard: start and end (ms in the recording) and the word. */
export type Word = [number, number, string];

/**
 * The plan for a video: `trim` the part kept ([0, 0] keeps it all), and the
 * words struck out by their sentence and word index ("3:7").
 */
export function studioPlan(p: Prefs, trim: [number, number], words: Word[][] | null, struck: ReadonlySet<string>): StudioPlan {
  const removed: [number, number][] = [];
  if (words)
    words.forEach((sentence, i) =>
      sentence.forEach(([a, b], j) => {
        if (struck.has(`${i}:${j}`)) removed.push([a, b]);
      }),
    );
  return {
    trimStartMs: Math.max(0, Math.round(trim[0])),
    trimEndMs: Math.max(0, Math.round(trim[1])),
    removed,
    export: p.studioExport,
    music: p.studioMusic,
    musicVolume: p.studioMusicVolume,
    layouts: [],
    chapters: null,
    inserts: [],
    sound: { gainDb: 0, mono: false, enhance: p.cleanVoice, regions: [] },
  };
}

/** The time a video made with these cuts lasts, roughly (the steps can shorten it more). */
export function keptMs(durationMs: number, trim: [number, number], removed: [number, number][]): number {
  const start = trim[0];
  const end = trim[1] > start ? Math.min(trim[1], durationMs) : durationMs;
  let ms = Math.max(0, end - start);
  for (const [a, b] of removed) ms -= Math.max(0, Math.min(b, end) - Math.max(a, start));
  return Math.max(0, ms);
}

/** The recordings Studio edits: videos Rekko recorded, not ones made from them. */
export function studioRecordings<T extends { kind: string; made?: boolean }>(items: T[]): T[] {
  return items.filter((r) => r.kind === "video" && !r.made);
}

/**
 * Settings after "Reset all settings": the defaults, except the save folders
 * (set again to Rekko's default folders by the caller) and what Rekko learned
 * about this PC (a GPU encoder that failed).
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

/** "about 2 min left", from seconds; empty while unknown. */
export function timeLeft(s: number | null | undefined): string {
  if (s == null || !Number.isFinite(s) || s < 0) return "";
  if (s < 10) return "a few seconds left";
  if (s < 60) return `about ${Math.max(10, Math.round(s / 10) * 10)} s left`;
  const m = Math.round(s / 60);
  return m < 60 ? `about ${m} min left` : `about ${Math.floor(m / 60)} h ${m % 60} min left`;
}
