<div align="center">

<img src="src-tauri/icons/128x128.png" alt="Rekko logo" width="96" height="96">

# Rekko Screen Recorder

**Lightweight, open source screen recorder for Windows.** Edit what you record with
[Rekko Editor](https://github.com/toscani-tenekeu/rekko-editor).

[![Latest release](https://img.shields.io/github/v/release/toscani-tenekeu/rekko?label=version&color=informational)](https://github.com/toscani-tenekeu/rekko/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-0078D6?logo=windows&logoColor=white)](#requirements)
[![License: AGPL-3.0](https://img.shields.io/github/license/toscani-tenekeu/rekko?color=blue)](LICENSE)
[![CI](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml/badge.svg)](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml)

<br>

<a href="https://github.com/toscani-tenekeu/rekko/releases/latest">
  <img src="https://img.shields.io/github/v/release/toscani-tenekeu/rekko?label=Download%20for%20Windows&style=for-the-badge&logo=windows&logoColor=white&color=e5484d&labelColor=1f2328" alt="Download Rekko for Windows" height="48">
</a>

<sub>Installer or portable zip · Windows 10 and 11, 64-bit</sub>

</div>

## Requirements

- Windows 10 version 1903 or newer, or Windows 11 (64-bit).
- Microsoft Edge WebView2 runtime (already on current Windows).
- Windows "N" editions: the Media Feature Pack.

## Download and run

From the [latest release](https://github.com/toscani-tenekeu/rekko/releases/latest), take either:

- `Rekko_<version>_x64_Setup.exe`: the installer. It installs Rekko for your account, adds it to
  the Start menu and the desktop, and can be removed from Windows Settings → Apps.
- `Rekko_<version>_x64_portable.zip`: unzip anywhere and run `Rekko.exe`.

Rekko starts as administrator, so Windows asks for permission (UAC) at each launch. The exe isn't
code-signed yet: if SmartScreen warns, choose **More info → Run anyway**.

## Features

- **Record** a whole screen, one window or a **selected area** (every screen dims and you drag
  with the mouse). A red outline marks a recorded area and stays out of the video.
- **Formats:** MP4 (H.264, default), MP4 (HEVC) or WMV for video; M4A (default), MP3, WAV, FLAC
  or WMA for audio only. Formats this PC can't write are greyed out.
- **Quality:** Original, 4K, 2K, Full HD, HD and down to 144p, 15/30/60 FPS, video and audio
  bitrates, GPU or CPU encoding with automatic fallback. Sizes bigger than the screen, window or
  area being recorded are greyed out, since Rekko never enlarges.
- **Sound:** microphone, system sound or both, with live level traces, or **audio only**. Laptop
  microphone arrays are mixed so the voice never cancels out.
- **Camera bubble:** a round, mirrored camera picture in the corner you choose, or anywhere you
  drag it, with background blur or a silhouette cut-out. On a PC with less than 12 GB of memory,
  4 GB of video memory or a processor below an Intel Core i5 / AMD Ryzen 5, Rekko says the video
  may be less smooth with the camera on. You can still use it.
- **Screenshots:** full screen, window or a selected area to PNG, copied to the clipboard.
- **Pause, resume and start over** while recording, with a countdown on the recorded screen.
- **Tools:** draw on the screen while recording, and a notes window that stays out of the video.
- **After recording:** a smart zoom made for code and tutorials (it reads where the screen
  changes: the line you type, the output of a command, what the mouse points at while you speak),
  click ripples, cutting dead time (silent pauses cut, waits sped up), a 60 fps edited copy and a
  smooth cursor. Each has its own switch, and the recording itself stays as it is.
- **Global shortcuts:** `Alt+R` start/stop, `Alt+P` screenshot; all can be changed.
- **Recordings list:** open, show in folder, edit, or select several and delete them.
- **Crash-safe:** an MP4 or M4A recording stays playable even if the app or the encoder stops.
- **Updates:** a notice when a new version is out, one-click install, or automatic updates (off by default).

Files go to `Videos\Rekko`, `Music\Rekko` and `Pictures\Rekko`; change them in Settings.

## Editing: Rekko Editor

Recordings are edited in [Rekko Editor](https://github.com/toscani-tenekeu/rekko-editor), the free
add-on built on the [MLT](https://www.mltframework.org/) engine: cuts by words, trim, zoom, cursor
highlight (circle and clicks, clicks only or circle only, in any colour), subtitles, music, pictures
and videos on the timeline, intro and outro, Shorts and YouTube texts.

The **Editor** button at the top, and **Edit in Rekko Editor** next to a recording, open it there.
Rekko hands over your settings and the edits you made in the Studio of earlier versions. If Rekko
Editor isn't installed, Rekko offers to download it.

## Build from source

### Prerequisites

On Windows: [Rust](https://rustup.rs/) 1.85+ (MSVC), the
[Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
("Desktop development with C++", which includes CMake), [LLVM](https://github.com/llvm/llvm-project/releases)
(for the automatic subtitles; set `LIBCLANG_PATH` to its `bin` folder) and
[Node.js](https://nodejs.org/) 20.19+ or 22.12+.

```powershell
git clone https://github.com/toscani-tenekeu/rekko.git
cd rekko
npm install
npm run tauri dev                  # run with hot reload
npm run tauri build -- --no-bundle # build src-tauri/target/release/rekko.exe
npm test                           # UI tests (Rust: cargo test in src-tauri)
```

Merging a new version into `master` publishes the release automatically. See
[CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md).

## Roadmap and known limitations

- Windows 10 (1903+) and 11 only.
- A UAC prompt appears at each launch, since Rekko runs as administrator.
- Builds aren't code-signed yet, so SmartScreen may warn.
- Planned: code-signed builds.

## Troubleshooting

- **Recording fails on a Windows "N" edition:** install the Media Feature Pack.
- **The GPU encoder fails:** set **Encoder** to **CPU** in Settings (Rekko also switches by itself).
- **Anything else:** in **Settings → About**, open the log file and attach `rekko.log` to an
  [issue](https://github.com/toscani-tenekeu/rekko/issues). Security issues: [SECURITY.md](SECURITY.md).

## License

[AGPL-3.0-or-later](LICENSE). The vendored [windows-capture](src-tauri/vendor/windows-capture)
keeps its MIT license.
