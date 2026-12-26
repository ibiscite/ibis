# 08 · User voices: what people say about citing

Research date: 2026-10-19. Subject: what users love, hate, wish for and hack together around citation tools, with an eye on small features Ibis could ship.

## Method and limits (read first)

- **Sources actually read:** Zotero Forums (about 40 threads, 2008–Aug 2026), Hacker News threads through the Algolia API (Zotero 6, "Zotero: free easy-to-use tool…" 2022, Zotero 8 in Jan 2026, "Ditching Zotero for a Text File" in Jul 2026), Obsidian forum, Typst forum, Logseq forum, Eastgate (Tinderbox) forum, Better BibTeX GitHub discussions, Capterra reviews (Paperpile, EndNote, Mendeley), and one Mastodon-adjacent tag page (hackers.pub).
- **Blocked or thin:** Reddit is blocked from this environment (`SITE_BLOCKED` on fetch, and the search proxy rejected `reddit.com` domain filters). **No Reddit quotes appear below.** Subreddit-specific claims (r/Lawyertalk, r/Journalism, r/writing and others) are therefore *unverified*. X/Twitter was not reachable. G2 review text sits behind a login, so only ratings were visible. Product Hunt listings were all citation *generators*, with nothing relevant to a picker. GitHub search API calls were refused (this session is scoped to the Ibis repo), so Better BibTeX issues were reached only through web search.
- **Counts** are the number of distinct threads, reviews or comment authors I read on each theme, not votes. Zotero Forums show no +1 counts, so demand can't be measured. Treat counts as "how often it came up in this sample".
- Zotero versions relevant to dates: Zotero 7 (Aug 2024), 8 (Jan 2026, redesigned citation dialog), 9 (Apr 2026), 10 (by Aug 2026, citation preview pane restored).

## Summary table of themes

| # | Theme | Seen | Strength | One-line takeaway |
|---|---|---|---|---|
| T1 | "Cite from anywhere" global picker or floating window | 8 | Strong, long-running (2017–2025) | People keep asking Zotero for this. Zotero says no plan and points to launchers. This gap is exactly Ibis's slot. |
| T2 | Speed: the citation step is slow | 9 | Strong | Word and Google Docs plugins slow down with 100+ citations or large libraries. A dialog that takes 1–2 minutes to open is reported. |
| T3 | "I just want the key", fast | 6 | Strong among LaTeX/Markdown users | Copying a citekey still needs plugins, Quick Copy settings and Zutilo shortcuts. |
| T4 | Picker UX: preview, visible options, focus | 6 | Strong, current (2026) | Zotero 8's redesign drew complaints about lost preview and hidden locator/omit-author options. Pickers that open *behind* other windows are a recurring bug. |
| T5 | Recent, already cited, selected or open items | 4 | Medium, very old ask (2008) | Wanted: cite without typing. Zotero 7's "selected/open items" got the warmest reaction in the sample. |
| T6 | Locators: pages, timestamps, current page | 6 | Medium–strong | Page numbers in one keystroke, video timestamps, and "the page I'm reading now". |
| T7 | Plain-text, notes-app and Markdown writers | 8 | Strong | Obsidian, Logseq, Typst, Scrivener, Bear and Notion users want citations without Word plugins or re-exports. |
| T8 | Collaboration and stable keys | 5 | Medium | Unpinned Better BibTeX keys differ between machines and collaborators. Shared bibliographies are hard. |
| T9 | Jump from a citation back to the source or PDF page | 4 | Medium | "Open the cited PDF at that page" is wanted, and the current route is many clicks. |
| T10 | Quote plus citation in one copy | 3 | Medium, growing | Copy a highlighted quote with its page-correct citation. Zotero has started on this. |
| T11 | Formatted citations in email, Slack, browser and plain text | 4 | Medium | HTML vs plain text confusion, and lost italics. Papers' "Magic Citations" was loved for email and browser use. |
| T12 | Slides and presentations | 4 | Medium, persistent (2018–2026) | No PowerPoint or Keynote integration. People hand-write slide citations. Two hobby add-ins appeared in 2026. |
| T13 | Privacy and offline | 4 | Medium (strong for some) | Offline use is the thing people praise. Cloud requirements draw objections. |
| T14 | Accessibility, keyboard-only and dark mode | 5 | Medium | Screen-reader fixes landed in 2024 with JAWS gaps. Dark-mode rendering bugs in citation dialogs. Keyboard-only key copying is requested. |
| T15 | Trust: bad metadata, fake references, retractions | 5 | Medium, rising | Inaccurate auto-metadata, AI-invented references and retraction alerts all came up. |
| T16 | Scope: per-project libraries, limit to a collection | 4 | Medium | "Only show this project's references." CAYW can't filter by collection. |
| T17 | Odd sources: social posts, video, legal | 4 | Low–medium | Tweets and other social posts, timestamps, Bluebook. Mostly data-model issues, not picker issues. |
| T18 | Citation counts in the library | 2 | Weak | Settled by plugins. Not a picker need. |
| — | **Loves** | — | — | Free and open, browser capture, automatic bibliography, one-click style switching, offline with sync. |

