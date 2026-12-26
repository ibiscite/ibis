# 01 — The Zotero ecosystem: citing, picking, and integrating (research for Ibis)

Research date: 2026-10-19. Sources are the official Zotero blog, documentation and changelogs, Zotero Forums threads, the Better BibTeX (BBT) documentation and changelog, plugin READMEs, and articles. Forum posts are user reports: treat any numbers in them as anecdotal. Items marked **unverified** could not be confirmed from a primary source during this session. The shared web-search budget ran out near the end, so a few points (zotxt status, Zotero Style details, and whether `citationKey` appears in local-API JSON) were left unverified rather than guessed.

## Key facts that changed since Ibis was planned

- **Zotero shipped three major versions in 2026.** Zotero 8 came out on 2026-01-22, Zotero 9 on 2026-04-10 and Zotero 10 on 2026-08-17; the current version is 10.0.6 (2026-10-07). Zotero now releases every 6–10 weeks, and major updates install automatically. Ibis's Zotero integration must handle this pace of version changes.
- **Zotero 8 replaced both old citation dialogs.** The "red bar" (Quick Format) and the "classic" dialog are gone, replaced by one unified dialog with *List* and *Library* modes. Zotero staff say the classic dialog "isn't coming back". Zotero 10 added a preview pane after users called its removal "a legitimate regression".
- **Citation keys are now a native Zotero field.** Staff say the field arrived in 7.0.31, which moved known keys out of Extra automatically. Zotero still does not *generate* keys; BBT does. BBT 8.x writes to the native field, and keys now sync. BBT removed key "pinning" because every key is now effectively pinned. The migration caused real data-loss scares (Jan–Apr 2026).
- **The local API (port 23119, `/api/`) is no longer read-only.** Zotero 10 added writes, each gated by an approval dialog. Reads still need no authentication. This matters to Ibis's "never write to user libraries" rule (Ibis should never request a write key) and to its security story.
- **Zotero 9 added "Add Annotation" to the word-processor plugins.** It inserts highlights and comments with live citations. Users immediately asked for a *citation-only* version that carries the page number, which a third-party plugin, FlexAnnotations, now provides.
- **Word refresh on long documents is still very slow.** Zotero staff confirmed it in June 2026 (Mac Word: about 2 hours to refresh 865 fields).

## Summary table

