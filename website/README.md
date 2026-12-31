# Ibis website

Follow [Giving credit](../CONTRIBUTING.md#giving-credit) for the site, including copy,
designs, images, fonts and demo code. Keep required credits in the published output.

## Build

From the repository root, with Node 22.13 or newer:

```sh
node website/build.mjs
python3 -m http.server 8097 --bind 127.0.0.1 --directory website/dist
```

The build copies the shared app tokens and allowlisted brand
exports into `website/dist`. It also generates `picker-tokens.css` from that
same file, replacing `:root` with `:where([data-app-tokens])` and preserving the
cascade order. Open `http://127.0.0.1:8097/` and check the picker demo in light
and dark themes and with increased contrast.

[Connect assistants](../docs/connect-assistants.md) supplies `/setup` and `/setup.md`. The build
publishes identical Markdown at both paths, resolving relative links to the
GitHub repository while preserving anchors. `llms.txt` indexes the setup guide,
CLI and MCP contract, privacy policy, and official name and logo policy.

## Test

Run the offline build and download tests with `node --test website/tests/*.test.mjs`.
They check the Worker with invented release data and inspect the published
headers, sitemap, canonical URLs and robots rules.

Run the picker, clipboard, download and keyboard checks in Chromium. CI uses
the same Playwright package as the editor panes. To use an installed browser,
set `CHROMIUM` to its executable path and skip the browser install.

```sh
npm install --prefix website --no-save --package-lock=false playwright-core@1.63.0
npm exec --prefix website -- playwright-core install chromium
node website/tests/browser.mjs
```

## Publish

Use Cloudflare Workers static assets with its Git integration, on the free plan.
Connect `ibiscite/ibis`, production branch `main`, root directory the repository
root, build command `node website/build.mjs`, deploy command
`npx wrangler deploy`. `wrangler.jsonc` sets the output to `website/dist`.
A small Worker, `worker.mjs`, handles `/download/mac`, `/download/windows`
and `/download/linux`. It reads GitHub's 30 recent releases and picks the
newest published numbered or Nightly release with the requested asset.
Each redirect requires an uploaded, nonempty disk image or installer
at the expected URL in the official repository. If discovery fails
or the package is missing, the Get page offers another try and names the
file to look for on GitHub Releases. The site build runs offline. Use Node
22.13 or newer in the build environment.
Cloudflare manages deployment credentials; no GitHub workflow or secrets are
needed. Installers remain on GitHub Releases.

The site is served at ibiscite.org through the Worker's custom domain, with
Always Use HTTPS on. Domain and DNS settings are the maintainer's.

`_headers` applies a self-only page CSP and revalidation to unversioned files;
it also sets `text/markdown; charset=utf-8` for both setup paths and
`text/plain; charset=utf-8` for `/llms.txt`. Workers static assets apply these
overrides to the extensionless `/setup` file and inherit the wildcard security
headers.
Brand assets cache for one hour. SVGs have a separate sandboxed policy allowing
their embedded animation styles, and workers.dev preview links send
`X-Robots-Tag: noindex`. Missing paths get `404.html` with a 404 status. Pull
requests get a preview link from Cloudflare Worker Previews (deploy command
`npx wrangler preview`, `previews` block in `wrangler.jsonc`); the workers.dev
production address stays off. No external fonts, scripts or analytics load.
Check live HTTPS, CSP, caching, missing-path 404s, downloads and both themes.
Check `/setup` and `/setup.md` return the same raw Markdown with the declared
content type and security headers, and `/llms.txt` returns the index as text.
For rollback, choose the previous reviewed deployment in Cloudflare; restore
nameservers at the registrar only if abandoning Cloudflare DNS.

References: [Git builds](https://developers.cloudflare.com/workers/ci-cd/builds/configuration/),
[static headers](https://developers.cloudflare.com/workers/static-assets/headers/).

## Search discovery and privacy

`build.mjs` generates `sitemap.xml` from the four routes in `content.mjs`;
`robots.txt` advertises it. Section anchors are not separate sitemap URLs. Do not invent
last-modified dates or include deployment-preview addresses. HTML microdata
identifies the WebSite and SoftwareApplication without executable scripts,
ratings, or a weaker CSP. It does not promise search-result enhancements.

Use Google Search Console and Bing Webmaster Tools with DNS ownership
verification and submit `https://ibiscite.org/sitemap.xml` once deployed.
Keep verification records in DNS, not account credentials in this repository.
These tools report search-engine discovery and search performance; they add no
visitor script to Ibis. A Search Console import also grants Bing access to Google
search data; independent DNS verification avoids that account link. Do not add
Google Analytics, Tag Manager or Microsoft Clarity. Use Cloudflare's hosting
request statistics for interest. The website build adds no analytics scripts,
visitor cookies or cross-site identifiers.

After publication, verify the sitemap and robots URLs return 200, the homepage
has its canonical URL and microdata, and preview deployments remain excluded
from indexing. Search engines decide when and whether to index the site.

## Interest and downloads

Once a month, use Cloudflare's domain **Analytics → Visitors** for the last
30 days. Record the date range, visits, page views and leading referring sites
in a private note; use the same view and filters each time. Exclude known
maintainer IP addresses in the dashboard when possible, but do not save or
publish addresses. Recheck exclusions when networks change. Visits and page
views are approximate: bots, testing and shared networks remain, and missing
referrers do not mean that a visit came from a particular source. Request
counts include scanners and assets and are not visits. Cloudflare's free
adaptive request datasets retain at least 31 days; other datasets can differ.

Read GitHub's aggregate installer counts for the latest numbered release and Nightly:

```sh
nightly=$(gh release list -R ibiscite/ibis --json tagName --jq '.[].tagName | select(startswith("nightly-"))')
for release in latest "tags/$nightly"; do
  gh api "repos/ibiscite/ibis/releases/$release" --jq '
    .tag_name as $tag | .assets[]
    | select(.name | test("[.](dmg|AppImage|deb|rpm)$|-setup[.]exe$|^Ibis-Windows-x64[.]zip$"))
    | [$tag, .name, .download_count] | @tsv'
done
```

Counts are cumulative per upload and include repeat downloads and testing.
Each new Nightly replaces the last, so its counter starts again. Older snapshots are archived locally.

Cloudflare Real User Measurements is disabled; the site does not use its
analytics beacon. Use the filtered domain Visitors view for approximate traffic
and keep the privacy disclosure accurate: Cloudflare's dashboard can show
client IP addresses as well as aggregate statistics.

## Design

1. One shell across four pages: a sidebar index of labels and `@key` links,
   separated from the reading column by a divider line.
2. Serif for reading, sans for UI, mono for keys, commands and code. The
   picker keeps the app's type and tokens.
3. Reserve scarlet for keys, citations and the current item.
4. Separate rows with hairlines; keep the same rhythm and 45rem reading measure
   across pages. Hover follows the sidebar: text darkens, key chips change fill
   and colour, and page arrows nudge. Rings belong only to keyboard focus.
   Download arrows drop into a drawn tray once per hover, inside a fixed icon box.
   Separate the sidebar's groups with a short end-aligned hairline, vertical in the phone bar.
5. Keep content visible: no disclosure toggles, accordions or `<details>`.
6. Hover and press motion uses the app's timings. All motion is off under
   reduced motion. All citation pills hug their text at rest. With a fine hover
   pointer, one shared cycle measures each form and eases the pill's width with
   the site's short timing; neighbours slide with it. Make room before showing
   longer text, centre it, and restore natural sizing on return or pointer leave.
7. Show real Ibis output only, with Copy on every command. Present one app,
   Ibis; say plainly what is coming instead of naming release channels.
   Examples, screenshots and clips use real, well-known published works (such
   as Watson and Crick 1953), never invented references or a private library.
   Pictures and clips come from the real app in real use, not mockups.
8. A PR that changes the app's picker updates the demo in the same PR, using
   the shared app tokens scoped by the build and `demo.css`.
9. Keep controls visually slim on touch screens; invisible hit areas provide
   their full tap height. Native selects receive pointer activation directly;
   hit-area overlays belong to buttons, never their labels. At phone width all
   six navigation keys fit, and the picker search and footer each stay on one row.
   The writer's caret follows the citation, outside it; outbound marks stay with the link's last word.
10. Focus rings indicate keyboard input, including after script-driven focus
    transfers. Pointer actions keep focus without a ring; the next keyboard action
    restores it. Search examples share the demo's field parts and tokens, and
    unmatched citations leave an empty insertion point. Follow sentences with paragraph spacing.
11. [Nothing jumps](../docs/design.md#principles): changing regions keep their size; only changed content animates, briefly, in place.

The interactive demo uses the three works in `fixtures/website/references.bib` and changes only
its own page; it never reads a visitor's library or clipboard. Search, combine,
copy, paste and close/reopen stay keyboard accessible. Without JavaScript the
picker illustration and the rest of each page remain visible.

The shared app shortcut opens the home demo from every page, leaving text entry
alone. The reading order and next-page rows come from `sections` in `content.mjs`.
Escape clears the demo search, then closes the picker; reopening keeps its choices
and citation shelf. `?` outside text entry, or Keyboard shortcuts in the footer,
opens keyboard help; Escape closes it and returns focus.
Scripts' shorthand types after three idle seconds, explains the query live, then
lands the citation after a short pause and holds it for 2.5 seconds. Its empty gloss
stays blank to keep the reserved row quiet. It pauses while hidden or under reduced
motion, and stops permanently on focus, input or Try. Draft citations are plain
scarlet monospace text, with a 600 ms insertion tint; Reduce Motion removes the tint
and shows the writer's caret steadily.

### Names
A page's label, its `@key` and its address agree: the key is the label's main word, lowercased (`Features`, `@features`, `/features/`). Labels use the words a newcomer would search for.

### Ready for other languages
- **Words live in the page templates, never in scripts.** A script that shows text reads it from a `data-` attribute next to the element. A whole sentence is one attribute, never stitched from pieces.
- **Layout uses start and end, never left and right** (`margin-inline-start`, `inset-inline-end`, `text-align: end`), so a right-to-left language mirrors the page.
- **No text in images.** Icons come from the app's icon set and always sit beside a word.
- **Translations themselves wait for the first real one:** then pages get a `locales/<lang>/` copy of `pages/` and `content/`, with the shell unchanged.

## Content

`index.html` is the shared shell; `pages/` holds the four page bodies and
`404.html` is the missing-page body in that same shell. The route list in
`content.mjs` supplies navigation and the sitemap. Download detection changes
only the home button's label; all three systems stay visible on Get.

`pages/features.html` is the plain list of what Ibis does today, grouped by
job (`@find` to `@system`), then what comes next and what Ibis leaves to other
tools. Each claim matches the docs it links to; when a feature ships or
changes, update its row in the same PR. Home links its integration rows to
these anchors.

`content/terminal.txt` and `content/writing-apps.json` supply the CLI
transcripts and writing examples. When CLI output changes, check the displayed
examples against Ibis using the bundled `fixtures/website/references.bib`.
`fixtures/website/sample.bib` is the invented library bundled by the native
apps for practice and tests.

The typed-search example is a fixed input and its real APA result, not another
parser. `DEFAULT_PICKER_SHORTCUT` in `website/shared/keys.ts` supplies setup
shortcuts and the demo. No inline scripts or styles are published.
