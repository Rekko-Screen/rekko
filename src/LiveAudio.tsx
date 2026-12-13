// Live microphone / system sound levels, before and during recording.
// CONTRACT (owned by the audio work): keep these exports and props.

import type { JSX } from "solid-js";
import type { Levels } from "./api";

/**
 * Keeps the audio inputs open for the meters while `want().mic` or
 * `want().system` is on, and returns the latest levels (0..1).
 */
export function createLiveLevels(want: () => { mic: boolean; system: boolean }): () => Levels {
  void want;
  return () => ({ mic: 0, system: 0 });
}

/** A small scrolling level trace (recent history), drawn in the row. */
export function LevelTrace(props: { level: number; on: boolean; label: string }): JSX.Element {
  return <div class="trace" aria-hidden="true" data-on={props.on} data-level={props.level} title={props.label} />;
}
