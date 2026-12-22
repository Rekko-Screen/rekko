import { defineConfig } from "astro/config";
import sitemap from "@astrojs/sitemap";
import { loadEnv } from "vite";

// The .env next to this file decides where the site lives and whether search
// engines may index it (see .env.example). Process variables win over .env.
const env = { ...loadEnv("", process.cwd(), ""), ...process.env };
const site = (env.SITE_URL || "https://staging.rekkoscreen.com").replace(/\/+$/, "");
const indexable = env.SITE_INDEXABLE === "true";

export default defineConfig({
  site,
  trailingSlash: "never",
  build: { format: "file" },
  integrations: indexable ? [sitemap()] : [],
  markdown: {
    shikiConfig: { theme: "github-dark-default" },
  },
  vite: {
    define: {
      __SITE_INDEXABLE__: JSON.stringify(indexable),
    },
    // The changelog page reads ../CHANGELOG.md from the app.
    server: { fs: { allow: [".."] } },
  },
});
