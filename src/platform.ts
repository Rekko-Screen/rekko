// What differs between Windows, Linux and macOS in the window: the words
// (Recycle Bin or Trash, the system's name) and what each system can do
// (the backend sends it with app_info, see platform/*/mod.rs in src-tauri).
// Pure, so it can be unit-tested.

export type Platform = "windows" | "linux" | "macos";

/** What this system can do when recording. */
export type PlatformNotes = {
  windows_listed: boolean;
  pointer_hidden: boolean;
  smooth_cursor: boolean;
  input_watched: boolean;
  hide_own: boolean;
  camera: boolean;
  drawing: boolean;
  gpu_encoder: boolean;
};

/** Windows can do everything (older versions of Rekko send no notes). */
export const WINDOWS_NOTES: PlatformNotes = {
  windows_listed: true,
  pointer_hidden: true,
  smooth_cursor: true,
  input_watched: true,
  hide_own: true,
  camera: true,
  drawing: true,
  gpu_encoder: true,
};

export function platformOf(p: unknown): Platform {
  return p === "linux" || p === "macos" ? p : "windows";
}

/** The words that name the system and its parts. */
export function words(p: Platform, wayland = false) {
  const system = p === "macos" ? "macOS" : p === "linux" ? "Linux" : "Windows";
  return {
    system,
    /** Where deleted files go. */
    bin: p === "macos" ? "the Trash" : p === "linux" ? "the trash" : "the Recycle Bin",
    /** Why the screen can't be captured. */
    captureBlocked:
      p === "macos"
        ? "Rekko can't see the screen. Allow it in System Settings > Privacy & Security > Screen Recording, then open Rekko again."
        : p === "linux"
          ? wayland
            ? "Rekko can't see the screen. Allow screen sharing when the system asks."
            : "Rekko can't see the screen. Check that an X11 or Wayland desktop is running."
          : "Screen capture needs Windows 10 version 1903 or newer.",
    /** Why the pointer can't be left out. */
    pointerFixed:
      p === "linux"
        ? "On Wayland the system decides whether the pointer is in the picture."
        : "Hiding the pointer needs Windows 10 version 2004 or newer.",
    hideOwnMissing: p === "linux" ? "Linux can't leave one window out of a recording." : null,
    onlyWindows: (what: string) =>
      p === "linux" && wayland
        ? `${what} doesn't work on Wayland, which doesn't let apps put a window over the screen.`
        : `${what} works on Windows only for now.`,
    /** The theme that follows the system. */
    sameAsSystem: `Same as ${system}`,
    /** Where the microphone is allowed. */
    micPrivacy:
      p === "macos"
        ? "System Settings > Privacy & Security > Microphone"
        : p === "linux"
          ? "your desktop's sound settings"
          : "Settings > Privacy & security > Microphone",
  };
}
