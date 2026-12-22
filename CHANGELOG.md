# Changelog

All notable changes to Rekko are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.31.0] - 2026-12-22

### Changed
- **Home in three groups:** Screen, Sound (microphone and system sound) and Camera, each with its
  name above it.
- **Camera details on Home:** once the camera is on, its device, corner, size and background are
  listed under it, joined to it by a thin line, and can be changed there (Settings → Camera still
  has them too). The corner shows "moved" when the bubble was dragged.
- **Recordings button:** the button bottom left now says Recordings next to its icon.
- **Settings → Updates, simpler:** the version you have and one button (Check now, or Install),
  Install automatically, and Other versions folded under one line that lists the versions when
  opened, each marked newer or older.
- **Warning before going back to an older version:** picking an older version under Other
  versions shows what changes (everything added since then goes away, how many versions back,
  settings it doesn't have reset there, Install automatically turned off), the button reads
  "Go back to …", and the confirmation says it again.
- **Recordings page:** in a wider window recordings are cards in a grid (icon, name on up to two
  lines, length, size and date, kind and buttons at the bottom) instead of rows across the whole
  width. A narrow window keeps one row each.

## [0.30.0] - 2026-12-22

### Added
- **Camera bubble on Linux and macOS:** turn on the camera to show it in a round bubble on the
  screen and in the video, as on Windows: pick the camera, its corner and size, drag the bubble
  where you want it, and use background blur or the silhouette. Rekko's own FFmpeg reads the camera
  (Video4Linux on Linux, AVFoundation on macOS), so nothing else needs installing. macOS asks for
  the camera permission the first time. On Wayland, which doesn't let apps place their windows,
  the bubble is in the video only.
- **Drawing on the screen on Linux (X11) and macOS:** turn on Draw in Settings → Tools, then press
  the Draw shortcut (Alt+D) while recording to draw pen lines, circles and arrows over the
  recorded screen, as on Windows: 1 pen, 2 circle, 3 arrow, Ctrl+Z undo, Delete wipes, Esc leaves.
  The same strokes are drawn into the video. Not on Wayland, which doesn't let apps put a window
  over the screen.

## [0.29.1] - 2026-12-22

### Fixed
- **Linux and macOS: frames lost when recording with sound.** Rekko's encoder (FFmpeg 7) first
  read about 5 seconds of the sound before it took any video, so about half of the frames of a
  recording with the microphone or system sound were dropped. Recordings with sound now keep
  every frame. The recording self-test now fails when more than 1 frame in 10 is dropped.

## [0.29.0] - 2026-12-21

Rekko now runs on Windows, Linux and macOS, from the same code. Pick the file for your system:

| System | Files |
| --- | --- |
| Windows 10 1903+ / 11, 64-bit (x64) | `Rekko_0.29.0_x64_Setup.exe`, `Rekko_0.29.0_x64.msi`, `Rekko_0.29.0_x64_portable.zip` |
| Windows 10 1903+ / 11, 32-bit (x86) | `Rekko_0.29.0_x86_Setup.exe`, `Rekko_0.29.0_x86.msi`, `Rekko_0.29.0_x86_portable.zip` |
| Windows 11 on ARM (ARM64) | `Rekko_Windows_0.29.0_arm64_Setup.exe`, `Rekko_Windows_0.29.0_arm64.msi`, `Rekko_Windows_0.29.0_arm64_portable.zip` |
| Linux x64 / ARM64 (Ubuntu 22.04+, Debian 12+, Fedora 38+ and others) | `Rekko_0.29.0_linux_x64.deb` / `.rpm` / `.AppImage` / `_portable.tar.gz`, same names with `arm64` |
| macOS 12.3+ (Apple silicon and Intel, one app) | `Rekko_0.29.0_macos_universal.dmg` |

### Added
- **32-bit Windows and Windows on ARM:** an installer, an MSI and a portable zip for each, with
  every feature of the 64-bit version.
- **MSI installers** for every Windows version, for installing Rekko for all users of a PC
  (in Program Files) or through company deployment tools.
- **Linux** (x64 and ARM64): screen, window and area recording, system sound and microphone,
  screenshots, the countdown, the "- Edited" copy (smart zoom, click ripples, dead time, 60 fps,
  smooth cursor) and every output format (MP4 H.264 and HEVC, WMV, M4A, MP3, WAV, FLAC, WMA).
  Packages: `.deb`, `.rpm`, `.AppImage` and a portable `.tar.gz`.
- **macOS** (Apple silicon and Intel in one app): screen, window and area recording with
  ScreenCaptureKit, the Mac's own video encoder (VideoToolbox), system sound on macOS 14.2+,
  microphone, screenshots, "Hide Rekko in recordings" and the "- Edited" copy.
- **Updates on every system:** Rekko downloads the file for your system, processor and way of
  installing (installer, MSI, portable, `.deb`, `.rpm`, AppImage, Mac app) and replaces itself.

### Not on Linux and macOS yet
- The camera bubble and drawing on the screen while recording are Windows only.
- Linux encodes on the processor (no graphics card encoder). "Hide Rekko in recordings" is
  Windows and macOS only.
- On Linux with Wayland, the system asks which screen to share, windows can't be picked one by
  one, and the pointer, typing and clicks can't be followed (so the smooth cursor and the smart
  zoom rules for typing and clicks are off). X11 has them all.
- The smooth cursor is not on macOS yet.
- The Mac app isn't signed by Apple: the first time, open it with right-click → Open (or System
  Settings → Privacy & Security → Open Anyway). macOS may ask again for the Screen Recording
  permission after an update.

### Changed
- The code is split into a shared core and one folder per system (`src-tauri/src/platform/`),
  behind one interface, so each system can be worked on alone.
