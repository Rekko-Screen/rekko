/* @refresh reload */
import { render } from "solid-js/web";
import "@fontsource-variable/archivo/standard.css";
import "@fontsource/martian-mono/400.css";
import "@fontsource/martian-mono/600.css";
import "./styles.css";
import App from "./App";
import Notes from "./Notes";
import Snip from "./Snip";
import Countdown from "./Countdown";
import Bubble from "./Bubble";
import Draw from "./Draw";

// Block the browser context menu / reload shortcuts so it feels like a native app.
window.addEventListener("contextmenu", (e) => {
  // Text boxes keep their menu (cut, copy, paste).
  if (!(e.target instanceof HTMLTextAreaElement || e.target instanceof HTMLInputElement)) e.preventDefault();
});
window.addEventListener("keydown", (e) => {
  if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) e.preventDefault();
});

// Remember whether the keyboard or the mouse was used last, so focus rings
// that the browser would also show on a click appear for the keyboard only.
window.addEventListener("keydown", (e) => {
  if (e.key === "Tab" || e.key.startsWith("Arrow")) document.documentElement.dataset.keyboard = "";
}, true);
window.addEventListener("pointerdown", () => delete document.documentElement.dataset.keyboard, true);

// Other windows load the same page with ?view=…: the notes, and on Linux and
// macOS the area picker (snip), the countdown, the camera bubble and the
// drawing on the screen.
const view =
  new URLSearchParams(window.location.search).get("view") ?? (window as { __REKKO_VIEW?: string }).__REKKO_VIEW ?? "";
document.documentElement.dataset.view = view || "main";
render(
  () => (view === "notes" ? <Notes /> : view === "snip" ? <Snip /> : view === "countdown" ? <Countdown /> : view === "bubble" ? <Bubble /> : view === "draw" ? <Draw /> : <App />),
  document.getElementById("root")!,
);
