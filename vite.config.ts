import { defineConfig } from "vite";
import solid from "vite-plugin-solid";

// https://v2.tauri.app/start/frontend/vite/
export default defineConfig({
  plugins: [solid()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  envPrefix: ["VITE_", "TAURI_ENV_*"],
  build: {
    // WebView2 on Windows 10 is Chromium-based and evergreen.
    target: "chrome105",
    sourcemap: false,
  },
});
