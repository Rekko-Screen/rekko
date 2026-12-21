// Live microphone / system sound levels, before and during recording.
// CONTRACT (owned by the audio work): keep these exports and props.

import { createEffect, createMemo, createSignal, on, onCleanup, onMount, type JSX } from "solid-js";
import { api, type Levels } from "./api";
import type { Platform } from "./platform";
import { HOT_LEVEL, POLL_MS, TRACE_LENGTH, maskLevels, pushLevel, traceBars } from "./levels";

/** Levels plus whether the microphone has finished starting. */
export type LiveLevels = {
  mic: number;
  system: number;
  micReady: boolean;
  /** What is wrong with the microphone, if anything: short text and a longer hint. */
  micIssue: { text: string; hint: string } | null;
};

const SILENT: LiveLevels = { mic: 0, system: 0, micReady: false, micIssue: null };

/** Where the microphone's settings are, by system (set once Rekko knows which). */
const HINTS: Record<Platform, { muted: string; nodata: string }> = {
  windows: {
    muted:
      "Rekko gets only silence from this microphone. Check the microphone mute key, the input volume in Windows Settings > System > Sound, and Settings > Privacy & security > Microphone > Let desktop apps access your microphone.",
    nodata:
      "Windows opened the microphone but no sound arrives. Rekko keeps trying. Unplug and plug it back in, or pick another default microphone in Windows Settings > System > Sound.",
  },
  macos: {
    muted:
      "Rekko gets only silence from this microphone. Check the input volume in System Settings > Sound > Input, and that Rekko is allowed in System Settings > Privacy & Security > Microphone.",
    nodata:
      "macOS opened the microphone but no sound arrives. Rekko keeps trying. Unplug and plug it back in, or pick another input in System Settings > Sound > Input.",
  },
  linux: {
    muted:
      "Rekko gets only silence from this microphone. Check the mute key and the input volume in your desktop's sound settings (or pavucontrol).",
    nodata:
      "The microphone opened but no sound arrives. Rekko keeps trying. Unplug and plug it back in, or pick another default input in your desktop's sound settings.",
  },
};
let platform: Platform = "windows";

/** Tells the microphone hints which system this is. */
export function setAudioPlatform(p: Platform) {
  platform = p;
}

/** The microphone's problem, as shown on its row. */
export function micIssue(l: Levels): LiveLevels["micIssue"] {
  switch (l.mic_state) {
    case "silent":
      return { text: "Only silence comes in. Muted?", hint: HINTS[platform].muted };
    case "nodata":
      return { text: "The microphone sends nothing", hint: HINTS[platform].nodata };
    case "error":
      return { text: l.mic_error ?? "Can't open the microphone", hint: l.mic_error ?? "Can't open the microphone." };
    default:
      return null;
  }
}

/**
 * Keeps the audio inputs open for the meters while `want().mic` or
 * `want().system` is on, and returns the latest levels (0..1).
 */
export function createLiveLevels(want: () => { mic: boolean; system: boolean }): () => LiveLevels {
  const [levels, setLevels] = createSignal<LiveLevels>(SILENT, {
    equals: (a, b) => a.mic === b.mic && a.system === b.system && a.micReady === b.micReady && a.micIssue?.text === b.micIssue?.text,
  });
  const mic = createMemo(() => want().mic);
  const system = createMemo(() => want().system);

  // Preview changes go to the backend one at a time, in order, so a quick
  // on/off can't leave the devices open.
  let queue: Promise<void> = Promise.resolve();
  const sendPreview = (m: boolean, s: boolean) => {
    queue = queue.then(() => api.setAudioPreview(m, s)).catch(() => undefined);
  };

  let timer: ReturnType<typeof setInterval> | undefined;
  let busy = false;
  let alive = true;
  const poll = async () => {
    if (busy) return;
    busy = true;
    try {
      const l: Levels = await api.audioLevels();
      if (alive && timer !== undefined) setLevels({
          ...maskLevels(l, { mic: mic(), system: system() }),
          micReady: mic() && l.mic_ready !== false,
          micIssue: mic() ? micIssue(l) : null,
        });
    } catch {
      // Not available (no backend, or not Windows): the meters stay flat,
      // and nothing waits for the microphone.
      if (alive && timer !== undefined) setLevels((x) => ({ ...x, micReady: true, micIssue: null }));
    } finally {
      busy = false;
    }
  };
  const stopPolling = () => {
    if (timer !== undefined) clearInterval(timer);
    timer = undefined;
  };

  createEffect(
    on([mic, system], ([m, s]) => {
      sendPreview(m, s);
      if (m || s) {
        if (timer === undefined) timer = setInterval(poll, POLL_MS);
        // A microphone just turned on is starting until the backend says it captures.
        setLevels((l) => ({ ...maskLevels(l, { mic: m, system: s }), micReady: m && l.micReady, micIssue: m ? l.micIssue : null }));
      } else {
        stopPolling();
        setLevels(SILENT);
      }
    }),
  );

  onCleanup(() => {
    alive = false;
    stopPolling();
    sendPreview(false, false);
  });

  return levels;
}

