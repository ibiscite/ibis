// Serves the site's static files and one route: /download/mac sends the
// visitor to the newest Mac disk image named by the Mac update feed.
const FEED = "https://raw.githubusercontent.com/ibiscite/ibis/updates/nightly/appcast-arm64.xml";
const RELEASES = "https://github.com/ibiscite/ibis/releases/download/";
const FALLBACK = "https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true";
const DMG = "Ibis-macOS-Apple-silicon.dmg";

export function dmgFromFeed(xml) {
  const tag = /<enclosure\b[^>]*\burl="https:\/\/github\.com\/ibiscite\/ibis\/releases\/download\/(nightly-\d{14})\//.exec(xml)?.[1];
  return tag ? `${RELEASES}${tag}/${DMG}` : FALLBACK;
}

export async function macDownload(load = fetch) {
  try {
    const response = await load(FEED, { cf: { cacheTtl: 300, cacheEverything: true } });
    return response.ok ? dmgFromFeed(await response.text()) : FALLBACK;
  } catch {
    return FALLBACK;
  }
}

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    if (pathname === "/download/mac" || pathname === "/download/mac/") {
      return new Response(null, { status: 302, headers: { Location: await macDownload(), "Cache-Control": "public, max-age=300" } });
    }
    return env.ASSETS.fetch(request);
  }
};
