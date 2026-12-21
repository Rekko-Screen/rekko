// The rectangle dragged out when picking an area (Snip.tsx). Pure, so it can
// be unit-tested.

/** Where a drag started and where the pointer is now. */
export type Drag = { x0: number; y0: number; x1: number; y1: number };

/** The dragged rectangle with its top-left first, whichever way it was dragged. */
export function normalizedRect(d: Drag): { x: number; y: number; width: number; height: number } {
  return {
    x: Math.min(d.x0, d.x1),
    y: Math.min(d.y0, d.y1),
    width: Math.abs(d.x1 - d.x0),
    height: Math.abs(d.y1 - d.y0),
  };
}
