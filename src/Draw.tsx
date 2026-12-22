// Drawing on the screen while recording, on Linux and macOS (draw.rs puts
// this see-through window over the recorded screen; Windows has a window of
// its own). Dragging draws; the strokes go to Rekko, which draws the same
// strokes into the video. Keys: 1 or P pen, 2 or C circle, 3 or A arrow,
// Ctrl+Z or Backspace undo, Delete wipes, Esc leaves.

import { invoke } from "@tauri-apps/api/core";
import { createSignal, onCleanup, onMount } from "solid-js";

type Tool = "pen" | "ellipse" | "arrow";
type Stroke = { tool: Tool; points: [number, number][]; width: number };

/** The ink colour (ink.rs COLOR). */
const RED = "rgb(255, 59, 48)";
const NAMES: Record<Tool, string> = { pen: "Pen", ellipse: "Circle", arrow: "Arrow" };

/** Draws one stroke the way ink.rs draws it into the video. */
function paint(ctx: CanvasRenderingContext2D, s: Stroke) {
  const a = s.points[0];
  const b = s.points[s.points.length - 1];
  if (!a || !b) return;
  ctx.lineWidth = s.width;
  ctx.beginPath();
  if (s.tool === "pen") {
    ctx.moveTo(a[0], a[1]);
    if (s.points.length === 1) ctx.lineTo(a[0] + 0.01, a[1]);
    for (const p of s.points.slice(1)) ctx.lineTo(p[0], p[1]);
  } else if (s.tool === "ellipse") {
    const rx = Math.abs(b[0] - a[0]) / 2;
    const ry = Math.abs(b[1] - a[1]) / 2;
    ctx.ellipse((a[0] + b[0]) / 2, (a[1] + b[1]) / 2, Math.max(rx, 0.01), Math.max(ry, 0.01), 0, 0, Math.PI * 2);
  } else {
    const dx = b[0] - a[0];
    const dy = b[1] - a[1];
    const len = Math.hypot(dx, dy);
    ctx.moveTo(a[0], a[1]);
    ctx.lineTo(b[0], b[1]);
    if (len >= 1) {
      const head = Math.min(s.width * 4.5, len * 0.5);
      const [ux, uy] = [dx / len, dy / len];
      for (const side of [1, -1]) {
        // 28 degrees either side of the shaft.
        const [c, n] = [0.883, 0.469 * side];
        const [wx, wy] = [ux * c - uy * n, uy * c + ux * n];
        ctx.moveTo(b[0], b[1]);
        ctx.lineTo(b[0] - wx * head, b[1] - wy * head);
      }
    }
  }
  ctx.stroke();
}

export default function Draw() {
  let canvas!: HTMLCanvasElement;
  const [tool, setTool] = createSignal<Tool>("pen");
  // The keys show for a few seconds, then go (on X11 the window is in the
  // recording), and come back for a moment when the tool changes.
  const [hint, setHint] = createSignal(true);
  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  const showHint = (ms: number) => {
    setHint(true);
    clearTimeout(hintTimer);
    hintTimer = setTimeout(() => setHint(false), ms);
  };
  let strokes: Stroke[] = [];
  let width = 6;
  let down = false;

  // The drawing goes to Rekko as it stands, one message at a time, so the
  // video always ends up with exactly what is on the screen.
  let sending = false;
  let dirty = false;
  const sync = () => {
    if (sending) {
      dirty = true;
      return;
    }
    sending = true;
    dirty = false;
    const now = strokes.map((s) => ({ tool: s.tool, points: s.points }));
    invoke("draw_set", { strokes: now })
      .catch(() => {})
      .finally(() => {
        sending = false;
        if (dirty) sync();
      });
  };

  const redraw = () => {
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const dpr = window.devicePixelRatio || 1;
    if (canvas.width !== Math.round(innerWidth * dpr)) {
      canvas.width = Math.round(innerWidth * dpr);
      canvas.height = Math.round(innerHeight * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, innerWidth, innerHeight);
    ctx.strokeStyle = RED;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    for (const s of strokes) paint(ctx, s);
  };

  const key = (k: string) =>
    invoke<Tool>("draw_key", { key: k })
      .then((t) => setTool(t))
      .catch(() => {});

  const onKey = (e: KeyboardEvent) => {
    const k = e.key.toLowerCase();
    let pick: Tool | null = null;
    if (k === "1" || k === "p") pick = "pen";
    else if (k === "2" || k === "c") pick = "ellipse";
    else if (k === "3" || k === "a") pick = "arrow";
    if (pick) {
      setTool(pick);
      showHint(1500);
      key(pick === "ellipse" ? "circle" : pick);
    } else if ((k === "z" && (e.ctrlKey || e.metaKey)) || k === "backspace") {
      strokes.pop();
      redraw();
      sync();
    } else if (k === "delete") {
      strokes = [];
      redraw();
      sync();
    } else if (k === "escape") {
      key("close");
    } else return;
    e.preventDefault();
  };

  const onDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    down = true;
    canvas.setPointerCapture(e.pointerId);
    strokes.push({ tool: tool(), points: [[e.clientX, e.clientY]], width });
    redraw();
    sync();
  };
  const onMove = (e: PointerEvent) => {
    if (!down) return;
    const s = strokes[strokes.length - 1];
    if (s.tool === "pen") s.points.push([e.clientX, e.clientY]);
    else s.points = [s.points[0], [e.clientX, e.clientY]];
    redraw();
    sync();
  };
  const onUp = () => {
    down = false;
    sync();
  };

  onMount(() => {
    invoke<number>("draw_line_width")
      .then((w) => (width = w))
      .catch(() => {});
    window.addEventListener("keydown", onKey);
    showHint(4000);
    window.addEventListener("resize", redraw);
    redraw();
    onCleanup(() => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", redraw);
      clearTimeout(hintTimer);
    });
  });

  return (
    <>
      <canvas
        ref={canvas}
        class="draw-canvas"
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={onUp}
      />
      <div class="draw-hint" classList={{ hidden: !hint() }}>
        <b>{NAMES[tool()]}</b> · 1 Pen · 2 Circle · 3 Arrow · Ctrl+Z Undo · Delete Clear · Esc Done
      </div>
    </>
  );
}
