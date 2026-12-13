import { For, Show, createMemo, createSignal, onCleanup, onMount, type JSX } from "solid-js";
import { createStore } from "solid-js/store";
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
  type AudioDevices,
  type EncoderPref,
  type Finished,
  type Quality,
  type Recording,
  type SourceSel,
  type Sources,
  type Status,
} from "./api";

type Phase = "idle" | "starting" | "recording" | "stopping" | "restarting";

/** Restarting a take longer than this asks first. */
const RESTART_CONFIRM_MS = 60_000;

type Prefs = {
  fps: number;
  quality: Quality;
  mic: boolean;
  system: boolean;
  cursor: boolean;
  hideSelf: boolean;
  outputDir: string;
  encoder: EncoderPref;
  /** The GPU encoder failed on this PC; Auto uses the CPU until retried. */
  gpuBad: boolean;
};

const PREFS_KEY = "rekko.prefs.v1";
const defaults: Prefs = {
  fps: 30,
  quality: "high",
  mic: false,
  system: true,
  cursor: true,
  hideSelf: true,
  outputDir: "",
  encoder: "auto",
  gpuBad: false,
};

function loadPrefs(): Prefs {
  try {
    return { ...defaults, ...JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") };
  } catch {
    return defaults;
  }
}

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

function Meter(props: { level: number }) {
  const bars = 16;
  const lit = () => Math.round(Math.min(1, Math.sqrt(props.level)) * bars);
  return (
    <div class="meter" aria-hidden="true">
      <For each={Array.from({ length: bars })}>{(_, i) => <i classList={{ on: i() < lit(), hot: i() >= bars - 3 }} />}</For>
    </div>
  );
}

function Choice<T extends string | number>(props: {
  value: T;
  options: { value: T; label: string }[];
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

type ConfirmReq = {
  title: string;
  body?: string;
  ok: string;
  danger?: boolean;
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
          <button type="button" class="btn" onClick={() => done(false)}>
            Cancel
          </button>
          <button type="button" class="btn" classList={{ danger: props.req.danger, primary: !props.req.danger }} ref={okBtn} onClick={() => done(true)}>
            {props.req.ok}
          </button>
        </div>
      </div>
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
  const [devices, setDevices] = createSignal<AudioDevices>({ mic: null, system: null });
  const [phase, setPhase] = createSignal<Phase>("idle");
  const [status, setStatus] = createSignal<Status | null>(null);
  const [lastTake, setLastTake] = createSignal<Finished | null>(null);
  const [error, setError] = createSignal<string | null>(null);
  const [notice, setNotice] = createSignal<string | null>(null);
  const [paused, setPaused] = createSignal(false);
  const [confirmReq, setConfirmReq] = createSignal<ConfirmReq | null>(null);
  const [library, setLibrary] = createSignal<Recording[] | null>(null);

  const busy = () => phase() !== "idle";
  const recording = () => phase() === "recording" || phase() === "stopping" || phase() === "restarting";

  /** Shows the in-app confirm dialog; resolves true if the user agrees. */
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
    const s = selected();
    return s ? `${s.kind}:${s.id}` : "";
  };
  const sourceDetail = createMemo(() => {
    const s = selected();
    if (!s) return "";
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
      const stillThere =
        cur && (cur.kind === "monitor" ? s.monitors.some((m) => m.id === cur.id) : s.windows.some((w) => w.id === cur.id));
      if (!stillThere) {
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

  function pickSource(v: string) {
    const i = v.indexOf(":");
    const kind = v.slice(0, i) as "monitor" | "window";
    setSelected({ kind, id: v.slice(i + 1) });
  }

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

  async function startRecording() {
    const source = selected();
    if (!source) {
      setError("Choose a screen or window to record.");
      return;
    }
    setError(null);
    setNotice(null);
    setStatus(null);
    setPaused(false);
    setLastTake(null);
    setPhase("starting");
    try {
      const res = await api.start({
        source,
        fps: prefs.fps,
        quality: prefs.quality,
        audio: { mic: prefs.mic, system: prefs.system },
        cursor: prefs.cursor,
        output_dir: prefs.outputDir,
        encoder: prefs.encoder,
        gpu_known_bad: prefs.gpuBad,
      });
      setDevices((d) => ({ mic: res.devices.mic ?? d.mic, system: res.devices.system ?? d.system }));
      startPolling();
    } catch (e) {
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
      setLastTake(done);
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

  /** Throws the current take away and starts a fresh one with the same settings. */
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
    await startRecording();
  }

  async function deleteFiles(paths: string[], label: string): Promise<boolean> {
    const ok = await ask({
      title: "Delete recording?",
      body: `"${label}" will be moved to the Recycle Bin.`,
      ok: "Delete",
      danger: true,
    });
    if (!ok) return false;
    try {
      await api.deleteRecordings(paths);
    } catch (e) {
      setError((e as Error).message);
      return false;
    }
    const take = lastTake();
    if (take && take.parts.some((p) => paths.includes(p))) setLastTake(null);
    return true;
  }

  async function deleteTake() {
    const take = lastTake();
    if (!take) return;
    const parts = take.parts.length ? take.parts : [take.path];
    await deleteFiles(parts, fileName(take.path));
  }

  async function refreshLibrary() {
    if (!prefs.outputDir) return setLibrary([]);
    setLibrary(await api.listRecordings(prefs.outputDir).catch(() => []));
  }

  function openLibrary() {
    setLibrary(null);
    setView("library");
    void refreshLibrary();
  }

  async function deleteItem(r: Recording) {
    if (await deleteFiles([r.path], r.name)) setLibrary((l) => (l ?? []).filter((x) => x.path !== r.path));
  }

  function toggle() {
    if (confirmReq()) return;
    if (phase() === "idle") void startRecording();
    else if (phase() === "recording" || phase() === "starting") void stopRecording();
  }

  async function chooseFolder() {
    const dir = await openDialog({ directory: true, defaultPath: prefs.outputDir || undefined, title: "Save recordings to" });
    if (typeof dir === "string") save("outputDir", dir);
  }

  onMount(async () => {
    const unlisten = await listen("hotkey-toggle", toggle);
    onCleanup(unlisten);
    const onFocus = () => {
      if (!busy()) {
        void refreshSources();
        void refreshDevices();
      }
    };
    window.addEventListener("focus", onFocus);
    onCleanup(() => window.removeEventListener("focus", onFocus));

    void api.setExcludeFromCapture(prefs.hideSelf).catch(() => false);
    if (!prefs.outputDir) save("outputDir", await api.defaultOutputDir().catch(() => ""));
    await Promise.all([refreshSources(), refreshDevices()]);
    setInfo(await api.appInfo().catch(() => null));
    // The GPU self-test runs in the background at launch; pick up its result.
    for (let i = 0; i < 60 && info()?.gpu_encoder?.state === "pending"; i++) {
      await new Promise((r) => setTimeout(r, 500));
      setInfo(await api.appInfo().catch(() => info()));
    }
  });
  onCleanup(stopPolling);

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
      case "starting":
        return "Starting…";
      case "stopping":
        return "Saving…";
      case "restarting":
        return "Starting over…";
      case "recording":
        if (paused()) return "Paused";
        return status()?.size_bytes ? formatBytes(status()!.size_bytes) : "Recording";
      default:
        return info()?.hotkey_registered !== false ? `or press ${info()?.hotkey ?? "Ctrl+Shift+F9"}` : "Click to record";
    }
  };

  return (
    <div class="app" classList={{ rec: recording(), starting: phase() === "starting" || phase() === "restarting", paused: paused() && phase() === "recording" }}>
      <Show when={view() === "main"}>
        <main class="main">
          <Show when={unsupported()}>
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

          {/* What to record */}
          <label class="row source" classList={{ off: busy() }}>
            <span class="ic">{selected()?.kind === "window" ? <IconWindow /> : <IconScreen />}</span>
            <span class="text">
              <select
                aria-label="What to record"
                value={selectValue()}
                disabled={busy()}
                onMouseDown={() => void refreshSources()}
                onChange={(e) => pickSource(e.currentTarget.value)}
              >
                <optgroup label="Screens">
                  <For each={sources().monitors}>{(m) => <option value={`monitor:${m.id}`}>{m.name}</option>}</For>
                </optgroup>
                <Show when={sources().windows.length}>
                  <optgroup label="Windows">
                    <For each={sources().windows}>{(w) => <option value={`window:${w.id}`}>{w.title}</option>}</For>
                  </optgroup>
                </Show>
              </select>
              <small>{sourceDetail()}</small>
            </span>
            <svg class="chev" viewBox="0 0 20 20" width="14" height="14" aria-hidden="true">
              <path d="M6 8l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" />
            </svg>
          </label>

          <div class="group">
            <div class="row" classList={{ off: busy() && !prefs.mic, dim: !prefs.mic }}>
              <span class="ic">
                <IconMic />
              </span>
              <span class="text">
                Microphone
                <Show when={recording() && prefs.mic} fallback={<small>{prefs.mic ? devices().mic ?? "No microphone found" : "Off"}</small>}>
                  <Meter level={status()?.mic_level ?? 0} />
                </Show>
              </span>
              <Switch label="Microphone" checked={prefs.mic} disabled={busy()} onChange={(v) => save("mic", v)} />
            </div>
            <div class="row" classList={{ off: busy() && !prefs.system, dim: !prefs.system }}>
              <span class="ic">
                <IconSpeaker />
              </span>
              <span class="text">
                System sound
                <Show when={recording() && prefs.system} fallback={<small>{prefs.system ? devices().system ?? "No speakers found" : "Off"}</small>}>
                  <Meter level={status()?.system_level ?? 0} />
                </Show>
              </span>
              <Switch label="System sound" checked={prefs.system} disabled={busy()} onChange={(v) => save("system", v)} />
            </div>
            <div class="row" classList={{ dim: !prefs.cursor }}>
              <span class="ic">
                <IconCursor />
              </span>
              <span class="text">
                Mouse pointer
                <small>{prefs.cursor ? "Shown in video" : "Hidden"}</small>
              </span>
              <Switch
                label="Mouse pointer"
                checked={prefs.cursor}
                disabled={busy() || info()?.capabilities?.cursor_toggle === false}
                onChange={(v) => save("cursor", v)}
              />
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
                aria-label={recording() ? "Stop recording" : "Start recording"}
                disabled={phase() === "stopping" || phase() === "restarting" || !!unsupported()}
                onClick={toggle}
              >
                <span class="core" />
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

          {/* Last recording */}
          <Show when={lastTake() && !busy()}>
            <div class="take">
              <div class="take-info">
                <span class="take-name" title={lastTake()!.path}>
                  {fileName(lastTake()!.path).replace(/\.mp4$/i, "")}
                </span>
                <small>
                  {formatTimecode(lastTake()!.duration_ms).main} · {formatBytes(lastTake()!.size_bytes)}
                  {lastTake()!.parts.length > 1 ? ` · ${lastTake()!.parts.length} parts` : ""}
                </small>
              </div>
              <button type="button" class="icon-btn" title="Play" onClick={() => api.openPath(lastTake()!.path).catch((e) => setError(e.message))}>
                <IconPlay />
              </button>
              <button type="button" class="icon-btn" title="Show in folder" onClick={() => api.revealPath(lastTake()!.path).catch((e) => setError(e.message))}>
                <IconFolder />
              </button>
              <button type="button" class="icon-btn danger" title="Delete" onClick={() => void deleteTake()}>
                <IconTrash />
              </button>
            </div>
          </Show>

          <footer class="foot">
            <button type="button" class="link folder" title={prefs.outputDir} onClick={() => prefs.outputDir && api.openPath(prefs.outputDir).catch(() => {})}>
              <IconFolder />
              <span>{fileName(prefs.outputDir) || "Videos"}</span>
            </button>
            <span class="foot-actions">
              <button type="button" class="icon-btn" title="Recordings" disabled={busy()} onClick={openLibrary}>
                <IconList />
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
            <button type="button" class="icon-btn" title="Back" onClick={() => setView("main")}>
              <IconBack />
            </button>
            <h1>Recordings</h1>
            <button type="button" class="icon-btn push" title="Open folder" onClick={() => prefs.outputDir && api.openPath(prefs.outputDir).catch(() => {})}>
              <IconFolder />
            </button>
          </header>
          <Show when={library()} fallback={<p class="empty">Loading…</p>}>
            <Show
              when={library()!.length}
              fallback={
                <div class="empty">
                  <p>No recordings yet</p>
                  <small>Videos you record appear here.</small>
                </div>
              }
            >
              <ul class="rec-list">
                <For each={library()!}>
                  {(r) => (
                    <li class="item">
                      <button type="button" class="item-main" title={r.path} onClick={() => api.openPath(r.path).catch((e) => setError(e.message))}>
                        <span class="take-name">{r.name.replace(/\.mp4$/i, "")}</span>
                        <small>
                          {r.duration_ms != null ? `${formatTimecode(r.duration_ms).main} · ` : ""}
                          {formatBytes(r.size_bytes)} · {formatDate(r.modified)}
                        </small>
                      </button>
                      <button type="button" class="icon-btn" title="Play" onClick={() => api.openPath(r.path).catch((e) => setError(e.message))}>
                        <IconPlay />
                      </button>
                      <button type="button" class="icon-btn" title="Show in folder" onClick={() => api.revealPath(r.path).catch((e) => setError(e.message))}>
                        <IconFolder />
                      </button>
                      <button type="button" class="icon-btn danger" title="Delete" onClick={() => void deleteItem(r)}>
                        <IconTrash />
                      </button>
                    </li>
                  )}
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
        </section>
      </Show>

      <Show when={view() === "settings"}>
        <section class="settings">
          <header class="settings-head">
            <button type="button" class="icon-btn" title="Back" onClick={() => setView("main")}>
              <IconBack />
            </button>
            <h1>Settings</h1>
          </header>

          <div class="field">
            <span class="label">Quality</span>
            <Choice
              label="Quality"
              value={prefs.quality}
              options={[
                { value: "low", label: "Small file" },
                { value: "medium", label: "Balanced" },
                { value: "high", label: "Sharp" },
              ]}
              onChange={(v) => save("quality", v)}
            />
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

          <div class="field">
            <span class="label">Save to</span>
            <button type="button" class="path" title={prefs.outputDir} onClick={chooseFolder}>
              <IconFolder />
              <span>{prefs.outputDir || "Choose a folder"}</span>
            </button>
          </div>

          <div class="row plain">
            <span class="text">
              Hide this window in recordings
              <small>Windows 10 2004 or newer</small>
            </span>
            <Switch
              label="Hide this window in recordings"
              checked={prefs.hideSelf}
              onChange={(v) => {
                save("hideSelf", v);
                void api.setExcludeFromCapture(v);
              }}
            />
          </div>

          <p class="about">
            Rekko {info()?.version ?? ""} · Start/stop anywhere with {info()?.hotkey ?? "Ctrl+Shift+F9"}
            <br />
            <button type="button" class="link" onClick={() => api.openLogFolder().catch(() => {})}>
              Show log file
            </button>
          </p>
        </section>
      </Show>

      <Show when={confirmReq()}>{(req) => <ConfirmDialog req={req()} />}</Show>
    </div>
  );
}
