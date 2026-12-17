import { For, Show, createEffect, createMemo, createSignal, on, onCleanup, onMount, type JSX } from "solid-js";
import { createStore } from "solid-js/store";
import { Dynamic } from "solid-js/web";
import { listen } from "@tauri-apps/api/event";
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
  type FormatStatus,
  type ModelStatus,
  type PostDone,
  type PostProgress,
  type Latest,
  type Recording,
  type Resolution,
  type Shot,
  type SourceSel,
  type Sources,
  type Status,
  type VideoFormat,
} from "./api";
import { bubbleQueue } from "./bubbleQueue.ts";
import { LevelTrace, createLiveLevels } from "./LiveAudio";
import {
  AUDIO_FORMATS,
  COUNTDOWNS,
  DEFAULT_PREFS,
  PREFS_KEY,
  RESOLUTIONS,
  SHORTCUT_KEYS,
  SHORTCUT_NAMES,
  SHORTCUT_OF,
  SUBTITLE_LANGUAGES,
  VIDEO_FORMATS,
  ZOOM_LEVELS,
  activeShortcuts,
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
  shortcutClash,
  usableFormat,
  screenshotSource,
  sourceExists,
  type Prefs,
  type ShortcutAction,
  type ShortcutKey,
  type ShotKind,
  type SubtitleLanguage,
} from "./model.ts";
import { allSelected, prune, selectAll, selectedPaths, toggle as toggleSelected } from "./selection.ts";
import { DEFAULT_SHORTCUTS, fromKeyPress } from "./shortcuts.ts";
import { tabKeyTarget, tabSlug } from "./tabs.ts";

/** Shown in a popup when the user turns the camera on. */
const CAMERA_BETA = { title: "Camera is in beta", body: "Turning it on may reduce video smoothness." };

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
type EditState = { label: string; percent: number } | { done: true; result: Edited | null; error: string | null };

/** The action of each shortcut setting. */
const ACTION_OF = Object.fromEntries(Object.entries(SHORTCUT_OF).map(([a, k]) => [k, a])) as Record<ShortcutKey, ShortcutAction>;

