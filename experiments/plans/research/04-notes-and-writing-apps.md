# 04 · Citation support in note-taking and writing apps

Research date: 2026-10-19. Method: web research (official docs, plugin directories, GitHub READMEs, Zotero/Obsidian/Logseq/Scrivener forums). The shared web-search budget ran out partway through, so some tools were checked with fewer sources. Items marked **unverified** come from background knowledge and were not confirmed against a current source in this session.

Context worth knowing first (all reported in sources below):
- **Zotero 8 and 10 have shipped.** Notero's latest release requires Zotero 10+, and ZotLit's companion add-on supports Zotero 9 and 10. After Zotero 8 (around Feb 2026), the Obsidian Zotero Integration plugin stopped inserting citations until users enabled `extensions.zotero.httpServer.localAPI.enabled`. A thread blames a "Zotero 8 and Better BibTeX citation-key migration". Version churn in Zotero and Better BibTeX (BBT) is the main thing that breaks third-party pickers.
- The most-used Obsidian Zotero plugins by mgmeyers (Zotero Integration, about 587k downloads, and Pandoc Reference List, about 89k) are now listed as maintained by the **"Obsidian Community Archive"**. Neither has had a release since 2024 (Zotero Integration 3.2.1, 11 Aug 2024). The other big plugin, hans's Citations (about 239k downloads), was last updated about 4 years ago.

## Summary table

| Tool | Native citations? | How citations get in | Output model | Zotero link | Main pain |
|---|---|---|---|---|---|
| Obsidian + Zotero Integration (mgmeyers) | No (plugin) | Command opens the BBT CAYW picker and inserts Pandoc, LaTeX or formatted text; imports literature notes from Nunjucks templates with annotations and images | Markdown keys or plain formatted text | BBT JSON-RPC/CAYW, Zotero must be running | Not maintained since Aug 2024; breaks on BBT and Zotero changes |
| Obsidian Citations (hans) | No (plugin) | Fuzzy search over an exported .bib/CSL-JSON; inserts a literature-note link or a Pandoc citation; literature-note templates | Markdown | Auto-exported file only | About 4 years without an update; reloads large libraries |
| Obsidian Pandoc Reference List | No (plugin) | Renders `[@key]` with citeproc in a sidebar and on hover; autocomplete (unverified) | Rendered preview of Pandoc keys | .bib file or Zotero via BBT | Stale cache: items added after a date show "no citation found" |
| ZotLit v2 (Obsidian) | No (plugin) | `@` or `[@` autocomplete, CSL rendering, references sidebar, annotation side panel with drag-in, Liquid/Eta templates, DOCX/HTML export | Markdown keys plus rendered preview | Reads zotero.sqlite read-only; optional companion add-on for live updates | v1 broke on each Electron update (native sqlite); v2 is new (Jul 2026) |
| Logseq | Built-in Zotero import | `/Zotero` searches the web API and creates a page; cite with footnotes or page refs | Page refs and footnotes; Pandoc keys typed by hand | Zotero **web API key** (cloud) | "Zotero Integration Isn't 'Privacy First' At All" |
| Notion (+ Notero) | No | Notero (Zotero add-on) pushes items into a Notion database with Full Citation, In-Text Citation and Citation Key properties | Database rows; copy text by hand | One-way Zotero to Notion | No in-document citing or bibliography |
| Roam Research | No | Zotero-roam export add-on or community extensions; paste citekeys | Pages per reference | Extension or export | "Friction" in citation handling (2020-21 thread) |
| Tana | No | Custom Zotero translator: Cmd-Shift-C then paste "Tana Paste" | Nodes with supertags | Export translator | Native integration still "Future Consideration" (21 votes) |
| Craft | No (unverified) | Paste formatted text | Rich text | None | No source found for citation support |
| Bear | No | Paste BBT Pandoc keys; Alfred (ZotHero) or Raycast pickers | Markdown keys | External picker | "No Bear add-on", so manual markup |
| Typora | No citation engine (unverified) | Type `[@key]`; export through Pandoc with `--citeproc` | Markdown keys | External picker | No in-editor rendering (unverified) |
| iA Writer | No (unverified) | Footnotes only; external picker plus Pandoc | Markdown | External | No citation feature found |
| Ulysses | No | Scannable cite or RTF/ODF scan, or Pandoc keys | Markdown-ish, then scan | Quick Copy | "Ulysses isn't ideal for this"; users move to Word or Docs to cite |
| Scrivener | Bibliography-manager hook (Cmd-Y) | Cmd-Y jumps to the manager, copy a temporary citation, compile, then scan or Pandoc | Temporary citations, then RTF/ODT/DOCX scan or Pandoc | Bookends, Zotero (RTF/ODF scan), EndNote, Pandoc+BBT | Many fragile paths; RTF Scan has no prefix, suffix or locator |
| Google Docs native | Yes (Sept 2020) | Tools > Citations sidebar; add source by hand or URL/ISBN; Cite | Live doc citations | None | MLA, APA, Chicago author-date only; English labels; "#" placeholder for page |
| Google Docs + Zotero | Via Zotero Connector | Ctrl-Alt-C / Ctrl-Cmd-C opens the citation dialog | Live linked citations | Desktop Zotero plus browser Connector | Slow: "a killer performance issue" (2025); 100+ cites take about 10 s |
| Google Docs + Paperpile | Add-on (paid) | Sidebar search and insert | Live citations | Paperpile cloud library | Academic plan about $2.99/mo; import-quality complaints |
| Microsoft Word built-in | Yes | References > Insert Citation; Source Manager (Master and Current list) | Live fields; about 10 bundled styles | None (separate XML source list) | No PDFs or sync; "Switch computers and your source list is gone" |
| LibreOffice built-in | Yes | Insert > Indexes and Tables > Bibliography Entry; Tools > Bibliography Database | Fields plus bibliography index | None (Zotero has its own LO plugin) | Archaic UX; "oldest bug" in the bibliography DB naming |
| Apple Pages | No | Bookends "Scan Open Apple Pages Document"; Zotero has no Pages support | Static text after scan | None for Zotero | "Neither Pages nor Scrivener have ever supported third-party plugins" (Zotero) |
| Manuscripts.io | Yes (built in) | Built-in citation tool; imports BibTeX, EndNote XML, RIS; Papers integration at 1.0 | Formatted | Was Papers; now Atypon | Now an Atypon publisher platform, not a consumer app |
| Authorea | Yes | Built-in cite tool (search, import Zotero/Mendeley/BibTeX) | Formatted | Library import | Support URLs now redirect to Atypon "Research Exchange" docs (status unclear) |
| Curvenote / MyST | Yes (markup) | `@key`, `[@key; @key2]`, `[-@key]`, `{cite:p}`; DOI as key; .bib files | Markdown to HTML, PDF, JATS | .bib (BBT auto-export) | Fetches DOIs from doi.org at build time (network); slow with many uncached DOIs |

