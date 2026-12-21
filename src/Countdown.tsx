// The countdown before a recording on Linux and macOS: the number in a small
// window in the middle of the recorded screen (Windows draws it with a window
// of its own, see countdown_overlay.rs). It closes before anything is recorded.

import { listen } from "@tauri-apps/api/event";
import { createSignal, onCleanup, onMount } from "solid-js";

export default function Countdown() {
  const start = (window as { __REKKO_COUNT?: number }).__REKKO_COUNT ?? 3;
  const [n, setN] = createSignal(start);
  onMount(async () => {
    const off = await listen<number>("countdown", (e) => setN(e.payload));
    onCleanup(off);
  });
  return (
    <div class="countdown">
      <span>{n()}</span>
    </div>
  );
}