---

## Themes in detail

### T1 · "Cite from anywhere": global hotkey picker or floating window (8)

The clearest unmet wish, repeated for almost a decade.

- **Papers "Magic Citations" request** (Zotero Forums, Nov 2017–Apr 2018): "double-click the control key and it would bring up a search bar for your Papers database" (skiss). Zotero staff (adamsmith): "I don't see any way of doing this without completely separate code for each OS." The BBT author: "A global shortcut requires coordination with all of the other running apps, on every different platform." Workarounds were a macOS Automator service and shell scripts that call the BBT picker, paste, and **restore the clipboard**. https://forums.zotero.org/discussion/68793/
- **Bookends Floating Citations** (Eastgate forum, Jul 2018): double-tap a hot key in any app. Users called it "Lovely… Easily remembered, once you've tried it." https://forum.eastgate.com/t/bookends-floating-citations/1539
- **"Floating Citation Window" for Zotero** (Jul 2023 to Oct 2025): Zotero: "We have no current plans to support that… post-processing citation keys in a text document just isn't a primary way of working with Zotero." The user resolved it with Raycast: "I set it up with Raycast and got exactly what I want!" https://forums.zotero.org/discussion/comment/501094/
- **"Ability to open citation picker and copy to clipboard"** (Feb 2024): a Notion user wanted an "80/20 solution". Staff said, "We have a dedicated feature — Quick Copy." https://forums.zotero.org/discussion/112051/
- **AutoHotkey Zotero Citation Picker for Windows** (Dec 2019–Oct 2020): a community .exe for Word, Scrivener and Google Docs. Problems were focus ("it is at the bottom of the stacked windows") and Windows security alerts for script-based variants. https://forums.zotero.org/discussion/80430/
- **ZotHero for Alfred** (2018–19): "It's fairly amazing for me at least and I use it everyday." It needs Alfred's paid Powerpack (£19). https://forums.zotero.org/discussion/comment/325449
- **Logseq**: "What Zotero really needs is a local client API." https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656
- **VS Code, Positron and TeXstudio pickers**, each rebuilt per editor (mvuorre, mblode, mark9804). Every editor gets its own picker.

**Read:** Users want the picker detached from both the word processor and the reference manager. Zotero has explicitly declined to build it. Users currently assemble it from launchers, scripts and BBT.

### T2 · Speed (9)

- Word plugin "about 30 seconds per reference lookup", 44k-item library (Oct 2022). https://forums.zotero.org/discussion/comment/419701
- "it takes a while (around 1-2 minutes) for the citation edit dialogue to appear" (Feb 2021). https://forums.zotero.org/discussion/87427/
- Google Docs: "Speed in google docs is painful" (Zotero 7.0.15, Apr 2025). The user is weighing Paperpile. https://forums.zotero.org/discussion/123834
- HN, Zotero 8 thread (Jan 2026): "Its unbearably slow though" (majkinetor). "It's bloated and gets slower the more entries you add" (pessimizer). Google Docs "stability issues… in excess of 100+" (ricksunny). https://news.ycombinator.com/item?id=46735616
- HN (Jul 2026): "Last few zotero versions clearly have some O(n^3) algorithms in their Word plugin" (dmitrygr). https://news.ycombinator.com/item?id=48809916
- HN (2022): "reducing the time for a bibliography update when the number of citations is over 100" (ricksunny). https://news.ycombinator.com/item?id=30714121
- Capterra EndNote: "way to slow when dealing with a large library". Paperpile: "slow and takes up too many computing resources". https://www.capterra.com/p/234808/EndNote/reviews/ · https://www.capterra.com/p/233181/Paperpile/reviews/
- HN "Ditching Zotero" (2026), on grep as the alternative: "no real-time feedback, no way to easily correct a typo" (eviks). The fallback tools lack instant fuzzy search.

**Read:** Most of the slowness is document-refresh cost in word processors, which Ibis doesn't carry. The search step must stay instant with 40k+ items, typo tolerance included.

### T3 · "I just want the key" (6)

