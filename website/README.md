# Ibis website

## Build

From the repository root, with Node 22.13 or newer:

```sh
node website/build.mjs
python3 -m http.server 8097 --bind 127.0.0.1 --directory website/dist
```

The build copies the shared app tokens and allowlisted brand
exports into `website/dist`. It also generates `picker-tokens.css` from that
same file, replacing only `:root` with the picture's `[data-app-tokens]` scope.
Every declaration and conditional stays in order, including dark, contrast and
notice rules; the page's prose colours cannot override the app pictures.
There is no maintained second palette. Check with
`node --test scripts/website*.test.mjs`.

The assistant section of [GUIDE.md](../GUIDE.md#connect-assistants) supplies `/setup` and `/setup.md`. The build
publishes identical Markdown at both paths, resolving relative links to the
GitHub repository while preserving anchors. `llms.txt` indexes the setup guide,
CLI and MCP contract, privacy policy, and official name and logo policy.

Browser checks in `scripts/website-controls.test.mjs` use an existing Playwright
runtime when `IBIS_PLAYWRIGHT_MODULE` is set. `IBIS_CHROMIUM_EXECUTABLE` can select
an existing browser. They serve build files through request interception; no local
server or network access is needed.

## Publish

Use Cloudflare Workers static assets with its Git integration, on the free plan.
Connect `ibiscite/ibis`, production branch `main`, root directory the repository
root, build command `node website/build.mjs`, deploy command
`npx wrangler deploy`. `wrangler.jsonc` sets the output to `website/dist`.
A small Worker, `worker.mjs`, runs only for `/download/*`: `/download/mac`
reads the Mac update feed and redirects to that release's disk image, or to
the Nightly release page if the feed is missing or odd. Use Node 22.13 or newer in the build environment.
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
request statistics for interest; the website is intended to remain free of
analytics scripts. See the configuration discrepancy below. No visitor
cookies, cross-site identifiers or new app data flows are introduced by the
website build.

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
   Clips live in `shots/` as short H.264 MP4s with a WebP poster, named
   `NAME-light` and `NAME-dark`; mark a light-only clip `data-themes="light"`.
   Clips are for host apps such as Word and Overleaf, which the site cannot draw.
   Everything Ibis itself draws is a story instead: the picker, live, replaying
   real captured output from `content/stories.json` (keep strings exactly as
   captured). The build renders each step as a finished picture in one grid cell,
   so the panel keeps its tallest height and the page works without a script.
   Clips and stories share one player: they play once when half visible, rest on
   the last state, pause offscreen, and show the end state with a Play button under
   reduced motion.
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
job (`@find` to `@mac`), then what comes next and what Ibis leaves to other
tools. Each claim matches the docs it links to; when a feature ships or
changes, update its row in the same PR. Home links its integration rows to
these anchors.

`content/terminal.txt` contains real plain-output CLI transcripts using
`fixtures/website/references.bib`. Successful output is stdout; refusals are stderr.
`fixtures/website/sample.bib` is a different file: the invented sample library
the native apps bundle for practice and their tests.
`content/writing-apps.json` holds the four real citation outputs in the writing
example. The CLI regression test runs the transcript commands and verifies these
outputs against that fixture, so an output change requires updating the site:

```sh
CARGO_TARGET_DIR=target cargo test -p ibis --locked --test website_transcripts
```

The typed-search example is a fixed input and its real APA result, not another
parser. `DEFAULT_PICKER_SHORTCUT` in `website/shared/keys.ts` supplies setup
shortcuts and the demo. No inline scripts or styles are published.
