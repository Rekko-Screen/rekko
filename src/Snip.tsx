// Area screenshot overlay. Rust opens it as a borderless window (label
// "snip") over one screen, with that screen frozen; the user drags out the
// area to keep. See take_screenshot_area in src-tauri/src/screenshot.rs.

import { createEffect, createMemo, createSignal, onCleanup, onMount, Show } from "solid-js";
import { invoke } from "@tauri-apps/api/core";
import { isUsable, labelPosition, rectFromPoints, sizeLabel, toPhysical, type Point, type Rect, type Size } from "./snipGeometry.ts";
import "./snipOverlay.css";

export default function Snip() {
  const [url, setUrl] = createSignal<string>();
  const [image, setImage] = createSignal<Size>({ width: 0, height: 0 });
  const [view, setView] = createSignal<Size>({ width: window.innerWidth, height: window.innerHeight });
  const [sel, setSel] = createSignal<Rect | null>(null);
  const [dragging, setDragging] = createSignal(false);
  const [labelSize, setLabelSize] = createSignal<Size>({ width: 90, height: 22 });
  let start: Point = { x: 0, y: 0 };
  let finished = false;
  let label: HTMLDivElement | undefined;

  /** The selection in physical pixels of the frozen screen. */
  const physical = createMemo(() => {
    const s = sel();
    return s && image().width > 0 ? toPhysical(s, view(), image()) : null;
  });

  const finish = (rect: Rect | null) => {
    if (finished) return;
    finished = true;
    invoke("snip_done", { rect }).catch(() => {});
  };
  const cancel = () => finish(null);
  const confirm = () => {
    const p = physical();
    if (isUsable(p)) finish(p);
  };

  onMount(async () => {
    try {
      const bytes = await invoke<ArrayBuffer>("snip_image");
      setUrl(URL.createObjectURL(new Blob([bytes], { type: "image/bmp" })));
    } catch {
      cancel();
    }
  });
  onCleanup(() => {
    const u = url();
    if (u) URL.revokeObjectURL(u);
  });

  const onLoad = async (e: Event) => {
    const img = e.currentTarget as HTMLImageElement;
    setImage({ width: img.naturalWidth, height: img.naturalHeight });
    try {
      await invoke("snip_ready");
      window.focus();
    } catch {
      cancel();
    }
  };

  const onResize = () => setView({ width: window.innerWidth, height: window.innerHeight });
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      cancel();
    } else if (e.key === "Enter") {
      e.preventDefault();
      confirm();
    }
  };
  window.addEventListener("resize", onResize);
  window.addEventListener("keydown", onKey);
  onCleanup(() => {
    window.removeEventListener("resize", onResize);
    window.removeEventListener("keydown", onKey);
  });

  const onPointerDown = (e: PointerEvent) => {
    if (e.button === 2) return cancel();
    if (e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    start = { x: e.clientX, y: e.clientY };
    setSel(rectFromPoints(start, start, view()));
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent) => {
    if (dragging()) setSel(rectFromPoints(start, { x: e.clientX, y: e.clientY }, view()));
  };
  const onPointerUp = (e: PointerEvent) => {
    if (e.button !== 0 || !dragging()) return;
    setDragging(false);
    if (isUsable(physical())) confirm();
    else setSel(null); // a click, not a drag
  };

  // Measure the size label after its text changes, to place it.
  createEffect(() => {
    physical();
    if (label && label.offsetWidth > 0) setLabelSize({ width: label.offsetWidth, height: label.offsetHeight });
  });
  const labelAt = createMemo(() => {
    const s = sel();
    return s ? labelPosition(s, labelSize(), view()) : { x: 0, y: 0 };
  });

  return (
    <div
      class="snip"
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onContextMenu={(e) => e.preventDefault()}
    >
      <Show when={url()}>
        <img class="snip-frozen" src={url()} alt="" draggable={false} onLoad={onLoad} onError={cancel} />
      </Show>
      <Show when={sel()} fallback={<div class="snip-dim" />}>
        {(s) => (
          <>
            <div class="snip-sel" style={{ left: `${s().x}px`, top: `${s().y}px`, width: `${s().width}px`, height: `${s().height}px` }} />
            <Show when={physical()}>
              {(p) => (
                <div ref={label} class="snip-size" style={{ left: `${labelAt().x}px`, top: `${labelAt().y}px` }}>
                  {sizeLabel(p())}
                </div>
              )}
            </Show>
          </>
        )}
      </Show>
      <Show when={!dragging()}>
        <div class="snip-hint">Drag to select an area · Esc to cancel</div>
      </Show>
    </div>
  );
}