- "How to copy bibtex citation key most quickly?" (2020–2023): answers need BBT, Quick Copy format changes, Zutilo, or "Actions and Tags" just to get **two** shortcuts (one for formatted references, one for keys). https://forums.zotero.org/discussion/comment/360264
- "Copy only the citekey, not the \cite command?" https://forums.zotero.org/discussion/comment/485811/
- "How to make a shortcut to copy the citekey?" https://forums.zotero.org/discussion/comment/383706/
- Typst Zotero sync (Jan 2026): the key was built from the *editor's* surname, and the fix is to pin BBT keys. https://forum.typst.app/t/how-to-change-the-citation-key-for-zotero-sync/7707
- EndNote-style short placeholders `{Fuhrman, 2020 #104}` for drafting in Bear or Obsidian. "RTF Scan citations still too long." https://forums.zotero.org/discussion/comment/454309/
- The "Ditching Zotero for a Text File" author keeps one .bib with grep: "all these different options were just glorified front-ends for BibTeX." https://atthis.link/blog/2026/57207.html

### T4 · Picker UX: preview, visible options, focus (6)

- Zotero 8/9 "Classic Citation Mode?" (May 2026): "I mainly used it as a preview of the citation." "It feels much harder to navigate." One user threatened to stop using Zotero. The preview pane came back in Zotero 10 (Aug 2026). Same-author, same-year bubbles were indistinguishable, and trailing punctuation was a problem. https://forums.zotero.org/discussion/comment/511839/
- "Not like the (New) Citation Dialog" (Aug 2026): "it hides important options (for example, omit author, page number, etc.) in the 2nd layer." https://forums.zotero.org/discussion/comment/516944/
- Page-number entry: a user asked for a modifier-click to jump to the page field. The answer was to type the page directly into the search field ("No way! Thanks so much"). The feature exists but people can't find it. https://forums.zotero.org/discussion/130357/
- Focus: "the pop-up window does not appear in the front" (TeXstudio + BBT, 2023). https://forums.zotero.org/discussion/comment/436770. The AHK picker had the same issue (above).
- Mendeley: "the Mendeley window disappears when I add a reference in Word" (Capterra).

### T5 · Recent, already cited, selected and open items (4)

- 2008: "'recent used' and 'already cited in this document'", "would… accelerate working with zotero a lot". https://forums.zotero.org/discussion/3458/
- Sep 2023: down-arrow for recently cited, up-arrow for recently *added* ("papers he had just saved from a browser"). Staff: "type 'ibid' to cite the last-cited item". https://forums.zotero.org/discussion/comment/444879
- Zotero 7 beta "Faster citing of selected and open items" (Jan 2024): "I have been looking for this feature for years, only thing I still miss from Endnote" (ben_a). https://forums.zotero.org/discussion/111073/

### T6 · Locators: pages, timestamps, current page (6)

- Video and podcast timestamps (Apr 2026): "quite common to want to cite a specific *extract* from audiovisual material". The answer is that a CSL locator already covers it, so the data model is fine and the UI needs to expose it. https://forums.zotero.org/discussion/130927/
- Older "Citing the current time of a video" thread. https://forums.zotero.org/discussion/comment/174113/
- Notion user (2024): wanted a copy shortcut "that includes the current page" of the PDF being read. Planned upstream as Zotero issue #3539. https://forums.zotero.org/discussion/112051/
- AHK picker: keep a separate locator field so "chapter" and similar labels work, not only pages (bwiernik, 2019).
- "Allow Citation Locators to Appear in the Bibliography" (2026). https://forums.zotero.org/discussion/133280/

### T7 · Plain-text, notes-app and Markdown writers (8)

- Obsidian "Citations and bibliography" (2021): "I don't want to maintain two different reference management systems". Re-exporting a 13k-item library is slow. "I don't want a bunch of citations showing up on the Graph". https://forum.obsidian.md/t/citations-and-bibliography/11495
- Obsidian (May 2025): wants (Author, year) at the cursor *linked to the Zotero item*, plus an auto-sorted reference list. Best answer is the Pandoc Reference List plugin. https://forum.obsidian.md/t/citing-a-zotero-paper-with-a-link-to-zotero-adding-it-to-references-best-way/100674
- Obsidian Citations plugin: wants auto-reload when the exported .bib/CSL-JSON changes ("doesn't work without a restart"). https://forum.obsidian.md/t/new-plugin-citations-with-zotero/9793?page=6
- Logseq: the cloud API requirement is "not in keeping with the principles of Logseq" (2022).
- Typst: `#cite()` should accept a DOI to skip the manager-export-cite loop (Jun 2025). https://forum.typst.app/t/feature-suggestion-reference-management-without-a-third-party-app/4648. In a "Typst for a PhD" write-up (May 2026) the author copied Zotero exports into split .bib files by hand. https://forum.typst.app/t/typst-for-a-phd/5098/8
- Scrivener: the Scannable Cite and RTF Scan setup is fragile (translator in the wrong folder, scan hangs). https://forums.zotero.org/discussion/comment/330209
- Positive model: RStudio and Quarto visual editor. One dialog searches the bibliography, Zotero, DOI, Crossref and PubMed, and adds the entry to the document bibliography. https://www.r-bloggers.com/2020/11/rstudio-1-4-preview-citations/

