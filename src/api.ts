import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import type { VideoQuality } from "./model";

export type MonitorInfo = {
  id: string;
  name: string;
  width: number;
  height: number;
  refresh_rate: number;
  primary: boolean;
};

/** What this PC has. 0 / "" when it couldn't be read. */
export type PcSpecs = { ram_gb: number; vram_gb: number; cpu: string; threads: number };

export type WindowInfo = {
  id: string;
  title: string;
  process: string;
  width: number;
  height: number;
};

/** The newest release on GitHub. `installed`: this copy came from the installer (else it is portable). */
export type Latest = { tag: string; url: string; setup: string | null; portable: string | null; installed: boolean; date?: string | null };

export type Sources = { monitors: MonitorInfo[]; windows: WindowInfo[] };

/** Part of a screen: physical pixels relative to the top-left corner of the screen `monitor`. */
export type AreaSel = { kind: "area"; monitor: string; x: number; y: number; width: number; height: number };
export type SourceSel = { kind: "monitor"; id: string } | { kind: "window"; id: string } | AreaSel;
/** Video resolution: the source's own, or a preset height (width follows the source's shape, never upscaled). */
export type Resolution = "original" | "2160" | "1440" | "1080" | "720" | "480" | "360" | "240" | "144";
/** Background noise removal and steady voice level on the microphone, while recording (0.26). */
export type VoiceSel = { noise: "off" | "light" | "medium" | "strong"; level: "off" | "gentle" | "normal" | "strong" };
/** `enhance`: the microphone clean-up before 0.21 (always off now); `voice`: what replaced it in 0.26. */
export type AudioSel = { mic: boolean; system: boolean; enhance: boolean; voice: VoiceSel };
/** The microphone test: the same seconds as they came in and cleaned up, and what was measured (dBFS). */
export type MicTest = { before: string; after: string; room_before: number; room_after: number; voice_before: number; voice_after: number };
/** Live input levels (0..1) for the meters; `mic_ready`: the microphone is open and really capturing. */
export type Levels = {
  mic: number;
  system: number;
  mic_ready?: boolean;
  /** "silent": only digital silence comes in (muted); "nodata": nothing comes in. */
  mic_state?: "off" | "starting" | "ok" | "silent" | "nodata" | "error";
  mic_error?: string | null;
};
/** A rectangle in physical pixels of a monitor. */
export type Rect = { x: number; y: number; width: number; height: number };
export type AudioDevices = { mic: string | null; system: string | null };
export type EncoderPref = "auto" | "gpu" | "cpu";
/** File format of video recordings: MP4 (H.264), MP4 (HEVC) or WMV. */
export type VideoFormat = "mp4" | "mp4-hevc" | "wmv";
/** File format of audio-only recordings. */
export type AudioFormat = "m4a" | "mp3" | "wav" | "flac" | "wma";
/** Whether an output format works on this PC (checked at launch). */
export type FormatStatus = { id: VideoFormat | AudioFormat; ok: boolean; reason: string | null };
export type GpuProbe = { state: "pending" } | { state: "ok" } | { state: "failed"; reason: string };

export type CameraCorner = "top-left" | "top-right" | "bottom-left" | "bottom-right";
export type CameraSize = "small" | "medium" | "large";
export type CameraInfo = { id: string; name: string };
/**
 * Where the user dragged the camera bubble: its top-left as a share (0 to 1) of the room it can
 * move in, across and down, so it lands in the same spot at any size. null: in its corner.
 */
export type CameraPosition = { x: number; y: number };
export type CameraOptions = { device: string | null; corner: CameraCorner; size: CameraSize; position: CameraPosition | null };
/** The on-screen camera bubble: camera settings plus what is being recorded (the bubble sits on it). */
export type BubbleOptions = CameraOptions & { source: SourceSel | null };

export type RecordOptions = {
  mode: "screen" | "audio";
  /** null in audio-only mode. */
  source: SourceSel | null;
  fps: number;
  resolution: Resolution;
  audio: AudioSel;
  cursor: boolean;
  /** Camera bubble; null for none. */
  camera: CameraOptions | null;
  output_dir: string;
  encoder: EncoderPref;
  gpu_known_bad: boolean;
  video_format: VideoFormat;
  audio_format: AudioFormat;
  /** Get ready but write nothing until the countdown reaches zero. */
  armed?: boolean;
  /** Effects turned on in Settings (all off when missing). */
  effects?: Effects;
  /** Sound kbps and video quality (see the Rust `Quality`). */
  quality?: { audioKbps: number; video: VideoQuality; videoKbps: number };
  /** Watch what changes on the screen (smart zoom, dead time). */
  watch_screen?: boolean;
  /** Record without the pointer and log it for the smooth cursor. */
  smooth_cursor?: boolean;
  /** Encoder settings made for screens. */
  screen_tuned?: boolean;
  /** Convert the picture on the graphics card. */
  gpu_convert?: boolean;
};

