# Ibis competitive research: feature map and priorities

Written 2026-10-19 from nine research files in this folder (01 to 09). Each file has sources, quotes and an adopt / complement / skip table; claims marked "unverified" there are not relied on here. Reddit and X could not be reached from the research environment, so user evidence comes mostly from Zotero, Obsidian, Typst and Hacker News threads.

## The short version

1. **The slot is real and empty.** For eight years people have asked Zotero for a "cite from anywhere" window; Zotero says it has no plans to build one. On macOS people assemble it from Raycast, Alfred and Better BibTeX scripts; on Windows and Linux almost nothing maintained exists. Bookends (Mac, paid) and Cite Kitten (Mac, $15) are the only real products. A free, fast, cross-platform picker that works with Zotero open *or closed* and with a plain `.bib` is unique.
2. **Everyone else breaks on churn.** Zotero shipped versions 8, 9 and 10 in 2026; launchers, Obsidian plugins and BBT clients broke each time. Ibis wins on reliability by reading only documented interfaces, testing recorded responses from every Zotero version, and saying clearly what is wrong ("turn on the local API", "this key changed").
3. **Speed and visible options are the top complaints about incumbents.** Zotero 8's new citation dialog hid the page and omit-author options and lost the preview; Word and Google Docs plugins take seconds to minutes on long documents. Ibis should always show the preview, accept the page number while searching, and publish a measured search time on a 50,000-item library.
4. **Complement, don't replace.** Zotero keeps the library, PDFs, sync and live Word fields. Better BibTeX keeps generating keys. LaTeX, Typst and Pandoc keep formatting the final document. Ibis is the fast layer in between: **find, cite, check, anywhere.**
5. **Biggest side opportunities for little code:** a session bibliography (everything cited today, for slides, email or show notes), citation checking of a manuscript against the library (offline), a citation language server for every code editor, and a small read-only AI (MCP) server. Each reuses the same core.

## Positioning: where Ibis sits

| Tool | What it owns | What Ibis does alongside it |
|---|---|---|
| Zotero | Collecting, PDFs, annotations, sync, live Word/LibreOffice/Google Docs citations | Cites from it in every other app, even while it is closed; opens items and PDFs at the page via `zotero://` links; never writes to it |
| Better BibTeX | Stable citation keys, auto-exported `.bib` | Reads its keys and exports; serves the same "Cite as you Write" contract so its editor plugins also work from `.bib` or closed Zotero |
| LaTeX / Typst / Pandoc / Quarto | Formatting the finished document | Inserts exactly correct key syntax (escaping, locators, multi-cite) and checks a manuscript's keys before you build |
| Obsidian, Logseq, Markdown apps | Notes and literature-note templates | A picker that works in all of them with no plugin and no cloud account |
| Word / Google Docs / slides / email | Writing | Formatted citations as rich and plain text, inserted in place with clipboard restored, plus a session bibliography |
| AI assistants | Drafting | Real keys from your library (read-only MCP), and a checker that catches keys that do not exist |
| Raycast, Alfred, KRunner, PowerToys | Launching | A stable `ibis --json` CLI and `ibis toggle` that their extensions can call |

## Feature map

Legend: **Have** = in Ibis now. **Planned** = already on the roadmap. **New** = suggested by this research. Where it comes from = who does it best today.

### 1. Picker (the core experience)