### T8 · Collaboration and stable keys (5)

- "generate different citation keys for items in the same shared library" (Oct 2024). Fix: "auto-pin keys". https://forums.zotero.org/discussion/comment/475964/
- Collaborators with different BBT key formulas (Nov 2025): "If you don't pin the keys they are totally private to each installation". https://forums.zotero.org/discussion/comment/503315
- HN: "I really wish I could share a link to a bibliography to someone" (prepend, 2022). A shared group library is "especially useful for multiple people writing the same research paper" (nvrspyx).
- Paperpile: co-author citations are "a little clunky", and Word collaboration leaves "the references broken" (Capterra).
- Workaround: "my unique bibfile (symlinked in every project) is continuously updated" (HN wosk, 2022).

### T9 · Back to the source (4)

- "Quick Jump from Citation in Word Processor to Cited Document" (Feb 2021). The current path is about 7 steps. Staff: "No faster way". https://forums.zotero.org/discussion/87427/
- "Can you open a citation's PDF at the designated location by clicking on the quotation in Word?" https://forums.zotero.org/discussion/comment/384273/
- "Word integration: doubleclick to open the paper in Zotero". https://forums.zotero.org/discussion/comment/497792/
- "Opening attached file of citation during wordprocessing". https://forums.zotero.org/discussion/comment/115202/

### T10 · Quote plus citation (3)

- "Copying a quote with a citation" (May 2026), modelled on iBooks. In Zotero, copying an annotation includes "a basic author-date citation", and Quick Copy styles are coming. https://forums.zotero.org/discussion/131426/
- "Copy/paste with citation and page number". https://forums.zotero.org/discussion/comment/414327
- Counter-wish: "Remove backlink to Zotero file when copying & pasting text from annotations". Users want the quote clean. https://forums.zotero.org/discussion/comment/441590/

### T11 · Formatted citations for email, Slack, browser and plain text (4)

- Papers' Magic Citations "mainly helps when writing in email or a browser" (bwiernik, 2017). BBT then added formatted output to its picker.
- "Quick way to get formatted citation… into clip-board" (2022): the user got HTML code. Fix: untick "Copy as HTML". "some programs may not handle it properly." https://forums.zotero.org/discussion/comment/408559/
- "Citation Formatting Lost – LibreOffice – Copy/Paste". https://forums.zotero.org/discussion/comment/383646/
- "preserving rich text formatting (italics) in citations". https://forums.zotero.org/discussion/comment/240166

### T12 · Slides (4)

- "A Plug-in for Power Point" (Dec 2018–May 2026). Staff: "A PowerPoint plugin is very unlikely to happen." Workarounds are hand-written author-date text on slides, a bibliography built in Word and pasted on the last slide, and slides made in Word then exported to PDF. https://forums.zotero.org/discussion/comment/322078
- Feb 2025: "PowerPoint does not have the integration tools that Word does"; "I urgently need such a plugin." https://forums.zotero.org/discussion/comment/486421/
- CitePoint (May 2026, experimental Windows add-in with slide-level numeric references): "a wonderful idea and I can't wait to try it out". https://forums.zotero.org/discussion/comment/513067/. Also zotero-ppt-picker (German only).

### T13 · Privacy and offline (4)

- Loved: "I can use it offline, have my all documents synced" (HN kmaitreys, 2026).
- Google Docs makes network checks even when the document is available offline (2025 thread above).
- Logseq "isn't 'Privacy First' at all" (2022).
- Self-hosting sync is hard: "I just wish they made it as easy as a compose file to run this on prem" (HN, 2026).

### T14 · Accessibility, keyboard-only and dark mode (5)

- Zotero citation dialog accessibility beta (Feb 2024): NVDA worked well. JAWS did not reliably announce page, prefix and suffix fields. The path to the page field was hard to discover. "counterintuitive to what we usually do when exploring a new app using the keyboard" (SunDial). https://forums.zotero.org/discussion/112336/
- Dark mode: "Quick Format Citation dialog has white square in dark theme". https://forums.zotero.org/discussion/comment/359414/. In "[Bug] Zotero 7 Beta in Dark Mode with Google Docs… Can't see text when entering citation", text was invisible. https://forums.zotero.org/discussion/comment/454098/
- Keyboard-only key copy (T3).