| Tool | What it is | Platforms | Price / license | How you cite | Main strengths | Main pain points |
|---|---|---|---|---|---|---|
| **Zotero 7 to 10** | Reference manager with a built-in PDF/EPUB reader | Win 10+, macOS 10.15+ (Safari connector needs macOS 13), Linux x64; ARM64 since Zotero 8 | Free, AGPL-3.0; storage plans paid; Zotero 9 "Premium" voices for Read Aloud have quotas | Word-processor plugins, Quick Copy, drag and drop, unified citation dialog | Over 10,000 CSL styles, free sync, strong reader and annotations, fast releases | Forced major upgrades, removal of the classic dialog, plugin breakage on each major version |
| **Word / LibreOffice / Google Docs plugins** | Live citations stored as field codes (Word), reference marks or bookmarks (LibreOffice), or links (Google Docs, via the Connector) | Word on Win/Mac, LibreOffice on all three OSes, Google Docs in Chrome, Firefox, Edge and Safari | Free | Add/Edit Citation opens the unified dialog; Add Note; Add Annotation (Zotero 9+); Refresh; Unlink | Automatic bibliography, style switching, ibid and disambiguation | Very slow on long documents (Mac Word, Google Docs); manual edits break updating; LibreOffice regressions (9.0.3 and 9.0.4) |
| **Unified citation dialog (Zotero 8+)** | Successor to the red-bar and classic dialogs | All | Free | Type and press Enter; Enter twice inserts; type locator text inline ("p123", "chap4", "l. 10"); bubbles for prefix, suffix, locator, omit author | List mode is fast; Library mode browses collections; cited items and the open document are suggested | Lost manual-edit preview (back in 10.0); same-author bubbles hard to tell apart; window too big to sit beside Word; keyboard changes (Ctrl+Down) |
| **Zotero Connector** | Browser extension that saves items and hosts the Google Docs integration | Chrome, Firefox, Edge, Safari | Free | Not a picker; saves items, and in Google Docs adds a Zotero menu | Tag autocomplete and a note field on save (Zotero 8) | Google Docs citing is slow on long documents |
| **Local API (127.0.0.1:23119/api/)** | Web-API-compatible HTTP API served by the desktop app | Desktop app must be running | Free | Ibis uses it today (read) | No auth for reads, unpaginated, saved searches, `include=bib,citation` | Off by default (403 until enabled); minimal group metadata; no Atom; versions are local; writes since Zotero 10 |
| **Web API (api.zotero.org)** | Cloud API | Any | Free with a key | — | Works without the desktop app | Network use (Ibis forbids it without an ADR); rate limits not documented beyond Backoff/Retry-After |
| **ZoteroBib** | Web bibliography generator (zbib.org) | Browser | Free, open source | Paste a URL, DOI, ISBN, PMID, arXiv ID or title; copy one in-text cite with page or omit author | No install, no account, over 10,000 styles | Bibliography stays in one browser; no editor integration |
| **Better BibTeX (BBT)** | Zotero plugin for text-based (LaTeX, Markdown) workflows | Wherever Zotero runs; BBT 9.x needs Zotero 8+ | Free, open source (MIT, per the repo; **unverified** this session) | CAYW picker over HTTP; Quick Copy formats; drag and drop; JSON-RPC | Stable unique keys, auto-export, pull export, many CAYW output formats, JSON-RPC | Key migrations and churn scares (2026); exports slower than Zotero's own; depends on Zotero running |
| **BBT CAYW endpoint** | `GET /better-bibtex/cayw?format=…` opens Zotero's picker and returns the text | Any client that can make HTTP requests | Free | Editor calls the URL, user picks, editor inserts the result | Clean contract (`probe`, `format`, `clipboard`, `minimize`, `selected`) | Picker window focus problems (Windows); blocked from browsers since Zotero 5.0.71; requires Zotero to be running |
| **zotxt** | Older HTTP plugin for Emacs and pandoc | — | Free | Search over HTTP and insert keys | — | Status on Zotero 7+ **unverified**; mostly superseded by BBT and the local API |
| **CAYW clients** | VS Code `vscode-zotero`, Obsidian Zotero Integration, Windows AutoHotkey picker, TeXstudio macro | Vary | Free | A hotkey calls CAYW | Reuses Zotero's picker | Inherit Zotero's dialog, focus and latency problems; some are poorly maintained (Obsidian plugin: 248 open issues, archived fork) |
| **Plugins: Attanger, Better Notes, Actions & Tags, Zotero Style** | File management, note manager, automation, item-list styling | Zotero 7+ (Attanger lists 7–10) | Free, mostly AGPL-3.0 | Not citation pickers | Fill gaps left by ZotFile and other plugins | Break on major upgrades (ZotFile is dead); Actions & Tags runs arbitrary JavaScript |

---

## 1. Zotero desktop (versions 7, 8, 9, 10)

- **Versions and dates:** Zotero 8 came out on 2026-01-22. It needs macOS 10.15+, Windows 10+ or Linux compatible with Firefox 140, and it added Linux ARM64. Zotero 9 followed on 2026-04-10, and Zotero 10 on 2026-08-17; later point releases ran from 10.0.1 to 10.0.6, the last on 2026-10-07. Major updates are pushed automatically, and one user was upgraded from Zotero 7 to 9 "during finals" with no setting to stop it (the auto-update control exists only in the Config Editor).
- **Zotero 8:** unified citation dialog; annotations listed and searchable in the items list; note tabs; reader themes; Reading Mode for snapshots; continuous file renaming; tag autocomplete and a note field in the Connector.
- **Zotero 9:** Read Aloud (its premium voices need the network and an account, with quotas); a "Recently Read" collection; Added By and Modified By columns for groups; about 20% lower memory at startup; web-based login; and **Add Annotation** in the word-processor plugins. Add Annotation inserts annotations with active citations, includes comments, and inserts image and ink annotations as images. LibreOffice now installs automatically with its JRE.
- **Zotero 10:** a new advanced search (annotation type, color and author conditions); batch editing; undo/redo (plugins can opt in); a PDF reading mode with annotation support; a preview pane in the citation dialog; local-API writes; lower disk usage.
- **Plugin ecosystem churn:** The official plugins page was emptied in Zotero 9, and staff say an official marketplace is "in development". ZotFile does not install on Zotero 8. Users point to community lists such as zotero-chinese.com/plugins instead.
- **Quick Copy:** Ctrl/Cmd+Shift+C copies a bibliography and Ctrl/Cmd+Shift+A copies a citation, using the default export format (standard Zotero shortcuts; per-version details **unverified** this session).

