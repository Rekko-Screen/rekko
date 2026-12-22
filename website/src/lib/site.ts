// Site-wide constants. Whether search engines may index the site comes from
// SITE_INDEXABLE in .env, read once in astro.config.mjs.

declare const __SITE_INDEXABLE__: boolean;

export const INDEXABLE: boolean = __SITE_INDEXABLE__;

export const REPO = "toscani-tenekeu/rekko";
export const GITHUB = `https://github.com/${REPO}`;

export const links = {
  github: GITHUB,
  releases: `${GITHUB}/releases`,
  latest: `${GITHUB}/releases/latest`,
  issues: `${GITHUB}/issues`,
  newIssue: `${GITHUB}/issues/new`,
  security: `${GITHUB}/security`,
  license: `${GITHUB}/blob/master/LICENSE`,
  contributing: `${GITHUB}/blob/master/CONTRIBUTING.md`,
  codeLayout: `${GITHUB}/blob/master/CONTRIBUTING.md#code-layout`,
  codeOfConduct: `${GITHUB}/blob/master/CODE_OF_CONDUCT.md`,
  securityPolicy: `${GITHUB}/blob/master/SECURITY.md`,
  buildFfmpeg: `${GITHUB}/blob/master/tools/build-ffmpeg.sh`,
  windowsCapture: `${GITHUB}/tree/master/src-tauri/vendor/windows-capture`,
  modelNotice: `${GITHUB}/blob/master/src-tauri/models/NOTICE.md`,
};

export const nav = [
  { href: "/#features", label: "Features" },
  { href: "/download", label: "Download" },
  { href: "/changelog", label: "Changelog" },
  { href: "/help", label: "Help" },
  { href: "/source", label: "Source" },
];