### T15 · Trust: metadata, fake references, retractions (5)

- Mendeley (Capterra): "the auto reference is not accurate". Manual checks are needed.
- HN (2026): one camp says LLM metadata is good enough, another warns against AI-generated references.
- citecheck CLI: "bibliographies full of references that simply don't exist", and "a false accusation of fabrication is worse than a missed one". https://dev.to/tecmindsgmbhch/i-built-a-cli-that-checks-whether-the-references-in-your-bibliography-actually-exist-6f5
- Zotero added Retraction Watch notifications (HN, Dec 2025), and users noticed.
- EndNote: "consistently messes up my APA references" (Capterra).

### T16 · Scope: per-project libraries (4)

- "Limiting CAYW to specific collection" (Dec 2023). BBT: "I can limit the results, but not what shows up in the picker." https://github.com/retorquere/zotero-better-bibtex/discussions/2731
- "Multiple local libraries" and "Multiple library support" threads (2008–2023). https://forums.zotero.org/discussion/comment/447184/
- Typst user split .bib files per chapter. HN user symlinks one .bib into every project.

### T17 · Odd sources (4)

- Social posts: "Since social media is playing a big part in research now…" (Aug 2024 to Mar 2026). Workaround is the Forum Post item type with the username in brackets. https://forums.zotero.org/discussion/comment/474713/
- Video timestamps (T6).
- Legal: a law school says faculty find Zotero's Bluebook support inadequate, and Juris-M "seems… a one-person operation". Zotero: "We're just not the people to build this product." https://forums.zotero.org/discussion/comment/312936. The r/Lawyertalk angle is *unverified* (Reddit blocked).

### T18 · Citation counts (2)

- A field request (Oct 2023) was "solved with plug-ins". https://forums.zotero.org/discussion/108271/. This is a library-browsing need, not a citing need.

### What people love (counter-weight)

- Free, open and long-lived. "Zotero is the best." "an absolute godsend" (HN 2026).
- Browser capture: "capture from the browser is Zotero's winning feature for me" (HN 2026).
- Automatic bibliography: "my absolutely favorite feature of Zotero is automatically generating the bibliography" (Zotero Forums 2018).
- One-click style switching: "change citation styles with pretty much a click of a button" (Capterra, Paperpile).
- Fast keyboard launchers: ZotHero ("I use it everyday") and Raycast ("exactly what I want").

---

## 30 most promising small features and expectations for Ibis

Evidence strength: **S** = several independent threads over years, **M** = 2–3 sources or one active thread, **W** = single or indirect source. "Planned" means it is already on ROADMAP.md, and the evidence supports its priority.

