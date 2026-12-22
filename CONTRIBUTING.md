# Contributing to Rekko

Thank you for your interest in Rekko! Bug reports, ideas, documentation fixes and code are all
welcome. This guide explains how to get set up and how to send a change.

By taking part in this project you agree to follow the [Code of Conduct](CODE_OF_CONDUCT.md).

## Ways to contribute

- **Report a bug:** open an [issue](https://github.com/toscani-tenekeu/rekko/issues) with your
  system and its version (Windows, Linux distribution and X11 or Wayland, or macOS), your processor
  (x64, x86, ARM64, Apple silicon), the Rekko version and how you installed it, what you recorded
  (screen or window, audio settings, encoder), what you expected and what happened. Please attach
  `rekko.log` (Settings → About → open the log file; it is in `%LOCALAPPDATA%\Rekko` on Windows,
  `~/.local/share/Rekko` on Linux and `~/Library/Application Support/Rekko` on macOS).
- **Suggest a feature:** open an issue describing the problem it solves. Check the
  [roadmap](README.md#roadmap-and-known-limitations) first.
- **Improve the docs:** typo fixes and clearer explanations are always welcome.
- **Write code:** pick an open issue or an item from the roadmap. For anything larger than a small
  fix, please open an issue first so we can agree on the approach before you spend time on it.

Security problems should **not** be reported in public issues. See [SECURITY.md](SECURITY.md).

## Development setup

Rekko is a Tauri v2 app (Rust backend, SolidJS + TypeScript UI) that builds on Windows, Linux and
macOS. The prerequisites for each system (Rust 1.88+, Node.js 20.19+ or 22.12+, and the system's
build tools and libraries) are in the [README](README.md#build-from-source). On Linux and macOS,
build `rekko-ffmpeg` once with `tools/build-ffmpeg.sh` as the README shows: the build refuses to
start without it.

```sh
git clone https://github.com/<your-username>/rekko.git
cd rekko
npm install
npm run tauri dev
```

## Code layout

The interface (`src/`) and most of the Rust core (`src-tauri/src/`) are the same on every system:
settings, the audio mixer and voice processing, the edited copy (smart zoom, ripples, dead time),
recovery, updates, the recordings list. Everything that talks to the system lives in
`src-tauri/src/platform/`, one folder per system, behind the same functions and types:

| Folder | What it holds |
| --- | --- |
| `platform/mod.rs` | The interface every system provides, and which folder is used where |
| `platform/windows/` | Windows: Windows Graphics Capture, Media Foundation, WASAPI, the camera, Win32 overlays |
| `platform/posix/` | What Linux and macOS share: the recorder, the FFmpeg writer and reader, the camera (read by FFmpeg) and its bubble, drawing on the screen, screenshots, area picking, the countdown, input polling |
| `platform/linux/` | Linux only: X11 and PipeWire capture, the X11 pointer and keyboard, PulseAudio / PipeWire sound |
| `platform/macos/` | macOS only: ScreenCaptureKit capture, Core Graphics input, Core Audio sound |
| `rec_types.rs` | The types the recorder of every system takes and returns |

To change how one system records, work in its folder: the others don't see it. A feature a
system can't offer is reported through `PlatformNotes` (in `rec_types.rs`), and the interface
greys it out with a reason (`src/platform.ts`), so a change never has to guess the system in the
UI. New shared logic goes in the core, with its tests, so every system gets it.

## Making a change

1. Fork the repository and create a branch from `master`:

   ```sh
   git checkout -b fix/short-description
   ```

2. Make your change. Keep each pull request focused on one thing.
3. Run the checks below and make sure they pass.
4. Commit with a clear message that says what changed and why, for example
   `Fix audio drift when the microphone starts late`.
5. Push your branch and open a pull request against `master`. Describe what changed, how you
   tested it (system, version and processor, GPU or CPU encoder), and link the related issue.

## Versions and releases

Rekko follows [Semantic Versioning](https://semver.org/). Pick the next number by the size of the
change:

- **Patch** (`0.5.0` → `0.5.1`): bug fixes and small tweaks, nothing new to learn.
- **Minor** (`0.5.1` → `0.6.0`): new features or options, or a visible change in how something works.
- **Major** (`0.6.0` → `1.0.0`): changes that break existing use, such as dropped options or file
  formats that older versions can't open.

A pull request that should ship sets the new version in `package.json`, `package-lock.json`,
`src-tauri/Cargo.toml`, `src-tauri/Cargo.lock` and `src-tauri/tauri.conf.json`, and adds a
`## [X.Y.Z] - YYYY-MM-DD` section at the top of `CHANGELOG.md`. A change that doesn't need its own
release (docs, CI, tests) keeps the version as it is.

Releases are automatic. When a push to `master` carries a version that has no `vX.Y.Z` tag yet,
GitHub Actions builds and tests Rekko on every system, creates the tag and the release "Rekko
Screen Recorder X.Y.Z" with that version's changelog section as notes, attaches every file (see
the [README](README.md#download)) and marks it as the latest release. The 64-bit Windows installer
and portable zip are attached first, because Rekko 0.28 and older update to the first `.exe` and
the first `_portable.zip` of a release; the workflow checks it. CI fails when the version
numbers differ between files or the changelog has no section for the current version.

## Checks before you open a pull request

```sh
# from src-tauri/ (on Linux and macOS, with rekko-ffmpeg built first)
cargo fmt
cargo clippy
cargo test

# from the repository root
npm test
npm run check
npm run tauri build
```

On every pull request, GitHub Actions runs the type check and the UI tests, then on Windows
(x64, x86, ARM64), Linux (x64, ARM64) and macOS (Apple silicon, and the same app on Intel) it
runs the Rust tests, builds every package, and starts the built app: an editing run on all of
them, a real recording with sound on Linux (on a virtual screen), the installer and the MSI
installed and uninstalled on Windows, the `.deb` installed on Ubuntu and the `.rpm` on Fedora.
Recording tests on Windows and macOS runners are reported but can't fail the build, since those
runners may not allow screen capture.

Please also test your change by hand in `npm run tauri dev` on the systems it touches, ideally
with both a screen and a window as the source, and with audio on.

## Code guidelines

- **Rust:** format with `cargo fmt` and keep `cargo clippy` clean. Code for one system goes in
  its folder under `src-tauri/src/platform/` (see [Code layout](#code-layout)), not behind
  `#[cfg]` in the shared core. Explain *why* in comments for anything non-obvious, especially
  around Media Foundation, COM, ScreenCaptureKit, PipeWire and threading.
- **TypeScript / SolidJS:** keep the code type-safe (`strict` is on) and match the existing style.
- **Tests:** add unit tests for pure logic where you can (see `src-tauri/src/overlay.rs`,
  `src-tauri/src/hotkey.rs`, `src/model.test.ts` and `src/shortcuts.test.ts`). Rules about which
  options can be used together belong in `src/model.ts`.
- **Vendored code:** changes to `src-tauri/vendor/windows-capture` must be marked with a
  `REKKO PATCH` comment and described in that folder's README.
- **Dependencies:** avoid adding new ones unless they are clearly needed, and say why in the pull
  request.

## License

By contributing, you agree that your contributions will be licensed under the
[GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later) that covers the project.
