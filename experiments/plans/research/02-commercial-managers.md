# Commercial and web reference managers: cite-while-you-write research

Research date: 2026-10-19. Scope: Mendeley, EndNote, Paperpile, Citavi, Papers/ReadCube, Bookends, RefWorks, Sciwheel, Citationsy, MyBib, Cite This For Me. Facts come from vendor docs, library guides, marketplace listings and forums (sources at the end). Anything marked **(unverified)** could not be confirmed from a primary or near-primary source in this session. The session's shared web-search budget ran out near the end, so some details (Paperpile Word add-in internals, Mendeley Cite offline behaviour, current Citavi Web Word support) rely on fewer sources than ideal.

## Summary table

| Tool | Platforms | Price (2025-26) | How you cite | Offline | Lock-in / status | Headline pain |
|---|---|---|---|---|---|---|
| Mendeley Reference Manager + Mendeley Cite (Elsevier) | Win/macOS/Linux desktop app, web; Cite = Word add-in (incl. Word Online, iPad) | Free account; paid storage tiers | Sidebar in Word: search box or folder list, tick, "Insert 1 citation"; click citation to edit locator/prefix/suffix | Cite needs internet: it loads the library from the cloud | Cloud-first; Desktop 1.19.8 still downloadable but frozen, sign-ins to end "in the longer term" | Lost features (BibTeX keys, LibreOffice plugin), slow sync on 10k+ libraries, Word only |
| EndNote 2025 (Clarivate) | Windows, macOS; EndNote Web; CWYW for Word (desktop and online) and Google Docs | One-time $275 full / $125 upgrade / $150 student (list) | Alt+7 Find Citation(s) dialog in Word; Alt+1 jump to EndNote, Alt+2 insert selected; Alt+6 edit citation (prefix/suffix/pages) | Desktop library is local; Google Docs add-on needs EndNote Web | Proprietary .enl library; temporary citations `{Author, Year #RecNum}` | Word hangs in long documents; Mac plugin breaks with Word updates; Google Docs add-on poorly rated |
| Paperpile | Web app (Chrome-centric), iOS app; Google Docs and Word add-ins | About $2.99/mo academic (per Capterra; unverified on vendor site) | Google Docs sidebar, Ctrl+Alt+P opens search (per user review); one-click insert | Mostly online; "not well represented offline" | Library in Paperpile cloud + PDFs in Google Drive | Word plugin "buggy at times"; search window "keeps disappearing"; no real desktop app |
| Citavi 7 (Lumivero) | Windows desktop; Citavi Web in browser; Word add-in (Windows) | Moving to subscription; campus licences being dropped | Word add-in task pane; outside Word: Ctrl+W insert placeholder, Ctrl+Alt+W with options, Ctrl+Alt+C copy placeholder | Desktop local projects yes; cloud projects lose access when licence ends | Projects become inaccessible after licence expiry; inserted citations cannot migrate | German universities leaving over "sharp price increases", support decline, US-owner data protection concerns |
| Papers / ReadCube (Digital Science) | Web, Windows, macOS, iOS, Android | $95/yr Essentials, $185/yr Plus (40% academic discount); no free tier | SmartCite for Word and Google Docs: search, tick, Insert; SmartCite for Citekeys: `{Key.2014}` + RTF/DOCX scan | Legacy desktop had offline sync; current state unverified | Library export allowed after trial ends | History of disruptive migrations (Papers 3 killed 2018); few public UX details |
| Bookends (Sonny Software) | macOS (11+), iOS companion | $74.99 + 2 yrs updates; $49.99 upgrade | Double-tap a modifier key anywhere: Floating Citations window, search, Return inserts into the active app; temporary citations scanned later | Fully local; iCloud sync | Mac only, proprietary DB | Accidental triggering of double-tap; multi-cite adds stray spaces |
| RefWorks + RefWorks Citation Manager (Clarivate/ProQuest) | Web; RCM for Word (desktop/online) and Google Docs | Institutional only | Sidebar: tick references, "Edit" for pages/prefix/suffix/narrative, "Insert Citation" | No documented offline mode | Write-N-Cite retired 2024 | Library edits do not update existing citations in Docs; custom styles unavailable in Docs; heavy in large docs |
| Sciwheel / Lean Library Workspace (Sage) | Web + Word/Docs add-ins | Was free/institutional | Sidebar insertion | No | **Discontinued for new work 24 Feb 2026** (at least for Weill Cornell users) | Users told to export to EndNote |
| Citationsy | Web, iOS, Android | $9.99/mo, $4.99 student; 3-day trial | Generator; copy/paste or export | No | Copy/paste, plain text, CSL-JSON always free; Word/Pages/RIS export paid | Subscription for exports |
| MyBib | Web + Chrome extension | Free | Generator; copy/paste or export (Word, PDF, BibTeX) | No | Free BibTeX export, ad-free (per competitor page) | No editor integration |
| Cite This For Me (Chegg) | Web + Chrome extension | Free tier (Harvard only, saved 7 days, ads); £6.99/mo premium | Generator; copy/paste | No | Saved work expires on free tier | Paywalled styles; uploads feed Chegg's plagiarism database |

