/* @refresh reload */
import { render } from "solid-js/web";
import "@fontsource-variable/archivo/standard.css";
import "@fontsource/martian-mono/400.css";
import "@fontsource/martian-mono/600.css";
import "./styles.css";
import App from "./App";
import Notes from "./Notes";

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

// The notes window loads the same page with ?view=notes.
const notes =
  new URLSearchParams(window.location.search).get("view") === "notes" ||
  (window as { __REKKO_VIEW?: string }).__REKKO_VIEW === "notes";
render(() => (notes ? <Notes /> : <App />), document.getElementById("root")!);
