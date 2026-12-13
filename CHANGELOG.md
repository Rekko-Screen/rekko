# Changelog

All notable changes to Rekko are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.3.0] - 2026-12-13

First published release: `Rekko_0.3.0_x64_portable.zip` (unzip and run `Rekko.exe`) or the
single file `Rekko_0.3.0_x64.exe`. No installation needed; Windows 10 1903+ or Windows 11 (64-bit)
with the WebView2 runtime.

### Added

- **Camera bubble.** A Camera switch on the main screen (where the mouse pointer switch was) adds
  your camera as a round, mirrored bubble in a corner of the video. Settings → Camera picks the
  camera, the corner and the size.
- **Audio only.** "Audio only → Sound only, no video" in the source list records the microphone,
  the system sound or both, without video, to an M4A file (AAC, 48 kHz stereo, 192 kbps).
- **Quick screenshots.** A screenshot button in the footer, and the `Alt+P` shortcut, save a PNG
  of the selected screen or window, also while recording. Rekko's own window is left out.
- **Changeable shortcuts.** Settings → Shortcuts sets the start/stop and screenshot shortcuts by
  pressing the keys. Invalid, duplicate or already-used shortcuts are explained.
- **Separate save folders** for videos (`Videos\Rekko`), audio (`Music\Rekko`) and screenshots
  (`Pictures\Rekko`), each changeable in Settings → Save to.
- **Options that don't apply are turned off with a short reason**, for example camera, mouse
  pointer, video settings and screenshots in audio-only mode, or the camera switch when no camera
  is connected.
- The Recordings view lists videos, audio recordings and screenshots from all three folders.
- Unit tests for the option rules, settings loading and shortcut parsing (UI), and for shortcut
  parsing and the camera bubble (Rust).
- GitHub Actions: tests and a Windows build on every pull request; the exe and the portable zip
  are published for every version tag.

### Changed

- **The default start/stop shortcut is now `Alt+R`** (was `Ctrl+Shift+F9`).
- The mouse pointer switch moved to Settings → Video. It applies to videos and screenshots.
- Settings are grouped into Video, Camera, Shortcuts and Save to.
- The old single save folder setting becomes the videos folder.

## [0.2.4]

Last version before the changelog was started; built from source only.

[0.3.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.3.0
