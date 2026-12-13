// Multi-selection in the recordings list, keyed by file path.
// Pure functions (no Tauri, no DOM) so they can be unit-tested.

export type Selection = ReadonlySet<string>;

/** Adds the path if it isn't selected, removes it if it is. */
export function toggle(sel: Selection, path: string): Set<string> {
  const next = new Set(sel);
  if (!next.delete(path)) next.add(path);
  return next;
}

/** Every path in the list. */
export function selectAll(paths: readonly string[]): Set<string> {
  return new Set(paths);
}

/** True when the list isn't empty and every path in it is selected. */
export function allSelected(sel: Selection, paths: readonly string[]): boolean {
  return paths.length > 0 && paths.every((p) => sel.has(p));
}

/** Keeps only paths still in the list (after a delete or a refresh). */
export function prune(sel: Selection, paths: readonly string[]): Set<string> {
  const keep = new Set(paths);
  return new Set([...sel].filter((p) => keep.has(p)));
}

/** The selected paths in list order. */
export function selectedPaths(sel: Selection, paths: readonly string[]): string[] {
  return paths.filter((p) => sel.has(p));
}
