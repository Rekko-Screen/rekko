// Pictures and videos live in public/media/. A page asks for one by its base
// name; when no file with that name is there yet, the page shows a reserved
// space of the right shape instead (see components/Media.astro).

import { existsSync } from "node:fs";
import { join } from "node:path";

const DIR = join(process.cwd(), "public", "media");

/** The served path of media/<name>.<ext> for the first extension found, or null. */
export function mediaFile(name: string, exts: string[]): string | null {
  for (const ext of exts) {
    if (existsSync(join(DIR, `${name}.${ext}`))) return `/media/${name}.${ext}`;
  }
  return null;
}

export const IMAGE_EXTS = ["avif", "webp", "png", "jpg"];
export const VIDEO_EXTS = ["mp4", "webm"];