---

## Obsidian

Obsidian has no native citation support. Everything comes from community plugins, which are desktop only and need a running Zotero.

### Zotero Integration (obsidian-zotero-integration, by mgmeyers; listing name "Zotero Desktop Connector")
- **What it is:** The dominant Zotero-to-Obsidian bridge. GPL-3.0, free, desktop only. 3.2.1 (11 Aug 2024), 131 releases, about 586k downloads, 1.8k stars, 248 open issues. Maintainer is now listed as "Obsidian Community Archive". [observatory.md], [community.obsidian.md]
- **Requirements:** Better BibTeX. Zotero running. A Quick Copy style set ("select a quick copy style in Zotero and confirm you can copy a citation"). [GitHub README]
- **Citation features:** User-defined "Cite" commands, each bindable to a hotkey. A command opens BBT's CAYW picker (Zotero's red search bar) and inserts Pandoc `[@key]`, LaTeX `\cite{}`, a formatted citation, or a bibliography. Multi-cite works through the CAYW picker. Locators come from the CAYW picker (unverified details).
- **Literature notes:** "Import" formats use **Nunjucks** templates over item metadata (authors, tags, collections, abstract, citekey). Annotations import grouped by highlight colour. Image and area annotations are extracted with a bundled PDF utility. Re-import merges new annotations (persist blocks). [dsebastien notes]
- **Complaints:**
  - "Unexpected end of JSON input" when a BBT API change broke it (fixed in 3.1.5). [Obsidian forum 75213]
  - Zotero 8 (Feb 2026): "nothing was inserted… the plugin is no longer getting a usable citekey / format back". The fix was to enable the Zotero local API config flag. [Obsidian forum 111390]
  - "Formatted Citation is just pure text" with no link back to Zotero, and the bibliography must be placed by hand. [Obsidian forum 100674]
  - "Maintenance is slow… last release August 2024". [dsebastien notes]