| Feature | Status | Where it comes from / why |
|---|---|---|
| Global shortcut, search in any language, copy keys (Pandoc, BibLaTeX, LaTeX, Typst) | Have | Raycast, ZotHero, Bookends; none cover Windows + Linux + Typst |
| Search by author, title, year, key, not key alone | Have | Overleaf's free tier matches keys only; most praised tools match author and title |
| Measured speed on a 50k-item library, published | New (extends #9) | Every speed claim found was self-reported; Zotero users report 30 s lookups |
| Rows that tell same-author, same-year items apart (title, venue, key, source badge) | New (design) | Zotero 8 complaint |
| Page number typed in the search (`smith 2020 p 45`) shown as a chip | New #354 | Nobody lets you type the page while searching; all need a second "edit" step |
| Locator types beyond pages: chapter, section, verse, timestamp | Planned #24, raise priority | Media, religious studies, legal secondary sources |
| Several references in one citation; list stays open after a pick | Planned | Zotero 7 complaint about the list closing |
| Prefix, suffix, omit author visible in the preview row | Planned, make visible | Zotero 8 hid them; main 2026 complaint |
| Live preview of exactly what will be pasted | Planned 0.3 | Zotero removed it in 8 and restored it in 10 after backlash |
| Recently cited on an empty search (stores only which records, never content, with a clear button) | Planned #45, raise priority | Asked since 2008; Zotero 7's "open items" was the best-loved change |
| Recently added to the library | New | Citing what you just saved |
| Switch output format for one copy with a modifier (e.g. Shift+Enter) | New | LaTeX users want `\cite{}` and bare key alternately |
| `?` shows all keyboard shortcuts | New | Users don't discover existing features |
| Open the item in Zotero, or the PDF at the cited page | New #359 | Writers revising drafts; local link launch, no network |
| Restrict to one collection, project `.bib` or several `.bib` files merged | New (partly planned with groups) | Thesis writers and labs |
| Search by DOI, PMID, ISBN, arXiv ID inside the library | New #358 | Clinicians, Wikipedians; offline |

### 2. Sources (read-only, always)

| Feature | Status | Notes |
|---|---|---|
| BibTeX / BibLaTeX that survives damaged files, auto-reload | Have | Users explicitly complain about restart-to-refresh elsewhere |
| Zotero via local API, personal library | Have | Give a precise message when the local API is off (Zotero 8 broke Obsidian users this way) |
| Zotero groups | Planned 0.2 #298 | |
| Zotero while closed (read-only snapshot of the database) | Planned 0.3 #14 | Raycast, ZotLit and zotcite prove demand; they crashed on large libraries and schema changes, so test every Zotero version (#15) |
| Read Zotero's native Citation Key field first, Better BibTeX second, warn on changed keys | New detail | BBT's 2026 migrations changed keys ("broke my PhD thesis") |
| RIS, CSL-JSON | Planned #41 | The exit route from Mendeley, EndNote, Citavi, Paperpile; Citavi campus licences are ending across Germany |
| `CITATION.cff`, Hayagriva YAML | New, later | Software and dataset citation; Typst users |
| Kindle clippings, bookmark exports | Experimental, after 1.0 | |

### 3. Outputs (templates are data)

| Output | Status | Notes |
|---|---|---|
| Keys: Pandoc, BibLaTeX, natbib/LaTeX, Typst, with correct escaping | Have | Edge cases from research: Pandoc `@{...}` braces, Typst `#cite(label("..."))` for keys with `/` (#336, #332 already cover two) |
| Formatted CSL citations and bibliography, plain + rich text together | Planned 0.3 | Put HTML, RTF and plain on the clipboard at once so every app picks the right one |
| Wikipedia `{{cite}}` templates | New #357 | One template; Wikipedia's own tool misses non-English metadata |
| Markdown link, code comment | New | Software engineers, note-takers |
| Zotero "scannable cite" placeholder | New | Scrivener, Pages, Ulysses users convert later with Zotero RTF/ODF Scan |
| `zotero://` link variable in templates | New | Anki, Obsidian, Notion back-links |

### 4. Delivery

| Feature | Status | Notes |
|---|---|---|
| Copy with visible result | Have | |
| Insert into the previous app, clipboard restored, explicit copy fallback | Planned 0.4 | Raycast's paste silently pasted nothing in Oct 2026; Ibis's "never fail silently" is a real differentiator |
| Mark restored clipboard as transient so clipboard-history apps don't record it | New detail (0.4) | macOS and Windows both have markers |
| Detect secure input / elevated windows / remote desktop and fall back to copy with the reason | New detail (0.4) | Known silent-failure causes |
| `ibis toggle` command users bind as a desktop shortcut | New (with #33) | Makes the shortcut work on every Linux desktop, including Wayland |
| Session bibliography: formatted list of everything cited in this session | New #356 | Slides, podcasts, newsletters, journalists. Biggest non-paper gap: Zotero says a PowerPoint plug-in is "very unlikely" |
| Slide destination profile (short citation + session bibliography) | New (0.4 profiles) | |

### 5. Integrations

| Integration | Status | Notes |
|---|---|---|
| Stable `ibis search/cite --json` | New detail (0.5) | Lets Raycast, Alfred, PowerToys and KRunner extensions be thin |
| Better BibTeX "Cite as you Write"-compatible endpoint | Planned 0.5 #42 | Don't take Zotero's port 23119; put the token in the URL path since CAYW clients send no headers; reject browser `Origin`. Works for VS Code, TeXstudio, Emacs, Vim, Sublime, Obsidian with one setting change |
| Read-only MCP server for AI assistants | Planned 0.5 #43 | Five tools at most (search, get, format, check citations, check reference); single binary; works with Zotero closed; treats library text as untrusted. The popular Zotero MCP server has 53 tools, writes to the library and needs Python |
| Citation language server `ibis lsp` (completion, hover, unknown-key warnings) | New #355 | No maintained cross-editor one exists (last release 2021). Neovim, Helix, Emacs, Zed, VS Code |
| `ibis://` open/search links | New, small | Notes apps and scripts |
| One ADR for the public contracts (endpoint, CLI JSON, URL scheme) | New, before 0.5 | Hard to change once people depend on them |
| Browser extension via native messaging | Planned after 1.0 | Overleaf, Google Docs, Notion in the browser |
| Zotero-compatible Word citations (pasted fields Zotero can refresh) | Experiment after 1.0 | Untested; Zotero's field format is internal, not a contract |
| Ibis Zotero plugin, LibreOffice extension, Google Docs add-on | Skip | Break on every Zotero major release; Google's add-on runs on Google's servers and can't reach a local app |

### 6. Checking (explain-only, never edits)

| Feature | Status | Notes |
|---|---|---|
| Library health: duplicate keys/DOIs, invalid DOI/ISBN, odd names, unbalanced braces, unpinned or changed keys | Planned #39 | Model the checks on JabRef 6's integrity checker |
| Check a manuscript (`.md`, `.tex`, `.typ`) against the library: unknown keys, ambiguous keys, retracted items | Planned #44, raise priority | Offline. Catches AI drafts citing plausible-looking keys. The useful core of scite and Recite without uploading anything |
| Retraction warnings from the Retraction Watch data (opt-in download, matched locally) | New #360, under the verification ADR | Say which kind of notice (retraction, correction, concern) and allow acknowledging per item; Zotero users complained about false alarms. Check the dataset licence first |
| DOI lookup to verify or fill a missing reference | Planned (optional verification) | Opt-in only. Report "found / differs / not found", never "fake": AI judges flagged half of real references as fake in one benchmark |

## Out of scope (on purpose)

- Managing a library, PDFs, sync, collaboration: Zotero does this.
- Live, refreshable Word and Google Docs fields: incumbents are slow here and Ibis would inherit the same fragile APIs.
- AI writing, "find a source for this claim", chat with your library.
- Discovery tools (Semantic Scholar, Connected Papers, ResearchRabbit): they already export into Zotero.
- Legal short forms (*id.*, *supra*), genealogy citation, scripture text lookup, web page archiving.
- Writing anything to Zotero, even though Zotero 10's local API now allows it.

## Priorities placed on the roadmap (proposal)

These are proposals for the roadmap owner; nothing has been changed in `ROADMAP.md`. New ideas were filed as triage issues #354 to #360 without milestones.

**0.2 Shared preview (only cheap things that shape first impressions)**
1. Clear guidance when Zotero's local API is off, naming the exact setting.
2. Result rows that tell similar items apart, with a source badge (part of the redesign #223).
3. `?` keyboard overlay.
4. A search-speed budget test on a synthetic 50,000-item library (#9).

**0.3 Styles and Zotero offline**
1. Page number typed in the search, shown as a chip; locator types beyond pages (#24).
2. Preview always visible, with prefix, suffix and omit author in view.
3. Recently cited (identity only, #45) and recently added.
4. Plain + rich text on the clipboard together.
5. Native Citation Key field first, Better BibTeX second, changed-key warning (with #14).
6. Open in Zotero / PDF at page.
7. Identifier search (DOI, PMID, ISBN, arXiv) inside the library.

**0.4 Insertion**
1. Transient clipboard markers; secure input, elevated window and remote desktop detection.
2. `ibis toggle` for Wayland and any desktop (#33).
3. Session bibliography and a slide profile.
4. Extra output templates: Wikipedia, Markdown link, code comment, scannable cite.

**0.5 Tools and health**
1. ADR for public contracts (endpoint, CLI JSON, URL scheme), then stable `--json`.
2. CAYW endpoint (#42) with the token-in-path design.
3. Manuscript check (#44) and health checks (#39).
4. Read-only MCP (#43), five tools.
5. `ibis lsp`.
6. Opt-in retraction warnings and DOI verification, one network ADR.
7. RIS and CSL-JSON (#41).

**After 1.0 (added to the existing list)**: `CITATION.cff` and Hayagriva sources, Zotero-compatible Word citation experiment, Kindle and bookmark sources, double-tap trigger experiment, QR code for a reference.

## Round two (2026-10-19, files 10 to 14)

**Technology: keep the stack, fix three things.** Tauri 2 with a Rust core and a React interface is the right shape; Raycast 2.0 chose the same. Web engines handle text input, input methods, right-to-left text and screen readers best, which are the hardest parts of a picker. Every alternative checked (Slint, Iced, GPUI, egui, Flutter, Compose, Avalonia, three native UIs) is weaker on accessibility or triples the work. Eight measurable tripwires for revisiting this are in file 14.
1. Citation formatting only runs inside the window, so the CLI, MCP server and editor endpoint cannot format. Move it to a shared crate with an embedded JS engine before 0.5 (#366).
2. Search slows on big libraries: 135–165 ms per keystroke for 1–2 letters at 100k items, and stale searches queue up behind a lock. Fixes in #364.
3. Real user-facing speed budgets (release build, inside the app) instead of debug ceilings (#9 comment), including a summon after long idle, since hidden webviews may be throttled (#365).

**Search in other scripts (#363).** Persian and Arabic letter variants and tatweel, hiragana vs katakana, and Ł/Ø/æ/œ/ı miss matches; Japanese voiced kana and Indic vowel signs over-match. Input-method Enter is already handled correctly.

**Regional needs (file 10).**
- Citavi campus licences are ending across German-speaking universities through 2026, and Zotero is the recommended replacement. A German interface and a "Coming from Citavi" page would pay off.
- China's GB/T 7714-2025 took effect on 2026-07-01.
- WPS (China) and HWP (Korea) have no working Zotero integration, so they need paste profiles.
- Formatted output should show which citation language it uses instead of silently following the interface language.

**Interaction (file 12).**
- The footer says what Enter will do and where ("↵ Insert into Word"). Holding Alt shows the alternative.
- One key table for every region of the window.
- Screen readers: the search box acts as a combobox, F6 moves between regions, and one key jumps to the page field.
- When nothing matches, show useful actions instead of an empty list.
- A searchable ⌘K menu with synonyms.
- Teach shortcuts after mouse use.
- Proposal needing the maintainer's agreement: Escape keeps the tray for a minute (undo) instead of asking "are you sure".

**Devices and cloud (file 13).**
- An optional read-only Zotero web library source for people without Zotero desktop. It syncs into a local cache and never sends searches to Zotero's servers, refuses write keys, and keeps the key in the system keychain. It needs a network ADR.
- Windows and Linux ARM64 builds and a minimum-OS table.
- An installer that IT departments can deploy.
- Fall back to copying, with the reason, in remote desktops.
- Settings and history portable through a folder the person already syncs (no Ibis cloud).
- Warn when Zotero's data folder sits in a cloud-synced folder.
- A web version from the same core later; first, a CI check that the core builds for WebAssembly.
- An iOS keyboard only after 1.0, since it needs a paid Apple account.

**Added to the roadmap proposal.**
- 0.2: ARM64 builds if cheap.
- 0.3: #363, #364.
- 0.4: remote-desktop fallback.
- 0.5: #366 before CAYW and MCP; optional Zotero web source under a network ADR.
- After 1.0: Ibis Web, iOS keyboard.

## Files

| File | Covers |
|---|---|
| 01-zotero-ecosystem.md | Zotero 7–10, citation dialog, Word/LibreOffice/Google Docs plugins, Better BibTeX, CAYW contract, local API |
| 02-commercial-managers.md | Mendeley, EndNote, Paperpile, Citavi, ReadCube Papers, Bookends, RefWorks, Sciwheel, Citationsy, MyBib, Cite This For Me |
| 03-latex-typst-pandoc-editors.md | JabRef, BibDesk, Overleaf, TeXstudio, VS Code, Quarto, Typst, Emacs, Vim, Zettlr |
| 04-notes-and-writing-apps.md | Obsidian, Logseq, Notion, Markdown apps, Scrivener, Google Docs, Word, LibreOffice |
| 05-launchers-and-quick-cite.md | Raycast, Alfred, PowerToys, KRunner, Cite Kitten and other quick pickers |
| 06-ai-and-adjacent.md | Retraction data, reference checkers, AI assistants, MCP servers, multilingual styles |
| 07-integration-mechanisms.md | How to integrate: paste, Word, LibreOffice, Google Docs, browser, CAYW, LSP, MCP, Wayland; recommended architecture |
| 08-user-voices.md | 18 themes of user wishes and complaints, 30 small features |
| 09-niche-uses.md | 19 niches beyond papers: slides, Wikipedia, software, journalism, media, law (out) |
| 10-regional-and-multilingual.md | China, Japan, Korea, German-speaking countries, France, Russia, Latin America, India, Arabic and Persian |
| 11-speed-and-technology.md | Search speed measurements, matching libraries, webview idle, SQLite snapshots, citeproc engines, clipboard |
| 12-interaction-ideas.md | 25 interaction ideas from Raycast, Alfred, 1Password, Superhuman, Linear, Spotlight, Zotero 10 |
| 13-devices-and-cloud.md | Zotero web library, mobile, web-only setups, several computers, cross-OS realities |
| 14-stack-review.md | Tauri vs Electron, native, Slint, Iced, GPUI, Flutter, Avalonia, Compose; tripwires |