function cssVar(el: Element, name: string, fallback: string) {
  return getComputedStyle(el).getPropertyValue(name).trim() || fallback;
}

/** A small scrolling level trace (recent history), drawn in the row. */
export function LevelTrace(props: { level: number; on: boolean; label: string }): JSX.Element {
  let box!: HTMLDivElement;
  let canvas!: HTMLCanvasElement;
  let history: number[] = [];

  const draw = () => {
    const ctx = canvas?.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(box.clientWidth * dpr));
    const h = Math.max(1, Math.round(box.clientHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    ctx.clearRect(0, 0, w, h);
    const mid = h / 2;
    const line = Math.max(1, Math.round(dpr));

    // Nothing at all when off; a faint centre line while it waits for sound.
    if (!props.on) return;
    ctx.globalAlpha = 0.45;
    ctx.fillStyle = cssVar(box, "--line", "#2e2e33");
    ctx.fillRect(0, Math.round(mid - line / 2), w, line);

    const green = cssVar(box, "--green", "#5ad17a");
    const amber = cssVar(box, "--amber", "#f2b14b");
    const bars = traceBars(history, TRACE_LENGTH);
    const slot = w / TRACE_LENGTH;
    const gap = slot > 3 * dpr ? Math.round(dpr) : 0;
    const start = TRACE_LENGTH - history.length;
    bars.forEach((height, i) => {
      if (height <= 0) return;
      const x = Math.round(i * slot);
      const bw = Math.max(1, Math.round((i + 1) * slot) - x - gap);
      const bh = Math.max(line, Math.round(height * (h - 2)));
      // Older bars fade out to the left.
      ctx.globalAlpha = 0.35 + (0.65 * (i + 1)) / TRACE_LENGTH;
      ctx.fillStyle = history[i - start] >= HOT_LEVEL ? amber : green;
      ctx.fillRect(x, Math.round(mid - bh / 2), bw, bh);
    });
    ctx.globalAlpha = 1;
  };

  onMount(() => {
    const tick = setInterval(() => {
      if (!props.on) return;
      history = pushLevel(history, props.level);
      draw();
    }, POLL_MS);
    const resize = new ResizeObserver(() => draw());
    resize.observe(box);
    draw();
    onCleanup(() => {
      clearInterval(tick);
      resize.disconnect();
    });
  });

  // Turned off: forget the history and rest on the flat line.
  createEffect(
    on(
      () => props.on,
      (isOn) => {
        if (!isOn) history = [];
        if (canvas) draw();
      },
      { defer: true },
    ),
  );

  return (
    <div
      ref={box}
      class="trace"
      role="img"
      aria-label={props.label}
      title={props.label}
      data-on={props.on ? "true" : "false"}
      style={{
        position: "relative",
        flex: "var(--trace-flex, 1 1 auto)",
        "min-width": "0",
        height: "var(--trace-height, 18px)",
      }}
    >
      <canvas
        ref={canvas}
        aria-hidden="true"
        style={{ position: "absolute", inset: "0", width: "100%", height: "100%", display: "block" }}
      />
    </div>
  );
}
