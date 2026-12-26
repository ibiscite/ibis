# 09 — Niche and non-academic uses of a fast "find a source, drop a correct reference anywhere" tool

Research date: 2026-10-19. Scope: communities outside academic paper-writing that cite or reference sources, what they use today, what they complain about, and whether Ibis's engine (local read-only libraries + search + CSL/key output + insertion into the active app) could serve them with **small** additions (a source type, an output template, a destination profile, a locator label) without sprawl.

Method: web search plus reading of official docs, Zotero forums, Wikimedia meta/Phabricator, vendor pages, Logos/Accordance forums and blogs. Reddit was poorly indexed by the search tool for these topics; where a claim rests on a single vendor page or could not be checked, it is marked **unverified**. Quotes are short and sourced.

---

## Summary table

| Niche | How they cite today | Main pain | Fit for Ibis | Smallest useful addition | Verdict |
|---|---|---|---|---|---|
| Wikipedia / wiki editors | `{{cite web}}`/`{{cite journal}}` templates, VisualEditor + Citoid auto-fill, ProveIt gadget, Zotero "Wikipedia Citation Templates" export | Citoid fails on non-English and non-academic sites; reusing named refs is hard in wikitext mode | **High** | A `wikitext` output template (`<ref>{{cite …}}</ref>`) with wikitext escaping | Adopt (top 3) |
| Game/lore/fandom wikis | Per-wiki templates (`{{Cite|quote|speaker|game}}`, `{{Cite Episode}}`) | Templates differ per wiki; mostly typed by hand | Medium | User-defined template (data) per wiki; same mechanism as above | Adopt as user template, no bundled wiki templates |
| Slides (PowerPoint, Keynote, Google Slides, Beamer, reveal.js/Quarto) | Hand-typed cites; Zotero Quick Copy; parallel Word doc for the bibliography; Beamer/Pandoc for LaTeX/Markdown users | No Zotero PowerPoint plug-in ("very unlikely to happen", Zotero dev 2018); manual bibliography slide | **High** | Destination profile for slide apps (short rich-text cite), plus "bibliography of what I cited this session" | Adopt (top 3) |
| Software engineers (comments, READMEs, docs) | Free-text refs in docstrings ("References" sections), DOIs, `CITATION.cff`, duecredit, Zenodo DOIs, SWHIDs | No tool links code comments to a library; formats are ad hoc | **High** | `markdown-link` and `code-comment` templates; read `CITATION.cff` as a source (later) | Adopt templates now; CFF source later |
| Data scientists (dataset citation) | DataCite DOIs, repository "cite as" boxes, CFF `type: dataset` | Data rarely cited formally; metadata scattered | Medium | Nothing new beyond CSL `dataset` type and CFF source | Complement (rides on CFF) |
| Journalists / fact-checkers | Hyperlinks in copy, source logs (spreadsheets), Hunchly capture, archive.org / perma.cc links | Link rot (≈ half of SCOTUS-cited links dead, 2013 study); keeping a source log | Medium | `linked-title` rich-text template that prefers an archived URL when the record has one; local "cited this session" log export | Complement (small) |
| Policy / think-tank writers | Word/Google Docs footnotes (Chicago notes), Zotero plug-ins | Google Docs footnote glitches; long reports with many notes | Medium | Already roadmap (formatted CSL, word-processor add-ins) | Covered by roadmap |
| Clinicians / EBM | PubMed "Cite" (NLM/AMA/APA), Vancouver numbered refs in slides and letters, guideline citing | Numbered styles need a document; slides again; quick lookup by PMID | Medium | Search by PMID/DOI in the local library; Vancouver/AMA already in bundled CSL | Adopt (tiny) |
| Lawyers / law students (Bluebook, OSCOLA, Indigo Book) | Westlaw/Lexis copy-cite, Bestlaw extension, Juris-M (CSL-M), Clearbrief ($300/user/month), manual | Short forms (*id.*, *supra*, hereinafter), jurisdiction rules, ibid. control; Juris-M is "mostly a one-person project" | Low (for full legal); Medium for secondary sources | None beyond CSL; maybe read a Juris-M database (fork of Zotero) as an experiment | **Out of scope** for legal-specific rules |
| Patent writers | Docket/IDS tools (Max-IDS etc.), USPTO forms | IDS tracking across families, not in-text citation | Low | None (CSL `patent` type already renders) | Out of scope |
| High-school students (MyBib, EasyBib) | Web generators, copy-paste bibliography | Ads, upsells, error-prone scraped metadata, no in-document citing | Low (no local library) | None; at most a RIS/CSL-JSON import (already planned) | Out of scope as a target |
| Religious scholars (Bible/Qur'an) | Logos/Accordance "Copy as citation", Quran Word add-ins, CSL suffix "John 3:16" | Verse references are locators, not items; partial-verse copy; styles disagree | Medium | `verse`/`chapter` locator labels (CSL already has them); optional book-abbreviation table (data) | Adopt locators; skip verse text |
| Genealogists (Evidence Explained) | RootsMagic/Legacy source templates, free-form footnote/short/bibliography | EE has hundreds of variants; templates don't survive GEDCOM | Low | None | Out of scope |
| Musicians / film / podcast (timestamps) | "(Title, 12:34)" by hand; Zotero locator in Word plug-in | No timestamp field in Zotero (request April 2026) | Medium | `timestamp` locator label (CSL 1.0.2 has it) | Adopt (tiny) |
| Podcasters (show notes) | Paste links, AI show-notes generators | Gathering links per episode | Medium | `markdown-link` template + session bibliography | Rides on other items |
| Teachers making slides / handouts | Same as slides; often Google Slides | Same | Medium | Same as slides | Rides on slides |
| Quote collectors (Readwise, Kindle highlights) | Readwise, Kindle notebook export, Zotero annotations | Kindle has locations not pages; Readwise is paid, cloud, no Zotero link | Medium | Cite Zotero annotations (already on roadmap) + `location` locator | Covered by roadmap |
| Bookmark managers (Raindrop, Zotero as bookmarks) | Raindrop collections; some use Zotero for web pages | Raindrop has no citation output; users ask for Raindrop→Zotero | Low–Medium | Possibly Netscape bookmark HTML / Raindrop export as a source (wild) | Experimental only |
| PKM (Obsidian, Logseq, Notion) | Citekeys, Zotero Integration, `zotero://` links | Covered in report 04 | High | `zotero://select` / `open-pdf` deep link in templates | Adopt (tiny) |
| Anki flashcards with sources | Manual "Source" field, Zotero→Obsidian→Anki chains | Back-links to exact passage | Medium | Same deep-link template; nothing Anki-specific | Rides on deep links |

---

## Per-niche notes

### 1. Lawyers and legal citation (Bluebook, OSCOLA, Indigo Book)

**How they cite.** Practising lawyers copy citations from Westlaw/Lexis ("copy with reference"), use browser helpers such as **Bestlaw** (Chrome/Firefox toolbar for Westlaw and Lexis; "one-click Bluebook citations, for federal cases only", plus one-click copy of citations, titles and docket numbers; Pro $5/month in 2015 — current pricing unverified), and brief-checking products. **Clearbrief** is a Word add-in (Windows, Mac, Word Online) that cite-checks case law against LexisNexis or Fastcase/vLex, finds record support for factual sentences, hyperlinks the brief to the record and builds a table of authorities; Solo $300/user/month (from a third-party review; unverified against vendor). Academics and students use **Juris-M** (Zotero fork with CSL-M, multilingual and jurisdiction-aware legal styles, Indigo Book style).

**Pain points.**
- Zotero devs: Bluebook CSL is "OK for secondary sources" but can't fully handle legal documents; the team "just [doesn't] have the domain knowledge to build and support these specialized features" (Zotero forum, 2018).
- Juris-M first impressions: "The JM interface for setting document preferences is really confusing"; installing it re-pointed the Word plug-in and "breaks my existing setup"; abbreviations came from Medline, not Bluebook.
- Juris-M is "mostly a one-person project" (its developer, 2019).
- "Hereinafter" short forms don't work reliably in Bluebook/Indigo styles (forum threads 2022–2024).
- OSCOLA users want to suppress *ibid.* per citation because hand-written notes between two Zotero notes produce wrong *ibid.*; Zotero maintainers declined to add the option (2016).
- Link rot: about half of the links in U.S. Supreme Court opinions no longer lead to the cited material (Zittrain et al., reported 2013); perma.cc exists because of this.