- Linux and macOS keep Rekko's log and recovery file in `~/.local/share/Rekko` and
  `~/Library/Application Support/Rekko`.

## [0.28.0] - 2026-12-21

Download `Rekko_0.28.0_x64_Setup.exe` (installer) or `Rekko_0.28.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Removed
- **Rekko Editor:** the Editor button at the top, **Edit in Rekko Editor** next to a recording,
  the Rekko Editor line in Settings → About and the offer to download it. Rekko no longer looks
  for the add-on or hands it settings. The Record / Editor switch at the top is gone with it.
- **The old Studio**, which no button opened since 0.23, and everything only it used: the
  automatic subtitles (the speech engine and its 190 MB model download), cutting filler words
  and retakes, chapters found by themselves, the best moments as Shorts, the vertical export,
  the YouTube title and description, the intro and outro cards, the music, pictures and videos on
  the timeline, the thumbnails and the drawn sound. Settings saved by older versions still load.
- The warning about the voice being cleaned twice, which was about Rekko Editor's Clean voice.

### Kept
- Everything you use while recording, and the "- Edited" copy made right after a screen
  recording with Settings → Tools → After recording: smart zoom, click ripples, cutting dead time,
  60 fps and the smooth cursor, with Try again when a copy fails. Updates and Other versions work
  as before.

## [0.27.0] - 2026-12-21

Download `Rekko_0.27.0_x64_Setup.exe` (installer) or `Rekko_0.27.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- **More Quality levels** (Settings → Recording → Quality): **Lowest**, **Low**, **Good**,
  **High**, **Very high** and **Maximum**. Each is a share of the bitrate Rekko picks for the
  size and frame rate: 25 %, 40 %, 60 %, 100 %, 140 % and 200 % (Full HD at 30 fps: 2, 3.2, 4.8,
  8, 11.2 and 16 Mbps). Small videos still get at least 500 kbps, and the top stays 80 Mbps. The
  level now has its own row, with a line under it on what it gives. The edited copy is still made
  at 1.5× the recording's bitrate.
- Two warnings: Lowest with Smart zoom (or Low with a zoom of 2× and more), since the zoom
  enlarges the soft text too, and Lowest or Low at 4K or 2K, which looks no sharper than Full HD.
- **Edited copies that failed can be made again.** Under the recording, **Try again** makes the
  edited copy once more; an edited copy that wasn't made for another recording is listed with
  **Try again** and **Dismiss**. When the copy fails with the graphics card's encoder, Rekko tries
  again on the processor by itself, at once.
- **Go back to an earlier version** (Settings → Updates → Other versions): pick any published
  version from 0.10.0 on and Rekko installs it and restarts, once no recording or editing is in
  progress. Going back turns off Install automatically so Rekko stays there; settings the older
  version doesn't have go back to their defaults there. Check now brings the newest one back.
- **Make the edited copy** from Recordings: a video with no "- Edited" copy next to it has a new
  button that makes it with the settings of Settings → Tools → After recording.
- **Nothing is lost when Rekko closes or crashes.**
  - During a recording: its details (size, mouse, clicks…) are kept next to it every 10 seconds.
    At the next start, Rekko saves what was recorded up to the crash as a normal MP4, says so,
    and makes its edited copy as usual. Closing Rekko during a recording saves it as before, and
    its edited copy is now made at the next start.
  - During an editing: the edited copies Rekko was making, or still had to make, are made again
    at the next start (on the processor). If Rekko closes during that one too, it is listed with
    **Try again** instead, so a copy that keeps crashing can't stop Rekko from starting.