### Citations (obsidian-citation-plugin, by hans)
- MIT, 0.4.5, about 239k downloads, last update about 4 years ago, scorecard "Caution". Reads an exported BibTeX/BibLaTeX or CSL-JSON file, so it works offline and Zotero need not run. [community.obsidian.md]
- Ctrl-Shift-O opens or creates a literature note. Ctrl-Shift-E inserts a literature-note link. Separate commands insert a Pandoc citation or a reference "description". Templates use variables (`{{citekey}}`, `{{title}}`, `{{authorString}}` and similar).
- Complaints: abandoned. Slow or blocking load on large libraries (forum thread on reloading; details unverified). No formatted (CSL) output.

### Pandoc Reference List (mgmeyers; now community archive)
- GPL-3.0, 2.0.25, about 89k downloads, last update about 3 years ago. Shows a formatted bibliography of the `[@key]` citations in the active note in a sidebar, using citeproc with an optional CSL style from a file or URL. Its Zotero mode reads through BBT/the local API. Hover shows "open in Zotero, open PDF, open DOI". [community.obsidian.md], [forum 100674]
- Lists Pandoc 2.11+ as a requirement (users say Pandoc is not strictly needed for the preview).
- **Complaint (2026):** items added to Zotero after a certain date show "no citation found". The cause is the plugin's bibliography cache, and the workaround is "click the @… refresh bibliography" (issue #151). [Zotero forum 133755], [Obsidian forum 111390]

### ZotLit (PKM-er/obsidian-zotlit, by aidenlx)
- **v2 (forum launch 25 Jul 2026), AGPL-3.0-or-later.** Reads the Zotero database **directly and read-only** using Node's built-in `node:sqlite`. v1 used `better-sqlite3`, which "broke with each Obsidian Electron update". It uses short-lived snapshots in `.zotlit-db-reads` when the data directory is on another drive. An optional Zotero companion add-on pushes live updates through a **localhost-only** notification server, and a Database Status panel shows whether recent changes have arrived. [GitHub], [forum 116454]
- Typing `@` inserts a citekey and `[@` a full Pandoc cluster. Citations render in CSL with hover popovers. It adds References and Cited-By sidebars and exports DOCX/HTML with a bibliography.
- Annotation side panel follows the active Zotero reader, with search, filter and **drag highlights into notes**. Clicking jumps to the PDF in Zotero. Batch create and update of literature notes. Templates in Liquid, Eta or JS, with a Template Data Explorer, a Workbench and "agent-assisted templates".
- Requires Obsidian 1.13.4+ including the *installer* version (a source of support friction). The plugin and the add-on must be updated together. The 2.2 beta's in-Obsidian PDF editing needs Zotero 10+.
- This is the closest analogue to Ibis's "closed-Zotero reading": sqlite, read-only, snapshot copy.

### Other Obsidian plugins (brief)
Zotero Link, Zotero Bridge, Zotero Sync (web API, read-only), Simple Citations (frontmatter literature notes), BibLib (one note per entry with CSL-JSON, DOI/ISBN lookup), Zotero Lib View, Citation Suite. [obsidianstats 2025-05-30]

---

## Logseq
- Built-in Zotero integration (file-graph version): type `/Zotero`, search, and Logseq creates a reference page with properties, attachment links and notes. Setup needs a **Zotero account, user ID and private API key** (web API), plus the local data directory for attachments. "Don't click 'Add all.'" Zotero notes "don't currently work". [Logseq blog]
- Citing: footnotes `[^1]` pointing to the reference page, or citekeys typed by hand for Pandoc export ("Pandoc syntax isn't compatible with wikilinks").
- Complaints: "Zotero Integration Isn't 'Privacy First' At All" (Apr 2022). Users asked for a local picker, noting CAYW "returns numeric IDs that can't easily become `zotero://` links" and "Zotero really needs a local client API". [discuss.logseq.com 6656] (Zotero 7+ now has a local API.) Status of Zotero in the newer Logseq DB version is unverified.