**Fit.** Legal citation is position- and document-dependent (*id.*, *supra*, short forms, signals, parallel cites, TOA). Ibis's out-of-document output can only label these as provisional (ADR 0007 already says so). Full legal support would need CSL-M, abbreviation lists and document state. **Out of scope.** Ibis still serves law students citing secondary sources with the bundled Bluebook/OSCOLA CSL styles; nothing extra needed.

### 2. Journalists and fact-checkers

**How they cite.** In-copy hyperlinks; a source log (spreadsheet or doc) per story; capture tools such as **Hunchly** (auto-captures every page visited during an investigation, logs sources, tags; 30-day trial, paid; platform list not on the page we read); archived copies via the Wayback Machine or perma.cc; verification checklists.

**Pain points.** Link rot and silently changed pages; keeping the log up to date; proving what a page said when it was cited. These are capture/archiving problems that require network access and a browser, not citation formatting.

**Fit.** Partial. Ibis can (a) insert a clean hyperlinked title ("Title — Outlet, date") into any editor, (b) prefer an archived URL when the record already has one (e.g. a Zotero snapshot, an `archive` field or a URL in Extra — no fetching), and (c) keep a local, opt-in "cited this session" log the user can export as CSL-JSON. Capture and archiving: **skip** (network, scope).