## Mendeley (Reference Manager + Mendeley Cite)

- **What/ownership:** Elsevier since 2013. Mendeley Reference Manager (announced May 2019) replaced Mendeley Desktop; the web library was replaced 7 Sep 2020; mobile apps were pulled 15 Mar 2021.
- **End of Mendeley Desktop:** downloads stopped Sept 2022 and sign-ins were due to end in 2024; Wikipedia reports a July 2025 reversal to keep Desktop available with essential support (unverified from an Elsevier primary source). Elsevier's own support page (updated 2026-04-15) still offers Desktop 1.19.8 for Win/Mac/Linux, says no more updates, compatibility with future OS "cannot be guaranteed", and that it will stop all sign-ins and downloads "in the longer term" once Reference Manager meets needs, with "plenty of notice".
- **Mendeley Cite (Word add-in):** standalone; does not need Reference Manager open or installed because it "downloads your library from the cloud after you sign in". Works in Word 2016+, Office 365, Word Online, Word for iPad. Replaced the legacy Cite-O-Matic plugin. Marketplace: 3,707 ratings.
  - Find and insert: the panel lists the whole library; search box or folder filter; tick references; "Insert N citation(s)". Multi-cite by ticking several.
  - Locators: click an in-text citation, then click it in the panel, "Edit Reference": page numbers, narrative form (suppress author), prefix, suffix.
  - Bibliography: More, Insert Bibliography. Refresh: More, Update From Library.
  - Styles: switch style, custom styles supported.
  - No documented keyboard shortcut for opening search.
- **Offline:** Cite needs an internet connection (marketplace requirements). Reference Manager's desktop app supports offline work with sync.
- **Complaints:**
  - Sync on a 10k+ library "much slower than Desktop when syncing", auto-syncs on every launch, several minutes, sometimes needs restart; user moved to Zotero and said migration "corrupted several cited Word documents" (Zotero forums, June 2022).
  - Reference Manager dropped BibTeX citation keys that legacy Desktop had; plugin only works in Word; the LibreOffice plugin was removed; BibTeX export not synced so must be repeated (Literature & Latte forum, Feb 2024; Scrivener wiki).
  - Full-library export only possible from the desktop app (Wikipedia).
  - Historic: a 2018 update lost some users' PDFs and annotations.
- **Strengths:** free, Word Online and iPad support, Elsevier ecosystem.
- **Weaknesses:** cloud dependency, Word-only citing, feature regressions, forced migration history.

## EndNote 2025 (Clarivate)

