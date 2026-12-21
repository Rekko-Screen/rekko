import { For, Index, Show, createEffect, createMemo, createSelector, createSignal, on, onCleanup, onMount, type JSX } from "solid-js";
import { createStore } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import {
  api,
  ApiError,
  fileName,
  formatBytes,
  formatDate,
  formatTimecode,
  type AppInfo,
  type AreaSel,
  type AudioDevices,
  type AudioFormat,
  type BubbleOptions,
  type CameraInfo,
  type Edited,
  type Finished,
  type Hearing,
  type Made,
  type StudioInfo,
  type Layout,
  type Wave,
  type FormatStatus,
  type ModelStatus,
  type PostDone,
  type UnfinishedEdit,
  type PostProgress,
  type Latest,
  type Recording,
  type Resolution,
  type Shot,
  type SourceSel,
  type Sources,
  type PcSpecs,
  type Status,
  type VideoFormat,
} from "./api";
import { type Advice, adviceFor, listOf, needsMic } from "./advice.ts";
import { bubbleQueue } from "./bubbleQueue.ts";
import { cutRanges, moveTrim, skipTarget, ticks, timeAt, wordAt } from "./timeline.ts";
import {
  BIN_MAX,
  BIN_MIN,
  INSP_MAX,
  INSP_MIN,
  LAYOUT_KEY,
  type StudioLayout,
  dragAudio,
  dragWidth,
  dropKind,
  normalizeLayout,
  timeAtX,
} from "./studioLayout.ts";
import { ZOOM_MAX as TL_ZOOM_MAX, clampZoom, columns, scrollKeeping, stripCount, waveHeight, wavePeak } from "./wave.ts";
import {
  GAIN_MAX_DB,
  GAIN_MIN_DB,
  IMAGE_MS,
  LAYOUTS,
  MAX_INSERTS,
  MIN_PART_MS,
  MUTE_DB,
  addChapter,
  emptyProject,
  gainLabel,
  isEmptyProject,
  layoutAt,
  layoutSpans,
  moveInsert,
  normalizeProject,
  placeInsert,
  projectKey,
  removedOf,
  setLayout,
  setRegion,
  type Project,
} from "./project.ts";
import { LevelTrace, createLiveLevels } from "./LiveAudio";
import {
  AAC_MAX_KBPS,
  AUDIO_FORMATS,
  AUDIO_KBPS,
  COUNTDOWNS,
  DEFAULT_PREFS,
  PREFS_KEY,
  RESOLUTIONS,
  SHORTCUT_KEYS,
  SHORTCUT_NAMES,
  SHORTCUT_OF,
  SUBTITLE_LANGUAGES,
  SUBTITLE_WORDS_MAX,
  VIDEO_FORMATS,
  VIDEO_QUALITIES,
  ZOOM_MARKS,
  zoomAtAngle,
  zoomFill,
  WAIT_SPEEDS,
  ZOOM_MAX,
  ZOOM_MIN,
  ZOOM_STEP,
  zoomName,
  CARD_LOOKS,
  CARD_MOTIONS,
  END_SCREEN_MS,
  INTRO_MS,
  OUTRO_MS,
  effectsOf,
  hexColor,
  type CardLook,
  type CardMotion,
  activeShortcuts,
  editsAfterRecording,
  needsWords,
  studioPlan,
  type StudioPlan,
  applyPreset,
  keptMs,
  presetOf,
  studioRecordings,
  type StepKey,
  type StudioExport,
  type StudioPreset,
  type Word,
  areaLabel,
  availability,
  bubbleOptions,
  cameraInUse,
  cameraPosition,
  folderFor,
  formatProblem,
  isNewer,
  libraryFolders,
  launchPrefs,
  recordOptions,
  resetPrefs,
  resolutionLabel,
  resolutionHint,
  recordFinish,
  recordFinishPlan,
  cameraWeakPoints,
  resolutionTooBig,
  shortcutClash,
  usableFormat,
  videoKbps,
  screenshotSource,
  sourceExists,
  type Prefs,
  type ShortcutAction,
  type ShortcutKey,
  type ShotKind,
  type SubtitleLanguage,
  timeLeft,
  CURSOR_COLORS,
  CURSOR_STYLES,
  screenSizeLine,
  NOISE_STRENGTHS,
  STEADY_STRENGTHS,
  NOISE_NAMES,
  STEADY_NAMES,
  MIC_TEST_SECS,
  cleansVoice,
  micTestSummary,
  micTestVoice,
  type MicTestState,
} from "./model.ts";
import { allSelected, prune, selectAll, selectedPaths, toggle as toggleSelected } from "./selection.ts";
import { DEFAULT_SHORTCUTS, fromKeyPress } from "./shortcuts.ts";
import { tabKeyTarget, tabSlug } from "./tabs.ts";

/** Shown when the user turns the camera on and this PC is below what the camera asks for. */
const cameraNotice = (weak: string[]) => ({
  title: "The camera may not be smooth on this PC",
  body: `This PC has ${weak.length > 1 ? `${weak.slice(0, -1).join(", ")} and ${weak[weak.length - 1]}` : weak[0]}. The video may be less smooth with the camera on. You can still use it.`,
});

/** Where Rekko Editor, the editing add-on, is downloaded. */
const EDITOR_URL = "https://github.com/toscani-tenekeu/rekko-editor/releases/latest";
/** The copy of Rekko Editor the user pointed to, when it isn't where it installs itself. */
const EDITOR_PATH_KEY = "rekko.editor.path";
/** How Studio projects were kept here before Rekko Editor (see projectKey). */
const STUDIO_PREFIX = "rekko.studio.v1.";

const REPO_URL = "https://github.com/toscani-tenekeu/rekko";
const LICENSE_URL = `${REPO_URL}/blob/master/LICENSE`;

/** "counting" is the countdown before a recording starts (see the Countdown setting). */
type Phase = "idle" | "counting" | "starting" | "recording" | "stopping" | "restarting";

/** Restarting a take longer than this asks first. */
const RESTART_CONFIRM_MS = 60_000;

function loadPrefs(): Prefs {
  try {
    return launchPrefs(JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}"));
  } catch {
    return launchPrefs({});
  }
}

/** The last thing saved: a recording or a screenshot. */
type LastItem = { kind: "take"; take: Finished } | { kind: "shot"; shot: Shot };

/** The editing of one recording: running (a step and its percent), then done. */
type EditState =
  | { label: string; percent: number; detail?: string; steps?: string[]; step?: number; stepPercent?: number; secondsLeft?: number | null }
  | { done: true; result: Edited | null; error: string | null; target?: string };

/** The action of each shortcut setting. */
const ACTION_OF = Object.fromEntries(Object.entries(SHORTCUT_OF).map(([a, k]) => [k, a])) as Record<ShortcutKey, ShortcutAction>;

/** Where to switch on the feature a shortcut belongs to, when it is off. */
const SHORTCUT_NEEDS: Partial<Record<ShortcutKey, string>> = {
  drawShortcut: "Draw",
  notesShortcut: "Notes",
};

/* ---------- icons (1.6px strokes, 20px box) ---------- */

const Icon = (props: { children: JSX.Element }) => (
  <svg viewBox="0 0 20 20" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    {props.children}
  </svg>
);
const IconScreen = () => (
  <Icon>
    <rect x="2.5" y="3.5" width="15" height="10" rx="1.5" />
    <path d="M7 16.5h6M10 13.5v3" />
  </Icon>
);
const IconWindow = () => (
  <Icon>
    <rect x="2.5" y="3.5" width="15" height="13" rx="1.5" />
    <path d="M2.5 7h15" />
  </Icon>
);
const IconMic = () => (
  <Icon>
    <rect x="7.5" y="2.5" width="5" height="9" rx="2.5" />
    <path d="M4.5 9.5a5.5 5.5 0 0 0 11 0M10 15v2.5" />
  </Icon>
);
const IconSpeaker = () => (
  <Icon>
    <path d="M3.5 7.5h3l4-3.5v12l-4-3.5h-3z" />
    <path d="M13.5 7.2a3.5 3.5 0 0 1 0 5.6M15.6 5a6.5 6.5 0 0 1 0 10" />
  </Icon>
);
const IconCursor = () => (
  <Icon>
    <path d="M5 3.5l10 6-4.3 1.1L8.5 15z" />
  </Icon>
);
/** "Camera". */
const CameraTitle = () => <span class="title">Camera</span>;

const IconCamera = () => (
  <Icon>
    <rect x="2.5" y="5.5" width="10.5" height="9" rx="2" />
    <path d="M13 9l4.5-2.5v7L13 11" />
  </Icon>
);
const IconWave = () => (
  <Icon>
    <path d="M3 10h1.5M6.5 7v6M10 4v12M13.5 7v6M15.5 10H17" />
  </Icon>
);
const IconShot = () => (
  <Icon>
    <path d="M3 7V4.5a1 1 0 0 1 1-1h2.5M13.5 3.5H16a1 1 0 0 1 1 1V7M17 13v2.5a1 1 0 0 1-1 1h-2.5M6.5 16.5H4a1 1 0 0 1-1-1V13" />
    <circle cx="10" cy="10" r="2.5" />
  </Icon>
);
const IconGear = () => (
  <Icon>
    <path d="M3 6h8M15 6h2M3 14h2M9 14h8" />
    <circle cx="13" cy="6" r="2" />
    <circle cx="7" cy="14" r="2" />
  </Icon>
);
const IconBack = () => (
  <Icon>
    <path d="M12 4.5L6.5 10l5.5 5.5" />
  </Icon>
);
const IconFolder = () => (
  <Icon>
    <path d="M2.5 5.5a1 1 0 0 1 1-1h4l1.5 2h7.5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-13a1 1 0 0 1-1-1z" />
  </Icon>
);
const IconPlay = () => (
  <Icon>
    <path d="M6.5 4.5v11l9-5.5z" />
  </Icon>
);
const IconPause = () => (
  <Icon>
    <path d="M7.5 5v10M12.5 5v10" />
  </Icon>
);
const IconResume = () => (
  <Icon>
    <path d="M7 4.8v10.4l8.2-5.2z" />
  </Icon>
);
const IconRestart = () => (
  <Icon>
    <path d="M4.5 10a5.5 5.5 0 1 0 1.7-4" />
    <path d="M5.5 2.8v3.6h3.6" />
  </Icon>
);
const IconTrash = () => (
  <Icon>
    <path d="M3.5 5.5h13M8 5.5V4h4v1.5M5.2 5.5l.8 10.5h8l.8-10.5M8.5 8.5v5M11.5 8.5v5" />
  </Icon>
);
const IconList = () => (
  <Icon>
    <rect x="2.5" y="4" width="5" height="4" rx="1" />
    <rect x="2.5" y="12" width="5" height="4" rx="1" />
    <path d="M10.5 6h7M10.5 14h7" />
  </Icon>
);
const IconX = () => (
  <Icon>
    <path d="M5.5 5.5l9 9M14.5 5.5l-9 9" />
  </Icon>
);
const IconArea = () => (
  <Icon>
    <path d="M3 6.5v-2a1 1 0 0 1 1-1h2M9 3.5h2M14 3.5h2a1 1 0 0 1 1 1v2M17 9.5v1M3 9.5v1M3 13.5v2a1 1 0 0 0 1 1h2M9 16.5h2M14 16.5h2a1 1 0 0 0 1-1v-2" />
  </Icon>
);
const IconCheck = () => (
  <Icon>
    <path d="M4.5 10.5l3.5 3.5 7.5-8" />
  </Icon>
);
const IconDown = () => (
  <Icon>
    <path d="M6.5 8.5L10 12l3.5-3.5" />
  </Icon>
);
const IconDownload = () => (
  <Icon>
    <path d="M10 3v9.5M6.5 9L10 12.5 13.5 9M4 16.5h12" />
  </Icon>
);
/** The GitHub mark, drawn as an outline like the other icons. */
const IconGitHub = () => (
  <Icon>
    <g transform="translate(0.4 0.4) scale(0.8)" stroke-width="2">
      <path d="M9 19c-5 1.5-5-2.5-7-3m14 6v-3.87a3.37 3.37 0 0 0-.94-2.61c3.14-.35 6.44-1.54 6.44-7A5.44 5.44 0 0 0 20 4.77 5.07 5.07 0 0 0 19.91 1S18.73.65 16 2.48a13.38 13.38 0 0 0-7 0C6.27.65 5.09 1 5.09 1A5.07 5.07 0 0 0 5 4.77a5.44 5.44 0 0 0-1.5 3.78c0 5.42 3.3 6.61 6.44 7A3.37 3.37 0 0 0 9 18.13V22" />
    </g>
  </Icon>
);

/** A keyboard: the Shortcuts tab. */
const IconKeys = () => (
  <Icon>
    <rect x="2.5" y="5" width="15" height="10" rx="1.5" />
    <path d="M5.5 8h1M9.5 8h1M13.5 8h1M7 12h6" />
  </Icon>
);
/** A clapperboard: Studio. */
const IconClapper = () => (
  <Icon>
    <rect x="3" y="8" width="14" height="9" rx="1" />
    <path d="M3 8l1.2-4 12.3 2.4L16.5 8M7.5 4.6L8 8M11.8 5.4L12.3 8" />
  </Icon>
);
/** A toolbox: the live Tools tab. */
const IconTools = () => (
  <Icon>
    <rect x="2.5" y="7" width="15" height="9.5" rx="1" />
    <path d="M7 7V4.5h6V7M2.5 11h15M8.5 11v1.5h3V11" />
  </Icon>
);
/** Sliders: the Steps tab. */
const IconSliders = () => (
  <Icon>
    <path d="M4 5h12M4 10h12M4 15h12" />
    <circle cx="7" cy="5" r="1.6" />
    <circle cx="13" cy="10" r="1.6" />
    <circle cx="9" cy="15" r="1.6" />
  </Icon>
);
/** An arrow out of a box: making the video. */
const IconExport = () => (
  <Icon>
    <path d="M10 12.5V3M6.5 6.5L10 3l3.5 3.5" />
    <path d="M4 10v6.5h12V10" />
  </Icon>
);
/** Scissors: the Editing tab. */
const IconScissors = () => (
  <Icon>
    <circle cx="5.5" cy="6" r="2.5" />
    <circle cx="5.5" cy="14" r="2.5" />
    <path d="M7.6 7.4l9.4 7.1M7.6 12.6L17 5.5" />
  </Icon>
);
const IconSun = () => (
  <Icon>
    <circle cx="10" cy="10" r="3.2" />
    <path d="M10 2.5v1.6M10 15.9v1.6M2.5 10h1.6M15.9 10h1.6M4.7 4.7l1.1 1.1M14.2 14.2l1.1 1.1M4.7 15.3l1.1-1.1M14.2 5.8l1.1-1.1" />
  </Icon>
);
const IconMoon = () => (
  <Icon>
    <path d="M16 12.2A6.5 6.5 0 0 1 7.8 4a6.5 6.5 0 1 0 8.2 8.2z" />
  </Icon>
);
/** A sheet with lines: the notes window. */
const IconNotes = () => (
  <Icon>
    <rect x="4" y="2.5" width="12" height="15" rx="1.5" />
    <path d="M7 7h6M7 10h6M7 13h4" />
  </Icon>
);
/** An "i" in a circle: the About tab. */
const IconInfo = () => (
  <Icon>
    <circle cx="10" cy="10" r="7.5" />
    <path d="M10 9v5M10 6.2v.1" />
  </Icon>
);

/** A page of lines: the log file. */
const IconLog = () => (
  <Icon>
    <path d="M5.5 2.5h6l3.5 3.5v10a1 1 0 0 1-1 1h-8.5a1 1 0 0 1-1-1v-12.5a1 1 0 0 1 1-1z" />
    <path d="M11.5 2.5V6H15M7.5 10h5M7.5 13h5" />
  </Icon>
);

const IconMonitor = () => (
  <Icon>
    <rect x="2.5" y="3.5" width="15" height="10" rx="1.5" />
    <path d="M7 16.5h6M10 13.5v3M10 3.5v10" />
  </Icon>
);
const IconGauge = () => (
  <Icon>
    <path d="M3.2 14a7 7 0 1 1 13.6 0" />
    <path d="M10 13l3-4.5" />
    <circle cx="10" cy="13" r="1" />
  </Icon>
);
const IconTimer = () => (
  <Icon>
    <circle cx="10" cy="11" r="6" />
    <path d="M10 8v3l2 1.5M8 2.5h4" />
  </Icon>
);
const IconChip = () => (
  <Icon>
    <rect x="5" y="5" width="10" height="10" rx="1.5" />
    <path d="M8 2.5V5M12 2.5V5M8 15v2.5M12 15v2.5M2.5 8H5M2.5 12H5M15 8h2.5M15 12h2.5" />
  </Icon>
);
const IconEyeOff = () => (
  <Icon>
    <path d="M3 10s2.5-5 7-5 7 5 7 5-2.5 5-7 5-7-5-7-5z" />
    <circle cx="10" cy="10" r="2.2" />
    <path d="M3.5 3.5l13 13" />
  </Icon>
);
const IconFilm = () => (
  <Icon>
    <rect x="3" y="3.5" width="14" height="13" rx="1.5" />
    <path d="M6.5 3.5v13M13.5 3.5v13M3 7.5h3.5M3 12.5h3.5M13.5 7.5H17M13.5 12.5H17" />
  </Icon>
);
const IconMusic = () => (
  <Icon>
    <path d="M8 15.5V4.5l8.5-1.5v10.5" />
    <circle cx="6" cy="15.5" r="2" />
    <circle cx="14.5" cy="13.5" r="2" />
  </Icon>
);
const IconPalette = () => (
  <Icon>
    <path d="M10 3a7 7 0 1 0 0 14c1 0 1.5-.7 1.5-1.5 0-1.2-1-1.5-1-2.5 0-.8.7-1.5 1.5-1.5H14a3 3 0 0 0 3-3C17 5.5 14 3 10 3z" />
    <circle cx="6.5" cy="9" r=".8" />
    <circle cx="9" cy="6" r=".8" />
    <circle cx="13" cy="6.5" r=".8" />
  </Icon>
);
const IconFps = () => (
  <Icon>
    <path d="M3 13.5l3.5-4 3 2.5 4.5-6 3 3.5" />
  </Icon>
);
const IconResize = () => (
  <Icon>
    <path d="M11.5 3.5h5v5M8.5 16.5h-5v-5M16.5 3.5l-5 5M3.5 16.5l5-5" />
  </Icon>
);
const IconCorner = () => (
  <Icon>
    <rect x="3" y="3" width="14" height="14" rx="1.5" />
    <rect x="11" y="11" width="4" height="4" rx="1" />
  </Icon>
);
const IconPerson = () => (
  <Icon>
    <circle cx="10" cy="7" r="3" />
    <path d="M4 17.5c.6-3.3 3-5 6-5s5.4 1.7 6 5" />
  </Icon>
);
const IconPen = () => (
  <Icon>
    <path d="M13 3.5l3.5 3.5-9 9H4v-3.5z" />
    <path d="M11 5.5l3.5 3.5" />
  </Icon>
);
const IconLayout = () => (
  <Icon>
    <rect x="2.5" y="4" width="15" height="12" rx="1.5" />
    <path d="M11 4v12" />
  </Icon>
);
const IconFlag = () => (
  <Icon>
    <path d="M5 17.5V3.5M5 4h9l-2 3 2 3H5" />
  </Icon>
);
const IconUndo = () => (
  <Icon>
    <path d="M7 5.5L3.5 9 7 12.5" />
    <path d="M3.5 9H12a4.5 4.5 0 0 1 0 9h-2" />
  </Icon>
);
const IconZoom = () => (
  <Icon>
    <circle cx="8.5" cy="8.5" r="5" />
    <path d="M12.2 12.2l4.3 4.3M8.5 6.5v4M6.5 8.5h4" />
  </Icon>
);
const IconCaptions = () => (
  <Icon>
    <rect x="2.5" y="4" width="15" height="12" rx="2" />
    <path d="M9 8.5a2 2 0 1 0 0 3M15 8.5a2 2 0 1 0 0 3" />
  </Icon>
);
const IconPhone = () => (
  <Icon>
    <rect x="6" y="2.5" width="8" height="15" rx="1.8" />
    <path d="M9 15h2" />
  </Icon>
);
const IconRefresh = () => (
  <Icon>
    <path d="M16 6.5A6.5 6.5 0 0 0 4.3 7M4 13.5A6.5 6.5 0 0 0 15.7 13" />
    <path d="M16.5 3v3.8h-3.8M3.5 17v-3.8h3.8" />
  </Icon>
);
const IconScale = () => (
  <Icon>
    <path d="M10 3v14M6 17h8M4 6h12M4 6l-2 5a2.5 2.5 0 0 0 4 0zM16 6l-2 5a2.5 2.5 0 0 0 4 0z" />
  </Icon>
);

/* ---------- small controls ---------- */

function Switch(props: { checked: boolean; disabled?: boolean; label: string; onChange: (v: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      class="switch"
      aria-checked={props.checked}
      aria-label={props.label}
      disabled={props.disabled}
      onClick={() => props.onChange(!props.checked)}
    />
  );
}

/**
 * One settings line: icon, name, then its control on the right. Details live
 * in the name's tooltip (`hint`); `status` is a short line under it, only for
 * what needs attention.
 */
/** Zoom strength: a slider with named marks under it. */
function ZoomSlider(props: { value: number; onChange: (v: number) => void }) {
  const pos = (v: number) => `${((v - ZOOM_MIN) / (ZOOM_MAX - ZOOM_MIN)) * 100}%`;
  return (
    <div class="zoom-slider">
      <div class="zoom-head">
        <span class="zoom-name">{zoomName(props.value)}</span>
        <span class="zoom-value">{props.value}×</span>
      </div>
      <input
        type="range"
        min={ZOOM_MIN}
        max={ZOOM_MAX}
        step={ZOOM_STEP}
        value={props.value}
        aria-label="Zoom level"
        aria-valuetext={`${zoomName(props.value)}, ${props.value}×`}
        style={{ "--fill": pos(props.value) }}
        onInput={(e) => props.onChange(Number(e.currentTarget.value))}
      />
      <div class="zoom-marks">
        <For each={ZOOM_MARKS}>
          {(m) => (
            <button
              type="button"
              class="zoom-mark"
              classList={{ on: Math.abs(props.value - m.value) < 1e-6 }}
              style={{ left: pos(m.value) }}
              onClick={() => props.onChange(m.value)}
            >
              {m.label}
            </button>
          )}
        </For>
      </div>
    </div>
  );
}

/** Zoom strength as a circle that fills up: empty at the lowest zoom, full at Max. Drag around it, click it, or use the arrow keys. */
function ZoomDial(props: { value: number; onChange: (v: number) => void }) {
  const R = 34;
  const C = 2 * Math.PI * R;
  let svg: SVGSVGElement | undefined;
  let dragging = false;
  const pick = (e: PointerEvent) => {
    if (!svg) return;
    const b = svg.getBoundingClientRect();
    const v = zoomAtAngle(e.clientX - (b.left + b.width / 2), e.clientY - (b.top + b.height / 2), props.value);
    if (v !== props.value) props.onChange(v);
  };
  const step = (d: number) => props.onChange(Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, Math.round((props.value + d) / ZOOM_STEP) * ZOOM_STEP)));
  const knob = () => {
    const a = zoomFill(props.value) * 2 * Math.PI;
    return { x: 45 + R * Math.sin(a), y: 45 - R * Math.cos(a) };
  };
  return (
    <div class="zoom-dial">
      <svg
        ref={svg}
        viewBox="0 0 90 90"
        width="90"
        height="90"
        role="slider"
        tabIndex={0}
        aria-label="Zoom level"
        aria-valuemin={ZOOM_MIN}
        aria-valuemax={ZOOM_MAX}
        aria-valuenow={props.value}
        aria-valuetext={`${zoomName(props.value)}, ${props.value}×`}
        onPointerDown={(e) => {
          dragging = true;
          e.currentTarget.setPointerCapture(e.pointerId);
          pick(e);
        }}
        onPointerMove={(e) => dragging && pick(e)}
        onPointerUp={() => (dragging = false)}
        onPointerCancel={() => (dragging = false)}
        onKeyDown={(e) => {
          if (e.key === "ArrowRight" || e.key === "ArrowUp") step(ZOOM_STEP);
          else if (e.key === "ArrowLeft" || e.key === "ArrowDown") step(-ZOOM_STEP);
          else if (e.key === "Home") props.onChange(ZOOM_MIN);
          else if (e.key === "End") props.onChange(ZOOM_MAX);
          else return;
          e.preventDefault();
        }}
      >
        <circle class="zoom-dial-track" cx="45" cy="45" r={R} />
        <circle
          class="zoom-dial-fill"
          cx="45"
          cy="45"
          r={R}
          stroke-dasharray={`${zoomFill(props.value) * C} ${C}`}
          transform="rotate(-90 45 45)"
        />
        <circle class="zoom-dial-knob" cx={knob().x} cy={knob().y} r="6" />
        <text class="zoom-dial-value" x="45" y="44" text-anchor="middle">
          {props.value}×
        </text>
        <text class="zoom-dial-name" x="45" y="58" text-anchor="middle">
          {zoomName(props.value)}
        </text>
      </svg>
      <div class="zoom-dial-marks">
        <button type="button" class="zoom-mark" classList={{ on: props.value === ZOOM_MIN }} onClick={() => props.onChange(ZOOM_MIN)}>
          Lowest
        </button>
        <For each={ZOOM_MARKS}>
          {(m) => (
            <button type="button" class="zoom-mark" classList={{ on: Math.abs(props.value - m.value) < 1e-6 }} onClick={() => props.onChange(m.value)}>
              {m.label}
            </button>
          )}
        </For>
      </div>
    </div>
  );
}

function Line(props: { icon?: JSX.Element; label: string; hint?: string; kbd?: string; status?: string | null; bad?: boolean; stack?: boolean; children?: JSX.Element }) {
  return (
    <div class="line" classList={{ stack: props.stack }}>
      <span class="line-head" title={props.hint}>
        <Show when={props.icon}>
          <span class="line-ic">{props.icon}</span>
        </Show>
        <span class="line-name">
          {props.label}
          <Show when={props.kbd}>
            <kbd>{props.kbd}</kbd>
          </Show>
        </span>
      </span>
      <div class="line-ctl">{props.children}</div>
      <Show when={props.status}>
        <small class="line-status" classList={{ bad: props.bad }}>
          {props.status}
        </small>
      </Show>
    </div>
  );
}

/** A box of settings lines. */
function Card(props: { title?: string; children: JSX.Element }) {
  return (
    <div class="card">
      <Show when={props.title}>
        <span class="card-title">{props.title}</span>
      </Show>
      {props.children}
    </div>
  );
}

/** A settings line with a switch. */
function ToggleRow(props: { label: string; note?: string; status?: string | null; kbd?: string; checked: boolean; disabled?: boolean; icon?: JSX.Element; onChange: (v: boolean) => void }) {
  return (
    <Line icon={props.icon} label={props.label} hint={props.note} kbd={props.kbd} status={props.status}>
      <Switch label={props.label} checked={props.checked} disabled={props.disabled} onChange={props.onChange} />
    </Line>
  );
}

function Choice<T extends string | number>(props: {
  value: T;
  options: { value: T; label: string; title?: string; icon?: JSX.Element }[];
  disabled?: boolean;
  label: string;
  onChange: (v: T) => void;
}) {
  return (
    <div class="choice" role="radiogroup" aria-label={props.label}>
      <For each={props.options}>
        {(o) => (
          <button
            type="button"
            role="radio"
            aria-checked={props.value === o.value}
            aria-label={o.title}
            title={o.title}
            classList={{ on: props.value === o.value }}
            disabled={props.disabled}
            onClick={() => props.onChange(o.value)}
          >
            {o.icon}
            <span>{o.label}</span>
          </button>
        )}
      </For>
    </div>
  );
}

/** A box that records the next key combination pressed in it. */
function ShortcutField(props: {
  label: string;
  value: string;
  error: string | null;
  onCapture: (active: boolean) => void;
  /** Returns an error when the new shortcut can't be used. */
  onChange: (v: string) => string | null;
  onReset: () => void;
  isDefault: boolean;
}) {
  const [active, setActive] = createSignal(false);
  const [preview, setPreview] = createSignal("");
  const [err, setErr] = createSignal<string | null>(null);
  const begin = () => {
    if (active()) return;
    setErr(null);
    setPreview("");
    setActive(true);
    props.onCapture(true);
  };
  const end = () => {
    if (!active()) return;
    setActive(false);
    props.onCapture(false);
  };
  const handle = (e: KeyboardEvent) => {
    if (!active()) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.type === "keydown" && e.code === "Escape" && !e.ctrlKey && !e.altKey && !e.shiftKey) return end();
    const r = fromKeyPress(e);
    if ("pending" in r) setPreview(r.pending);
    else if ("error" in r) setErr(r.error);
    else {
      setErr(props.onChange(r.done));
      end();
    }
  };
  // Windows only reports Print Screen when it is released.
  const printScreen = (e: KeyboardEvent) => {
    if (e.code === "PrintScreen") handle(e);
  };
  onCleanup(end);
  return (
    <div class="key-row">
      <span class="key-label">{props.label}</span>
      <button
        type="button"
        class="key-field"
        classList={{ active: active(), bad: !!(err() ?? props.error) }}
        aria-label={`${props.label} shortcut: ${props.value}. Click, then press new keys.`}
        onClick={begin}
        onBlur={end}
        onKeyDown={handle}
        onKeyUp={printScreen}
      >
        {active() ? preview() || "Press keys…" : props.value}
      </button>
      <button
        type="button"
        class="icon-btn key-reset"
        disabled={props.isDefault}
        title="Reset to the default shortcut"
        aria-label={`Reset the ${props.label} shortcut to the default`}
        onClick={props.onReset}
      >
        <IconRestart />
      </button>
      <Show when={err() ?? props.error}>
        <small class="note bad key-error">{err() ?? props.error}</small>
      </Show>
    </div>
  );
}

