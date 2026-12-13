// Talks to the backend's camera preview (src-tauri/src/camera_preview.rs).

import { Channel, invoke } from "@tauri-apps/api/core";
import { parseFrame, parseNote, type PreviewFrame } from "./cameraFrame.ts";

export type PreviewHandlers = {
  /** A new frame to draw. */
  frame: (f: PreviewFrame) => void;
  /** The camera is showing (its name). */
  live: (name: string) => void;
  /** The camera couldn't start, or stopped. */
  error: (message: string) => void;
};

// Starts and stops run one after another, so a stop for the old device can
// never land after the start for the new one.
let queue: Promise<unknown> = Promise.resolve();
function enqueue<T>(op: () => Promise<T>): Promise<T> {
  const p = queue.then(op, op);
  queue = p.catch(() => undefined);
  return p;
}

function message(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "The camera couldn't be started.";
}

/**
 * Shows `device` (null = the first camera) live until the returned function
 * is called. The backend shares the camera with the recorder, so a recording
 * started meanwhile doesn't open it twice.
 */
export function openCameraPreview(device: string | null, on: PreviewHandlers): () => void {
  let closed = false;
  let id: number | null = null;
  const channel = new Channel<unknown>((msg) => {
    if (closed) return;
    if (msg instanceof ArrayBuffer) {
      const f = parseFrame(msg);
      if (!f) return;
      try {
        on.frame(f);
      } finally {
        // Lets the backend send the next frame (it keeps at most two in flight).
        void invoke("camera_preview_ack", { frame: f.id }).catch(() => undefined);
      }
      return;
    }
    const note = parseNote(msg);
    if (note && "error" in note) on.error(note.error);
    else if (note) on.live(note.live);
  });
  enqueue(async () => {
    const r = await invoke<{ id: number; name: string }>("camera_preview_start", { device, channel });
    id = r.id;
    return r;
  }).then(
    (r) => {
      if (!closed) on.live(r.name);
    },
    (e) => {
      if (!closed) on.error(message(e));
    },
  );
  return () => {
    if (closed) return;
    closed = true;
    void enqueue(async () => {
      if (id !== null) await invoke("camera_preview_stop", { id });
    }).catch(() => undefined);
  };
}