### 3. Wikipedia editors

**How they cite.** Citation templates (`{{cite web}}`, `{{cite journal}}`, `{{cite book}}`) inside `<ref>` tags, named refs for reuse. VisualEditor's **Citoid** fills templates from a URL/DOI/ISBN using Zotero translators on Wikimedia servers. **ProveIt** is a gadget for editing and reusing references in wikitext. Zotero has a "Wikipedia Citation Templates" export format usable as Quick Copy (Ctrl/Cmd-Shift-C or drag-and-drop), and requires an accessed date for web pages.

**Pain points.**
- Citoid relies on Zotero translators that favour English-language academic sources; it "fails to recognize the required metadata, in whole or in part" on many non-English and non-academic sites (Wikimedia research page). Two of French Wikipedia's top 15 cited domains were unsupported.
- Reusing an existing named reference in wikitext mode is hard; the Phabricator task (T164954) is frozen because wikitext lacks the reference metadata VisualEditor has.
- Recurring Community Wishlist items: a mini-editor for citations, a new reference-filling tool.

**Fit.** **High and cheap.** Editors who keep sources in Zotero or BibTeX can search locally and paste a correct `<ref name="key">{{cite journal |…}}</ref>` into the browser edit box, or a bare `<ref name="key" />` for reuse. This is an output template plus a wikitext escaper (`|`, `=`, `}}`, `<`), not a new engine. Mapping CSL fields to template parameters is data. Ibis never touches the wiki (no network).

### 4. Game, lore and fandom wikis

Wikis such as Zelda Wiki use their own templates: `Text.<ref>{{Cite|I AM ERROR.|Error|TAoL}}</ref>`, plus `Cite Book`, `Cite Episode`, `Cite Manual`, `Cite Track`, `Cite Web`. Sources are games, episodes and guides, usually not in anyone's Zotero.

**Fit.** Medium-low. The same template mechanism lets a wiki community ship a template file (data) that maps fields to their template; Ibis should not bundle per-wiki templates. Useful mostly to the few who track episodes/games in Zotero (Zotero has `videoRecording`, `tvBroadcast`, `computerProgram`/game types).

### 5. Patent writers

Patent practice revolves around Information Disclosure Statements (IDS), prior-art tracking across patent families and docketing (e.g. Max-IDS and similar vendor tools; specifics unverified). In-text citation inside the specification is rare and simple ("U.S. Pat. No. …"). **Out of scope**; CSL's `patent` type already renders patents in any style.

