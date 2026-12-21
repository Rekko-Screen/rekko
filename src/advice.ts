import { type Prefs, cleansVoice, cutsDeadTime, editsAfterRecording, fullSizeZoom, lowQuality, qualityLabel, resolutionLabel } from "./model.ts";

/** A warning about settings that get in each other's way, with a way out. */
export type Advice = {
  id: string;
  title: string;
  body: string;
  /** The suggested change and its button. */
  fix: { label: string; changes: Partial<Prefs> };
  /** The button that keeps things as they are. */
  keep: string;
};

const big = (p: Prefs) => p.resolution === "2160" || p.resolution === "1440";
const sizeName = (p: Prefs) => (p.resolution === "2160" ? "4K" : "2K");

type Rule = { id: string; when: (p: Prefs) => boolean; advice: (p: Prefs) => Omit<Advice, "id"> };

const RULES: Rule[] = [
  {
    id: "halo-without-mouse",
    when: (p) => p.cursorHighlight && !p.cursor,
    advice: () => ({
      title: "The mouse halo needs the mouse",
      body: "The mouse isn't recorded, so its halo and click ripples won't show in the video.",
      fix: { label: "Record the mouse", changes: { cursor: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "camera-background-heavy",
    when: (p) => p.cameraBackground !== "off" && (p.fps >= 60 || big(p)),
    advice: (p) => {
      const what = p.fps >= 60 && big(p) ? `${sizeName(p)} at 60 fps` : p.fps >= 60 ? "60 fps" : sizeName(p);
      const bg = p.cameraBackground === "blur" ? "Background blur" : "Silhouette";
      return {
        title: `${bg} with ${what} may not stay smooth`,
        body: `${bg} works on every camera picture. Together with ${what}, the video can lose smoothness on many PCs. 30 fps keeps it smooth.`,
        fix: p.fps >= 60 ? { label: "Record at 30 fps", changes: { fps: 30 } } : { label: "Record in Full HD", changes: { resolution: "1080" } },
        keep: "Keep both",
      };
    },
  },
  {
    id: "processor-heavy",
    when: (p) => p.encoder === "cpu" && p.fps >= 60 && big(p),
    advice: (p) => ({
      title: `${sizeName(p)} at 60 fps on the processor may stutter`,
      body: `The encoder is set to the processor (CPU). ${sizeName(p)} at 60 fps asks a lot of it, and the video can skip frames. The graphics card (Auto) or 30 fps keeps it smooth.`,
      fix: { label: "Use Auto", changes: { encoder: "auto" } },
      keep: "Keep it",
    }),
  },
  {
    id: "smooth60-already",
    when: (p) => p.smooth60 && p.fps >= 60,
    advice: () => ({
      title: "Your recordings are already 60 fps",
      body: "Recording at 60 fps already makes the edited copy 60 fps, so 60 fps edited copy changes nothing now. Turn it back on if you go back to 30 fps.",
      fix: { label: "Turn it off", changes: { smooth60: false } },
      keep: "Leave it on",
    }),
  },
  {
    id: "smooth60-low-fps",
    when: (p) => p.smooth60 && p.fps <= 15,
    advice: () => ({
      title: "A 15 fps recording stays jerky at 60 fps",
      body: "The edited copy shows each of the 15 recorded pictures four times: the zoom and the cursor glide, but the screen itself still moves in steps. Recording at 30 fps looks smoother.",
      fix: { label: "Record at 30 fps", changes: { fps: 30 } },
      keep: "Keep 15 fps",
    }),
  },
  {
    id: "smooth60-heavy",
    when: (p) => p.smooth60 && big(p),
    advice: (p) => ({
      title: `A 60 fps copy of ${sizeName(p)} takes a long time`,
      body: `The edited copy of a ${sizeName(p)} recording at 60 frames a second can take several times as long as the recording to make, and the file is large.`,
      fix: { label: "Turn off 60 fps", changes: { smooth60: false } },
      keep: "Keep it",
    }),
  },
  {
    id: "smooth-cursor-no-mouse",
    when: (p) => p.smoothCursor && !p.cursor,
    advice: () => ({
      title: "The smooth cursor needs the mouse",
      body: "Mouse pointer is off in Recording, so there is no pointer to draw back into the edited copy.",
      fix: { label: "Record the mouse", changes: { cursor: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "smooth-cursor-recording",
    when: (p) => p.smoothCursor && p.cursor,
    advice: () => ({
      title: "The recording itself won't show the mouse",
      body: "With the smooth cursor, the pointer is left out of the recording and drawn back only into the edited copy (\u201c- Edited\u201d). Keep the edited copy, and don't stop its editing, or the video has no pointer.",
      fix: { label: "Turn it off", changes: { smoothCursor: false } },
      keep: "Keep it",
    }),
  },
  {
    id: "full-size-changes-recording",
    when: (p) => fullSizeZoom(p),
    advice: (p) => ({
      title: "Recordings will be at full size",
      body: `With Record at full size, the recording is made at your screen's own size and only the edited copy is ${resolutionLabel(p.resolution)}. The recording file is bigger and editing takes longer.`,
      fix: { label: "Turn it off", changes: { zoomFullSize: false } },
      keep: "Keep it",
    }),
  },
  {
    id: "full-size-heavy",
    when: (p) => fullSizeZoom(p) && (p.fps >= 60 || p.encoder === "cpu"),
    advice: (p) => ({
      title: p.fps >= 60 ? "Full size at 60 fps may stutter" : "Full size on the processor may stutter",
      body: p.fps >= 60
        ? "A 2K or 4K screen recorded at its own size and 60 fps asks a lot of most PCs, and the video can skip frames. 30 fps keeps it smooth."
        : "The encoder is set to the processor (CPU). A 2K or 4K screen at its own size asks a lot of it. The graphics card (Auto) keeps it smooth.",
      fix: p.fps >= 60 ? { label: "Record at 30 fps", changes: { fps: 30 } } : { label: "Use Auto", changes: { encoder: "auto" } },
      keep: "Keep it",
    }),
  },
  {
    id: "full-size-no-zoom",
    when: (p) => p.zoomFullSize && !p.smartZoom && p.mode === "screen",
    advice: () => ({
      title: "Record at full size works with Smart zoom",
      body: "Smart zoom is off, so recordings keep the resolution you chose.",
      fix: { label: "Turn on Smart zoom", changes: { smartZoom: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "strong-zoom-soft",
    when: (p) => p.smartZoom && !p.zoomSharp && p.smartZoomLevel >= 2.5,
    advice: () => ({
      title: "Strong zooms look soft without Sharper zoom",
      body: "At 2.5× and more, small text gets blurry when it is enlarged. Sharper zoom keeps it crisp.",
      fix: { label: "Turn on Sharper zoom", changes: { zoomSharp: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "zoom-nothing-followed",
    when: (p) => p.smartZoom && !p.zoomTyping && !p.zoomClicks && !p.zoomOutput && !p.zoomHover,
    advice: () => ({
      title: "Smart zoom has nothing to follow",
      body: "Typing, Command output, Clicks in one place and Pointing with the mouse are all off, so the video never zooms.",
      fix: { label: "Follow typing", changes: { zoomTyping: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "dead-time-nothing",
    when: (p) => p.cutDeadTime && !p.cutPauses && !p.speedUpWaits,
    advice: () => ({
      title: "Cut dead time has nothing to do",
      body: "Silent pauses and Speed up waits are both off, so nothing is cut.",
      fix: { label: "Cut silent pauses", changes: { cutPauses: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "dead-time-no-mic",
    when: (p) => cutsDeadTime(p) && !p.mic && p.mode === "screen",
    advice: () => ({
      title: "Without the microphone, dead time comes from the screen alone",
      body: "Rekko can't hear when you speak, so every still moment of 1.5 s or more is cut and every wait is sped up, even where you would be talking.",
      fix: { label: "Turn on the microphone", changes: { mic: true } },
      keep: "Keep it this way",
    }),
  },
  {
    id: "screen-tuned-format",
    when: (p) => p.screenTuned && p.videoFormat === "wmv",
    advice: () => ({
      title: "Tuned for screens works with MP4 only",
      body: "The WMV format uses another encoder, so its videos are made as before.",
      fix: { label: "Record in MP4", changes: { videoFormat: "mp4" } },
      keep: "Keep WMV",
    }),
  },
  {
    id: "gpu-convert-scaled",
    when: (p) => p.gpuConvert && p.resolution !== "original" && !fullSizeZoom(p),
    advice: (p) => ({
      title: "Text can look a little softer when the card scales it",
      body: `The graphics card makes the picture ${resolutionLabel(p.resolution)} with its own filter, which keeps less of very small text than the processor's. At Original size nothing is scaled.`,
      fix: { label: "Record at Original size", changes: { resolution: "original" } },
      keep: "Keep it",
    }),
  },
  {
    id: "steady-voice-raises-noise",
    when: (p) => p.steadyVoice && p.steadyStrength !== "strong" && !p.noiseRemoval && p.mic,
    advice: () => ({
      title: "A steady voice also raises the room noise",
      body: "When your voice is raised, the noise behind it (a fan, the street, the PC) comes up with it. Remove background noise keeps it down.",
      fix: { label: "Remove background noise", changes: { noiseRemoval: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "voice-cleaned-twice",
    when: (p) => cleansVoice(p) && p.cleanVoice,
    advice: () => ({
      title: "Your voice would be cleaned twice",
      body: "Clean voice (in Rekko Editor) cleans the voice again after the recording. On a voice already cleaned while recording, it can sound flat and the pauses too quiet.",
      fix: { label: "Turn off Clean voice", changes: { cleanVoice: false } },
      keep: "Keep both",
    }),
  },
  {
    id: "strong-noise-music",
    when: (p) => p.noiseRemoval && p.noiseStrength === "strong" && p.mic,
    advice: () => ({
      title: "Strong noise removal keeps only speech",
      body: "Music, an instrument or a sound you make on purpose near the microphone can be removed too, and a soft voice can sound a little metallic. Medium keeps a trace of the room and sounds more natural.",
      fix: { label: "Use Medium", changes: { noiseStrength: "medium" } },
      keep: "Keep Strong",
    }),
  },
  {
    id: "strong-steady-breaths",
    when: (p) => p.steadyVoice && p.steadyStrength === "strong" && !p.noiseRemoval && p.mic,
    advice: () => ({
      title: "Strong steady volume brings up breaths and clicks",
      body: "It raises a soft voice by up to 22 dB, and everything around it comes up too. With Remove background noise on, the pauses stay quiet.",
      fix: { label: "Remove background noise", changes: { noiseRemoval: true } },
      keep: "Leave it",
    }),
  },
  {
    id: "low-quality-zoom",
    when: (p) => p.mode === "screen" && p.videoKbps === 0 && p.smartZoom && (p.videoQuality === "lowest" || (p.videoQuality === "low" && p.smartZoomLevel >= 2)),
    advice: (p) => ({
      title: `Smart zoom makes ${qualityLabel(p.videoQuality)} look blurry`,
      body: `Smart zoom enlarges parts of the recording, so the soft text and blocks of ${qualityLabel(p.videoQuality)} get bigger too. The edited copy can't be sharper than the recording it's made from. Good keeps zoomed text readable.`,
      fix: { label: "Use Good", changes: { videoQuality: "good" } },
      keep: `Keep ${qualityLabel(p.videoQuality)}`,
    }),
  },
  {
    id: "low-quality-big",
    when: (p) => p.mode === "screen" && p.videoKbps === 0 && lowQuality(p.videoQuality) && big(p),
    advice: (p) => ({
      title: `${sizeName(p)} at ${qualityLabel(p.videoQuality)} looks no sharper than Full HD`,
      body: `${qualityLabel(p.videoQuality)} spreads few bits over the ${sizeName(p)} picture, so it ends up soft while the file stays large. Full HD at the same quality looks about as sharp and is lighter for the PC.`,
      fix: { label: "Record in Full HD", changes: { resolution: "1080" } },
      keep: `Keep ${sizeName(p)}`,
    }),
  },
];

/** Warnings that the change from `before` to `after` just caused (not ones
 *  that were already there). */
export function adviceFor(before: Prefs, after: Prefs): Advice[] {
  return RULES.filter((r) => r.when(after) && !r.when(before)).map((r) => ({ id: r.id, ...r.advice(after) }));
}

/** Features that use the microphone and do nothing without it: the Studio
 *  steps, when Studio edits right after recording. */
export function needsMic(p: Prefs): string[] {
  const out: string[] = [];
  if (!editsAfterRecording(p)) return out;
  if (p.subtitles) out.push("subtitles");
  if (p.removeSilences) out.push("silence removal");
  if (p.cutFillers) out.push("cutting filler words");
  if (p.cutRetakes) out.push("cutting retakes");
  if (p.autoChapters) out.push("chapters found by themselves");
  if (p.autoShorts) out.push("best moments as Shorts");
  if (p.youtubeText) out.push("the YouTube title and description");
  return out;
}

/** "a", "a and b", "a, b and c". */
export function listOf(items: string[]): string {
  if (items.length <= 1) return items.join("");
  return `${items.slice(0, -1).join(", ")} and ${items[items.length - 1]}`;
}
