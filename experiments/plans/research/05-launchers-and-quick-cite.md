# 05: Launchers and quick-cite tools (Ibis's closest UX competitors)

Research date: 2026-10-19. Facts come from official store pages, READMEs, changelogs, GitHub issues and the Zotero, Hookmark and Logseq forums. Each source page was fetched as data and summarised, so treat repository statistics as approximate. Where a fact or claim could not be confirmed, it is marked **unverified**. Developers' own speed claims are marked as self-reported.

## Summary table

| Tool | Platform | Price / licence | Data source | Insertion | Output formats | Multi-cite / locator | Status (Oct 2026) |
|---|---|---|---|---|---|---|---|
| Raycast "Search Zotero" (reckoning-dev) | macOS (Raycast) | Free, MIT (raycast/extensions) | **Copies `zotero.sqlite`** and reads it with sql.js (WASM). Optional BBT CSL-JSON `lib.json`. Native Zotero 7/8 citation key since 2026-03 | Copy, or paste into frontmost app | Citation key, Pandoc key, BibTeX entry, CSL citation (~27 bundled styles) | No / no | Active (updated 2026-09-22), about 8.5k installs |
| zotero-tinycast (richarddemann) | macOS (Tinycast, Raycast) | Free, MIT | System `sqlite3` for search (works with Zotero closed). Zotero local connector for citation and BibTeX | Copy and paste | Bibliography (plain or italic), in-text citation, BibTeX, key | No / no | New in 2026 |
| zotero-raycast "Zotero Researcher" (shreyas-makes) | macOS | Free, MIT | Direct SQLite read. README says to close Zotero or avoid writes | Copy | "Various" (unspecified) | No | Small project |
| ZotHero (deanishe → giovannicoppola fork) | macOS (Alfred 5 + Powerpack) | Free, MIT (citeproc-js is AGPL). Alfred Powerpack is paid | Zotero SQLite (cached index) plus installed CSL styles. BBT for keys. **Node** for the faster citation backend | Copy (HTML+RTF on pasteboard), or auto-paste through snippet trigger | Any installed CSL style: citation or bibliography. BBT citekey | No / no | Active fork v2.6.1 (2026-06) |
| Supercharged Citation Picker (chrisgrieser) | macOS (Alfred) | Free, MIT. Alfred Powerpack is paid | **`.bib` file** (e.g. BBT auto-export) | Paste into frontmost app | Pandoc, LaTeX, MMD, Org, wikilinks, tags, bare keys, eta templates, formatted entry through Pandoc | **Yes / yes** (`[@a, p. 23; @b, p. 42]`) | v11.20.x, maintained (unverified recency) |
| ZotQuery (smargh) | macOS (Alfred) | Free | SQLite → JSON cache | Copy | CSL | No | Abandoned (2017) |
| BBT CAYW endpoint + glue scripts (AHK, AppleScript, PowerShell, TeXstudio macro, zotpicknix) | All | Free | Zotero must be running; BBT `/better-bibtex/cayw` opens Zotero's own picker | Script types or pastes the returned text | natbib, biblatex, pandoc, **typst**, mmd, scannable-cite, formatted-citation/bibliography, json, eta | **Yes / yes** (locator, prefix, suffix, suppress author in Zotero picker) | Mature. Picker window-focus bugs persist |
| Zotero Citation Picker for Windows (boan-anbo) | Windows | Free (AHK) | BBT CAYW | Types into active window or clipboard | BBT formats, Pandoc, ODF-scan | Yes (via Zotero picker) | v0.9.2, old (2019-2020) |
| zotpick-applescript (davepwsmith) | macOS | Free | BBT CAYW | Types into active app | Pandoc, MMD, scannable cite | Yes (not for MMD) | Old |
| Zotero-Obsidian-Picker-Windows | Windows 10 | Free | BBT CAYW. Launches Zotero minimised if closed | Types into Obsidian | Pandoc (editable `format=`) | Yes | Old (Zotero 5 era) |
| Cite Kitten | macOS 14+ | **$14.99**, App Store, proprietary | Zotero + BBT (setup wizard installs BBT) | Menu-bar picker (Ctrl-Opt-Space), paste | Markers, in-text, notes quotes, bibliography (APA, MLA, Chicago) through compile to Markdown → Pandoc | unverified | New (2026). Too few ratings to show |
| krunner-zotero (tran-khoa) | Linux, KDE Plasma 6 | Free, MIT | Direct read-only SQLite (per third-party article, **unverified**) | Copy citation (per article) | unverified | No | Small (15 stars) |
| Refero | macOS, Linux, Windows (terminal) | Free, MIT | Zotero local API (`:23119/api`), or Web API for writes | Clipboard (fzf picker) | BibTeX export | No | New, tiny |
| papis-rofi | Linux | GPL-3.0 | Papis library (not Zotero) | Rofi picker for papis commands | papis | No | Last release 2021-11 |
| Hookmark | macOS | Paid (price not verified) | Zotero QuickCopy plus Markdown translator (formerly zotxt) | Copies a link to the item, not a citation | Markdown link | No | Broke on Zotero 7 beta (2023), fixed by script update |
| espanso "bib-generator" | All | Free | **DBLP web API (network)** | Text expansion `:cite:query:` → BibTeX entry | BibTeX | No | Niche (CS only) |
| Flow Launcher, PowerToys Run / Command Palette, Ulauncher, Albert | Windows / Linux | n/a | **No maintained Zotero plugin found** | n/a | n/a | n/a | Gap |
| Keyboard Maestro, TextExpander | macOS | Paid | No published Zotero macro found. Users rely on Zutilo shortcuts or Quick Copy | n/a | n/a | n/a | Gap |
| "Zotero Menubar" / "Zotfinder" | n/a | n/a | **No such products found** | n/a | n/a | n/a | n/a |