/** The Settings tabs, in order. Each names one Section. */
const SETTINGS_TABS = ["Recording", "Audio", "Camera", "Tools", "Shortcuts", "Save to", "About"];
/** Each tab shows only its icon; the title is its tooltip and accessible name. */
const TAB_ICONS: Record<string, () => JSX.Element> = {
  Recording: IconScreen,
  Audio: IconMic,
  Camera: IconCamera,
  Tools: IconTools,
  Shortcuts: IconKeys,
  "Save to": IconFolder,
  About: IconInfo,
};
/** Names of the card looks and motions in Settings. */
const LOOK_NAMES: Record<CardLook, string> = { minimal: "Plain", bold: "Bold", gradient: "Gradient", video: "Video" };
const MOTION_NAMES: Record<CardMotion, string> = { rise: "Rise", fade: "Fade", zoom: "Zoom", slide: "Slide", type: "Typewriter" };
/** The open Settings tab; kept for the whole session. */
const [settingsTab, setSettingsTab] = createSignal(SETTINGS_TABS[0]);

/** The tab bar above the settings: one tab per Section. */
function SettingsTabs(props: { tabs: string[] }) {
  let list: HTMLDivElement | undefined;
  const tabs = () => Array.from(list?.querySelectorAll<HTMLButtonElement>("[role=tab]") ?? []);
  const pick = (i: number) => setSettingsTab(props.tabs[i]);
  const onKey = (e: KeyboardEvent) => {
    const next = tabKeyTarget(e.key, props.tabs.indexOf(settingsTab()), props.tabs.length);
    if (next === null) return;
    e.preventDefault();
    pick(next);
    tabs()[next]?.focus();
  };
  return (
    <div class="tabs" role="tablist" aria-label="Settings" ref={list} onKeyDown={onKey}>
      <For each={props.tabs}>
        {(t, i) => (
          <button
            type="button"
            role="tab"
            id={`settings-tab-${tabSlug(t)}`}
            aria-selected={settingsTab() === t}
            aria-controls={`settings-panel-${tabSlug(t)}`}
            tabindex={settingsTab() === t ? 0 : -1}
            classList={{ on: settingsTab() === t }}
            title={t}
            aria-label={t}
            onClick={() => pick(i())}
          >
            <Dynamic component={TAB_ICONS[t]} />
            <span class="tab-name">{t}</span>
          </button>
        )}
      </For>
    </div>
  );
}

/** A group of settings: the panel of its Settings tab, shown while that tab is open. */
function Section(props: { title: string; children: JSX.Element }) {
  const slug = () => tabSlug(props.title);
  return (
    <section
      class="section"
      role="tabpanel"
      id={`settings-panel-${slug()}`}
      aria-labelledby={`settings-tab-${slug()}`}
      hidden={settingsTab() !== props.title}
    >
      {props.children}
    </section>
  );
}

/** The screenshot button's menu: the whole screen (or window), or an area. */
function ShotMenu(props: { window: boolean; shortcut: string; shortcutTakes: ShotKind; onPick: (kind: ShotKind) => void; onClose: () => void }) {
  let menu: HTMLDivElement | undefined;
  const items = () => Array.from(menu?.querySelectorAll<HTMLButtonElement>("[role=menuitem]") ?? []);
  onMount(() => items()[0]?.focus());
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      props.onClose();
      menu?.parentElement?.querySelector<HTMLElement>("[aria-haspopup]")?.focus();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const list = items();
      const i = list.indexOf(document.activeElement as HTMLButtonElement);
      list[(i + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length]?.focus();
    }
  };
  const onPointer = (e: PointerEvent) => {
    if (menu && !menu.parentElement?.contains(e.target as Node)) props.onClose();
  };
  window.addEventListener("keydown", onKey);
  window.addEventListener("pointerdown", onPointer);
  onCleanup(() => {
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("pointerdown", onPointer);
  });
  const item = (kind: ShotKind, label: string, icon: JSX.Element) => (
    <button type="button" role="menuitem" onClick={() => props.onPick(kind)}>
      {icon}
      <span>{label}</span>
      <Show when={props.shortcutTakes === kind}>
        <kbd>{props.shortcut}</kbd>
      </Show>
    </button>
  );
  return (
    <div class="menu" role="menu" aria-label="Screenshot" ref={menu}>
      {item("full", props.window ? "Whole window" : "Full screen", props.window ? <IconWindow /> : <IconScreen />)}
      {item("area", "Select area", <IconArea />)}
    </div>
  );
}

/** The library's folder button menu: open the videos, audio or images folder. */
function FolderMenu(props: { dirs: { video: string; audio: string; screenshot: string }; onPick: (dir: string) => void; onClose: () => void }) {
  let menu: HTMLDivElement | undefined;
  const items = () => Array.from(menu?.querySelectorAll<HTMLButtonElement>("[role=menuitem]:not(:disabled)") ?? []);
  onMount(() => items()[0]?.focus());
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      props.onClose();
      menu?.parentElement?.querySelector<HTMLElement>("[aria-haspopup]")?.focus();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const list = items();
      const i = list.indexOf(document.activeElement as HTMLButtonElement);
      list[(i + (e.key === "ArrowDown" ? 1 : list.length - 1)) % list.length]?.focus();
    }
  };
  const onPointer = (e: PointerEvent) => {
    if (menu && !menu.parentElement?.contains(e.target as Node)) props.onClose();
  };
  window.addEventListener("keydown", onKey);
  window.addEventListener("pointerdown", onPointer);
  onCleanup(() => {
    window.removeEventListener("keydown", onKey);
    window.removeEventListener("pointerdown", onPointer);
  });
  const item = (dir: string, label: string, icon: JSX.Element) => (
    <button type="button" role="menuitem" title={dir || undefined} disabled={!dir} onClick={() => props.onPick(dir)}>
      {icon}
      <span>{label}</span>
    </button>
  );
  return (
    <div class="menu down" role="menu" aria-label="Open folder" ref={menu}>
      {item(props.dirs.video, "Videos", <IconFilm />)}
      {item(props.dirs.audio, "Audio", <IconMic />)}
      {item(props.dirs.screenshot, "Images", <IconShot />)}
    </div>
  );
}

type ConfirmReq = {
  title: string;
  body?: string;
  ok: string;
  danger?: boolean;
  /** A message with only an OK button, no Cancel. */
  alert?: boolean;
  /** Label of the button that says no (Cancel by default). */
  cancel?: string;
  resolve: (ok: boolean) => void;
};

function ConfirmDialog(props: { req: ConfirmReq }) {
  let okBtn: HTMLButtonElement | undefined;
  const done = (ok: boolean) => props.req.resolve(ok);
  onMount(() => okBtn?.focus());
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      done(false);
    }
  };
  window.addEventListener("keydown", onKey);
  onCleanup(() => window.removeEventListener("keydown", onKey));
  return (
    <div class="scrim" onClick={(e) => e.target === e.currentTarget && done(false)}>
      <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="dlg-title">
        <h2 id="dlg-title">{props.req.title}</h2>
        <Show when={props.req.body}>
          <p>{props.req.body}</p>
        </Show>
        <div class="dialog-actions">
          <Show when={!props.req.alert}>
            <button type="button" class="btn" onClick={() => done(false)}>
              {props.req.cancel ?? "Cancel"}
            </button>
          </Show>
          <button type="button" class="btn" classList={{ danger: props.req.danger, primary: !props.req.danger }} ref={okBtn} onClick={() => done(true)}>
            {props.req.ok}
          </button>
        </div>
      </div>
    </div>
  );
}

/** The steps of one editing: done, running (with its part and percent) and to come. */
function EditSteps(props: {
  name: string;
  st: Exclude<EditState, { done: true }>;
  onClose: () => void;
  onStop: () => void;
}) {
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      props.onClose();
    }
  };
  window.addEventListener("keydown", onKey);
  onCleanup(() => window.removeEventListener("keydown", onKey));
  const steps = () => (props.st.steps?.length ? props.st.steps : [props.st.label]);
  const now = () => props.st.step ?? 0;
  return (
    <div class="scrim" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
      <div class="dialog edit-steps" role="dialog" aria-modal="true" aria-labelledby="steps-title">
        <h2 id="steps-title">Editing {props.name}</h2>
        <p>
          {props.st.percent}% done
          <Show when={timeLeft(props.st.secondsLeft)}> · {timeLeft(props.st.secondsLeft)}</Show>
        </p>
        <div class="edit-bar">
          <span style={{ width: `${props.st.percent}%` }} />
        </div>
        <ol class="step-list">
          <For each={steps()}>
            {(name, i) => (
              <li classList={{ done: i() < now(), now: i() === now() }}>
                <span class="step-mark">{i() < now() ? <IconCheck /> : i() + 1}</span>
                <span class="step-name">
                  {name}
                  <Show when={i() === now() && props.st.detail}>
                    <small class="note"> · {props.st.detail}</small>
                  </Show>
                </span>
                <span class="step-pct">{i() < now() ? "Done" : i() === now() ? `${props.st.stepPercent ?? props.st.percent}%` : "Waiting"}</span>
              </li>
            )}
          </For>
        </ol>
        <div class="dialog-actions">
          <button type="button" class="btn danger" onClick={() => props.onStop()}>
            Stop editing
          </button>
          <button type="button" class="btn primary" onClick={() => props.onClose()}>
            Close
          </button>
        </div>
      </div>
    </div>
  );
}

/** A file format picker; formats this PC can't write are greyed out with the reason. */
function FormatField<T extends VideoFormat | AudioFormat>(props: {
  label: string;
  icon?: JSX.Element;
  formats: readonly { id: T; label: string; note: string }[];
  value: T;
  fallback: T;
  status: FormatStatus[] | null | undefined;
  onChange: (v: T) => void;
}) {
  const problem = () => formatProblem(props.value, props.status);
  const fallbackLabel = () => props.formats.find((f) => f.id === props.fallback)?.label ?? props.fallback;
  return (
    <Line
      icon={props.icon}
      label={props.label}
      hint={props.formats.find((f) => f.id === props.value)?.note}
      status={problem() ? `${problem()} Rekko records ${fallbackLabel()} instead.` : props.status === null ? "Checking which formats work on this PC…" : null}
      bad={!!problem()}
    >
      <label class="select">
        <select aria-label={props.label} value={props.value} onChange={(e) => props.onChange(e.currentTarget.value as T)}>
          <For each={props.formats}>
            {(f) => {
              const why = () => formatProblem(f.id, props.status);
              return (
                <option value={f.id} disabled={!!why() && f.id !== props.value} title={why() ?? f.note}>
                  {why() ? `${f.label} (not available)` : f.label}
                </option>
              );
            }}
          </For>
        </select>
      </label>
    </Line>
  );
}

/* ---------- Studio ---------- */

/** Names of what Studio makes. */
const EXPORT_CHOICES: { value: StudioExport; label: string; title: string }[] = [
  { value: "youtube", label: "YouTube", title: "Up to 1080p, sharp for YouTube" },
  { value: "vertical", label: "Short", title: "Vertical 9:16 for Shorts, Reels and TikTok, following the mouse" },
  { value: "light", label: "Light", title: "720p and small, to send on WhatsApp" },
  { value: "original", label: "Original", title: "The recording's own size and quality" },
];
const PRESET_INFO: { id: StudioPreset; label: string; about: string }[] = [
  { id: "youtube", label: "YouTube tutorial", about: "Silences and ums cut, smart zooms, subtitles, chapters and the YouTube text." },
  { id: "short", label: "Short", about: "Vertical, silences and ums cut, big subtitles." },
  { id: "raw", label: "Raw", about: "Only what you cut by hand, at the recording's quality." },
];
const MADE_NAMES: Record<Made["kind"], string> = {
  youtube: "YouTube video",
  vertical: "Vertical Short",
  light: "Light video",
  edited: "Edited video",
  thumbnail: "Thumbnail",
  short: "Best moment Short",
  chapters: "Chapters",
  text: "YouTube text",
  subtitles: "Subtitles",
};

type StudioProps = {
  prefs: Prefs;
  save: <K extends keyof Prefs>(k: K, v: Prefs[K]) => void;
  setMany: (changes: Partial<Prefs>) => void;
  edits: Record<string, EditState>;
  model: { ready: boolean; supported: boolean; downloading: boolean };
  modelNote: string | null;
  needModel: (on: boolean) => void;
  stepsPanel: () => JSX.Element;
  introPanel: () => JSX.Element;
  editResult: (done: { result: Edited | null; error: string | null }) => JSX.Element;
  onStarted: (path: string) => void;
  openEdit: (path: string) => void;
  stopEdit: (path: string) => void;
  onError: (msg: string) => void;
  flash: (msg: string) => void;
  /** A recording to open right away (from a recording just made). */
  open: string | null;
  onOpened: () => void;
};

const IconSkipBack = () => (
  <Icon>
    <path d="M5 4.5v11M15 4.5v11l-8-5.5z" />
  </Icon>
);
const IconSkipFwd = () => (
  <Icon>
    <path d="M15 4.5v11M5 4.5v11l8-5.5z" />
  </Icon>
);
const IconPlus = () => (
  <Icon>
    <path d="M10 4.5v11M4.5 10h11" />
  </Icon>
);
const IconMinus = () => (
  <Icon>
    <path d="M4.5 10h11" />
  </Icon>
);
const IconImage = () => (
  <Icon>
    <rect x="2.5" y="4" width="15" height="12" rx="1.5" />
    <path d="M2.5 13l4-4 3.5 3.5 2.5-2.5 5 5" />
  </Icon>
);
const IconStart = () => (
  <Icon>
    <path d="M6 4v12M6 4h5M6 16h5" />
  </Icon>
);
const IconEnd = () => (
  <Icon>
    <path d="M14 4v12M14 4H9M14 16H9" />
  </Icon>
);

type StudioTab = "steps" | "video" | "audio" | "words" | "thumb" | "files";
const STUDIO_TABS: { id: StudioTab; label: string; icon: () => JSX.Element }[] = [
  { id: "steps", label: "Auto", icon: IconSliders },
  { id: "video", label: "Video", icon: IconFilm },
  { id: "audio", label: "Audio", icon: IconWave },
  { id: "words", label: "Words", icon: IconCaptions },
  { id: "thumb", label: "Thumbnail", icon: IconImage },
  { id: "files", label: "Files", icon: IconFolder },
];
/** A part picked on a track by dragging across it. */
type Range = { track: "video" | "audio"; a: number; b: number };
/** The thing picked on the timeline, which Delete removes. */
type Picked = { kind: "insert" | "region" | "chapter"; i: number } | null;
/** Linear volume of a gain in dB (silence at the mute level). */
const undb = (db: number) => (db <= MUTE_DB ? 0 : Math.pow(10, db / 20));

