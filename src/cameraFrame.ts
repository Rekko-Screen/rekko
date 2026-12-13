// Camera preview frames from the backend (src-tauri/src/camera_frame.rs):
// a 12-byte header (width, height, frame id; u32 little-endian) followed by
// width * height RGBA pixels, top-down. Pure code, tested with `npm test`.

export const FRAME_HEADER_BYTES = 12;

export type PreviewFrame = { width: number; height: number; id: number; pixels: Uint8ClampedArray<ArrayBuffer> };

/** Reads a preview frame; null when the buffer isn't one. */
export function parseFrame(buf: ArrayBuffer): PreviewFrame | null {
  if (buf.byteLength < FRAME_HEADER_BYTES) return null;
  const view = new DataView(buf);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  const id = view.getUint32(8, true);
  if (width === 0 || height === 0 || width > 4096 || height > 4096) return null;
  const size = width * height * 4;
  if (buf.byteLength !== FRAME_HEADER_BYTES + size) return null;
  return { width, height, id, pixels: new Uint8ClampedArray(buf, FRAME_HEADER_BYTES, size) };
}

/** A status note sent next to the frames. */
export type PreviewNote = { error: string } | { live: string };

export function parseNote(msg: unknown): PreviewNote | null {
  if (typeof msg !== "object" || msg === null) return null;
  const m = msg as Record<string, unknown>;
  if (typeof m.error === "string") return { error: m.error };
  if (typeof m.live === "string") return { live: m.live };
  return null;
}

/**
 * Where the preview sits in its slot, following the bubble's corner
 * ("top-left" … "bottom-right"); anything else centres it.
 */
export function cornerAlign(corner: string | undefined): "flex-start" | "flex-end" | "center" {
  if (corner?.endsWith("-left")) return "flex-start";
  if (corner?.endsWith("-right")) return "flex-end";
  return "center";
}
