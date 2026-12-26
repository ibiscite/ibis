import { PACKAGES, RELEASES } from "./packages.mjs";

const INVENTORY = "https://api.github.com/repos/ibiscite/ibis/releases?per_page=30";

function releaseAsset(releases, filename) {
  if (!Array.isArray(releases)) return;
  let newest = -Infinity;
  let location;
  for (const release of releases) {
    if (release?.draft !== false || typeof release.tag_name !== "string") continue;
    const { tag_name: tag, prerelease, published_at: published, assets } = release;
    const officialTag = prerelease === true ? /^nightly-\d{14}$/ : /^v\d+\.\d+\.\d+$/;
    if (typeof prerelease !== "boolean" || !officialTag.test(tag) || !Array.isArray(assets)) continue;
    const date = typeof published === "string" ? Date.parse(published) : NaN;
    if (!Number.isFinite(date) || date <= newest) continue;
    const url = `${RELEASES}/download/${tag}/${filename}`;
    if (assets.some(asset => asset?.name === filename && asset.state === "uploaded" &&
        Number.isSafeInteger(asset.size) && asset.size > 0 && asset.browser_download_url === url)) {
      newest = date;
      location = url;
    }
  }
  return location;
}

async function download(filename) {
  try {
    const response = await fetch(INVENTORY, {
      headers: { Accept: "application/vnd.github+json", "User-Agent": "ibis-website" },
      redirect: "manual", // Cloudflare throws for "error"; a redirect is not `ok`.
      signal: AbortSignal.timeout(4000),
      cf: { cacheEverything: true, cacheTtlByStatus: { "200": 300, "201-599": -1 } },
    });
    if (response.ok) return releaseAsset(await response.json(), filename);
  } catch {
    // The Get page names the file to look for if discovery fails.
  }
}

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    const platform = /^\/download\/([^/]+)\/?$/.exec(pathname)?.[1];
    const filename = PACKAGES.get(platform);
    if (!filename || !["GET", "HEAD"].includes(request.method)) return env.ASSETS.fetch(request);
    const location = await download(filename);
    return new Response(null, {
      status: 302,
      headers: {
        Location: location ?? `/get/#download-${platform}`,
        "Cache-Control": location ? "public, max-age=60" : "no-store",
        "Referrer-Policy": "strict-origin-when-cross-origin",
        "X-Robots-Tag": "noindex",
      },
    });
  },
};
