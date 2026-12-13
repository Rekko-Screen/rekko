// Live camera preview, before and during recording.
// CONTRACT (owned by the camera work): keep this export and its props.

import type { JSX } from "solid-js";

/** Shows the camera live while mounted; `device` null = the first camera. */
export function CameraPreview(props: { device: string | null; corner?: string }): JSX.Element {
  return <div class="cam-preview" data-device={props.device ?? ""} />;
}
