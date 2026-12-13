// Live camera preview, before and during recording.
// CONTRACT (owned by the camera work): keep this export and its props.

import { Show, createEffect, createSignal, onCleanup, type JSX } from "solid-js";
import { cornerAlign, type PreviewFrame } from "./cameraFrame.ts";
import { openCameraPreview } from "./cameraPreview.ts";

type State = { kind: "starting" } | { kind: "live"; name: string } | { kind: "error"; message: string };

/** Shows the camera live while mounted; `device` null = the first camera. */
export function CameraPreview(props: { device: string | null; corner?: string }): JSX.Element {
  let canvas: HTMLCanvasElement | undefined;
  const [state, setState] = createSignal<State>({ kind: "starting" });
  const [size, setSize] = createSignal({ width: 16, height: 9 });
  const [shown, setShown] = createSignal(false);
  const [attempt, setAttempt] = createSignal(0);

  function draw(f: PreviewFrame) {
    const ctx = canvas?.getContext("2d");
    if (!canvas || !ctx) return;
    if (canvas.width !== f.width || canvas.height !== f.height) {
      canvas.width = f.width;
      canvas.height = f.height;
      setSize({ width: f.width, height: f.height });
    }
    ctx.putImageData(new ImageData(f.pixels, f.width, f.height), 0, 0);
    setShown(true);
    if (state().kind !== "live") setState({ kind: "live", name: "" });
  }

  createEffect(() => {
    const device = props.device;
    attempt();
    setState({ kind: "starting" });
    setShown(false);
    const close = openCameraPreview(device, {
      frame: draw,
      live: (name) => setState({ kind: "live", name }),
      error: (message) => {
        setState({ kind: "error", message });
        setShown(false);
      },
    });
    onCleanup(close);
  });

  // The recorded bubble is the centre square of the picture: outline it.
  const circle = (): JSX.CSSProperties => {
    const { width, height } = size();
    const d = Math.min(width, height);
    return {
      position: "absolute",
      left: `${((width - d) / 2 / width) * 100}%`,
      top: `${((height - d) / 2 / height) * 100}%`,
      width: `${(d / width) * 100}%`,
      height: `${(d / height) * 100}%`,
      "border-radius": "50%",
      "box-shadow": "0 0 0 1px rgba(255, 255, 255, 0.28), 0 0 0 9999px rgba(0, 0, 0, 0.32)",
      "pointer-events": "none",
    };
  };

  // "Camera: Windows blocked the camera. …" → "Windows blocked the camera. …"
  const reason = () => {
    const s = state();
    if (s.kind !== "error") return "";
    const text = s.message.replace(/^Camera:\s*/, "");
    return text.charAt(0).toUpperCase() + text.slice(1);
  };

  const label = () => {
    const s = state();
    return s.kind === "live" && s.name ? `Camera preview: ${s.name}` : "Camera preview";
  };

  return (
    <div
      class="cam-preview"
      data-corner={props.corner ?? ""}
      style={{ display: "flex", "justify-content": cornerAlign(props.corner), width: "100%" }}
    >
      <div
        role="img"
        aria-label={label()}
        style={{
          position: "relative",
          width: "100%",
          "aspect-ratio": `${size().width} / ${size().height}`,
          overflow: "hidden",
          "border-radius": "10px",
          border: "1px solid var(--line)",
          background: "var(--surface-2)",
        }}
      >
        <canvas
          ref={canvas}
          width={320}
          height={180}
          style={{
            display: "block",
            width: "100%",
            height: "100%",
            // Mirrored, like the bubble in the video.
            transform: "scaleX(-1)",
            opacity: shown() ? 1 : 0,
            transition: "opacity 0.2s",
          }}
        />
        <Show when={shown()}>
          <div style={circle()} />
        </Show>
        <Show when={!shown()}>
          <div
            style={{
              position: "absolute",
              inset: "0",
              display: "flex",
              "flex-direction": "column",
              "align-items": "center",
              "justify-content": "center",
              gap: "4px",
              padding: "8px",
              "text-align": "center",
              color: "var(--ink-2)",
              "font-size": "12px",
            }}
          >
            <Show when={state().kind === "error"} fallback={<span>Starting camera…</span>}>
              <span style={{ color: "var(--ink)" }}>Camera unavailable</span>
              <small style={{ color: "var(--ink-3)", "font-size": "11px", "max-width": "260px" }}>{reason()}</small>
              <button
                type="button"
                onClick={() => setAttempt((n) => n + 1)}
                style={{ color: "var(--ink-2)", "font-size": "11px", "text-decoration": "underline" }}
              >
                Try again
              </button>
            </Show>
          </div>
        </Show>
      </div>
    </div>
  );
}