### 6. Policy and think-tank writers

Long reports in Word or Google Docs with Chicago notes, often hundreds of footnotes; Zotero's Google Docs integration has had footnote problems (e.g. forum thread "Zotero is no longer making footnotes in Google Docs"). Their needs are the core roadmap: formatted CSL citations, footnote-aware insertion and later word-processor add-ins. Nothing niche to add. Note: footnote styles are context-dependent (ibid., short notes); Ibis's provisional label matters here.

### 7. High-school students (MyBib, EasyBib)

Web generators: paste a URL/ISBN, get MLA/APA, copy the bibliography. MyBib: free, thousands of styles, data stored locally in the free tier (clearing browser data can erase work), Plus $24/year; **no word-processor plug-in** for live citing; accuracy drops for chapters, datasets and media (third-party review). EasyBib is criticised for ads and upsells. Students rarely have a local library, which Ibis requires. **Not a target audience.** If a MyBib/EasyBib export is RIS or BibTeX (MyBib exports BibTeX/RIS — unverified), the planned RIS/CSL-JSON sources already cover it.

### 8. Clinicians and evidence-based medicine

PubMed's "Cite" button gives NLM/AMA/APA/MLA strings; clinicians paste them into slides, case reports, letters and guidelines; Vancouver and AMA numbered styles dominate. Reference managers are common among residents writing papers but rare for daily clinical teaching (library guides; no strong forum evidence found — unverified). Pains: numbered styles need a document context; slides; quickly finding "that trial" by PMID or acronym.

**Fit.** Medium. Make PMID, PMCID and DOI searchable in the local index (Zotero stores PMID in Extra for many items); show provisional numbering clearly. Everything else is the slides item.

### 9. Software engineers

**How they cite.** Docstring "References" sections (numpydoc/scikit-learn style, `.. [1] Author, "Title", Journal, Year. DOI`), DOIs or arXiv links in comments, README "How to cite" sections, `CITATION.cff` (GitHub shows "Cite this repository" with **APA and BibTeX** only; `preferred-citation` redirects to a paper; `type: dataset` supported), Zenodo DOIs per release, Software Heritage IDs (SWHIDs, which can point to individual lines), biblatex-software, and **duecredit** (Python; `@due.dcite(Doi(...))` decorators; reports only references for code actually run; exports BibTeX; README last updated 2024 — activity unverified).

**Pain points.** Formats are ad hoc; no tool connects "the paper in my library" to "the comment in my code"; GitHub's widget only offers two formats; repo URLs are not persistent identifiers (ZBW guidance).

**Fit.** **High.** Two templates do most of the work:
- `markdown-link`: `[Vaswani et al. 2017](https://doi.org/…)` for READMEs, issues, PRs, chat.
- `code-comment`: one-line plain reference with DOI, prefixed per destination (`#`, `//`, `--`, `;`), chosen by destination profile (editor/terminal) or user choice. Must escape comment terminators (`*/`, `-->`).
Later: read `CITATION.cff` files as a source (YAML → CSL item; small, data-only; the format is a published schema) so developers can cite the software they depend on from the same picker. Writing CFF files is out of scope (Ibis never writes sources; generating a `references:` block to the clipboard is fine).

### 10. Data scientists and dataset citation

Dataset citation runs through DataCite DOIs, repository "cite as" boxes and CFF `type: dataset`; surveys repeatedly find data is under-cited (DataCite/CODATA literature). Ibis needs nothing special: CSL has a `dataset` type, and the CFF source above covers repositories. **Complement, no new work.**

### 11. Religious scholars (scripture)

**How they cite.** Bible software does this well inside its own walls: **Accordance** "Copy as Citation" (text as paragraph or lines, quotes, reference in parentheses after or above the text, translation abbreviation, en-dash ranges since 8.3.1); **Logos** "Copy Bible Verses" with formatting codes (users complain they "can't copy partial verses" and the codes are limited). Qur'an Word add-ins insert Arabic text with surah:ayah references and translations (one on Microsoft Marketplace; reads and changes the document and uses the internet). In Zotero, the advice is: one item per Bible translation, verse reference typed into the citation suffix (Zotero forum, 2020).