/** Where to switch on the feature a shortcut belongs to, when it is off. */
const SHORTCUT_NEEDS: Partial<Record<ShortcutKey, string>> = {
  drawShortcut: "Draw on the screen",
  layoutShortcut: "Switch the layout",
  chapterShortcut: "Chapters",
  redoShortcut: "Redo the last sentence",
  notesShortcut: "Notes window",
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
/** "Camera" with its Beta tag. */
const CameraTitle = () => (
  <span class="title">
    Camera
    <span class="beta">Beta</span>
  </span>
);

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
/** Sparkles: the Effects tab. */
const IconSparkle = () => (
  <Icon>
    <path d="M8 3.5l1.3 3.7 3.7 1.3-3.7 1.3L8 13.5l-1.3-3.7-3.7-1.3 3.7-1.3z" />
    <path d="M14.5 11.5l.6 1.7 1.7.6-1.7.6-.6 1.7-.6-1.7-1.7-.6 1.7-.6z" />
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

/** A settings line with a switch: label, a one-line note, and an optional icon. */
function ToggleRow(props: { label: string; note: string; checked: boolean; disabled?: boolean; icon?: JSX.Element; onChange: (v: boolean) => void }) {
  return (
    <div class="row plain">
      <Show when={props.icon}>
        <span class="ic">{props.icon}</span>
      </Show>
      <span class="text">
        {props.label}
        <small class="wrap">{props.note}</small>
      </span>
      <Switch label={props.label} checked={props.checked} disabled={props.disabled} onChange={props.onChange} />
    </div>
  );
}

function Choice<T extends string | number>(props: {
  value: T;
  options: { value: T; label: string; title?: string }[];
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
            {o.label}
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
const SETTINGS_TABS = ["Recording", "Audio", "Camera", "Effects", "Editing", "Shortcuts", "Save to", "About"];
/** Each tab shows only its icon; the title is its tooltip and accessible name. */
const TAB_ICONS: Record<string, () => JSX.Element> = {
  Recording: IconScreen,
  Audio: IconMic,
  Camera: IconCamera,
  Effects: IconSparkle,
  Editing: IconScissors,
  Shortcuts: IconKeys,
  "Save to": IconFolder,
  About: IconInfo,
};
/** The open Settings tab; kept for the whole session. */
const [settingsTab, setSettingsTab] = createSignal(SETTINGS_TABS[0]);

/** The tab bar above the settings: one tab per Section. */
function SettingsTabs() {
  let list: HTMLDivElement | undefined;
  const tabs = () => Array.from(list?.querySelectorAll<HTMLButtonElement>("[role=tab]") ?? []);
  const pick = (i: number) => setSettingsTab(SETTINGS_TABS[i]);
  const onKey = (e: KeyboardEvent) => {
    const next = tabKeyTarget(e.key, SETTINGS_TABS.indexOf(settingsTab()), SETTINGS_TABS.length);
    if (next === null) return;
    e.preventDefault();
    pick(next);
    tabs()[next]?.focus();
  };
  return (
    <div class="tabs" role="tablist" aria-label="Settings" ref={list} onKeyDown={onKey}>
      <For each={SETTINGS_TABS}>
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

type ConfirmReq = {
  title: string;
  body?: string;
  ok: string;
  danger?: boolean;
  /** A message with only an OK button, no Cancel. */
  alert?: boolean;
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
              Cancel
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

/** A file format picker; formats this PC can't write are greyed out with the reason. */
function FormatField<T extends VideoFormat | AudioFormat>(props: {
  label: string;
  formats: readonly { id: T; label: string; note: string }[];
  value: T;
  fallback: T;
  status: FormatStatus[] | null | undefined;
  onChange: (v: T) => void;
}) {
  const problem = () => formatProblem(props.value, props.status);
  const fallbackLabel = () => props.formats.find((f) => f.id === props.fallback)?.label ?? props.fallback;
  return (
    <div class="field">
      <span class="label">{props.label}</span>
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
      <small class="note">
        {problem()
          ? `${problem()} Rekko records ${fallbackLabel()} instead.`
          : props.formats.find((f) => f.id === props.value)?.note}
        <Show when={props.status === null}> Checking which formats work on this PC…</Show>
      </small>
    </div>
  );
}

/* ---------- app ---------- */

export default function App() {
  const [prefs, setPrefs] = createStore<Prefs>(loadPrefs());
  const save = <K extends keyof Prefs>(k: K, v: Prefs[K]) => {
    setPrefs(k, v);
    localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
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
  /** The editing of the last recording, if any. */
  const lastEdit = () => {
    const l = last();
    return l?.kind === "take" ? (edits[l.take.path] ?? null) : null;
  };
  const editingNow = (l: LastItem) => l.kind === "take" && !!edits[l.take.path] && !("done" in edits[l.take.path]);
  /** One line on what the editing changed. */
  function editSummary(r: Edited): string {
    const made: string[] = [];
    if (r.edited) made.push("Video edited");
    if (r.subtitlesPath) made.push("subtitles added");
    if (r.shortPath) made.push("Short saved");
    if (r.chaptersPath) made.push("chapter list saved");
    const line = made.join(", ");
    return line ? line.charAt(0).toUpperCase() + line.slice(1) + "." : "Nothing needed changing.";
  }
  async function copyChapters(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      flash("Chapters copied. Paste them in the YouTube description.");
    } catch {
      setError("Couldn't copy the chapters.");
    }
  }
  /** A recording is being edited (or waits for it). */
  const editing = () => Object.values(edits).some((e) => !("done" in e));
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

  const busy = () => phase() !== "idle";
  const recording = () => phase() === "recording" || phase() === "stopping" || phase() === "restarting";
  const audioOnly = () => prefs.mode === "audio";
  const cameraCount = () => cameras()?.length ?? null;

  /** Live input levels for the rows; the inputs stay open only on the main screen. */
  const levels = createLiveLevels(() => ({ mic: prefs.mic && view() === "main", system: prefs.system && view() === "main" }));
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
  /** The camera switch. The camera is still in beta, so turning it on says what that means in a popup. */
  const setCamera = (on: boolean) => {
    save("camera", on);
    if (on) void ask({ ...CAMERA_BETA, ok: "OK", alert: true });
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
  /** Download progress (percent) while an update installs. */
  const [updating, setUpdating] = createSignal<number | null>(null);
  const [checkingUpdate, setCheckingUpdate] = createSignal(false);
  /** The result of the last manual check, shown in Settings. */
  const [updateMsg, setUpdateMsg] = createSignal<string | null>(null);
  /** The "new version" banner was closed for this version. */
  const [updateHidden, setUpdateHidden] = createSignal(false);
  const newTag = () => newVersion()?.tag.replace(/^v/i, "") ?? "";

  /** Asks GitHub for a newer Rekko. At launch it stays quiet unless there is one. */
  async function checkUpdate(manual: boolean) {
    if (checkingUpdate()) return;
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

  /** Downloads and installs the new version; Rekko then closes and starts again. Never during a recording. */
  async function installUpdate() {
    const u = newVersion();
    if (!u || updating() !== null || phase() !== "idle") return;
    setUpdating(0);
    setUpdateMsg(null);
    try {
      await api.installUpdate(u);
    } catch (e) {
      setUpdating(null);
      const msg = `Couldn't install the update: ${e instanceof Error ? e.message : String(e)}`;
      setUpdateMsg(msg);
      setError(msg);
    }
  }

  function hideUpdate() {
    const u = newVersion();
    if (u) localStorage.setItem("rekko.skipUpdate", u.tag);
    setUpdateHidden(true);
  }

  // Automatic updates: install as soon as Rekko isn't recording. One try per launch.
  let autoTried = false;
  createEffect(() => {
    if (!prefs.autoUpdate || !newVersion() || phase() !== "idle" || editing() || autoTried) return;
    autoTried = true;
    void installUpdate();
  });

  /** What Settings says about updates. */
  const updateStatus = () => {
    const pct = updating();
    if (pct !== null) return `Downloading Rekko ${newTag()}… ${pct}%`;
    if (newVersion()) return phase() === "idle" ? `Rekko ${newTag()} is available.` : `Rekko ${newTag()} is available. You can install it once the recording is over.`;
    return updateMsg() ?? (checkingUpdate() ? "Checking…" : `You have Rekko ${info()?.version ?? ""}.`);
  };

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
      return m ? `${m.width} × ${m.height}${m.primary ? " · main" : ""}` : "";
    }
    const w = sources().windows.find((w) => w.id === s.id);
    return w ? (w.process || "window").replace(/\.exe$/i, "") : "";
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
      body: "Every setting goes back to its default, including shortcuts, formats and save folders. Your recordings are kept.",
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
  function setSubtitles(on: boolean) {
    save("subtitles", on);
    if (on && !model().ready && !model().downloading) void downloadModel();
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
    return "The speech model (about 150 MB) downloads once, the first time.";
  };

  /** Picks the logo shown in the intro and outro. */
  async function pickLogo() {
    const file = await openDialog({ title: "Pick your logo", filters: [{ name: "Pictures", extensions: ["png", "jpg", "jpeg"] }] });
    if (typeof file === "string") save("introLogo", file);
  }

  /** The colours in use: "system" follows Windows. */
  const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
  const [systemDark, setSystemDark] = createSignal(darkQuery.matches);
  const onScheme = (e: MediaQueryListEvent) => setSystemDark(e.matches);
  darkQuery.addEventListener("change", onScheme);
  onCleanup(() => darkQuery.removeEventListener("change", onScheme));
  const theme = () => (prefs.theme === "system" ? (systemDark() ? "dark" : "light") : prefs.theme);
  createEffect(() => {
    document.documentElement.dataset.theme = theme();
  });

  // Camera background blur is read by the camera thread.
  createEffect(() => void api.setCameraBlur(prefs.cameraBlur).catch(() => {}));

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
  function beginRecording() {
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

  async function stopRecording(reason?: string | null) {
    if (phase() === "stopping") return;
    stopPolling();
    setPhase("stopping");
    try {
      const done = await api.stop();
      setLast({ kind: "take", take: done });
      if (done.editing && !edits[done.path]) setEdits(done.path, { label: "Waiting to edit", percent: 0 });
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
    // Keep this window out of the picture (while recording, leave the
    // "hide this window" choice as it is so the video doesn't flicker).
    const hide = !busy() && !prefs.hideSelf;
    try {
      if (hide) await api.setExcludeFromCapture(true).catch(() => false);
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
      if (hide) await api.setExcludeFromCapture(false).catch(() => false);
      setShooting(false);
    }
  }

  const libraryPaths = createMemo(() => (library() ?? []).map((r) => r.path));

  async function refreshLibrary() {
    const dirs = libraryFolders(prefs);
    setLibrary(dirs.length ? await api.listRecordings(dirs).catch(() => []) : []);
    setPicked((p) => prune(p, libraryPaths()));
  }

  function openLibrary() {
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
    if (phase() === "idle") beginRecording();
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
    const unlistenLayout = await listen<string>("layout", (e) => flash(`Layout: ${e.payload}`));
    onCleanup(unlistenLayout);
    const unlistenChapter = await listen("chapter", () => flash("Chapter added"));
    onCleanup(unlistenChapter);
    const unlistenRedo = await listen("redo", () => flash("Say it again: the last sentence will be cut"));
    onCleanup(unlistenRedo);
    // The editing after a recording.
    const unlistenPost = await listen<PostProgress>("post-progress", (e) =>
      setEdits(e.payload.path, { label: e.payload.label, percent: e.payload.percent }),
    );
    onCleanup(unlistenPost);
    const unlistenPostDone = await listen<PostDone>("post-done", (e) => {
      const { path, result, error } = e.payload;
      setEdits(path, { done: true, result, error });
      const l = last();
      if (l?.kind === "take" && l.take.path === path && result?.edited) {
        setLast({ kind: "take", take: { ...l.take, size_bytes: result.sizeBytes, duration_ms: result.durationMs } });
      }
    });
    onCleanup(unlistenPostDone);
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

  return (
    <div class="app" classList={{ rec: recording(), counting: phase() === "counting", starting: phase() === "starting" || phase() === "restarting", paused: paused() && phase() === "recording" }}>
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
          <Show when={newVersion() && (!updateHidden() || updating() !== null)}>
            <div class="banner update" role="status">
              <span>{updating() !== null ? `Updating to Rekko ${newTag()}… ${updating()}%. Rekko restarts when it's done.` : `Rekko ${newTag()} is available.`}</span>
              <Show when={updating() === null}>
                <button type="button" class="link" disabled={phase() !== "idle"} title={phase() !== "idle" ? "Available once the recording is over" : undefined} onClick={() => void installUpdate()}>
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
                <span class="level">
                  <LevelTrace level={levels().mic} on={prefs.mic} label="Microphone level" />
                </span>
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
                <span class="level">
                  <LevelTrace level={levels().system} on={prefs.system} label="System sound level" />
                </span>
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
          <Show when={!busy() && lastEdit()}>
            {(ed) => {
              const st = ed();
              return "done" in st ? (
                <Show when={st.error || st.result}>
                  <div class="edit-result" role="status">
                    <Show when={st.error}>
                      <small class="note bad">{st.error}</small>
                    </Show>
                    <Show when={st.result}>
                      {(r) => (
                        <>
                          <small class="note">{editSummary(r())}</small>
                          <For each={r().warnings}>{(w) => <small class="note bad">{w}</small>}</For>
                          <div class="row-actions">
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
                          </div>
                        </>
                      )}
                    </Show>
                  </div>
                </Show>
              ) : (
                <div class="edit-progress" role="status">
                  <div class="edit-line">
                    <small class="note">
                      {st.label}… {st.percent}%
                    </small>
                    <button type="button" class="link" onClick={() => api.cancelEditing().catch(() => {})}>
                      Stop
                    </button>
                  </div>
                  <div class="edit-bar">
                    <span style={{ width: `${st.percent}%` }} />
                  </div>
                </div>
              );
            }}
          </Show>

          <footer class="foot">
            <span class="foot-actions foot-left">
              <button type="button" class="icon-btn" title="Recordings" aria-label="Recordings" disabled={busy()} onClick={openLibrary}>
                <IconList />
              </button>
              <button type="button" class="link folder" title={currentFolder()} onClick={() => currentFolder() && api.openPath(currentFolder()).catch(() => {})}>
                <IconFolder />
                <span>{fileName(currentFolder()) || (audioOnly() ? "Music" : "Videos")}</span>
              </button>
            </span>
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
              <button
                type="button"
                class="icon-btn"
                title={theme() === "dark" ? "Light theme" : "Dark theme"}
                aria-label={theme() === "dark" ? "Switch to the light theme" : "Switch to the dark theme"}
                onClick={() => save("theme", theme() === "dark" ? "light" : "dark")}
              >
                <Show when={theme() === "dark"} fallback={<IconMoon />}>
                  <IconSun />
                </Show>
              </button>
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
                  <button type="button" class="icon-btn" title="Open folder" onClick={() => currentFolder() && api.openPath(currentFolder()).catch(() => {})}>
                    <IconFolder />
                  </button>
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
              class="icon-btn head-end"
              title="Reset all settings to default"
              aria-label="Reset all settings to default"
              disabled={busy()}
              onClick={() => void resetAll()}
            >
              <IconRestart />
            </button>
          </header>
          <SettingsTabs />

          <Section title="Recording">
            <FormatField
              label="Video format"
              formats={VIDEO_FORMATS}
              value={prefs.videoFormat}
              fallback={DEFAULT_PREFS.videoFormat}
              status={info()?.formats}
              onChange={(v) => save("videoFormat", v)}
            />

            <div class="field">
              <span class="label">Resolution</span>
              <label class="select">
                <select aria-label="Resolution" value={prefs.resolution} onChange={(e) => save("resolution", e.currentTarget.value as Resolution)}>
                  <For each={RESOLUTIONS}>{(r) => <option value={r}>{resolutionLabel(r)}</option>}</For>
                </select>
              </label>
              <small class="note">
                {prefs.resolution === "original"
                  ? "Records at the size of the screen, window or area."
                  : "Sets the video height; the width keeps the shape. Smaller sources are recorded at their own size."}
              </small>
            </div>

            <div class="field">
              <span class="label">Frame rate</span>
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
            </div>

            <div class="field">
              <span class="label">Countdown</span>
              <Choice
                label="Countdown"
                value={prefs.recordCountdown}
                options={COUNTDOWNS.map((s) => ({ value: s, label: s ? `${s} s` : "Off", title: s ? `Count down ${s} seconds before recording` : "Start recording at once" }))}
                onChange={(v) => save("recordCountdown", v)}
              />
              <small class="note">
                {prefs.recordCountdown ? "Rekko gets ready first, then counts down on your screen. Recording starts at zero. Click record or press Esc to cancel." : "Recording starts as soon as you click record."}
              </small>
            </div>

            <div class="field">
              <span class="label">Encoder</span>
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
              <small class="note">
                {encoderNote()}
                <Show when={prefs.encoder === "auto" && prefs.gpuBad}>
                  {" "}
                  <button type="button" class="link" onClick={() => save("gpuBad", false)}>
                    Try GPU again
                  </button>
                </Show>
              </small>
            </div>

            <ToggleRow
              icon={<IconCursor />}
              label="Mouse pointer"
              note={!cursorToggle() ? "Hiding the pointer needs Windows 10 version 2004 or newer." : prefs.cursor ? "Shown in videos and screenshots." : "Hidden in videos and screenshots."}
              checked={prefs.cursor}
              disabled={!cursorToggle()}
              onChange={(v) => save("cursor", v)}
            />
            <ToggleRow
              label="Hide Rekko in recordings"
              note="Keeps this window out of videos and screenshots."
              checked={prefs.hideSelf}
              onChange={(v) => {
                save("hideSelf", v);
                void api.setExcludeFromCapture(v);
              }}
            />
          </Section>

          <Section title="Audio">
            <FormatField
              label="Audio-only format"
              formats={AUDIO_FORMATS}
              value={prefs.audioFormat}
              fallback={DEFAULT_PREFS.audioFormat}
              status={info()?.formats}
              onChange={(v) => save("audioFormat", v)}
            />
            <ToggleRow
              icon={<IconMic />}
              label="Microphone enhancement"
              note="Reduces background noise and evens out the volume."
              checked={prefs.micEnhance}
              onChange={(v) => save("micEnhance", v)}
            />
          </Section>

          <Section title="Camera">
            <div class="field">
              <span class="label">Device</span>
              <label class="select">
                <select aria-label="Camera" value={selectedCamera()} onMouseDown={() => void refreshCameras()} onChange={(e) => save("cameraId", e.currentTarget.value)}>
                  <Show when={cameras()?.length} fallback={<option value="">No camera found</option>}>
                    <For each={cameras()!}>{(c) => <option value={c.id}>{c.name}</option>}</For>
                  </Show>
                </select>
              </label>
            </div>
            <div class="field">
              <span class="label">Corner</span>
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
            </div>
            <div class="field">
              <span class="label">Size</span>
              <Choice
                label="Camera size"
                value={prefs.cameraSize}
                options={[
                  { value: "small", label: "Small" },
                  { value: "medium", label: "Medium" },
                  { value: "large", label: "Large" },
                ]}
                onChange={(v) => save("cameraSize", v)}
              />
              <small class="note">Turn on Camera on the main screen to add it to screen recordings. Drag the camera circle to move it anywhere; picking a corner puts it back.</small>
            </div>
            <ToggleRow
              label="Blur the background"
              note="Blurs what is behind you in the camera. Uses more of the processor."
              checked={prefs.cameraBlur}
              onChange={(v) => save("cameraBlur", v)}
            />
          </Section>

          <Section title="Shortcuts">
            <For each={[...SHORTCUT_KEYS]}>
              {(key) => {
                const action = ACTION_OF[key];
                const off = () => activeShortcuts(prefs)[action] === null;
                return (
                  <div classList={{ "key-off": off() }}>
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
                    <Show when={off() && SHORTCUT_NEEDS[key]}>
                      <small class="note">
                        {key === "layoutShortcut" && prefs.layouts ? "Works in screen recordings." : `Off. Turn on "${SHORTCUT_NEEDS[key]}" in Effects to use it.`}
                      </small>
                    </Show>
                  </div>
                );
              }}
            </For>
            <small class="note">Click a box, then press the new keys. Esc cancels. They work in every app, while Rekko runs.</small>
          </Section>

          <Section title="Effects">
            <span class="label">While recording</span>
            <ToggleRow
              label="Highlight the cursor"
              note="A soft halo around the mouse and a ripple on every click."
              checked={prefs.cursorHighlight}
              onChange={(v) => save("cursorHighlight", v)}
            />
            <ToggleRow
              label="Show keyboard shortcuts"
              note="Shortcuts you press, like Ctrl+S, appear at the bottom of the video. Plain typing never shows."
              checked={prefs.keystrokes}
              onChange={(v) => save("keystrokes", v)}
            />
            <ToggleRow
              label="Draw on the screen"
              note={`Press ${prefs.drawShortcut} while recording to draw with a pen, circles or arrows. Esc clears it.`}
              checked={prefs.drawing}
              onChange={(v) => save("drawing", v)}
            />
            <ToggleRow
              label="Switch the layout"
              note={`Press ${prefs.layoutShortcut} to go from screen, to camera, to side by side. Needs the camera on.`}
              checked={prefs.layouts}
              onChange={(v) => save("layouts", v)}
            />
            <ToggleRow
              label="Chapters"
              note={`Press ${prefs.chapterShortcut} to start a chapter. A list for YouTube is saved next to the video.`}
              checked={prefs.chapters}
              onChange={(v) => save("chapters", v)}
            />
            <ToggleRow
              label="Redo the last sentence"
              note={`Slipped up? Press ${prefs.redoShortcut} and say it again. The sentence before is cut out.`}
              checked={prefs.redo}
              onChange={(v) => save("redo", v)}
            />
            <ToggleRow
              label="Notes window"
              note={`Your notes in a window you see but the recording doesn't. Open it with ${prefs.notesShortcut}.`}
              checked={prefs.notes}
              onChange={(v) => save("notes", v)}
            />
            <Show when={prefs.notes}>
              <button type="button" class="btn" onClick={() => api.openNotes().catch((e) => setError(e.message))}>
                <IconNotes />
                Open notes
              </button>
            </Show>
          </Section>

          <Section title="Editing">
            <span class="label">After recording</span>
            <ToggleRow
              label="Zoom on clicks and typing"
              note="The video zooms in where you click and type, then back out."
              checked={prefs.autoZoom}
              onChange={(v) => save("autoZoom", v)}
            />
            <Show when={prefs.autoZoom}>
              <Choice
                label="Zoom level"
                value={prefs.zoomLevel}
                options={ZOOM_LEVELS.map((z) => ({ value: z, label: `${z}×` }))}
                onChange={(v) => save("zoomLevel", v)}
              />
            </Show>
            <ToggleRow
              label="Remove silences"
              note="Pauses where you say nothing and do nothing are cut out."
              checked={prefs.removeSilences}
              onChange={(v) => save("removeSilences", v)}
            />
            <ToggleRow
              label="Subtitles"
              note={modelNote()}
              checked={prefs.subtitles}
              disabled={!model().supported}
              onChange={setSubtitles}
            />
            <Show when={prefs.subtitles && model().supported}>
              <div class="field">
                <label class="select">
                  <select
                    aria-label="Language you speak"
                    value={prefs.subtitleLanguage}
                    onChange={(e) => save("subtitleLanguage", e.currentTarget.value as SubtitleLanguage)}
                  >
                    <For each={[...SUBTITLE_LANGUAGES]}>{([code, name]) => <option value={code}>{name}</option>}</For>
                  </select>
                </label>
                <Show when={model().downloading || (!model().ready && model().error)}>
                  <div class="row-actions">
                    <Show
                      when={model().downloading}
                      fallback={
                        <button type="button" class="btn" onClick={() => void downloadModel()}>
                          <IconDownload />
                          Try again
                        </button>
                      }
                    >
                      <button type="button" class="btn" onClick={() => api.cancelModelDownload().catch(() => {})}>
                        Stop download
                      </button>
                    </Show>
                  </div>
                </Show>
              </div>
            </Show>
            <ToggleRow
              label="Intro and outro"
              note="A few seconds with your logo and name at the start and the end."
              checked={prefs.intro}
              onChange={(v) => save("intro", v)}
            />
            <Show when={prefs.intro}>
              <div class="field">
                <input
                  class="text-input"
                  type="text"
                  maxLength={60}
                  placeholder="Your name or channel"
                  aria-label="Name shown in the intro"
                  value={prefs.introName}
                  onChange={(e) => save("introName", e.currentTarget.value.slice(0, 60))}
                />
                <div class="row-actions">
                  <button type="button" class="btn" title={prefs.introLogo || undefined} onClick={() => void pickLogo()}>
                    {prefs.introLogo ? fileName(prefs.introLogo) : "Pick a logo"}
                  </button>
                  <Show when={prefs.introLogo}>
                    <button type="button" class="link" onClick={() => save("introLogo", "")}>
                      Remove
                    </button>
                  </Show>
                </div>
                <Show when={!prefs.introName.trim() && !prefs.introLogo}>
                  <small class="note">Add a name or a logo, or there is nothing to show.</small>
                </Show>
              </div>
            </Show>
            <ToggleRow
              label="Shorts copy"
              note="Also saves a vertical 9:16 video for Shorts, Reels and TikTok that follows your mouse."
              checked={prefs.shortExport}
              onChange={(v) => save("shortExport", v)}
            />
            <small class="note">Rekko edits the video after you stop. You can keep working, and the original stays if anything fails.</small>
          </Section>

          <Section title="Save to">
            <For each={[
              { kind: "video" as const, label: "Videos", title: "Save videos to" },
              { kind: "audio" as const, label: "Audio", title: "Save audio recordings to" },
              { kind: "screenshot" as const, label: "Screenshots", title: "Save screenshots to" },
            ]}>
              {(f) => (
                <div class="field">
                  <span class="label">{f.label}</span>
                  <button type="button" class="path" title={folderFor(prefs, f.kind)} onClick={() => void chooseFolder(f.kind, f.title)}>
                    <IconFolder />
                    <span>{folderFor(prefs, f.kind) || "Choose a folder"}</span>
                  </button>
                </div>
              )}
            </For>
            <ToggleRow
              label="Delete without asking"
              note={prefs.deleteWithoutAsking ? "Deleted files go straight to the Recycle Bin, with no question first." : "Asks before moving files to the Recycle Bin."}
              checked={prefs.deleteWithoutAsking}
              onChange={(v) => save("deleteWithoutAsking", v)}
            />
          </Section>

          <Section title="About">
            <div class="about">
              <div class="about-text">
                <span class="about-name">
                  Rekko <span class="about-ver">{info()?.version ? `v${info()!.version}` : ""}</span>
                </span>
                <button type="button" class="link" title={LICENSE_URL} onClick={() => api.openUrl(LICENSE_URL).catch((e) => setError(e.message))}>
                  Licensed under AGPL-3.0
                </button>
              </div>
              <button type="button" class="icon-btn" title="Show log file" aria-label="Show log file" onClick={() => api.openLogFolder().catch(() => {})}>
                <IconLog />
              </button>
              <button type="button" class="icon-btn" title="Rekko on GitHub" aria-label="Open Rekko on GitHub" onClick={() => api.openUrl(REPO_URL).catch((e) => setError(e.message))}>
                <IconGitHub />
              </button>
            </div>
            <div class="field">
              <span class="label">Theme</span>
              <Choice
                label="Theme"
                value={prefs.theme}
                options={[
                  { value: "dark", label: "Dark" },
                  { value: "light", label: "Light" },
                  { value: "system", label: "Same as Windows" },
                ]}
                onChange={(v) => save("theme", v)}
              />
            </div>
            <div class="field">
              <span class="label">Updates</span>
              <div class="update-row">
                <small class="note" role="status">{updateStatus()}</small>
                <Show
                  when={newVersion()}
                  fallback={
                    <button type="button" class="btn" disabled={checkingUpdate()} onClick={() => void checkUpdate(true)}>
                      <IconDownload />
                      Check for updates
                    </button>
                  }
                >
                  <button type="button" class="btn primary" disabled={updating() !== null || phase() !== "idle"} onClick={() => void installUpdate()}>
                    <IconDownload />
                    Install {newTag()}
                  </button>
                </Show>
              </div>
            </div>
            <ToggleRow
              label="Install updates automatically"
              note={prefs.autoUpdate ? "New versions download and install on their own when you aren't recording. Rekko restarts by itself." : "Rekko tells you when a new version is out, and you choose when to install it."}
              checked={prefs.autoUpdate}
              onChange={(v) => save("autoUpdate", v)}
            />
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

      <Show when={confirmReq()}>{(req) => <ConfirmDialog req={req()} />}</Show>
    </div>
  );
}
