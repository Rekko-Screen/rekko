# Rekko — screen recorder for Windows (Rust + SolidJS)

Tauri v2 app. Rust backend records a screen or a single window to **MP4 (H.264 + AAC)**,
SolidJS frontend for the UI.

**Requirements:** Windows 10 version 1903+ or Windows 11, 64-bit. The Edge WebView2
runtime is needed (preinstalled on current Windows; the installer fetches it if missing).

## Features

- Record any display or any individual window (Windows Graphics Capture API)
- 24 / 30 / 60 FPS, Low / Med / High quality (bitrate scales with resolution)
- Audio: Off, System audio (WASAPI loopback), or Microphone
- Hardware-accelerated H.264 through Media Foundation when the GPU supports it
- Cursor on/off (Win10 2004+), yellow capture border hidden on Windows 11
- "Hide Rekko from recordings" keeps the recorder window out of your videos
- Global hotkey **Ctrl+Shift+F9** to start/stop from anywhere
- Recordings are finalised safely even if the captured window closes or the app exits

## Project layout

```
src/                 SolidJS UI (App.tsx, api.ts, styles.css)
src-tauri/src/
  lib.rs             Tauri commands, hotkey, app state
  recorder.rs        capture → encoder pipeline, source listing
  audio.rs           system/mic capture, resampling, silence fill for A/V sync
```

## Build on Windows (recommended for development)

Prereqs: Rust (MSVC toolchain), Node 20+, and the Visual Studio C++ build tools.

```powershell
npm install
npm run tauri dev      # run with hot reload
npm run tauri build    # produces the installer in src-tauri/target/release/bundle/nsis
```

## Cross-build from Linux (how the provided .exe was made)

```bash
sudo apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
npm install
npx tauri build --target x86_64-pc-windows-gnu
```

The GNU build links `WebView2Loader.dll` dynamically: the installer includes it, and a
portable copy must keep it next to `Rekko.exe`.

## Recording pipeline (v0.2.0)

v0.1.x used the `windows-capture` encoder (MediaStreamSource + MediaTranscoder,
a *pull* pipeline). On some PCs it stopped asking for frames after ~20 s with
both the GPU and CPU encoders, which ended recordings. v0.2.0 replaces it with
`src-tauri/src/mf_writer.rs`:

* Frames are copied from the GPU and converted to NV12 on the CPU (`nv12.rs`,
  unit-tested), then **pushed** into an `IMFSinkWriter` (H.264 + AAC).
* Output is **fragmented MP4**: everything already written stays playable even
  if the encoder or the app dies.
* A ticker thread watches encoder progress. If the encoder fails or stalls for
  6 s, it is replaced on the fly (GPU → CPU, then fresh CPU encoders) and
  recording continues in a `(part N)` file. A still screen is kept continuous
  by repeating the last frame every 500 ms.
* Microphone and system sound can be recorded together; they are mixed on a
  wall-clock timeline 100 ms behind real time.
* Saving runs under a watchdog, so "Saving…" can't hang forever.

## Known limitations

- Windows "N" editions need the Media Feature Pack (Media Foundation) installed.
- Monitors wider or taller than 4096 px (e.g. 5120×1440) aren't supported yet by the
  H.264 encoder path; record a window instead.
- No pause/resume, region selection, or webcam overlay yet.

## License

Rekko is free software, licensed under the GNU Affero General Public License v3.0 or later. See [LICENSE](LICENSE).
