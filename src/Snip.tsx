// Picking an area on Linux and macOS: one window per screen shows that
// screen's frozen picture, dimmed, and the area is dragged out on it (Windows
// draws the same thing with a window of its own, see snip_overlay.rs).
// Esc cancels; Enter or a double-click takes the whole screen.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { createSignal, onCleanup, onMount, Show } from "solid-js";
import { normalizedRect, type Drag } from "./snipRect.ts";

type SnipInfo = { screen: number; file: string; width: number; height: number };

export default function Snip() {
  const info = (window as { __REKKO_SNIP?: SnipInfo }).__REKKO_SNIP;
  const [drag, setDrag] = createSignal<Drag | null>(null);
  let sent = false;

  // From window points to the screen picture's pixels.
  const scale = () => (info ? info.width / Math.max(1, window.innerWidth) : 1);
  const scaleY = () => (info ? info.height / Math.max(1, window.innerHeight) : 1);

  const send = (rect: { x: number; y: number; width: number; height: number } | null) => {
    if (sent || !info) return;
    sent = true;
    void invoke("snip_done", { screen: info.screen, rect });
  };
  const whole = () => info && send({ x: 0, y: 0, width: info.width, height: info.height });

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") send(null);
      if (e.key === "Enter") whole();
    };
    window.addEventListener("keydown", onKey);
    onCleanup(() => window.removeEventListener("keydown", onKey));
    window.focus();
  });

  const down = (e: PointerEvent) => {
    if (e.button !== 0) return send(null);
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    setDrag({ x0: e.clientX, y0: e.clientY, x1: e.clientX, y1: e.clientY });
  };
  const move = (e: PointerEvent) => {
    const d = drag();
    if (d) setDrag({ ...d, x1: e.clientX, y1: e.clientY });
  };
  const up = () => {
    const d = drag();
    setDrag(null);
    if (!d) return;
    const r = normalizedRect(d);
    if (r.width < 4 || r.height < 4) return;
    send({ x: r.x * scale(), y: r.y * scaleY(), width: r.width * scale(), height: r.height * scaleY() });
  };

  const rect = () => {
    const d = drag();
    return d ? normalizedRect(d) : null;
  };
  const label = () => {
    const r = rect();
    return r ? `${Math.round(r.width * scale())} × ${Math.round(r.height * scaleY())}` : "";
  };

  return (
    <div class="snip" onPointerDown={down} onPointerMove={move} onPointerUp={up} onDblClick={whole}>
      <Show when={info}>
        <img class="snip-picture" src={convertFileSrc(info!.file)} alt="" draggable={false} />
      </Show>
      <Show when={rect()} fallback={<div class="snip-dim" />}>
        {(r) => (
          <>
            <div
              class="snip-hole"
              style={{ left: `${r().x}px`, top: `${r().y}px`, width: `${r().width}px`, height: `${r().height}px` }}
            />
            <div class="snip-size" style={{ left: `${r().x}px`, top: `${Math.max(0, r().y - 28)}px` }}>
              {label()}
            </div>
          </>
        )}
      </Show>
      <Show when={!rect()}>
        <div class="snip-hint">Drag to select an area · Enter for the whole screen · Esc to cancel</div>
      </Show>
    </div>
  );
}
