// The on-screen camera bubble on Linux and macOS (camera_bubble.rs places
// this window where the recorder draws the bubble into the video; Windows
// draws it with a window of its own). It shows the newest picture, loaded
// about 30 times a second from Rekko's own address, and can be dragged
// inside what is being recorded.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { onCleanup, onMount } from "solid-js";

/** Where the newest bubble picture is (a PNG). */
const FRAME = convertFileSrc("frame", "rekko-bubble");

export default function Bubble() {
  let canvas!: HTMLCanvasElement;
  onMount(() => {
    const ctx = canvas.getContext("2d");
    let n = 0;
    let stopped = false;
    const tick = () => {
      if (stopped || !ctx) return;
      const img = new Image();
      const next = () => setTimeout(tick, 30);
      img.onload = () => {
        if (canvas.width !== img.naturalWidth) {
          canvas.width = img.naturalWidth;
          canvas.height = img.naturalHeight;
        }
        ctx.clearRect(0, 0, canvas.width, canvas.height);
        ctx.drawImage(img, 0, 0);
        next();
      };
      // No picture yet: try again a little later.
      img.onerror = () => setTimeout(tick, 200);
      img.src = `${FRAME}?n=${n++}`;
    };
    tick();
    onCleanup(() => (stopped = true));
  });

  // Dragging: the desktop position of the pointer goes to Rekko, which moves
  // the window and the bubble in the video together.
  const drag = (phase: "start" | "move" | "end", e: PointerEvent) =>
    invoke("camera_bubble_drag", { phase, x: e.screenX, y: e.screenY }).catch(() => {});
  let down = false;
  const onDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    down = true;
    canvas.setPointerCapture(e.pointerId);
    drag("start", e);
  };
  const onMove = (e: PointerEvent) => down && drag("move", e);
  const onUp = (e: PointerEvent) => {
    if (!down) return;
    down = false;
    drag("end", e);
  };

  return (
    <canvas
      ref={canvas}
      class="camera-bubble"
      onPointerDown={onDown}
      onPointerMove={onMove}
      onPointerUp={onUp}
      onPointerCancel={onUp}
    />
  );
}