## Notion
- No native citation or bibliography feature (no source contradicts this; Notion AI source citations are a different thing).
- **Notero** (dvanoni, MIT): a Zotero add-on that syncs items in watched collections into a Notion database. Properties include *Full Citation* and *In-Text Citation* (from the Zotero Quick Copy style), *Citation Key* (needs BBT), and a Zotero URI. Notes sync, and annotations sync only after "Add Note from Annotations". The latest release needs **Zotero 10+**, and v1.2.3 covers Zotero 7-9. [GitHub notero]
- Pain: one-way and per-collection. Users still copy formatted text into pages by hand. "Manually added entries not syncing" threads. [Zotero forums]

## Roam Research
- No native citations. 2020-21 workflows used the *zotero-roam-export* add-on (one page per item, with metadata as nested bullets), BBT CAYW, or "scannable cite" Quick Copy. Complaints: friction, "mistakes mean starting over", no live formatting, metadata layout not customizable. [Zotero forum "Using Zotero with Roam"] The current Roam Depot extension (zoteroRoam by Alix Lahuec, web-API based) is **unverified** here.

## Tana
- No native integration. Feature request "Zotero integration" (Mar 2023, 21 votes, "Future Consideration", staff Nov 2024: possible as an extension). Users want two-way sync and annotation import like Obsidian's. [ideas.tana.inc]
- Workaround: a custom Zotero **export translator** producing "Tana Paste". Cmd-Shift-C (Quick Copy) then paste a node with supertag fields. [maggieappleton.com, Jan 2025]

## Craft
- **Unverified:** no citation or bibliography feature found. Users paste formatted references.

## Bear
- No add-on and no citation engine. The Zotero team's answer: paste BBT Pandoc citations and convert with Pandoc. Since Bear is Markdown, "flexible citations require manual markup". 2025 suggestions: Alfred workflows (ZotHero, "Supercharged Citation Picker", paid Alfred) or **Raycast** extensions. [Zotero forum 504018]

## Typora / iA Writer
- **Typora:** Markdown editor that exports through Pandoc. Users type `[@key]` and add `--citeproc --bibliography` to a custom Pandoc export. No in-editor citation rendering or picker (**unverified**).
- **iA Writer:** footnotes, no citation engine. The academic workflow is an external picker plus Pandoc (Alfred "Pandoc-Suite" thread). (**unverified** that nothing native exists as of v7.)

## Ulysses
- No citation support. Users draft in Ulysses and "move to Google Docs or Word for final editing, mainly because adding citations is easier there". They tried RTF scan ("underwhelming") and ODF scan ("couldn't get it working"), and suggested Zettlr instead. Out-of-date tutorials were a complaint. [Zotero forum 391880, Oct 2021]

## Scrivener (macOS/Windows; paid, about $59, unverified)
- Settings > General > Citations picks a bibliography manager. **Cmd-Y** switches to it. You copy a *temporary citation* and paste it back, then resolve at compile time. [L&L wiki 132295]
- **Bookends (macOS/iOS, paid):** press Control twice in Scrivener for a floating citation dialog. Compile to DOCX (Word plugin) or RTF (Nisus/Mellel), or scan in Bookends.
- **Zotero RTF Scan:** Quick Copy "rtf-scan" style, Shift-Cmd-C, compile to RTF, then Tools > RTF Scan. Markers: `{Smith, 2009}`, `{Smith et al., 2009}`, `{Smith, 2009, 10-14}`, `{Smith, "Title", 2009}`, `{Jones, 2005; Smith, 2009}`, and `{Bibliography}` for placement. A verify step resolves ambiguous matches. [zotero.org/support/rtf_scan]
  - Limits: "can't use prefixes, suffixes, and locator… numbers". Ambiguity. Footnote styles need a real word processor. Unicode author names fail ("10+ years… fails on Unicode characters in author names", dstillman, Dec 2020). [L&L wiki], [Zotero forum 369887]
- **ODF-Scan** (Zotero 7+ plugin): "scannable cite" markers like `{ | Smith, 2009 | p. 10 | | zu:123:ABCD }` or Pandoc keys. Compile to ODT, scan, and get **live** LibreOffice/Word fields. More robust, but needs LibreOffice. (Marker format partly unverified.)
- **Pandoc + BBT:** `[@key]` in the text, BBT auto-exported .bib or CSL-JSON, compile to MultiMarkdown with Pandoc post-processing (`--citeproc --csl`). The BBT Pandoc filter can produce live Zotero fields in DOCX (Zotero must be open). Most setup, with path pitfalls.
- **EndNote:** temporary citations `{Adolphs, 2009 #3521}`, then Format Paper scan.

