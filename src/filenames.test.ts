// Windows ignores case in file names: two files whose names differ only in
// case (or only in extension, for modules imported without one) collide there.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";

function clashes(dir: string): string[] {
  const seen = new Map<string, string>();
  const out: string[] = [];
  for (const name of readdirSync(dir)) {
    const key = name.replace(/\.[^.]+$/, "").toLowerCase();
    const prev = seen.get(key);
    if (prev && prev !== name && prev.replace(/\.[^.]+$/, "") !== name.replace(/\.[^.]+$/, "")) out.push(`${dir}/${prev} ↔ ${name}`);
    else if (!prev) seen.set(key, name);
  }
  return out;
}

test("no source files differ only in letter case", () => {
  assert.deepEqual([...clashes("src"), ...clashes("src-tauri/src")], []);
});