**Fit.** Medium, and only for the **reference**, not the text. The verse is a locator: CSL already defines `verse`, `chapter`, `book`, `canon` locator labels, and SBL-style book abbreviations could be a data table (normalise "Jn 3:16" → "John 3:16" per style). Verse text lookup needs bundled translations with licensing issues: **out of scope**.

### 12. Genealogists (Evidence Explained)

Genealogists cite in genealogy programs (RootsMagic, Legacy, Family Tree Maker), which ship EE-based source templates or free-form templates with Footnote / Short Footnote / Bibliography fields plus per-citation "source details". EE templates don't survive GEDCOM export, so many use free-form. Zotero maintainers say Zotero "can't even theoretically follow the ESM style precisely" (dozens of new fields and item types; about 13 variants for U.S. census alone). Genealogists mainly write inside those programs, not Word. **Out of scope.**

### 13. Musicians, film and podcast (timestamps)

Citing a moment in a recording ("Title, 12:34"). Zotero has no timestamp field; a forum request (April 2026) to add one was answered with "enter it as a locator in the word processor plug-in". CSL 1.0.2 includes a `timestamp` locator. **Fit: tiny.** Add `timestamp` to Ibis's locator labels (with a forgiving `mm:ss`/`h:mm:ss` parser that rejects nonsense rather than guessing).

### 14. Podcasters (show notes) and newsletter writers

Show notes are Markdown/HTML link lists, increasingly AI-generated from transcripts. Pain: collecting the links mentioned. Ibis fit: `markdown-link` template + "bibliography of this session" as a Markdown list. No podcast-specific work.

### 15. Teachers and presenters (PowerPoint, Keynote, Google Slides, Beamer, reveal.js)

- Zotero has no PowerPoint plug-in; a 2018 request was answered "very unlikely to happen" — use Quick Copy. Workarounds: build a parallel Word document to generate the bibliography and paste it on the last slide, with "the hassle of manually alphabetizing" and risk of mismatch.
- **CitePoint** (May 2026): experimental community PowerPoint add-in for Windows + Zotero 8, APA/Chicago/IEEE, slide-level numeric references; v0.1.24; one enthusiastic reply.
- reveal.js has no bibliography; one author scrapes `data-citation-key` attributes and runs Pandoc to build `references.html`. Quarto and Beamer users already get citations from Pandoc/BibLaTeX keys (Ibis already outputs those).

**Fit.** **High.** Ibis's planned rich-text insertion is exactly what slide users lack. Two small additions: a slide destination profile (short author-date or number, rich text, no trailing newline), and a "session bibliography" command that formats every reference inserted since the session started (or since the user reset) for a final slide. Numbered styles stay provisional; the session order gives sensible numbers.

### 16. Quote collectors (Readwise, Kindle highlights)

Readwise syncs Kindle and other highlights to PKM tools; it is paid and cloud-only ("no offline desktop app", Raindrop feedback thread). Kindle uses locations, not pages; Zotero users add "Medium: Kindle" in Extra and still fight styles; some prefer Calibre locations (Zotero forum, 2019–2023). Fit: the roadmap item "cite Zotero highlights" covers quotes stored in Zotero; add a `location` (e-book) locator label only if CSL has it — it does not (CSL has no Kindle-location label; use `section`/`paragraph` or a custom label rendered via suffix). Importing Kindle `My Clippings.txt` as a source is a **wild idea**, not core.

### 17. Bookmark managers (Raindrop, Zotero as bookmarks)

Users like Raindrop for collecting and Zotero for academic work, and ask for a filtered Raindrop→Zotero import (Raindrop feedback board). Some use Zotero itself as a bookmark manager (old forum threads). Fit: Ibis's Zotero source already covers people who bookmark in Zotero. Reading Raindrop or browser bookmark exports as a source is possible (Netscape bookmark HTML is a de facto standard) but it pulls Ibis toward being a launcher for links. **Experimental only.**