## Google Docs
- **Native (since 23 Sep 2020):** Tools > Citations sidebar. Pick a source type and add metadata by hand or by URL/ISBN lookup. Hover a source and click Cite. Insert bibliography at the cursor. **Only MLA 8, APA 7, Chicago author-date 17.** Generated words ("Bibliography", "edited by") are English only. For a page number you replace a "#" placeholder by hand. [Google support 10090962], [Workspace blog]
- **Zotero:** through the browser Connector plus desktop Zotero. **Ctrl-Alt-C** (Win/Linux) or **Ctrl-Cmd-C** (Mac) opens the dialog. Type "p.34" for a locator and "ibid" for the last cited item. Cite options hold prefix, suffix and sorting. Citations store zotero.org links and become unlinked if dragged. With 100+ citations, updates take "up to about 10 seconds". [zotero.org/support/google_docs] User complaint (Apr 2025): "Zotero is updating your document. Please wait…" stays up a long time, network checks happen even offline, "a killer performance issue", Paperpile is faster. [Zotero forum 123834]
- **Paperpile:** Google Docs-first add-on (also Word). About $2.99/mo academic plan (Capterra). Complaints: occasional bad imports, web titles "often come out weird". [Capterra]

## Microsoft Word built-in (Source Manager)
- References > Citations & Bibliography: choose a style (APA, Chicago, GOST, IEEE, ISO 690, MLA and others, about 10 bundled), **Insert Citation**, Add New Source or **Add New Placeholder** (cite now, fill in later). Manage Sources has a Master List (per install, an XML file) and a Current List (per document). Citations can have page numbers added, can be converted to static text, and bibliography fields update. [support.microsoft.com]
- Weaknesses: "No PDF attachments", "no sync across devices", "bundled styles are limited", "a typo… has to be corrected in every document individually", "Switch computers and your source list is gone", fine up to "~10 sources". [acurio.ch] Custom styles mean hand-written XSL (BibWord).

## LibreOffice Writer built-in
- Tools > Bibliography Database (a dBase table) or entries stored in the document. Insert > Indexes and Tables > Bibliography Entry (from document or database by "Short name"), then insert a Bibliography index. Formatting is through index styles and no CSL. [help.libreoffice.org]
- Weaknesses: dated UX and few styles. Identifier/"Short Name" confusion described as "a candidate for the longest unreported and unfixed bug" (2013). [Linux Magazine] Most users use Zotero's LibreOffice plugin or JabRef's LO integration instead. ask.libreoffice.org threads ("Why is the built in bibliography so inefficient?") were blocked by bot protection and not read.

## Apple Pages
- No citation feature and no plugin API. "Neither Pages nor Scrivener have ever supported third-party plugins" (Zotero, 2020). Zotero offers no Pages path apart from pasting static bibliography text. Bookends has **Biblio > Scan Open Apple Pages Document**, with reports of it breaking across versions. [Zotero forum 369887], [sonnysoftware forum] EndNote's Pages support (Pages '09 era) did not survive into modern Pages (**unverified**).

## Manuscripts.io
- A Mac scholarly writer (1.0 about 2015) with a built-in citation tool, BibTeX/EndNote XML/RIS import and deep Papers integration. Atypon acquired it (about 2017), open-sourced it and rebuilt it as a browser-based collaborative editor. [eLife Labs 2016], [Manuscripts blog Oct 2019] Today it is a publisher-side Atypon product, not a consumer app (**current status unverified**).

## Authorea
- Online collaborative editor (Atypon/Wiley) with a cite tool that searches by title, DOI or PubMed, imports Zotero/Mendeley/EndNote libraries and BibTeX, and switches styles (support article titles). Its support URLs now redirect to Atypon "Research Exchange Preprints" docs, so the product's state is **unverified**.

## Curvenote / MyST Markdown
- Open-source MyST (`mystmd`). Syntax: `@key` (narrative), `[@key]` and `[@a; @b]` (parenthetical, with prefix and suffix), `[-@key]` (year only), and Sphinx roles `{cite:p}` and `{cite:t}`. A **DOI can be used as the key** (`@10.1093/...`). Any `*.bib` in the project is used, plus a frontmatter `bibliography:` list. Unknown DOIs are **fetched from doi.org** at build time and cached, and `--doi-bib` writes `myst.doi.bib` for offline builds. "Many uncached citations can slow the build." Hover panels in HTML output. [mystmd.org/guide/citations] Curvenote's editor UI is not covered here (**unverified**).