function StudioView(props: StudioProps) {
  const p = () => props.prefs;
  const [recs, setRecs] = createSignal<Recording[] | null>(null);
  const [sel, setSel] = createSignal<string | null>(null);
  const [info, setInfo] = createSignal<StudioInfo | null>(null);
  const [loading, setLoading] = createSignal(false);
  const [project, setProject] = createSignal<Project>(emptyProject());
  const [at, setAt] = createSignal(0);
  const [wave, setWave] = createSignal<Wave | null>(null);
  const [waveNote, setWaveNote] = createSignal<string | null>(null);
  const [range, setRange] = createSignal<Range | null>(null);
  const [picked, setPicked] = createSignal<Picked>(null);
  const [picture, setPicture] = createSignal<string | null>(null);
  const [words, setWords] = createSignal<Word[][] | null>(null);
  const [hearing, setHearing] = createSignal<{ percent: number; detail: string } | null>(null);
  const [lastWord, setLastWord] = createSignal<[number, number] | null>(null);
  const [more, setMore] = createSignal<"steps" | "intro" | null>(null);
  const [thumbTitle, setThumbTitle] = createSignal("");
  const [thumb, setThumb] = createSignal<string | null>(null);
  const [thumbBusy, setThumbBusy] = createSignal(false);
  const [starting, setStarting] = createSignal(false);
  const [tab, setTab] = createSignal<StudioTab>("steps");
  // The player: a real video when the recording plays here, pictures otherwise.
  const [src, setSrc] = createSignal<string | null>(null);
  const [videoReady, setVideoReady] = createSignal(false);
  const [playing, setPlaying] = createSignal(false);
  const [strip, setStrip] = createSignal<(string | null)[]>([]);
  const [zoom, setZoom] = createSignal(1);
  const [tlWidth, setTlWidth] = createSignal(600);
  const [scrollX, setScrollX] = createSignal(0);
  /** Sizes the user dragged: the recordings, the tabs and the audio track. */
  const [sizes, setSizes] = createSignal<Partial<StudioLayout>>(
    (() => {
      try {
        return normalizeLayout(JSON.parse(localStorage.getItem(LAYOUT_KEY) ?? "null"));
      } catch {
        return {};
      }
    })(),
  );
  const saveSizes = (l: Partial<StudioLayout>) => {
    setSizes(l);
    localStorage.setItem(LAYOUT_KEY, JSON.stringify(l));
  };
  /** Where a file being dragged over the timeline would land. */
  const [dropAt, setDropAt] = createSignal<{ lane: "video" | "music"; ms: number } | null>(null);
  let viewerEl: HTMLElement | undefined;
  let binEl: HTMLElement | undefined;
  let inspEl: HTMLElement | undefined;
  let video: HTMLVideoElement | undefined;
  let tlScroll: HTMLDivElement | undefined;
  let tlInner: HTMLDivElement | undefined;
  let transcriptBox: HTMLDivElement | undefined;
  let lastTick = 0;
  let raf = 0;

  const dur = () => info()?.durationMs ?? 0;
  const change = (f: (p: Project) => Partial<Project>) => setProject((p) => ({ ...p, ...f(p) }));
  const trim = createMemo<[number, number]>(() => (project().trim[1] > 0 ? project().trim : [0, dur()]));
  const setTrim = (t: [number, number]) => change(() => ({ trim: t[0] <= 0 && t[1] >= dur() ? [0, 0] : t }));
  const struck = createMemo(() => new Set(project().struck));
  const setStruck = (k: Set<string>) => change(() => ({ struck: [...k] }));
  const chapters = () => project().chapters ?? info()?.chapters ?? [];
  const preset = () => presetOf(p());
  const canPlay = () => !!src() && videoReady();

  async function loadList() {
    const dirs = libraryFolders(p());
    const all = dirs.length ? await api.listRecordings(dirs).catch(() => [] as Recording[]) : [];
    setRecs(studioRecordings(all));
  }

  function stopPlayer() {
    cancelAnimationFrame(raf);
    video?.pause();
    setPlaying(false);
  }

  async function openRec(path: string) {
    stopPlayer();
    setSel(path);
    setInfo(null);
    setWords(null);
    setProject(emptyProject());
    setWave(null);
    setWaveNote(null);
    setRange(null);
    setPicked(null);
    setLastWord(null);
    setThumb(null);
    setPicture(null);
    setSrc(null);
    setVideoReady(false);
    setStrip([]);
    setZoom(1);
    setScrollX(0);
    setThumbTitle(p().introTitle);
    setLoading(true);
    try {
      const i = await api.studioInfo(path, p().subtitleLanguage, p().subtitleWords);
      if (sel() !== path) return;
      setInfo(i);
      let saved: unknown = null;
      try {
        saved = JSON.parse(localStorage.getItem(projectKey(path)) ?? "null");
      } catch {
        saved = null;
      }
      setProject(normalizeProject(saved, i.durationMs));
      setAt(0);
      lastTick = 0;
      setWords(i.transcript);
      api
        .studioPlayUrl(path)
        .then((url) => sel() === path && setSrc(url))
        .catch(() => {});
      void loadStrip(path, i.durationMs);
      if (i.audio)
        api
          .studioWave(path)
          .then((w) => sel() === path && setWave(w))
          .catch((e) => sel() === path && setWaveNote((e as Error).message));
      else setWaveNote("This recording has no sound.");
    } catch (e) {
      props.onError((e as Error).message);
      setSel(null);
    } finally {
      setLoading(false);
    }
  }

  /** The small pictures along the timeline, one after the other (more as it stretches). */
  let stripRun = 0;
  async function loadStrip(path: string, ms: number) {
    const run = ++stripRun;
    const n = stripCount(zoom());
    const old = strip();
    // Until each new picture comes, the nearest one already there shows.
    const out: (string | null)[] = Array.from({ length: n }, (_, k) => (old.length ? old[Math.min(old.length - 1, Math.floor((k * old.length) / n))] : null));
    setStrip([...out]);
    for (let k = 0; k < n; k++) {
      const url = await api.studioFrame(path, ((k + 0.5) * ms) / n, 160).catch(() => null);
      if (sel() !== path || run !== stripRun) return;
      if (url) out[k] = url;
      setStrip([...out]);
    }
  }

  async function refreshInfo() {
    const path = sel();
    if (!path) return;
    const i = await api.studioInfo(path, p().subtitleLanguage, p().subtitleWords).catch(() => null);
    if (i && sel() === path) setInfo(i);
  }

  function closeRec() {
    stopPlayer();
    setSel(null);
    void loadList();
  }

  onMount(() => {
    void loadList();
    if (props.open) {
      void openRec(props.open);
      props.onOpened();
    }
  });
  createEffect(
    on(
      () => props.open,
      (o) => {
        if (o) {
          void openRec(o);
          props.onOpened();
        }
      },
      { defer: true },
    ),
  );

  // What is done to a recording is kept with it until next time.
  let saveTimer: number | undefined;
  createEffect(
    on(project, (pr) => {
      const path = sel();
      window.clearTimeout(saveTimer);
      if (!path || !info()) return;
      saveTimer = window.setTimeout(() => {
        try {
          if (isEmptyProject(pr)) localStorage.removeItem(projectKey(path));
          else localStorage.setItem(projectKey(path), JSON.stringify(pr));
        } catch {
          // A full storage only loses the edits of next time.
        }
      }, 300);
    }),
  );
  onCleanup(() => window.clearTimeout(saveTimer));

  // Without the player, the picture at the playhead, fetched shortly after it stops moving.
  let frameTimer: number | undefined;
  createEffect(
    on([sel, at, info, canPlay], ([path, ms, i, live]) => {
      window.clearTimeout(frameTimer);
      if (!path || !i || live) return;
      frameTimer = window.setTimeout(() => {
        api
          .studioFrame(path, ms, 960)
          .then((url) => sel() === path && setPicture(url))
          .catch(() => {});
      }, 120);
    }),
  );
  onCleanup(() => {
    window.clearTimeout(frameTimer);
    cancelAnimationFrame(raf);
  });

  const unlisten = listen<Hearing>("studio-hearing", (e) => {
    if (e.payload.path === sel()) setHearing({ percent: e.payload.percent, detail: e.payload.detail });
  });
  onCleanup(() => void unlisten.then((f) => f()));

  // When a video of this recording is made, its new files show.
  createEffect(
    on(
      () => {
        const path = sel();
        const st = path ? props.edits[path] : undefined;
        return st && "done" in st;
      },
      (done) => {
        if (done) {
          void refreshInfo();
          setTab("files");
        }
      },
      { defer: true },
    ),
  );

  async function hear() {
    const path = sel();
    if (!path) return;
    if (!props.model.ready) {
      props.needModel(true);
      return;
    }
    setHearing({ percent: 0, detail: "" });
    try {
      const w = await api.studioTranscript(path, effectsOf(p()));
      if (sel() === path) setWords(w);
    } catch (e) {
      props.onError((e as Error).message);
    } finally {
      setHearing(null);
    }
  }

  function strike(i: number, j: number, range: boolean) {
    const s = new Set(struck());
    const key = `${i}:${j}`;
    const on = !s.has(key);
    const from = lastWord();
    const w = words();
    if (range && from && w) {
      // Shift-click: every word between the last one clicked and this one.
      const flat: [number, number][] = [];
      w.forEach((sentence, a) => sentence.forEach((_, b) => flat.push([a, b])));
      const ia = flat.findIndex(([a, b]) => a === from[0] && b === from[1]);
      const ib = flat.findIndex(([a, b]) => a === i && b === j);
      const [lo, hi] = ia < ib ? [ia, ib] : [ib, ia];
      for (const [a, b] of flat.slice(lo, hi + 1)) on ? s.add(`${a}:${b}`) : s.delete(`${a}:${b}`);
    } else if (on) s.add(key);
    else s.delete(key);
    setStruck(s);
    setLastWord([i, j]);
  }
  function strikeSentence(i: number) {
    const w = words();
    if (!w) return;
    const s = new Set(struck());
    const all = w[i].every((_, j) => s.has(`${i}:${j}`));
    w[i].forEach((_, j) => (all ? s.delete(`${i}:${j}`) : s.add(`${i}:${j}`)));
    setStruck(s);
  }

  const plan = (): StudioPlan => {
    const pr = project();
    return {
      ...studioPlan(p(), [trim()[0], trim()[1] >= dur() ? 0 : trim()[1]], null, new Set<string>()),
      removed: removedOf(pr, words()),
      layouts: pr.layouts,
      chapters: pr.chapters,
      inserts: pr.inserts,
      sound: { gainDb: pr.gainDb, mono: pr.mono, enhance: p().cleanVoice, regions: pr.regions },
    };
  };
  const kept = () => keptMs(dur(), trim(), plan().removed);
  const cutWordsMs = () => dur() && keptMs(dur(), trim(), []) - kept();
  const cuts = createMemo(() => cutRanges(dur(), trim(), plan().removed));
  const nowWord = createMemo(() => wordAt(words(), at()));
  const isNow = createSelector(nowWord);
  const trimmed = () => trim()[0] > 0 || trim()[1] < dur();
  /** What the new video shows at the playhead that the player doesn't: a picture, a video or a layout. */
  const nowShown = () => {
    const t = at();
    const ins = [...project().inserts].reverse().find((x) => t >= x.startMs && t < x.startMs + x.lenMs);
    if (ins) return `${ins.kind === "image" ? "Picture" : "Video"} here: ${fileName(ins.path)}`;
    const l = layoutAt(project().layouts, t);
    if (l !== "screen" && info()?.camera) return `${LAYOUTS.find((x) => x.id === l)?.label} layout here`;
    return null;
  };

  /* ----- the player ----- */

  function seek(ms: number) {
    const t = Math.max(0, Math.min(dur(), Math.round(ms)));
    setAt(t);
    lastTick = t;
    if (video && canPlay()) video.currentTime = t / 1000;
    applyVolume(t);
    keepHeadInView();
  }

  /** The player plays at the volume set in the Audio tab (it can't go above the recording's own). */
  function applyVolume(ms: number) {
    if (!video) return;
    const pr = project();
    let g = undb(pr.gainDb);
    for (const r of pr.regions) if (ms >= r.startMs && ms < r.endMs) g *= undb(r.gainDb);
    video.volume = Math.max(0, Math.min(1, g));
  }
  createEffect(on(project, () => applyVolume(at()), { defer: true }));

  function tick() {
    if (!video || !playing()) return;
    const now = video.currentTime * 1000;
    const to = skipTarget(lastTick, now, cuts());
    if (to !== null && to >= dur() - 30) {
      // The rest is cut: stop where the new video ends.
      video.pause();
      setPlaying(false);
      seek(trim()[1] < dur() ? trim()[1] : dur());
      return;
    }
    if (to !== null) {
      video.currentTime = to / 1000;
      lastTick = to;
      setAt(to);
    } else {
      lastTick = now;
      setAt(Math.round(now));
    }
    applyVolume(at());
    keepHeadInView();
    raf = requestAnimationFrame(tick);
  }

  async function play() {
    if (!video || !canPlay()) return;
    // From the end, play again from the start of the part kept.
    if (at() >= Math.min(trim()[1], dur()) - 150) seek(trim()[0]);
    lastTick = at();
    try {
      await video.play();
      setPlaying(true);
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    } catch {
      setPlaying(false);
    }
  }
  function togglePlay() {
    if (playing()) stopPlayer();
    else void play();
  }

  function setStart() {
    setTrim(moveTrim(trim(), "start", at(), dur()));
  }
  function setEnd() {
    setTrim(moveTrim(trim(), "end", at(), dur()));
  }

  // Keyboard, like other editors: Space plays, I and O set the start and end, arrows step.
  const onKey = (e: KeyboardEvent) => {
    if (!sel() || !info() || e.ctrlKey || e.metaKey || e.altKey) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT" || t.isContentEditable)) return;
    if (document.querySelector('[role="dialog"], [aria-modal="true"]')) return;
    const step = e.shiftKey ? 5000 : 1000;
    if (e.code === "Space") togglePlay();
    else if (e.code === "KeyI") setStart();
    else if (e.code === "KeyO") setEnd();
    else if (e.code === "ArrowLeft") seek(at() - step);
    else if (e.code === "ArrowRight") seek(at() + step);
    else if (e.code === "Home") seek(trim()[0]);
    else if (e.code === "End") seek(Math.min(trim()[1], dur()));
    else if (e.code === "KeyM") addChapterHere();
    else if (e.key === "+" || e.key === "=" || e.code === "NumpadAdd") changeZoom(zoom() * 1.5);
    else if (e.key === "-" || e.code === "NumpadSubtract") changeZoom(zoom() / 1.5);
    else if (e.code === "Digit0" || e.code === "Numpad0") changeZoom(1);
    else if (e.code === "Delete" || e.code === "Backspace") {
      if (!removePicked()) return;
    } else if (e.code === "Escape") {
      if (!range() && !picked()) return;
      setRange(null);
      setPicked(null);
    } else return;
    e.preventDefault();
    if (e.code === "Space") (t as HTMLElement | null)?.blur?.();
  };
  window.addEventListener("keydown", onKey);
  onCleanup(() => window.removeEventListener("keydown", onKey));

  /* ----- the timeline ----- */

  const pct = (ms: number) => `${(ms * 100) / Math.max(1, dur())}%`;
  const span = (a: number, b: number) => ({ left: pct(a), width: pct(Math.max(0, b - a)) });
  const tickList = createMemo(() => ticks(dur(), tlWidth() * zoom()));

  function msAt(clientX: number) {
    if (!tlInner) return 0;
    const r = tlInner.getBoundingClientRect();
    return timeAt((clientX - r.left) / Math.max(1, r.width), dur());
  }
  function keepHeadInView() {
    if (!tlScroll || !tlInner || zoom() <= 1) return;
    const x = (at() / Math.max(1, dur())) * tlInner.clientWidth;
    const { scrollLeft, clientWidth } = tlScroll;
    if (x < scrollLeft || x > scrollLeft + clientWidth - 24) tlScroll.scrollLeft = Math.max(0, x - clientWidth * 0.2);
  }
  function scrub(e: PointerEvent) {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const wasPlaying = playing();
    if (wasPlaying) stopPlayer();
    seek(msAt(e.clientX));
    const move = (ev: PointerEvent) => seek(msAt(ev.clientX));
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      if (wasPlaying) void play();
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }
  function dragTrim(end: "start" | "end", e: PointerEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    stopPlayer();
    const move = (ev: PointerEvent) => {
      const ms = msAt(ev.clientX);
      setTrim(moveTrim(trim(), end, ms, dur()));
      seek(end === "start" ? trim()[0] : trim()[1]);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }
  /**
   * Stretches or squeezes the timeline. `anchorX` (px from the left of the
   * view) keeps the moment under the mouse where it is; without it the
   * playhead stays in view.
   */
  function changeZoom(z: number, anchorX?: number) {
    const next = clampZoom(z);
    if (next === zoom() || !tlScroll) {
      setZoom(next);
      return;
    }
    const view = tlScroll.clientWidth;
    const px = anchorX ?? Math.max(0, Math.min(view, (at() / Math.max(1, dur())) * view * zoom() - tlScroll.scrollLeft));
    const ms = ((tlScroll.scrollLeft + px) / Math.max(1, view * zoom())) * dur();
    setZoom(next);
    const left = scrollKeeping(ms, px, view * next, dur(), view);
    tlScroll.scrollLeft = left;
    setScrollX(left);
  }
  // More pictures on the video track once it has stretched (after the zoom settles).
  let stripTimer: number | undefined;
  createEffect(
    on(
      () => stripCount(zoom()),
      (n) => {
        window.clearTimeout(stripTimer);
        const path = sel();
        if (!path || !info() || n === strip().length) return;
        stripTimer = window.setTimeout(() => void loadStrip(path, dur()), 400);
      },
      { defer: true },
    ),
  );
  onCleanup(() => window.clearTimeout(stripTimer));
  /** Ctrl+wheel stretches the timeline around the mouse; the wheel alone scrolls along it. */
  function onWheel(e: WheelEvent) {
    if (!tlScroll) return;
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault();
      const x = e.clientX - tlScroll.getBoundingClientRect().left;
      changeZoom(zoom() * Math.pow(1.0015, -e.deltaY), x);
    } else if (zoom() > 1 && Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
      e.preventDefault();
      tlScroll.scrollLeft += e.deltaY;
    }
  }
  const observer = new ResizeObserver((entries) => {
    for (const en of entries) setTlWidth(Math.max(1, en.contentRect.width));
  });
  onCleanup(() => observer.disconnect());

  // The word being said stays in view in the Words tab while it plays.
  createEffect(
    on(nowWord, (k) => {
      if (!k || !playing() || tab() !== "words" || !transcriptBox) return;
      const el = transcriptBox.querySelector<HTMLElement>(`[data-w="${k}"]`);
      el?.scrollIntoView({ block: "nearest" });
    }),
  );

  /* ----- making ----- */

  const edit = () => {
    const path = sel();
    return path ? (props.edits[path] ?? null) : null;
  };
  const running = () => {
    const e = edit();
    return e && !("done" in e) ? e : null;
  };
  const waitsForModel = () => needsWords(p()) && !props.model.ready;

  async function make() {
    const path = sel();
    if (!path || running()) return;
    if (waitsForModel()) {
      props.needModel(true);
      return;
    }
    stopPlayer();
    setStarting(true);
    try {
      props.onStarted(path);
      await api.studioMake(path, effectsOf(p()), plan());
    } catch (e) {
      props.onError((e as Error).message);
    } finally {
      setStarting(false);
    }
  }

  async function makeThumb(save: boolean) {
    const path = sel();
    if (!path) return;
    setThumbBusy(true);
    try {
      const t = await api.studioThumbnail(path, at(), thumbTitle(), p().cardAccent, save);
      setThumb(t.preview);
      if (save) {
        props.flash("Thumbnail saved next to the recording.");
        void refreshInfo();
      }
    } catch (e) {
      props.onError((e as Error).message);
    } finally {
      setThumbBusy(false);
    }
  }

  async function pickStudioMusic() {
    const file = await openDialog({ title: "Pick the music", filters: [{ name: "Music", extensions: ["mp3", "m4a", "aac", "wav", "wma"] }] });
    if (typeof file === "string") props.save("studioMusic", file);
  }

  type QuickKey = StepKey | "introOutro" | "cleanVoice" | "cursorHighlight" | "keystrokes";
  function toggleStep(k: QuickKey, v: boolean, words: boolean) {
    if (k === "introOutro") props.setMany({ intro: v, outro: v });
    else props.save(k, v);
    if (v && words) props.needModel(true);
  }

  type QuickGroup = "video" | "audio" | "words" | "youtube";
  const QUICK: { key: QuickKey; label: string; icon: () => JSX.Element; group: QuickGroup; words?: boolean; sound?: boolean; title: string }[] = [
    { key: "autoZoom", label: "Auto zoom", icon: IconZoom, group: "video", title: "Zoom in where you type and click" },
    { key: "cursorHighlight", label: "Cursor", icon: IconCursor, group: "video", title: "A circle around the mouse and ripples on clicks (its look is in the Video tab)" },
    { key: "keystrokes", label: "Shortcuts", icon: IconKeys, group: "video", title: "Shortcuts you pressed, at the bottom of the video" },
    { key: "introOutro", label: "Intro & outro", icon: IconFilm, group: "video", title: "Cards before and after (set them in Intro & outro below)" },
    { key: "removeSilences", label: "Cut silences", icon: IconScissors, group: "audio", sound: true, title: "Cut pauses of 1.5 s or more" },
    { key: "cleanVoice", label: "Clean voice", icon: IconMic, group: "audio", sound: true, title: "Lowers rumble and room noise, evens out the level" },
    { key: "cutFillers", label: "Cut ums", icon: IconScissors, group: "words", words: true, title: 'Cut the "um"s and words said twice' },
    { key: "cutRetakes", label: "Cut retakes", icon: IconUndo, group: "words", words: true, title: "A sentence you started again: the first try is cut" },
    { key: "subtitles", label: "Subtitles", icon: IconCaptions, group: "words", words: true, title: "Subtitles from your voice, in the video" },
    { key: "autoChapters", label: "Chapters", icon: IconFlag, group: "youtube", words: true, title: "A YouTube chapter list, from your marks and your words" },
    { key: "youtubeText", label: "YouTube text", icon: IconNotes, group: "youtube", words: true, title: "Title, description and tags, ready to copy" },
    { key: "autoShorts", label: "Best Shorts", icon: IconPhone, group: "youtube", words: true, title: "The 2 or 3 best moments as vertical Shorts" },
  ];
  /** The automatic steps, in the order of the tracks they change. */
  const QUICK_GROUPS: { id: QuickGroup; label: string; tab: StudioTab | null }[] = [
    { id: "video", label: "Picture", tab: "video" },
    { id: "audio", label: "Sound", tab: "audio" },
    { id: "words", label: "Words", tab: "words" },
    { id: "youtube", label: "For YouTube", tab: null },
  ];
  const stepOn = (k: QuickKey) => (k === "introOutro" ? p().intro || p().outro : p()[k]);
  const stepsOn = () => QUICK.filter((q) => stepOn(q.key)).length;

  /* ----- the pieces ----- */

  const bin = () => (
    <aside class="st-bin" aria-label="Recordings" ref={binEl}>
      <div class="st-panel-head">
        <span>Recordings</span>
        <button type="button" class="icon-btn sm" title="Refresh the list" aria-label="Refresh the list" onClick={() => void loadList()}>
          <IconRefresh />
        </button>
      </div>
      <div class="st-bin-list">
        <Show when={recs()} fallback={<p class="note st-pad">Loading your recordings…</p>}>
          {(list) => (
            <Show when={list().length} fallback={<p class="note st-pad">Record a video first. It shows here, ready to edit.</p>}>
              <ul class="rec-list">
                <For each={list()}>
                  {(r) => (
                    <li>
                      <button type="button" class="rec-pick" classList={{ on: sel() === r.path }} aria-current={sel() === r.path} onClick={() => void openRec(r.path)}>
                        <span class="rec-name" title={r.name}>
                          {r.name.replace(/\.(mp4|wmv)$/i, "")}
                        </span>
                        <small class="note">
                          {formatDate(r.modified)}
                          {r.duration_ms ? ` · ${formatTimecode(r.duration_ms).main}` : ""}
                        </small>
                        <Show when={props.edits[r.path] && !("done" in props.edits[r.path])}>
                          <small class="rec-busy">Making the video…</small>
                        </Show>
                      </button>
                    </li>
                  )}
                </For>
              </ul>
            </Show>
          )}
        </Show>
      </div>
    </aside>
  );

  const toolbar = (path: () => string) => (
    <header class="st-bar">
      <button type="button" class="icon-btn st-back" title="All recordings" aria-label="All recordings" onClick={closeRec}>
        <IconBack />
      </button>
      <div class="st-title">
        <h2 title={path()}>{fileName(path()).replace(/\.(mp4|wmv)$/i, "")}</h2>
        <Show when={info()}>
          <small class="note">
            New video about {formatTimecode(kept()).main} before the steps
            <Show when={stepsOn()}> · {stepsOn()} step{stepsOn() > 1 ? "s" : ""} on</Show>
          </small>
        </Show>
      </div>
      <label class="select st-export" title="The video Studio makes">
        <span class="st-export-label">Export as</span>
        <select aria-label="Video to make" value={p().studioExport} onChange={(e) => props.save("studioExport", e.currentTarget.value as StudioExport)}>
          <For each={EXPORT_CHOICES}>{(o) => <option value={o.value} title={o.title}>{`${o.label}: ${o.title}`}</option>}</For>
        </select>
      </label>
      <Show
        when={running()}
        fallback={
          <button
            type="button"
            class="btn primary make-btn"
            disabled={!info() || starting() || (waitsForModel() && !props.model.supported)}
            title={waitsForModel() ? (props.model.downloading ? "Waiting for the speech model to download" : "The speech model downloads first") : "Makes a new video next to the recording. The recording stays as it is."}
            onClick={() => void make()}
          >
            <IconExport />
            Make the video
          </button>
        }
      >
        {(r) => (
          <div class="st-making" role="status">
            <button type="button" class="edit-open" title="Show the steps" onClick={() => props.openEdit(path())}>
              <small class="note">
                {r().label}… {r().percent}%<Show when={timeLeft(r().secondsLeft)}> · {timeLeft(r().secondsLeft)}</Show>
              </small>
              <span class="edit-bar">
                <span style={{ width: `${r().percent}%` }} />
              </span>
            </button>
            <button type="button" class="text-btn" onClick={() => props.stopEdit(path())}>
              Stop
            </button>
          </div>
        )}
      </Show>
    </header>
  );

  const viewer = (i: () => StudioInfo) => (
    <section class="st-viewer" aria-label="Preview" ref={viewerEl}>
      <div class="st-screen" onClick={() => canPlay() && togglePlay()}>
        <Show when={!canPlay()}>
          <Show when={picture()} fallback={<div class="st-screen-empty" />}>
            <img src={picture()!} alt="The recording at this moment" />
          </Show>
        </Show>
        <Show when={src()}>
          <video
            ref={video}
            src={src()!}
            preload="auto"
            classList={{ ready: videoReady() }}
            onLoadedData={() => {
              setVideoReady(true);
              if (video) video.currentTime = at() / 1000;
            }}
            onError={() => {
              setVideoReady(false);
              setSrc(null);
            }}
            onPause={() => setPlaying(false)}
            onEnded={() => setPlaying(false)}
          />
        </Show>
        <Show when={!i().audio}>
          <span class="st-badge">No sound</span>
        </Show>
        <Show when={nowShown()}>{(t) => <span class="st-badge top">{t()}</span>}</Show>
      </div>
      <div class="st-transport">
        <button type="button" class="icon-btn sm" title="Go to the start (Home)" aria-label="Go to the start" onClick={() => seek(trim()[0])}>
          <IconSkipBack />
        </button>
        <button
          type="button"
          class="icon-btn st-play"
          title={canPlay() ? (playing() ? "Pause (Space)" : "Play the new video's parts (Space)") : "This recording can't play here: drag on the timeline to see it"}
          aria-label={playing() ? "Pause" : "Play"}
          disabled={!canPlay()}
          onClick={togglePlay}
        >
          <Show when={playing()} fallback={<IconPlay />}>
            <IconPause />
          </Show>
        </button>
        <button type="button" class="icon-btn sm" title="Go to the end (End)" aria-label="Go to the end" onClick={() => seek(Math.min(trim()[1], dur()))}>
          <IconSkipFwd />
        </button>
        <span class="st-time">
          {formatTimecode(at()).main}
          <small>.{formatTimecode(at()).frac}</small>
          <span class="st-time-total"> / {formatTimecode(i().durationMs).main}</span>
        </span>
        <span class="st-spacer" />
        <button type="button" class="btn sm" title="The new video starts at the playhead (I)" disabled={at() >= trim()[1] - 1000} onClick={setStart}>
          <IconStart />
          Start here
        </button>
        <button type="button" class="btn sm" title="The new video ends at the playhead (O)" disabled={at() <= trim()[0] + 1000} onClick={setEnd}>
          <IconEnd />
          End here
        </button>
        <Show when={trimmed()}>
          <button type="button" class="text-btn" title="Keep the whole recording" onClick={() => setTrim([0, i().durationMs])}>
            Keep it all
          </button>
        </Show>
      </div>
    </section>
  );

  /* ----- the tracks ----- */

  /** Click: the playhead goes there and the track's tab opens. Drag: picks a part of the track. */
  function laneDown(track: "video" | "audio", e: PointerEvent) {
    if (e.button !== 0) return;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    stopPlayer();
    const start = msAt(e.clientX);
    const x0 = e.clientX;
    let moved = false;
    setTab(track);
    setPicked(null);
    const move = (ev: PointerEvent) => {
      if (!moved && Math.abs(ev.clientX - x0) < 4) return;
      moved = true;
      const t = msAt(ev.clientX);
      setRange({ track, a: Math.min(start, t), b: Math.max(start, t) });
      seek(t);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      if (!moved) {
        setRange(null);
        seek(start);
      } else {
        const r = range();
        if (r && r.b - r.a < MIN_PART_MS) setRange(null);
        else if (r) seek(r.a);
      }
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }

  /** Drags insert `i` along the track, or its right edge to make it longer or shorter. */
  function dragInsert(i: number, mode: "move" | "end", e: PointerEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    stopPlayer();
    const x0 = msAt(e.clientX);
    const orig = project().inserts[i];
    if (!orig) return;
    setPicked({ kind: "insert", i });
    setRange(null);
    setTab("video");
    const move = (ev: PointerEvent) => {
      const d = msAt(ev.clientX) - x0;
      change((pr) => ({
        inserts: mode === "move" ? moveInsert(pr.inserts, i, orig.startMs + d, null, dur()) : moveInsert(pr.inserts, i, orig.startMs, orig.lenMs + d, dur()),
      }));
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      const now = project().inserts[i];
      if (now) seek(mode === "move" ? now.startMs : now.startMs + now.lenMs - 1);
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }

  /** Drags chapter mark `i` (a click picks it, so Delete can remove it). */
  function dragChapter(i: number, e: PointerEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const list = [...chapters()];
    const from = list[i];
    setPicked({ kind: "chapter", i });
    seek(from);
    let to = from;
    const move = (ev: PointerEvent) => {
      to = msAt(ev.clientX);
      seek(to);
    };
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      if (Math.abs(to - from) >= 100) {
        const rest = list.filter((_, k) => k !== i);
        const next = addChapter(rest, to);
        change(() => ({ chapters: next }));
        setPicked({ kind: "chapter", i: next.indexOf(Math.round(to)) });
      }
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }

  function addChapterHere() {
    const next = addChapter(chapters(), at());
    change(() => ({ chapters: next }));
    if (next.length === chapters().length) props.flash("There's a chapter mark right there already.");
  }
  function removePicked() {
    const pk = picked();
    if (!pk) return false;
    if (pk.kind === "insert") change((pr) => ({ inserts: pr.inserts.filter((_, k) => k !== pk.i) }));
    else if (pk.kind === "region") change((pr) => ({ regions: pr.regions.filter((_, k) => k !== pk.i) }));
    else change(() => ({ chapters: chapters().filter((_, k) => k !== pk.i) }));
    setPicked(null);
    return true;
  }

  /** The part the Video and Audio tabs work on: the one picked on that track. */
  const partOf = (track: "video" | "audio") => {
    const r = range();
    return r && r.track === track ? r : null;
  };
  function applyLayout(layout: Layout) {
    const r = partOf("video");
    change((pr) => ({ layouts: setLayout(pr.layouts, r ? r.a : at(), r ? r.b : dur(), layout, dur()) }));
  }
  function cutPart(track: "video" | "audio") {
    const r = partOf(track);
    if (!r) return;
    change((pr) => ({ cuts: [...pr.cuts, [Math.round(r.a), Math.round(r.b)]] }));
    setRange(null);
  }
  function partGain(db: number) {
    const r = partOf("audio");
    if (!r) return;
    change((pr) => ({ regions: setRegion(pr.regions, r.a, r.b, db) }));
  }
  /** The volume set for the picked part (0 when it is as recorded). */
  const partDb = () => {
    const r = partOf("audio");
    if (!r) return 0;
    const mid = (r.a + r.b) / 2;
    return project().regions.find((x) => x.startMs <= mid && x.endMs > mid)?.gainDb ?? 0;
  };

  async function addInsert(atMs = at()) {
    const file = await openDialog({
      title: "Pick a picture or a video",
      filters: [
        { name: "Pictures and videos", extensions: ["png", "jpg", "jpeg", "mp4"] },
        { name: "Pictures", extensions: ["png", "jpg", "jpeg"] },
        { name: "Videos", extensions: ["mp4"] },
      ],
    });
    if (typeof file === "string") await insertFile(file, atMs);
  }

  /** Puts a picture or a video on the video track at `atMs`. */
  async function insertFile(file: string, atMs: number) {
    const path = sel();
    if (!path) return;
    try {
      const m = await api.studioMedia(file);
      if (sel() !== path) return;
      if (project().inserts.length >= MAX_INSERTS) {
        props.onError(`A video holds up to ${MAX_INSERTS} pictures and videos.`);
        return;
      }
      const lenMs = m.kind === "image" ? IMAGE_MS : Math.max(MIN_PART_MS, m.durationMs || IMAGE_MS);
      change((pr) => ({ inserts: placeInsert(pr.inserts, { path: file, kind: m.kind, lenMs, fromMs: 0 }, atMs, dur()) }));
      setPicked({ kind: "insert", i: project().inserts.length - 1 });
      setTab("video");
    } catch (e) {
      props.onError((e as Error).message);
    }
  }

  /** Files dropped from the folder window: pictures and videos go on the video track, music under it. */
  async function dropFiles(paths: string[], x: number, y: number) {
    if (!sel() || !info()) return;
    const usable = paths.filter((f) => dropKind(f));
    if (!usable.length) {
      if (paths.length) props.onError("Studio takes pictures (PNG, JPG), MP4 videos and music (MP3, M4A, AAC, WAV, WMA).");
      return;
    }
    const spot = dropSpot(x, y);
    let t = spot?.ms ?? at();
    for (const f of usable) {
      if (dropKind(f) === "music") {
        if (!info()?.audio) {
          props.onError("This recording has no sound, so music can't go under it.");
          continue;
        }
        props.save("studioMusic", f);
        setTab("audio");
        continue;
      }
      await insertFile(f, t);
      const last = project().inserts[picked()?.kind === "insert" ? picked()!.i : -1];
      if (last) t = Math.min(dur(), last.startMs + last.lenMs);
    }
  }

  /** The track and moment under a point of the window, when it is over the timeline. */
  function dropSpot(x: number, y: number): { lane: "video" | "music"; ms: number } | null {
    const i = info();
    if (!tlInner || !i) return null;
    const box = tlScroll?.getBoundingClientRect();
    if (!box || x < box.left || x > box.right || y < box.top - 30 || y > box.bottom) return null;
    const r = tlInner.getBoundingClientRect();
    const el = document.elementFromPoint(x, y)?.closest(".st-lane");
    return { lane: el?.classList.contains("music") ? "music" : "video", ms: timeAtX(x, r.left, r.width, i.durationMs) };
  }

  onMount(() => {
    let stop: (() => void) | null = null;
    let gone = false;
    getCurrentWebview()
      .onDragDropEvent((e) => {
        const ratio = window.devicePixelRatio || 1;
        const d = e.payload;
        if (d.type === "leave") return setDropAt(null);
        const x = d.position.x / ratio;
        const y = d.position.y / ratio;
        if (d.type === "over") {
          setDropAt(dropSpot(x, y));
        } else if (d.type === "drop") {
          setDropAt(null);
          void dropFiles(d.paths, x, y);
        }
      })
      .then((u) => (gone ? u() : (stop = u)))
      .catch(() => {});
    onCleanup(() => {
      gone = true;
      stop?.();
    });
  });

  /** Drags the edge between two areas; double-click puts it back. */
  function dragEdge(which: "bin" | "insp" | "audio", e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const x0 = e.clientX;
    const y0 = e.clientY;
    const start = {
      bin: binEl?.getBoundingClientRect().width ?? 210,
      insp: inspEl?.getBoundingClientRect().width ?? 320,
      audio: sizes().audio ?? 64,
    };
    const view = viewerEl?.getBoundingClientRect() ?? { width: 600, height: 400 };
    el.classList.add("on");
    const move = (m: PointerEvent) => {
      const l = { ...sizes() };
      if (which === "bin") l.bin = dragWidth(start.bin, m.clientX - x0, 1, BIN_MIN, BIN_MAX, view.width);
      else if (which === "insp") l.insp = dragWidth(start.insp, m.clientX - x0, -1, INSP_MIN, INSP_MAX, view.width);
      else l.audio = dragAudio(start.audio, m.clientY - y0, view.height);
      setSizes(l);
    };
    const up = () => {
      el.classList.remove("on");
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      saveSizes(sizes());
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }
  const resetEdge = (which: "bin" | "insp" | "audio") => {
    const l = { ...sizes() };
    delete l[which];
    saveSizes(l);
  };
  const layoutStyle = (): JSX.CSSProperties => {
    const l = sizes();
    const o: Record<string, string> = {};
    if (l.bin) o["--st-bin"] = `${l.bin}px`;
    if (l.insp) o["--st-insp"] = `${l.insp}px`;
    if (l.audio) o["--st-audio"] = `${l.audio}px`;
    return o;
  };


  // The sound drawn on the audio track, each side on its own line when they
  // differ. Only the part in view is drawn (the canvas follows the scroll), so
  // it stays sharp however far the timeline is stretched.
  let waveCanvas: HTMLCanvasElement | undefined;
  const peak = createMemo(() => {
    const w = wave();
    return w ? wavePeak(w.left, w.right) : 0;
  });
  /** The wave's lines: left and right when they differ, else one mixed line (worked out once). */
  const waveLanes = createMemo(() => {
    const w = wave();
    if (!w) return null;
    return w.stereo ? [w.left, w.right] : [w.left.map((v, k) => Math.max(v, w.right[k] ?? 0))];
  });
  function drawWave() {
    const c = waveCanvas;
    if (!c) return;
    const view = Math.max(1, Math.round(tlScroll?.clientWidth ?? tlWidth()));
    const ratio = Math.min(2, window.devicePixelRatio || 1);
    const height = Math.max(1, Math.round(c.clientHeight || 64));
    c.style.left = `${scrollX()}px`;
    c.style.width = `${view}px`;
    c.width = Math.round(view * ratio);
    c.height = Math.round(height * ratio);
    const ctx = c.getContext("2d");
    const w = wave();
    if (!ctx) return;
    ctx.setTransform(ratio, 0, 0, ratio, 0, 0);
    ctx.clearRect(0, 0, view, height);
    if (!w || !w.left.length || !dur()) return;
    ctx.fillStyle = getComputedStyle(c).color;
    const whole = view * zoom();
    const t0 = (scrollX() / whole) * dur();
    const t1 = ((scrollX() + view) / whole) * dur();
    const lanes = waveLanes() ?? [];
    const lh = height / lanes.length;
    const top = peak();
    const gain = project().gainDb;
    lanes.forEach((arr, k) => {
      const mid = lh * k + lh / 2;
      const half = lh / 2 - 1.5;
      const cols = columns(arr, dur(), t0, t1, view);
      ctx.beginPath();
      ctx.moveTo(0, mid);
      for (let x = 0; x < view; x++) ctx.lineTo(x + 0.5, mid - Math.max(0.5, waveHeight(cols[x], top, gain) * half));
      for (let x = view - 1; x >= 0; x--) ctx.lineTo(x + 0.5, mid + Math.max(0.5, waveHeight(cols[x], top, gain) * half));
      ctx.closePath();
      ctx.fill();
    });
    if (w.stereo) {
      ctx.globalAlpha = 0.4;
      ctx.fillRect(0, Math.round(lh), view, 1);
      ctx.globalAlpha = 1;
    }
  }
  let waveFrame = 0;
  const redrawWave = () => {
    cancelAnimationFrame(waveFrame);
    waveFrame = requestAnimationFrame(drawWave);
  };
  createEffect(on([wave, tlWidth, zoom, scrollX, () => project().gainDb, info, () => sizes().audio], redrawWave));
  onCleanup(() => cancelAnimationFrame(waveFrame));

  const timeline = (i: () => StudioInfo) => (
    <section class="st-timeline" aria-label="Timeline">
      <div class="st-tl-head">
        <small class="note">
          Keeps {formatTimecode(trim()[0]).main} to {formatTimecode(Math.min(trim()[1], i().durationMs)).main}
          <Show when={cutWordsMs() > 0}> · {formatTimecode(cutWordsMs()).main} cut</Show>
        </small>
        <span class="st-spacer" />
        <small class="note st-keys">Space play · I start · O end · M chapter · Ctrl+wheel stretch</small>
        <span class="st-add" role="group" aria-label="Add to the timeline">
          <small class="note">Add</small>
          <button type="button" class="icon-btn sm" title="Add a picture or a video at the playhead. You can also drop files on the timeline." aria-label="Add a picture or a video at the playhead" onClick={() => void addInsert()}>
            <IconImage />
          </button>
          <button type="button" class="icon-btn sm" title="Add background music" aria-label="Add background music" disabled={!i().audio} onClick={() => void pickStudioMusic()}>
            <IconMusic />
          </button>
          <button type="button" class="icon-btn sm" title="Add a chapter at the playhead (M)" aria-label="Add a chapter at the playhead" onClick={addChapterHere}>
            <IconFlag />
          </button>
        </span>
        <button type="button" class="icon-btn sm" title="Squeeze the timeline (-)" aria-label="Squeeze the timeline" disabled={zoom() <= 1} onClick={() => changeZoom(zoom() / 2)}>
          <IconMinus />
        </button>
        <input
          type="range"
          class="st-zoom"
          min={0}
          max={Math.log2(TL_ZOOM_MAX)}
          step={0.05}
          value={Math.log2(zoom())}
          title="Stretch or squeeze the timeline (Ctrl+wheel, + and -)"
          aria-label="Timeline stretch"
          onInput={(e) => changeZoom(Math.pow(2, Number(e.currentTarget.value)))}
        />
        <button type="button" class="icon-btn sm" title="Stretch the timeline (+)" aria-label="Stretch the timeline" disabled={zoom() >= TL_ZOOM_MAX} onClick={() => changeZoom(zoom() * 2)}>
          <IconPlus />
        </button>
        <button type="button" class="text-btn st-fit" title="The whole recording (0)" disabled={zoom() <= 1} onClick={() => changeZoom(1)}>
          Fit
        </button>
      </div>
      <div class="st-tl-body">
        <div class="st-track-heads" aria-hidden="true">
          <span class="st-th ruler" />
          <button type="button" tabindex={-1} class="st-th video" classList={{ on: tab() === "video" }} onClick={() => setTab("video")}>
            <IconFilm />
            Video
          </button>
          <button type="button" tabindex={-1} class="st-th audio" classList={{ on: tab() === "audio" }} onClick={() => setTab("audio")}>
            <IconWave />
            Audio
            <Show when={wave()?.stereo}>
              <small>L R</small>
            </Show>
          </button>
          <button type="button" tabindex={-1} class="st-th words" classList={{ on: tab() === "words" }} onClick={() => setTab("words")}>
            <IconCaptions />
            Words
          </button>
          <Show when={i().audio}>
            <button type="button" tabindex={-1} class="st-th music" onClick={() => setTab("audio")}>
              <IconMusic />
              Music
            </button>
          </Show>
        </div>
        <div
          class="st-tl-scroll"
          ref={(el) => {
            tlScroll = el;
            observer.observe(el);
            el.addEventListener("wheel", onWheel, { passive: false });
          }}
          onScroll={(e) => setScrollX(e.currentTarget.scrollLeft)}
        >
          <div class="st-tl-inner" ref={tlInner} style={{ width: `${zoom() * 100}%` }}>
            <div class="st-ruler" onPointerDown={scrub}>
              <For each={tickList()}>
                {(t) => (
                  <span class="st-tick" style={{ left: pct(t) }}>
                    {formatTimecode(t).main}
                  </span>
                )}
              </For>
              <For each={chapters()}>
                {(c, k) => (
                  <span
                    class="st-chapter"
                    classList={{ on: picked()?.kind === "chapter" && picked()!.i === k() }}
                    style={{ left: pct(c) }}
                    title={`Chapter at ${formatTimecode(c).main}. Drag to move it, Delete to remove it.`}
                    onPointerDown={(e) => dragChapter(k(), e)}
                  >
                    <IconFlag />
                  </span>
                )}
              </For>
            </div>
            <div class="st-lanes">
              <div class="st-lane video" classList={{ drop: dropAt()?.lane === "video" }} title="Video: drag to pick a part, drop pictures and videos here" onPointerDown={(e) => laneDown("video", e)}>
                <div class="st-strip">
                  <For each={strip()}>{(u) => <span style={u ? { "background-image": `url(${u})` } : undefined} />}</For>
                </div>
                <For each={layoutSpans(project().layouts, i().durationMs).filter((x) => x.layout !== "screen")}>
                  {(x) => (
                    <span class="st-layout" style={span(x.start, x.end)} title={`${LAYOUTS.find((l) => l.id === x.layout)?.label} layout`}>
                      {LAYOUTS.find((l) => l.id === x.layout)?.label}
                    </span>
                  )}
                </For>
                <Index each={project().inserts}>
                  {(ins, k) => (
                    <span
                      class="st-insert"
                      classList={{ on: picked()?.kind === "insert" && picked()!.i === k, video: ins().kind === "video" }}
                      style={span(ins().startMs, ins().startMs + ins().lenMs)}
                      title={`${fileName(ins().path)}\nDrag to move it, drag its right edge to change its length.`}
                      onPointerDown={(e) => dragInsert(k, "move", e)}
                    >
                      <Show when={ins().kind === "image"} fallback={<IconFilm />}>
                        <IconImage />
                      </Show>
                      <span class="st-insert-name">{fileName(ins().path)}</span>
                      <span class="st-insert-end" onPointerDown={(e) => dragInsert(k, "end", e)} />
                    </span>
                  )}
                </Index>
                <Show when={partOf("video")}>{(r) => <span class="st-range" style={span(r().a, r().b)} />}</Show>
              </div>
              <div class="st-lane audio" classList={{ stereo: !!wave()?.stereo }} title="Audio: drag to pick a part" onPointerDown={(e) => laneDown("audio", e)}>
                <canvas class="st-wave" ref={waveCanvas} />
                <Show when={!wave()}>
                  <span class="st-lane-note">{waveNote() ?? "Reading the sound…"}</span>
                </Show>
                <Show when={wave()?.stereo}>
                  <span class="st-side l">L</span>
                  <span class="st-side r">R</span>
                </Show>
                <For each={project().regions}>
                  {(r, k) => (
                    <span
                      class="st-region"
                      classList={{ muted: r.gainDb <= MUTE_DB, up: r.gainDb > 0, on: picked()?.kind === "region" && picked()!.i === k() }}
                      style={span(r.startMs, r.endMs)}
                      title={`${gainLabel(r.gainDb)} from ${formatTimecode(r.startMs).main} to ${formatTimecode(r.endMs).main}`}
                      onPointerDown={(e) => {
                        if (e.button !== 0) return;
                        e.stopPropagation();
                        setPicked({ kind: "region", i: k() });
                        setRange({ track: "audio", a: r.startMs, b: r.endMs });
                        setTab("audio");
                        seek(r.startMs);
                      }}
                    >
                      {gainLabel(r.gainDb)}
                    </span>
                  )}
                </For>
                <Show when={partOf("audio")}>{(r) => <span class="st-range" style={span(r().a, r().b)} />}</Show>
              </div>
              <div class="st-lane words" title="Your words" onPointerDown={scrub}>
                <Show
                  when={words()}
                  fallback={
                    <span class="st-lane-note">
                      {!i().audio ? "No sound in this recording" : hearing() ? `Listening… ${hearing()!.percent}%` : "Words: open the Words tab to show them"}
                    </span>
                  }
                >
                  {(w) => (
                    <For each={w()}>
                      {(sentence, si) => (
                        <Show when={sentence.length}>
                          <span
                            class="st-sentence"
                            style={span(sentence[0][0], sentence[sentence.length - 1][1])}
                            title={`${sentence.map((x) => x[2]).join(" ")}\nDouble-click to cut or keep this sentence.`}
                            onDblClick={() => {
                              setTab("words");
                              strikeSentence(si());
                            }}
                          >
                            {sentence.map((x) => x[2]).join(" ")}
                          </span>
                        </Show>
                      )}
                    </For>
                  )}
                </Show>
              </div>
              <Show when={i().audio}>
                <div class="st-lane music" classList={{ drop: dropAt()?.lane === "music" }} title="Background music: drop a song here" onPointerDown={scrub}>
                  <Show when={p().studioMusic} fallback={<span class="st-lane-note">Drop music here, or add it with the music button above</span>}>
                    <span class="st-music" style={span(trim()[0], Math.min(trim()[1], i().durationMs))}>
                      <IconMusic />
                      {fileName(p().studioMusic)}
                    </span>
                  </Show>
                </div>
              </Show>
              {/* What the new video leaves out. */}
              <For each={cuts()}>{([a, b]) => <span class="st-cut" classList={{ end: a === 0 || b >= i().durationMs }} style={span(a, b)} />}</For>
              <span class="st-handle start" style={{ left: pct(trim()[0]) }} title="Drag to set where the new video starts" onPointerDown={(e) => dragTrim("start", e)} />
              <span class="st-handle end" style={{ left: pct(Math.min(trim()[1], i().durationMs)) }} title="Drag to set where the new video ends" onPointerDown={(e) => dragTrim("end", e)} />
            </div>
            <span class="st-head" style={{ left: pct(at()) }} aria-hidden="true" />
            <Show when={dropAt()}>{(d) => <span class="st-drop-at" style={{ left: pct(d().ms) }} aria-hidden="true" />}</Show>
          </div>
        </div>
      </div>
    </section>
  );

  const partLabel = (r: Range | null, whole: string) =>
    r ? `From ${formatTimecode(r.a).main} to ${formatTimecode(r.b).main}` : whole;

  const videoTab = (i: () => StudioInfo) => (
    <>
      <Card title="Layout">
        <Show
          when={i().camera}
          fallback={<small class="note st-pad-b">Layouts need the camera. Record with it on, and Studio can show it big or beside the screen.</small>}
        >
          <Line label={partLabel(partOf("video"), `From ${formatTimecode(at()).main} to the end`)} hint="Drag on the video track to pick a part." stack>
            <div class="choice" role="group" aria-label="Layout">
              <For each={LAYOUTS}>
                {(l) => (
                  <button
                    type="button"
                    classList={{ on: layoutAt(project().layouts, partOf("video")?.a ?? at()) === l.id }}
                    title={l.title}
                    onClick={() => applyLayout(l.id)}
                  >
                    <span>{l.label}</span>
                  </button>
                )}
              </For>
            </div>
          </Line>
          <small class="note st-pad-b">
            The camera comes from its bubble, so a large bubble looks sharpest.
            <Show when={i().liveLayouts}> Parts where the layout was switched while recording stay as they were.</Show>
          </small>
          <Show when={project().layouts.length}>
            <button type="button" class="text-btn st-pad-b" onClick={() => change(() => ({ layouts: [] }))}>
              Screen everywhere
            </button>
          </Show>
        </Show>
      </Card>
      <Card title="Pictures and videos">
        <div class="row-actions st-pad-b">
          <button type="button" class="btn" onClick={() => void addInsert()}>
            <IconPlus />
            Add at the playhead
          </button>
        </div>
        <Show when={project().inserts.length} fallback={<small class="note st-pad-b">A picture or a video shows over the recording for a while. Your voice goes on under it.</small>}>
          <ul class="st-list">
            <For each={project().inserts}>
              {(ins, k) => (
                <li classList={{ on: picked()?.kind === "insert" && picked()!.i === k() }}>
                  <button
                    type="button"
                    class="st-list-pick"
                    title={ins.path}
                    onClick={() => {
                      setPicked({ kind: "insert", i: k() });
                      seek(ins.startMs);
                    }}
                  >
                    <Show when={ins.kind === "image"} fallback={<IconFilm />}>
                      <IconImage />
                    </Show>
                    <span class="st-list-name">{fileName(ins.path)}</span>
                    <small class="note">
                      {formatTimecode(ins.startMs).main} · {(ins.lenMs / 1000).toFixed(1)} s
                    </small>
                  </button>
                  <button type="button" class="icon-btn sm" title="Remove" aria-label={`Remove ${fileName(ins.path)}`} onClick={() => change((pr) => ({ inserts: pr.inserts.filter((_, x) => x !== k()) }))}>
                    <IconX />
                  </button>
                </li>
              )}
            </For>
          </ul>
          <Show when={picked()?.kind === "insert" ? project().inserts[picked()!.i] : null}>
            {(ins) => (
              <div class="st-detail">
                <Line label="Shows for (seconds)">
                  <input
                    type="number"
                    class="num-input"
                    min={0.3}
                    step={0.5}
                    value={(ins().lenMs / 1000).toFixed(1)}
                    aria-label="How long it shows, in seconds"
                    onChange={(e) => {
                      const v = Number(e.currentTarget.value);
                      if (Number.isFinite(v)) change((pr) => ({ inserts: moveInsert(pr.inserts, picked()!.i, ins().startMs, v * 1000, dur()) }));
                    }}
                  />
                </Line>
                <Show when={ins().kind === "video"}>
                  <Line label="Starts this far in (seconds)">
                    <input
                      type="number"
                      class="num-input"
                      min={0}
                      step={0.5}
                      value={(ins().fromMs / 1000).toFixed(1)}
                      aria-label="Where in the video it starts, in seconds"
                      onChange={(e) => {
                        const v = Math.max(0, Number(e.currentTarget.value) || 0);
                        const k = picked()!.i;
                        change((pr) => ({ inserts: pr.inserts.map((x, j) => (j === k ? { ...x, fromMs: Math.round(v * 1000) } : x)) }));
                      }}
                    />
                  </Line>
                </Show>
                <div class="row-actions st-pad-b">
                  <button type="button" class="btn sm" onClick={() => change((pr) => ({ inserts: moveInsert(pr.inserts, picked()!.i, at(), null, dur()) }))}>
                    Move to the playhead
                  </button>
                </div>
              </div>
            )}
          </Show>
        </Show>
      </Card>
      <Card title="Chapter marks">
        <Show when={chapters().length} fallback={<small class="note st-pad-b">Put a mark where a chapter starts: M, or the flag above the timeline.</small>}>
          <ul class="st-list">
            <For each={chapters()}>
              {(c, k) => (
                <li classList={{ on: picked()?.kind === "chapter" && picked()!.i === k() }}>
                  <button
                    type="button"
                    class="st-list-pick"
                    onClick={() => {
                      setPicked({ kind: "chapter", i: k() });
                      seek(c);
                    }}
                  >
                    <IconFlag />
                    <span class="st-list-name">Chapter {k() + 1}</span>
                    <small class="note">{formatTimecode(c).main}</small>
                  </button>
                  <button type="button" class="icon-btn sm" title="Remove the mark" aria-label="Remove the mark" onClick={() => change(() => ({ chapters: chapters().filter((_, x) => x !== k()) }))}>
                    <IconX />
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
        <div class="row-actions st-pad-b">
          <button type="button" class="btn sm" onClick={addChapterHere}>
            <IconFlag />
            Add at the playhead
          </button>
          <Show when={project().chapters !== null && i().chapters.length}>
            <button type="button" class="text-btn" onClick={() => change(() => ({ chapters: null }))}>
              Use the marks made while recording
            </button>
          </Show>
        </div>
        <small class="note st-pad-b">
          The chapter list for YouTube starts at your marks.
          <Show when={i().redos}> The {i().redos} "redo" marks of this recording are cut with Cut retakes.</Show>
        </small>
      </Card>
      <Card title="Mouse and keys">
        <ToggleRow
          icon={<IconCursor />}
          label="Cursor highlight"
          note={i().hasMouse ? "A soft circle around the mouse, a ripple on every click, or one of the two." : "This recording saved no mouse moves, so there is nothing to highlight."}
          checked={p().cursorHighlight}
          disabled={!i().hasMouse}
          onChange={(v) => props.save("cursorHighlight", v)}
        />
        <Show when={p().cursorHighlight && i().hasMouse}>
          <Line label="Show" hint="Clicks only draws nothing while the mouse rests.">
            <Choice
              label="What the cursor highlight shows"
              value={p().cursorStyle}
              options={CURSOR_STYLES.map((c) => ({ value: c.id, label: c.label, title: c.title }))}
              onChange={(v) => props.save("cursorStyle", v)}
            />
          </Line>
          <Line label="Colour" hint="Right clicks stay a different colour.">
            <div class="swatches" role="radiogroup" aria-label="Cursor highlight colour">
              <For each={CURSOR_COLORS}>
                {(c) => (
                  <button
                    type="button"
                    role="radio"
                    class="swatch"
                    classList={{ on: p().cursorColor === c }}
                    aria-checked={p().cursorColor === c}
                    aria-label={c}
                    title={c}
                    style={{ background: c }}
                    onClick={() => props.save("cursorColor", c)}
                  />
                )}
              </For>
              <input
                class="color-input"
                type="color"
                aria-label="Another colour"
                title="Another colour"
                value={p().cursorColor}
                onInput={(e) => props.save("cursorColor", hexColor(e.currentTarget.value, p().cursorColor))}
              />
            </div>
          </Line>
        </Show>
        <ToggleRow
          icon={<IconKeys />}
          label="Show shortcuts"
          note={i().keysLive ? "They are in this recording's picture already." : "Shortcuts you pressed, like Ctrl+S, appear at the bottom of the video. Plain typing never shows."}
          checked={p().keystrokes && !i().keysLive}
          disabled={i().keysLive}
          onChange={(v) => props.save("keystrokes", v)}
        />
      </Card>
      <Show when={partOf("video")}>
        {(r) => (
          <Card title={partLabel(r(), "")}>
            <div class="row-actions st-pad-b">
              <button type="button" class="btn" onClick={() => cutPart("video")}>
                <IconScissors />
                Cut this part
              </button>
              <button type="button" class="text-btn" onClick={() => setRange(null)}>
                Unselect
              </button>
            </div>
          </Card>
        )}
      </Show>
      <Show when={project().cuts.length}>
        <Card title="Parts cut by hand">
          <ul class="st-list">
            <For each={project().cuts}>
              {(c, k) => (
                <li>
                  <button type="button" class="st-list-pick" onClick={() => seek(c[0])}>
                    <IconScissors />
                    <span class="st-list-name">
                      {formatTimecode(c[0]).main} to {formatTimecode(c[1]).main}
                    </span>
                  </button>
                  <button type="button" class="icon-btn sm" title="Keep this part" aria-label="Keep this part" onClick={() => change((pr) => ({ cuts: pr.cuts.filter((_, x) => x !== k()) }))}>
                    <IconX />
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Card>
      </Show>
    </>
  );

  const audioTab = (i: () => StudioInfo) => (
    <Show when={i().audio} fallback={<p class="note st-pad">This recording has no sound.</p>}>
      <Card title="Sound">
        <Line
          icon={<IconWave />}
          label={wave() ? (wave()!.stereo ? "Stereo" : "Mono") : "Reading the sound…"}
          hint={
            wave()
              ? `${wave()!.stereo ? "Left and right differ: the track shows each side." : "Both sides carry the same sound."} Loudest moment ${Math.round(wave()!.peakDb)} dB.`
              : (waveNote() ?? undefined)
          }
        />
        <Line label={`Volume ${project().gainDb === 0 ? "as recorded" : gainLabel(project().gainDb)}`} stack>
          <input
            type="range"
            min={GAIN_MIN_DB}
            max={GAIN_MAX_DB}
            step={1}
            aria-label="Volume of the whole sound"
            value={project().gainDb}
            onInput={(e) => change(() => ({ gainDb: Number(e.currentTarget.value) }))}
          />
        </Line>
        <ToggleRow icon={<IconMic />} label="Clean voice" note="Lowers rumble and room noise between sentences, and evens out the level." checked={p().cleanVoice} onChange={(v) => props.save("cleanVoice", v)} />
        <ToggleRow
          icon={<IconSpeaker />}
          label="Mono"
          note={wave() && !wave()!.stereo ? "Both sides carry the same sound already." : "Both sides mixed into one, the same in each ear."}
          checked={project().mono}
          onChange={(v) => change(() => ({ mono: v }))}
        />
      </Card>
      <Card title={partLabel(partOf("audio"), "A part of the sound")}>
        <Show when={partOf("audio")} fallback={<small class="note st-pad-b">Drag on the audio track to pick a part, then make it louder, quieter or silent.</small>}>
          <div class="row-actions st-pad-b">
            <button type="button" class="btn sm" classList={{ on: partDb() <= MUTE_DB }} onClick={() => partGain(MUTE_DB)}>
              Mute
            </button>
            <button type="button" class="btn sm" onClick={() => partGain(-6)}>
              −6 dB
            </button>
            <button type="button" class="btn sm" onClick={() => partGain(6)}>
              +6 dB
            </button>
            <Show when={partDb() !== 0}>
              <button type="button" class="text-btn" onClick={() => partGain(0)}>
                As recorded
              </button>
            </Show>
          </div>
          <Line label={`This part ${partDb() === 0 ? "as recorded" : gainLabel(partDb())}`} stack>
            <input
              type="range"
              min={-30}
              max={GAIN_MAX_DB}
              step={1}
              aria-label="Volume of this part"
              value={partDb() <= MUTE_DB ? -30 : partDb()}
              onInput={(e) => {
                const v = Number(e.currentTarget.value);
                partGain(v <= -30 ? MUTE_DB : v);
              }}
            />
          </Line>
          <div class="row-actions st-pad-b">
            <button type="button" class="btn sm" onClick={() => cutPart("audio")}>
              <IconScissors />
              Cut this part
            </button>
            <button type="button" class="text-btn" onClick={() => setRange(null)}>
              Unselect
            </button>
          </div>
        </Show>
        <Show when={project().regions.length}>
          <ul class="st-list">
            <For each={project().regions}>
              {(r, k) => (
                <li classList={{ on: picked()?.kind === "region" && picked()!.i === k() }}>
                  <button
                    type="button"
                    class="st-list-pick"
                    onClick={() => {
                      setPicked({ kind: "region", i: k() });
                      setRange({ track: "audio", a: r.startMs, b: r.endMs });
                      seek(r.startMs);
                    }}
                  >
                    <IconSpeaker />
                    <span class="st-list-name">
                      {formatTimecode(r.startMs).main} to {formatTimecode(r.endMs).main}
                    </span>
                    <small class="note">{gainLabel(r.gainDb)}</small>
                  </button>
                  <button type="button" class="icon-btn sm" title="Back as recorded" aria-label="Back as recorded" onClick={() => change((pr) => ({ regions: pr.regions.filter((_, x) => x !== k()) }))}>
                    <IconX />
                  </button>
                </li>
              )}
            </For>
          </ul>
        </Show>
      </Card>
      {musicTab()}
    </Show>
  );

  const stepsTab = (i: () => StudioInfo) => (
    <>
      <div class="st-group">
        <span class="st-group-title">Start from</span>
        <div class="choice" role="radiogroup" aria-label="Preset">
          <For each={PRESET_INFO}>
            {(pr) => (
              <button
                type="button"
                role="radio"
                classList={{ on: preset() === pr.id }}
                aria-checked={preset() === pr.id}
                title={pr.about}
                onClick={() => {
                  props.setMany(applyPreset(pr.id));
                  if (needsWords({ ...p(), ...applyPreset(pr.id) })) props.needModel(true);
                }}
              >
                <span>{pr.label}</span>
              </button>
            )}
          </For>
        </div>
        <small class="note">{PRESET_INFO.find((x) => x.id === preset())?.about ?? "Custom: you changed the steps below."}</small>
      </div>
      <For each={QUICK_GROUPS}>
        {(g) => (
      <div class="st-group">
        <span class="st-group-title">
          {g.label}
          <Show when={g.tab}>
            {(t) => (
              <button type="button" class="text-btn st-group-link" onClick={() => setTab(t())}>
                By hand in {STUDIO_TABS.find((x) => x.id === t())?.label}
              </button>
            )}
          </Show>
        </span>
        <div class="st-steps">
          <For each={QUICK.filter((q) => q.group === g.id)}>
            {(q) => (
              <button
                type="button"
                class="st-step"
                classList={{ on: !!stepOn(q.key) }}
                aria-pressed={!!stepOn(q.key)}
                title={q.title}
                disabled={
                  (q.words && !props.model.supported) ||
                  ((q.words || q.sound) && !i().audio) ||
                  (q.key === "cursorHighlight" && !i().hasMouse) ||
                  (q.key === "keystrokes" && i().keysLive)
                }
                onClick={() => toggleStep(q.key, !stepOn(q.key), !!q.words)}
              >
                <Dynamic component={q.icon} />
                <span>{q.label}</span>
                <span class="st-check" aria-hidden="true">
                  <IconCheck />
                </span>
              </button>
            )}
          </For>
        </div>
      </div>
        )}
      </For>
      <div class="st-group">
        <Show when={needsWords(p()) && props.modelNote && !props.model.ready}>
          <small class="note">{props.modelNote}</small>
        </Show>
        <Show when={!i().audio}>
          <small class="note">This recording has no sound, so the steps that use your words are off.</small>
        </Show>
      </div>
      <button type="button" class="st-fold" aria-expanded={more() === "steps"} onClick={() => setMore(more() === "steps" ? null : "steps")}>
        <IconGear />
        <span>Step settings</span>
        <span class="st-fold-arrow" classList={{ open: more() === "steps" }}>
          <IconDown />
        </span>
      </button>
      <Show when={more() === "steps"}>
        <Card>{props.stepsPanel()}</Card>
      </Show>
      <button type="button" class="st-fold" aria-expanded={more() === "intro"} onClick={() => setMore(more() === "intro" ? null : "intro")}>
        <IconFilm />
        <span>Intro & outro</span>
        <span class="st-fold-arrow" classList={{ open: more() === "intro" }}>
          <IconDown />
        </span>
      </button>
      <Show when={more() === "intro"}>{props.introPanel()}</Show>
      <Card>
        <ToggleRow
          label="Make it right after recording"
          note="Each new recording becomes a video with these steps as soon as you stop. The recording is kept as it is."
          checked={p().editAfterRecording}
          onChange={(v) => props.save("editAfterRecording", v)}
        />
      </Card>
    </>
  );

  const wordsTab = (i: () => StudioInfo) => (
    <Show
      when={words()}
      fallback={
        <div class="words-empty">
          <small class="note">
            {!i().audio ? "This recording has no sound." : hearing() ? `Listening… ${hearing()!.percent}%` : "See what you said, then click words to cut them from the video."}
          </small>
          <Show when={i().audio && !hearing()}>
            <button type="button" class="btn primary" disabled={!props.model.supported || (props.model.downloading && !props.model.ready)} onClick={() => void hear()}>
              <IconCaptions />
              {props.model.ready ? "Show the words" : props.model.downloading ? "Getting the speech model…" : "Get the speech model"}
            </button>
          </Show>
          <Show when={hearing()}>
            <div class="edit-bar">
              <span style={{ width: `${hearing()!.percent}%` }} />
            </div>
          </Show>
        </div>
      }
    >
      {(w) => (
        <>
          <small class="note">Click a word to cut it. Shift+click cuts up to it. Click a time to cut the sentence. Click again to keep.</small>
          <div class="transcript" ref={transcriptBox}>
            <For each={w()}>
              {(sentence, si) => (
                <p class="sentence">
                  <button type="button" class="sentence-time" title="Cut or keep the whole sentence" onClick={() => strikeSentence(si())}>
                    {formatTimecode(sentence[0]?.[0] ?? 0).main}
                  </button>
                  <For each={sentence}>
                    {(word, wi) => (
                      <>
                        {" "}
                        <button
                          type="button"
                          class="word"
                          data-w={`${si()}:${wi()}`}
                          classList={{ struck: struck().has(`${si()}:${wi()}`), now: isNow(`${si()}:${wi()}`) }}
                          onClick={(e) => {
                            strike(si(), wi(), e.shiftKey);
                            seek(word[0]);
                          }}
                        >
                          {word[2]}
                        </button>
                      </>
                    )}
                  </For>
                </p>
              )}
            </For>
          </div>
          <Show when={struck().size}>
            <div class="row-actions">
              <small class="note">{struck().size} words cut</small>
              <button type="button" class="text-btn" onClick={() => setStruck(new Set<string>())}>
                Keep all words
              </button>
            </div>
          </Show>
        </>
      )}
    </Show>
  );

  const musicTab = () => (
    <Card>
      <Line icon={<IconMusic />} label="Background music" hint="Plays under the whole video and gets quieter while you speak.">
        <span class="row-actions">
          <button type="button" class="btn" title={p().studioMusic || undefined} onClick={() => void pickStudioMusic()}>
            {p().studioMusic ? fileName(p().studioMusic) : "Pick music"}
          </button>
          <Show when={p().studioMusic}>
            <button type="button" class="icon-btn" title="Remove the music" aria-label="Remove the music" onClick={() => props.save("studioMusic", "")}>
              <IconX />
            </button>
          </Show>
        </span>
      </Line>
      <Show when={p().studioMusic}>
        <Line label={`Volume ${p().studioMusicVolume}%`} stack>
          <input
            type="range"
            min={0}
            max={100}
            step={5}
            aria-label="Music volume"
            value={p().studioMusicVolume}
            onChange={(e) => props.save("studioMusicVolume", Number(e.currentTarget.value))}
          />
        </Line>
      </Show>
      <small class="note st-pad-b">It plays under the whole video and gets quieter while you speak. Only music you have the rights to use is safe on YouTube.</small>
    </Card>
  );

  const thumbTab = () => (
    <Card>
      <Line label="Title on it" stack>
        <input
          type="text"
          class="text-input"
          maxLength={80}
          placeholder="How to…"
          aria-label="Thumbnail title"
          value={thumbTitle()}
          onInput={(e) => setThumbTitle(e.currentTarget.value)}
        />
      </Line>
      <small class="note">Uses the picture at the playhead ({formatTimecode(at()).main}). Move it on the timeline to pick another.</small>
      <Show when={thumb()}>
        <img class="thumb-preview" src={thumb()!} alt="Thumbnail preview" />
      </Show>
      <div class="row-actions st-pad-b">
        <button type="button" class="btn" disabled={thumbBusy()} onClick={() => void makeThumb(false)}>
          Preview
        </button>
        <button type="button" class="btn primary" disabled={thumbBusy()} onClick={() => void makeThumb(true)}>
          Save thumbnail
        </button>
      </div>
    </Card>
  );

  const filesTab = (i: () => StudioInfo, path: () => string) => (
    <>
      <Show when={edit()}>{(e) => ("done" in e() ? props.editResult(e() as { result: Edited | null; error: string | null }) : null)}</Show>
      <Show when={i().made.length} fallback={<p class="note st-pad">Nothing made yet. Press Make the video at the top right.</p>}>
        <ul class="made-list">
          <For each={i().made}>
            {(m) => (
              <li>
                <span class="made-name" title={m.name}>
                  <b>{MADE_NAMES[m.kind]}</b>
                  <small class="note">
                    {formatDate(m.modified)} · {formatBytes(m.sizeBytes)}
                  </small>
                </span>
                <button type="button" class="icon-btn" title="Open" aria-label={`Open ${m.name}`} onClick={() => api.openPath(m.path).catch((e) => props.onError(e.message))}>
                  <IconPlay />
                </button>
                <button type="button" class="icon-btn" title="Show in folder" aria-label={`Show ${m.name} in its folder`} onClick={() => api.revealPath(m.path).catch((e) => props.onError(e.message))}>
                  <IconFolder />
                </button>
              </li>
            )}
          </For>
        </ul>
      </Show>
      <button type="button" class="text-btn st-pad" onClick={() => api.revealPath(path()).catch((e) => props.onError(e.message))}>
        Show the recording in its folder
      </button>
    </>
  );

  const inspector = (i: () => StudioInfo, path: () => string) => (
    <section class="st-inspector" aria-label="Edit" ref={inspEl}>
      <nav class="st-tabs" role="tablist" aria-label="Edit">
        <For each={STUDIO_TABS}>
          {(t) => (
            <button type="button" role="tab" aria-selected={tab() === t.id} classList={{ on: tab() === t.id }} title={t.label} onClick={() => setTab(t.id)}>
              <Dynamic component={t.icon} />
              <span>{t.label}</span>
              <Show when={t.id === "words" && struck().size}>
                <b class="st-count">{struck().size}</b>
              </Show>
              <Show when={t.id === "audio" && project().regions.length}>
                <b class="st-count">{project().regions.length}</b>
              </Show>
              <Show when={t.id === "video" && project().inserts.length}>
                <b class="st-count">{project().inserts.length}</b>
              </Show>
              <Show when={t.id === "files" && i().made.length}>
                <b class="st-count">{i().made.length}</b>
              </Show>
            </button>
          )}
        </For>
      </nav>
      <div class="st-tab-body" classList={{ words: tab() === "words" }}>
        <Show when={tab() === "steps"}>{stepsTab(i)}</Show>
        <Show when={tab() === "video"}>{videoTab(i)}</Show>
        <Show when={tab() === "audio"}>{audioTab(i)}</Show>
        <Show when={tab() === "words"}>{wordsTab(i)}</Show>
        <Show when={tab() === "thumb"}>{thumbTab()}</Show>
        <Show when={tab() === "files"}>{filesTab(i, path)}</Show>
      </div>
    </section>
  );

  return (
    <section class="studio" classList={{ picked: !!sel() }} style={layoutStyle()}>
      {bin()}
      <Show
        when={sel()}
        fallback={
          <div class="st-welcome">
            <IconFilm />
            <b>Pick a recording to edit</b>
            <small class="note">It stays as it is: Studio makes a new video from it, with your cuts, steps and music.</small>
          </div>
        }
      >
        {(path) => (
          <>
            {toolbar(path)}
            <Show
              when={info()}
              fallback={
                <div class="st-welcome">
                  <small class="note">{loading() ? "Opening…" : ""}</small>
                </div>
              }
            >
              {(i) => (
                <>
                  {viewer(i)}
                  {inspector(i, path)}
                  {timeline(i)}
                  <div
                    class="st-split col bin"
                    role="separator"
                    aria-orientation="vertical"
                    title="Drag to resize the recordings list. Double-click puts it back."
                    onPointerDown={(e) => dragEdge("bin", e)}
                    onDblClick={() => resetEdge("bin")}
                  />
                  <div
                    class="st-split col insp"
                    role="separator"
                    aria-orientation="vertical"
                    title="Drag to make the video bigger or smaller. Double-click puts it back."
                    onPointerDown={(e) => dragEdge("insp", e)}
                    onDblClick={() => resetEdge("insp")}
                  />
                  <div
                    class="st-split row"
                    role="separator"
                    aria-orientation="horizontal"
                    title="Drag to share the room between the video and the timeline. Double-click puts it back."
                    onPointerDown={(e) => dragEdge("audio", e)}
                    onDblClick={() => resetEdge("audio")}
                  />
                </>
              )}
            </Show>
          </>
        )}
      </Show>
    </section>
  );
}

/* ---------- app ---------- */

export default function App() {
  const [prefs, setPrefs] = createStore<Prefs>(loadPrefs());
  /** Settings that just started to get in each other's way, waiting their turn. */
  const advising: Advice[] = [];
  const store = () => localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
  const save = <K extends keyof Prefs>(k: K, v: Prefs[K]) => {
    const before = { ...prefs };
    setPrefs(k, v);
    store();
    advise(before);
  };

  const setMany = (changes: Partial<Prefs>) => {
    const before = { ...prefs };
    setPrefs(changes);
    store();
    advise(before);
  };

  const [view, setView] = createSignal<"main" | "settings" | "library" | "studio">("main");
  /** A recording to open in Studio. */
  const [studioOpen, setStudioOpen] = createSignal<string | null>(null);
  const [info, setInfo] = createSignal<AppInfo | null>(null);
  const [sources, setSources] = createSignal<Sources>({ monitors: [], windows: [] });
  const [selected, setSelected] = createSignal<SourceSel | null>(null);
  /** The last area picked to record (offered in the picker until another is picked). */
  const [area, setArea] = createSignal<AreaSel | null>(null);
  const [pickingArea, setPickingArea] = createSignal(false);
  let sourceSelect: HTMLSelectElement | undefined;
  const [devices, setDevices] = createSignal<AudioDevices>({ mic: null, system: null });
  const [phase, setPhase] = createSignal<Phase>("idle");
  const [status, setStatus] = createSignal<Status | null>(null);
  const [last, setLast] = createSignal<LastItem | null>(null);
  const [cameras, setCameras] = createSignal<CameraInfo[] | null>(null);
  const [shooting, setShooting] = createSignal(false);
  const [toast, setToast] = createSignal<string | null>(null);
  const [shortcutErr, setShortcutErr] = createSignal<Partial<Record<ShortcutAction, string | null>>>({});
  /** The editing after each recording, by file: its progress, then what it made. */
  const [edits, setEdits] = createStore<Record<string, EditState>>({});
  /** A new editing of `path` starts: its state replaces the old one (a store
   *  update would keep the old one's `done`). */
  function freshEdit(path: string, st: EditState) {
    setEdits({ [path]: undefined } as unknown as Record<string, EditState>);
    setEdits(path, st);
  }
  /** Editings that failed, or that Rekko closed before they were done (other than the last recording's, shown with it). */
  const [unfinished, setUnfinished] = createSignal<UnfinishedEdit[]>([]);
  const unfinishedShown = () => unfinished().filter((u) => u.request.path !== lastPathOrNull() && !(edits[u.request.path] && !("done" in edits[u.request.path])));
  /** The message an editing stopped by the person ends with (no Try again for it). */
  const STOPPED_TEXT = "Editing was stopped.";
  /** Starts an editing again: after a first try it runs on the processor only. */
  async function retryEditNow(target: string, path: string, quiet = false) {
    freshEdit(path, { label: "Waiting to edit", percent: 0 });
    setUnfinished((u) => u.filter((x) => x.target !== target));
    try {
      await api.retryEdit(target);
    } catch (e) {
      setEdits(path, { done: true, result: null, error: (e as Error).message, target });
      if (!quiet) setError((e as Error).message);
    }
  }
  async function dismissUnfinished(target: string) {
    setUnfinished((u) => u.filter((x) => x.target !== target));
    await api.forgetEdit(target).catch(() => undefined);
  }
  /** At start: recordings Rekko was writing when it closed or crashed are saved, and editings it didn't finish start again. */
  async function pickUpUnfinished() {
    const lines: string[] = [];
    const nameOf = (p: string) => `“${fileName(p).replace(/\.(mp4|wmv|m4a|mp3|wav|flac|wma)$/i, "")}”`;
    const screenPrefs = { ...prefs, mode: "screen" as const };
    const recovered = await api.recoverRecordings().catch(() => []);
    for (const r of recovered) {
      const editing = r.video && r.editable && !!recordFinish(screenPrefs);
      const time = r.durationMs ? formatTimecode(r.durationMs).main : null;
      lines.push(
        r.saved
          ? `Rekko was closed during the recording ${nameOf(r.path)}, and it was saved.`
          : `Rekko closed during the recording ${nameOf(r.path)}. ${time ? `The ${time} recorded before that were saved.` : "What was recorded was saved."}`,
      );
      if (editing) {
        lines.push("Its edited copy is being made.");
        void makeFinishedCopy(r.path, screenPrefs);
      }
    }
    const list = await api.unfinishedEdits().catch(() => [] as UnfinishedEdit[]);
    // Interrupted once: made again by itself (on the processor). Twice, or failed: the person decides.
    const again = list.filter((u) => u.state === "interrupted" && u.attempts < 2);
    for (const u of again) {
      lines.push(`Rekko closed before the edited copy of ${nameOf(u.request.path)} was made, so it's being made again.`);
      void retryEditNow(u.target, u.request.path, true);
    }
    setUnfinished(list.filter((u) => !again.includes(u)));
    if (lines.length) setNotice(lines.join(" "));
  }
  /** The editing whose steps are shown in a popup. */
  const [editOpen, setEditOpen] = createSignal<string | null>(null);
  /** The editing of the last recording, if any. */
  const lastEdit = () => {
    const l = last();
    return l?.kind === "take" ? (edits[l.take.path] ?? null) : null;
  };
  /** The last recording's editing, once it is over (with something to show). */
  const lastDone = () => {
    const st = lastEdit();
    return st && "done" in st && (st.error || st.result) ? st : null;
  };
  const editingNow = (l: LastItem) => l.kind === "take" && !!edits[l.take.path] && !("done" in edits[l.take.path]);
  /** One line on what the editing changed. */
  function editSummary(r: Edited): string {
    const made: string[] = [];
    if (r.edited) made.push("Video edited");
    if (r.subtitlesPath) made.push("subtitles added");
    if (r.subtitleFiles?.length) made.push(r.subtitleFiles.length === 1 ? "subtitle file saved" : `${r.subtitleFiles.length} subtitle files saved`);
    if (r.shortPath) made.push("Short saved");
    if (r.shortPaths?.length) made.push(r.shortPaths.length === 1 ? "1 Short of the best moment saved" : `${r.shortPaths.length} Shorts of the best moments saved`);
    if (r.chaptersPath) made.push("chapter list saved");
    if (r.youtube) made.push("YouTube title, description and tags written");
    const line = made.join(", ");
    return line ? line.charAt(0).toUpperCase() + line.slice(1) + "." : "Nothing needed changing.";
  }
  async function copyChapters(text: string) {
    await copyText(text, "Chapters copied. Paste them in the YouTube description.", "the chapters");
  }
  async function copyText(text: string, done: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      flash(done);
    } catch {
      setError(`Couldn't copy ${what}.`);
    }
  }
  /** A recording is being edited (or waits for it). */
  const editing = () => Object.values(edits).some((e) => !("done" in e));
  /** Editings not over yet, in the order they were asked for. */
  const editQueue = () => Object.entries(edits).filter((e): e is [string, Exclude<EditState, { done: true }>] => !("done" in e[1]));
  const lastPathOrNull = () => {
    const l = last();
    return l?.kind === "take" ? l.take.path : null;
  };
  /** The speech model for subtitles. */
  const [model, setModel] = createSignal<ModelStatus & { done: number; total: number; error: string | null }>({
    ready: false,
    downloading: false,
    supported: true,
    done: 0,
    total: 0,
    error: null,
  });
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [paused, setPaused] = createSignal(false);
  const [confirmReq, setConfirmReq] = createSignal<ConfirmReq | null>(null);
  const [library, setLibrary] = createSignal<Recording[] | null>(null);
  const [selecting, setSelecting] = createSignal(false);
  const [picked, setPicked] = createSignal<Set<string>>(new Set());
  const [shotMenu, setShotMenu] = createSignal(false);
  const [folderMenu, setFolderMenu] = createSignal(false);

  const busy = () => phase() !== "idle";
  const recording = () => phase() === "recording" || phase() === "stopping" || phase() === "restarting";
  const audioOnly = () => prefs.mode === "audio";
  const cameraCount = () => cameras()?.length ?? null;

  /** Settings → Audio → Test my microphone: the microphone stays open for it. */
  const [micTestOpen, setMicTestOpen] = createSignal(false);
  const [micTest, setMicTest] = createSignal<MicTestState>({ step: "idle" });
  /** Live input levels for the rows; the inputs stay open only on the main screen (and for the microphone test). */
  const levels = createLiveLevels(() => ({ mic: (prefs.mic && view() === "main") || micTestOpen(), system: prefs.system && view() === "main" }));

  /** Records a few seconds of the microphone, then offers them as they came in and cleaned up. */
  async function runMicTest() {
    if (busy() || micTestOpen()) return;
    setMicTestOpen(true);
    setMicTest({ step: "opening" });
    let tick: ReturnType<typeof setInterval> | undefined;
    try {
      for (let i = 0; i < 60 && !levels().micReady; i++) await new Promise((r) => setTimeout(r, 100));
      const issue = levels().micIssue;
      if (!levels().micReady || issue) throw new Error(issue?.text ?? "The microphone didn't start.");
      const started = Date.now();
      setMicTest({ step: "listening", left: MIC_TEST_SECS });
      tick = setInterval(() => setMicTest({ step: "listening", left: Math.max(1, Math.ceil(MIC_TEST_SECS - (Date.now() - started) / 1000)) }), 250);
      const used = micTestVoice(prefs);
      const result = await api.micTest(MIC_TEST_SECS, used.voice);
      setMicTest({ step: "done", result, suggested: used.suggested });
    } catch (e) {
      setMicTest({ step: "error", error: e instanceof Error ? e.message : String(e) });
    } finally {
      if (tick) clearInterval(tick);
      setMicTestOpen(false);
    }
  }
  /** The microphone was just turned on and doesn't capture yet: recording waits for it. */
  const micStarting = () => prefs.mic && view() === "main" && phase() === "idle" && !levels().micReady;

  /** Which options can be used right now (see model.ts). */
  const gates = createMemo(() =>
    availability(prefs, {
      busy: busy(),
      shooting: shooting(),
      cameras: cameraCount(),
      captureSupported: info()?.capabilities?.capture_supported !== false,
      hasSource: !!selected(),
      micStarting: micStarting(),
    }),
  );
  const cursorToggle = () => info()?.capabilities?.cursor_toggle !== false;
  const showCamera = () => cameraInUse(prefs, cameraCount());
  /** What this PC has, read once, for the camera notice. */
  let specs: Promise<PcSpecs | null> | null = null;
  /** The camera switch. On a PC below what the camera asks for, turning it on says so in a popup (once per launch). */
  let cameraWarned = false;
  const setCamera = (on: boolean) => {
    save("camera", on);
    if (!on || cameraWarned) return;
    specs ??= api.pcSpecs().catch(() => null);
    void specs.then((s) => {
      const weak = cameraWeakPoints(s);
      if (!weak.length || cameraWarned || !prefs.camera) return;
      cameraWarned = true;
      void ask({ ...cameraNotice(weak), ok: "OK", alert: true });
    });
  };

  /** The live camera bubble on screen: shown whenever the camera is on, before and during a recording. */
  const bubble = bubbleQueue<BubbleOptions>(api.cameraBubble, (m) => setError(m));
  createEffect(() => void bubble.push(bubbleOptions(prefs, cameraCount(), selected())));
  onCleanup(() => void bubble.push(null));


  /** What a screenshot captures: a window when one is picked, else a whole screen. */
  const shotIsWindow = () => screenshotSource(prefs, selected())?.kind === "window";

  const selectedCamera = () => {
    const list = cameras() ?? [];
    return (list.find((c) => c.id === prefs.cameraId) ?? list[0])?.id ?? "";
  };
  const cameraName = () => {
    const list = cameras() ?? [];
    return (list.find((c) => c.id === prefs.cameraId) ?? list[0])?.name ?? "Camera";
  };

  let toastTimer: number | undefined;
  function flash(msg: string) {
    setToast(msg);
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => setToast(null), 2500);
  }

  /** Shows the in-app confirm dialog; resolves true if the user agrees. */
  /** The newest release when it is newer than this Rekko. */
  const [newVersion, setNewVersion] = createSignal<Latest | null>(null);
  /** Download progress (percent) while an update downloads. */
  const [updating, setUpdating] = createSignal<number | null>(null);
  /** The update is downloaded and installs once nothing is in progress. */
  const [updateReady, setUpdateReady] = createSignal(false);
  /** The person (or the automatic setting) asked for the update. */
  const [wantUpdate, setWantUpdate] = createSignal(false);
  /** The installer started: Rekko closes in a moment. */
  const [applyingUpdate, setApplyingUpdate] = createSignal(false);
  const [checkingUpdate, setCheckingUpdate] = createSignal(false);
  /** The result of the last manual check, shown in Settings. */
  const [updateMsg, setUpdateMsg] = createSignal<string | null>(null);
  /** The "new version" banner was closed for this version. */
  const [updateHidden, setUpdateHidden] = createSignal(false);
  const newTag = () => newVersion()?.tag.replace(/^v/i, "") ?? "";

  /** Asks GitHub for a newer Rekko. At launch it stays quiet unless there is one. */
  async function checkUpdate(manual: boolean) {
    // A version being installed (maybe an older one picked in Settings) stays the one shown.
    if (checkingUpdate() || wantUpdate()) return;
    setCheckingUpdate(true);
    if (manual) setUpdateMsg(null);
    try {
      const u = await api.checkUpdate();
      if (!isNewer(u.tag, info()?.version ?? "")) {
        setNewVersion(null);
        if (manual) setUpdateMsg("Rekko is up to date.");
        return;
      }
      setNewVersion(u);
      setUpdateHidden(!manual && localStorage.getItem("rekko.skipUpdate") === u.tag);
    } catch (e) {
      if (manual) setUpdateMsg(`Couldn't check for updates: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setCheckingUpdate(false);
    }
  }

  /** Downloads the new version (also during a recording); it installs, and
   *  Rekko restarts, only once no recording and no editing is in progress. */
  async function installUpdate() {
    const u = newVersion();
    if (!u) return;
    setWantUpdate(true);
    setUpdateMsg(null);
    if (updateReady() || updating() !== null) return;
    setUpdating(0);
    try {
      await api.downloadUpdate(u);
      setUpdateReady(true);
    } catch (e) {
      setWantUpdate(false);
      const msg = `Couldn't download the update: ${e instanceof Error ? e.message : String(e)}`;
      setUpdateMsg(msg);
      setError(msg);
    } finally {
      setUpdating(null);
    }
  }

  /** What is in progress and holds the update back, if anything. */
  const updateBlocker = () => (phase() !== "idle" ? "the recording" : editing() ? "the editing" : null);

  // The downloaded update installs as soon as nothing is in progress.
  createEffect(() => {
    if (!wantUpdate() || !updateReady() || applyingUpdate() || updateBlocker()) return;
    setApplyingUpdate(true);
    api.applyUpdate().catch((e) => {
      setApplyingUpdate(false);
      const msg = e instanceof Error ? e.message : String(e);
      // Something started in the meantime: the effect tries again once it's over.
      if (/will update once/i.test(msg)) return;
      setWantUpdate(false);
      setUpdateMsg(`Couldn't install the update: ${msg}`);
      setError(`Couldn't install the update: ${msg}`);
    });
  });

  function hideUpdate() {
    const u = newVersion();
    if (u) localStorage.setItem("rekko.skipUpdate", u.tag);
    setUpdateHidden(true);
  }

  // Automatic updates: download at once, install once nothing is in progress. One try per launch.
  let autoTried = false;
  createEffect(() => {
    if (!prefs.autoUpdate || !newVersion() || autoTried) return;
    autoTried = true;
    void installUpdate();
  });

  /** One line on where the update stands, or null when it hasn't been asked for. */
  const updateProgress = () => {
    const pct = updating();
    if (pct !== null) return `Downloading Rekko ${newTag()}… ${pct}%`;
    if (applyingUpdate()) return `Installing Rekko ${newTag()}. Rekko restarts in a moment.`;
    if (wantUpdate() && updateReady()) {
      const b = updateBlocker();
      return b ? `Rekko ${newTag()} is ready. It installs and Rekko restarts once ${b} is over.` : `Installing Rekko ${newTag()}…`;
    }
    return null;
  };

  /** Settings → Updates → Other versions: the published versions, once asked for. */
  const [releases, setReleases] = createSignal<Latest[] | null>(null);
  const [loadingReleases, setLoadingReleases] = createSignal(false);
  const [pickedVersion, setPickedVersion] = createSignal("");
  const versionOf = (tag: string) => tag.replace(/^v/i, "");
  async function loadReleases() {
    setLoadingReleases(true);
    setUpdateMsg(null);
    try {
      const list = (await api.listReleases()).filter((r) => versionOf(r.tag) !== (info()?.version ?? ""));
      setReleases(list);
      setPickedVersion(list.find((r) => !isNewer(r.tag, info()?.version ?? ""))?.tag ?? list[0]?.tag ?? "");
    } catch (e) {
      setUpdateMsg(`Couldn't list the versions: ${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setLoadingReleases(false);
    }
  }
  /** Installs the version picked (older or newer); Rekko restarts in it. */
  async function installVersion(tag: string) {
    const r = releases()?.find((x) => x.tag === tag);
    if (!r) return;
    const v = versionOf(tag);
    const older = !isNewer(tag, info()?.version ?? "");
    const ok = await ask({
      title: `Install Rekko ${v}?`,
      body: older
        ? `Rekko goes back to ${v} and restarts once no recording or editing is in progress. Settings that ${v} doesn't have go back to their defaults there. Install automatically is turned off so Rekko stays on ${v}; Settings → Updates → Check now brings the newest version back.`
        : `Rekko changes to ${v} and restarts once no recording or editing is in progress.`,
      ok: `Install ${v}`,
      cancel: "Cancel",
    });
    if (!ok) return;
    if (older) save("autoUpdate", false);
    const before = newVersion();
    setNewVersion(r);
    setUpdateHidden(false);
    await installUpdate();
    if (!wantUpdate()) setNewVersion(before);
  }

  /** What Settings says about updates. */
  const updateStatus = () => {
    const p = updateProgress();
    if (p) return p;
    if (newVersion()) return `Rekko ${newTag()} is available.`;
    return updateMsg() ?? (checkingUpdate() ? "Checking…" : `You have Rekko ${info()?.version ?? ""}.`);
  };

  /** Shows a popup for each setting the last change put in conflict, with a fix. */
  function advise(before: Prefs) {
    const fresh = adviceFor(before, prefs).filter((a) => !advising.some((b) => b.id === a.id));
    if (!fresh.length) return;
    const idle = advising.length === 0;
    advising.push(...fresh);
    if (idle) void nextAdvice();
  }
  async function nextAdvice() {
    while (advising.length) {
      const a = advising[0];
      const fix = await ask({ title: a.title, body: a.body, ok: a.fix.label, cancel: a.keep });
      advising.shift();
      if (fix) {
        setPrefs(a.fix.changes);
        store();
      }
    }
  }

  /** Stops an editing at once, after a warning; the recording stays as it was recorded. */
  async function stopEditing(path: string) {
    const ok = await ask({
      title: "Stop editing this video?",
      body: "The editing stops right away and nothing of it is kept. The recording stays as it was recorded, without the edits.",
      ok: "Stop editing",
      cancel: "Keep editing",
      danger: true,
    });
    if (!ok) return;
    if (editOpen() === path) setEditOpen(null);
    await api.cancelEditing(path).catch(() => {});
  }

  function ask(req: Omit<ConfirmReq, "resolve">): Promise<boolean> {
    confirmReq()?.resolve(false);
    return new Promise((resolve) =>
      setConfirmReq({
        ...req,
        resolve: (ok) => {
          setConfirmReq(null);
          resolve(ok);
        },
      }),
    );
  }

  const selectValue = () => {
    if (audioOnly()) return "audio:";
    const s = selected();
    if (!s) return "";
    return s.kind === "area" ? "area:current" : `${s.kind}:${s.id}`;
  };
  // Keep the picker showing the current source, also after a cancelled
  // area selection and once a new area's option exists.
  createEffect(() => {
    const v = selectValue();
    area();
    sources();
    if (sourceSelect && sourceSelect.value !== v) sourceSelect.value = v;
  });
  const sourceDetail = createMemo(() => {
    if (audioOnly()) {
      const what = prefs.mic && prefs.system ? "Microphone and system sound" : prefs.mic ? "Microphone" : prefs.system ? "System sound" : "Nothing selected";
      const fmt = AUDIO_FORMATS.find((f) => f.id === usableFormat(prefs.audioFormat, DEFAULT_PREFS.audioFormat, info()?.formats));
      return `${what} · ${fmt?.label ?? "M4A"}`;
    }
    const s = selected();
    if (!s) return "";
    if (s.kind === "area") return `Top-left corner at ${s.x}, ${s.y}`;
    if (s.kind === "monitor") {
      const m = sources().monitors.find((m) => m.id === s.id);
      return m ? screenSizeLine(m.width, m.height, m.primary, prefs.resolution) : "";
    }
    const w = sources().windows.find((w) => w.id === s.id);
    return w ? (w.process || "window").replace(/\.exe$/i, "") : "";
  });

  /** The size of the picture being recorded, to grey out resolutions bigger than it. */
  const sourceSize = createMemo((): { width: number; height: number; what: string } | null => {
    const s = selected();
    if (!s) return null;
    if (s.kind === "area") return { width: s.width, height: s.height, what: "area" };
    if (s.kind === "monitor") {
      const m = sources().monitors.find((m) => m.id === s.id);
      return m ? { width: m.width, height: m.height, what: "screen" } : null;
    }
    const w = sources().windows.find((w) => w.id === s.id);
    return w && w.height > 0 ? { width: w.width, height: w.height, what: "window" } : null;
  });

  async function refreshSources() {
    try {
      const s = await api.listSources();
      setSources(s);
      const cur = selected();
      const a = area();
      if (a && !sourceExists(a, s)) setArea(null);
      if (!cur || !sourceExists(cur, s)) {
        const primary = s.monitors.find((m) => m.primary) ?? s.monitors[0];
        setSelected(primary ? { kind: "monitor", id: primary.id } : null);
      }
    } catch (e) {
      setError((e as Error).message);
    }
  }

  async function refreshDevices() {
    setDevices(await api.audioDevices().catch(() => devices()));
  }

  async function refreshCameras() {
    const list = await api.listCameras().catch(() => null);
    if (list) setCameras(list);
  }

  function pickSource(v: string) {
    const i = v.indexOf(":");
    const kind = v.slice(0, i);
    const rest = v.slice(i + 1);
    if (kind === "audio") return save("mode", "audio");
    if (kind === "area") {
      const a = area();
      if (rest === "current" && a) {
        save("mode", "screen");
        setSelected(a);
      } else {
        void selectArea();
      }
      return;
    }
    save("mode", "screen");
    setSelected({ kind: kind as "monitor" | "window", id: rest });
  }

  /** Lets the user drag out an area to record on the current screen (or the primary screen). */
  async function selectArea() {
    if (pickingArea()) return;
    setPickingArea(true);
    setError(null);
    // Keep this window out of the frozen picture.
    const hide = !prefs.hideSelf;
    try {
      if (hide) await api.setExcludeFromCapture(true).catch(() => false);
      const picked = await api.selectArea();
      if (picked) {
        const a: AreaSel = { kind: "area", ...picked };
        setArea(a);
        save("mode", "screen");
        setSelected(a);
      }
    } catch (e) {
      setError((e as Error).message);
    } finally {
      if (hide) await api.setExcludeFromCapture(false).catch(() => false);
      setPickingArea(false);
    }
  }

  /** Registers the global shortcuts from the settings (null = turn off). */
  async function applyShortcuts(off = false) {
    const keys = activeShortcuts(prefs);
    if (off) for (const a of Object.keys(keys) as ShortcutAction[]) keys[a] = null;
    try {
      const r = await api.setShortcuts(keys);
      if (!off) {
        const errs: Partial<Record<ShortcutAction, string | null>> = {};
        for (const a of Object.keys(r) as ShortcutAction[]) errs[a] = r[a]?.error ?? null;
        setShortcutErr(errs);
      }
    } catch (e) {
      if (!off) setShortcutErr({ record: (e as Error).message });
    }
  }
  // A feature switched on or off takes or frees its shortcut.
  createEffect(
    on(
      () => JSON.stringify(activeShortcuts(prefs)),
      () => void applyShortcuts(),
      { defer: true },
    ),
  );

  /** Puts every setting back to its default, after asking once. */
  async function resetAll() {
    const ok = await ask({
      title: "Reset all settings?",
      body: "Every setting goes back to its recommended value, including shortcuts, formats and save folders. Your recordings are kept.",
      ok: "Reset",
      danger: true,
    });
    if (!ok) return;
    const dirs = await api.defaultDirs().catch(() => null);
    const next = resetPrefs({ ...prefs }, dirs);
    setPrefs(next);
    localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
    setShortcutErr({});
    void applyShortcuts();
    void api.setExcludeFromCapture(prefs.hideSelf).catch(() => false);
  }

  /** Saves a new shortcut; returns why it can't be used, if so. */
  function changeShortcut(key: ShortcutKey, value: string): string | null {
    const clash = shortcutClash(prefs, key, value);
    if (clash) return clash;
    save(key, value);
    return null;
  }

  /** Subtitles need the speech model: fetch it the first time they are turned on. */
  async function refreshModel() {
    const st = await api.subtitleModelStatus().catch(() => null);
    if (st) setModel((m) => ({ ...m, ...st }));
  }
  async function downloadModel() {
    setModel((m) => ({ ...m, downloading: true, error: null, done: 0, total: 0 }));
    try {
      await api.downloadSubtitleModel();
    } catch (e) {
      setModel((m) => ({ ...m, downloading: false, error: (e as Error).message }));
    }
  }
  /** The language spoken, as Settings names it, for the subtitle file choice. */
  const spokenName = () => {
    const name = SUBTITLE_LANGUAGES.find(([c]) => c === prefs.subtitleLanguage)?.[1];
    return prefs.subtitleLanguage === "auto" || !name ? "Language spoken" : `${name} (spoken)`;
  };
  /** Fetches the speech model when a setting that listens is turned on. */
  function needModel(on: boolean) {
    if (on && model().supported && !model().ready && !model().downloading) void downloadModel();
  }
  function setSubtitles(on: boolean) {
    save("subtitles", on);
    needModel(on);
  }
  const modelNote = () => {
    const m = model();
    if (!m.supported) return "This processor can't run the speech model.";
    if (m.ready) return "Speech model ready. It runs on this PC; nothing is sent online.";
    if (m.downloading) {
      const pct = m.total ? Math.floor((m.done * 100) / m.total) : 0;
      return `Downloading the speech model… ${pct}%${m.total ? ` of ${formatBytes(m.total)}` : ""}`;
    }
    if (m.error) return `The speech model didn't download: ${m.error}`;
    return "The speech model (about 190 MB) downloads once, the first time.";
  };

  /** Picks the logo shown in the intro and outro. */
  async function pickLogo() {
    const file = await openDialog({ title: "Pick your logo", filters: [{ name: "Pictures", extensions: ["png", "jpg", "jpeg"] }] });
    if (typeof file === "string") save("introLogo", file);
  }

  /** Picks the music played under the intro and outro. */
  async function pickMusic() {
    const file = await openDialog({ title: "Pick the music", filters: [{ name: "Music", extensions: ["mp3", "m4a", "aac", "wav", "wma"] }] });
    if (typeof file === "string") save("cardMusic", file);
  }

  /** The live picture of the intro or outro in Settings. */
  const [cardShown, setCardShown] = createSignal<"intro" | "outro">("intro");
  const [cardPicture, setCardPicture] = createSignal<string | null>(null);
  let previewTimer: number | undefined;
  let previewAsk = 0;
  createEffect(() => {
    if (settingsTab() !== "Intro & outro") return;
    const outro = cardShown() === "outro";
    // Shown even while that card is switched off, so it can be set up first.
    const fx = { ...effectsOf(prefs), intro: true, outro: true };
    const ask = ++previewAsk;
    window.clearTimeout(previewTimer);
    previewTimer = window.setTimeout(() => {
      api
        .cardPreview(fx, outro)
        .then((url) => ask === previewAsk && setCardPicture(url))
        .catch(() => ask === previewAsk && setCardPicture(null));
    }, 200);
  });
  onCleanup(() => window.clearTimeout(previewTimer));

  /** The colours in use: "system" follows Windows. */
  const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
  const [systemDark, setSystemDark] = createSignal(darkQuery.matches);
  const onScheme = (e: MediaQueryListEvent) => setSystemDark(e.matches);
  darkQuery.addEventListener("change", onScheme);
  onCleanup(() => darkQuery.removeEventListener("change", onScheme));
  const theme = () => (prefs.appTheme === "system" ? (systemDark() ? "dark" : "light") : prefs.appTheme);
  createEffect(() => {
    document.documentElement.dataset.theme = theme();
  });

  // Camera background blur is read by the camera thread.
  createEffect(() => void api.setCameraBackground(prefs.cameraBackground).catch(() => {}));

  let pollTimer: number | undefined;
  function startPolling() {
    stopPolling();
    pollTimer = window.setInterval(async () => {
      try {
        const s = await api.status();
        if (phase() === "restarting") return;
        setStatus(s);
        setPaused(s.paused);
        if (s.notice) setNotice(s.notice);
        if (armed) {
          // Prepared and waiting for the countdown to reach zero.
          if (s.state === "ended") return void (await cancelCountdown(s.error ?? "Recording stopped before it started."));
          if (s.ready && phase() === "starting") void runCountdown();
          if (s.state === "recording") {
            armed = false;
            countdownSent = false;
            setCount(0);
            setPhase("recording");
          }
          return;
        }
        if (s.state === "recording" && phase() === "starting") setPhase("recording");
        if (s.state === "ended" && (phase() === "recording" || phase() === "starting")) {
          // The recorded window was closed (or recording can't go on): save what we have.
          await stopRecording(s.error);
        }
      } catch {
        /* transient */
      }
    }, 100);
  }
  function stopPolling() {
    if (pollTimer !== undefined) window.clearInterval(pollTimer);
    pollTimer = undefined;
  }

  /** Seconds left in the countdown before recording. */
  const [count, setCount] = createSignal(0);
  /**
   * True while a recording is prepared but held until the countdown ends.
   * Capture, encoder and audio get ready first, so the recording starts
   * right at zero instead of a few seconds after it.
   */
  let armed = false;
  let countdownSent = false;

  /** Starts recording, after the countdown when one is set. */
  async function beginRecording() {
    if (!(await micCheck())) return;
    const secs = prefs.recordCountdown;
    void startRecording(secs > 0);
  }

  /**
   * Subtitles, silence removal and redo work from the voice: with the
   * microphone off they do nothing. Offers to turn it on first, and waits
   * for it to start. False when the recording shouldn't start now.
   */
  async function micCheck(): Promise<boolean> {
    const uses = needsMic(prefs);
    if (prefs.mic || audioOnly() || !uses.length || !gates().mic.on) return true;
    const turnOn = await ask({
      title: "The microphone is off",
      body: `${listOf(uses).replace(/^./, (c) => c.toUpperCase())} ${uses.length > 1 ? "work" : "works"} from your voice, so ${uses.length > 1 ? "they" : "it"} won't do anything in this video without the microphone.`,
      ok: "Turn on the microphone",
      cancel: "Record without it",
    });
    if (!turnOn) return true;
    save("mic", true);
    for (let i = 0; i < 100 && !levels().micReady; i++) await new Promise((r) => setTimeout(r, 100));
    if (!levels().micReady) {
      setNotice("The microphone is on. Press record once its wave moves.");
      return false;
    }
    return gates().record.on && phase() === "idle";
  }

  /** The prepared recording is ready: show the countdown on the screen. */
  async function runCountdown() {
    if (countdownSent) return;
    countdownSent = true;
    setCount(prefs.recordCountdown);
    setPhase("counting");
    try {
      await api.startCountdown(prefs.recordCountdown, audioOnly() ? null : selected());
    } catch (e) {
      await cancelCountdown();
      setError((e as Error).message);
    }
  }

  /** Stops the countdown and throws away the prepared recording. */
  async function cancelCountdown(reason?: string | null) {
    if (!armed) return;
    armed = false;
    countdownSent = false;
    stopPolling();
    setPhase("stopping");
    await api.cancelCountdown().catch(() => undefined);
    await api.discard().catch(() => undefined);
    setCount(0);
    setStatus(null);
    setPhase("idle");
    if (reason) setError(reason);
  }

  async function startRecording(withCountdown = false) {
    const gate = gates().record;
    if (!gate.on) {
      setError(gate.why ?? "Can't record right now.");
      return;
    }
    setError(null);
    setNotice(null);
    setStatus(null);
    setPaused(false);
    setLast(null);
    armed = withCountdown;
    countdownSent = false;
    setPhase("starting");
    try {
      const res = await api.start({ ...recordOptions(prefs, selected(), cameraCount(), info()?.formats), armed: withCountdown });
      setDevices((d) => ({ mic: res.devices.mic ?? d.mic, system: res.devices.system ?? d.system }));
      startPolling();
    } catch (e) {
      armed = false;
      setPhase("idle");
      setError((e as Error).message);
    }
  }

  /** Studio makes the video of a recording that just stopped (Make it right after recording). */
  async function makeAfterRecording(path: string) {
    if (needsWords(prefs) && !model().ready) {
      needModel(true);
      setEdits(path, { done: true, result: null, error: "The speech model isn't ready yet, so the video wasn't made. Open it in Rekko Editor once the model is downloaded." });
      return;
    }
    freshEdit(path, { label: "Waiting to edit", percent: 0 });
    try {
      await api.studioMake(path, effectsOf(prefs), studioPlan(prefs, [0, 0], null, new Set()));
    } catch (e) {
      setEdits(path, { done: true, result: null, error: (e as Error).message });
    }
  }

  /** Settings → Tools → After recording: the smart zoom and the cursor highlight, made as soon as a recording stops. */
  async function finishRecording(path: string) {
    await makeFinishedCopy(path, prefs);
  }

  /** The edited copy of `path` with the After recording settings of `p` (false: none is on). */
  async function makeFinishedCopy(path: string, p: Prefs): Promise<boolean> {
    const fx = recordFinish(p);
    if (!fx) return false;
    freshEdit(path, { label: "Waiting to edit", percent: 0 });
    try {
      await api.studioMake(path, fx, recordFinishPlan(p));
    } catch (e) {
      setEdits(path, { done: true, result: null, error: (e as Error).message });
    }
    return true;
  }

  /** Recordings: makes the edited copy of a recording that has none (or whose copy wasn't made). */
  async function makeEditedCopy(path: string) {
    const made = await makeFinishedCopy(path, { ...prefs, mode: "screen" });
    if (!made) setError("Turn on Smart zoom, Cursor highlight or another option in Settings → Tools → After recording first.");
    else flash("Making the edited copy. It shows here once it's done.");
  }

  /** Where Rekko Editor is on this PC (checked when Settings opens). */
  const [editorAt, setEditorAt] = createSignal<string | null>(null);
  createEffect(
    on(view, (v) => {
      if (v === "settings") api.editorStatus(localStorage.getItem(EDITOR_PATH_KEY)).then(setEditorAt).catch(() => setEditorAt(null));
    }),
  );

  /** The Studio projects kept here before Rekko Editor existed, handed over to it. */
  function studioProjects(): { path: string; project: unknown }[] {
    const out: { path: string; project: unknown }[] = [];
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (!k?.startsWith(STUDIO_PREFIX)) continue;
      try {
        out.push({ path: k.slice(STUDIO_PREFIX.length), project: JSON.parse(localStorage.getItem(k) ?? "null") });
      } catch {
        /* a broken entry: skip it */
      }
    }
    return out;
  }

  /** Opens a recording (or nothing) in Rekko Editor, the editing add-on; offers to get it when it isn't on this PC. */
  async function openStudio(path: string | null) {
    const picked = localStorage.getItem(EDITOR_PATH_KEY);
    try {
      await api.openEditor(path, picked, { ...prefs }, studioProjects());
      return;
    } catch (e) {
      if ((e as Error).message !== "not installed") {
        setError((e as Error).message);
        return;
      }
    }
    const get = await ask({
      title: "Rekko Editor isn't installed",
      body: "Editing is done in Rekko Editor, a free add-on: cuts, zoom, cursor highlight, subtitles, music, intro and outro, Shorts. Install it, then open the recording again. Your settings and edits come along.",
      ok: "Get Rekko Editor",
      cancel: "I have it",
    });
    if (get) {
      api.openUrl(EDITOR_URL).catch((e) => setError(e.message));
      return;
    }
    const file = await openDialog({ title: "Where is Rekko Editor?", filters: [{ name: "Rekko Editor", extensions: ["exe"] }] });
    if (typeof file !== "string") return;
    if (!/rekko[ -]?editor/i.test(file.split(/[\\/]/).pop() ?? "")) {
      setError("That isn't Rekko Editor. Pick Rekko Editor.exe or rekko-editor.exe.");
      return;
    }
    localStorage.setItem(EDITOR_PATH_KEY, file);
    api.openEditor(path, file, { ...prefs }, studioProjects()).catch((e) => setError(e.message));
  }

  async function stopRecording(reason?: string | null) {
    if (phase() === "stopping") return;
    stopPolling();
    setPhase("stopping");
    try {
      const done = await api.stop();
      setLast({ kind: "take", take: done });
      if (recordFinish(prefs) && done.width > 0 && done.parts.length <= 1) void finishRecording(done.path);
      if (done.gpu_failed) save("gpuBad", true);
      const msg = reason ?? done.warning;
      if (msg) setNotice(msg);
    } catch (e) {
      const err = e as ApiError;
      if (err.gpuFailed && prefs.encoder !== "cpu") save("gpuBad", true);
      setError(reason ?? err.message);
    } finally {
      setPhase("idle");
      setStatus(null);
      setPaused(false);
    }
  }

  async function togglePause() {
    if (phase() !== "recording") return;
    const next = !paused();
    setPaused(next);
    try {
      await api.pause(next);
    } catch (e) {
      setPaused(!next);
      setError((e as Error).message);
    }
  }

  /** Throws the current take away and starts a fresh one with the same settings, after the countdown when one is set. */
  async function restart() {
    if (phase() !== "recording") return;
    if ((status()?.elapsed_ms ?? 0) > RESTART_CONFIRM_MS) {
      const ok = await ask({
        title: "Start over?",
        body: `This recording (${tc().main}) will be thrown away.`,
        ok: "Start over",
        danger: true,
      });
      if (!ok || phase() !== "recording") return;
    }
    stopPolling();
    setPhase("restarting");
    try {
      await api.discard();
    } catch (e) {
      setPhase("idle");
      setStatus(null);
      setError((e as Error).message);
      return;
    }
    setPhase("idle");
    await startRecording(prefs.recordCountdown > 0);
  }

  /** Asks before deleting; `label` names a single item. */
  function confirmDelete(count: number, label?: string): Promise<boolean> {
    if (prefs.deleteWithoutAsking) return Promise.resolve(true);
    const one = label !== undefined;
    return ask({
      title: one ? "Delete recording?" : `Delete ${count} files?`,
      body: one ? `"${label}" will be moved to the Recycle Bin.` : "They will be moved to the Recycle Bin.",
      ok: "Delete",
      danger: true,
    });
  }

  /** Moves the files to the Recycle Bin in one call; false (and an error banner) if that failed. */
  async function removeFiles(paths: string[]): Promise<boolean> {
    try {
      await api.deleteRecordings(paths);
    } catch (e) {
      setError((e as Error).message);
      return false;
    }
    const l = last();
    if (l && lastPaths(l).some((p) => paths.includes(p))) setLast(null);
    return true;
  }

  async function deleteFiles(paths: string[], label: string): Promise<boolean> {
    return (await confirmDelete(paths.length, label)) && (await removeFiles(paths));
  }

  const lastPaths = (l: LastItem) => (l.kind === "shot" ? [l.shot.path] : l.take.parts.length ? l.take.parts : [l.take.path]);
  const lastPath = (l: LastItem) => (l.kind === "shot" ? l.shot.path : l.take.path);

  async function deleteLast() {
    const l = last();
    if (l) await deleteFiles(lastPaths(l), fileName(lastPath(l)));
  }

  async function takeScreenshot(kind: ShotKind) {
    setShotMenu(false);
    const gate = gates().screenshot;
    if (!gate.on) {
      if (!shooting()) setError(gate.why ?? "Can't take a screenshot right now.");
      return;
    }
    setShooting(true);
    setError(null);
    const source = screenshotSource(prefs, selected());
    // Rekko shows in the picture exactly as "Hide Rekko in recordings" says.
    try {
      const shot =
        kind === "area"
          ? await api.screenshotArea(prefs.cursor, prefs.screenshotDir)
          : await api.screenshot(source, prefs.cursor, prefs.screenshotDir);
      if (!shot) return; // area selection cancelled
      if (busy()) flash(`Screenshot saved: ${fileName(shot.path)}`);
      else setLast({ kind: "shot", shot });
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setShooting(false);
    }
  }

  const libraryPaths = createMemo(() => (library() ?? []).map((r) => r.path));

  /** A video recording with no edited copy next to it, and none being made. */
  function needsEditedCopy(r: Recording): boolean {
    if (r.kind !== "video" || r.made || !/\.mp4$/i.test(r.path)) return false;
    const st = edits[r.path];
    if (st && !("done" in st)) return false;
    const edited = r.path.replace(/\.mp4$/i, " - Edited.mp4").toLowerCase();
    return !libraryPaths().some((p) => p.toLowerCase() === edited);
  }

  async function refreshLibrary() {
    const dirs = libraryFolders(prefs);
    setLibrary(dirs.length ? await api.listRecordings(dirs).catch(() => []) : []);
    setPicked((p) => prune(p, libraryPaths()));
  }

  function openLibrary() {
    setFolderMenu(false);
    setLibrary(null);
    endSelecting();
    setView("library");
    void refreshLibrary();
  }

  function endSelecting() {
    setSelecting(false);
    setPicked(new Set<string>());
  }

  /** Drops deleted files from the list (and from the selection). */
  function forget(paths: string[]) {
    const gone = new Set(paths);
    setLibrary((l) => (l ?? []).filter((x) => !gone.has(x.path)));
    setPicked((p) => prune(p, libraryPaths()));
  }

  async function deleteItem(r: Recording) {
    if (await deleteFiles([r.path], r.name)) forget([r.path]);
  }

  async function deletePicked() {
    const paths = selectedPaths(picked(), libraryPaths());
    if (!paths.length) return;
    if (!(await confirmDelete(paths.length, paths.length === 1 ? fileName(paths[0]) : undefined))) return;
    if (await removeFiles(paths)) {
      forget(paths);
      endSelecting();
    } else {
      // Some files may be gone even though the delete failed.
      void refreshLibrary();
    }
  }

  const allPicked = () => allSelected(picked(), libraryPaths());

  function toggle() {
    if (confirmReq()) return;
    if (phase() === "idle") void beginRecording();
    else if (armed && (phase() === "counting" || phase() === "starting")) void cancelCountdown();
    else if (phase() === "recording" || phase() === "starting") void stopRecording();
  }

  const FOLDER_KEYS = { video: "videoDir", audio: "audioDir", screenshot: "screenshotDir" } as const;
  async function chooseFolder(kind: keyof typeof FOLDER_KEYS, title: string) {
    const current = folderFor(prefs, kind);
    const dir = await openDialog({ directory: true, defaultPath: current || undefined, title });
    if (typeof dir === "string") save(FOLDER_KEYS[kind], dir);
  }

  /** Folder of what the record button makes now. */
  const currentFolder = () => folderFor(prefs, audioOnly() ? "audio" : "video");

  onMount(async () => {
    const unlisten = await listen("hotkey-toggle", toggle);
    onCleanup(unlisten);
    const unlistenShot = await listen("hotkey-screenshot", () => {
      if (!confirmReq()) void takeScreenshot(prefs.shotShortcut);
    });
    onCleanup(unlistenShot);
    // The user dropped the camera bubble somewhere new: keep it there next time.
    const unlistenBubble = await listen<{ x: number; y: number }>("camera-bubble-moved", (e) => {
      const position = cameraPosition(e.payload);
      if (position) save("cameraPosition", position);
    });
    onCleanup(unlistenBubble);
    // Hotkeys of the live effects: a short word on what happened.
    const unlistenDraw = await listen<boolean>("drawing", (e) =>
      flash(e.payload ? "Drawing: 1 pen, 2 circle, 3 arrow. Esc when done." : "Drawing cleared"),
    );
    onCleanup(unlistenDraw);
    // The editing after a recording.
    const unlistenPost = await listen<PostProgress>("post-progress", (e) =>
      setEdits(e.payload.path, {
        label: e.payload.label,
        percent: e.payload.percent,
        detail: e.payload.detail,
        steps: [...e.payload.steps],
        step: e.payload.step,
        stepPercent: e.payload.stepPercent,
        secondsLeft: e.payload.secondsLeft,
      }),
    );
    onCleanup(unlistenPost);
    const unlistenPostDone = await listen<PostDone>("post-done", (e) => {
      const { path, target, result, error } = e.payload;
      setEdits(path, { done: true, result, error, target });
      // A failure of another recording than the last one: listed with Try again.
      if (error && !error.startsWith(STOPPED_TEXT) && path !== lastPathOrNull()) {
        void api.unfinishedEdits().then(setUnfinished).catch(() => undefined);
      }
      if (view() === "library") void refreshLibrary();
      const l = last();
      if (l?.kind === "take" && l.take.path === path && result?.edited && result.path === path) {
        setLast({ kind: "take", take: { ...l.take, size_bytes: result.sizeBytes, duration_ms: result.durationMs } });
      }
    });
    onCleanup(unlistenPostDone);
    // What Rekko left unfinished when it last closed (or crashed).
    void pickUpUnfinished();
    // The speech model download.
    const unlistenModel = await listen<{ done: number; total: number }>("model-progress", (e) =>
      setModel((m) => ({ ...m, downloading: true, done: e.payload.done, total: e.payload.total })),
    );
    onCleanup(unlistenModel);
    const unlistenModelDone = await listen<{ ok: boolean; error: string | null }>("model-done", (e) => {
      setModel((m) => ({ ...m, downloading: false, ready: e.payload.ok, error: e.payload.error }));
    });
    onCleanup(unlistenModelDone);
    void refreshModel();
    const unlistenUpdate = await listen<number>("update-progress", (e) => setUpdating(e.payload));
    onCleanup(unlistenUpdate);
    // The countdown on the screen: keep the number on the record button in step.
    const unlistenCount = await listen<number>("countdown", (e) => {
      if (phase() === "counting") setCount(e.payload);
    });
    onCleanup(unlistenCount);
    // The countdown ended: at zero the recording has started (polling shows it); if it was cancelled, throw it away.
    const unlistenDone = await listen<boolean>("countdown-done", (e) => {
      if (e.payload) {
        if (armed && phase() === "counting") {
          armed = false;
          countdownSent = false;
          setCount(0);
          setPhase("recording");
        }
      } else if (armed && phase() === "counting") void cancelCountdown();
    });
    onCleanup(unlistenDone);
    // Esc cancels the countdown, or leaves selection mode in the recordings list (the confirm dialog handles its own Esc).
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && armed && (phase() === "counting" || phase() === "starting")) {
        e.preventDefault();
        void cancelCountdown();
        return;
      }
      if (e.key === "Escape" && !e.defaultPrevented && !confirmReq() && view() === "library" && selecting()) {
        e.preventDefault();
        endSelecting();
      }
    };
    window.addEventListener("keydown", onEsc);
    onCleanup(() => window.removeEventListener("keydown", onEsc));
    const onFocus = () => {
      if (!busy()) {
        void refreshSources();
        void refreshDevices();
        void refreshCameras();
      }
    };
    window.addEventListener("focus", onFocus);
    onCleanup(() => window.removeEventListener("focus", onFocus));

    void api.setExcludeFromCapture(prefs.hideSelf).catch(() => false);
    void applyShortcuts();
    if (!prefs.videoDir || !prefs.audioDir || !prefs.screenshotDir) {
      const dirs = await api.defaultDirs().catch(() => null);
      if (dirs) {
        if (!prefs.videoDir) save("videoDir", dirs.video);
        if (!prefs.audioDir) save("audioDir", dirs.audio);
        if (!prefs.screenshotDir) save("screenshotDir", dirs.screenshot);
      }
    }
    await Promise.all([refreshSources(), refreshDevices(), refreshCameras()]);
    setInfo(await api.appInfo().catch(() => null));
    void checkUpdate(false);
    // Look again every 6 hours while Rekko stays open.
    const updateTimer = window.setInterval(() => void checkUpdate(false), 6 * 60 * 60 * 1000);
    onCleanup(() => window.clearInterval(updateTimer));
    // The GPU self-test runs in the background at launch; pick up its result.
    // So does the output format check.
    for (let i = 0; i < 60 && (info()?.gpu_encoder?.state === "pending" || info()?.formats === null); i++) {
      await new Promise((r) => setTimeout(r, 500));
      setInfo(await api.appInfo().catch(() => info()));
    }
  });
  onCleanup(() => {
    stopPolling();
    window.clearTimeout(toastTimer);
  });

  const tc = createMemo(() => formatTimecode(status()?.elapsed_ms ?? 0));
  const unsupported = () => info()?.capabilities && !info()!.capabilities!.capture_supported;

  const encoderNote = createMemo(() => {
    if (prefs.encoder === "cpu") return "Uses the processor. Works everywhere.";
    if (prefs.encoder === "gpu") return "Uses the graphics card. Switches to CPU if it fails.";
    if (prefs.gpuBad) return "Using CPU: the graphics card encoder failed before.";
    const p = info()?.gpu_encoder;
    if (!p || p.state === "pending") return "Checking the graphics card…";
    return p.state === "ok" ? "Using the graphics card." : "Using CPU: the graphics card encoder isn't available.";
  });

  const caption = () => {
    switch (phase()) {
      case "counting":
        return `Starting in ${count()} · click or press Esc to cancel`;
      case "starting":
        return armed ? "Getting ready…" : "Starting…";
      case "stopping":
        return "Saving…";
      case "restarting":
        return "Starting over…";
      case "recording":
        if (paused()) return "Paused";
        return status()?.size_bytes ? formatBytes(status()!.size_bytes) : "Recording";
      default: {
        const gate = gates().record;
        if (!gate.on) return gate.why ?? "";
        const what = audioOnly() ? "record audio" : "record";
        return shortcutErr().record ? `Click to ${what}` : `or press ${prefs.recordShortcut}`;
      }
    }
  };

  /** What an editing made, with its buttons (copy the title, play the Shorts…). */
  const editResultView = (done: { result: Edited | null; error: string | null; target?: string }, path?: string | null) => (
                  <div class="edit-result" role="status">
                    <Show when={done.error}>
                      <small class="note bad">{done.error}</small>
                      <Show when={path && done.target && !done.error!.startsWith(STOPPED_TEXT)}>
                        <div class="row-actions">
                          <button type="button" class="btn" onClick={() => void retryEditNow(done.target!, path!)}>
                            <IconRefresh />
                            Try again
                          </button>
                        </div>
                      </Show>
                    </Show>
                    <Show when={done.result}>
                      {(r) => (
                        <>
                          <small class="note">{editSummary(r())}</small>
                          <For each={r().warnings}>{(w) => <small class="note bad">{w}</small>}</For>
                          <div class="row-actions">
                            <Show when={r().edited && r().path && r().path !== lastPathOrNull()}>
                              <button type="button" class="btn" onClick={() => api.openPath(r().path).catch((e) => setError(e.message))}>
                                <IconPlay />
                                Play the edited video
                              </button>
                            </Show>
                            <Show when={r().chapters}>
                              <button type="button" class="btn" onClick={() => void copyChapters(r().chapters!)}>
                                Copy chapters
                              </button>
                            </Show>
                            <Show when={r().shortPath}>
                              <button type="button" class="btn" onClick={() => api.openPath(r().shortPath!).catch((e) => setError(e.message))}>
                                <IconPlay />
                                Play the Short
                              </button>
                            </Show>
                            <For each={r().shortPaths ?? []}>
                              {(path, i) => (
                                <button type="button" class="btn" onClick={() => api.openPath(path).catch((e) => setError(e.message))}>
                                  <IconPlay />
                                  {(r().shortPaths?.length ?? 0) > 1 ? `Short ${i() + 1}` : "Play the Short"}
                                </button>
                              )}
                            </For>
                            <Show when={r().youtube}>
                              {(yt) => (
                                <>
                                  <button type="button" class="btn" onClick={() => void copyText(yt().title, "Title copied.", "the title")}>
                                    Copy title
                                  </button>
                                  <button type="button" class="btn" onClick={() => void copyText(yt().description, "Description copied. The chapters are in it.", "the description")}>
                                    Copy description
                                  </button>
                                  <Show when={yt().tags.length}>
                                    <button type="button" class="btn" onClick={() => void copyText(yt().tags.join(", "), "Tags copied.", "the tags")}>
                                      Copy tags
                                    </button>
                                  </Show>
                                </>
                              )}
                            </Show>
                          </div>
                        </>
                      )}
                    </Show>
                  </div>
  );

  /** The Studio steps, one switch each (with their own settings). */
  const stepsPanel = () => (
    <>
              <ToggleRow
                icon={<IconZoom />}
                label="Auto zoom"
                note="Zooms in when you type for a while or click several times in one place, only as much as keeps it all in view, and follows the mouse. Single clicks and quick navigation don't zoom, and zooms stay a few seconds apart."
                checked={prefs.autoZoom}
                onChange={(v) => save("autoZoom", v)}
              />
              <Show when={prefs.autoZoom}>
                <Line label="Zoom level" stack>
                  <ZoomSlider value={prefs.zoomLevel} onChange={(v) => save("zoomLevel", v)} />
                </Line>
                <Show when={prefs.zoomLevel >= ZOOM_MAX}>
                  <p class="zoom-warn" role="note">
                    3× shows a small part of the screen: the picture gets softer, the mouse leaves the view more often and viewers lose where they are. Keep it for tiny details, like small text on a 4K screen, a narrow form field or a few lines of code.
                  </p>
                </Show>
              </Show>
              <ToggleRow
                icon={<IconScissors />}
                label="Remove silences"
                note="Cuts pauses of 1.5 seconds or more where you neither speak nor move the mouse, with a short fade at each cut."
                checked={prefs.removeSilences}
                onChange={(v) => save("removeSilences", v)}
              />
              <ToggleRow
                icon={<IconCaptions />}
                label="Subtitles"
                note="Subtitles from your voice, written into the video."
                status={modelNote()}
                checked={prefs.subtitles}
                disabled={!model().supported}
                onChange={setSubtitles}
              />
              <Show when={prefs.subtitles && model().supported}>
                <Line label="Language" stack>
                  <label class="select">
                    <select
                      aria-label="Language you speak"
                      value={prefs.subtitleLanguage}
                      onChange={(e) => save("subtitleLanguage", e.currentTarget.value as SubtitleLanguage)}
                    >
                      <For each={[...SUBTITLE_LANGUAGES]}>{([code, name]) => <option value={code}>{name}</option>}</For>
                    </select>
                  </label>
                </Line>
                <Show when={true}>
                  <Line label="Subtitles in" hint="Translated subtitles are written in English, from any language spoken. It takes a little longer." stack>
                    <label class="select">
                      <select
                        aria-label="Language of the subtitles"
                        value={prefs.subtitleTarget}
                        onChange={(e) => save("subtitleTarget", e.currentTarget.value === "en" ? "en" : "")}
                      >
                        <option value="">The language spoken</option>
                        <option value="en">English (translated)</option>
                      </select>
                    </label>
                  </Line>
                </Show>
                <Line
                  label="Custom words"
                  hint={'Names and terms to spell right, one per line or separated by commas. To fix a word that keeps coming out wrong, write what you hear, "=", then the right spelling: "camera hosting = KmerHosting".'}
                  stack
                >
                  <textarea
                    class="text-input words-input"
                    rows={3}
                    maxLength={SUBTITLE_WORDS_MAX}
                    placeholder={"KmerHosting, Supabase\ncamera hosting = KmerHosting"}
                    aria-label="Custom words"
                    spellcheck={false}
                    value={prefs.subtitleWords}
                    onChange={(e) => save("subtitleWords", e.currentTarget.value.slice(0, SUBTITLE_WORDS_MAX))}
                  />
                </Line>
                <Show when={model().downloading || (!model().ready && model().error)}>
                  <Show
                    when={model().downloading}
                    fallback={
                      <button type="button" class="btn line-btn" onClick={() => void downloadModel()}>
                        <IconDownload />
                        Try again
                      </button>
                    }
                  >
                    <button type="button" class="btn line-btn" onClick={() => api.cancelModelDownload().catch(() => {})}>
                      Stop download
                    </button>
                  </Show>
                </Show>
              </Show>
              <Show when={true}>
                <ToggleRow
                  icon={<IconScissors />}
                  label="Cut filler words"
                  note={'Cuts the "um"s and "uh"s, and a word said twice in a row. Works best with the language you speak set under Subtitles.'}
                  status={!prefs.subtitles && (prefs.cutFillers || prefs.autoChapters) ? modelNote() : null}
                  checked={prefs.cutFillers}
                  disabled={!model().supported}
                  onChange={(v) => {
                    save("cutFillers", v);
                    needModel(v);
                  }}
                />
                <ToggleRow
                  icon={<IconFlag />}
                  label="Chapters by themselves"
                  note="A chapter list for YouTube, found where the subject changes and named by how each part starts. Your chapter marks, if any, set where they start."
                  checked={prefs.autoChapters}
                  disabled={!model().supported}
                  onChange={(v) => {
                    save("autoChapters", v);
                    needModel(v);
                  }}
                />
                <ToggleRow
                  icon={<IconPhone />}
                  label="Best moments as Shorts"
                  note="Picks the 2 or 3 best moments from what you said and saves each as a vertical Short: your camera on top, big subtitles, and your screen below, following what you do."
                  status={!prefs.subtitles && prefs.autoShorts ? modelNote() : null}
                  checked={prefs.autoShorts}
                  disabled={!model().supported}
                  onChange={(v) => {
                    save("autoShorts", v);
                    needModel(v);
                  }}
                />
                <ToggleRow
                  icon={<IconNotes />}
                  label="YouTube title, description and tags"
                  note="Written from what you said, saved in a text file next to the video, ready to copy. Done on this PC, nothing is sent anywhere."
                  status={!prefs.subtitles && prefs.youtubeText ? modelNote() : null}
                  checked={prefs.youtubeText}
                  disabled={!model().supported}
                  onChange={(v) => {
                    save("youtubeText", v);
                    needModel(v);
                  }}
                />
                <ToggleRow
                  icon={<IconCaptions />}
                  label="Subtitle files"
                  note="Saves .srt files next to the video, for YouTube or a player. Works with the subtitles in the video on or off."
                  status={prefs.subtitleFiles && !prefs.subtitleFileSpoken && !prefs.subtitleFileEnglish ? "Pick at least one language." : !prefs.subtitles && prefs.subtitleFiles ? modelNote() : null}
                  checked={prefs.subtitleFiles}
                  disabled={!model().supported}
                  onChange={(v) => {
                    save("subtitleFiles", v);
                    needModel(v);
                  }}
                />
                <Show when={prefs.subtitleFiles}>
                  <div class="line-extra">
                    <label class="lang-check">
                      <input type="checkbox" checked={prefs.subtitleFileSpoken} onChange={(e) => save("subtitleFileSpoken", e.currentTarget.checked)} />
                      <span>{spokenName()}</span>
                    </label>
                    <label class="lang-check">
                      <input type="checkbox" checked={prefs.subtitleFileEnglish} onChange={(e) => save("subtitleFileEnglish", e.currentTarget.checked)} />
                      <span>English{prefs.subtitleLanguage === "en" ? "" : " (translated)"}</span>
                    </label>
                  </div>
                </Show>
              </Show>
    </>
  );

  /** The intro and outro cards with their preview. */
  const introPanel = () => (
    <>
            <div class="card-preview">
              <Show when={cardPicture()} fallback={<div class="card-preview-empty">Add a title, a name or a logo to see the intro.</div>}>
                <img src={cardPicture()!} alt={`Preview of the ${cardShown()}`} />
              </Show>
              <Choice
                label="Card shown"
                value={cardShown()}
                options={[
                  { value: "intro", label: "Intro" },
                  { value: "outro", label: "Outro" },
                ]}
                onChange={setCardShown}
              />
            </div>
            <Card title="Intro">
              <ToggleRow
                icon={<IconFilm />}
                label="Intro"
                note="A few seconds before the video with its title, your name and your logo."
                status={prefs.intro && !prefs.introTitle.trim() && !prefs.introName.trim() && !prefs.introLogo ? "Add a title, a name or a logo." : null}
                checked={prefs.intro}
                onChange={(v) => {
                  save("intro", v);
                  setCardShown("intro");
                }}
              />
              <Line label="Title" stack>
                <input
                  class="text-input"
                  type="text"
                  maxLength={80}
                  placeholder="The video's title (optional)"
                  aria-label="Title shown in the intro"
                  value={prefs.introTitle}
                  onInput={(e) => save("introTitle", e.currentTarget.value.slice(0, 80))}
                  onFocus={() => setCardShown("intro")}
                />
              </Line>
              <Line label="Length" status={`${(prefs.introMs / 1000).toFixed(1)} s`}>
                <input
                  type="range"
                  aria-label="Intro length"
                  min={INTRO_MS.min}
                  max={INTRO_MS.max}
                  step={500}
                  value={prefs.introMs}
                  onInput={(e) => save("introMs", Number(e.currentTarget.value))}
                />
              </Line>
            </Card>
            <Card title="Outro">
              <ToggleRow
                icon={<IconFilm />}
                label="Outro"
                note="A card after your last word, while the picture fades out."
                checked={prefs.outro}
                onChange={(v) => {
                  save("outro", v);
                  setCardShown("outro");
                }}
              />
              <Line label="Text" stack>
                <input
                  class="text-input"
                  type="text"
                  maxLength={60}
                  placeholder="Thanks for watching"
                  aria-label="Text shown in the outro"
                  value={prefs.outroText}
                  onInput={(e) => save("outroText", e.currentTarget.value.slice(0, 60))}
                  onFocus={() => setCardShown("outro")}
                />
              </Line>
              <Line label="Length" status={prefs.endScreen ? `${END_SCREEN_MS / 1000} s for the end screen` : `${(prefs.outroMs / 1000).toFixed(1)} s`}>
                <input
                  type="range"
                  aria-label="Outro length"
                  min={OUTRO_MS.min}
                  max={OUTRO_MS.max}
                  step={500}
                  disabled={prefs.endScreen}
                  value={prefs.outroMs}
                  onInput={(e) => save("outroMs", Number(e.currentTarget.value))}
                />
              </Line>
              <ToggleRow
                label="Subscribe button"
                note="A red Subscribe button under the text."
                checked={prefs.subscribe}
                onChange={(v) => {
                  save("subscribe", v);
                  setCardShown("outro");
                }}
              />
              <ToggleRow
                label="Room for YouTube end screen"
                note="Makes the outro 20 s and keeps the text on the left, so the videos and the Subscribe button you add in YouTube Studio fit on the right."
                checked={prefs.endScreen}
                onChange={(v) => {
                  save("endScreen", v);
                  setCardShown("outro");
                }}
              />
            </Card>
            <Card title="You">
              <Line label="Name" stack>
                <input
                  class="text-input"
                  type="text"
                  maxLength={60}
                  placeholder="Your name or channel"
                  aria-label="Name shown on the cards"
                  value={prefs.introName}
                  onInput={(e) => save("introName", e.currentTarget.value.slice(0, 60))}
                />
              </Line>
              <Line label="Logo">
                <div class="row-actions">
                  <button type="button" class="btn" title={prefs.introLogo || undefined} onClick={() => void pickLogo()}>
                    {prefs.introLogo ? fileName(prefs.introLogo) : "Pick a logo"}
                  </button>
                  <Show when={prefs.introLogo}>
                    <button type="button" class="icon-btn" title="Remove the logo" aria-label="Remove the logo" onClick={() => save("introLogo", "")}>
                      <IconX />
                    </button>
                  </Show>
                </div>
              </Line>
              <Show when={prefs.introLogo}>
                <Line label="Logo size">
                  <Choice
                    label="Logo size"
                    value={prefs.logoSize}
                    options={[
                      { value: "small", label: "Small" },
                      { value: "medium", label: "Medium" },
                      { value: "large", label: "Large" },
                    ]}
                    onChange={(v) => save("logoSize", v)}
                  />
                </Line>
                <Line label="Logo place">
                  <Choice
                    label="Logo place"
                    value={prefs.logoPlace}
                    options={[
                      { value: "above", label: "Above" },
                      { value: "left", label: "Left" },
                    ]}
                    onChange={(v) => save("logoPlace", v)}
                  />
                </Line>
              </Show>
            </Card>
            <Card title="Style">
              <Line icon={<IconPalette />} label="Look" hint="Video blurs your first and last picture behind the text.">
                <Choice
                  label="Look"
                  value={prefs.cardLook}
                  options={CARD_LOOKS.map((l) => ({ value: l, label: LOOK_NAMES[l] }))}
                  onChange={(v: CardLook) => save("cardLook", v)}
                />
              </Line>
              <Line label="Text comes in">
                <label class="select">
                  <select aria-label="How the text comes in" value={prefs.cardMotion} onChange={(e) => save("cardMotion", e.currentTarget.value as CardMotion)}>
                    <For each={CARD_MOTIONS}>{(m) => <option value={m}>{MOTION_NAMES[m]}</option>}</For>
                  </select>
                </label>
              </Line>
              <Show when={prefs.cardLook !== "video"}>
                <Line label="Background">
                  <input
                    class="color-input"
                    type="color"
                    aria-label="Background colour"
                    value={prefs.cardColor}
                    onInput={(e) => save("cardColor", hexColor(e.currentTarget.value, prefs.cardColor))}
                  />
                </Line>
              </Show>
              <Line label="Accent" hint="The bar and the name in Bold, the far end of Gradient.">
                <input
                  class="color-input"
                  type="color"
                  aria-label="Accent colour"
                  value={prefs.cardAccent}
                  onInput={(e) => save("cardAccent", hexColor(e.currentTarget.value, prefs.cardAccent))}
                />
              </Line>
            </Card>
            <Card title="Music">
              <Line icon={<IconMusic />} label="Music" hint="Plays under the intro and the outro, fading in and out. Your voice is never under it.">
                <div class="row-actions">
                  <button type="button" class="btn" title={prefs.cardMusic || undefined} onClick={() => void pickMusic()}>
                    {prefs.cardMusic ? fileName(prefs.cardMusic) : "Pick music"}
                  </button>
                  <Show when={prefs.cardMusic}>
                    <button type="button" class="icon-btn" title="Remove the music" aria-label="Remove the music" onClick={() => save("cardMusic", "")}>
                      <IconX />
                    </button>
                  </Show>
                </div>
              </Line>
              <Show when={prefs.cardMusic}>
                <Line label="Volume" status={`${prefs.musicVolume} %`}>
                  <input
                    type="range"
                    aria-label="Music volume"
                    min={0}
                    max={100}
                    step={5}
                    value={prefs.musicVolume}
                    onInput={(e) => save("musicVolume", Number(e.currentTarget.value))}
                  />
                </Line>
              </Show>
            </Card>
            <small class="note">Added after you stop, like the other edits. Only music you have the rights to use is safe on YouTube.</small>
              </>
  );

  return (
    <div class="app" classList={{ rec: recording(), counting: phase() === "counting", starting: phase() === "starting" || phase() === "restarting", paused: paused() && phase() === "recording" }}>
      <Show when={view() === "main" || view() === "studio"}>
        <nav class="spaces" role="tablist" aria-label="Space">
          <button type="button" role="tab" aria-selected={view() === "main"} classList={{ on: view() === "main" }} onClick={() => setView("main")}>
            <IconScreen />
            Record
          </button>
          <button type="button" title="Edit your recordings in Rekko Editor" onClick={() => void openStudio(null)}>
            <IconClapper />
            Editor
          </button>
        </nav>
      </Show>
      <Show when={view() === "studio"}>
        <Show when={error()}>
          <div class="banner error" role="alert">
            <span>{error()}</span>
            <button type="button" class="x" aria-label="Dismiss" onClick={() => setError(null)}>
              <IconX />
            </button>
          </div>
        </Show>
        <StudioView
          prefs={prefs}
          save={save}
          setMany={setMany}
          edits={edits}
          model={model()}
          modelNote={modelNote()}
          needModel={needModel}
          stepsPanel={stepsPanel}
          introPanel={introPanel}
          editResult={editResultView}
          onStarted={(path) => freshEdit(path, { label: "Waiting to edit", percent: 0 })}
          openEdit={(path) => setEditOpen(path)}
          stopEdit={(path) => void stopEditing(path)}
          onError={(m) => setError(m)}
          flash={flash}
          open={studioOpen()}
          onOpened={() => setStudioOpen(null)}
        />
      </Show>
      <Show when={view() === "main"}>
        <main class="main">
          <Show when={unsupported() && !audioOnly()}>
            <div class="banner error">Screen capture needs Windows 10 version 1903 or newer.</div>
          </Show>
          <Show when={error()}>
            <div class="banner error" role="alert">
              <span>{error()}</span>
              <button type="button" class="x" aria-label="Dismiss" onClick={() => setError(null)}>
                <IconX />
              </button>
            </div>
          </Show>
          <Show when={notice() && !error()}>
            <div class="banner" role="status">
              <span>{notice()}</span>
              <button type="button" class="x" aria-label="Dismiss" onClick={() => setNotice(null)}>
                <IconX />
              </button>
            </div>
          </Show>
          <Show when={newVersion() && (!updateHidden() || updateProgress())}>
            <div class="banner update" role="status">
              <span>{updateProgress() ?? `Rekko ${newTag()} is available.`}</span>
              <Show when={!updateProgress()}>
                <button type="button" class="text-btn" onClick={() => void installUpdate()}>
                  Install
                </button>
                <button type="button" class="x" aria-label="Dismiss" onClick={hideUpdate}>
                  <IconX />
                </button>
              </Show>
            </div>
          </Show>
          <Show when={toast() && !error()}>
            <div class="banner ok" role="status">
              <span>{toast()}</span>
            </div>
          </Show>

          <div class="home">
          <div class="home-side">
          {/* What to record */}
          <label class="row source" classList={{ off: busy() }}>
            <span class="ic">
              {audioOnly() ? <IconWave /> : selected()?.kind === "window" ? <IconWindow /> : selected()?.kind === "area" ? <IconArea /> : <IconScreen />}
            </span>
            <span class="text">
              <select
                ref={sourceSelect}
                aria-label="What to record"
                value={selectValue()}
                disabled={busy() || pickingArea()}
                onMouseDown={() => void refreshSources()}
                onChange={(e) => {
                  pickSource(e.currentTarget.value);
                  // "Select area…" is an action, not a choice: show the current source again.
                  e.currentTarget.value = selectValue();
                }}
              >
                <optgroup label="Screens">
                  <For each={sources().monitors}>{(m) => <option value={`monitor:${m.id}`}>{m.name}</option>}</For>
                </optgroup>
                <optgroup label="Area">
                  <Show when={area()}>{(a) => <option value="area:current">{areaLabel(a(), sources())}</option>}</Show>
                  <option value="area:pick">{area() ? "Select another area…" : "Select area…"}</option>
                </optgroup>
                <Show when={sources().windows.length}>
                  <optgroup label="Windows">
                    <For each={sources().windows}>{(w) => <option value={`window:${w.id}`}>{w.title}</option>}</For>
                  </optgroup>
                </Show>
                <optgroup label="Audio only">
                  <option value="audio:">Sound only, no video</option>
                </optgroup>
              </select>
              <small>{sourceDetail()}</small>
            </span>
            <svg class="chev" viewBox="0 0 20 20" width="14" height="14" aria-hidden="true">
              <path d="M6 8l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
            </svg>
          </label>

          {/* Inputs, with live levels and the camera preview */}
          <div class="group">
            <div class="row" classList={{ off: busy() && !prefs.mic, dim: !prefs.mic }}>
              <span class="ic">
                <IconMic />
              </span>
              <span class="text">
                <span class="title">
                  Microphone
                  <Show
                    when={micStarting()}
                    fallback={
                      <Show when={prefs.mic && levels().micIssue} fallback={<small>{prefs.mic ? devices().mic ?? "No microphone found" : "Off"}</small>}>
                        {(issue) => (
                          <small class="mic-issue" title={issue().hint}>
                            {issue().text}
                          </small>
                        )}
                      </Show>
                    }
                  >
                    <small class="starting-mic">
                      <span class="mini-spin" aria-hidden="true" />
                      Starting…
                    </small>
                  </Show>
                </span>
                <Show when={prefs.mic}>
                  <span class="level">
                    <LevelTrace level={levels().mic} on={prefs.mic} label="Microphone level" />
                  </span>
                </Show>
              </span>
              <Switch label="Microphone" checked={prefs.mic} disabled={!gates().mic.on} onChange={(v) => save("mic", v)} />
            </div>
            <div class="row" classList={{ off: busy() && !prefs.system, dim: !prefs.system }}>
              <span class="ic">
                <IconSpeaker />
              </span>
              <span class="text">
                <span class="title">
                  System sound
                  <small>{prefs.system ? devices().system ?? "No speakers found" : "Off"}</small>
                </span>
                <Show when={prefs.system}>
                  <span class="level">
                    <LevelTrace level={levels().system} on={prefs.system} label="System sound level" />
                  </span>
                </Show>
              </span>
              <Switch label="System sound" checked={prefs.system} disabled={!gates().system.on} onChange={(v) => save("system", v)} />
            </div>
            <div class="row" classList={{ off: !gates().camera.on && !showCamera(), dim: !showCamera() }}>
              <span class="ic">
                <IconCamera />
              </span>
              <span class="text">
                <Show
                  when={showCamera()}
                  fallback={
                    <>
                      <CameraTitle />
                      <small>{!gates().camera.on && !busy() ? gates().camera.why : "Off"}</small>
                    </>
                  }
                >
                  <CameraTitle />
                  <small>{cameraName()}</small>
                </Show>
              </span>
              <Switch label="Camera" checked={showCamera()} disabled={!gates().camera.on} onChange={setCamera} />
            </div>
          </div>

          </div>

          {/* Record */}
          <div class="deck">
            <div class="deck-row">
              <button
                type="button"
                class="side-btn"
                classList={{ hidden: phase() !== "recording" }}
                title="Start over"
                aria-label="Start over"
                tabIndex={phase() === "recording" ? 0 : -1}
                disabled={phase() !== "recording"}
                onClick={() => void restart()}
              >
                <IconRestart />
              </button>
              <button
                type="button"
                class="rec-btn"
                aria-label={recording() ? "Stop recording" : phase() === "counting" ? "Cancel countdown" : "Start recording"}
                disabled={phase() === "stopping" || phase() === "restarting" || (phase() === "idle" && !gates().record.on)}
                onClick={toggle}
              >
                <span class="core">
                  <Show when={phase() === "counting"}>
                    <span class="count">{count()}</span>
                  </Show>
                </span>
              </button>
              <button
                type="button"
                class="side-btn"
                classList={{ hidden: phase() !== "recording", on: paused() }}
                title={paused() ? "Resume" : "Pause"}
                aria-label={paused() ? "Resume recording" : "Pause recording"}
                aria-pressed={paused()}
                tabIndex={phase() === "recording" ? 0 : -1}
                disabled={phase() !== "recording"}
                onClick={() => void togglePause()}
              >
                {paused() ? <IconResume /> : <IconPause />}
              </button>
            </div>
            <div class="time" aria-live="off">
              {tc().main}
            </div>
            <div class="caption">{caption()}</div>
          </div>

          <div class="home-after">
          {/* Last recording or screenshot */}
          <Show when={!busy() && last()}>
            {(l) => (
              <div class="take">
                <div class="take-info">
                  <span class="take-name" title={lastPath(l())}>
                    {fileName(lastPath(l())).replace(/\.(mp4|wmv|m4a|mp3|wav|flac|wma|png)$/i, "")}
                  </span>
                  <small>
                    {(() => {
                      const item = l();
                      if (item.kind === "shot") return `Screenshot · ${item.shot.width} × ${item.shot.height} · ${formatBytes(item.shot.size_bytes)}`;
                      const t = item.take;
                      const audio = /\.(m4a|mp3|wav|flac|wma)$/i.test(t.path);
                      return `${audio ? "Audio · " : ""}${formatTimecode(t.duration_ms).main} · ${formatBytes(t.size_bytes)}${t.parts.length > 1 ? ` · ${t.parts.length} parts` : ""}`;
                    })()}
                  </small>
                </div>
                <Show when={l().kind === "take" && !/\.(m4a|mp3|wav|flac|wma)$/i.test(lastPath(l())) && !editingNow(l())}>
                  <button type="button" class="icon-btn" title="Edit in Rekko Editor" onClick={() => void openStudio(lastPath(l()))}>
                    <IconClapper />
                  </button>
                </Show>
                <button type="button" class="icon-btn" title={l().kind === "shot" ? "Open" : "Play"} onClick={() => api.openPath(lastPath(l())).catch((e) => setError(e.message))}>
                  <IconPlay />
                </button>
                <button type="button" class="icon-btn" title="Show in folder" onClick={() => api.revealPath(lastPath(l())).catch((e) => setError(e.message))}>
                  <IconFolder />
                </button>
                <button
                  type="button"
                  class="icon-btn danger"
                  title={editingNow(l()) ? "Available once the editing is over" : "Delete"}
                  disabled={editingNow(l())}
                  onClick={() => void deleteLast()}
                >
                  <IconTrash />
                </button>
              </div>
            )}
          </Show>
          {/* Editings in progress or waiting: shown also during a new recording. */}
          <For each={editQueue()}>
            {([path, st]) => (
              <div class="edit-progress" role="status">
                <div class="edit-line">
                  <button type="button" class="edit-open" title="Show the steps" onClick={() => setEditOpen(path)}>
                    <small class="note">
                      <Show when={editQueue().length > 1 || path !== lastPathOrNull()}>
                        <span class="edit-name">{fileName(path).replace(/\.(mp4|wmv)$/i, "")}: </span>
                      </Show>
                      {st.label}… {st.percent}%
                      <Show when={(st.steps?.length ?? 0) > 1}>
                        <span class="edit-more">
                          {" "}
                          · step {(st.step ?? 0) + 1} of {st.steps?.length}
                        </span>
                      </Show>
                      <Show when={timeLeft(st.secondsLeft)}>
                        <span class="edit-more"> · {timeLeft(st.secondsLeft)}</span>
                      </Show>
                    </small>
                  </button>
                  <button type="button" class="text-btn" onClick={() => void stopEditing(path)}>
                    Stop
                  </button>
                </div>
                <div class="edit-bar">
                  <span style={{ width: `${st.percent}%` }} />
                </div>
              </div>
            )}
          </For>
          {/* Edited copies that weren't made (they failed, or Rekko closed first). */}
          <For each={unfinishedShown()}>
            {(u) => (
              <div class="edit-progress" role="status">
                <div class="edit-line">
                  <small class="note bad">
                    <span class="edit-name">{fileName(u.request.path).replace(/\.(mp4|wmv)$/i, "")}: </span>
                    {u.state === "failed" ? `The edited copy wasn't made. ${u.error ?? ""}` : "Rekko closed before the edited copy was made."}
                  </small>
                  <button type="button" class="text-btn" onClick={() => void retryEditNow(u.target, u.request.path)}>
                    Try again
                  </button>
                  <button type="button" class="text-btn" onClick={() => void dismissUnfinished(u.target)}>
                    Dismiss
                  </button>
                </div>
              </div>
            )}
          </For>
          {/* Shown as soon as the editing ends (the state changes in place, so this must follow it). */}
          <Show when={!busy() && lastDone()}>{(st) => editResultView(st(), lastPathOrNull())}</Show>

          </div>
          </div>

          <footer class="foot">
            <button type="button" class="icon-btn" title={`Your recordings (${currentFolder() || (audioOnly() ? "Music" : "Videos")})`} aria-label="Recordings" disabled={busy()} onClick={openLibrary}>
              <IconList />
            </button>
            <span class="foot-actions">
              <span class="menu-anchor">
                <button
                  type="button"
                  class="icon-btn"
                  classList={{ open: shotMenu() }}
                  title={gates().screenshot.on ? "Screenshot" : gates().screenshot.why}
                  aria-label="Take a screenshot"
                  aria-haspopup="menu"
                  aria-expanded={shotMenu()}
                  disabled={!gates().screenshot.on}
                  onClick={() => setShotMenu((v) => !v)}
                >
                  <IconShot />
                </button>
                <Show when={shotMenu() && gates().screenshot.on}>
                  <ShotMenu
                    window={shotIsWindow()}
                    shortcut={prefs.screenshotShortcut}
                    shortcutTakes={prefs.shotShortcut}
                    onPick={(kind) => {
                      // The shortcut repeats the last kind picked here.
                      save("shotShortcut", kind);
                      void takeScreenshot(kind);
                    }}
                    onClose={() => setShotMenu(false)}
                  />
                </Show>
              </span>
              <button type="button" class="icon-btn" title="Settings" disabled={busy()} onClick={() => setView("settings")}>
                <IconGear />
              </button>
            </span>
          </footer>
        </main>
      </Show>

      <Show when={view() === "library"}>
        <section class="library">
          <header class="settings-head">
            <Show
              when={selecting()}
              fallback={
                <>
                  <button type="button" class="icon-btn" title="Back" onClick={() => setView("main")}>
                    <IconBack />
                  </button>
                  <h1>Recordings</h1>
                  <button type="button" class="head-btn push" disabled={!library()?.length} onClick={() => setSelecting(true)}>
                    Select
                  </button>
                  <span class="menu-anchor">
                    <button
                      type="button"
                      class="icon-btn"
                      classList={{ open: folderMenu() }}
                      title="Open folder"
                      aria-haspopup="menu"
                      aria-expanded={folderMenu()}
                      onClick={() => setFolderMenu((v) => !v)}
                    >
                      <IconFolder />
                    </button>
                    <Show when={folderMenu()}>
                      <FolderMenu
                        dirs={{ video: folderFor(prefs, "video"), audio: folderFor(prefs, "audio"), screenshot: folderFor(prefs, "screenshot") }}
                        onPick={(dir) => {
                          setFolderMenu(false);
                          void api.openPath(dir).catch(() => {});
                        }}
                        onClose={() => setFolderMenu(false)}
                      />
                    </Show>
                  </span>
                </>
              }
            >
              <button type="button" class="icon-btn" title="Done (Esc)" aria-label="Leave selection" onClick={endSelecting}>
                <IconX />
              </button>
              <h1 aria-live="polite">{picked().size ? `${picked().size} selected` : "Select items"}</h1>
              <button
                type="button"
                class="head-btn push"
                onClick={() => setPicked(allPicked() ? new Set<string>() : selectAll(libraryPaths()))}
              >
                {allPicked() ? "Clear" : "Select all"}
              </button>
            </Show>
          </header>
          <Show when={library()} fallback={<p class="empty">Loading…</p>}>
            <Show
              when={library()!.length}
              fallback={
                <div class="empty">
                  <p>Nothing here yet</p>
                  <small>Videos, audio and screenshots you make appear here.</small>
                </div>
              }
            >
              <ul class="rec-list" classList={{ selecting: selecting() }}>
                <For each={library()!}>
                  {(r) => {
                    const isPicked = () => picked().has(r.path);
                    return (
                      <li class="item" classList={{ picked: selecting() && isPicked() }}>
                        <button
                          type="button"
                          class="item-main"
                          title={r.path}
                          role={selecting() ? "checkbox" : undefined}
                          aria-checked={selecting() ? isPicked() : undefined}
                          onClick={() => (selecting() ? setPicked((p) => toggleSelected(p, r.path)) : api.openPath(r.path).catch((e) => setError(e.message)))}
                        >
                          <Show when={selecting()}>
                            <span class="check" aria-hidden="true">
                              <Show when={isPicked()}>
                                <IconCheck />
                              </Show>
                            </span>
                          </Show>
                          <span class="item-text">
                            <span class="take-name">{r.name.replace(/\.(mp4|wmv|m4a|mp3|wav|flac|wma|png)$/i, "")}</span>
                            <small>
                              {r.kind === "screenshot" ? "Screenshot · " : r.kind === "audio" ? "Audio · " : ""}
                              {r.duration_ms != null ? `${formatTimecode(r.duration_ms).main} · ` : ""}
                              {formatBytes(r.size_bytes)} · {formatDate(r.modified)}
                            </small>
                          </span>
                        </button>
                        <Show when={!selecting()}>
                          <Show when={needsEditedCopy(r)}>
                            <button type="button" class="icon-btn" title="Make the edited copy (Settings → Tools → After recording)" onClick={() => void makeEditedCopy(r.path)}>
                              <IconFilm />
                            </button>
                          </Show>
                          <button type="button" class="icon-btn" title={r.kind === "screenshot" ? "Open" : "Play"} onClick={() => api.openPath(r.path).catch((e) => setError(e.message))}>
                            <IconPlay />
                          </button>
                          <button type="button" class="icon-btn" title="Show in folder" onClick={() => api.revealPath(r.path).catch((e) => setError(e.message))}>
                            <IconFolder />
                          </button>
                          <button type="button" class="icon-btn danger" title="Delete" onClick={() => void deleteItem(r)}>
                            <IconTrash />
                          </button>
                        </Show>
                      </li>
                    );
                  }}
                </For>
              </ul>
            </Show>
          </Show>
          <Show when={error()}>
            <div class="banner error" role="alert">
              <span>{error()}</span>
              <button type="button" class="x" aria-label="Dismiss" onClick={() => setError(null)}>
                <IconX />
              </button>
            </div>
          </Show>
          <Show when={selecting()}>
            <div class="select-bar">
              <button type="button" class="btn danger" disabled={!picked().size} onClick={() => void deletePicked()}>
                <IconTrash />
                Delete ({picked().size})
              </button>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={view() === "settings"}>
        <section class="settings">
          <header class="settings-head">
            <button type="button" class="icon-btn" title="Back" onClick={() => setView("main")}>
              <IconBack />
            </button>
            <h1>Settings</h1>
            <button
              type="button"
              class="icon-btn"
              title="Reset all settings to default"
              aria-label="Reset all settings to default"
              disabled={busy()}
              onClick={() => void resetAll()}
            >
              <IconRestart />
            </button>
          </header>
          <SettingsTabs tabs={SETTINGS_TABS} />

          <Section title="Recording">
            <Card>
              <FormatField
                icon={<IconFilm />}
                label="Format"
                formats={VIDEO_FORMATS}
                value={prefs.videoFormat}
                fallback={DEFAULT_PREFS.videoFormat}
                status={info()?.formats}
                onChange={(v) => save("videoFormat", v)}
              />
              <Line
                icon={<IconResize />}
                label="Resolution"
                hint={resolutionHint(prefs.resolution, sourceSize(), sourceSize()?.what ?? "screen")}
              >
                <label class="select">
                  <select aria-label="Resolution" value={prefs.resolution} onChange={(e) => save("resolution", e.currentTarget.value as Resolution)}>
                    <For each={RESOLUTIONS}>
                      {(r) => (
                        <option value={r} disabled={resolutionTooBig(r, sourceSize()?.height)}>
                          {resolutionLabel(r)}
                        </option>
                      )}
                    </For>
                  </select>
                </label>
              </Line>
              <Line icon={<IconFps />} label="Frame rate" hint="Frames per second">
                <Choice
                  label="Frame rate"
                  value={prefs.fps}
                  options={[
                    { value: 15, label: "15" },
                    { value: 30, label: "30" },
                    { value: 60, label: "60" },
                  ]}
                  onChange={(v) => save("fps", v)}
                />
              </Line>
              <Line
                icon={<IconGauge />}
                label="Quality"
                hint="Lowest makes the smallest files. Maximum keeps small text and fast motion sharp, with the largest files."
                status={prefs.videoKbps > 0 ? null : (VIDEO_QUALITIES.find((q) => q.id === prefs.videoQuality)?.title ?? null)}
                stack
              >
                <Choice
                  label="Video quality"
                  value={prefs.videoQuality}
                  disabled={prefs.videoKbps > 0}
                  options={VIDEO_QUALITIES.map((q) => ({ value: q.id, label: q.label, title: `${q.label}: ${q.title}` }))}
                  onChange={(v) => save("videoQuality", v)}
                />
              </Line>
              <Line icon={<IconScale />} label="Bitrate" hint="Advanced: an exact video bitrate. Leave it empty to let Quality decide.">
                <span class="num">
                  <input
                    class="text-input num-input"
                    type="number"
                    min="500"
                    max="80000"
                    step="500"
                    placeholder="Auto"
                    aria-label="Video bitrate in kbps"
                    value={prefs.videoKbps || ""}
                    onChange={(e) => {
                      const v = videoKbps(e.currentTarget.value);
                      save("videoKbps", v);
                      e.currentTarget.value = v ? String(v) : "";
                    }}
                  />
                  <span class="unit">kbps</span>
                </span>
              </Line>
            </Card>
            <Card>
              <Line icon={<IconTimer />} label="Countdown" hint="Rekko gets ready, then counts down on your screen. Click record or press Esc to cancel.">
                <Choice
                  label="Countdown"
                  value={prefs.recordCountdown}
                  options={COUNTDOWNS.map((s) => ({ value: s, label: s ? `${s}s` : "Off", title: s ? `Count down ${s} seconds before recording` : "Start recording at once" }))}
                  onChange={(v) => save("recordCountdown", v)}
                />
              </Line>
              <Line icon={<IconChip />} label="Encoder" hint={encoderNote()} status={prefs.encoder === "auto" && prefs.gpuBad ? "The GPU failed before, so Auto uses the CPU." : null}>
                <Choice
                  label="Encoder"
                  value={prefs.encoder}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "gpu", label: "GPU" },
                    { value: "cpu", label: "CPU" },
                  ]}
                  onChange={(v) => save("encoder", v)}
                />
              </Line>
              <Show when={prefs.encoder === "auto" && prefs.gpuBad}>
                <button type="button" class="btn line-btn" onClick={() => save("gpuBad", false)}>
                  Try GPU again
                </button>
              </Show>
              <ToggleRow
                icon={<IconGauge />}
                label="Tuned for screens"
                note="Encoder settings made for text and code: H.264 High profile, more bits for busy moments and the encoder's best quality. Rekko goes back to the usual settings if the encoder refuses them."
                checked={prefs.screenTuned}
                onChange={(v) => save("screenTuned", v)}
              />
              <ToggleRow
                icon={<IconChip />}
                label="Convert on the graphics card"
                note="The graphics card prepares each picture instead of the processor, which can stop skipped frames on slower PCs. Rekko goes back to the processor if the card can't."
                checked={prefs.gpuConvert}
                onChange={(v) => save("gpuConvert", v)}
              />
            </Card>
            <Card>
              <ToggleRow
                icon={<IconCursor />}
                label="Mouse pointer"
                note="Show the pointer in videos and screenshots."
                status={!cursorToggle() ? "Hiding the pointer needs Windows 10 version 2004 or newer." : null}
                checked={prefs.cursor}
                disabled={!cursorToggle()}
                onChange={(v) => save("cursor", v)}
              />
              <ToggleRow
                icon={<IconEyeOff />}
                label="Hide Rekko in recordings"
                note="Keeps this window out of videos and screenshots."
                checked={prefs.hideSelf}
                onChange={(v) => {
                  save("hideSelf", v);
                  void api.setExcludeFromCapture(v);
                }}
              />
            </Card>
          </Section>

          <Section title="Audio">
            <Card>
              <Line
                icon={<IconGauge />}
                label="Sound quality"
                hint="Bitrate of the sound in kbps. 192 suits voice and music."
                status={
                  prefs.audioKbps > AAC_MAX_KBPS && (prefs.videoFormat !== "wmv" || prefs.audioFormat === "m4a")
                    ? `MP4 and M4A sound stops at ${AAC_MAX_KBPS} kbps. MP3 uses the full rate.`
                    : null
                }
              >
                <Choice label="Sound quality" value={prefs.audioKbps} options={AUDIO_KBPS.map((k) => ({ value: k, label: String(k), title: `${k} kbps` }))} onChange={(v) => save("audioKbps", v)} />
              </Line>
              <FormatField
                icon={<IconWave />}
                label="Sound-only format"
                formats={AUDIO_FORMATS}
                value={prefs.audioFormat}
                fallback={DEFAULT_PREFS.audioFormat}
                status={info()?.formats}
                onChange={(v) => save("audioFormat", v)}
              />
            </Card>
            <Card title="Your voice">
              <ToggleRow
                icon={<IconMic />}
                label="Remove background noise"
                note="Fans, hum, the keyboard, the street and the room are taken out of the microphone while you record, and the pauses between sentences go quiet. System sound is left as it is."
                status={prefs.noiseRemoval && !prefs.mic ? "The microphone is off, so there is nothing to clean." : null}
                checked={prefs.noiseRemoval}
                onChange={(v) => save("noiseRemoval", v)}
              />
              <Show when={prefs.noiseRemoval}>
                <div class="subrows" role="group" aria-label="Noise removal">
                  <Line label="Strength" hint="Light and Medium keep a trace of the room so the voice sounds natural. Strong takes out all it can.">
                    <Choice
                      label="Noise removal strength"
                      value={prefs.noiseStrength}
                      options={NOISE_STRENGTHS.map((x) => ({ value: x, label: NOISE_NAMES[x].label, title: NOISE_NAMES[x].title }))}
                      onChange={(v) => save("noiseStrength", v)}
                    />
                  </Line>
                </div>
              </Show>
              <ToggleRow
                icon={<IconGauge />}
                label="Keep my voice at a steady volume"
                note="Raises your voice when you move away from the microphone or speak softly, lowers it when you come close or speak up, and evens out loud and soft words. It only moves while you speak, so pauses are never pushed up."
                status={prefs.steadyVoice && !prefs.mic ? "The microphone is off, so there is nothing to level." : null}
                checked={prefs.steadyVoice}
                onChange={(v) => save("steadyVoice", v)}
              />
              <Show when={prefs.steadyVoice}>
                <div class="subrows" role="group" aria-label="Steady volume">
                  <Line label="Strength" hint="Gentle follows slowly and changes little. Strong catches up fast, for a voice that moves around a lot.">
                    <Choice
                      label="Steady volume strength"
                      value={prefs.steadyStrength}
                      options={STEADY_STRENGTHS.map((x) => ({ value: x, label: STEADY_NAMES[x].label, title: STEADY_NAMES[x].title }))}
                      onChange={(v) => save("steadyStrength", v)}
                    />
                  </Line>
                </div>
              </Show>
              <Line
                icon={<IconWave />}
                label="Test my microphone"
                hint={`Speak for ${MIC_TEST_SECS} seconds as you would in a video, then listen to it as it came in and cleaned up. Nothing is saved.`}
                status={micTest().step === "error" ? micTest().error ?? null : null}
                bad={micTest().step === "error"}
              >
                <button type="button" class="btn" disabled={busy() || micTestOpen()} onClick={() => void runMicTest()}>
                  {micTest().step === "opening"
                    ? "Opening…"
                    : micTest().step === "listening"
                      ? `Speak now… ${micTest().left}`
                      : micTest().step === "done"
                        ? "Test again"
                        : "Test"}
                </button>
              </Line>
              <Show when={micTest().step === "done" && micTest().result}>
                {(r) => (
                  <div class="mic-test" role="group" aria-label="Microphone test">
                    <div class="mic-test-row">
                      <span>As it came in</span>
                      <audio controls preload="auto" src={r().beforeUrl} />
                    </div>
                    <div class="mic-test-row">
                      <span>{micTest().suggested ? "Cleaned (Medium, Normal)" : "Cleaned"}</span>
                      <audio controls preload="auto" src={r().afterUrl} />
                    </div>
                    <small class="note">{micTestSummary(r(), !!micTest().suggested)}</small>
                  </div>
                )}
              </Show>
            </Card>
            <small class="note">
              {cleansVoice(prefs)
                ? "Your voice is cleaned while you record, on the microphone only."
                : "The voice is recorded as it is. Turn on the options above to clean it while you record."}
            </small>
          </Section>

          <Section title="Camera">
            <Card>
              <Line icon={<IconCamera />} label="Device">
                <label class="select">
                  <select aria-label="Camera" value={selectedCamera()} onMouseDown={() => void refreshCameras()} onChange={(e) => save("cameraId", e.currentTarget.value)}>
                    <Show when={cameras()?.length} fallback={<option value="">No camera found</option>}>
                      <For each={cameras()!}>{(c) => <option value={c.id}>{c.name}</option>}</For>
                    </Show>
                  </select>
                </label>
              </Line>
              <Line icon={<IconCorner />} label="Corner" hint="Or drag the camera anywhere on the screen. Picking a corner puts it back.">
                <Choice
                  label="Camera corner"
                  value={prefs.cameraCorner}
                  options={[
                    { value: "top-left", label: "↖", title: "Top left" },
                    { value: "top-right", label: "↗", title: "Top right" },
                    { value: "bottom-left", label: "↙", title: "Bottom left" },
                    { value: "bottom-right", label: "↘", title: "Bottom right" },
                  ]}
                  onChange={(v) => {
                    // Picking a corner moves a dragged camera back into that corner.
                    save("cameraPosition", null);
                    save("cameraCorner", v);
                  }}
                />
              </Line>
              <Line icon={<IconResize />} label="Size">
                <Choice
                  label="Camera size"
                  value={prefs.cameraSize}
                  options={[
                    { value: "small", label: "S", title: "Small" },
                    { value: "medium", label: "M", title: "Medium" },
                    { value: "large", label: "L", title: "Large" },
                  ]}
                  onChange={(v) => save("cameraSize", v)}
                />
              </Line>
            </Card>
            <Show when={true}>
              <Card>
                <Line
                  icon={<IconPerson />}
                  label="Background"
                  hint="Blur softens what is behind you. Silhouette removes it: only you appear on the screen, in a portrait frame. Both use more of the processor."
                  stack
                >
                  <Choice
                    label="Camera background"
                    value={prefs.cameraBackground}
                    options={[
                      { value: "off", label: "Off", title: "The camera as it is" },
                      { value: "blur", label: "Blur", title: "Blur what is behind you" },
                      { value: "silhouette", label: "Silhouette", title: "Only you, background removed" },
                    ]}
                    onChange={(v) => save("cameraBackground", v)}
                  />
                </Line>
              </Card>
            </Show>
          </Section>

          <Section title="Shortcuts">
            <Card>
              <For each={SHORTCUT_KEYS}>
                {(key) => {
                  const action = ACTION_OF[key];
                  const off = () => activeShortcuts(prefs)[action] === null;
                  return (
                    <div class="key-line" classList={{ "key-off": off() }} title={off() && SHORTCUT_NEEDS[key] ? `Turn on "${SHORTCUT_NEEDS[key]}" in Tools to use it.` : undefined}>
                      <ShortcutField
                        label={SHORTCUT_NAMES[key]}
                        value={prefs[key]}
                        error={off() ? null : (shortcutErr()[action] ?? null)}
                        isDefault={prefs[key] === DEFAULT_SHORTCUTS[action]}
                        onCapture={(active) => void applyShortcuts(active)}
                        onChange={(v) => changeShortcut(key, v)}
                        onReset={() => {
                          const clash = changeShortcut(key, DEFAULT_SHORTCUTS[action]);
                          if (clash) setShortcutErr((e) => ({ ...e, [action]: clash }));
                          else void applyShortcuts();
                        }}
                      />
                    </div>
                  );
                }}
              </For>
            </Card>
            <small class="note">Click a box, then press the keys. They work in every app while Rekko runs.</small>
          </Section>

          <Section title="Tools">
            <Card title="While recording">
              <ToggleRow
                icon={<IconPen />}
                label="Draw"
                kbd={prefs.drawShortcut}
                note="Draw on the screen with a pen, circles or arrows. Esc clears it."
                checked={prefs.drawing}
                onChange={(v) => save("drawing", v)}
              />
              <ToggleRow
                icon={<IconNotes />}
                label="Notes"
                kbd={prefs.notesShortcut}
                note="Your notes in a window you see but the recording doesn't."
                checked={prefs.notes}
                onChange={(v) => save("notes", v)}
              />
              <Show when={prefs.notes}>
                <button type="button" class="btn line-btn" onClick={() => api.openNotes().catch((e) => setError(e.message))}>
                  <IconNotes />
                  Open notes
                </button>
              </Show>
            </Card>
            <Card title="After recording">
              <ToggleRow
                icon={<IconZoom />}
                label="Smart zoom"
                note="Zooms in when you type for a while or click several times in one place, only as much as keeps it all in view, and follows the mouse. Single clicks and quick moves don't zoom. Done to the video as soon as the recording stops."
                checked={prefs.smartZoom}
                onChange={(v) => save("smartZoom", v)}
              />
              <Show when={prefs.smartZoom}>
                <Line label="Zoom level" stack>
                  <ZoomDial value={prefs.smartZoomLevel} onChange={(v) => save("smartZoomLevel", v)} />
                </Line>
                <Show when={prefs.smartZoomLevel >= ZOOM_MAX}>
                  <p class="zoom-warn" role="note">
                    3× shows a small part of the screen: the picture gets softer, the mouse leaves the view more often and viewers lose where they are. Keep it for tiny details, like small text on a 4K screen, a narrow form field or a few lines of code.
                  </p>
                </Show>
                <div class="subrows" role="group" aria-label="What the smart zoom follows">
                  <ToggleRow
                    label="Typing"
                    note="Zooms in on what you type for a while, and follows the line as it grows."
                    checked={prefs.zoomTyping}
                    onChange={(v) => save("zoomTyping", v)}
                  />
                  <ToggleRow
                    label="Read the screen"
                    note="Finds the line where the letters appear, also in editors, browsers and terminals that draw their own text cursor. Only where the screen changes is kept, never what it shows."
                    checked={prefs.zoomReadScreen}
                    onChange={(v) => save("zoomReadScreen", v)}
                  />
                  <ToggleRow
                    label="Command output"
                    note="After you press Enter, a block of new output (a terminal, a console, a result) is shown whole, a little bigger."
                    checked={prefs.zoomOutput}
                    onChange={(v) => save("zoomOutput", v)}
                  />
                  <ToggleRow
                    label="Clicks in one place"
                    note="Three clicks or more close together, like filling in a form."
                    checked={prefs.zoomClicks}
                    onChange={(v) => save("zoomClicks", v)}
                  />
                  <ToggleRow
                    label="Pointing with the mouse"
                    note="The mouse resting on something while you speak about it gets a gentle zoom (1.5× at most)."
                    checked={prefs.zoomHover}
                    onChange={(v) => save("zoomHover", v)}
                  />
                  <ToggleRow
                    label="Sharper zoom"
                    note="Enlarges with a sharper filter and brings out text, so code stays readable."
                    checked={prefs.zoomSharp}
                    onChange={(v) => save("zoomSharp", v)}
                  />
                  <ToggleRow
                    label="Record at full size"
                    note="Records at the screen's own size so a zoom shows real pixels, and makes the edited copy at the resolution you chose. The recording file is bigger."
                    status={prefs.resolution === "original" ? "Already at full size: Resolution is Original." : null}
                    checked={prefs.zoomFullSize}
                    onChange={(v) => save("zoomFullSize", v)}
                  />
                </div>
              </Show>
              <ToggleRow
                icon={<IconScissors />}
                label="Cut dead time"
                note="After a screen recording, cuts the moments where nothing is said and nothing happens, and plays waits faster. Nothing is cut near a click, a key or the mouse moving."
                checked={prefs.cutDeadTime}
                onChange={(v) => save("cutDeadTime", v)}
              />
              <Show when={prefs.cutDeadTime}>
                <div class="subrows" role="group" aria-label="Dead time">
                  <ToggleRow
                    label="Silent pauses"
                    note="Pauses of 1.5 s or more where you don't speak and the screen stays still are cut, with a short fade."
                    checked={prefs.cutPauses}
                    onChange={(v) => save("cutPauses", v)}
                  />
                  <ToggleRow
                    label="Speed up waits"
                    note="Waits of 3 s or more where you don't speak but the screen moves (an install, a build, a page loading) play faster, without sound."
                    checked={prefs.speedUpWaits}
                    onChange={(v) => save("speedUpWaits", v)}
                  />
                  <Show when={prefs.speedUpWaits}>
                    <Line label="Wait speed">
                      <Choice
                        label="Wait speed"
                        value={prefs.waitSpeed}
                        options={WAIT_SPEEDS.map((x) => ({ value: x, label: `${x}×` }))}
                        onChange={(v) => save("waitSpeed", v)}
                      />
                    </Line>
                  </Show>
                </div>
              </Show>
              <ToggleRow
                icon={<IconCursor />}
                label="Cursor highlight"
                note="A ripple on every click, nothing while the mouse rests. Done to the video as soon as the recording stops."
                checked={prefs.recordCursor}
                onChange={(v) => save("recordCursor", v)}
              />
              <Show when={prefs.recordCursor}>
                <Line label="Colour" hint="Right clicks stay a different colour.">
                  <div class="swatches" role="radiogroup" aria-label="Click ripple colour">
                    <For each={CURSOR_COLORS}>
                      {(c) => (
                        <button
                          type="button"
                          role="radio"
                          class="swatch"
                          classList={{ on: prefs.cursorColor === c }}
                          aria-checked={prefs.cursorColor === c}
                          aria-label={c}
                          title={c}
                          style={{ background: c }}
                          onClick={() => save("cursorColor", c)}
                        />
                      )}
                    </For>
                    <input
                      class="color-input"
                      type="color"
                      aria-label="Another colour"
                      title="Another colour"
                      value={prefs.cursorColor}
                      onInput={(e) => save("cursorColor", hexColor(e.currentTarget.value, prefs.cursorColor))}
                    />
                  </div>
                </Line>
              </Show>
            </Card>
            <Card title="Smooth video">
              <ToggleRow
                icon={<IconFps />}
                label="60 fps edited copy"
                note="The edited copy is made at 60 frames a second, so zooms, pans and the cursor glide even when you record at 30. Editing takes longer."
                checked={prefs.smooth60}
                onChange={(v) => save("smooth60", v)}
              />
              <ToggleRow
                icon={<IconCursor />}
                label="Smooth cursor"
                note="The pointer is left out of the recording and drawn back into the edited copy from where it really went, about 120 times a second, so it never jumps."
                status={!cursorToggle() ? "Needs Windows 10 version 2004 or newer." : !prefs.cursor ? "Turn on Mouse pointer in Recording first." : null}
                checked={prefs.smoothCursor}
                disabled={!cursorToggle()}
                onChange={(v) => save("smoothCursor", v)}
              />
            </Card>
            <small class="note">
              With any of these on, each screen recording also gets an edited copy next to it ("- Edited"), the recording itself stays as it is. The shortcuts shown, layouts, chapters and retakes are done in Rekko Editor.
            </small>
          </Section>

          <Section title="Save to">
            <Card>
              <For each={[
                { kind: "video" as const, label: "Videos", title: "Save videos to", icon: <IconScreen /> },
                { kind: "audio" as const, label: "Audio", title: "Save audio recordings to", icon: <IconWave /> },
                { kind: "screenshot" as const, label: "Screenshots", title: "Save screenshots to", icon: <IconShot /> },
              ]}>
                {(f) => (
                  <Line icon={f.icon} label={f.label}>
                    <button type="button" class="path" title={folderFor(prefs, f.kind)} onClick={() => void chooseFolder(f.kind, f.title)}>
                      <span>{fileName(folderFor(prefs, f.kind)) || "Choose"}</span>
                      <IconFolder />
                    </button>
                  </Line>
                )}
              </For>
            </Card>
            <Card>
              <ToggleRow
                icon={<IconTrash />}
                label="Delete without asking"
                note="Deleted files go to the Recycle Bin, with no question first."
                checked={prefs.deleteWithoutAsking}
                onChange={(v) => save("deleteWithoutAsking", v)}
              />
            </Card>
          </Section>

          <Section title="About">
            <div class="about">
              <div class="about-text">
                <span class="about-name">
                  Rekko Screen Recorder <span class="about-ver">{info()?.version ? `v${info()!.version}` : ""}</span>
                </span>
                <small class="about-license">AGPL-3.0</small>
              </div>
              <button type="button" class="icon-btn" title="License" aria-label="Open the license" onClick={() => api.openUrl(LICENSE_URL).catch((e) => setError(e.message))}>
                <IconScale />
              </button>
              <button type="button" class="icon-btn" title="Show log file" aria-label="Show log file" onClick={() => api.openLogFolder().catch(() => {})}>
                <IconLog />
              </button>
              <button type="button" class="icon-btn" title="Rekko on GitHub" aria-label="Open Rekko on GitHub" onClick={() => api.openUrl(REPO_URL).catch((e) => setError(e.message))}>
                <IconGitHub />
              </button>
            </div>
            <Card>
              <Line icon={<IconClapper />} label="Rekko Editor" hint={editorAt() ? "Installed. Recordings open in it to be edited." : "The free add-on that edits your recordings. Not installed."}>
                <Show
                  when={editorAt()}
                  fallback={
                    <button type="button" class="btn" onClick={() => api.openUrl(EDITOR_URL).catch((e) => setError(e.message))}>
                      Get it
                    </button>
                  }
                >
                  <button type="button" class="btn" onClick={() => void openStudio(null)}>
                    Open
                  </button>
                </Show>
              </Line>
            </Card>
            <Card>
              <Line icon={theme() === "dark" ? <IconMoon /> : <IconSun />} label="Theme" stack>
                <Choice
                  label="Theme"
                  value={prefs.appTheme}
                  options={[
                    { value: "system", label: "Auto", title: "Same as Windows", icon: <IconMonitor /> },
                    { value: "light", label: "Light", title: "Light", icon: <IconSun /> },
                    { value: "dark", label: "Dark", title: "Dark", icon: <IconMoon /> },
                  ]}
                  onChange={(v) => save("appTheme", v)}
                />
              </Line>
            </Card>
            <Card>
              <Line icon={<IconDownload />} label="Updates" status={updateStatus()} stack>
                <Show
                  when={newVersion()}
                  fallback={
                    <button type="button" class="btn" disabled={checkingUpdate()} onClick={() => void checkUpdate(true)}>
                      Check now
                    </button>
                  }
                >
                  <button type="button" class="btn primary" disabled={!!updateProgress()} onClick={() => void installUpdate()}>
                    Install {newTag()}
                  </button>
                </Show>
              </Line>
              <Line icon={<IconUndo />} label="Other versions" hint="Go back to an earlier version of Rekko, or to any published one." stack>
                <Show
                  when={releases()}
                  fallback={
                    <button type="button" class="btn" disabled={loadingReleases() || !!updateProgress()} onClick={() => void loadReleases()}>
                      {loadingReleases() ? "Looking…" : "Show versions"}
                    </button>
                  }
                >
                  {(list) => (
                    <Show when={list().length} fallback={<small class="note">No other version to install.</small>}>
                      <label class="select">
                        <select aria-label="Version to install" value={pickedVersion()} onChange={(e) => setPickedVersion(e.currentTarget.value)}>
                          <For each={list()}>
                            {(r) => (
                              <option value={r.tag}>
                                {versionOf(r.tag)}
                                {r.date ? ` · ${r.date.slice(0, 10)}` : ""}
                              </option>
                            )}
                          </For>
                        </select>
                      </label>
                      <button type="button" class="btn" disabled={!pickedVersion() || !!updateProgress()} onClick={() => void installVersion(pickedVersion())}>
                        Install {versionOf(pickedVersion())}
                      </button>
                    </Show>
                  )}
                </Show>
              </Line>
              <ToggleRow
                icon={<IconRefresh />}
                label="Install automatically"
                note="New versions download on their own and install once no recording or editing is in progress, then Rekko restarts."
                checked={prefs.autoUpdate}
                onChange={(v) => save("autoUpdate", v)}
              />
            </Card>
          </Section>
          <Show when={error()}>
            <div class="banner error" role="alert">
              <span>{error()}</span>
              <button type="button" class="x" aria-label="Dismiss" onClick={() => setError(null)}>
                <IconX />
              </button>
            </div>
          </Show>
        </section>
      </Show>

      <Show when={editOpen()}>
        {(p) => {
          const st = () => edits[p()];
          const running = () => {
            const v = st();
            return v && !("done" in v) ? v : null;
          };
          // Closes by itself when the editing ends.
          createEffect(() => {
            if (!running()) setEditOpen(null);
          });
          return (
            <Show when={running()}>
              {(r) => (
                <EditSteps
                  name={fileName(p()).replace(/\.(mp4|wmv)$/i, "")}
                  st={r()}
                  onClose={() => setEditOpen(null)}
                  onStop={() => void stopEditing(p())}
                />
              )}
            </Show>
          );
        }}
      </Show>
      <Show when={confirmReq()}>{(req) => <ConfirmDialog req={req()} />}</Show>
    </div>
  );
}
