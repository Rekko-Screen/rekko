/* @refresh reload */
import { render } from "solid-js/web";
import { getCurrentWindow } from "@tauri-apps/api/window";
import "@fontsource-variable/archivo/standard.css";
import "@fontsource/martian-mono/400.css";
import "@fontsource/martian-mono/600.css";
import "./styles.css";
import App from "./App";

// Block the browser context menu / reload shortcuts so it feels like a native app.
window.addEventListener("contextmenu", (e) => e.preventDefault());
window.addEventListener("keydown", (e) => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
});

/** The area screenshot overlay is a second window (label "snip") on the same page. */
function isSnipWindow() {
  try {
    return getCurrentWindow().label === "snip";
  } catch {
    return false;
  }
}

const root = document.getElementById("root")!;
if (isSnipWindow()) {
  import("./Snip.tsx").then(({ default: Snip }) => render(() => <Snip />, root));
} else {
  render(() => <App />, root);
}