### 18. PKM and Anki

Covered in report 04 for PKM. Anki users want a card's source field to link back to the exact paper or passage (Obsidian forum; chains Zotero → Mdnotes → Obsidian → Anki). Fit: a template variable for the Zotero deep link (`zotero://select/library/items/KEY`, and `zotero://open-pdf/...` for annotations) makes any destination, Anki included, link back. Nothing Anki-specific.

---

## Lessons for Ibis

| Feature / pain | Action | Why |
|---|---|---|
| Wikipedia `{{cite …}}` output | **Adopt** as a bundled output template + wikitext escaper | Zotero proves demand (it ships the export); Citoid misses non-academic sites; local library + paste works in any edit box; pure data. |
| Per-wiki / per-community templates | **Adopt-rethought**: user templates only, documented schema | Avoid maintaining dozens of wiki dialects; templates are data, never code. |
| Slides: no PowerPoint/Keynote/Google Slides citing | **Adopt** a slide destination profile + session bibliography | Biggest unmet need outside papers; reuses planned rich-text insertion. |
| Session bibliography ("what I cited") | **Adopt** (local, in memory; explicit export) | Serves slides, podcasts, journalists' source logs, newsletters. Keep it in-memory by default; persisting it is opt-in, never library writes. |
| Markdown link output | **Adopt** | READMEs, issues, chat, show notes, blogs; trivial template. |
| Code-comment output | **Adopt** with per-language comment prefix and terminator escaping | Developers cite papers in docstrings with no tooling; small. |
| `CITATION.cff` as a source | **Adopt later** (after RIS/CSL-JSON) | Small published schema; lets people cite software/datasets they depend on. Read-only. |
| Locator labels: timestamp, verse, chapter, paragraph, section | **Adopt** (extend planned page-number field to CSL locator labels) | CSL already supports them; serves media, scripture, legal paragraphs, e-books. |
| PMID / PMCID / DOI / ISBN search | **Adopt** | Clinicians and Wikipedians think in identifiers; local index only. |
| Zotero deep links in templates | **Adopt** | Lets Anki, PKM, task apps link back; one template variable. |
| Archived URL preference in link output | **Complement** (use only data already in the record) | Helps against link rot without network use. |
| Legal short forms, CSL-M, TOA, cite-checking | **Skip** | Document-dependent, jurisdiction-specific; Zotero itself declines; Juris-M exists. |
| Scripture verse text | **Skip** | Licensing and data size; Logos/Accordance do it. Reference normalisation as data is fine. |
| Genealogy EE templates | **Skip** | Users live in genealogy programs; EE variants explode. |
| Web metadata scraping (Citoid-like), archiving, page capture | **Skip** | Network and scope; Zotero Connector already does it. |
| Student generators (MyBib/EasyBib) | **Skip** as target | No local library; covered indirectly by RIS/CSL-JSON import. |

---

## Ranked shortlist: best value for little complexity

1. **Session bibliography** — "copy references for everything I inserted this session" in any style, plain/rich/Markdown. Serves slides, teachers, podcasters, newsletters, journalists' source logs. In-memory, explicit reset. *Complexity: low (list of record IDs + existing formatter).*
2. **Slide destination profile** (PowerPoint, Keynote, Google Slides, LibreOffice Impress): short rich-text cite, no paragraph break, provisional numbering by session order. *Low; profiles are data.*
3. **Wikipedia template output** `<ref name="…">{{cite …}}</ref>` and reuse form `<ref name="…" />`, with wikitext escaping and field mapping as data. *Low–medium (mapping table + escaper + tests).*
4. **Markdown link output** `[Author Year](https://doi.org/…)`, falling back to URL, then plain text with a warning. *Very low.*
5. **Locator labels beyond pages** (timestamp, verse, chapter, section, paragraph, line) using CSL's own list; reject unparseable input with a clear message. *Low (extends planned page field).*
6. **Identifier search** (DOI, PMID, PMCID, ISBN, arXiv ID typed or pasted into the search box matches exactly). *Low.*
7. **Code-comment output** with per-language prefix and terminator escaping; numpydoc-style "References" block for multiple items. *Low.*
8. **Zotero deep-link variable** (`zotero://select`, `zotero://open-pdf`) in templates for PKM/Anki/task apps. *Very low.*
9. **`CITATION.cff` source** (read-only, YAML → CSL item, warnings for unknown fields) to cite software and datasets. *Medium-low; needs a YAML parser that passes `cargo deny`.*
10. **Linked-title output preferring archived URLs already in the record** (for journalists, policy writers, bloggers). *Low.*