## 2. Word-processor integrations (Word, LibreOffice, Google Docs)

**How you cite:** Click Add/Edit Citation, which you can bind to a keyboard shortcut, then type part of an author, title or year and press Enter. Pressing Enter again inserts the citation. Locators can be typed inline: "p.45-48", ":45-48", "p123", "chap4" or "l. 10". In older versions, typing "ibid" cited the previous source. Each bubble opens to set the prefix, suffix, locator and Omit Author; prefixes and suffixes allow `<i> <b> <sub> <sup>`. Several sources go in one citation, kept sorted by default. Add/Edit Bibliography inserts the bibliography and lets you add or remove items. Refresh pulls in metadata changes. Unlink turns citations into plain text and cannot be undone. Document Preferences set the style, language, notes type, storage (Fields, or Bookmarks for LibreOffice interoperability), MEDLINE abbreviations, and "Automatically update citations".

**Performance (the dominant complaint):**
- Each insertion scans the whole document, because ibid, disambiguation and the bibliography depend on every citation. Zotero's knowledge-base article says scans "can take seconds or even minutes", and calls Word for Mac and Google Docs "especially prone to slow down" ([kb/citations_slow](https://www.zotero.org/support/kb/citations_slow)).
- **Mac Word, June 2026:** an 800-page dissertation with more than 1,000 citations; "lost many days of work"; retrieving 865 fields took 3,805 s and a full refresh took 6,544 s (about 1.8 h). A second user waited 30–40 s per insertion with about 200 footnotes. Staff called the AppleScript pipeline "indeed a bottleneck" with "no better API" and recommended disabling automatic updates or splitting the document. Asked whether only changed citations could be updated, staff gave no answer ([forum](https://forums.zotero.org/discussion/comment/513056/)).
- **Google Docs:** staff say performance "will slow down with the size of the document" and becomes difficult beyond about 50 pages. Users waited about 5 s to open the dialog and 10–60 s to update, with occasional hangs at "updating document" ([forum, 2021](https://forums.zotero.org/discussion/comment/391214)).
- **LibreOffice 9.0.3 and 9.0.4 (Linux):** about 30 s to open the citation menu and about 20 s per click; downgrading to 9.0.2 fixed it. Staff: "No, that's not normal" ([forum, June 2026](https://forums.zotero.org/discussion/132041/zotero-slow-on-9-0-4-and-9-0-3)).
- **Manual edits:** editing a citation's text by hand stops it from updating; staff say such edits "should be avoided in almost all cases".

**Annotations into documents (Zotero 9+):** "Add Annotation" inserts the quote and comment *into the body text* along with the citation. A Citavi switcher wanted the citation and page only. Staff said this is by design, and that a future version will offer the current page when citing an open document. A third-party plugin, FlexAnnotations, now does citation-only insertion ([forum, Aug–Sep 2026](https://forums.zotero.org/discussion/comment/517774/)).

## 3. Citation dialog: Quick Format "red bar", classic view, and the unified dialog (Zotero 8+)

- **Unified dialog:** *List mode* searches every library by title, creator and year; Heise adds DOI and ISBN. *Library mode* browses libraries and collections. Switching modes keeps the selection and the search text. Settings > Cite chooses which mode opens by default. Selected items and the open reader tab are suggested at the top, and pressing Enter twice cites them. Already-cited items appear as you type. Ctrl/Cmd or Shift selects several items. Reordering uses Left/Right to select a bubble and Shift+Left/Right to move it. Left arrow selects a bubble and Down opens it (Ctrl+Down changed in Zotero 7 and again in the Zotero 8 beta). Locator text typed after an item is parsed into a locator ([kb/classic_citation_dialog](https://www.zotero.org/support/kb/classic_citation_dialog)).
- **Complaints** ([Classic Citation Mode? thread, May–Aug 2026](https://forums.zotero.org/discussion/comment/511839/)):
  - users lost the classic editor's preview;
  - same-author, same-year bubbles are hard to tell apart;
  - the Library window is too big to sit beside Word;
  - users cannot reorder by date in footnotes;
  - legal and archival citations needing trailing-punctuation tweaks have no option;
  - one user: "would stop using Zotero" without the classic view.
- **Staff response:** the classic dialog "isn't coming back"; a toggleable preview pane reached beta on 2026-06-10 and shipped in Zotero 10.
- **Beta feedback** ([thread](https://forums.zotero.org/discussion/comment/488499)): "snappiness" was praised. Prefixes leaked onto later citations (a bug, since fixed). The window was sized too small in some locales (fixed). Narrative citations, which avoid retyping the author, have "no timeline".

## 4. Zotero Connector

- A browser extension that saves items with metadata and PDFs from web pages and hosts the Google Docs integration (a Zotero menu inside Docs). Zotero 8 added tag autocomplete and a note field when saving. Zotero 10 improved the Safari connector, which needs Safari 18 on macOS 13 or later, with an older build kept for macOS 11 and 12.
- It is not a citation picker outside Google Docs. Its weaknesses are those of the Google Docs integration (above).

## 5. Zotero local API (port 23119) and web API

- **Enabling it:** Settings > Advanced > "Allow other applications on this computer to communicate with Zotero". Without it, requests get `403`. Base URL: `http://localhost:23119/api/`. Only API v3 is supported; check the `Zotero-API-Version` header.
- **Reads:** no authentication; local user only (`users/0`); every response carries a `Zotero-Server-ID`; object versions are local to the instance; *not paginated by default*; group metadata is "minimal and read-only"; Atom returns 501; locale parameters are ignored.
- **Local-only extras:** run a saved search with `/searches/<key>/items`; `/items/<key>/file` redirects to the attachment's `file://` URL.
- **Writes (Zotero 10+):** each write key is approved by the user in a dialog; keys are single-use unless the user picks "Always Allow"; keys are not scoped per library; at most 5 dialog-triggering requests per minute.
- **Known bugs:** in Zotero 8.0, `include=bib,citation` returned every citation formatted since launch, joined with `<br />` (fixed in 8.0.1, [forum](https://forums.zotero.org/discussion/comment/506134/)). Zotero 7 RC builds sometimes answered "No endpoint found". Zotero 10.0.6 changed form decoding so that `+` decodes as a space.
- **Citation keys through the API:** the native Citation Key field exists in Zotero 7.0.31 and later. Whether `citationKey` appears in local-API item JSON is **unverified** (it is likely, since it is a regular field, but this needs a test against a running Zotero).
- **Web API:** clients should honour the `Backoff` and `Retry-After` headers; staff did not publish numeric limits ([forum](https://forums.zotero.org/discussion/comment/470455)). It uses the network, so it is out of scope for Ibis without an ADR.

## 6. ZoteroBib (zbib.org)

- A free web tool from the Zotero team. Paste a URL, ISBN, DOI, PMID, arXiv ID or title, or enter details manually. It offers over 10,000 CSL styles. Each entry has a copy button for an in-text citation, with a page-number field and an omit-author option. Export copies the bibliography or saves it as a file. Data lives in the browser's local storage, and a share link creates a read-only snapshot ([UNC guide](https://guides.lib.unc.edu/zotero/zoterobib)).
- **Weaknesses:** the bibliography is tied to one browser; no collaboration; no word-processor integration.

## 7. Better BibTeX (BBT)

- **Citation keys:** generated from a configurable formula and unique across the library. From BBT 8.0.0, keys live in Zotero's native field and sync; pinning was removed ("keys are always pinned"); the old "auto-pin" setting became "auto-fill". BBT 9.0.8 hid the native field and shows the key at the top of the item pane. JSON-RPC `item.regenerate_key` recomputes keys on request ([BBT home](https://retorque.re/zotero-better-bibtex/), [changelog](https://retorque.re/zotero-better-bibtex/changelog/index.html)).
- **Key-churn incidents in 2026:**
  - Zotero 8 beta.23 and later wiped pinned keys; BBT 7.0.71 shipped a fix the next day (2026-01-01/02, [forum](https://forums.zotero.org/discussion/comment/504748/)).
  - Keys stored in Extra were not migrated: "broke my PhD thesis"; the user recovered by restoring the SQLite database ([forum, March 2026](https://forums.zotero.org/discussion/comment/509272/)). A second user, citing from Overleaf, saw `no_author_2024` become `nameofpage2024` and had no backup.
  - Keys "disappeared" from view after a silent migration; the fix was to rename `better-bibtex.migrated` back to `better-bibtex.sqlite` ([forum](https://forums.zotero.org/discussion/129821/)).
  - Three key-related fields at once (Extra, the native field, and BBT's field) confused users ([forum, April 2026](https://forums.zotero.org/discussion/comment/510896/)).
  - Zotero staff: "Any special functionality about citation keys is entirely BBT."
- **Versions:** BBT 9.x requires Zotero 8 or later; BBT 8.0.25 is the last release for Zotero 7.0.32; the latest version seen is 9.0.72. Integrations that read BBT's own database must now read Zotero's database instead.
- **Auto-export:** keeps a `.bib` or CSL-JSON file updated whenever a collection or library changes. BBT exports are slower than Zotero's built-in exporters. In BBT's benchmark (86 items × 50 runs), an empty cache took 9 s against 3–4 s for Zotero's exporter. The cache is cleared when any preference changes, on upgrade, and per item on edit, and exports that include files skip the cache entirely ([performance](https://retorque.re/zotero-better-bibtex/support/performance/)).
- **Pull export:** `http://127.0.0.1:23119/better-bibtex/collection?<id>.<format>`; formats `biblatex`, `bibtex`, `csljson`, `yaml`, `jzon` or any translator ID; options `exportNotes` and `useJournalAbbreviation`. Browsers have been blocked from this URL since Zotero 5.0.71 ([pull](https://retorque.re/zotero-better-bibtex/exporting/pull/)).
- **JSON-RPC** (`POST /better-bibtex/json-rpc`): `api.ready`, `item.search`, `item.citationkey`, `item.bibliography` (CSL style, html or text), `item.export`, `item.attachments`, `item.notes`, `item.collections`, `item.pandoc_filter`, `item.regenerate_key`, `collection.scanAUX`, `autoexport.add`, `user.groups`, `viewer.viewPDF`. Several methods return untyped `any` ([json-rpc](https://retorque.re/zotero-better-bibtex/exporting/json-rpc/)).

### 7a. CAYW endpoint (the contract Ibis plans to be compatible with)

`http://127.0.0.1:23119/better-bibtex/cayw` (Juris-M: port 24119) ([cayw](https://retorque.re/zotero-better-bibtex/citing/cayw)):

- **Parameters:**
  - `probe` returns `ready` without opening the picker.
  - `format` sets the output format.
  - `clipboard` also copies the result.
  - `minimize` minimizes Zotero after the pick.
  - `texstudio` pushes the result to TeXstudio.
  - `selected` uses the current Zotero selection instead of opening the picker.
  - `select=true` selects the picked items in Zotero.
- **Formats:**
  - `natbib`, with `command` (default `cite`); aliases `latex`, `cite`, `citep`, `citet`.
  - `biblatex`, with `command` (default `autocite`).
  - `pandoc`, with `brackets`.
  - `mmd`, `asciidoctor-bibtex`, `typst`, `jupyter`, `scannable-cite`.
  - `formatted-citation` and `formatted-bibliography`, which use Quick Copy's CSL style.
  - `translate`, with `translator`, `exportNotes` and `useJournalAbbreviation`.
  - `json`, the full pick.
  - `eta`, a `template` with `it.items`.
- **Per-item pick data:** locator, prefix, suffix and suppress-author.
  - Pandoc and scannable-cite support all four.
  - `mmd` supports none.
  - The `formatted-*` formats ignore them.
  - natbib splits into separate commands when items are mixed.
  - biblatex uses the starred form for a single item with suppress-author, and the `s`-suffixed multicite form (e.g. `\autocites`) for several items with locators.
- **Locator labels** have defaults (`p.`, `Sec.` and so on) that can be overridden in the query, for example `page=` with an empty value.
- **Browser access** has been blocked since Zotero 5.0.71; `curl` and editor integrations still work. BBT 9.0.28 added CAYW over HTTP as part of other changes, and notes can be picked (9.0.29 and 9.0.31).
- **Limits and complaints:** Zotero must be running, and the picker is Zotero's own dialog, so it inherits that dialog's UX changes. On Windows the picker can open *behind* other windows ("must reach it with Alt+Shift+Tab", [forum](https://forums.zotero.org/discussion/80430/)).

## 8. zotxt

- An HTTP extension for Zotero used by Emacs (`zotxt-emacs`, still packaged in Guix as 5.0.5) and pandoc workflows. It searches items and returns keys or formatted citations. Whether it works on Zotero 7 or later, and when it was last released, is **unverified**: GitHub access and the search budget ran out. In practice its role has been taken over by BBT (CAYW and JSON-RPC) and Zotero's local API.

## 9. Zotero citation pickers that rely on CAYW

- **VS Code / Positron `vscode-zotero` (mblode):** a hotkey (Shift+Option+Z on Mac) opens the picker and inserts keys. The upstream version does not add entries to the `.bib` file; a fork does, but must be installed manually from a VSIX. Requires BBT and a running Zotero ([Vuorre, 2025-06-06](https://vuorre.com/posts/zotero-positron-vscode/)).
- **Obsidian Zotero Integration (mgmeyers):** citations, bibliographies, notes and annotation import through BBT. The upstream repository is archived or in community hands, with 248 open issues. It fails when no Quick Copy style is selected ([GitHub](https://github.com/mgmeyers/obsidian-zotero-integration)).
- **Zotero Citation Picker for Windows:** an AutoHotkey program that calls CAYW with `curl` and pastes the result, for Word, Scrivener and Google Docs. It is beta, and the picker appears behind other windows ([forum](https://forums.zotero.org/discussion/80430/)).
- **TeXstudio:** a macro or built-in action calls CAYW, and the `texstudio` parameter pushes the result back.
- **Shared limits:** every one depends on Zotero running, BBT installed and the local server enabled, and on how Zotero's dialog behaves for focus and speed.

## 10. Plugins for annotations and notes

- **Zotero reader annotations (built in):** highlight, underline, note, image and ink annotations. Since Zotero 8 they are listed under their attachments and can be searched and tagged. Zotero 10 adds annotation search conditions and annotating in reading mode. Annotations can be inserted into documents with Add Annotation (Zotero 9) or turned into notes with "Add Note from Annotations".
- **Attanger (MuiseDestiny):** the ZotFile successor for renaming, moving and linking attachments, with regex rules. It lists Zotero 7–10 support and is AGPL-3.0-or-later, with about 1.3k stars ([GitHub](https://github.com/MuiseDestiny/zotero-attanger)). ZotMoov is an alternative. ZotFile does not install on Zotero 8.0.1 ("not actively maintained", [forum](https://forums.zotero.org/discussion/comment/506699)).
- **Better Notes (windingwind):** a note manager with Markdown templates, export to Markdown, docx, PDF or mind maps, and Markdown sync for Obsidian and Typora; maintained by a single developer ([forum](https://forums.zotero.org/discussion/96945/)). Zotero 8, 9 and 10 compatibility is **unverified**.
- **Actions & Tags (windingwind):** triggers on events or shortcuts that add or remove tags or run custom JavaScript inside Zotero. The README warns scripts "may still cause data loss". AGPL-3.0, about 2.8k stars ([GitHub](https://github.com/windingwind/zotero-actions-tags)).
- **Zotero Style (MuiseDestiny):** item-list columns, progress bars and tag styling. Details and compatibility with Zotero 8 and later are **unverified**.

---

## Lessons for Ibis

| # | Feature or pain point seen | Ibis action | Why (within Ibis principles) |
|---|---|---|---|
| 1 | Zotero 8 removed the classic dialog; users miss its preview and its compact, keyboard-first window | **Adopt-rethought** | Ibis's picker should be small, sit beside the editor and show a live preview (plain and rich text) before inserting, which is exactly what users lost. |
| 2 | Inline locator parsing ("p123", "chap4", "l. 10", ":45") | **Adopt** | Parse locators typed in the search box using CSL locator terms and their abbreviations, with a visible parsed chip; reject ambiguous input instead of guessing. |
| 3 | Bubbles with prefix, suffix, locator and omit-author; keyboard reordering (Shift+Left/Right) | **Adopt** | Matches what BBT's CAYW and Pandoc can express; keep keys identical to Zotero's (Left to select, Down to open) to lower switching costs. |
| 4 | Same-author, same-year results hard to tell apart | **Adopt-rethought** | Show title, container and item type in each result and on each chip, not only "Author Year". |
| 5 | Suggestions for already-cited items and the open document | **Complement (later)** | Ibis cannot see the reader or the document; a "recently cited in Ibis" list (kept locally, opt-out) gives most of the benefit. |
| 6 | Slow refresh of whole Word documents (minutes to hours), AppleScript bottleneck | **Skip** (no live fields) | Ibis inserts text and does not manage fields or bibliographies inside documents; say so plainly and point to Zotero's plugin for live bibliographies. Insertion latency should be a tested budget (for example under 100 ms after picking). |
| 7 | Manual edits silently break Zotero's live citations | **Complement** | Ibis output is plain text the user owns; nothing breaks, but formatted output should note that it will not update. |
| 8 | BBT key churn and migrations (Extra, native field, BBT database), thesis-breaking key changes | **Adopt-rethought** | Identify records by source plus native key (already an Ibis rule). Read `citationKey` from the native field first, fall back to Extra with a `LoadWarning`, and warn when a key previously copied from Ibis changes or disappears (explain only, never fix). |
| 9 | Zotero itself never generates keys; items without keys | **Adopt-rethought** | When a Zotero item has no key, offer a deterministic *display-only* fallback, clearly marked and with a warning, or refuse; never write a key back. |
| 10 | Local API: off by default (403), no auth for reads, unpaginated, versions local, groups minimal | **Adopt** | Give a precise error with the steps to turn it on. Paginate explicitly with `limit` and `start`. Key any cache on `Zotero-Server-ID`. Treat group metadata as best effort, with warnings. |
| 11 | Local API writes since Zotero 10 | **Skip** | Never request a write key; add a test that Ibis sends only GET requests to 23119. This follows the read-only-sources rule. |
| 12 | Local API regressions (8.0 `include=citation` accumulating; 7 RC "No endpoint found"; 10.0.6 `+` decoding) | **Adopt** | Pin behaviour with fixture recordings, check the version header, and fail loudly on unexpected shapes; keep the fixtures synthetic. |
| 13 | Rapid release cadence and forced upgrades | **Adopt** | Run CI against recorded responses from Zotero 7, 8, 9 and 10, and record the latest Zotero version tested in the docs. |
| 14 | Reading Zotero while it is closed | **Adopt-rethought** | Read a *copy* or an immutable snapshot of `zotero.sqlite`, never the live file with locks; BBT now stores keys in Zotero's database, so one source covers both. |
| 15 | CAYW endpoint contract and its many clients (VS Code, Obsidian, TeXstudio, AutoHotkey) | **Adopt (compatible endpoint)** | Implement `probe`, `format` (pandoc, biblatex, natbib, typst, mmd, json, formatted-citation) and `brackets`/`command`; treat `minimize`, `texstudio` and `select` as no-ops and document that. Bind to 127.0.0.1 with a token and reject requests carrying an `Origin` header (BBT also blocks browsers). |
| 16 | CAYW picker opens behind other windows; focus loss | **Adopt-rethought** | Ibis owns its window: bring it to the front on every platform and return focus to the previous app afterwards; test this on each OS. |
| 17 | CAYW requires Zotero to be running and BBT installed | **Complement** | Ibis can serve the same contract from `.bib`, CSL-JSON or a closed Zotero database, so existing editor plugins keep working without BBT. |
| 18 | Unsupported pick fields per format (mmd drops locators; formatted outputs ignore affixes) | **Adopt-rethought** | When a target syntax cannot express a locator, prefix or suffix, show a visible note instead of dropping it silently. |
| 19 | Zotero 9 Add Annotation inserts the quote, but users want citation plus page only | **Adopt (later, "citing highlights")** | When citing a highlight, offer "citation only (with page)" and "quote plus citation"; take the page from the annotation's page label; read-only. |
| 20 | ZoteroBib: zero install, paste a DOI to cite | **Skip** (network) / **complement** | Any DOI lookup is opt-in network use (reference verification ADR). Otherwise Ibis covers the copy-one-citation-with-page workflow offline. |
| 21 | Plugin breakage on every major Zotero release (ZotFile, others) | **Adopt** (as a design rule) | Do not ship a Zotero plugin; depend only on documented interfaces (local API, SQLite read, BBT CAYW contract). |
| 22 | Actions & Tags runs arbitrary JavaScript | **Skip** | Ibis templates and styles are data and never execute code. |
| 23 | Missing settings toggle for auto-updates was a complaint | **Adopt** | Never auto-update without consent; an update check counts as network use and stays opt-in. |
| 24 | Narrative citations ("Smith (2020) shows") without retyping the author | **Adopt** | A simple toggle between author-in-text and parenthetical output covers Pandoc `@key`/`[@key]`, biblatex `\textcite` and Typst `form: "prose"`. |

## Sources

Zotero official
- Zotero 8 blog post (2026-01-22): https://www.zotero.org/blog/zotero-8/
- Zotero 9 blog post (2026-04-10): https://www.zotero.org/blog/zotero-9/
- Zotero 10 changelog: https://www.zotero.org/support/10.0_changelog
- Local API documentation: https://www.zotero.org/support/dev/web_api/v3/local_api
- Word plugin usage: https://www.zotero.org/support/word_processor_plugin_usage
- What happened to the classic dialog: https://www.zotero.org/support/kb/classic_citation_dialog
- Slow citations knowledge-base article: https://www.zotero.org/support/kb/citations_slow

Zotero Forums
- Large document slow on macOS (May–Jun 2026): https://forums.zotero.org/discussion/comment/513056/
- Classic Citation Mode? (May–Aug 2026): https://forums.zotero.org/discussion/comment/511839/
- New citation dialog beta feedback (2025): https://forums.zotero.org/discussion/comment/488499
- Keyboard shortcut for customizing citations (Nov 2025): https://forums.zotero.org/discussion/comment/503431
- Announcing Zotero 9: https://forums.zotero.org/discussion/comment/510687/
- Announcing Zotero 10: https://forums.zotero.org/discussion/133256/announcing-zotero-10
- Local API issue in Zotero 8: https://forums.zotero.org/discussion/comment/506134/
- Web API rate limits: https://forums.zotero.org/discussion/comment/470455
- Google Docs slowness: https://forums.zotero.org/discussion/comment/391214
- LibreOffice slow on 9.0.3/9.0.4: https://forums.zotero.org/discussion/132041/zotero-slow-on-9-0-4-and-9-0-3
- Cite note or annotation in Word: https://forums.zotero.org/discussion/comment/517774/
- ZotFile on Zotero 8: https://forums.zotero.org/discussion/comment/506699
- BBT on the Zotero 8 beta, do not upgrade: https://forums.zotero.org/discussion/comment/504748/
- Zotero changed all my citation keys: https://forums.zotero.org/discussion/comment/509272/
- Citation key field missing from the info pane: https://forums.zotero.org/discussion/129821/
- Zotero 8/9, BBT, and citation keys: https://forums.zotero.org/discussion/comment/510896/
- Zotero Citation Picker for Windows: https://forums.zotero.org/discussion/80430/
- Better Notes thread: https://forums.zotero.org/discussion/96945/

Better BibTeX
- Home: https://retorque.re/zotero-better-bibtex/
- Changelog: https://retorque.re/zotero-better-bibtex/changelog/index.html
- Cite as you Write: https://retorque.re/zotero-better-bibtex/citing/cayw
- JSON-RPC: https://retorque.re/zotero-better-bibtex/exporting/json-rpc/
- Pull export: https://retorque.re/zotero-better-bibtex/exporting/pull/
- Performance: https://retorque.re/zotero-better-bibtex/support/performance/

Other
- Heise on Zotero 8: https://heise.de/-11153978
- AlternativeTo on Zotero 10: https://alternativeto.net/news/2026/8/zotero-10-improves-search-capabilities-adds-pdf-reading-mode-and-brings-multi-selection/
- UNC ZoteroBib guide: https://guides.lib.unc.edu/zotero/zoterobib
- Vuorre on Zotero in Positron and VS Code (2025-06-06): https://vuorre.com/posts/zotero-positron-vscode/
- Obsidian Zotero Integration: https://github.com/mgmeyers/obsidian-zotero-integration
- Attanger: https://github.com/MuiseDestiny/zotero-attanger
- Actions & Tags: https://github.com/windingwind/zotero-actions-tags
- LWN on Zotero (2025-02-27): https://lwn.net/Articles/1007270
- JabRef's own CAYW endpoint (2025): https://blog.jabref.org/2025/07/25/cayw-endpoint/