---

## Cross-cutting findings

1. **Markdown apps converge on one model:** Pandoc `[@key]` in the text, a BBT auto-exported .bib or CSL-JSON, and a picker from *somewhere else* (BBT CAYW, Alfred/Raycast, Obsidian plugins). An app-independent picker that types Pandoc keys is exactly the gap for Bear, Typora, iA Writer, Ulysses, Craft and Logseq.
2. **The picker is the fragile part.** Every Obsidian break in 2024-26 traced to BBT API changes, the Zotero 8 citekey and local-API changes, or stale caches. ZotLit moved to read-only sqlite with snapshots to survive.
3. **Rendered preview inside the editor** (Pandoc Reference List, ZotLit hover/sidebar) is valued because raw `[@key]` is unreadable while drafting.
4. **Literature notes and annotation import** (templates plus highlight import, re-sync without clobbering edits) is the most-loved feature in PKM tools and the top request in Tana and Logseq.
5. **Scan workflows** (RTF/ODF Scan, Bookends, EndNote) exist because apps like Pages, Scrivener and Ulysses have no plugin API. Users find them fragile: no locators in RTF Scan, Unicode failures, ambiguous matches, outdated tutorials.
6. **Built-in word-processor citation tools** (Word, LibreOffice, Google Docs) are fine for about 10 sources and three styles. They lack a shared library, sync, CSL and good locator UX.
7. **Privacy:** Logseq's web-API requirement was explicitly criticised. Local-only access is a selling point (ZotLit says it "does not send your data to any external service").

## Lessons for Ibis

| Feature or pain point | Verdict | What Ibis should do |
|---|---|---|
| App-independent picker for Markdown editors (Bear, Typora, iA Writer, Ulysses, Craft, Logseq) | **Adopt (core pitch)** | Make "insert `[@key]` into any app" the headline. Document per-app recipes. These users currently need paid Alfred workflows or nothing. |
| Pandoc cluster syntax (`[@a, p. 4; @b]`, `[-@key]`, prefix and suffix) | **Adopt** | Planned page numbers and multiple references should emit exact Pandoc cluster grammar, with MyST and Typst variants. Escape per target. |
| Fragility from BBT and Zotero API changes (Zotero 8 local API, citekey migration) | **Adopt-rethought** | Read Zotero's native citation key field and BBT keys. When the local API is off, or the key source changed, show a clear `LoadWarning` with the exact fix (for example, enable the local API setting), never empty output. |
| Stale caches ("no citation found" for new items) | **Adopt-rethought** | Reload on change, show "last loaded" time and item count in the picker, and give a manual refresh. Never show silently stale results. |
| Read-only sqlite with snapshots (ZotLit) | **Adopt-rethought** | Validates Ibis's planned closed-Zotero reading. Copy or snapshot the DB (or open it immutable/read-only), never take write locks, and handle Zotero schema versions with explicit warnings. |
| Annotations import and literature-note templates | **Complement / later** | Matches the planned "citing Zotero highlights". Ibis could copy a highlight plus its citation as data templates (no code), but should leave note generation and re-sync to Obsidian and ZotLit. |
| Rendered preview of keys | **Adopt (small)** | The planned CSL preview in the picker covers "what am I citing?". Skip document-wide reference sidebars (editor plugins do that). |
| Formatted citations as plain text vs. rich text | **Adopt** | Users complain "Formatted Citation is just pure text". Ibis's planned plain plus rich-text (HTML/RTF) clipboard fixes pasting into Pages, Craft, Notion and Bear. |
| Scan workflows (RTF Scan, ODF Scan scannable cite) | **Adopt-rethought (cheap)** | Offer an output template for Zotero "scannable cite" / ODF-Scan markers so Pages, Scrivener and Ulysses users can scan to live citations later. Note that RTF Scan can't carry locators. Templates stay data. |
| Scrivener Cmd-Y "bibliography manager" hook | **Complement** | Ibis can be set as Scrivener's citation app (any app path). Test and document that it works. |
| Google Docs and Word live-field citations | **Skip for now** | Live, refreshable fields need the Zotero add-ins (the planned word-processor add-ins come later). For now give formatted rich text and say clearly it is static. |
| Built-in Word, LibreOffice and Google Docs source lists | **Skip** | Don't import from or write to them. They're small and per-document. Maybe later read Word Sources.xml as a source (low value). |
| Web API key requirement (Logseq) | **Skip** | Stay local-only. Use privacy as a differentiator versus Logseq and Notero. |
| Notion, Tana and Roam structured paste | **Complement (later)** | A data template could emit Tana Paste or Markdown-with-properties for one item, which is cheap and local. Two-way sync is out of scope. |
| DOI-as-key and network DOI fetching (MyST) | **Skip by default** | Only through the planned opt-in verification ADR. Never auto-fetch. |
| Speed complaints (Google Docs plus Zotero about 10 s, plugin reloads) | **Adopt** | Keep the picker instant on 10k+ item libraries. Publish a latency budget and test with large fixtures. |
| Abandoned plugins (hans Citations, mgmeyers plugins archived) | **Opportunity** | A maintained, editor-agnostic picker is an alternative for about 800k+ plugin installs whose plugins have stalled. Docs should show Obsidian users how Ibis plus Pandoc Reference List or ZotLit fit together. |