/** The effects of a recording, as Settings has them (see the Rust `Effects`). */
export type CursorStyle = "both" | "clicks" | "circle";

export type Effects = {
  cursorHighlight: boolean;
  /** "both", "clicks" (ripples only) or "circle" (halo only). */
  cursorStyle: CursorStyle;
  /** Halo and ripple colour, like "#ffd60a". */
  cursorColor: string;
  keystrokes: boolean;
  drawing: boolean;
  /** Sentences said again: the first try is cut (Studio). */
  cutRetakes: boolean;
  autoZoom: boolean;
  zoomLevel: number;
  removeSilences: boolean;
  subtitles: boolean;
  subtitleLanguage: string;
  subtitleWords: string;
  subtitleTarget: string;
  cutFillers: boolean;
  autoChapters: boolean;
  autoShorts: boolean;
  youtubeText: boolean;
  subtitleFiles: boolean;
  subtitleFileSpoken: boolean;
  subtitleFileEnglish: boolean;
  intro: boolean;
  introTitle: string;
  introName: string;
  introLogo: string;
  introMs: number;
  outro: boolean;
  outroText: string;
  outroMs: number;
  endScreen: boolean;
  subscribe: boolean;
  cardLook: string;
  cardMotion: string;
  cardColor: string;
  cardAccent: string;
  logoSize: string;
  logoPlace: string;
  cardMusic: string;
  musicVolume: number;
  shortExport: boolean;
  /** What the smart zoom follows (Settings → Tools); missing does what it did before 0.25. */
  smartZoom?: { typing: boolean; clicks: boolean; screen: boolean; output: boolean; hover: boolean };
  /** Cut dead time: silent pauses cut, waits sped up `speed` times. */
  deadTime?: { pauses: boolean; waits: boolean; speed: number };
  /** Zooms enlarged with a sharper filter. */
  sharpZoom?: boolean;
  /** The pointer drawn back smoothly in the edited copy. */
  smoothCursor?: boolean;
  /** The edited copy uses the encoder settings made for screens. */
  screenTuned?: boolean;
};

export type StartInfo = { path: string; devices: AudioDevices; camera: string | null; encoder: "gpu" | "cpu" };

export type Shot = { path: string; width: number; height: number; size_bytes: number };
export type DefaultDirs = { video: string; audio: string; screenshot: string };
export type ShortcutResult = { ok: boolean; error: string | null };
export type ShortcutAction = "record" | "screenshot" | "draw" | "notes";
export type ShortcutsResult = Partial<Record<ShortcutAction, ShortcutResult>>;

export type Finished = {
  path: string;
  parts: string[];
  warning: string | null;
  duration_ms: number;
  size_bytes: number;
  width: number;
  height: number;
  encoder: "gpu" | "cpu";
  gpu_failed: boolean;
  /** The video is edited next: "post-progress" and then "post-done" follow. */
  editing?: boolean;
};

/** What the editing after a recording made. */
export type Edited = {
  path: string;
  /** The video itself was changed (not only a chapter list written). */
  edited: boolean;
  sizeBytes: number;
  durationMs: number;
  shortPath: string | null;
  /** Chapter list for a YouTube description. */
  chapters: string | null;
  chaptersPath: string | null;
  subtitlesPath: string | null;
  /** Subtitle files saved next to the video (Wizard). */
  subtitleFiles: string[];
  /** The best moments as vertical Shorts (Wizard), in time order. */
  shortPaths: string[];
  /** Title, description and tags for YouTube (Wizard). */
  youtube: { title: string; description: string; tags: string[] } | null;
  youtubePath: string | null;
  /** What didn't work while the rest did. */
  warnings: string[];
};
export type PostProgress = {
  path: string;
  /** The step being done, like "Writing subtitles". */
  label: string;
  /** The whole editing, 0 to 100. */
  percent: number;
  /** The part of the step, like "Intro" (may be empty). */
  detail: string;
  /** All the steps planned, in order, and which one runs. */
  steps: string[];
  step: number;
  stepPercent: number;
  /** Time left, once Rekko can tell. */
  secondsLeft: number | null;
};
/** An editing is over: `path` is the recording, `target` the video it was making. */
export type PostDone = { path: string; target: string; result: Edited | null; error: string | null };
/** An editing that failed, or that Rekko closed (or crashed) before it was done. */
export type UnfinishedEdit = {
  target: string;
  request: { path: string; hardware: boolean };
  state: "waiting" | "running" | "failed" | "interrupted";
  /** Times it started. */
  attempts: number;
  error: string | null;
};
/** A recording saved at start after Rekko closed during it. */
export type Recovered = { path: string; durationMs: number; sizeBytes: number; video: boolean; editable: boolean; saved: boolean };
export type ModelStatus = { ready: boolean; downloading: boolean; supported: boolean };
export type ModelProgress = { done: number; total: number };
export type ModelDone = { ok: boolean; error: string | null };