Main finding: launchers on macOS (Raycast, Alfred) are well served, but **Windows and Linux have almost nothing maintained**. There are no Flow Launcher, PowerToys or Ulauncher Zotero plugins, only one small KRunner plugin, and old AutoHotkey and PowerShell scripts wrapped around BBT CAYW. A cross-platform, standalone picker is a real gap.

---

## Raycast: "Search Zotero" (reckoning-dev)

- **What it is:** The most popular Raycast Zotero extension, with about 8,537 installs, first released 2021-10-18, last changelog 2026-09-22 ([store][rc-store], [changelog][rc-cl]).
- **Data source:** Reads `~/Zotero/zotero.sqlite` by **copying it to a `.raycast` file "so it doesn't lock Zotero's database"**, then loads the copy with sql.js (WebAssembly). It can also use Better BibTeX (BBT) data: either BBT's SQLite or a BBT CSL-JSON auto-export (`~/Zotero/lib.json`). Since 2026-03-23 it reads Zotero 7/8's native Citation Key field, so BBT is no longer required for keys ([store][rc-store], [changelog][rc-cl]).
- **Search:** Fuzzy matching on title, tags, authors, DOI and collection. Abstracts and notes match only as exact contiguous text. `+` joins words into a phrase and `.tag` filters by tag. Optional collection dropdown and group libraries (⌘L), up to 100 results, and an optional "order by last opened".
- **Cache:** 10-minute default cache period, refreshed when the DB mtime changes.
- **Actions:** Open PDF (default), open in Zotero, open link; copy title, authors, DOI, Zotero URL, BibTeX key or Pandoc key; copy or **paste into frontmost app** a CSL citation (IEEE default, about 27 bundled styles) or a BibTeX entry.
- **Missing:** Multi-cite, locators, prefix and suffix. No Typst or BibLaTeX command wrapping (only Pandoc key and raw key). No bibliography of a set.
- **Complaints and bugs (concrete):**
  - Out-of-memory crashes on large libraries, fixed in July and August 2026. Matching abstracts and notes "grew the heap on every keystroke". Concurrent searches caused "a memory spike and cache corruption", fixed by serialising DB opens and making cache writes atomic ([changelog][rc-cl]).
  - Breakage on Zotero updates and BBT schema changes: "No data found" with Zotero 7 + BBT, fixed 2026-03-02 ([changelog][rc-cl]). Forum report on Zotero 7 beta + BBT in March 2024: "I can't get that to work properly", with no response on the GitHub issue at first ([forum 2024][rc-z7]). Forum report on Zotero 8.0.3, 2026-02-18: "No data found in referred sqlite db!" ([forum 2026][rc-z8]).
  - **Silent failure:** "Paste reference to app" showed a success message but pasted nothing, also for "Copy reference" (issue #32081, 2026-10-08, [issue][rc-32081]). Root cause: the success HUD was shown before the text was generated. A missing `lib.json`, CSL file or key gave an empty string, which could even **overwrite the clipboard with nothing**. The fix PR #32171 was still a draft on 2026-10-11 ([PR][rc-32171]).
  - The WASM SQLite engine hangs on "Loading…" in the Tinycast runtime ([tinycast #1056][tc-1056]).
- **Speed:** No published numbers. The OOM history suggests per-keystroke work over the whole library.

## zotero-tinycast (richarddemann) and zotero-raycast (shreyas-makes)

- **zotero-tinycast:** A fork-like extension for Tinycast and Raycast. It uses macOS's system `sqlite3` instead of WASM, says it "opens instantly, even for large libraries" (no numbers, self-reported), and **search works with Zotero closed**. Citation and BibTeX actions still need Zotero running with "Allow other applications… to communicate" enabled. Actions: copy or paste a bibliography entry (plain or with italics), in-text citation, BibTeX or key. Configurable style. MIT ([repo][tc-repo]).
- **zotero-raycast ("Zotero Researcher"):** Reads SQLite directly, "no API key required". It advises closing Zotero or avoiding active writes while using it, and notes that large libraries load slowly at first. Copy-only. MIT ([repo][zr-repo]).

## Alfred: ZotHero (deanishe, now giovannicoppola fork)

- **What it is:** "Rapidly search and cite Zotero entries from Alfred." Dean Jackson wrote the original in 2018 ([announcement][zh-forum]). The maintained fork by Giovanni Coppola is v2.6.1, with a 2026-06-23 changelog, needs Alfred 5 and is on the Alfred Gallery ([fork][zh-fork], [gallery][zh-gallery]). Alfred's Powerpack is paid (£19 in 2018, per the announcement post).
- **Data source:** Builds its own cached index from Zotero's data directory and SQLite, and reads Zotero's prefs to locate data. It uses Zotero's installed CSL styles and locales, and gets citekeys from BBT. The Gallery listing requires **BBT and Node** (Homebrew) ([gallery][zh-gallery]). v2.5 added an optional Node citation backend, "about 4× faster" (self-reported), and surfaced citation errors "instead of silently falling back to another style" ([fork][zh-fork]).
- **Keys:** `zot <query>`; `zot:[field]`; `zot ^name` (first author, ADS style, v2.6); ↩ opens in Zotero; **⌘↩ copies the citation; ⌥↩ copies the bibliography entry**; ⇧↩ opens attachments; ⌃↩ chooses a style. Search-as-you-type through an Alfred snippet trigger that **auto-pastes** (restored in v2.4). It puts **HTML + RTF** on the pasteboard so formatting survives the paste ([original][zh-orig]).
- **Weaknesses:** Mac + Alfred Powerpack only. The cache can fall out of sync ("Reload Zotero Cache") ([original][zh-orig]). It doesn't notice Zotero data-directory changes until Zotero quits, because Zotero writes prefs on exit. No multi-cite and no locators. Zotero 7 and newer BBT broke copy-citekey and auto-paste for a while (fixed in v2.4/2.4.1, 2026). Indexer errors are invisible in Alfred's debugger.
- **Predecessor ZotQuery:** SQLite → JSON cache, refreshed after each query. Abandoned in 2017 ([forum][zq]).

## Alfred: Supercharged Citation Picker (chrisgrieser)

- **What it is:** An Alfred workflow over **BibTeX files** (not Zotero directly), Alfred Gallery v11.20.11, MIT ([repo][cg-repo], [gallery][cg-gallery]).
- **Speed (self-reported):** "Considerably quicker than any other citation picker (200 milliseconds to fully reload a library with 4000 entries)." No benchmark method given.
- **Citation features:** ↩ **pastes** the citekey into any app. **Multi-cite and page numbers** (`[@a, p. 23; @b, p. 42]`). Formats: Pandoc (default), LaTeX, MMD, Org, iA Writer, wikilinks, tags, bare or bracketed keys, eta templates, and a formatted single-entry bibliography through Pandoc (APA 7 default). No locators for LaTeX, wikilinks or tags. **Typst not mentioned.**
- **Search:** citekey (`@`), tags (`#`), author, title, year, journal and collection; short queries; tab completion; **recently used entries sorted first**.
- **Extras:** Add entries by DOI or ISBN (network), delete entries, rename and file PDFs, open or create Obsidian literature notes. It notes that adding or removing entries does not work with BBT, which syncs only one way.
- **Context:** A Zotero forum user with an 11,572-item library dropped Spotlight and Alfred indexing of Zotero storage and moved to this picker plus an fzf workflow ([forum][spotlight]). The same author's earlier "Pandoc-Suite" had user complaints such as citations staying unformatted and a missing CSL path ([forum][pandoc-suite]).

## BBT "Cite as you Write" (CAYW) and the scripts built on it

- **Mechanism:** `http://127.0.0.1:23119/better-bibtex/cayw?format=…` opens **Zotero's own citation dialog** and returns the formatted text ([BBT docs][cayw]). Parameters: `probe` (returns `ready`), `clipboard`, `minimize`, `selected` (use the current Zotero selection), `select`, `texstudio`, plus per-pick locator, prefix, suffix and suppress-author. Formats: natbib, latex, cite, citep, citet, biblatex, mmd, pandoc, asciidoctor-bibtex, **typst**, jupyter, scannable-cite, formatted-citation, formatted-bibliography, translate, json, eta.
- **Limits from the docs:** MMD and the `formatted-` formats ignore locator, prefix and suffix. Since Zotero 5.0.71 the endpoint can't be called from a browser. **Zotero must be running.**
- **Glue built on it:** Zotero Citation Picker for Windows (AutoHotkey; types into the active window or copies to clipboard; Pandoc, BBT and ODF-scan formats; v0.9.2; settings `.ini` needs write access, so "run as administrator") ([repo][ahk]). zotpick-applescript (macOS; types into the active app; Pandoc, MMD, scannable cite) ([repo][zotpick]). Zotero-Obsidian-Picker-Windows (PowerShell + AutoIt to raise the window; launches Zotero minimised if it is closed) ([repo][obs-win]). zotpicknix (Linux; one script per format, e.g. copy `zotpicknix-pd` and change `format=pandoc` to `format=biblatex`) ([forum][zpn]). TeXstudio's built-in Zotero Picker macro.
- **Recurring complaints:**
  - **Window focus and z-order.** "Hitting Alt+Z would often launch the Quick Format Citation window behind VS Code the first time" (Windows 11, 2025-09-30). Workarounds: the hidden pref `extensions.zotero.integration.keepAddCitationDialogRaised=true`, or an AHK script that clicks the dialog to give it focus ([forum][focus]). Earlier: the picker "is at the bottom of the stacked windows" on Windows (2020) ([forum][ahk-forum]). A PowerShell version kept "triggering the windows security alerts" ([forum][ahk-forum]).
  - **Latency:** BBT is the best workaround but has "substantial latency" ([Logseq forum][logseq]).
  - **Wrong format by default:** TeXstudio's picker inserted ODF scan strings instead of BibTeX keys, so biber failed ([forum][zpn]).
  - **Zotero devs on a standalone "picker → clipboard":** "The main point of the citation dialog is to search for citations." Multi-item citations for apps without Zotero integration were "not a priority". Adding the current page number is "planned" (2024-02-21) ([forum][pick-clip]). This explains why third parties fill the gap.

## Cite Kitten (Mac App Store)

- A $14.99 macOS 14+ "menu-bar companion" for Zotero, aimed at Scrivener. **Ctrl-Opt-Space → type an author or title → Return → paste.** It inserts citation markers, in-text citations, quotes from Zotero notes and bibliography entries, then compiles to Markdown with APA, MLA or Chicago and converts to Word through Pandoc. It requires BBT (a setup wizard installs it) and says it collects no data. Too few ratings to show an overview; one positive review ([App Store][kitten]). Multi-cite and locator support are **unverified**. This is the closest commercial analogue to Ibis's shortcut-and-picker UX.

## Linux launchers

- **krunner-zotero** (tran-khoa): KDE Plasma 6 and Zotero 7. Searches title, authors, DOI, year, tags, collections, notes, abstract and publisher. MIT, 15 stars, inspired by ZotHero ([repo][krunner]). A promotional third-party article says it reads SQLite read-only, works offline, gives "sub-100ms" results on 10k+ libraries and has a "Copy Citation" action. **Unverified and promotional** ([article][krunner-blog]).
- **Ulauncher, Albert, rofi or dmenu with Zotero:** **No maintained plugin found.** papis-rofi exists for the Papis manager, last released 2021-11 ([libraries.io][papis-rofi]). A 27-line shell "cite" tool exists (moved to Codeberg) ([repo][seifferth]). Refero is a terminal fzf client using Zotero's local API ([repo][refero]).

## Windows launchers

- **Flow Launcher, PowerToys Run, PowerToys Command Palette:** **no Zotero plugin found** in web searches. GitHub repo search was not available from this environment, so a small unlisted plugin may exist (**unverified absence**). Windows users rely on the AHK and PowerShell CAYW scripts above.

## Other quick-access tools

- **Hookmark:** Links Zotero items and PDFs (deep links) into other apps; it is not a citation tool. Setup uses QuickCopy + zotero-markdown-translator with ⇧⌘C ([Hookmark help][hook]). On the Zotero 7 beta it "cannot find any linkable items" (2023-07-30), because it relied on zotxt. A script update fixed this, but it failed when launched through a Raycast shortcut ([Hookmark forum][hook-z7]).
- **espanso:** The only citation package found, "bib-generator", queries the **DBLP web API** (CS papers only) and expands `:cite:query:` to a BibTeX entry. Network use; 30-character regex limit ([hub][espanso]). No Zotero-backed espanso package found.
- **Keyboard Maestro and TextExpander:** No published Zotero macros found. Users customise Zotero shortcuts with Zutilo or use Quick Copy (⌘⇧C, ⌘⇧A) ([forum][kbm]).
- **Inside Zotero:** the "zotero-spotlight" Cmd+P quick-open plugin (v0.1.0, 2026-01) is for opening items, not citing. Users called it "really polished" ([forum][spotlight-plugin]).
- **"Zotero Menubar", "Zotfinder":** no such products found.

## Data-source and reliability notes (applies to all)

- **Direct SQLite reads:** Zotero's guidance is read-only access only. "A caching layer breaks the normal file-locking in SQLite", and "the SQLite database structure can change between Zotero releases" ([Zotero dev docs][sqlite]). A user got "database is locked" while Zotero was running, and the forum thread offers no fix ([forum][locked]). That is why Raycast copies the file, and why schema changes in Zotero 7/8 and BBT keep breaking these tools.
- **Zotero local API** (`localhost:23119/api`): needs Zotero running and "Allow other applications…" enabled (otherwise 403). Reads are unauthenticated: "any local application can read the library". Since Zotero 10, it also supports writes after user approval ([docs][localapi]).
- **BBT `.bib` / CSL-JSON auto-export:** works with Zotero closed but can be stale. Several tools fail when `lib.json` is missing, and Raycast failed silently ([PR][rc-32171]).

---

## Lessons for Ibis

| Finding | Ibis action | Why |
|---|---|---|
| No maintained Zotero picker for Flow Launcher, PowerToys, Ulauncher or Albert. Windows and Linux users rely on 2019-era AHK and PowerShell scripts | **Adopt-rethought:** make Windows and Linux first-class in docs and testing, not just macOS | This is the biggest open gap. A standalone global-shortcut app covers every launcher without per-launcher plugins |
| Raycast copies `zotero.sqlite` to avoid locking, yet OOMs and breaks on each Zotero/BBT schema change | **Adopt-rethought** for "closed-Zotero reading": open read-only (`immutable=1` or a snapshot copy), load only needed tables, validate against mtime, write caches atomically, and raise a `LoadWarning` on an unknown schema version | Avoids lock conflicts and silent breakage. Ibis's core already has the warning model |
| Raycast's "Paste reference" showed success while pasting nothing and could blank the clipboard | **Adopt (already a principle):** generate text first, report "copied" or "failed" with a reason, never overwrite the clipboard with empty text. Add a regression test for an empty result | This is exactly the "never fail silently" and clipboard-preservation plan |
| ZotHero puts HTML + RTF on the pasteboard | **Adopt** for formatted CSL output (plain + rich) | Rich paste into Word, Pages and Docs without an add-in |
| The Supercharged picker sorts recently used entries first; Raycast has "order by last opened" | **Adopt:** keep a local, private recent list (Ibis's own state, never the library) | Cheapest speed win for repeat citations |
| Multi-cite + locators are rare: only chrisgrieser's picker and the CAYW scripts have them | **Adopt** (already planned): multi-reference and page and locator syntax per format | Differentiator over Raycast, ZotHero and Cite Kitten |
| Typst is supported only by BBT CAYW, not by any launcher tool | **Keep** Typst as a headline format | Unique among quick-cite tools |
| CAYW glue is widely used (editors, AHK, TeXstudio), and Zotero devs deprioritise picker → clipboard | **Complement:** a CAYW-compatible endpoint (planned) bound to 127.0.0.1 with a token. It must work with Zotero closed, and `probe` should return `ready` | Lets existing scripts and editor plugins switch to Ibis without changes |
| Zotero's picker opens behind the active window on Windows 11; focus is unreliable | **Adopt-rethought:** test focus and raise on each OS; restore focus to the previous app before insertion | Focus is the top CAYW complaint, and Ibis's own window must not repeat it |
| ZotHero and Raycast need Node, Alfred Powerpack or Raycast; Cite Kitten costs $14.99 | **Complement:** a free, single binary with no runtime dependencies | Lower barrier, and a clear position against them |
| Native Zotero 7/8 citation keys now exist (Raycast reads them) | **Adopt:** read native citation keys first, then BBT, and say which source was used | Users without BBT get keys; avoids depending on BBT's schema |
| BBT `lib.json`/`.bib` exports can be missing or stale | **Adopt:** show source freshness (mtime) and a health-check explanation (explain-only) | Fits the planned library health checks |
| Search scope: fuzzy on title, author, tags and DOI; abstracts and notes are expensive (Raycast OOM) | **Adopt-rethought:** index abstracts and notes off the keystroke path, or make them opt-in | Keeps typing latency low on 10k+ libraries |
| Speed claims (200 ms for 4k reload; "sub-100ms" on 10k) are unbenchmarked | **Adopt:** publish a reproducible benchmark on synthetic fixtures (e.g. 10k and 50k entries) | Credible, testable claims; synthetic data only |
| espanso's citation package sends queries to DBLP; DOI add in the Supercharged picker uses the network | **Skip** by default (opt-in only, under the network ADR) | Offline principle |
| Hookmark-style "copy link to item" (zotero://select) | **Complement, low priority:** maybe a template output | Cheap if templates already support it; not core |
| Write features (Supercharged picker deletes entries; Refero edits Zotero) | **Skip** | Sources are read-only |
| Per-launcher plugins (Raycast, Alfred, Flow) | **Skip** for now. Possibly later as thin clients of the Ibis core or CLI | Front ends stay thin; one app covers all OSes |

## Sources

- [rc-store]: https://www.raycast.com/reckoning-dev/zotero
- [rc-cl]: https://raw.githubusercontent.com/raycast/extensions/main/extensions/zotero/CHANGELOG.md
- [rc-z7]: https://forums.zotero.org/discussion/comment/458644
- [rc-z8]: https://forums.zotero.org/discussion/129848/raycast-extension-search-zotero-on-zotero-8-0-3-broken-sqlite-database-not-found
- [rc-32081]: https://github.com/raycast/extensions/issues/32081
- [rc-32171]: https://github.com/raycast/extensions/pull/32171
- [tc-1056]: https://github.com/abue-ammar/tinycast/issues/1056
- [tc-repo]: https://github.com/richarddemann/zotero-tinycast
- [zr-repo]: https://github.com/shreyas-makes/zotero-raycast
- [zh-orig]: https://github.com/deanishe/zothero
- [zh-fork]: https://github.com/giovannicoppola/zothero
- [zh-gallery]: https://alfred.app/workflows/giovanni/zothero/
- [zh-forum]: https://forums.zotero.org/discussion/comment/325449
- [zq]: https://forums.zotero.org/discussion/comment/177138/
- [cg-repo]: https://github.com/chrisgrieser/alfred-bibtex-citation-picker
- [cg-gallery]: https://alfred.app/workflows/chrisgrieser/supercharged-citation-picker/
- [pandoc-suite]: https://forums.zotero.org/discussion/comment/367133/
- [spotlight]: https://forums.zotero.org/discussion/94758/macos-spotlight-and-zotero-directory-best-practice-feat-alfred
- [cayw]: https://retorque.re/zotero-better-bibtex/citing/cayw
- [ahk]: https://github.com/boan-anbo/Zotero-Citation-Picker-for-Windows
- [ahk-forum]: https://forums.zotero.org/discussion/80430/zotero-citation-picker-for-windows-should-work-with-word-scrivener-google-doc-etc
- [zotpick]: https://github.com/davepwsmith/zotpick-applescript
- [obs-win]: https://github.com/AlexanderSavenkov/Zotero-Obdisian-Picker-Windows
- [zpn]: https://forums.zotero.org/discussion/comment/493990
- [focus]: https://forums.zotero.org/discussion/127119/solution-zotero-picker-citation-dialogue-not-coming-to-the-front-in-windows-11
- [pick-clip]: https://forums.zotero.org/discussion/112051/
- [logseq]: https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656/2
- [kitten]: https://apps.apple.com/app/id6795632972
- [krunner]: https://github.com/tran-khoa/krunner-zotero
- [krunner-blog]: https://converter.brightcoding.dev/blog/stop-wasting-time-in-zotero-this-krunner-plugin-changes-everything
- [papis-rofi]: https://libraries.io/pypi/papis-rofi
- [seifferth]: https://github.com/seifferth/cite
- [refero]: https://github.com/chu-/Refero
- [hook]: https://hookproductivity.com/help/integration/using-hookmark-with-zotero
- [hook-z7]: https://discourse.hookproductivity.com/t/zotero-7-compatibility/6993
- [espanso]: https://hub.espanso.org/bib-generator
- [kbm]: https://forums.zotero.org/discussion/comment/342238
- [spotlight-plugin]: https://forums.zotero.org/discussion/comment/509016/
- [sqlite]: https://www.zotero.org/support/dev/client_coding/direct_sqlite_database_access
- [locked]: https://forums.zotero.org/discussion/comment/351882
- [localapi]: https://www.zotero.org/support/dev/web_api/v3/local_api

[rc-store]: https://www.raycast.com/reckoning-dev/zotero
[rc-cl]: https://raw.githubusercontent.com/raycast/extensions/main/extensions/zotero/CHANGELOG.md
[rc-z7]: https://forums.zotero.org/discussion/comment/458644
[rc-z8]: https://forums.zotero.org/discussion/129848/raycast-extension-search-zotero-on-zotero-8-0-3-broken-sqlite-database-not-found
[rc-32081]: https://github.com/raycast/extensions/issues/32081
[rc-32171]: https://github.com/raycast/extensions/pull/32171
[tc-1056]: https://github.com/abue-ammar/tinycast/issues/1056
[tc-repo]: https://github.com/richarddemann/zotero-tinycast
[zr-repo]: https://github.com/shreyas-makes/zotero-raycast
[zh-orig]: https://github.com/deanishe/zothero
[zh-fork]: https://github.com/giovannicoppola/zothero
[zh-gallery]: https://alfred.app/workflows/giovanni/zothero/
[zh-forum]: https://forums.zotero.org/discussion/comment/325449
[zq]: https://forums.zotero.org/discussion/comment/177138/
[cg-repo]: https://github.com/chrisgrieser/alfred-bibtex-citation-picker
[cg-gallery]: https://alfred.app/workflows/chrisgrieser/supercharged-citation-picker/
[pandoc-suite]: https://forums.zotero.org/discussion/comment/367133/
[spotlight]: https://forums.zotero.org/discussion/94758/macos-spotlight-and-zotero-directory-best-practice-feat-alfred
[cayw]: https://retorque.re/zotero-better-bibtex/citing/cayw
[ahk]: https://github.com/boan-anbo/Zotero-Citation-Picker-for-Windows
[ahk-forum]: https://forums.zotero.org/discussion/80430/zotero-citation-picker-for-windows-should-work-with-word-scrivener-google-doc-etc
[zotpick]: https://github.com/davepwsmith/zotpick-applescript
[obs-win]: https://github.com/AlexanderSavenkov/Zotero-Obdisian-Picker-Windows
[zpn]: https://forums.zotero.org/discussion/comment/493990
[focus]: https://forums.zotero.org/discussion/127119/solution-zotero-picker-citation-dialogue-not-coming-to-the-front-in-windows-11
[pick-clip]: https://forums.zotero.org/discussion/112051/
[logseq]: https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656/2
[kitten]: https://apps.apple.com/app/id6795632972
[krunner]: https://github.com/tran-khoa/krunner-zotero
[krunner-blog]: https://converter.brightcoding.dev/blog/stop-wasting-time-in-zotero-this-krunner-plugin-changes-everything
[papis-rofi]: https://libraries.io/pypi/papis-rofi
[seifferth]: https://github.com/seifferth/cite
[refero]: https://github.com/chu-/Refero
[hook]: https://hookproductivity.com/help/integration/using-hookmark-with-zotero
[hook-z7]: https://discourse.hookproductivity.com/t/zotero-7-compatibility/6993
[espanso]: https://hub.espanso.org/bib-generator
[kbm]: https://forums.zotero.org/discussion/comment/342238
[spotlight-plugin]: https://forums.zotero.org/discussion/comment/509016/
[sqlite]: https://www.zotero.org/support/dev/client_coding/direct_sqlite_database_access
[locked]: https://forums.zotero.org/discussion/comment/351882
[localapi]: https://www.zotero.org/support/dev/web_api/v3/local_api
