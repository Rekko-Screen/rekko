// Selection geometry for the area screenshot overlay (Snip.tsx). Pure, so it can be tested.

export type Point = { x: number; y: number };
export type Size = { width: number; height: number };
/** A rectangle with its top-left corner at (x, y). */
export type Rect = { x: number; y: number; width: number; height: number };

/** Smallest area worth saving, in physical pixels per side. */
export const MIN_SIZE = 4;

const clampTo = (v: number, max: number) => Math.min(Math.max(v, 0), max);

/** Normalised rectangle between two drag points, clamped to `bounds`. */
export function rectFromPoints(a: Point, b: Point, bounds: Size): Rect {
  const x0 = clampTo(Math.min(a.x, b.x), bounds.width);
  const y0 = clampTo(Math.min(a.y, b.y), bounds.height);
  const x1 = clampTo(Math.max(a.x, b.x), bounds.width);
  const y1 = clampTo(Math.max(a.y, b.y), bounds.height);
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/**
 * Converts a rectangle in CSS pixels of the overlay (`view`) to whole
 * physical pixels of the frozen image (`image`), clamped to the image.
 */
export function toPhysical(rect: Rect, view: Size, image: Size): Rect {
  const sx = view.width > 0 ? image.width / view.width : 1;
  const sy = view.height > 0 ? image.height / view.height : 1;
  const x0 = clampTo(Math.round(rect.x * sx), image.width);
  const y0 = clampTo(Math.round(rect.y * sy), image.height);
  const x1 = clampTo(Math.round((rect.x + rect.width) * sx), image.width);
  const y1 = clampTo(Math.round((rect.y + rect.height) * sy), image.height);
  return { x: x0, y: y0, width: Math.max(0, x1 - x0), height: Math.max(0, y1 - y0) };
}

/** Whether a physical-pixel selection is big enough to save. */
export function isUsable(rect: Rect | null): rect is Rect {
  return !!rect && rect.width >= MIN_SIZE && rect.height >= MIN_SIZE;
}

/** "W × H" label for a selection. */
export function sizeLabel(rect: Rect): string {
  return `${rect.width} × ${rect.height}`;
}

/**
 * Where the size label goes (top-left corner, CSS px): just below the
 * selection, above it when there is no room below, inside it as a last resort.
 * Kept inside `bounds` horizontally.
 */
export function labelPosition(sel: Rect, label: Size, bounds: Size, gap = 6): Point {
  const x = clampTo(sel.x, Math.max(0, bounds.width - label.width));
  const below = sel.y + sel.height + gap;
  if (below + label.height <= bounds.height) return { x, y: below };
  const above = sel.y - gap - label.height;
  if (above >= 0) return { x, y: above };
  return { x: Math.min(x + gap, Math.max(0, bounds.width - label.width)), y: sel.y + gap };
}
