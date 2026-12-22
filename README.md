<div align="center">

<img src="src-tauri/icons/128x128.png" alt="Rekko logo" width="96" height="96">

# Rekko Screen Recorder

**Lightweight, open source screen recorder for Windows, Linux and macOS.**

[![Latest release](https://img.shields.io/github/v/release/toscani-tenekeu/rekko?label=version&color=informational)](https://github.com/toscani-tenekeu/rekko/releases/latest)
[![Platforms](https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-555)](#download)
[![License: AGPL-3.0](https://img.shields.io/github/license/toscani-tenekeu/rekko?color=blue)](LICENSE)
[![CI](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml/badge.svg)](https://github.com/toscani-tenekeu/rekko/actions/workflows/ci.yml)

<br>

<a href="https://github.com/toscani-tenekeu/rekko/releases/latest">
  <img src="https://img.shields.io/github/v/release/toscani-tenekeu/rekko?label=Download&style=for-the-badge&color=e5484d&labelColor=1f2328" alt="Download Rekko" height="48">
</a>

<sub>Windows (64-bit, 32-bit, ARM) · Linux (x64, ARM64) · macOS (Apple silicon and Intel)</sub>

</div>

## Download

Every [release](https://github.com/toscani-tenekeu/rekko/releases/latest) has a file for each
system and processor, all built from the same code:

| System | Processor | Files |
| --- | --- | --- |
| Windows 10 1903+ or 11 | 64-bit (x64) | `Rekko_<version>_x64_Setup.exe`, `Rekko_<version>_x64.msi`, `Rekko_<version>_x64_portable.zip` |
| | 32-bit (x86) | `Rekko_<version>_x86_Setup.exe`, `Rekko_<version>_x86.msi`, `Rekko_<version>_x86_portable.zip` |
| | ARM64 | `Rekko_Windows_<version>_arm64_Setup.exe`, `Rekko_Windows_<version>_arm64.msi`, `Rekko_Windows_<version>_arm64_portable.zip` |
| Linux | x64 or ARM64 | `Rekko_<version>_linux_<x64 or arm64>.deb`, `.rpm`, `.AppImage` or `_portable.tar.gz` |
| macOS 12.3+ | Apple silicon and Intel (one app) | `Rekko_<version>_macos_universal.dmg` |

Not sure which Windows file? Settings → System → About shows the "System type": x64, x86 or ARM.

### Windows

- **Installer** (`_Setup.exe`): installs Rekko for your account, with Start menu and desktop
  shortcuts, and can be removed from Settings → Apps.
- **MSI** (`.msi`): installs Rekko for every user of the PC in Program Files (or in the folder
  of an earlier Rekko installer, when one was used), and works with company deployment tools
  (`msiexec /i Rekko_<version>_x64.msi /qn`).
- **Portable** (`_portable.zip`): unzip anywhere and run `Rekko.exe`.

Needs the Microsoft Edge WebView2 runtime (already on current Windows; the installer and the MSI
add it when it's missing) and, on Windows "N" editions, the Media Feature Pack. Rekko starts as
administrator, so Windows asks for permission (UAC) at each launch. The files aren't code-signed
yet: if SmartScreen warns, choose **More info → Run anyway**.

### Linux

- **Debian, Ubuntu, Mint, Pop!_OS:** `sudo apt install ./Rekko_<version>_linux_x64.deb`
- **Fedora:** `sudo dnf install ./Rekko_<version>_linux_x64.rpm`
- **openSUSE:** `sudo zypper install ./Rekko_<version>_linux_x64.rpm`
- **Any distribution:** make the `.AppImage` executable (`chmod +x`) and run it, or unpack the
  `_portable.tar.gz` and run `Rekko/rekko`.

On an ARM64 computer, take the files with `arm64` instead of `x64`. Rekko is built for glibc 2.35
and newer (Ubuntu 22.04, Debian 12, Fedora 38 and later) and needs WebKitGTK 4.1, PipeWire or
PulseAudio for sound (both are on every current desktop) and, on Wayland, the desktop's
screen-sharing portal (xdg-desktop-portal). Rekko ships its own small FFmpeg (`rekko-ffmpeg`) to
encode, so nothing else is needed.

### macOS

Open the `.dmg` and drag Rekko to Applications. The app isn't signed by Apple yet, so the first
time macOS refuses to open it: right-click Rekko → **Open**, or open it once and then choose
System Settings → Privacy & Security → **Open Anyway**. macOS then asks for the **Screen Recording**
permission (and the microphone when you turn it on). After an update, macOS may ask for Screen
Recording again.

## Features

Everything below works on every system unless the table under it says otherwise.

- **Record** a whole screen, one window or a **selected area** (the screen dims and you drag with
  the mouse). A red outline marks a recorded area and stays out of the video.
- **Formats:** MP4 (H.264, default), MP4 (HEVC) or WMV for video; M4A (default), MP3, WAV, FLAC
  or WMA for audio only. Formats this computer can't write are greyed out.
- **Quality:** Original, 4K, 2K, Full HD, HD and down to 144p, 15/30/60 FPS, video and audio
  bitrates. Sizes bigger than the screen, window or area being recorded are greyed out, since
  Rekko never enlarges.
- **Sound:** microphone, system sound or both, with live level traces, or **audio only**. Laptop
  microphone arrays are mixed so the voice never cancels out. Optional noise removal and a steady
  voice volume.
- **Screenshots:** full screen, window or a selected area to PNG, copied to the clipboard.
- **Pause, resume and start over** while recording, with a countdown before it starts.
- **After recording:** a smart zoom made for code and tutorials (it reads where the screen
  changes: the line you type, the output of a command, what the mouse points at while you speak),
  click ripples, cutting dead time (silent pauses cut, waits sped up), a 60 fps edited copy and a
  smooth cursor. Each has its own switch, and the recording itself stays as it is.
- **Global shortcuts:** `Alt+R` (macOS: `Option+R`) start/stop, `Alt+P` screenshot; all can be
  changed.
- **Recordings list:** open, show in folder, make an edited copy, or select several and delete
  them (to the Recycle Bin or the Trash).
- **Crash-safe:** a recording stays playable even if the app or the encoder stops.
- **Updates:** a notice when a new version is out, one-click install, or automatic updates (off by
  default). Rekko downloads the file for your system, processor and way of installing it.

Files go to a `Rekko` folder in your Videos, Music and Pictures folders; change them in Settings.

### What differs between systems

Rekko uses each system's own way to capture the screen and the sound. A few features depend on
what the system allows; Settings shows which ones are off and why.

| | Windows | Linux (X11) | Linux (Wayland) | macOS |
| --- | :-: | :-: | :-: | :-: |
| Screen, area, audio only, screenshots | Yes | Yes | Yes¹ | Yes |
| Pick one window to record | Yes | Yes | No | Yes |
| System sound | Yes | Yes | Yes | macOS 14.2+ |
| Encoding on the graphics card | Yes | No (processor) | No (processor) | Yes (VideoToolbox) |
| Hide the pointer | Yes | Yes | No | Yes |
| Smart zoom on typing and clicks | Yes | Yes | No² | Yes |
| Smooth cursor | Yes | Yes | No² | No |
| Hide Rekko in recordings | Yes | No | No | Yes |
| Camera bubble | Yes | Yes | In the video only⁴ | Yes |
| Draw on the screen while recording | Yes | Yes | No⁵ | Yes |
| Global shortcuts | Yes | Yes | Not always³ | Yes |

1. Wayland asks you which screen to share when a recording starts.
2. Wayland doesn't let apps follow the pointer or the keyboard. The smart zoom rules that read the
   screen (the line that changes, command output) still work.
3. Wayland desktops may not pass global shortcuts to apps; the buttons always work.
4. Wayland doesn't let apps place their windows, so the bubble isn't shown on the screen; it is in
   the recording, in its corner or where you last dragged it.
5. Wayland doesn't let apps put a window over the screen to draw on.

## How it works

Rekko is a [Tauri](https://tauri.app/) app: a Rust core and a SolidJS interface, the same on every
system. Only the parts that talk to the system differ, each in its own folder:

| | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Screen | Windows Graphics Capture | X11, or PipeWire through the screen-sharing portal | ScreenCaptureKit |
| Sound | WASAPI | PulseAudio / PipeWire | Core Audio (a process tap for system sound) |
| Encoding | Media Foundation (graphics card or processor) | FFmpeg with x264, x265 and LAME | FFmpeg with VideoToolbox, AudioToolbox and LAME |
| Pointer and keys | Windows hooks | X11 | Core Graphics |

The code layout is described in [CONTRIBUTING.md](CONTRIBUTING.md#code-layout).

## Build from source

You need [Rust](https://rustup.rs/) 1.88+ and [Node.js](https://nodejs.org/) 20.19+ or 22.12+,
plus, for your system:

- **Windows:** the [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  ("Desktop development with C++").
- **Linux (Debian, Ubuntu):**
  `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libpipewire-0.3-dev libasound2-dev libxdo-dev libssl-dev clang nasm cmake pkg-config zlib1g-dev`
  With PipeWire older than 1.0 (Ubuntu 22.04), first run `tools/pipewire-headers.sh ~/pw` and
  `export PKG_CONFIG_PATH=~/pw/pkgconfig`.
- **macOS:** the Xcode command line tools (`xcode-select --install`).

On Linux and macOS, build Rekko's FFmpeg once (a few minutes) before the app:

```sh
host=$(rustc -vV | sed -n 's/host: //p')
tools/build-ffmpeg.sh "$host" "src-tauri/binaries/rekko-ffmpeg-$host"
```

Then, on every system:

```sh
git clone https://github.com/toscani-tenekeu/rekko.git
cd rekko
npm install
npm run tauri dev                  # run with hot reload
npm run tauri build -- --no-bundle # build the app (src-tauri/target/release)
npm test                           # UI tests (Rust: cargo test in src-tauri)
```

Merging a new version into `master` builds, tests and publishes every file automatically. See
[CONTRIBUTING.md](CONTRIBUTING.md) and [CHANGELOG.md](CHANGELOG.md).

## Roadmap and known limitations

- Linux encodes on the processor; a graphics card encoder (VA-API) is planned.
- The smooth cursor isn't on macOS yet.
- The builds aren't code-signed yet, so SmartScreen (Windows) and Gatekeeper (macOS) warn the first
  time. Planned: signed builds.
- Windows: a UAC prompt appears at each launch, since Rekko runs as administrator.
- Linux: no 32-bit or ARMv7 build.

## Troubleshooting

- **Windows "N" edition, recording fails:** install the Media Feature Pack.
- **Windows, the graphics card encoder fails:** set **Encoder** to **CPU** in Settings (Rekko also
  switches by itself).
- **macOS, the recording is black or Rekko can't record:** turn Rekko on in System Settings →
  Privacy & Security → Screen Recording, then open Rekko again.
- **Linux, no system sound:** check that PipeWire (with pipewire-pulse) or PulseAudio is running;
  Rekko records what plays on the default output.
- **Linux on Wayland, nothing is recorded:** install your desktop's xdg-desktop-portal (GNOME,
  KDE, wlroots…) and pick a screen when asked.
- **Anything else:** in **Settings → About**, open the log file and attach `rekko.log` to an
  [issue](https://github.com/toscani-tenekeu/rekko/issues). It is in `%LOCALAPPDATA%\Rekko`
  (Windows), `~/.local/share/Rekko` (Linux) or `~/Library/Application Support/Rekko` (macOS).
  Security issues: [SECURITY.md](SECURITY.md).

## License

[AGPL-3.0-or-later](LICENSE). The vendored [windows-capture](src-tauri/vendor/windows-capture)
keeps its MIT license. On Linux and macOS, Rekko ships `rekko-ffmpeg`, a separate program built
from an unchanged [FFmpeg](https://ffmpeg.org/) release by [tools/build-ffmpeg.sh](tools/build-ffmpeg.sh),
which names every source it uses: under the GPL on Linux (it includes x264 and x265) and the LGPL
on macOS. Each release has those sources, unchanged, in `Rekko_<version>_ffmpeg_sources.tar.gz`.
