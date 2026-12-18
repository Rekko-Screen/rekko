import { type Prefs, editsAfterRecording } from "./model.ts";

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
];

/** Warnings that the change from `before` to `after` just caused (not ones
 *  that were already there). */
export function adviceFor(before: Prefs, after: Prefs): Advice[] {
  return RULES.filter((r) => r.when(after) && !r.when(before)).map((r) => ({ id: r.id, ...r.advice(after) }));
}

/** Features that use the microphone and do nothing without it: the redo
 *  shortcut, and the Studio steps when Studio edits right after recording. */
export function needsMic(p: Prefs): string[] {
  const out: string[] = [];
  if (p.redo) out.push("redo last sentence");
  if (!editsAfterRecording(p)) return out;
  if (p.subtitles) out.push("subtitles");
  if (p.removeSilences) out.push("silence removal");
  if (p.cutFillers) out.push("cutting filler words");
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