| # | Feature or expectation | Who wants it | Evidence | Pragmatic Ibis approach (within principles) |
|---|---|---|---|---|
| 1 | Global hotkey picker that works in any app, Zotero running or not | Everyone outside Word: Notion, Obsidian, email and LaTeX users | **S** (T1) | Core product. Make the "works when Zotero is closed" milestone (0.3) visible in messaging, because "Zotero must run" is the caveat every launcher hack carries. |
| 2 | Opens instantly and searches instantly at 40k+ items, typo-tolerant | Large-library users | **S** (T2) | Add a latency budget test with a synthetic 50k-item fixture in CI (e.g. under 50 ms per keystroke). State the number publicly. |
| 3 | Window always comes to the front with focus, and returns focus afterwards | TeXstudio, Windows and AHK users | **S** (T1, T4) | Add per-OS focus tests to the 0.4 compatibility matrix. If focus can't be taken, say so in the UI, never silently. |
| 4 | "Just the key" as the default output, with one keystroke for a second format | LaTeX, Typst and Pandoc users | **S** (T3) | Already the default. Add a modifier to switch format for that copy (e.g. Shift+Enter copies `\cite{}`, Enter copies the bare key) without visiting settings. |
| 5 | Multi-select, then one citation for all | Everyone | **M** (Zotero 7 beta feedback) | Planned (0.3). Keep the list open after a selection, which users complained about in Zotero. |
| 6 | Type the page straight into the search field (`smith 2020 p 45`, `, 45`) | Humanities and legal users | **M** (T4, T6) | Planned (page numbers). Parse a trailing locator in the query and show it as a chip. Never guess silently: if the parse is ambiguous, show the interpretation. |
| 7 | Locator labels beyond pages: chapter, section, timestamp `00:12:31` | Media studies, journalism, podcasters | **M** (T6) | Use CSL locator types. Accept `hh:mm:ss` as a "time" locator where the style supports it. |
| 8 | Recently cited by Ibis: down-arrow on an empty query | Everyone | **M** (T5, asked since 2008) | Keep a local, opt-out history of record identities (source + native key) only, never content. Show it on an empty query. Add a clear-history control. |
| 9 | Recently added to the library: up-arrow, or sort | People citing what they just saved | **M** (T5) | Use Zotero `dateAdded` or file order. Read-only, so no writes are needed. |
| 10 | Live preview of exactly what will be pasted | Former classic-dialog users | **S** (T4, 2026 backlash) | Planned (0.3 preview). Always show the final string or rich text before copying, including for key formats. |
| 11 | Omit author, prefix and suffix visible at one level, not hidden | Author-date writers | **M** (T4) | Show compact inline toggles in the preview row (e.g. `-` prefix for suppress author, the Pandoc `-@key` idiom). |
| 12 | Distinguish same-author, same-year items in results | Prolific-author fields | **M** (T4) | Always show title fragment, venue and key in the result row, never author-year alone. |
| 13 | Formatted citation as plain **and** rich text at once | Email, Slack, Google Docs, slides | **M** (T11) | Planned. Put both flavours on the clipboard so the target app picks one, which avoids the "Copy as HTML" trap. Document how Slack and Gmail behave. |
| 14 | Slide-friendly output: short citation plus a references block for the last slide | Teachers, conference speakers | **M** (T12) | No add-in needed: a "slides" profile that copies `(Smith 2020)` and appends to a session "cited list", then copy the formatted bibliography of everything cited this session. |
| 15 | Session bibliography: "copy references for everything I cited today" | Slides, email and Notion users | **W–M** (T12 workaround) | Build it from local history (#8). Purely derived, never written to the library. |
| 16 | Insert into the previous app and restore the clipboard | Everyone using launcher hacks | **S** (T1, the Automator scripts did exactly this) | Planned (0.4). Report "copied, not inserted" with a reason when insertion fails. |
| 17 | Scope the picker to a project: a collection, a .bib, or a folder of .bib files | Thesis writers, labs | **M** (T16) | Pick the active source or collection from the picker. Remember the choice per destination profile. Allow several .bib files as one merged, read-only view. |
| 18 | Auto-reload when the exported .bib changes, keeping the last good snapshot | Obsidian and BBT auto-export users | **M** (T7) | Planned (0.1). Mention it because users explicitly complain about restart-to-refresh. |
| 19 | Warn when citation keys are unstable (unpinned BBT keys) or duplicated | Collaborators, Typst Zotero-sync users | **M** (T8) | Planned health check, explain-only: "these 12 keys are not pinned, so collaborators may see different keys." Never pin them for the user. |
| 20 | Show the key's provenance: which source and library a result came from | Group-library users | **M** (T8) | Show a source badge per row. Record identity is source + native key, which matches Ibis's rules. |
| 21 | Open the item: in Zotero, or the PDF at the cited page | Writers revising drafts | **M** (T9) | Add a secondary action (e.g. Ctrl+O) that opens `zotero://select/...` or `zotero://open-pdf/...?page=N`. That is a local URL launch, not network use. |
| 22 | "Look up the key under my cursor": paste or select a key and see the record | Markdown and LaTeX readers of drafts | **W–M** (T9 inverse) | If the picker opens with a key in the query, show that record first, with "open" and "copy formatted". |
| 23 | Copy a quote with its page-correct citation | Note-takers, humanities | **M** (T10) | Planned after 1.0 (cite a highlight). Keep the quote clean, with no backlink junk unless asked. |
| 24 | Bare-DOI fallback: paste a DOI and get a usable key or citation | Typst and Quarto users | **M** (T7, Quarto loved for this) | Local-first: if the DOI is in a library, find it there. A Crossref lookup only under the opt-in network ADR (verification), and never write it to the library. Offer "copy CSL-JSON / BibTeX entry" for the user to paste. |
| 25 | Verify a bibliography: missing DOIs, duplicates, retracted, probably fake | Students, supervisors, AI-assisted writers | **M** (T15) | Planned (0.5, opt-in). Explain-only, with the cautious wording citecheck uses ("could not find a match" rather than "fake"). |
| 26 | Accessible picker: screen readers announce the locator field and keyboard path | Blind and low-vision researchers | **M** (T14) | Planned (1.0). Test JAWS as well as NVDA, since JAWS was the gap users reported in Zotero. |
| 27 | Dark mode that follows the OS, with no white boxes | Night writers | **M** (T14) | Ship theme tokens and add a contrast snapshot test for the picker in both themes. |
| 28 | Keyboard cheat sheet inside the picker (`?`) | Everyone | **M** (T4: features exist but go undiscovered) | A one-screen overlay with no docs trip. Cheap and addresses the "No way!" discovery problem. |
| 29 | Works with plain .bib and nothing else | grep and text-file users, HN "ditching Zotero" crowd | **M** (T3, T7) | Already true. Market it: "a .bib file is enough; Zotero optional". |
| 30 | Stays quiet and local: no account, no cloud, no telemetry by default | Logseq and Obsidian privacy users | **M** (T13) | Already a principle. Keep PRIVACY.md short and show "offline" visibly in the picker footer. |

### Surprising or experimental ideas (flagged separately)

- **Double-tap modifier trigger** (e.g. tap Shift twice), as in Bookends and Papers. Users said it was "easily remembered". It is riskier than a chord (accidental triggers, OS hooks), so it would be an opt-in experiment, and it may need accessibility permissions on macOS.
- **Placeholder citations for later conversion**: copy `{Smith, 2020 #ZK9XY}`-style scannable tokens for Bear or Scrivener drafts, converted later by Zotero RTF/ODF Scan. Several plain-text writers want this. Ibis could emit an RTF/ODF-Scan-compatible token as one more output format (templates are data).
- **"Cite what I'm reading"**: if Zotero has a PDF open, offer it as the first result, as Zotero 7's "open documents" does. That needs the Zotero local API to expose open tabs, and is unverified for Ibis's access path.
- **Current-page capture**: pre-fill the locator with the page the Zotero reader is showing. It depends on the same unverified signal.
- **Timestamp from clipboard**: if the clipboard holds a YouTube URL with `t=754`, offer `00:12:34` as the locator. It's a small, local parse, but it is a clipboard read, which raises privacy questions, so it would need opt-in.
- **Social-post records** (tweets, Mastodon, LinkedIn): Ibis can't fix item types, but the health check could explain "this record is a Forum Post used for social media; APA needs the username field".
- **Legal short forms** (*id.*, *supra*) need document context, which a stateless picker lacks. Session history (#8) could enable a "same as last" token. This is low priority, and lawyer demand is unverified.
- **Shareable bibliography link** (an HN wish) conflicts with no-network. Instead: "export the cited-this-session list as CSL-JSON or .bib" for sharing by any channel.

---

## Lessons for Ibis (adopt-rethought / complement / skip)

| Pain point or feature | Decision | Why |
|---|---|---|
| Global picker that Zotero declined to build | **Adopt (core)** | Eight years of requests, and Zotero says "no current plans". Users currently assemble it from Raycast, Alfred, AHK and BBT. |
| Word and Google Docs refresh slowness | **Skip / complement** | Ibis doesn't manage live document fields. It complements Zotero rather than competing on field updates. |
| Lost preview and hidden options in Zotero 8+ | **Adopt-rethought** | Always-visible preview with inline toggles. This is the main 2026 complaint, and Ibis's design can avoid it from day one. |
| Recent, selected and open items | **Adopt-rethought** | Local identity-only history. It is cheap and the most-loved Zotero 7 change. |
| Locator in the query, timestamps | **Adopt** | Discoverability matters more than capability (users didn't know the feature existed). |
| PowerPoint and Keynote add-ins | **Complement** | Session bibliography and rich-text copy cover slides without add-ins. Zotero says an add-in is unlikely. |
| Key instability across collaborators | **Adopt (explain-only)** | The health check warns, and Ibis never pins or writes. |
| Jump to source PDF at a page | **Adopt-rethought** | Open via a `zotero://` URL from the picker. It is read-only and local. |
| Quote plus citation | **Later (planned)** | Zotero itself is moving here, so Ibis should match its output conventions. |
| DOI lookup and verification | **Opt-in only** | Wanted, but network use requires an ADR and opt-in. Never auto-add to libraries. |
| Citation counts, social item types, Bluebook | **Skip** | These are library or data-model concerns that belong to Zotero, Juris-M and CSL. |
| Dark mode and accessibility | **Adopt** | Competitors visibly regressed here. Snapshot and screen-reader tests are cheap insurance. |

---

## Sources

Zotero Forums
- https://forums.zotero.org/discussion/68793/ (Magic citations request, 2017–18)
- https://forums.zotero.org/discussion/comment/501094/ (Floating citation window, 2023–25)
- https://forums.zotero.org/discussion/112051/ (open picker and copy to clipboard, 2024)
- https://forums.zotero.org/discussion/80430/ (AHK Windows picker, 2019–20)
- https://forums.zotero.org/discussion/comment/325449 (ZotHero)
- https://forums.zotero.org/discussion/comment/419701 (Word plugin slow)
- https://forums.zotero.org/discussion/87427/ (quick jump to cited document)
- https://forums.zotero.org/discussion/comment/384273/ · https://forums.zotero.org/discussion/comment/497792/ · https://forums.zotero.org/discussion/comment/115202/
- https://forums.zotero.org/discussion/123834 (Google Docs slow, 2025)
- https://forums.zotero.org/discussion/comment/360264 · https://forums.zotero.org/discussion/comment/485811/ · https://forums.zotero.org/discussion/comment/383706/ (copy citekey)
- https://forums.zotero.org/discussion/comment/454309/ (unformatted placeholders)
- https://forums.zotero.org/discussion/comment/511839/ (Classic Citation Mode, 2026)
- https://forums.zotero.org/discussion/comment/516944/ (new dialog hides options, Aug 2026)
- https://forums.zotero.org/discussion/130357/ (page-number shortcut, 2026)
- https://forums.zotero.org/discussion/comment/436770 (picker not brought to front)
- https://forums.zotero.org/discussion/3458/ · https://forums.zotero.org/discussion/comment/444879 · https://forums.zotero.org/discussion/111073/ (recent and selected items)
- https://forums.zotero.org/discussion/130927/ · https://forums.zotero.org/discussion/comment/174113/ (timestamps)
- https://forums.zotero.org/discussion/133280/ (locators in bibliography)
- https://forums.zotero.org/discussion/131426/ · https://forums.zotero.org/discussion/comment/414327 · https://forums.zotero.org/discussion/comment/441590/ (quote plus citation)
- https://forums.zotero.org/discussion/comment/408559/ · https://forums.zotero.org/discussion/comment/383646/ · https://forums.zotero.org/discussion/comment/240166 (formatted copy)
- https://forums.zotero.org/discussion/comment/322078 · https://forums.zotero.org/discussion/comment/486421/ · https://forums.zotero.org/discussion/comment/513067/ (PowerPoint)
- https://forums.zotero.org/discussion/comment/475964/ · https://forums.zotero.org/discussion/comment/503315 (keys across collaborators)
- https://forums.zotero.org/discussion/112336/ (accessibility) · https://forums.zotero.org/discussion/comment/359414/ · https://forums.zotero.org/discussion/comment/454098/ (dark mode)
- https://forums.zotero.org/discussion/comment/474713/ (social media item type)
- https://forums.zotero.org/discussion/comment/312936 (Juris-M and Bluebook)
- https://forums.zotero.org/discussion/108271/ (citation counts)
- https://forums.zotero.org/discussion/comment/330209 (Scannable Cite and Scrivener)
- https://forums.zotero.org/discussion/comment/447184/ (multiple local libraries)

Hacker News
- https://news.ycombinator.com/item?id=48809916 (Ditching Zotero for a Text File, 2026) and https://atthis.link/blog/2026/57207.html
- https://news.ycombinator.com/item?id=46735616 (Zotero 8, 2026)
- https://news.ycombinator.com/item?id=30714121 (Zotero 6, 2022)
- https://news.ycombinator.com/item?id=29774097 (Zotero, 2022)

Other forums, GitHub and reviews
- https://forum.obsidian.md/t/citations-and-bibliography/11495
- https://forum.obsidian.md/t/citing-a-zotero-paper-with-a-link-to-zotero-adding-it-to-references-best-way/100674
- https://forum.obsidian.md/t/new-plugin-citations-with-zotero/9793?page=6
- https://forum.typst.app/t/feature-suggestion-reference-management-without-a-third-party-app/4648
- https://forum.typst.app/t/how-to-change-the-citation-key-for-zotero-sync/7707
- https://forum.typst.app/t/typst-for-a-phd/5098/8
- https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656
- https://forum.eastgate.com/t/bookends-floating-citations/1539
- https://github.com/retorquere/zotero-better-bibtex/discussions/2731
- https://www.r-bloggers.com/2020/11/rstudio-1-4-preview-citations/
- https://www.capterra.com/p/233181/Paperpile/reviews/ · https://www.capterra.com/p/234808/EndNote/reviews/ · https://www.capterra.com/p/233913/Mendeley/reviews/
- https://www.g2.com/products/zotero (rating only, 4.4/5 from 99 reviews; text not visible)
- https://dev.to/tecmindsgmbhch/i-built-a-cli-that-checks-whether-the-references-in-your-bibliography-actually-exist-6f5
- https://hackers.pub/tags/zotero (Mastodon-adjacent; little relevant content)
- https://reddit.birdcat.cafe/r/research/comments/1jqyete/reference_managers (Reddit mirror, r/research: Zotero satisfied, Mendeley bugs, EndNote licence hassle)