- **Release:** EndNote 2025 announced 22 May 2025 (EndNote blog). New: Find a Journal inside CWYW, "Cite from PDF" (insert highlighted quote plus citation in one click), AI Key Takeaway, Research Assistant (AI, later in 2025), Web of Science citing/related records (needs WoS subscription). Built on the Clarivate Academic AI Platform.
- **Price:** one-time purchase. List $275 full, $125 upgrade (from EndNote 21 or earlier), $150 student; promo prices $220/$100/$120 at time of fetch. Whether "one-time" means perpetual is not stated on the page.
- **Platforms:** Windows, macOS desktop; EndNote Web (online); CWYW for Word desktop, Word Online, Google Docs (needs EndNote 2025 or 21 web account; EndNote 20 not supported).
- **Finding and inserting (Word, Windows defaults):** Alt+7 Find Citation(s) (search dialog), Alt+1 go to EndNote / return to Word (toggle), Alt+2 insert selected citations, Alt+0 insert note, Alt+3 format bibliography, Alt+6 edit citations, Alt+5 edit library references, Alt+4 unformat citations, Alt+8 export traveling library, Alt+9 preferences. Rebindable via Word keyboard preferences.
- **Locators/prefix/suffix:** Edit & Manage Citations: drop author or year, prefix/suffix text including pages.
- **Temporary citations:** `{Author, Year #RecNum}`, with prefix syntax `{see p.21 \Adolphs, 2009 #3521}`; Instant Formatting rescans documents periodically. "Convert to Plain Text" removes field codes; "Unformat" returns temporary citations. Format Paper scans RTF/ODT from other editors (Scrivener workflow).
- **Speed complaints:** Word "not responding" during "assigning hyperlinks" after 100+ references (X5, old but persistent pattern); workaround is turning off citation-to-bibliography links. Many threads titled "Word, End Note extreme lag", "EndNote running terribly slow".
- **Mac complaints:** CWYW broke when Word for Mac 16.44 went native on Apple silicon (Dec 2020); long-running "native Apple silicon" threads through EndNote 21 (2023, 599 replies). Universities publish fixes for "Your add-in isn't compatible with this version of Word".
- **Google Docs add-on complaints (Workspace Marketplace, 754K+ installs):** "deleted or rearranged almost 100 citations on a grant application" (Sept 2026); "removing bold fonts from paragraphs that happen to have a citation", conversion to Word loses citations (Jan 2025); "Error message. Frozen screen" on Update References (Oct 2025); blank sidebar (Oct 2025); user switched to Paperpile (Apr 2026).
- **EndNote Click (formerly Kopernio):** free browser extension that fetches full-text PDFs via subscriptions, open access and the library's link resolver; not part of CWYW. Still live (Edge add-on listing); detailed status mostly from a secondary aggregator (partly unverified).
- **Strengths:** mature CWYW, keyboard-driven, offline desktop library, institutional site licences, robust temporary-citation scanning.
- **Weaknesses:** Word-centric lock-in, cost, fragile add-in on Mac and Google Docs, slowness in long documents.

## Paperpile

- **What:** web-based manager (library in Paperpile cloud, PDFs in Google Drive) with a browser extension, Google Docs add-on (1M+ installs, 3.8 stars from 902 ratings) and a Word add-in; iOS app.
- **Price:** subscription; Capterra lists $2.99/mo Academic and $9.99/mo Business. Docs add-on listing says "Free of charge" but a reviewer: "Everything indicates that it is free, when actually there is only a free 30 day trial."
- **New app:** Paperpile has published "Meet the new Paperpile" / "The new Paperpile: Private beta" pages (Notion, not fetchable). Scope and dates of the new app are **unverified**.
- **Citing:** in Google Docs, sidebar search with one-click insert, in-text and footnote citations, 7,000+ styles, online lookup of DOIs/PubMed IDs while writing, real-time co-author collaboration (co-authors need no account, per a reviewer). Ctrl+Alt+P opens the search (from a user review, not official docs; unverified). Word add-in details (locators, multi-cite) **unverified** in this session.
- **Complaints:** search window "keeps disappearing"; add-on "not working when it was working just a couple weeks ago"; year imported wrong; Word plugin "can be buggy at times", "still buggy"; bibliography formatting only in Docs (one reviewer); "The Paperpile page is slow and takes up too many computing resources"; offline "can sometimes be a pain"; Chrome-only; no desktop app.
- **Strengths:** best-in-class Google Docs collaboration, cheap, simple.
- **Weaknesses:** online only, Chrome dependence, Word second-class.