### Changed
- Saved Good, High and Maximum choices stay as they were. High is still the default.
- **Editing runs in a process of its own.** A crash while making an edited copy (often the
  graphics card's encoder or driver) no longer closes Rekko: it says the editing closed
  unexpectedly, and tries again on the processor.

### Fixed
- When an editing finished, "Video edited." and **Play the edited video** only showed after
  opening Recordings and coming back. They show as soon as it is done.

### Removed
- **Convert on the graphics card** (Settings → Recording, added in 0.25.0). It made grain and
  coloured fringes around text in recordings. The processor prepares each picture again, as
  before 0.25.0; anyone who had it on goes back to that by itself. Its warning is gone too. The
  Encoder choice (graphics card or processor) is unchanged.
## [0.26.1] - 2026-12-21

Download `Rekko_0.26.1_x64_Setup.exe` (installer) or `Rekko_0.26.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed
- **Sharper text with the graphics card's encoder.** A graphics card's encoder (AMD, Intel,
  Nvidia) needs more bits than the processor's for the same picture: at the same bitrate, text
  came out grainy and colour bled past the letters. On the graphics card, Rekko now gives it
  half as much bitrate again and the settings made for screens (High profile, its best quality,
  more bits for busy moments), which cost the processor nothing. If the encoder refuses those
  settings, the usual ones are used, still with the higher bitrate. The processor's encoder is
  unchanged.

## [0.26.0] - 2026-12-21

Download `Rekko_0.26.0_x64_Setup.exe` (installer) or `Rekko_0.26.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- **Your voice, cleaned while you record** (Settings → Audio → Your voice). Both work on the
  microphone only, before it is mixed with system sound, and are off by default:
  - **Remove background noise:** fans, hum, the keyboard, the street and the room are taken out
    of the microphone (RNNoise, about 1 % of the processor), after an 80 Hz rumble filter, and
    the pauses between sentences go quiet (they open 10 ms before each word, so nothing is cut).
    **Light**, **Medium** or **Strong**: Light and Medium keep a trace of the room so the voice
    sounds natural, Strong keeps only speech.
  - **Keep my voice at a steady volume:** raises the voice when you move away from the
    microphone or speak softly, lowers it when you come close or speak up, and a gentle
    compressor evens out loud and soft words. It only moves while you speak, so pauses are
    never pushed up. **Gentle**, **Normal** or **Strong**.
  - **Test my microphone:** speak for 6 seconds, then listen to it as it came in and cleaned
    up, with how much quieter the room got. With both options off it plays the suggested
    settings (Medium, Normal) so you can hear them first. Nothing is saved.
  - Noise removal holds the voice back 10 to 20 ms; the recorder takes that into account, so
    the voice stays in time with the picture.
- Four warnings when these get in the way of something: a steady volume without noise removal
  (the room comes up with the voice), Strong steady volume (breaths and clicks come up too),
  Strong noise removal (music or an instrument near the microphone can go too), and Clean voice
  in Rekko Editor on a voice already cleaned (it would be cleaned twice).

## [0.25.1] - 2026-12-21

Download `Rekko_0.25.1_x64_Setup.exe` (installer) or `Rekko_0.25.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed
- **Black text no longer gets orange, brown or blue patches in videos.** Windows draws text
  with ClearType: thin orange and blue edges that the eye blends back to black on the screen.
  Videos keep colour at half size, and the old conversion kept one of the two edges, so letters
  looked coloured and the picture less true to the screen. Rekko now lets the two edges cancel
  out as they do on the screen, while flat colours, colour edges and coloured text keep their
  colour. Applies to recordings converted on the processor (the default).
- **The edited copy ("- Edited") is sharper and truer in colour.** It is made from pictures
  that were already compressed once, so it now gets half as much bitrate again as the
  recording, instead of the same.
- **Sharper zoom** sharpens less, so letters get no light or dark halos when zoomed in.
- Reading a recording back for editing finds the colour part of each picture from the
  decoder's own picture height, so colours can't slide out of place when Windows hands over
  pictures with extra space at the end.

## [0.25.0] - 2026-12-20

Download `Rekko_0.25.0_x64_Setup.exe` (installer) or `Rekko_0.25.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- **Smart zoom reads the screen.** While recording, Rekko notes where the screen changes (about
  ten times a second, never what it shows) and the smart zoom uses it. Each rule has its own
  switch under Settings → Tools → After recording → Smart zoom, all on by default:
  - **Typing:** zooms in on the line where the letters appear, also in VS Code, browsers and
    terminals that draw their own text cursor (**Read the screen**), and follows it as it grows.
  - **Command output:** after Enter, a block of new output is shown whole, a little bigger.
  - **Clicks in one place:** three clicks or more close together, as before.
  - **Pointing with the mouse:** the mouse resting on something while you speak about it gets
    a gentle zoom (1.5× at most).
  - A scroll, a new window, tab or page ends a zoom, and none starts while the picture moves.
  - **Sharper zoom:** enlarges with a sharper filter (Catmull-Rom) and brings out text.
  - **Record at full size** (off by default): records at the screen's own size so a zoom shows
    real pixels, and makes the edited copy at the resolution chosen.
- **Cut dead time** (Settings → Tools → After recording, off by default): **Silent pauses** of
  1.5 s or more where you don't speak and the screen stays still are cut, with a short fade;
  **Speed up waits** plays waits of 3 s or more where nothing is said but the screen moves (an
  install, a build, a page loading) 2, 4 or 8 times faster, without sound. Nothing is cut near
  a click, a key, the mouse wheel or the mouse moving. Without a microphone, dead time comes
  from the screen alone.
- **Smooth video** (Settings → Tools, each off by default): **60 fps edited copy**, so zooms,
  pans and the cursor glide even when recording at 30; **Smooth cursor**, where the pointer is
  left out of the recording and drawn back into the edited copy from where it really went,
  about 120 times a second (Windows 10 2004 or newer).
- Settings → Recording, each off by default: **Tuned for screens** (H.264 High profile, more
  bits for busy moments, the encoder's best quality; the usual settings come back if the encoder
  refuses them) and **Convert on the graphics card** (the picture is prepared by the graphics
  card instead of the processor; Rekko goes back to the processor if the card can't).
- Warnings when settings get in each other's way, each with a fix: 60 fps copy of a 60 fps,
  15 fps or 4K/2K recording, the smooth cursor without the mouse (and that the recording itself
  then has no pointer), full-size recording at 60 fps or on the processor, strong zooms without
  Sharper zoom, a smart zoom or dead time with nothing turned on, dead time without the
  microphone, Tuned for screens with WMV, and scaling on the graphics card.

## [0.24.1] - 2026-12-19

Download `Rekko_0.24.1_x64_Setup.exe` (installer) or `Rekko_0.24.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed
- Settings → Tools: the Smart zoom level is a circle that fills up as the zoom goes up, empty at
  the lowest (1.25×) and full at Max (3×). Drag around it, click it, use the arrow keys, or pick
  Lowest, Light, Medium, Strong or Max under it.
- Smart zoom is on by default, at its lowest level (1.25×). Its level is its own, apart from
  the zoom level handed to Rekko Editor.

### Fixed
- Screenshots show the Rekko window when "Hide Rekko in recordings" is off, like videos do.

## [0.24.0] - 2026-12-19

Download `Rekko_0.24.0_x64_Setup.exe` (installer) or `Rekko_0.24.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Settings → Tools → After recording: **Smart zoom** and **Cursor highlight**, without opening
  Rekko Editor. With either on, each screen recording gets an edited copy next to it
  ("- Edited") as soon as it stops; the recording itself stays as it is, and the progress shows
  under it with a Stop button and a Play button once it's done.
  - Smart zoom zooms in when you type for a while or click several times in one place, with the
    zoom level slider (1.25× to 3×).
  - Cursor highlight draws a ripple on every click, nothing while the mouse rests. Only its
    colour can be changed.
- Both are off by default.

### Changed
- The Recordings button at the bottom left of the home screen is just its icon now (its name
  shows when you point at it).

## [0.23.0] - 2026-12-19

Download `Rekko_0.23.0_x64_Setup.exe` (installer) or `Rekko_0.23.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed
- Rekko is now **Rekko Screen Recorder**. Editing moved to
  [Rekko Editor](https://github.com/toscani-tenekeu/rekko-editor), a free add-on built on the MLT
  engine, with every Studio feature (zoom, cursor highlight with its colour and style, cuts,
  subtitles, music, inserts, intro and outro, Shorts). The Studio button is now **Editor**, and
  **Edit in Rekko Editor** opens a recording there. Your settings and the edits made in Studio come
  along. When Rekko Editor isn't installed, Rekko offers to download it, or to point to your copy.
  Settings → About shows whether it is installed.
- The camera is no longer marked Beta. Turning it on shows a notice only on a PC with less than
  12 GB of memory, 4 GB of video memory or a processor below an Intel Core i5 / AMD Ryzen 5, and
  says what this PC has. The camera can still be used.
- Resolutions bigger than the screen, window or area being recorded are greyed out, with a line
  that says why, in place of "not enlarged to 4K".
- Recordings are no longer edited by Rekko itself right after they stop; that is done in Rekko Editor.

## [0.22.0] - 2026-12-19

Download `Rekko_0.22.0_x64_Setup.exe` (installer) or `Rekko_0.22.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Studio: drag the edges around the video to make it bigger or smaller. The edge above the
  timeline gives the room to the audio track, so its waves get taller. Double-click an edge to put
  it back. The sizes are kept for next time.
- Studio: drop pictures (PNG, JPG) and MP4 videos from a folder onto the video track, at the moment
  under the mouse, and music onto the music track. The music track is always there, and an Add
  group above the timeline puts a picture or video, music or a chapter mark at the playhead.
- Studio: stretch and squeeze the timeline with the zoom slider, the − and + buttons, Ctrl+wheel
  (around the mouse) or the + and − keys. Fit (or 0) shows the whole video again. When zoomed, the
  wheel scrolls the timeline sideways.

### Changed
- Studio: the Steps tab is now Auto. Its automatic steps are grouped by what they change (Picture,
  Sound, Words, For YouTube), each group with a link to the tab where you change it by hand.
  Chapter marks moved to the Video tab, next to the pictures and videos.

### Fixed
- Studio: the audio track now shows the sound waves clearly, even for a quiet voice. The waves are
  drawn on a loudness scale matched to the recording itself, with enough detail at any zoom.

## [0.21.0] - 2026-12-19

Download `Rekko_0.21.0_x64_Setup.exe` (installer) or `Rekko_0.21.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Studio's timeline has tracks, named on the left: Video, Audio and Words (and Music when you
  add some). Every recording opens with its video and its sound on two tracks.
- The audio track draws the sound. When the two sides differ, it shows the left and the right
  one above the other; the Audio tab says whether the recording is stereo or mono, and how loud
  its loudest moment is.
- Drag across the audio track to pick a part, then mute it, make it 6 dB quieter or louder, set
  its volume with a slider, or cut it. The Audio tab also sets the volume of the whole sound,
  mixes both sides into one (Mono), and holds the background music.
- Drag across the video track to pick a part and give it a layout (Screen, Camera, or Side by
  side) or cut it. The camera is taken from its bubble in the recording.
- Pictures (PNG, JPEG) and videos (MP4) can go on the video track, at the playhead. Drag them
  to move them, drag their right edge to make them longer or shorter. They show over the
  recording while your voice goes on under them.
- Chapter marks on the timeline: press M or the flag above it, drag a mark to move it, Delete
  removes it. The marks made while recording with 0.20 show there too.
- Cut retakes: a sentence you started again within a few seconds is found from your words, and
  the first try is cut. It replaces the "Redo sentence" shortcut; old "redo" marks still count.
- What you do to a recording in Studio is kept with it until you come back to it.

### Changed
- Everything that makes a video better moved to Studio and works from what each recording saves
  (the mouse, clicks and shortcuts, never what you type): the cursor highlight, the shortcuts
  shown, layouts, chapters, retakes and the voice clean-up (now Clean voice). Recordings come
  out as they were captured. Your settings carry over.
- The Layouts (Alt+L), Chapters (Alt+M) and Redo sentence (Alt+Z) shortcuts are gone from
  recording.
- Settings' Effects tab is now called Tools: Draw and Notes, the two tools used while recording.
- The selected recording in Studio has square corners and a straight red bar.
- New icons in place of the sparkles: a clapperboard for Studio, sliders for Steps, an export
  arrow for Make the video and a phone for Best Shorts.

## [0.20.0] - 2026-12-18

Download `Rekko_0.20.0_x64_Setup.exe` (installer) or `Rekko_0.20.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed
- Studio is laid out like a video editor: your recordings on the left, the player in the
  middle at a sensible size, the editing tabs on the right (Steps, Words, Music, Thumbnail,
  Files) and a timeline along the bottom. No more long page to scroll.
- "Make the video" and the export choice are always at the top right, with the progress and
  Stop there while it works. When it's done, the Files tab opens with what was made.

### Added
- The player plays the recording in Studio, skipping the parts you cut, so you hear the new
  video before you make it. Click a cut word to hear it again.
- Timeline with pictures of the video, your sentences, the music and the parts cut. Click or
  drag on it to move the playhead, drag the yellow handles to set the start and the end, and
  zoom in with + and -.
- Keys like other editors: Space plays and pauses, I sets the start, O sets the end, the
  arrows move 1 second (5 with Shift), Home and End go to the start and the end.
- The word being said is highlighted in the Words tab while it plays.

## [0.19.0] - 2026-12-18

Download `Rekko_0.19.0_x64_Setup.exe` (installer) or `Rekko_0.19.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Two spaces, switched at the top: Record, to capture, and Studio, to make videos from your
  recordings. A recording is never changed: Studio makes a new video next to it.
- Studio presets: YouTube tutorial, Short and Raw. Each turns on the right steps and the right
  export in one click. The steps can still be switched one by one.
- Cut by text: Studio writes out what you said. Click a word to cut it, Shift+click to cut a
  whole passage, or click the time of a sentence to cut all of it.
- Trim the start and the end from the picture, with a slider to find the moment.
- Background music under the whole video, lowered while you speak.
- Thumbnail maker: a picture from the video with your title on it, saved as a 1280 × 720 PNG.
- Exports: YouTube (up to 1080p), vertical for Shorts, Reels and TikTok, light (720p, small
  enough for WhatsApp), or the recording's own size.
- Everything made from a recording is listed in Studio, with Open and Show in folder.
- "Make it right after recording" (off by default) makes the video with the chosen preset as
  soon as a recording stops. "Edit in Studio" on the last take opens it there.

### Changed
- The Normal, Artisan and Wizard modes are gone: every setting is available, and the editing
  steps moved to Studio. Your settings carry over: if editing ran after each recording, it
  still does.
- The 9:16 copy made after each recording is replaced by Studio's vertical export.

## [0.18.0] - 2026-12-18

Download `Rekko_0.18.0_x64_Setup.exe` (installer) or `Rekko_0.18.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Best moments as Shorts (Wizard): Rekko picks the 2 or 3 best moments from what you said
  (a full sentence to start and end, a clear subject, something happening on screen) and saves
  each as a vertical Short next to the video. Your camera sits on top, big subtitles under it,
  and your screen below follows what you do. When nothing moves, the whole screen shows on a
  blurred background. Made from the recording itself, not the zoomed video.
- YouTube title, description and tags (Wizard), written from what you said and saved in a
  text file next to the video, with the chapters in the description and a title for each
  Short. Copy each with one click once the video is edited. Done on your PC, nothing is sent.

### Changed
- Chapters found by themselves have clearer names: what you announce ("Now let's configure
  the domain") or the subject the part is about, not just its first words.
- The Screen line shows the size the video is saved at when the resolution changes it
  ("1600 × 900 → 1280 × 720"), and says when a smaller screen isn't enlarged.

## [0.17.0] - 2026-12-18

Download `Rekko_0.17.0_x64_Setup.exe` (installer) or `Rekko_0.17.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Cursor highlight (Settings → Effects) lets you choose what it shows: the circle and the
  clicks, the clicks only (nothing while the mouse rests), or the circle only.
- Its colour: six ready-made colours or any other. Right clicks stay a different colour.

## [0.16.1] - 2026-12-18

Download `Rekko_0.16.1_x64_Setup.exe` (installer) or `Rekko_0.16.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- More detail while a video is edited: the step it is on (step 2 of 4), its percent, and the
  time left. Click it to see every step, done, running and to come.

### Changed
- Stop asks first. The recording stays as it was recorded, without the edits.

## [0.16.0] - 2026-12-18

Download `Rekko_0.16.0_x64_Setup.exe` (installer) or `Rekko_0.16.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- A new Settings tab, Intro & outro (Artisan and Wizard), with a live picture of each card:
  - Intro and outro are separate switches, each with its own length.
  - The intro shows the video's title, with your name and logo; the outro says
    "Thanks for watching" or your own text.
  - Four looks: Plain, Bold (with an accent bar), Gradient, and Video, which blurs your first
    and last picture behind the text.
  - Five ways for the text to come in: Rise, Fade, Zoom, Slide and Typewriter.
  - Background and accent colours, logo size (small, medium, large), logo above or left.
  - A red Subscribe button on the outro.
  - Room for YouTube's end screen: a 20 s outro with the text on the left.
  - Music under the intro and outro (MP3, M4A, WAV…), with its volume; it fades in and out
    and never plays under your voice.
- Subtitle files (Wizard): .srt files saved next to the video, in the language spoken,
  in English, or both, with the subtitles in the video on or off. Files are named like
  `Video.fr.srt` and `Video.en.srt` so YouTube and players know the language.
- A screenshot taken with Rekko is also copied: paste it as a picture in a chat or a document,
  as a file in a folder, or as its path where only text goes.

### Changed
- Settings saved before 0.16 with the intro on keep both cards.
- Stop now stops the editing at once, also while the words are being heard.

### Fixed
- Edited videos could lose their last seconds (picture and sound) when they were saved.

## [0.15.1] - 2026-12-18

Download `Rekko_0.15.1_x64_Setup.exe` (installer) or `Rekko_0.15.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed
- Rekko opens as a 1024 × 576 window, 16:9, with the settings on the left and the record
  button on the right. On a screen too small for it, the window is made smaller with the same
  ratio.

## [0.15.0] - 2026-12-18

Download `Rekko_0.15.0_x64_Setup.exe` (installer) or `Rekko_0.15.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Wizard mode, for a video ready for YouTube when the recording stops. It has everything in
  Artisan, plus:
  - Subtitles in English, translated from the language spoken.
  - Cut filler words: the "um"s and "uh"s, and a word said twice in a row, are cut out.
  - Chapters by themselves: a YouTube chapter list found where the subject changes, each
    named by how it starts. Chapter marks made while recording set where chapters start.
- The word being said is shown in blue in the subtitles, like live clips, without moving the
  other words.
- Custom words for subtitles: names and terms to spell right, and fixes written as
  "heard = written" for a word that keeps coming out wrong.
- A note under the zoom level at 3× that says what it costs and when it is worth it.

### Changed
- Subtitles are more precise: a larger speech model (about 190 MB, downloaded once), a wider
  search for each sentence, cleaner sound for the model and exact timing for every word.
- Auto zoom is calmer. It zooms when you type for a while or click several times in one place.
  A single click, a double click or clicks spread over the screen no longer zoom, zooms stay at
  least 4 seconds apart, and there are 4 at most in a minute.
- Rekko opens as a medium square window, 700 × 700, with the record button on top and the
  screen, microphone, sound and camera under it. On a smaller screen the square shrinks to fit.
  The window can still be resized and maximized, and a wide window keeps the two columns.
- New defaults: videos record in Full HD (1080p) at 30 frames a second (a smaller screen stays
  at its own size). Saved settings keep their resolution.
- Reset all settings now gives each mode its recommended settings and keeps the mode. Artisan
  and Wizard start with auto zoom (Medium), silence removal, subtitles and the mouse halo on;
  Wizard also cuts filler words and finds chapters. Normal keeps only the essentials.
  Microphone, PC sound and camera stay off at every launch.

## [0.14.1] - 2026-12-18

Download `Rekko_0.14.1_x64_Setup.exe` (installer) or `Rekko_0.14.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed
- The Settings mode (Normal, Artisan, Wizard soon) moved to a small button next to Reset at the
  top of Settings. It opens a short menu of the three modes and applies to all of Settings,
  so it no longer looks like a setting of one page.

## [0.14.0] - 2026-12-18

Download `Rekko_0.14.0_x64_Setup.exe` (installer) or `Rekko_0.14.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Settings has two modes. Normal shows the essentials. Artisan adds every helper that makes
  recording and editing easier: the Effects and Editing tabs, camera background and their
  shortcuts. Wizard is shown as coming soon. Helpers you turned on before keep working:
  those settings open in Artisan. In Normal, the Artisan helpers are paused, not lost.
- Record a new video while earlier ones are still being edited. Every edit in progress is
  listed with its own progress bar and its own Stop button, also while recording.
- A popup with a suggested fix when settings get in each other's way: the mouse halo with
  the mouse not recorded, Blur or Silhouette with 4K, 2K or 60 fps, and 4K or 2K at 60 fps
  on the processor encoder.
- When subtitles, silence removal or redo last sentence is on and the microphone is off,
  pressing record offers to turn the microphone on first.

### Changed
- Updates never interrupt a recording or an edit. A new version downloads in the background
  and installs, then Rekko restarts, only once no recording or editing is in progress.

## [0.13.0] - 2026-12-17

Download `Rekko_0.13.0_x64_Setup.exe` (installer) or `Rekko_0.13.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- Settings → Editing: the zoom level is now a slider from 1.25× to 3×, with Light, Medium,
  Strong and Max marks.
- Library: the folder button next to Select opens a menu to open the Videos, Audio or
  Images folder.

### Changed
- Auto zoom is smarter: it zooms only as much as keeps the whole area of action in view,
  groups nearby clicks and typing, follows the mouse, skips quick navigation clicks, zooms
  out early when you move on and steps back a little on long mouse trips.
- Camera Silhouette shows more of the camera around the person, with soft side and bottom
  edges instead of square corners.
- Resolutions are named 4K (2160p), 2K (1440p), Full HD (1080p) and HD (720p).
- A softer ending: with the intro and outro on, the picture dims slowly over 5 s after your
  last word, the sound fades with it, and the outro card fades in and out gently.

## [0.12.0] - 2026-12-17

Download `Rekko_0.12.0_x64_Setup.exe` (installer) or `Rekko_0.12.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added
- **Camera background** (Settings → Camera) is now one choice: Off, Blur, or **Silhouette**.
  Silhouette removes the background: only you appear on the screen, in a portrait frame with a
  straight bottom instead of the circle. Off by default.
- **Sound quality** in kbps (128, 192, 256 or 320; 192 by default). MP4 and M4A sound stops at
  192 kbps, the most Windows' AAC encoder takes; MP3 uses the full rate.
- **Video quality**: Good, High (default) or Maximum, and an exact bitrate in kbps for advanced use.
- **Wide windows**: Rekko can be maximized. The home screen puts the inputs beside a large record
  button, Settings shows its tabs as a side list, and Recordings fill the width as cards.

### Changed
- Settings redesigned: one compact line per setting with an icon, details in tooltips.
- The theme moved to Settings → About and follows Windows by default.
- The two bottom-left buttons on the home screen are one **Recordings** button.
- No more underlined buttons; the level line under Microphone and System sound only shows when
  they are on.
- **Remove silences** is gentler: only pauses of 1.5 s or more where you neither speak nor move
  the mouse are cut, at least 2 s apart, with a short dissolve and audio fade at each cut. Auto
  zoom stays steady across cuts instead of jumping.

### Fixed
- The notes window could freeze Rekko and wouldn't close.
- Rekko showed "Not Responding" while editing a video; editing now runs at a lower priority.
- The Camera row on the home screen could be cut off in a short window.

## [0.11.0] - 2026-12-17

Download `Rekko_0.11.0_x64_Setup.exe` (installer) or `Rekko_0.11.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

Every new feature is off until you turn it on in Settings, and each has its own switch.

### Added
- **During the recording** (Settings → Effects):
  - **Highlighted cursor:** a soft halo around the pointer and a ripple on each click.
  - **Keystrokes:** the shortcuts you press show at the bottom of the video.
  - **Drawing:** a hotkey turns on a pen, circle and arrow layer over the screen.
  - **Layouts:** a hotkey switches between screen, camera and side by side while you record.
  - **Chapters:** a hotkey marks a chapter; Rekko writes a YouTube chapter list next to the video.
  - **Redo last sentence:** press its hotkey and say the sentence again; the first try is cut
    out after the recording.
  - **Notes window:** a window for your notes that the recording doesn't show.
- **After the recording** (Settings → Editing), with progress on the take and a Stop button:
  - **Automatic zoom** on clicks and typing, at 1.5×, 2× or 2.5×.
  - **Remove silences:** pauses longer than a second are cut short.
  - **Automatic subtitles** burned into the video, in 14 languages or detected. The speech
    model (about 150 MB) downloads the first time you turn them on.
  - **Intro and outro** with your logo and name.
  - **Shorts copy:** a vertical 9:16 version that follows the mouse.
- **Camera background blur** (Settings → Camera).
- **Light and dark theme**, or the same as Windows, with a toggle next to Settings.
- Seven hotkeys in Settings → Shortcuts; a hotkey stays off while its feature is off.

### Changed
- Microphone, system sound and camera are off every time Rekko starts.
- The original recording is kept as it was if editing fails or you stop it.

## [0.10.3] - 2026-12-17

### Fixed

- Microphone arrays that send one capsule in opposite phase (common on
  laptops) no longer cancel themselves out: the level showed no wave and the
  recording was nearly silent, while other apps recorded fine. Rekko now
  follows how the channels relate, flips the inverted one and leaves out
  channels that carry nothing. The log notes each channel's level and
  polarity a few seconds after the microphone opens.

## [0.10.2] - 2026-12-17

Download `Rekko_0.10.2_x64_Setup.exe` (installer) or `Rekko_0.10.2_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed
- **Silent microphone:** when the microphone sends only silence (muted by its key, its volume
  or Windows privacy settings) or nothing at all, its row now says so in place of staying blank,
  with what to check on hover. Rekko opens a silent microphone again once, in case it was stuck.
- **Microphone errors:** a microphone that can't be opened shows why on its row.
- A microphone that is still starting no longer counts as ready after a short silence, so
  "Starting…" stays until it really captures (at most 4 s).

## [0.10.1] - 2026-12-17

Download `Rekko_0.10.1_x64_Setup.exe` (installer) or `Rekko_0.10.1_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed
- **Microphone start:** the microphone stays open from the moment you turn it on, and the
  recording takes it over instead of opening it again, so recordings no longer begin with a
  second or two of silence. A recording also waits until the microphone really captures.

### Added
- **Microphone loading:** while a microphone you just turned on is starting, its row shows
  "Starting…" and the record button and Alt+R wait for it. With the microphone off, nothing waits.

## [0.10.0] - 2026-12-16

Download `Rekko_0.10.0_x64_Setup.exe` (installer) or `Rekko_0.10.0_x64_portable.zip` (unzip and
run `Rekko.exe`, no installation). Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Installer.** `Rekko_<version>_x64_Setup.exe` is now a real installer. It installs Rekko for
  your Windows account, adds it to the Start menu, puts a Rekko icon on the desktop, and adds an
  uninstaller (Windows Settings → Apps).
- **Updates from inside Rekko.** When a new version is out, a "Rekko X is available" notice shows
  with an Install button. Rekko downloads it, installs it and starts again: an installed copy runs
  the new installer, a portable copy replaces its own `Rekko.exe`. Never during a recording.
- **Settings → About → Updates:** see your version, check for updates and install the new one.
  "Install updates automatically" (off by default) installs new versions on their own when you
  aren't recording.

### Changed

- The portable zip is unchanged: unzip it anywhere and run `Rekko.exe`. It now updates itself
  too.

## [0.9.3] - 2026-12-16

Download `Rekko_0.9.3_x64.exe` (single file) or `Rekko_0.9.3_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed

- Start over now shows the countdown again before the new recording starts, the same way as the
  record button. With the countdown off, it starts over at once as before.

## [0.9.2] - 2026-12-16

Download `Rekko_0.9.2_x64.exe` (single file) or `Rekko_0.9.2_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Changed

- The countdown now shows big numbers in the middle of the screen being recorded, and dims that
  screen a little while it counts, like other screen recorders. The numbers and the dimming are
  never in the recording.
- The countdown is 3 seconds by default. If you turned it on in 0.9.0, your choice is kept.

### Fixed

- Recording now starts exactly when the countdown reaches zero. Rekko gets the capture, encoder
  and audio ready before counting down, instead of after, which used to add 2 to 3 seconds.

## [0.9.1] - 2026-12-16

Download `Rekko_0.9.1_x64.exe` (single file) or `Rekko_0.9.1_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed

- Turning the camera on no longer shows the beta notice as a banner that pushed the source and
  audio rows into a smaller area. It now appears in a popup with an OK button, and nothing else
  on the window moves.

## [0.9.0] - 2026-12-16

Download `Rekko_0.9.0_x64.exe` (single file) or `Rekko_0.9.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Countdown before recording** (Settings → Recording): off, 3, 5 or 10 seconds. The record
  button shows the seconds left; click it again, press the record shortcut or press Esc to cancel.
  Off by default.
- **Delete without asking** (Settings → Save to): deleted recordings and screenshots go straight
  to the Recycle Bin, with no question first. Off by default.

## [0.8.0] - 2026-12-16

Download `Rekko_0.8.0_x64.exe` (single file) or `Rekko_0.8.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Move the camera circle.** Drag it with the mouse anywhere on what you're recording, before or
  during a recording; the video follows. It always stays fully inside, and Rekko remembers the
  spot next time. Picking a corner in Settings → Camera puts it back in that corner. Clicks
  around the circle still go to the app below.
- The camera switch has a **Beta** tag, and turning the camera on says that it is in beta and
  may reduce video smoothness.

### Changed

- **Microphone enhancement is off by default** (Settings → Audio). Settings saved by an earlier
  version keep their value.

## [0.7.0] - 2026-12-14

Download `Rekko_0.7.0_x64.exe` (single file) or `Rekko_0.7.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Update check.** At launch Rekko asks GitHub for its newest release and, when there is a newer
  one, offers to download it. Settings → About → the download button checks on demand.

## [0.6.0] - 2026-12-13

Download `Rekko_0.6.0_x64.exe` (single file) or `Rekko_0.6.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Choose the file format.** Settings → Recording → **Video format**: MP4 (H.264, default),
  MP4 (HEVC, about half the size) or WMV. Settings → Audio → **Audio-only format**: M4A (AAC,
  default), MP3, WAV, FLAC or WMA. Everything is written by Windows' own encoders, so nothing
  extra is installed. Rekko checks each format once at launch; one this PC can't write (for
  example HEVC without a GPU encoder or the HEVC Video Extensions) is greyed out with the reason,
  and a recording falls back to MP4 or M4A. Only MP4 and M4A stay playable if the app stops in
  the middle of a recording.
- **Reset all settings** (the round arrow at the top of Settings) puts every setting back to its
  default, after asking once. Save folders go back to `Videos\Rekko`, `Music\Rekko` and
  `Pictures\Rekko`; recordings are kept.
- The recordings list shows WMV, MP3, WAV, FLAC and WMA files too.

### Changed

- No more underline on the screen picker after a click, or on recording names when the pointer
  is over them. Hover highlights stay; the screen picker shows a focus ring only when reached
  with the keyboard.

## [0.5.2] - 2026-12-13

Download `Rekko_0.5.2_x64.exe` (single file) or `Rekko_0.5.2_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed

- **Videos recorded with the camera on no longer stutter.** To keep the camera bubble moving on a
  still screen, Rekko repeated the last picture as soon as one frame interval passed. While the
  screen was changing, that slipped extra frames in between the captured ones, stamped ahead of
  them, so playback jerked. Repeats now fill only real gaps (a still screen) and are timed on the
  captured frames' timeline, never ahead of them. The log's 5-second line now also counts
  `adjusted` frames, which stays at 0 when timing is right.

### Changed

- The **Recordings** button moved to the left of the footer, before the save folder, so the
  footer has two buttons on each side.

## [0.5.1] - 2026-12-13

Download `Rekko_0.5.1_x64.exe` (single file) or `Rekko_0.5.1_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Fixed

- **Select area works again**, for recording and for screenshots. Every screen dims and you drag
  out the area with the mouse; the selected part shows at full brightness with a red border and
  its size. Release to confirm, Esc or right-click to cancel. The overlay is now a native window
  on each screen, so it shows at once instead of waiting for a second web page to load, and you
  can select on any screen.

### Changed

- **Settings tabs are icons** (Recording, Audio, Camera, Shortcuts, Save to, About; the name shows
  on hover) and always fit on one line.
- **Reset** next to each shortcut is an icon button.

## [0.5.0] - 2026-12-13

Download `Rekko_0.5.0_x64.exe` (single file) or `Rekko_0.5.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Record a selected area.** **Area → Select area…** in the source list freezes the screen so you
  can drag out the part to record; it then shows as "Area 1280 × 720 on Screen 1" and can be
  picked again. While recording, a thin red outline marks the area on screen (it is not in the
  video), and the camera bubble sits in the area's corner. **Full screen** screenshots take the
  area's whole screen.
- **Resolution presets** (Settings → Recording): Original, 2160p, 1440p, 1080p, 720p, 480p, 360p,
  240p or 144p. The width follows the source's shape and smaller sources are never scaled up.
- **Live camera bubble on screen** as soon as the camera is switched on, before and during
  recording: the same round bubble as in the video, in the same corner and size, always on top and
  click-through. It is left out of screen recordings and screenshots, so the video never shows it
  twice, and it shares one camera with the recording.

### Changed

- **Rekko starts with administrator rights**, so Windows asks for permission (UAC) at every launch.
- **Settings are shown as tabs:** Recording, Audio, Camera, Shortcuts, Save to and About.
- The in-window camera preview is gone; the on-screen bubble replaces it.
- **Reset** next to each shortcut is now a proper button, and **Show log file** is an icon button.
- The Screenshots section is gone from Settings: `Alt+P` repeats the last kind picked in the
  screenshot menu (full screen at first).
- **Quality presets replaced by resolution.** Small file / Balanced / Sharp are gone; the bitrate
  now follows the video size and frame rate at one fixed quality level (about 8 Mbps at 1080p30).
  A saved quality setting becomes Original.
- Screens wider or taller than 4096 px are scaled down to fit H.264 instead of failing to record.
- **Releases are automatic:** a new version merged into `master` is tagged and published with its
  files by GitHub Actions.

### Fixed

- **Choppy video since 0.4.0.** Sound mixing and the camera bubble drawing no longer hold up the
  video frames, and the camera preview pipeline that competed with the recording is removed. The
  log now reports captured, repeated and dropped frames every 5 seconds.

## [0.4.0] - 2026-12-13

Download `Rekko_0.4.0_x64.exe` (single file) or `Rekko_0.4.0_x64_portable.zip` (unzip and run
`Rekko.exe`). No installation needed; Windows 10 1903+ or Windows 11 (64-bit) with WebView2.

### Added

- **Select area screenshots.** The screenshot button now offers **Full screen** (or **Whole
  window**) and **Select area**: the screen freezes and you drag out the part to save. Settings →
  Screenshots chooses what `Alt+P` takes (full screen by default). Screenshots also work in
  audio-only mode (primary screen).
- **Live camera preview** as soon as the camera is switched on, before and during recording. The
  preview and the recording share one camera.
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

[0.6.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.6.0
[0.5.2]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.5.2
[0.5.1]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.5.1
[0.5.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.5.0
[0.4.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.4.0
[0.3.0]: https://github.com/toscani-tenekeu/rekko/releases/tag/v0.3.0
