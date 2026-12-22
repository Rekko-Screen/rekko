// robots.txt follows SITE_INDEXABLE: staging shuts every crawler out,
// production lets them in and points to the sitemap.
import type { APIRoute } from "astro";
import { INDEXABLE } from "../lib/site.ts";

export const GET: APIRoute = ({ site }) => {
  const body = INDEXABLE
    ? `User-agent: *\nAllow: /\n\nSitemap: ${new URL("/sitemap-index.xml", site).href}\n`
    : "User-agent: *\nDisallow: /\n";
  return new Response(body, { headers: { "Content-Type": "text/plain; charset=utf-8" } });
};