## Sources

- https://github.com/mgmeyers/obsidian-zotero-integration
- https://community.obsidian.md/plugins/obsidian-zotero-desktop-connector
- https://observatory.md/plugins/obsidian-zotero-desktop-connector
- https://notes.dsebastien.net/30+Areas/33+Permanent+notes/33.02+Content/Zotero+Integration+plugin+for+Obsidian
- https://forum.obsidian.md/t/zotero-integration-unexpected-end-of-json-input/75213/3
- https://forum.obsidian.md/t/zotero-plugin/111390
- https://forum.obsidian.md/t/citing-a-zotero-paper-with-a-link-to-zotero-adding-it-to-references-best-way/100674
- https://community.obsidian.md/plugins/obsidian-citation-plugin
- https://community.obsidian.md/plugins/obsidian-pandoc-reference-list
- https://forums.zotero.org/discussion/133755/
- https://github.com/PKM-er/obsidian-zotlit
- https://forum.obsidian.md/t/zotlit-v2-zotero-integration-for-obsidian/116454
- https://www.obsidianstats.com/posts/2025-05-30-zotero-plugins
- https://blog.logseq.com/citation-needed-how-to-use-logseqs-zotero-integration/
- https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656
- https://github.com/dvanoni/notero
- https://forums.zotero.org/discussion/comment/364766 (Using Zotero with Roam)
- https://ideas.tana.inc/posts/67-zotero-integration
- https://maggieappleton.com/tana-zotero
- https://forums.zotero.org/discussion/comment/504018/ (Bear)
- https://forums.zotero.org/discussion/comment/391880 (Ulysses)
- https://forum.literatureandlatte.com/t/using-scrivener-with-reference-software-wiki/132295
- https://www.zotero.org/support/rtf_scan
- https://forums.zotero.org/discussion/comment/369887 (RTF Scan, Pages, Scrivener)
- https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=23049 (Bookends and Pages)
- https://support.google.com/docs/answer/10090962
- https://workspaceupdates.googleblog.com/2020/09/citations-bibliography-google-docs.html
- https://www.zotero.org/support/google_docs
- https://forums.zotero.org/discussion/123834/zotero-very-slow-on-google-docs-as-opposed-to-ms-word
- https://www.capterra.com/p/233181/Paperpile/
- https://support.microsoft.com/en-us/office/add-citations-in-a-word-document-ab9322bb-a8d3-47f4-80c8-63c06779f127
- https://acurio.ch/en/blog/create-a-bibliography-in-word.md
- https://help.libreoffice.org/latest/gu/text/swriter/guide/indices_literature.html
- https://www.linux-magazine.com/index.php/Online/Blogs/Off-the-Beat-Bruce-Byfield-s-Blog/The-oldest-bug/(language)/eng-US
- https://elifesciences.org/labs/0f2f45d5/writing-scholarly-documents-with-manuscripts
- https://manuscripts-io-blog.onrender.com/a-brief-retrospective/
- https://support.authorea.com/en-us/category/cite-r1vanh (now redirects to Atypon docs)
- https://mystmd.org/guide/citations
