import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, type JSX } from "solid-js";
import { createStore } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import { listen } from "@tauri-apps/api/event";
import { platformOf, WINDOWS_NOTES, words } from "./platform.ts";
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
  type CameraCorner,
  type CameraInfo,
  type Edited,
  type Finished,
  type FormatStatus,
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
import { type Advice, adviceFor } from "./advice.ts";
import { bubbleQueue } from "./bubbleQueue.ts";
import { LevelTrace, createLiveLevels, setAudioPlatform } from "./LiveAudio";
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
  hexColor,
  activeShortcuts,
  areaLabel,
  availability,
  bubbleOptions,
  cameraInUse,
  cameraPosition,
  folderFor,
  formatProblem,
  isNewer,
  downgradeWarnings,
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
  timeLeft,
  CURSOR_COLORS,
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
/** A toolbox: the live Tools tab. */
const IconTools = () => (
  <Icon>
    <rect x="2.5" y="7" width="15" height="9.5" rx="1" />
    <path d="M7 7V4.5h6V7M2.5 11h15M8.5 11v1.5h3V11" />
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

  const [view, setView] = createSignal<"main" | "settings" | "library">("main");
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
    const line = made.join(", ");
    return line ? line.charAt(0).toUpperCase() + line.slice(1) + "." : "Nothing needed changing.";
  }
  /** A recording is being edited (or waits for it). */
  const editing = () => Object.values(edits).some((e) => !("done" in e));
  /** Editings not over yet, in the order they were asked for. */
  const editQueue = () => Object.entries(edits).filter((e): e is [string, Exclude<EditState, { done: true }>] => !("done" in e[1]));
  const lastPathOrNull = () => {
    const l = last();
    return l?.kind === "take" ? l.take.path : null;
  };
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
      captureBlocked: words(platformOf(info()?.platform), !!info()?.wayland).captureBlocked,
      cameraSupported: (info()?.notes ?? WINDOWS_NOTES).camera,
      hasSource: !!selected(),
      micStarting: micStarting(),
    }),
  );
  const cursorToggle = () => info()?.capabilities?.cursor_toggle !== false;
  /** Which system this is, its words, and what it can do. */
  const platform = () => platformOf(info()?.platform);
  const say = () => words(platform(), !!info()?.wayland);
  const can = () => info()?.notes ?? WINDOWS_NOTES;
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
  /** Settings → Updates: the Other versions list, folded away until opened. */
  const [otherOpen, setOtherOpen] = createSignal(false);
  /** The version picked is older than this Rekko. */
  const pickedIsOlder = () => !!pickedVersion() && isNewer(info()?.version ?? "", pickedVersion());
  /** What going back to the picked version changes. */
  const downgrade = () => downgradeWarnings(pickedVersion(), info()?.version ?? "", (releases() ?? []).map((r) => r.tag));
  /** Installs the version picked (older or newer); Rekko restarts in it. */
  async function installVersion(tag: string) {
    const r = releases()?.find((x) => x.tag === tag);
    if (!r) return;
    const v = versionOf(tag);
    const older = !isNewer(tag, info()?.version ?? "");
    const ok = await ask({
      title: older ? `Go back to Rekko ${v}?` : `Install Rekko ${v}?`,
      body: older
        ? `${downgradeWarnings(tag, info()?.version ?? "", (releases() ?? []).map((x) => x.tag)).join(" ")} Rekko restarts in ${v} once no recording or editing is in progress. Your recordings stay as they are. Settings → Updates → Check now brings the newest version back.`
        : `Rekko changes to ${v} and restarts once no recording or editing is in progress.`,
      ok: older ? `Go back to ${v}` : `Install ${v}`,
      cancel: "Cancel",
      danger: older,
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
    return updateMsg() ?? (checkingUpdate() ? "Checking for a newer version…" : "Check for a newer version.");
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
    const secs = prefs.recordCountdown;
    void startRecording(secs > 0);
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
      body: one ? `"${label}" will be moved to ${say().bin}.` : `They will be moved to ${say().bin}.`,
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
    setAudioPlatform(platformOf(info()?.platform));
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

  /** What an editing made, with a button to play the edited copy. */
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
                          </div>
                        </>
                      )}
                    </Show>
                  </div>
  );

  return (
    <div class="app" classList={{ rec: recording(), counting: phase() === "counting", starting: phase() === "starting" || phase() === "restarting", paused: paused() && phase() === "recording" }}>
      <Show when={view() === "main"}>
        <main class="main">
          <Show when={unsupported() && !audioOnly()}>
            <div class="banner error">{say().captureBlocked}</div>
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
          {/* Screen: what to record */}
          <div class="home-group">
          <span class="group-label">{audioOnly() ? "Source" : "Screen"}</span>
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
          </div>

          {/* Sound: microphone and system sound, with live levels */}
          <div class="home-group">
          <span class="group-label">Sound</span>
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
          </div>
          </div>

          {/* Camera: the switch, and its details under it once it is on */}
          <div class="home-group">
          <span class="group-label">Camera</span>
          <div class="group">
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
            <Show when={showCamera()}>
              <div class="row cam-details" classList={{ off: busy() }}>
                <ul class="sub-list" aria-label="Camera details">
                  <li class="sub">
                    <span class="sub-name">Device</span>
                    <label class="select sub-select">
                      <select
                        aria-label="Camera device"
                        value={selectedCamera()}
                        disabled={busy()}
                        onMouseDown={() => void refreshCameras()}
                        onChange={(e) => save("cameraId", e.currentTarget.value)}
                      >
                        <Show when={cameras()?.length} fallback={<option value="">No camera found</option>}>
                          <For each={cameras()!}>{(c) => <option value={c.id}>{c.name}</option>}</For>
                        </Show>
                      </select>
                    </label>
                  </li>
                  <li class="sub">
                    <span class="sub-name" title="Or drag the camera anywhere on the screen. Picking a corner puts it back.">
                      Corner
                      <Show when={prefs.cameraPosition}>
                        <small>moved</small>
                      </Show>
                    </span>
                    <Choice
                      label="Camera corner"
                      value={(prefs.cameraPosition ? null : prefs.cameraCorner) as CameraCorner}
                      disabled={busy()}
                      options={[
                        { value: "top-left", label: "↖", title: "Top left" },
                        { value: "top-right", label: "↗", title: "Top right" },
                        { value: "bottom-left", label: "↙", title: "Bottom left" },
                        { value: "bottom-right", label: "↘", title: "Bottom right" },
                      ]}
                      onChange={(v) => {
                        save("cameraPosition", null);
                        save("cameraCorner", v);
                      }}
                    />
                  </li>
                  <li class="sub">
                    <span class="sub-name">Size</span>
                    <Choice
                      label="Camera size"
                      value={prefs.cameraSize}
                      disabled={busy()}
                      options={[
                        { value: "small", label: "S", title: "Small" },
                        { value: "medium", label: "M", title: "Medium" },
                        { value: "large", label: "L", title: "Large" },
                      ]}
                      onChange={(v) => save("cameraSize", v)}
                    />
                  </li>
                  <li class="sub">
                    <span class="sub-name" title="Blur softens what is behind you. Silhouette removes it: only you appear, in a portrait frame. Both use more of the processor.">
                      Background
                    </span>
                    <Choice
                      label="Camera background"
                      value={prefs.cameraBackground}
                      disabled={busy()}
                      options={[
                        { value: "off", label: "Off", title: "The camera as it is" },
                        { value: "blur", label: "Blur", title: "Blur what is behind you" },
                        { value: "silhouette", label: "Cut out", title: "Silhouette: only you, background removed" },
                      ]}
                      onChange={(v) => save("cameraBackground", v)}
                    />
                  </li>
                </ul>
              </div>
            </Show>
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
            <button type="button" class="foot-btn" title={`Your recordings (${currentFolder() || (audioOnly() ? "Music" : "Videos")})`} disabled={busy()} onClick={openLibrary}>
              <IconList />
              <span>Recordings</span>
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
                          <span class="item-kind" aria-hidden="true">
                            {r.kind === "screenshot" ? <IconShot /> : r.kind === "audio" ? <IconWave /> : <IconFilm />}
                          </span>
                          <span class="item-text">
                            <span class="take-name">{r.name.replace(/\.(mp4|wmv|m4a|mp3|wav|flac|wma|png)$/i, "")}</span>
                            <small>
                              {r.duration_ms != null ? `${formatTimecode(r.duration_ms).main} · ` : ""}
                              {formatBytes(r.size_bytes)} · {formatDate(r.modified)}
                            </small>
                          </span>
                        </button>
                        <div class="item-foot">
                          <span class="item-tag">{r.kind === "screenshot" ? "Screenshot" : r.kind === "audio" ? "Audio" : r.made ? "Edited video" : "Video"}</span>
                          <Show when={!selecting()}>
                            <span class="item-actions">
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
                            </span>
                          </Show>
                        </div>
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
              <Line
                icon={<IconChip />}
                label="Encoder"
                hint={can().gpu_encoder ? encoderNote() : "Rekko encodes on the processor on Linux (x264), on every PC."}
                status={can().gpu_encoder && prefs.encoder === "auto" && prefs.gpuBad ? "The GPU failed before, so Auto uses the CPU." : null}
              >
                <Show when={can().gpu_encoder} fallback={<small>CPU</small>}>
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
                </Show>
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
            </Card>
            <Card>
              <ToggleRow
                icon={<IconCursor />}
                label="Mouse pointer"
                note="Show the pointer in videos and screenshots."
                status={!cursorToggle() ? say().pointerFixed : null}
                checked={prefs.cursor}
                disabled={!cursorToggle()}
                onChange={(v) => save("cursor", v)}
              />
              <ToggleRow
                icon={<IconEyeOff />}
                label="Hide Rekko in recordings"
                note="Keeps this window out of videos and screenshots."
                status={can().hide_own ? null : say().hideOwnMissing}
                disabled={!can().hide_own}
                checked={prefs.hideSelf && can().hide_own}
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
                status={can().drawing ? null : say().onlyWindows("Drawing on the screen")}
                disabled={!can().drawing}
                checked={prefs.drawing && can().drawing}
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
                status={
                  !can().smooth_cursor
                    ? platform() === "windows"
                      ? "Needs Windows 10 version 2004 or newer."
                      : platform() === "macos"
                        ? "The smooth cursor isn't on macOS yet: the edited copy keeps the pointer as recorded."
                        : "Needs an X11 desktop (Wayland draws the pointer itself)."
                    : !prefs.cursor
                      ? "Turn on Mouse pointer in Recording first."
                      : null
                }
                checked={prefs.smoothCursor && can().smooth_cursor}
                disabled={!can().smooth_cursor}
                onChange={(v) => save("smoothCursor", v)}
              />
            </Card>
            <small class="note">
              With any of these on, each screen recording also gets an edited copy next to it ("- Edited"), the recording itself stays as it is.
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
                note={`Deleted files go to ${say().bin}, with no question first.`}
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
              <Line icon={theme() === "dark" ? <IconMoon /> : <IconSun />} label="Theme" stack>
                <Choice
                  label="Theme"
                  value={prefs.appTheme}
                  options={[
                    { value: "system", label: "Auto", title: say().sameAsSystem, icon: <IconMonitor /> },
                    { value: "light", label: "Light", title: "Light", icon: <IconSun /> },
                    { value: "dark", label: "Dark", title: "Dark", icon: <IconMoon /> },
                  ]}
                  onChange={(v) => save("appTheme", v)}
                />
              </Line>
            </Card>
            <Card>
              <div class="upd">
                <span class="line-ic">
                  <IconDownload />
                </span>
                <span class="upd-text">
                  <span class="upd-name">Rekko {info()?.version ?? ""}</span>
                  <small classList={{ fresh: !!newVersion() && !updateProgress() }} aria-live="polite">
                    {updateStatus()}
                  </small>
                </span>
                <Show
                  when={newVersion()}
                  fallback={
                    <button type="button" class="btn" disabled={checkingUpdate()} onClick={() => void checkUpdate(true)}>
                      {checkingUpdate() ? "Checking…" : "Check now"}
                    </button>
                  }
                >
                  <button type="button" class="btn primary" disabled={!!updateProgress()} onClick={() => void installUpdate()}>
                    Install {newTag()}
                  </button>
                </Show>
              </div>
              <ToggleRow
                icon={<IconRefresh />}
                label="Install automatically"
                note="New versions download on their own and install once no recording or editing is in progress, then Rekko restarts."
                checked={prefs.autoUpdate}
                onChange={(v) => save("autoUpdate", v)}
              />
              <div class="upd-other">
                <button
                  type="button"
                  class="upd-toggle"
                  aria-expanded={otherOpen()}
                  disabled={loadingReleases()}
                  onClick={() => {
                    const open = !otherOpen();
                    setOtherOpen(open);
                    if (open && !releases()) void loadReleases();
                  }}
                >
                  <span class="line-ic">
                    <IconUndo />
                  </span>
                  <span class="upd-toggle-name">Other versions</span>
                  <small>{loadingReleases() ? "Looking…" : otherOpen() ? "" : "Go back or pick any version"}</small>
                  <svg class="chev" classList={{ up: otherOpen() }} viewBox="0 0 20 20" width="14" height="14" aria-hidden="true">
                    <path d="M6 8l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
                  </svg>
                </button>
                <Show when={otherOpen() && releases()}>
                  {(list) => (
                    <Show when={list().length} fallback={<small class="note upd-none">No other version to install.</small>}>
                      <div class="upd-pick">
                        <label class="select">
                          <select aria-label="Version to install" value={pickedVersion()} onChange={(e) => setPickedVersion(e.currentTarget.value)}>
                            <For each={list()}>
                              {(r) => (
                                <option value={r.tag}>
                                  {versionOf(r.tag)}
                                  {r.date ? ` · ${r.date.slice(0, 10)}` : ""}
                                  {isNewer(r.tag, info()?.version ?? "") ? " · newer" : " · older"}
                                </option>
                              )}
                            </For>
                          </select>
                        </label>
                        <button
                          type="button"
                          class="btn"
                          classList={{ warn: pickedIsOlder() }}
                          disabled={!pickedVersion() || !!updateProgress()}
                          onClick={() => void installVersion(pickedVersion())}
                        >
                          {pickedIsOlder() ? `Go back to ${versionOf(pickedVersion())}` : `Install ${versionOf(pickedVersion())}`}
                        </button>
                      </div>
                      <Show when={downgrade().length}>
                        <div class="warn-box" role="note">
                          <IconInfo />
                          <span>
                            <b>{versionOf(pickedVersion())} is older than the version you have.</b>
                            <For each={downgrade()}>{(w) => <span class="warn-line">{w}</span>}</For>
                          </span>
                        </div>
                      </Show>
                    </Show>
                  )}
                </Show>
              </div>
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
