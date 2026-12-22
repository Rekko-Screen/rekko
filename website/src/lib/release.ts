// The latest release, read from GitHub once per build, and the files it holds
// for each system and processor. The file names follow the release workflow
// (.github/workflows/ci.yml and release-assets.yml in the app).
//
// When GitHub can't be reached the build still works: the version comes from
// the app's package.json and the links follow the same naming rules, without
// sizes. The deploy script rebuilds the site when a new release comes out.

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { REPO } from "./site.ts";

export type FileKind = "setup" | "msi" | "zip" | "deb" | "rpm" | "appimage" | "targz" | "dmg";

export type ReleaseFile = {
  kind: FileKind;
  /** Short name of the package type, e.g. "Installer". */
  label: string;
  /** What it is for, in one line. */
  hint: string;
  name: string;
  url: string;
  /** Bytes, when GitHub told us. */
  size?: number;
};

export type Arch = {
  id: string;
  label: string;
  /** Who should take it. */
  hint: string;
  files: ReleaseFile[];
};

export type Release = {
  version: string;
  tag: string;
  /** ISO date, when GitHub told us. */
  date?: string;
  notesUrl: string;
  fromGitHub: boolean;
  windows: Arch[];
  linux: Arch[];
  macos: Arch[];
  sources: ReleaseFile[];
  /** Every file by name, for one-off lookups. */
  byName: Map<string, ReleaseFile>;
};

type GitHubRelease = {
  tag_name: string;
  html_url: string;
  published_at: string;
  assets: { name: string; size: number; browser_download_url: string }[];
};

// Builds run from website/, the app's package.json is one folder up.
function appVersion(): string {
  return JSON.parse(readFileSync(join(process.cwd(), "..", "package.json"), "utf8")).version;
}

async function fetchLatest(): Promise<GitHubRelease | null> {
  const headers: Record<string, string> = {
    Accept: "application/vnd.github+json",
    "User-Agent": "rekko-website-build",
  };
  const token = process.env.GITHUB_TOKEN;
  if (token) headers.Authorization = `Bearer ${token}`;
  try {
    const res = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`, {
      headers,
      signal: AbortSignal.timeout(15000),
    });
    if (!res.ok) {
      console.warn(`[release] GitHub answered ${res.status}; using package.json`);
      return null;
    }
    return (await res.json()) as GitHubRelease;
  } catch (e) {
    console.warn(`[release] GitHub unreachable (${(e as Error).message}); using package.json`);
    return null;
  }
}

const WIN_KINDS: [FileKind, string, string, string][] = [
  ["setup", "Installer", "Installs for your account, with Start menu and desktop shortcuts.", "_Setup.exe"],
  ["msi", "MSI", "Installs for every user of the PC, works with deployment tools.", ".msi"],
  ["zip", "Portable", "Unzip anywhere and run Rekko.exe. Nothing is installed.", "_portable.zip"],
];

const LINUX_KINDS: [FileKind, string, string, string][] = [
  ["deb", ".deb", "Debian, Ubuntu, Mint, Pop!_OS and others.", ".deb"],
  ["rpm", ".rpm", "Fedora, openSUSE and others.", ".rpm"],
  ["appimage", "AppImage", "Any distribution: make it executable and run it.", ".AppImage"],
  ["targz", "Portable", "Unpack anywhere and run Rekko/rekko.", "_portable.tar.gz"],
];

let cached: Promise<Release> | undefined;

export function getRelease(): Promise<Release> {
  cached ??= build();
  return cached;
}

async function build(): Promise<Release> {
  const gh = await fetchLatest();
  const version = gh ? gh.tag_name.replace(/^v/, "") : appVersion();
  const tag = gh?.tag_name ?? `v${version}`;
  const base = `https://github.com/${REPO}/releases/download/${tag}/`;
  const sizes = new Map(gh?.assets.map((a) => [a.name, a.size]) ?? []);
  const byName = new Map<string, ReleaseFile>();

  // With GitHub's list, only files that exist are shown; without it, all.
  const file = (kind: FileKind, label: string, hint: string, name: string): ReleaseFile | null => {
    if (gh && !sizes.has(name)) return null;
    const f: ReleaseFile = { kind, label, hint, name, url: base + name, size: sizes.get(name) };
    byName.set(name, f);
    return f;
  };
  const files = (list: (ReleaseFile | null)[]) => list.filter((f): f is ReleaseFile => f !== null);

  const win = (id: string, prefix: string, label: string, hint: string): Arch => ({
    id,
    label,
    hint,
    files: files(WIN_KINDS.map(([k, l, h, suffix]) => file(k, l, h, `${prefix}${suffix}`))),
  });

  const lin = (id: string, label: string, hint: string): Arch => ({
    id,
    label,
    hint,
    files: files(
      LINUX_KINDS.map(([k, l, h, suffix]) => file(k, l, h, `Rekko_${version}_linux_${id}${suffix}`)),
    ),
  });

  const release: Release = {
    version,
    tag,
    date: gh?.published_at,
    notesUrl: gh?.html_url ?? `https://github.com/${REPO}/releases/tag/${tag}`,
    fromGitHub: gh !== null,
    windows: [
      win("x64", `Rekko_${version}_x64`, "64-bit (x64)", "Most Windows PCs."),
      win("x86", `Rekko_${version}_x86`, "32-bit (x86)", "Older PCs running 32-bit Windows."),
      win("arm64", `Rekko_Windows_${version}_arm64`, "ARM64", "Windows 11 on ARM (Snapdragon and others)."),
    ],
    linux: [
      lin("x64", "x64", "Most desktop and laptop PCs."),
      lin("arm64", "ARM64", "ARM computers and boards."),
    ],
    macos: [
      {
        id: "universal",
        label: "Apple silicon and Intel",
        hint: "One app for every Mac with macOS 12.3 or newer.",
        files: files([
          file("dmg", "Disk image", "Open it and drag Rekko to Applications.", `Rekko_${version}_macos_universal.dmg`),
        ]),
      },
    ],
    sources: files([
      file(
        "targz",
        "FFmpeg sources",
        "The unchanged sources of the rekko-ffmpeg shipped on Linux and macOS.",
        `Rekko_${version}_ffmpeg_sources.tar.gz`,
      ),
    ]),
    byName,
  };
  return release;
}

export function formatSize(bytes?: number): string {
  if (!bytes) return "";
  const mb = bytes / (1024 * 1024);
  return mb >= 10 ? `${Math.round(mb)} MB` : `${mb.toFixed(1)} MB`;
}

export function formatDate(iso?: string): string {
  if (!iso) return "";
  return new Date(iso).toLocaleDateString("en-US", {
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
}
