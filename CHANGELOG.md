# Changelog

All notable changes to Rekko are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.4.0] - 2026-12-13

Download `Rekko_0.4.0_x64.exe` (single file) or `Rekko_0.4.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Select area screenshots.** The screenshot button now offers **Full screen** (or **Whole
  window**) and **Select area**: the screen freezes and you drag out the part to save. Settings →
  Screenshots chooses what `Alt+P` takes (full screen by default). Screenshots also work in
  audio-only mode (primary screen).
- **Live camera bubble on screen** as soon as the camera is switched on, before and during
  recording: the same round bubble as in the video, in the same corner and size, always on top and
  click-through. It is left out of screen recordings and screenshots, so the video never shows it
  twice, and it shares one camera with the recording.
- **Live sound levels.** The microphone and system sound rows show a scrolling level trace as soon
  as they are switched on, not only while recording.
- **Microphone enhancement** (Settings → Audio, on by default): rumble filter, gentle noise
  reduction between words and automatic level control.
- **Multi-select in Recordings:** select files one by one or all at once and delete them together
  (one confirmation).
- **About** in Settings: version, license (AGPL-3.0) and a link to the GitHub repository.

### Changed

- **Settings are never locked:** every option can be changed whatever is picked on the main
  screen. The main screen still turns off what can't apply, with a short reason.
- Settings regrouped into Recording, Audio, Camera, Screenshots, Shortcuts, Save to and About.
- **Reset** next to each shortcut is now a proper button.

### Fixed

- **Microphone sound quality.** Clock drift between the microphone and the PC caused tiny gaps
  (crackle) and dropped chunks (clicks); each device is now followed smoothly. Linear resampling
  without filtering (metallic sound from 16/44.1 kHz microphones) is replaced by a windowed-sinc
  resampler. Microphone arrays are averaged to mono instead of being mixed like speakers. Mixed
  sound no longer clips hard (look-ahead limiter), 16-bit conversion is rounded and dithered, and
  sound no longer runs ahead of the video after Resume.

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

[0.4.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.4.0
[0.3.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.3.0