## Five wild experimental ideas (behind a flag, if ever)

1. **Clipboard match**: when the clipboard holds a DOI/URL/PMID, the picker opens pre-filtered to the matching local record ("you copied this; cite it?"). Local only; never reads the clipboard without the window opening. Privacy-sensitive: opt-in.
2. **Scripture reference normaliser**: data tables for book names/abbreviations (SBL, Chicago, other languages) so "jn3.16" becomes "John 3:16" in the chosen style, attached as a locator to the user's Bible item. No verse text.
3. **`ibis refs` CLI for repositories**: scan a code base for DOIs/arXiv IDs in comments, resolve them against the local library and print a `REFERENCES.bib` or CFF `references:` block to stdout (never writes the library; writing the repo file is the user's call).
4. **QR code for a reference** on slides and posters (DOI → QR image copied to the clipboard). Fully offline; needs one small, vetted dependency.
5. **Bookmark/Kindle sources**: read Netscape bookmark HTML (browser and Raindrop exports) or Kindle `My Clippings.txt` as read-only sources, so quotes and bookmarks become citable. Tests whether "anything with a title and a URL" is a source without turning Ibis into a launcher.

## Explicitly out of scope

- Legal-specific citation logic: Bluebook/OSCOLA short forms (*id.*, *supra*, hereinafter), signals, parallel citations, tables of authorities, cite-checking, CSL-M jurisdiction modules. (Bundled Bluebook/OSCOLA CSL styles still work for secondary sources, labelled provisional.)
- Genealogy Evidence Explained templates and GEDCOM sources.
- Scripture or Qur'an **text** lookup and bundled translations.
- Web page capture, metadata scraping from URLs, link archiving (network; Zotero Connector, Citoid, perma.cc and Hunchly cover it).
- Patent IDS management and docketing.
- Flashcard creation, bookmark management, highlight syncing as products.
- Web citation generator for students without a library.
- Any write-back to Zotero, `.bib`, CFF files or wikis.

---

## Sources

Legal
- Zotero forum, "JurisM first impressions": https://forums.zotero.org/discussion/comment/260564/
- Zotero forum, "Bluebook not working" (2021): https://forums.zotero.org/discussion/comment/381854/
- Zotero forum, "Juris-M, Bluebook, and other things I don't understand" (2018–2019): https://forums.zotero.org/discussion/comment/312936
- Zotero forum, "'Hereinafter' in Bluebook Style" (2022–2024): https://forums.zotero.org/discussion/comment/424531/
- Zotero forum, "Add 'suppress ibid' function" (2016–2019): https://forums.zotero.org/discussion/comment/251575/
- LawSites on Bestlaw (2015): https://www.lawnext.com/2015/08/new-version-out-of-bestlaw-the-toolbar-westlaw-and-lexisnexis-forgot.html
- Stanford Law on Bestlaw: https://law.stanford.edu/2014/11/17/bestlaw-robot-legal-research/
- Clearbrief review (third party, fast.io): https://fast.io/resources/clearbrief-litigation-brief-review/
- Clearbrief on LawSites: https://lawnext.com/2021/03/new-clearbrief-finds-the-best-evidence-to-strengthen-your-legal-writing.html
- Indigo Book: https://law.resource.org/pub/us/code/blue/indigobook-2.1.html
- ABA Journal on SCOTUS link rot (2013): https://www.abajournal.com/news/article/link_rot_int_scotus_decisions_documented_half_dont_go_to_original_material
- Harvard Law Review Forum, Perma: https://harvardlawreview.org/forum/vol-127/perma-scoping-and-addressing-the-problem-of-link-and-reference-rot-in-legal-citations/

Journalism
- Hunchly for journalists: https://hunch.ly/hunchly-journalists
- GIJN, investigative tools: https://gijn.org/2021/08/18/investigative-tools-that-reporters-love/

Wikipedia and wikis
- Wikimedia research, Citoid support for references: https://meta.wikimedia.org/wiki/Research:Citoid_support_for_Wikimedia_references
- Community Wishlist 2022, new reference-filling tool: https://meta.wikimedia.org/wiki/Community_Wishlist_Survey_2022/Citations/New_reference-filling_tool
- Community Wishlist 2019, mini-editor for citations: https://meta.wikimedia.org/wiki/Community_Wishlist_Survey_2019/Citations/Mini-editor_for_citations
- Phabricator T164954 (reuse in wikitext): https://phabricator.wikimedia.org/T164954
- ProveIt introduction: https://www.casilli.fr/2010/12/03/proveit-new-free-open-source-tool/
- Zotero and Wikipedia (export format, Quick Copy): https://www.zotero.org/support/kb/zotero_and_wikipedia
- Zelda Wiki references guideline: https://zelda.fandom.com/wiki/Guidelines:References

Software and data
- GitHub, about citation files: https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/customizing-your-repository/about-citation-files
- duecredit: https://github.com/duecredit/duecredit/
- ZBW, citing open code: https://openeconomics.zbw.eu/en/knowledgebase/citing-open-code
- biblatex-software docs: https://git.texlive.info/CTAN/tree/macros/latex/contrib/biblatex-contrib/biblatex-software/software-biblatex.tex
- Data citation practices (arXiv): https://arxiv.org/pdf/1501.06285

Students
- MyBib review (third party, 2026): https://www.sourcely.net/resources/mybib-review-features-limits-best-alternatives
- EasyBib alternatives (vendor blog): https://blaze.today/blog/easybib-alternatives

Medicine
- U. Iowa MD/PA citing guide: https://guides.lib.uiowa.edu/MD_PA/citations
- Weill Cornell reference management guide: https://med.cornell.libguides.com/literature-search/reference-management

Patents
- Max-IDS listing: https://www.legaltechnologyhub.com/vendors/max-ids-by-maxval/

Scripture
- Accordance "Copy as Citation": https://www.accordancebible.com/?p=293275
- Logos forum, copying vs. citing: https://community.logos.com/discussion/comment/1024970
- Qur'an Word add-in: https://marketplace.microsoft.com/en-us/product/WA200010873
- Zotero forum, citing a Bible verse (2020): https://forums.zotero.org/discussion/comment/368538

Genealogy
- Zotero forum, "Request for Style: Genealogy": https://forums.zotero.org/discussion/comment/345475
- Genea-Musings, RootsMagic citations (2016): https://www.geneamusings.com/2016/01/creating-source-citations-in-rootsmagic_19.html

Media, slides, quotes, bookmarks, PKM
- Zotero forum, timestamp fields request (2026): https://forums.zotero.org/discussion/130927/feature-requests-timestamp-fields-for-video-audio-recording-podcast-and-tv-radio-broadcast
- Zotero forum, PowerPoint plug-in request (2018–2026): https://forums.zotero.org/discussion/comment/322080/
- Zotero forum, CitePoint (2026): https://forums.zotero.org/discussion/131265/citepoint-an-experimental-zotero-powered-citation-add-in-for-powerpoint
- Citations in reveal.js (DEV): https://dev.to/pwsmith/fully-formatted-citations-in-reveal-js-3m00
- Zotero forum, citing ebooks (2019–2023): https://forums.zotero.org/discussion/comment/334490/
- Raindrop→Zotero request: https://better.raindrop.io/integrations/p/raindrop-to-zotero-integration
- Obsidian forum, Zotero→Anki: https://forum.obsidian.md/t/obsidian-zotero-anki-integration/14478
- Zotero forum, Google Docs footnotes: https://forums.zotero.org/discussion/comment/376840
