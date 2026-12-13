<div align="center">

<img src="src-tauri/icons/128x128.png" alt="Rekko logo" width="96" height="96">

# Rekko

**A lightweight, open source screen recorder for Windows, built with Rust, Tauri and SolidJS.**

Record a full screen or a single window to MP4 (H.264 + AAC) with an optional camera bubble, record sound only to M4A, or take a quick PNG screenshot, in a small and fast desktop app.

[![License: AGPL-3.0](https://img.shields.io/github/license/toscani-tenekeu/rekko?color=blue)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.5.1-informational)](https://github.com/toscani-tenekeu/rekko)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows&logoColor=white)](#requirements)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![SolidJS](https://img.shields.io/badge/SolidJS-1.9-2C4F7C?logo=solid&logoColor=white)](https://www.solidjs.com/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.9-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![CI](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml/badge.svg)](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

[Features](#features) ·
[Install](#installation) ·
[Usage](#usage) ·
[Development](#development) ·
[Contributing](#contributing) ·
[License](#license)

</div>

<!-- Screenshot: add an image of the app here once one is available, e.g.
<p align="center"><img src="docs/screenshot.png" alt="Rekko main window" width="320"></p>
-->

---

## Table of contents

- [About](#about)
- [Features](#features)
- [Requirements](#requirements)
- [Installation](#installation)
- [Usage](#usage)
- [Development](#development)
  - [Prerequisites](#prerequisites)
  - [Get the code](#get-the-code)
  - [Run in development mode](#run-in-development-mode)
  - [Build the installer or portable exe](#build-the-installer-or-portable-exe)
  - [Tests and checks](#tests-and-checks)
  - [Cross-compile from Linux (advanced)](#cross-compile-from-linux-advanced)
- [Project structure](#project-structure)
- [Architecture](#architecture)
- [Roadmap and known limitations](#roadmap-and-known-limitations)
- [Troubleshooting](#troubleshooting)
- [Contributing](#contributing)
- [Security](#security)
- [License](#license)
- [Acknowledgements](#acknowledgements)

## About

Rekko is a desktop screen recorder for Windows. The Rust backend captures the screen with the
Windows Graphics Capture API and encodes it with Media Foundation; the UI is a small SolidJS app
running inside Tauri v2. The goal is a recorder that starts fast, stays out of the way, and never
loses a recording.

## Features

- **Record any screen, any single window, or a selected area** of a screen through the Windows
  Graphics Capture API. While an area is recorded, a thin red outline marks it on screen; the
  outline is left out of the video.
- **MP4 output (H.264 video + AAC audio)** that plays everywhere.
- **Audio:** microphone, system sound (WASAPI loopback), or both mixed together, with
  band-limited resampling, clock-drift correction and a limiter for clean sound.
- **Microphone enhancement** (on by default): rumble filter, gentle noise reduction between
  words and automatic level control.
- **Live previews:** level traces for the microphone and system sound, and the live camera bubble
  on screen, appear as soon as they are switched on, before and during recording. The on-screen
  bubble is left out of recordings and screenshots, so the video shows it once.
- **Audio only:** record just your voice, just the system sound, or both, without video, to an
  M4A file (AAC, 48 kHz stereo, 192 kbps).
- **Camera bubble:** turn the camera on to show it as a round, mirrored bubble in a corner of the
  video. Pick the camera, the corner and the size (small, medium, large) in Settings.
- **Screenshots:** the screenshot button offers **Full screen** (or **Whole window**) and
  **Select area**, which dims every screen so you can drag out the part to keep with the mouse. `Alt+P` takes
  either one (the last one picked in the menu). Works while recording and in audio-only mode.
- **Frame rate:** 15, 30 or 60 FPS.
- **Resolution:** Original (the size of the screen, window or area), or a preset of 2160p,
  1440p, 1080p, 720p, 480p, 360p, 240p or 144p. A preset sets the video height and the width
  keeps the source's shape; smaller sources are never scaled up. The bitrate follows the video
  size and frame rate (about 8 Mbps at 1080p30).
- **Encoder:** Auto, GPU (hardware H.264 via Media Foundation) or CPU. A GPU self-test runs at
  startup, and a failing GPU encoder falls back to the CPU automatically.
- **Pause and resume**, and **Start over** to throw away the current take and record again.
- **Global shortcuts** to start/stop recording (`Alt+R`) and take a screenshot (`Alt+P`) from
  anywhere. Both can be changed in Settings.
- **Separate save folders** for videos (`Videos\Rekko`), audio (`Music\Rekko`) and screenshots
  (`Pictures\Rekko`).
- **Options that can't apply are turned off on the main screen with a short reason**, for
  example the camera in audio-only mode. Everything stays editable in Settings.
- **Mouse pointer** shown or hidden (Windows 10 2004+). The yellow capture border is hidden on
  Windows 11.
- **Hide Rekko from recordings** keeps the recorder window out of your videos (Windows 10 2004+).
- **Recordings library:** browse recent videos, audio recordings and screenshots from all three
  folders, open them, show them in Explorer, or delete them (deleted files go to the Recycle Bin).
  **Select** lets you pick several files, or all of them, and delete them at once.
- **Crash-safe recording:** video is written as fragmented MP4 while recording, then converted to a
  regular MP4 when you stop. If the encoder stalls, it is replaced on the fly and recording
  continues in a `(part N)` file.
- **Log file** at `%LOCALAPPDATA%\Rekko\rekko.log` (open it from Settings) to help report problems.

## Requirements

- Windows 10 version 1903 or newer, or Windows 11, 64-bit.
- Microsoft Edge WebView2 runtime (preinstalled on current Windows; the installer downloads it if
  it is missing).
- Windows "N" editions need the Media Feature Pack (Media Foundation).

## Installation

### Download (no installation)

From the [Releases page](https://github.com/toscani-tenekeu/rekko/releases), download either:

- `Rekko_<version>_x64_portable.zip`: unzip it anywhere and run `Rekko.exe`, or
- `Rekko_<version>_x64.exe`: the same app as a single file.

Nothing is installed. Your settings stay with your Windows user account.

Windows SmartScreen may warn about an unknown publisher because the exe isn't code-signed yet;
choose **More info → Run anyway** if you trust the download.

### Build it yourself

1. Install the [prerequisites](#prerequisites).
2. Clone the repository and install dependencies:

   ```powershell
   git clone https://github.com/toscani-tenekeu/rekko.git
   cd rekko
   npm install
   ```

3. Build the installer (`src-tauri/target/release/bundle/nsis/`, per-user, no administrator
   rights) or just the portable exe (`src-tauri/target/release/rekko.exe`):

   ```powershell
   npm run tauri build                # installer
   npm run tauri build -- --no-bundle # portable exe only
   ```

## Usage

The main window has three parts: **what to record** (top), **what goes in** (Microphone, System
sound, Camera) and the **record button**. The footer opens the save folder, takes a screenshot,
and opens Recordings and Settings.

**Record a video**

1. Pick a screen or a window from the list at the top, or **Area → Select area…** to drag out a
   part of any screen with the mouse (every screen dims; Esc or right-click cancels). The area then shows in the list (for example "Area 1280 × 720 on Screen 1"), and
   **Select another area…** picks a new one. While recording, a thin red outline marks the area;
   it is not part of the video. The camera bubble goes in the area's corner.
2. Turn **Microphone**, **System sound** and **Camera** on or off.
3. Press the record button, or `Alt+R` from any app. Pause/Resume and Start over appear while
   recording.
4. Press stop (or `Alt+R` again). The last take appears with buttons to play it, show it in its
   folder, or delete it.

**Record sound only:** choose **Audio only → Sound only, no video** at the bottom of the list, turn
on the microphone, the system sound or both, and press record. The file is an `.m4a` in the audio
folder.

**Take a screenshot:** click the screenshot button in the footer and choose **Full screen** (the
screen or window picked at the top, the whole screen of a picked area; the primary screen in
audio-only mode) or **Select area**
(every screen dims; drag with the mouse, release to save, Esc or right-click to cancel). `Alt+P` takes a full
screenshot, or an area if **Select area** was the last one picked in the menu. It works while
recording and saves a `.png` in the screenshots folder. Rekko's own window is left out.

Files are named `Rekko YYYY-MM-DD HH-MM-SS.mp4` / `.m4a` / `.png`.

### Settings

| Section | Options |
| --- | --- |
| **Recording** | Resolution (Original or 2160p to 144p), frame rate, encoder, mouse pointer, hide Rekko in recordings |
| **Audio** | Microphone enhancement |
| **Camera** | Which camera, corner (↖ ↗ ↙ ↘) and size of the bubble |
| **Shortcuts** | Click a box and press new keys; Esc cancels, the reset icon next to it restores the default |
| **Save to** | One folder each for videos, audio and screenshots |
| **About** | Version, license (AGPL-3.0), GitHub link and the log file |

Every option can be changed in Settings at any time, whatever is picked on the main screen.

### What turns off what (main screen)

| When… | …these are turned off |
| --- | --- |
| Audio only is picked | Camera switch |
| Audio only with microphone and system sound both off | The record button (nothing to record) |
| No camera is connected | Camera switch |
| Windows is older than 10 2004 | Hiding the mouse pointer |
| A recording is running | Everything except Pause, Start over, Stop and Screenshot |

Each turned-off option shows a short reason. All rules live in one place, `src/model.ts`, and are
unit-tested.

### Shortcuts

Defaults are `Alt+R` (start/stop) and `Alt+P` (screenshot). A shortcut is Ctrl, Alt and/or Shift
plus one key (A–Z, 0–9, F1–F24, Space, Print Screen, Insert, Delete, Home, End, Page Up/Down or
an arrow). Letters, digits and other keys need Ctrl or Alt; F-keys and Print Screen may be used
alone. The Windows key, F12, Alt+F4 and Ctrl+A/C/S/V/X/Y/Z are not allowed. If another app already
uses a shortcut, Settings says so.

## Development

### Prerequisites

Rekko is developed and built on Windows.

| Tool | Version | Notes |
| --- | --- | --- |
| [Rust](https://rustup.rs/) | 1.85+ | Stable toolchain with the MSVC target (`x86_64-pc-windows-msvc`) |
| [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) | Latest | Workload "Desktop development with C++" |
| [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/) | Latest | Already present on Windows 11 and up-to-date Windows 10 |
| [Node.js](https://nodejs.org/) | 20.19+ or 22.12+ | Required by Vite 8; npm is the package manager (`package-lock.json`) |

See the official [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for details.

### Get the code

```powershell
git clone https://github.com/toscani-tenekeu/rekko.git
cd rekko
npm install
```

### Run in development mode

```powershell
npm run tauri dev
```

This starts the Vite dev server on port 1420 and launches the app with hot reload for the UI.
Changes to Rust code rebuild the backend automatically.

### Build the installer or portable exe

```powershell
npm run tauri build                # NSIS installer in src-tauri/target/release/bundle/nsis/
npm run tauri build -- --no-bundle # portable exe: src-tauri/target/release/rekko.exe
```

### Tests and checks

```powershell
# UI logic: option rules, settings, shortcuts, selection, meters (Node 22.6+)
npm test

# TypeScript type check
npm run check

# Rust unit tests: shortcuts, camera bubble, NV12, audio DSP, cropping
cd src-tauri
cargo test
```

Every push and pull request runs these on Windows in GitHub Actions
([`.github/workflows/ci.yml`](.github/workflows/ci.yml)), then builds the app and keeps the exe and the
portable zip as a build artifact. When a push to `master` carries a new version (one with no
`vX.Y.Z` tag yet), the same run creates the tag and publishes `Rekko_X.Y.Z_x64.exe` and
`Rekko_X.Y.Z_x64_portable.zip` as the latest GitHub release, with the notes from
[CHANGELOG.md](CHANGELOG.md). How to pick the version number is in
[CONTRIBUTING.md](CONTRIBUTING.md#versions-and-releases).

New tests are very welcome.

### Cross-compile from Linux (advanced)

The app can also be cross-compiled for Windows from a Debian or Ubuntu machine with the GNU
toolchain:

```bash
sudo apt install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
npm install
npx tauri build --target x86_64-pc-windows-gnu
```

The GNU build links `WebView2Loader.dll` dynamically: the installer includes it, and a portable
copy must keep it next to `Rekko.exe`.

## Project structure

```text
rekko/
├── src/                      # SolidJS + TypeScript UI
│   ├── App.tsx               # Main, Settings and Recordings views
│   ├── model.ts              # Settings and the rules for which options apply (tested)
│   ├── shortcuts.ts          # Shortcut parsing, validation and key capture (tested)
│   ├── selection.ts          # Multi-select in Recordings (tested)
│   ├── LiveAudio.tsx         # Live level traces (history in levels.ts, tested)
│   ├── bubbleQueue.ts        # Keeps the on-screen camera bubble in step with Settings (tested)
│   ├── api.ts                # Typed wrappers around the Tauri commands
│   ├── index.tsx             # Entry point
│   └── styles.css
├── src-tauri/                # Rust backend (Tauri v2)
│   ├── src/
│   │   ├── main.rs           # Binary entry point
│   │   ├── lib.rs            # Tauri commands, global shortcuts, app state
│   │   ├── hotkey.rs         # Shortcut parsing and validation (unit-tested)
│   │   ├── recorder.rs       # Capture → encoder pipeline (video or audio only), watchdogs
│   │   ├── camera.rs         # Camera capture (Media Foundation source reader)
│   │   ├── camera_hub.rs     # One shared camera for the on-screen bubble and the recording (unit-tested)
│   │   ├── camera_bubble.rs  # Live camera bubble on screen (layered window, left out of capture)
│   │   ├── bubble_image.rs   # Round, mirrored bubble picture for the screen (unit-tested)
│   │   ├── overlay.rs        # Round camera bubble: layout and drawing into NV12 (unit-tested)
│   │   ├── screenshot.rs     # Full-screen and select-area screenshots, area picking for recording
│   │   ├── area_outline.rs   # Outline around a recorded area (layered windows, left out of capture)
│   │   ├── framing.rs        # Area crop, resolution presets and bitrate (unit-tested)
│   │   ├── scale.rs          # Area-averaging downscaler for the presets (unit-tested)
│   │   ├── snip.rs           # Area selection geometry, dimming and cropping (unit-tested)
│   │   ├── snip_overlay.rs   # Select-area overlay: dims every screen, drag with the mouse
│   │   ├── mf_writer.rs      # Media Foundation MP4 writer (IMFSinkWriter) and remux
│   │   ├── nv12.rs           # BGRA → NV12 colour conversion (unit-tested)
│   │   ├── audio.rs          # Microphone and system sound capture, mixing, live levels
│   │   ├── dsp.rs            # Resampler, drift control, mic enhancement, limiter (unit-tested)
│   │   ├── library.rs        # Recordings and screenshots list, delete to Recycle Bin
│   │   └── logger.rs         # File logger in %LOCALAPPDATA%\Rekko
│   ├── vendor/windows-capture/  # Patched copy of windows-capture 2.0.1 (MIT)
│   ├── capabilities/         # Tauri permissions
│   ├── icons/
│   ├── Cargo.toml
│   └── tauri.conf.json
├── .github/workflows/ci.yml  # Windows build, tests and releases
├── index.html
├── package.json
└── vite.config.ts
```

## Architecture

```text
 Windows Graphics Capture ──► GPU frame (BGRA) ──► copy area to CPU ──► scale ──► NV12 (nv12.rs)
                                                                       │
 Microphone / system sound (WASAPI via cpal) ──► resample + mix ──┐    │
                                                                  ▼    ▼
                                          IMFSinkWriter: H.264 + AAC, fragmented MP4
                                                                  │
                                         on stop: remux to a regular MP4 (no re-encode)

 Camera (Media Foundation, ≤720p) ──► round bubble (overlay.rs) ──► drawn into each NV12 frame
```

- **Push pipeline.** Frames are pushed into a Media Foundation `IMFSinkWriter` (`mf_writer.rs`)
  instead of the pull-based encoder of `windows-capture`, which could stop requesting frames on
  some PCs.
- **Safe by default.** Fragmented MP4 keeps everything already written playable if the app or the
  encoder dies. When recording stops, the file is remuxed to a classic MP4 that every player
  understands.
- **Self-healing encoder.** A ticker thread watches encoder progress. If the encoder fails or
  stalls for 6 seconds, it is replaced (GPU → CPU, then fresh CPU encoders) and recording continues
  in a `(part N)` file. A still screen is kept continuous by repeating the last frame every 500 ms.
- **Audio sync and quality.** Each packet keeps its WASAPI capture time. Microphone and system
  sound go through a windowed-sinc resampler to 48 kHz stereo whose ratio is nudged (±0.5 %) to
  follow each device's clock, so there are no gaps or dropped chunks; they are mixed on a
  wall-clock timeline 100 ms behind real time, then a look-ahead limiter (−1 dBFS) and dithered
  16-bit conversion feed the AAC encoder. A silent source contributes silence.
- **Areas and resolution presets.** An area is cut out on the GPU: only that rectangle is copied
  to the CPU. A preset then shrinks the picture with an area-averaging filter (`scale.rs`, sharp
  text without flicker) before the NV12 conversion, so a smaller video also costs less to encode.
- **Watchdog on save.** Finalising runs under a watchdog so "Saving…" can never hang forever.
- **Camera bubble.** The newest camera picture is cropped to a circle, scaled and converted to NV12
  once, then blended into every frame. With the camera on, frames are repeated at the full frame
  rate so the camera keeps moving over a still screen.
- **Audio only.** The same writer runs with just the AAC stream, so audio-only recordings get the
  same crash safety and encoder recovery as videos.

## Roadmap and known limitations

- [x] Screens wider or taller than 4096 px (for example 5120×1440) are scaled down to fit H.264
      (0.5.0).
- [x] Region (area) selection (0.5.0).
- [x] Camera bubble (0.3.0).
- [x] Published releases with a portable exe (0.3.0).
- [x] Continuous integration (build and tests on every pull request) (0.3.0).
- [ ] Code-signed builds.
- [ ] Camera bubble that can be dragged anywhere in the video.

Ideas and pull requests for any of these are welcome. Please open an issue first for larger changes.

## Troubleshooting

- **Recording fails on a Windows "N" edition:** install the Media Feature Pack from Windows
  optional features.
- **The GPU encoder fails:** set **Encoder** to **CPU** in Settings. Rekko also switches to the
  CPU by itself after a GPU failure.
- **Something else went wrong:** open **Settings → Show log file** and attach `rekko.log` to a
  [bug report](https://github.com/toscani-tenekeu/rekko/issues).

## Contributing

Contributions of all kinds are welcome: bug reports, ideas, documentation and code.
Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request, and follow the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Please do not report security vulnerabilities in public issues. See [SECURITY.md](SECURITY.md) for
how to report them privately.

## License

Rekko is released under the [GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later).

The vendored copy of [windows-capture](src-tauri/vendor/windows-capture) keeps its own MIT license
([LICENCE](src-tauri/vendor/windows-capture/LICENCE)).

## Acknowledgements

- [windows-capture](https://github.com/NiiightmareXD/windows-capture) by NiiightmareXD, for the
  Windows Graphics Capture bindings (vendored and patched, see
  `src-tauri/vendor/windows-capture/README.md`).
- [Tauri](https://tauri.app/), [SolidJS](https://www.solidjs.com/) and [Vite](https://vite.dev/).
- [windows-rs](https://github.com/microsoft/windows-rs) for the Windows API bindings and
  [cpal](https://github.com/RustAudio/cpal) for audio capture.
- [Archivo](https://fonts.google.com/specimen/Archivo) and
  [Martian Mono](https://fonts.google.com/specimen/Martian+Mono) fonts via Fontsource.