export type Status = {
  state: "idle" | "starting" | "recording" | "ended";
  elapsed_ms: number;
  frames: number;
  dropped: number;
  size_bytes: number;
  width: number;
  height: number;
  path: string | null;
  error: string | null;
  notice: string | null;
  encoder: "gpu" | "cpu";
  mic_level: number;
  system_level: number;
  paused: boolean;
  /** The encoder is open: an armed recording can start its countdown. */
  ready: boolean;
};

export type Recording = {
  path: string;
  name: string;
  kind: "video" | "audio" | "screenshot";
  size_bytes: number;
  /** Seconds since the Unix epoch. */
  modified: number;
  duration_ms: number | null;
  /** Made from another recording by Studio (a YouTube video, a Short…). */
  made?: boolean;
};

/** A file Studio made from a recording. */
export type Made = {
  kind: "youtube" | "vertical" | "light" | "edited" | "thumbnail" | "short" | "chapters" | "text" | "subtitles";
  path: string;
  name: string;
  sizeBytes: number;
  modified: number;
};

/** What Studio shows of a recording. */
export type StudioInfo = {
  width: number;
  height: number;
  fps: number;
  durationMs: number;
  audio: boolean;
  /** Mouse and clicks were saved with it. */
  hasEvents: boolean;
  /** Words already heard (for this language and these custom words). */
  transcript: [number, number, string][][] | null;
  made: Made[];
  /** Chapter marks made while recording (ms). */
  chapters: number[];
  /** The camera bubble was in the video (Studio can make layouts from it). */
  camera: boolean;
  /** Layouts were switched while recording (they are in the picture already). */
  liveLayouts: boolean;
  /** "Redo" marks made while recording. */
  redos: number;
  /** The mouse was saved (for the cursor highlight). */
  hasMouse: boolean;
  /** Shortcuts were drawn into the picture while recording. */
  keysLive: boolean;
};

/** How the screen and the camera share the frame. */
export type Layout = "screen" | "camera" | "sideBySide";

/** A part of the sound made louder, quieter or silent (recording time). */
export type SoundRegion = { startMs: number; endMs: number; gainDb: number };
export type Sound = { gainDb: number; mono: boolean; enhance: boolean; regions: SoundRegion[] };

/** A picture or video put on the video track (recording time). */
export type Insert = { path: string; kind: "image" | "video"; startMs: number; lenMs: number; fromMs: number };

/** The recording's sound drawn for the audio track: 0 to 255 per slice, each side. */
export type Wave = { durationMs: number; stereo: boolean; left: number[]; right: number[]; peakDb: number };
export type Media = { kind: "image" | "video"; width: number; height: number; durationMs: number };
export type Hearing = { path: string; percent: number; detail: string };

export type StudioPlanArg = {
  trimStartMs: number;
  trimEndMs: number;
  removed: [number, number][];
  export: "youtube" | "vertical" | "light" | "original";
  music: string;
  musicVolume: number;
  layouts: [number, Layout][];
  chapters: number[] | null;
  inserts: Insert[];
  sound: Sound;
  finish?: { height: number; fps: number; boost: boolean } | null;
};

export type AppInfo = {
  version: string;
  capabilities?: { capture_supported: boolean; cursor_toggle: boolean; border_toggle: boolean };
  gpu_encoder?: GpuProbe;
  /** null while the formats are being checked. */
  formats?: FormatStatus[] | null;
};

/** Error thrown by backend commands. `gpuFailed` is set when the GPU encoder was at fault. */
export class ApiError extends Error {
  gpuFailed: boolean;
  constructor(message: string, gpuFailed = false) {
    super(message);
    this.gpuFailed = gpuFailed;
  }
}

function toApiError(e: unknown): ApiError {
  if (typeof e === "string") return new ApiError(e);
  if (e && typeof e === "object" && "message" in e) {
    const o = e as { message: unknown; gpu_failed?: unknown };
    return new ApiError(String(o.message), o.gpu_failed === true);
  }
  return new ApiError(JSON.stringify(e));
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toApiError(e);
  }
}

