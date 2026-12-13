/** Helpers for the Settings tab bar. */

/** A stable id fragment for a tab title, e.g. "Save to" -> "save-to". */
export function tabSlug(title: string): string {
  return title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
}

/**
 * The tab a key press moves to in a horizontal tab list of `count` tabs, or null
 * when the key doesn't move. Left and Right wrap around; Home and End go to the ends.
 */
export function tabKeyTarget(key: string, index: number, count: number): number | null {
  if (count <= 0) return null;
  const i = index < 0 || index >= count ? 0 : index;
  switch (key) {
    case "ArrowRight":
      return (i + 1) % count;
    case "ArrowLeft":
      return (i - 1 + count) % count;
    case "Home":
      return 0;
    case "End":
      return count - 1;
    default:
      return null;
  }
}
