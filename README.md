<div align="center">

<img src="src-tauri/icons/128x128.png" alt="Rekko logo" width="96" height="96">

# Rekko

**A lightweight, open source screen recorder for Windows 10 and 11, built with Rust, Tauri and SolidJS.**

Record a full screen or a single window to MP4 (H.264 + AAC), with system sound and microphone, in a small and fast desktop app.

[![License: AGPL-3.0](https://img.shields.io/github/license/toscani-tenekeu/rekko?color=blue)](LICENSE)
[![Version](https://img.shields.io/badge/version-0.2.4-informational)](https://github.com/toscani-tenekeu/rekko)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows&logoColor=white)](#requirements)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![SolidJS](https://img.shields.io/badge/SolidJS-1.9-2C4F7C?logo=solid&logoColor=white)](https://www.solidjs.com/)
[![TypeScript](https://img.shields.io/badge/TypeScript-5.9-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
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
  - [Build the installer](#build-the-installer)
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

- **Record any screen or any single window** through the Windows Graphics Capture API.
- **MP4 output (H.264 video + AAC audio)** that plays everywhere.
- **Audio:** microphone, system sound (WASAPI loopback), or both mixed together.
- **Frame rate:** 15, 30 or 60 FPS.
- **Quality:** Small file, Balanced or Sharp; the bitrate scales with resolution and frame rate.
- **Encoder:** Auto, GPU (hardware H.264 via Media Foundation) or CPU. A GPU self-test runs at
  startup, and a failing GPU encoder falls back to the CPU automatically.
- **Pause and resume**, and **Start over** to throw away the current take and record again.
- **Global hotkey `Ctrl+Shift+F9`** to start and stop from anywhere.
- **Mouse pointer** shown or hidden (Windows 10 2004+). The yellow capture border is hidden on
  Windows 11.
- **Hide Rekko from recordings** keeps the recorder window out of your videos (Windows 10 2004+).
- **Recordings library:** browse recent videos, play them, show them in Explorer, or delete them
  (deleted files go to the Recycle Bin).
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

> [!NOTE]
> There is no published release yet. Prebuilt installers will be available on the
> [Releases page](https://github.com/toscani-tenekeu/rekko/releases) once the first release is
> tagged. Until then, build Rekko from source as described below.

To build the installer yourself:

1. Install the [prerequisites](#prerequisites).
2. Clone the repository and install dependencies:

   ```powershell
   git clone https://github.com/toscani-tenekeu/rekko.git
   cd rekko
   npm install
   ```

3. Build:

   ```powershell
   npm run tauri build
   ```

4. Run the NSIS installer created in `src-tauri/target/release/bundle/nsis/`.
   It installs for the current user only and needs no administrator rights.

## Usage

1. Open Rekko and pick what to record from the list (**Screens** or **Windows**).
2. Turn **Microphone** and **System sound** on or off, and choose whether to show the **Mouse pointer**.
3. Press the record button, or `Ctrl+Shift+F9` from any app.
4. While recording you can **Pause/Resume** or **Start over**.
5. Press stop (or `Ctrl+Shift+F9` again). The last take appears with buttons to play it, show it
   in its folder, or delete it.

Recordings are saved as `Rekko YYYY-MM-DD HH-MM-SS.mp4` in `Videos\Rekko` by default.

**Settings** let you change the quality, frame rate, encoder, save folder and whether Rekko hides
its own window from recordings. The **Recordings** view lists the 40 most recent videos in the save
folder.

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

### Build the installer

```powershell
npm run tauri build
```

The installer is written to `src-tauri/target/release/bundle/nsis/`.

### Tests and checks

```powershell
# Rust unit tests (run on Windows: the tested modules are Windows-only)
cd src-tauri
cargo test

# Rust formatting and lints
cargo fmt --check
cargo clippy

# TypeScript type check (from the repository root)
npx tsc --noEmit
```

Unit tests currently cover the BGRA to NV12 conversion (`src-tauri/src/nv12.rs`). New tests are
very welcome.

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
│   ├── api.ts                # Typed wrappers around the Tauri commands
│   ├── index.tsx             # Entry point
│   └── styles.css
├── src-tauri/                # Rust backend (Tauri v2)
│   ├── src/
│   │   ├── main.rs           # Binary entry point
│   │   ├── lib.rs            # Tauri commands, global hotkey, app state
│   │   ├── recorder.rs       # Capture → encoder pipeline, source listing, watchdogs
│   │   ├── mf_writer.rs      # Media Foundation MP4 writer (IMFSinkWriter) and remux
│   │   ├── nv12.rs           # BGRA → NV12 colour conversion (unit-tested)
│   │   ├── audio.rs          # Microphone and system sound capture, resampling, mixing
│   │   ├── library.rs        # Recordings list, delete to Recycle Bin
│   │   └── logger.rs         # File logger in %LOCALAPPDATA%\Rekko
│   ├── vendor/windows-capture/  # Patched copy of windows-capture 2.0.1 (MIT)
│   ├── capabilities/         # Tauri permissions
│   ├── icons/
│   ├── Cargo.toml
│   └── tauri.conf.json
├── index.html
├── package.json
└── vite.config.ts
```

## Architecture

```text
 Windows Graphics Capture ──► GPU frame (BGRA) ──► copy to CPU ──► NV12 (nv12.rs)
                                                                       │
 Microphone / system sound (WASAPI via cpal) ──► resample + mix ──┐    │
                                                                  ▼    ▼
                                          IMFSinkWriter: H.264 + AAC, fragmented MP4
                                                                  │
                                         on stop: remux to a regular MP4 (no re-encode)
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
- **Audio sync.** Microphone and system sound are resampled to 48 kHz stereo and mixed on a
  wall-clock timeline 100 ms behind real time; a silent source contributes silence so the audio
  track stays continuous.
- **Watchdog on save.** Finalising runs under a watchdog so "Saving…" can never hang forever.

## Roadmap and known limitations

- [ ] Screens wider or taller than 4096 px (for example 5120×1440) are not supported by the H.264
      path yet; record a window instead.
- [ ] Region (area) selection.
- [ ] Webcam overlay.
- [ ] Published releases with prebuilt installers.
- [ ] Continuous integration (build and tests on every pull request).
- [ ] More unit tests beyond the NV12 conversion.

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
