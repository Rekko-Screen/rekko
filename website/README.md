# Rekko website

The site at [rekkoscreen.com](https://rekkoscreen.com): a static [Astro](https://astro.build/)
site, with no tracking and no outside requests from the visitor's browser (fonts are served
from the site).

```sh
cd website
cp .env.example .env   # SITE_URL and SITE_INDEXABLE
npm install
npm run dev            # http://localhost:4321
npm run build          # static files in dist/
```

## Staging and production

`SITE_INDEXABLE` in `.env` is the only switch:

| | `false` (staging, and the default) | `true` (production) |
| --- | --- | --- |
| `<meta name="robots">` | `noindex, nofollow, …` on every page | not set |
| `robots.txt` | `Disallow: /` | `Allow: /` and the sitemap |
| `sitemap-index.xml` | not built | built |
| Canonical, Open Graph, SoftwareApplication JSON-LD | left out | on every page |
| File names in the reserved picture spaces | shown | hidden |

The staging server also sends `X-Robots-Tag: noindex` on every response.

## Downloads

Each build reads the latest release from the GitHub API and links every file in it
(`src/lib/release.ts`). Without GitHub it falls back on the version in the app's
`package.json` and the same file names. The server rebuilds the site when a new release
comes out, so the links follow the releases without a change here.

## Pictures and videos

Put them in `public/media/` with these names. Until a file is there, the page keeps a
space of the same shape for it.

| File | Page | What it shows | Size |
| --- | --- | --- | --- |
| `hero.png` | Home, top | The Rekko window, ready to record | 2048 × 1152 |
| `area-selection.png` | Home, features | Choosing an area: the screen dims, a rectangle is dragged | 1600 × 1000 |
| `sound.png` | Home, features | Microphone and system sound with their level traces | 1600 × 1000 |
| `edited-copy.mp4` | Home, features | A recording and its edited copy (smart zoom) | 1920 × 1080 |
| `edited-copy-poster.png` | Home, features | First frame shown before the video plays (optional) | 1920 × 1080 |
| `recordings.png` | Home, features | The recordings list | 1600 × 1000 |
| `social-card.png` | Link previews (production only) | Rekko name and one line, for social networks | 1200 × 630 |

`.webp` or `.avif` work too for pictures, and `.webm` for the video. Keep the shape (the
ratio of width to height); the exact size can differ.

## Server

The site runs on host77 (`deploy/`):

- `rekko-website-deploy <name>` builds and publishes one copy when the `website/` folder,
  the changelog, the latest release or its `.env` changed. `FORCE=1` rebuilds anyway.
- `rekko-website@<name>.timer` runs it every 10 minutes, as the `rekkoweb` user.
- `/etc/rekko-website/<name>.env` holds `SITE_URL`, `SITE_INDEXABLE`, `BRANCH` and `WEBROOT`
  (examples: `staging.env.example`, `production.env.example`).
- `nginx-staging.conf` serves staging.rekkoscreen.com with `X-Robots-Tag: noindex`.

Going to production: create `/etc/rekko-website/production.env` from the example, point the
rekkoscreen.com nginx server at its `WEBROOT` (without the `X-Robots-Tag` line), and enable
`rekko-website@production.timer`.