export const api = {
  appInfo: () => call<AppInfo>("app_info"),
  defaultDirs: () => call<DefaultDirs>("default_dirs"),
  /** Registers the shortcuts (null frees an action's keys). */
  setShortcuts: (shortcuts: Record<ShortcutAction, string | null>) => call<ShortcutsResult>("set_shortcuts", { shortcuts }),
  /** Shows or hides the notes window (hidden from recordings). */
  openNotes: () => call<void>("open_notes"),
  subtitleModelStatus: () => call<ModelStatus>("subtitle_model_status"),
  /** Downloads the speech model. Progress: "model-progress", then "model-done". */
  downloadSubtitleModel: () => call<void>("download_subtitle_model"),
  cancelModelDownload: () => call<void>("cancel_model_download"),
  /** Stops the editing after a recording; the recording stays as recorded. */
  /** Stops the editing of `path` (waiting or running), or the one running now. */
  cancelEditing: (path?: string) => call<void>("cancel_editing", { path: path ?? null }),
  /** Camera background: "off", "blur", or "silhouette" (the person alone). */
  setCameraBackground: (mode: "off" | "blur" | "silhouette") => call<void>("set_camera_background", { mode }),
  listCameras: () => call<CameraInfo[]>("list_cameras"),
  /** Shows the live camera bubble on screen, or hides it (null). */
  cameraBubble: (options: BubbleOptions | null) => call<void>("set_camera_bubble", { options }),
  /** Whole screen or window; `null` = the primary screen. */
  screenshot: (source: SourceSel | null, cursor: boolean, dir: string) => call<Shot>("take_screenshot", { source, cursor, dir }),
  /**
   * Dims every screen and lets the user drag out an area with the mouse, then
   * saves it. Resolves to null when the user cancels.
   */
  screenshotArea: (cursor: boolean, dir: string) => call<Shot | null>("take_screenshot_area", { cursor, dir }),
  /**
   * Dims every screen and lets the user drag out an area to record. Saves
   * nothing. Resolves to null when the user cancels.
   */
  selectArea: () => call<Omit<AreaSel, "kind"> | null>("select_area"),
  /** Opens the chosen inputs for the live meters (both false = close them). */
  setAudioPreview: (mic: boolean, system: boolean) => call<void>("set_audio_preview", { mic, system }),
  /** Current live levels: the recording's while recording, else the preview's. */
  audioLevels: () => call<Levels>("audio_levels"),
  listSources: () => call<Sources>("list_sources"),
  audioDevices: () => call<AudioDevices>("audio_devices"),
  start: (options: RecordOptions) => call<StartInfo>("start_recording", { options }),
  stop: () => call<Finished>("stop_recording"),
  status: () => call<Status>("recording_status"),
  pause: (paused: boolean) => call<void>("pause_recording", { paused }),
  discard: () => call<void>("discard_recording"),
  /** Counts down on the recorded screen, then starts writing an armed recording. */
  startCountdown: (seconds: number, source: SourceSel | null) => call<void>("start_countdown", { seconds, source }),
  cancelCountdown: () => call<void>("cancel_countdown"),
  listRecordings: (dirs: string[]) => call<Recording[]>("list_recordings", { dirs }),
  deleteRecordings: (paths: string[]) => call<void>("delete_recordings", { paths }),
  openPath: (path: string) => call<void>("open_path", { path }),
  /** Opens a page of the Rekko or Rekko Editor GitHub repository in the browser. */
  openUrl: (url: string) => call<void>("open_url", { url }),
  /** This PC's memory, video memory and processor (for the camera notice). */
  pcSpecs: () => call<PcSpecs>("pc_specs"),
  /** Where Rekko Editor is on this PC, or null. `picked`: the copy the user pointed to. */
  editorStatus: (picked: string | null) => call<string | null>("editor_status", { picked }),
  /** Opens `path` (or just the app) in Rekko Editor with these settings and the Studio projects kept here. Fails with "not installed". */
  openEditor: (path: string | null, picked: string | null, settings: unknown, projects: { path: string; project: unknown }[]) =>
    call<void>("open_editor", { path, picked, settings, projects }),
  /** Rekko's newest release on GitHub: its tag and download. */
  checkUpdate: () => call<Latest>("check_update"),
  /** Every version Rekko can be changed to, newest first (0.10.0 and later). */
  listReleases: () => call<Latest[]>("list_releases"),
  /** Downloads `latest` without installing it (fine during a recording). Progress: the "update-progress" event (percent). */
  downloadUpdate: (latest: Latest) => call<void>("download_update", { latest }),
  /** Installs the downloaded update; Rekko closes and starts again. Refused while a recording or an editing is in progress. */
  applyUpdate: () => call<void>("apply_update"),
  revealPath: (path: string) => call<void>("reveal_path", { path }),
  openLogFolder: () => call<void>("open_log_folder"),
  setExcludeFromCapture: (exclude: boolean) => call<boolean>("set_exclude_from_capture", { exclude }),
  /** What Studio shows of a recording. */
  studioInfo: (path: string, language: string, words: string) => call<StudioInfo>("studio_info", { path, language, words }),
  /** The words of a recording, by sentence (heard once, then kept). Progress: "studio-hearing". */
  studioTranscript: (path: string, effects: Effects) => call<[number, number, string][][]>("studio_transcript", { path, effects }),
  /** A picture of the recording at `atMs`, `width` wide (JPEG data URL). */
  studioFrame: (path: string, atMs: number, width: number) => call<string>("studio_frame", { path, atMs: Math.max(0, Math.round(atMs)), width }),
  /** Records `secs` of the microphone (its switch must be on) and cleans a copy up with `voice`. */
  micTest: async (secs: number, voice: VoiceSel) => {
    const t = await call<MicTest>("mic_test", { secs, voice });
    return { ...t, beforeUrl: convertFileSrc(t.before), afterUrl: convertFileSrc(t.after) };
  },
  /** The address Studio's player plays a recording from (MP4 only), or an error. */
  studioPlayUrl: async (path: string) => {
    await call<void>("studio_allow_play", { path });
    return convertFileSrc(path);
  },
  /** The recording's sound drawn for the audio track (worked out once, then kept). */
  studioWave: (path: string) => call<Wave>("studio_wave", { path }),
  /** What a picture or video for the video track is (an error if Rekko can't read it). */
  studioMedia: (path: string) => call<Media>("studio_media", { path }),
  /** A 1280 × 720 thumbnail from the picture at `atMs`; saved next to the recording when `save`. */
  studioThumbnail: (path: string, atMs: number, title: string, accent: string, save: boolean) =>
    call<{ path: string; preview: string }>("studio_thumbnail", { path, atMs: Math.max(0, Math.round(atMs)), title, accent, save }),
  /** Starts making a new video from a recording (the recording stays). Progress: "post-progress", then "post-done" for `path`. Returns the new video's path. */
  studioMake: (path: string, effects: Effects, plan: StudioPlanArg) => call<string>("studio_make", { path, effects, plan }),
  /** Editings that failed, or that Rekko closed before they were done. */
  unfinishedEdits: () => call<UnfinishedEdit[]>("unfinished_edits"),
  /** Starts an editing again (on the processor after a first try). Returns the recording it edits. */
  retryEdit: (target: string) => call<string>("retry_edit", { target }),
  /** Lets an unfinished editing go. */
  forgetEdit: (target: string) => call<void>("forget_edit", { target }),
  /** Saves what recordings cut short by Rekko closing or crashing hold, and lists them. */
  recoverRecordings: () => call<Recovered[]>("recover_recordings"),
  /** A picture of the intro (or outro) as these settings make it: a PNG data URL, or null when it has nothing to show. */
  cardPreview: (effects: Effects, outro: boolean) => call<string | null>("card_preview", { effects, outro }),
};

export function formatTimecode(ms: number) {
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const cs = Math.floor((ms % 1000) / 10);
  const p = (n: number) => n.toString().padStart(2, "0");
  return { main: h > 0 ? `${h}:${p(m)}:${p(s)}` : `${p(m)}:${p(s)}`, frac: p(cs) };
}

export function formatBytes(b: number) {
  if (b < 1024) return `${b} B`;
  const u = ["KB", "MB", "GB"];
  let v = b / 1024;
  let i = 0;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v < 10 ? 1 : 0)} ${u[i]}`;
}

export function fileName(path: string) {
  return path.split(/[\\/]/).pop() ?? path;
}

export function formatDate(secs: number) {
  const d = new Date(secs * 1000);
  const now = new Date();
  const time = d.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
  if (d.toDateString() === now.toDateString()) return `Today ${time}`;
  const y = new Date(now);
  y.setDate(now.getDate() - 1);
  if (d.toDateString() === y.toDateString()) return `Yesterday ${time}`;
  return d.toLocaleDateString(undefined, { day: "numeric", month: "short", year: d.getFullYear() === now.getFullYear() ? undefined : "numeric" });
}