## Citavi (Lumivero)

- **History:** Swiss Academic Software; bought by QSR International Feb 2021; part of Lumivero (QSR + Palisade + Addinsoft, TA Associates) from 2022. Native Mac app dropped in 2011; Citavi Web launched 2021-22 (browser, any OS). Citavi 7 announced 10 Dec 2024; 7.1 and 7.2 (stability, login reliability) followed; Wikipedia lists 7.3.1.30 (3 June 2026).
- **Platforms:** Windows desktop; Citavi Web in a browser; Word add-in on Windows (FH Dortmund page also lists Word 365/Mac requirements; Mac support for the add-in is **unverified**). LibreOffice support ended after Citavi 5.
- **Citing:** Word add-in task pane inserts references, quotations and "thoughts" from the project and generates the bibliography (11,000+ styles claimed for v7). Outside Word, Citavi copies or inserts placeholders: Ctrl+W insert placeholder/quotation, Ctrl+Shift+W as footnote, Ctrl+Alt+W with options, Ctrl+Alt+C copy placeholder to clipboard (Citavi 6 manual). Strong knowledge organisation (quotes, ideas, outline in Word).
- **Announced changes:** Lumivero is pushing perpetual users to subscriptions ("Citavi Perpetual to Subscription & New Customer Campaign"). Many German universities are ending campus licences: ASH Berlin (expires 31 Dec 2025, citing "changes in the provider's terms and conditions"), FH Dortmund (31 Aug 2026; "sharp price increases in recent years", one-sided development, weaker support since change of ownership), Münster (31 Dec 2026; "significantly increased costs"), TUHH (uncertainty from 2023; "Lumivero is a US company and the USA is not a safe third country in terms of EU data protection law"; failing logins and licence links). Most recommend Zotero.
- **Lock-in:** after licence expiry, projects are inaccessible; users must convert cloud projects to local ones beforehand. Migration to Zotero loses knowledge-item categories, images, links; "Citations already inserted into your text documents cannot be linked to Zotero automatically, so you will need to re-insert them" (ASH Berlin).
- **Strengths:** knowledge management, quote handling, German-speaking academic base.
- **Weaknesses:** Windows-only desktop, licensing churn, cloud lock-in, inserted citations are not portable.

## Papers / ReadCube (Digital Science)

- **History:** Papers (Mekentosj, 2007, Apple Design Award) to Springer; Papers 2013 release blamed for lost databases and annotations; ReadCube acquired Papers on 16 Mar 2016; Papers 3 stopped selling 1 Nov 2018; new ReadCube-built Papers from 2019.
- **Price:** Essentials $10/mo or $95/yr; Plus $20/mo or $185/yr (up to 10 users, library chat); Enterprise custom. 40% academic discount. No free tier; 30-day Plus trial; library "remains accessible and exportable" after it ends. AI assistant only in the web version.
- **SmartCite (Word, Google Docs):** search the library or browse lists/tags, tick, Insert; style picker (vendor says 7,000-10,000+ styles); footnotes, section bibliographies, custom inline citation formats, custom styles, conversion to and from EndNote-formatted documents. Shared Word files auto-index references for other ReadCube users. Shortcut list exists ("Shortcuts presently supported") but contents **unverified**. Multi-cite and locators **unverified**.
- **SmartCite for Citekeys:** desktop-only scan workflow for Word, Pages, LibreOffice and Manuscripts: type `{Warren.2014}`, add `{bibliography}`, then Tools, SmartCite for Citekeys, Save As a formatted copy. Other bracket symbols not recognised.
- **Offline:** legacy desktop 4.0 had offline sync; current offline behaviour **unverified**.
- **Complaints:** limited public detail found; main documented pain is history of disruptive transitions; G2 rates "Perceived cost" at the top of its scale.

## Bookends (macOS)

- **What:** long-running Mac-only manager by Sonny Software; Bookends 16 current. $74.99 with two years of updates; $49.99 upgrade (from 11+); demo limited to 50 references. Requires macOS 11+. iCloud sync and iOS companion.
- **Floating Citations (the most relevant pattern for Ibis):** double-tap a modifier key (default Shift in v13; Control in current docs; configurable to Control, Command, Option or Caps Lock) in any app opens a floating search window; the invoking app's name and icon are shown; Return or Cmd+Y pastes into that app. Output follows a user-defined format (Bookends native `{Author et al., 2001, J Biol Chem}`, Pandoc `[@key]` or LaTeX `\cite{}`); can include notes; Cmd+Option drag inserts a link back to Bookends.
- **Scan workflow:** temporary citations are later scanned in Word, Pages, LibreOffice, RTF, Mellel and Nisus Writer Pro to format citations and bibliography. "Hidden citations" keep the original temporary citation invisibly, so documents can be rescanned in a new style or unscanned.
- **Complaints:** "I'm accidentally triggering the floating citation window a lot" (fix: disable it entirely; changing the trigger was not addressed in that thread); inserting several floating citations leaves spaces between them, so multi-cite needs Copy Citation of a multi-selection.
- **Demand signal:** Zotero forum users asked for a Bookends-style window that works "anywhere, not just in a word processor"; Zotero: "We have no current plans to support that." (Zotero forums #106475).
- **Strengths:** fast, local, keyboard-first, editor-agnostic, citation-key formats configurable. **Weaknesses:** Mac only, paid, proprietary.

## RefWorks + RefWorks Citation Manager (Clarivate / ProQuest)

- **Status:** Write-N-Cite installer deactivated April 2024, support ended end of 2024; replaced by RefWorks Citation Manager (RCM) for Word (desktop and online) and Google Docs. Some institutions are leaving (UMCG guide notes RefWorks ending 31 Dec 2025 there, pointing to EndNote; institution-specific).
- **Citing:** sidebar; tick one reference and click Cite, or several and Insert Citation; Edit in preview for pages, narrative form, show/hide author or date, prefix/suffix; footnote option; bibliography off by default, then auto-updates. Style lists: Favorite, Recent, Mine, Institutional, plus CSL.
- **Limitations:** read-only account access; edits typed directly into content controls are overwritten on refresh; track changes distort content controls; Word Online co-authoring needs every editor to have RCM; requires Edge/Safari webviews; "citation formatting and the bibliography can be turned off to reduce processing time in large documents". In Google Docs, library changes do not update existing in-text citations, and custom output styles are unavailable.
- No documented keyboard shortcuts or offline mode.

## Sciwheel (Lean Library Workspace, Sage)

- Rebranded Lean Library Workspace; Weill Cornell notice: "no longer available ... to create new projects or groups" from 24 Feb 2026; existing users keep account access; export to EndNote recommended. UNC guide: "My Sciwheel browser extension no longer works." Wider product-level end date **unverified**. Had Word and Google Docs add-ins with page-number editing.
- Lesson: hosted managers can disappear on short notice.

## Citationsy

- Web, iOS and Android citation generator/manager by an independent developer. $9.99/mo or $4.99/mo for students; 3-day trial. Unlimited references, project sharing, backups.
- Export: copy-paste, plain text and **CSL-JSON are always available without a subscription**; Word, Apple Pages, RefWorks, EndNote exports need a subscription. No Word/Docs cite-while-you-write integration found.

## MyBib

- Free web generator plus Chrome extension; 9,000+ styles; export to Word, PDF, BibTeX; imports RIS/BibTeX; free accounts sync saved projects. Described as "100% Ad Free" by a competitor (unverified independently). No editor integration; no desktop or mobile app.

## Cite This For Me (Chegg)

- Chegg service since 2010 (formerly RefME). Free tier: Harvard style only, citations saved for 7 days, ads. Premium £6.99/mo: other styles (7,000+), plagiarism and grammar checks, saving. Uploaded papers are added to Chegg's plagiarism database. Chrome extension; no Word add-in found. Pure generator; dark patterns around saving and styles.

## Cross-cutting findings

1. **The insertion UX is almost universally a word-processor sidebar with tick-boxes and an Insert button** (Mendeley, Paperpile, RCM, SmartCite, Citavi). Only EndNote (Alt+7) and Bookends (double-tap) are keyboard-first; only Bookends works in any app.
2. **Locators/prefix/suffix live in a second "edit citation" step** in every sidebar tool, which is slow; none offers inline locator syntax while searching.
3. **Lock-in is mainly in documents, not libraries.** Field codes or content controls tie the document to one vendor (Citavi: citations "cannot be linked to Zotero automatically"; Mendeley migration "corrupted several cited Word documents"; Google Docs to Word loses EndNote citations).
4. **Cloud dependence and licence churn are the dominant 2024-26 story:** Mendeley Desktop frozen, Write-N-Cite retired, Sciwheel closing for new work, Citavi licences dropped by universities, Papers 3 killed earlier. Users explicitly cite data protection (EU) and price.
5. **Performance complaints concentrate in large documents** (EndNote, RCM) and **large libraries plus sync** (Mendeley 10k+).
6. **Add-ins break with host updates** (EndNote on Word for Mac / Apple silicon; Google Docs sidebar blank).
7. **Plain citation keys are a niche but loved escape hatch:** Bookends configurable formats, ReadCube citekey scan, EndNote and Bookends temporary citations, Citavi placeholders.

## Lessons for Ibis

| Feature / pain point | Ibis should | Why |
|---|---|---|
| Bookends Floating Citations (global hotkey, search, Return pastes into the invoking app, configurable output format) | **Adopt-rethought** | This is Ibis's core concept and it is proven; Zotero declined to build it. Show the target app's name in the window, as Bookends does, so users know where Return will insert. |
| Double-tap modifier triggers fire accidentally | **Adopt-rethought** | Default to a chord shortcut, never a bare double-tap; make it rebindable and detect conflicts with a clear error. |
| Multi-cite from floating window inserts stray spaces (Bookends) | **Adopt-rethought** | Planned "multiple references": select several items in one session and emit one grouped citation in the target syntax (`[@a; @b]`, `\cite{a,b}`). |
| Locators/prefix/suffix only in a second edit dialog (Mendeley, RCM, EndNote Alt+6) | **Adopt-rethought** | Accept a locator inline at pick time (for example a page field or `p. 23` typed after selection) and escape it per target syntax. |
| EndNote's keyboard flow (Alt+7 find, Alt+2 insert, Alt+1 toggle) | **Adopt-rethought** | Keep everything reachable by keyboard; document shortcuts in one place. Avoid Alt+digit globally because it collides with Word. |
| Temporary citations plus later scan (EndNote `{Author, Year #Rec}`, Bookends hidden citations, ReadCube `{Key}`, Citavi placeholders) | **Complement** | Ibis's plain keys (Pandoc, BibLaTeX, Typst) are already scan-friendly text. Do not invent a new temporary format; consider an optional output template for RTF Scan or ODF Scan users later, as data. |
| Document lock-in through field codes and content controls | **Skip (as a design choice)** | Ibis inserts plain text or formatted text with no hidden fields. State this in docs as a portability benefit; word-processor add-ins later should keep citations recoverable as plain keys. |
| Cloud-only libraries, licence expiry makes projects inaccessible (Citavi, Mendeley Cite, Sciwheel) | **Complement** | Ibis reads local files and Zotero's local API; works offline and needs no account. A strong message for Citavi and Mendeley refugees moving to Zotero or BibTeX. |
| RIS/CSL-JSON sources | **Adopt (planned)** | Export paths users actually have: EndNote and RefWorks export RIS, Citationsy exports CSL-JSON for free, MyBib exports BibTeX, Mendeley exports BibTeX/RIS. Lets Ibis serve users of closed tools read-only without integration. Test with each vendor's export quirks (fixtures must be synthetic). |
| Users migrating from Citavi/Mendeley lose in-document citations | **Complement** | Out of scope to convert documents; library health checks (explain-only) can flag missing keys and duplicates after migration. |
| Large-document slowness and Word hangs (EndNote, RCM) | **Adopt-rethought** | Ibis does not reprocess the document per insertion; keep it so. Budget search latency on 10k-50k entry libraries in tests and publish numbers. |
| Large library sync slowness (Mendeley 10k+) | **Adopt-rethought** | Index locally, refresh incrementally, never block the picker on a reload; show a non-silent stale-data warning. |
| Add-ins breaking on host updates (EndNote Mac, Docs sidebars) | **Complement** | The clipboard and paste route survives host updates; keep it as the guaranteed fallback ("copied" with reason) when direct insertion fails. |
| Formatted citations with preview, style switch (all tools) | **Adopt (planned)** | Use CSL as data; show a preview before inserting. No live document-wide refresh; that remains the job of Zotero's plugins or Pandoc. |
| Bibliography generation and document refresh | **Skip for now** | Requires owning the document; conflicts with thin front ends. Leave to Pandoc, LaTeX, Typst and future add-ins. |
| Online lookup while citing (Paperpile DOI/PubMed, EndNote Find Full-Text, EndNote Click) | **Skip by default** | Network use needs an ADR and opt-in; planned optional reference verification is the only place this fits. |
| AI features (EndNote Key Takeaway, Papers chat) | **Skip** | Not a picker's job; the planned read-only MCP server lets users bring their own assistant without Ibis sending data. |
| Real-time co-authoring in Google Docs (Paperpile strength) | **Skip** | Needs a cloud service; a future browser extension could insert keys or formatted text, but not manage shared document state. |
| Generator sites with paywalls, expiring saves and data harvesting (Cite This For Me) | **Skip** | Contrast point only: Ibis is free, keeps no data, and never expires anything. |
| Opaque pricing ("free" listing with 30-day trial: Paperpile, Citationsy 3-day trial) | **Complement** | Ibis is free and AGPL; say so plainly in README and listings. |

## Sources

- Mendeley (Wikipedia): https://en.wikipedia.org/wiki/Mendeley
- Elsevier, "Can I still install Mendeley Desktop?": https://www.elsevier.support/mendeley/answer/can-i-still-install-mendeley-desktop
- Mendeley Cite, Microsoft Marketplace: https://marketplace.microsoft.com/en-us/product/office/wa104382081
- Otago library guide, Mendeley Cite in Word: https://otago.libguides.com/uow/mendeley-refman/word
- Zotero forums, Mendeley Reference Manager sync slow: https://forums.zotero.org/discussion/comment/411195
- Literature & Latte forum, Mendeley plugin: https://forum.literatureandlatte.com/t/can-a-mendeley-plugin-for-referencing-be-expected-any-time-soon/139224/3
- Literature & Latte, Using Scrivener with reference software (wiki): https://forum.literatureandlatte.com/t/using-scrivener-with-reference-software-wiki/132295
- EndNote 2025 announcement: https://endnote.com/blog/introducing-endnote-2025-ai-powered-reference-management/
- EndNote buy page: https://endnote.com/trial-buy-now/
- EndNote CWYW keyboard commands (Windows): https://docs.endnote.com/docs/endnote/2025/v1/windows/en/content/appendices/cwyw_keyboard_commands.htm
- EndNote CWYW commands: https://docs.endnote.com/docs/endnote/2025/v1/windows/en/content/09word/the_cwyw_cmmnds_word-win.htm
- EndNote community, Word not responding after 100 references: https://community.endnote.com/t/not-responding-message-after-100-references-in-word/259713
- EndNote community, native Apple silicon support: https://community.endnote.com/t/native-apple-silicon-support/349984
- EndNote CWYW for Google Docs, Workspace Marketplace: https://workspace.google.com/marketplace/app/endnote_cite_while_you_write/948545547135
- EndNote Click summary (secondary): https://casrai.org/guides/endnote-click
- Paperpile Google Docs add-on, Workspace Marketplace: https://workspace.google.com/marketplace/app/paperpile/894076725911
- Paperpile pricing (Capterra): https://www.capterra.com/p/233181/Paperpile/pricing/
- Paperpile reviews (Capterra): https://www.capterra.com/p/233181/Paperpile/reviews/
- Paperpile "Meet the new Paperpile" (not readable): https://paperpile.notion.site/Meet-the-new-Paperpile-743b780db47b4800977062488c567076
- EMU Paperpile guide: https://guides.emich.edu/CitationManagement/paperpile
- Citavi (Wikipedia): https://en.wikipedia.org/wiki/Citavi
- Citavi Web announcement: https://citavi.com/en/news/articles/citavi-web-is-here
- Lumivero, Citavi 7 announcement: https://lumivero.com/resources/newsroom/lumivero-announces-citavi-7-simplifying-data-complexity-with-smart-reference-management/
- Alfasoft Citavi news: https://alfasoft.com/blog/category/news/citavi-news/
- Citavi 6 manual keyboard shortcuts: https://www1.citavi.com/sub/manual6/en/keyboard_shortcuts.html
- Citavi Web Word add-in manual: https://www1.citavi.com/sub/manual-citaviweb/en/wai_overview.html
- ASH Berlin, end of Citavi licence: https://www.ash-berlin.eu/en/study/service-departments/library/ende-citavi-lizenz
- FH Dortmund, switching to Zotero: https://www.fh-dortmund.de/microsite/bibliothek/zotero-umstieg.php?loc=en-US
- Uni Münster, Citavi campus licence ends 31.12.26: https://www.uni-muenster.de/MediBib/aktuelles/38836
- TUHH, future of Citavi licences: https://www.tub.tuhh.de/en/2023/12/15/the-future-of-citavi-licenses-at-universities-an-uncertainty-that-also-affects-the-tuhh/
- ReadCube pricing: https://about.readcube.com/pricing/
- SmartCite for Word: https://about.readcube.com/smartcite-for-word/
- SmartCite help category: https://about.readcube.com/docs-category/smartcite/
- SmartCite for Citekeys: https://about.readcube.com/help-center/introduction-to-smartcite-for-citekeys/
- Papers (Wikipedia): https://en.wikipedia.org/wiki/Papers_(software)
- ReadCube on G2: https://g2.com/products/readcube/reviews?page=3
- Bookends home: https://sonnysoftware.com/
- Bookends order page: https://sonnysoftware.com/orders/order.html
- Eastgate forum, Bookends Floating Citations: https://forum.eastgate.com/t/bookends-floating-citations/1539
- Bookends forum, disabling floating citation: https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=24277
- Bookends forum, hidden citations and multi-cite spacing: https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=25723
- Zotero forums, floating citation window request: https://forums.zotero.org/discussion/106475/floating-citation-window
- Jefferson, Write-N-Cite retirement: https://www.jefferson.edu/academics/campus-libraries/library-news/2024/refworks-write-n-cite.html
- RefWorks Citation Manager docs: https://knowledge.exlibrisgroup.com/RefWorks/Product_Documentation/RefWorks_User_Guide/0500_RefWorks_Add-ons%3A_Connecting_Your_Browser%2C_Microsoft_Word%2C_and_Google_Docs_to_RefWorks/002_RefWorks_Citation_Manager
- UMCG RefWorks Google Docs guide: https://libguides.rug.nl/umcg/refworks/google-docs
- Weill Cornell, Lean Library Workspace (formerly SciWheel) no longer available: https://library.weill.cornell.edu/node/1919
- UNC, Sciwheel extension no longer works: https://asklib.hsl.unc.edu/faq/430027
- Citationsy pricing: https://citationsy.com/pricing
- Citationsy MyBib comparison (competitor page): https://citationsy.com/mybib-alternative
- WIUT guide to MyBib: https://researchlrc.wiut.uz/help/citing-and-referencing/mybib
- Cite This For Me: https://citethisforme.com/
