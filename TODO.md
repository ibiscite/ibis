# To do

Work in [GUIDE.md](GUIDE.md). Numbers link to the original scope and evidence.

## Mac

- [ ] Qualify Apple silicon Nightly, startup recovery, Sparkle safe mode, and the public beta. Require Developer ID signing and notarization for public 1.0. [#2443](https://github.com/ibiscite/ibis/issues/2443) [#2558](https://github.com/ibiscite/ibis/issues/2558) [#2512](https://github.com/ibiscite/ibis/issues/2512) [#1382](https://github.com/ibiscite/ibis/issues/1382)
- [ ] Finish picker empty states, citation details, contrast, disabled actions, repeated authors and meaningful secondary text. [#2554](https://github.com/ibiscite/ibis/issues/2554) [#2553](https://github.com/ibiscite/ibis/issues/2553) [#2409](https://github.com/ibiscite/ibis/issues/2409) [#2348](https://github.com/ibiscite/ibis/issues/2348) [#2197](https://github.com/ibiscite/ibis/issues/2197) [#2417](https://github.com/ibiscite/ibis/issues/2417)
- [ ] Use native Settings rows and library navigation. Explain unreadable or replaced libraries and make shortcuts discoverable. [#2552](https://github.com/ibiscite/ibis/issues/2552) [#2551](https://github.com/ibiscite/ibis/issues/2551) [#2535](https://github.com/ibiscite/ibis/issues/2535) [#2531](https://github.com/ibiscite/ibis/issues/2531) [#2536](https://github.com/ibiscite/ibis/issues/2536) [#2320](https://github.com/ibiscite/ibis/issues/2320) [#2365](https://github.com/ibiscite/ibis/issues/2365) [#2099](https://github.com/ibiscite/ibis/issues/2099) [#2363](https://github.com/ibiscite/ibis/issues/2363)
- [ ] Verify editable Word citations, notes, refusal recovery and Zotero round trips. Finish the document-in-front and caret editing flows. [#2213](https://github.com/ibiscite/ibis/issues/2213) [#2115](https://github.com/ibiscite/ibis/issues/2115) [#2105](https://github.com/ibiscite/ibis/issues/2105)
- [ ] Finish source and document memory, glanceable references, shared menus and Mac shortcuts. Consider Keep Open, drag and drop, quotation cards and quiet polish after reliability. [#2101](https://github.com/ibiscite/ibis/issues/2101) [#2102](https://github.com/ibiscite/ibis/issues/2102) [#2118](https://github.com/ibiscite/ibis/issues/2118) [#2116](https://github.com/ibiscite/ibis/issues/2116) [#2119](https://github.com/ibiscite/ibis/issues/2119) [#2111](https://github.com/ibiscite/ibis/issues/2111) [#2103](https://github.com/ibiscite/ibis/issues/2103) [#2106](https://github.com/ibiscite/ibis/issues/2106) [#2123](https://github.com/ibiscite/ibis/issues/2123) [#2122](https://github.com/ibiscite/ibis/issues/2122) [#2121](https://github.com/ibiscite/ibis/issues/2121)

## Windows

Start at [docs/windows.md](docs/windows.md). The [parity ledger](docs/native-parity.md) lists every open outcome.

- [ ] A screenshot command with the Mac's review state codes, so each PR shows Mac and Windows side by side.
- [ ] The Ibis window (Check Library, Tidy File, share packs) and the Word pane's preferences, matching the Mac.
- [ ] Test the current runtime on Windows 10 22H2 build 19045, compare release budgets on Predator and keep the direct installer if the installed journey passes. [#1677](https://github.com/ibiscite/ibis/issues/1677) [#2573](https://github.com/ibiscite/ibis/issues/2573)
- [ ] Finish native search, settings cards, one notice at a time, shared action keys and shortcut conflicts. [#2544](https://github.com/ibiscite/ibis/issues/2544) [#2543](https://github.com/ibiscite/ibis/issues/2543) [#2542](https://github.com/ibiscite/ibis/issues/2542) [#2541](https://github.com/ibiscite/ibis/issues/2541) [#2540](https://github.com/ibiscite/ibis/issues/2540)
- [ ] Handle missing libraries and literal paths and keep tray status current. Qualify Narrator, Japanese IME and the clipboard fallback. [#2549](https://github.com/ibiscite/ibis/issues/2549) [#2530](https://github.com/ibiscite/ibis/issues/2530) [#2526](https://github.com/ibiscite/ibis/issues/2526) [#2560](https://github.com/ibiscite/ibis/issues/2560) [#2232](https://github.com/ibiscite/ibis/issues/2232) [#2280](https://github.com/ibiscite/ibis/issues/2280)
- [ ] Qualify per-user installation and updates. Configure and validate the MSIX Store identity. [#2508](https://github.com/ibiscite/ibis/issues/2508) [#2260](https://github.com/ibiscite/ibis/issues/2260)

## Linux

- [ ] Qualify the GTK package, desktop launch, citation, update and version ordering. Label the software-center edition clearly. [#2514](https://github.com/ibiscite/ibis/issues/2514) [#2266](https://github.com/ibiscite/ibis/issues/2266) [#47](https://github.com/ibiscite/ibis/issues/47)
- [ ] Finish native settings, tray/background behavior and recovery after an engine restart. [#2220](https://github.com/ibiscite/ibis/issues/2220) [#2279](https://github.com/ibiscite/ibis/issues/2279) [#2368](https://github.com/ibiscite/ibis/issues/2368)
- [ ] Verify supported paste paths, desktop permission prompts and explicit copy fallback on Wayland and X11. [#2284](https://github.com/ibiscite/ibis/issues/2284) [#2247](https://github.com/ibiscite/ibis/issues/2247)
- [ ] One command for the cloud Linux check: build, `check-picker.py` and `shots.py` on the Ubuntu 24.04 host and in an `ubuntu:26.04` container (`--init`, apt over the session proxy with the host CA). Consider baking the container into the cloud environment's setup.

## Engine

- [ ] Finish one generated picker protocol and shared settings, language, diagnostics and profile ownership. Replay delivery, undo, error and reconnect behavior through each real decoder. [#2427](https://github.com/ibiscite/ibis/issues/2427) [#2504](https://github.com/ibiscite/ibis/issues/2504) [#2505](https://github.com/ibiscite/ibis/issues/2505) [#2374](https://github.com/ibiscite/ibis/issues/2374) [#2303](https://github.com/ibiscite/ibis/issues/2303) [#2364](https://github.com/ibiscite/ibis/issues/2364) [#2378](https://github.com/ibiscite/ibis/issues/2378) [#2509](https://github.com/ibiscite/ibis/issues/2509) [#2424](https://github.com/ibiscite/ibis/issues/2424) [#1540](https://github.com/ibiscite/ibis/issues/1540) [#1368](https://github.com/ibiscite/ibis/issues/1368)
- [ ] Unify local and Zotero file access, including linked attachment base directories, physical page anchors, annotations and a read-only reader. Check slow saves and stale library recovery. [#2376](https://github.com/ibiscite/ibis/issues/2376) [#2422](https://github.com/ibiscite/ibis/issues/2422) [#359](https://github.com/ibiscite/ibis/issues/359) [#1208](https://github.com/ibiscite/ibis/issues/1208) [#1252](https://github.com/ibiscite/ibis/issues/1252) [#2568](https://github.com/ibiscite/ibis/issues/2568) [#2104](https://github.com/ibiscite/ibis/issues/2104) [#2396](https://github.com/ibiscite/ibis/issues/2396) [#54](https://github.com/ibiscite/ibis/issues/54)
- [ ] Improve library discovery, deduplication and browsing. Explain warnings, missing identifiers and changed citation keys, and improve CJK search. [#2366](https://github.com/ibiscite/ibis/issues/2366) [#2423](https://github.com/ibiscite/ibis/issues/2423) [#1313](https://github.com/ibiscite/ibis/issues/1313) [#2534](https://github.com/ibiscite/ibis/issues/2534) [#2545](https://github.com/ibiscite/ibis/issues/2545) [#701](https://github.com/ibiscite/ibis/issues/701) [#1092](https://github.com/ibiscite/ibis/issues/1092) [#1204](https://github.com/ibiscite/ibis/issues/1204) [#1853](https://github.com/ibiscite/ibis/issues/1853)
- [ ] Complete shared document sessions and editor invocation, manuscript validation, citation forms and CSL capabilities. Qualify LibreOffice and scannable editor placeholders. [#2375](https://github.com/ibiscite/ibis/issues/2375) [#1386](https://github.com/ibiscite/ibis/issues/1386) [#1315](https://github.com/ibiscite/ibis/issues/1315) [#2381](https://github.com/ibiscite/ibis/issues/2381) [#2114](https://github.com/ibiscite/ibis/issues/2114) [#2175](https://github.com/ibiscite/ibis/issues/2175) [#2107](https://github.com/ibiscite/ibis/issues/2107)
- [ ] Check editor and Obsidian insertion on Windows and Linux, and RStudio, as on macOS ([0079](docs/decisions/0079-established-tools.md)).
- [ ] Verify MCP setup in real clients. Finish agent review and CLI follow-ups, optional DOI lookup and Google Docs after its sign-in and network decision. [#2117](https://github.com/ibiscite/ibis/issues/2117) [#1660](https://github.com/ibiscite/ibis/issues/1660) [#2109](https://github.com/ibiscite/ibis/issues/2109) [#2196](https://github.com/ibiscite/ibis/issues/2196)
- [ ] Grow `verify`: US case citations through CourtListener (token in Settings), one budget per service shared across calls, report reference lines it can't read, match journal and coauthors, and show it in the Mac app and Word pane.
- [ ] Complete reference exports, evidence briefs, quotations and portable packs. Reassess the remote library workflow separately from development. [#667](https://github.com/ibiscite/ibis/issues/667) [#1517](https://github.com/ibiscite/ibis/issues/1517) [#1385](https://github.com/ibiscite/ibis/issues/1385) [#1953](https://github.com/ibiscite/ibis/issues/1953) [#1542](https://github.com/ibiscite/ibis/issues/1542)
- [ ] Qualify VoiceOver, NVDA, Orca and text input across all lanes. Consolidate design tokens, review fixtures and generated branding. [#49](https://github.com/ibiscite/ibis/issues/49) [#1367](https://github.com/ibiscite/ibis/issues/1367) [#1593](https://github.com/ibiscite/ibis/issues/1593) [#2359](https://github.com/ibiscite/ibis/issues/2359) [#2399](https://github.com/ibiscite/ibis/issues/2399) [#2395](https://github.com/ibiscite/ibis/issues/2395)
- [ ] Keep the setup and troubleshooting site current and update official CSL styles and locales by hand. [#51](https://github.com/ibiscite/ibis/issues/51) [#19](https://github.com/ibiscite/ibis/issues/19)

## Pending

Paused work, grouped by where it lands. Windows and Linux parity comes first; pick these up when a lane needs them.

### Mac

- [ ] Shortcuts: on ad-hoc builds only Open Ibis Picker runs, because it lives in the picker extension; the actions hosted in the app and their lists come back once builds are Developer ID signed. Moving them into the extension is the other route.
- [ ] Word parity, remaining: caret editing in the picker path, bibliography editor, delayed updates, a Keep or Restore decision for manual edits, refresh against current libraries, note insertion and LibreOffice round trips. Check each in real Word after `ibis word setup`.
- [ ] Hands-on: Check Library Apply and Undo, Share as Link, Zenodo draft, picker row sharing, attachments outside library folders, the Stable/Nightly switch, Obsidian 0.3.17 in real Obsidian, sleep and wake, and the permission window closing on its own.
- [ ] A repeatable Mac hands-on suite that runs these checks against the test Zotero profile.
- [ ] Offer Secret Gist beside Upload to Zenodo, with its token (scope `gist`) in the Keychain and a note that anyone with the link can read it. [#1953](https://github.com/ibiscite/ibis/issues/1953)
- [ ] A Highlights list in each reference's menu in the picker, using the engine's `highlights` method.

### Engine and command line

- [ ] Open any identifier (`ibis open`: free copy, library, its page, libraries nearby) with a library link that is guessed from Zotero or a university email and confirmed once, plus its Settings row. An engine draft exists and is not merged.
- [ ] Web citing with an archive snapshot and proof link; law and medicine sources (new services need Settings switches).
- [ ] Give pack uploads (Zenodo, Gist) an engine method so the CLI and JSON-RPC can send them. Read text from EPUB, HTML and plain-text attachments in `.bib` and folder libraries, and explain cloud-only attachment files.

### Zotero

- [ ] Cite what is selected in Zotero's window, through Better BibTeX's `item.citationkey("selected")`, as an engine method, CLI command and AI-app tool.
- [ ] Make a Zotero collection from a manuscript's citations with Zotero 10's write API, additive only, with a before and after diff and Undo.
- [ ] A Wikipedia `{{cite Q}}` citation from a Wikidata QID in a reference's Extra field.
- [ ] Check on a real Zotero 10 library: closed reads with the separate full-text database, the PDF chosen when an item has several, EPUB and snapshot open links, base-folder links while Zotero is closed, and recently read ranking after opening a PDF.

### Architecture

Moves from the December 2026 audit, not started.

- [ ] Push picker changes to shells instead of polling: the Zotero highlight is polled every 100 ms on Mac and Windows.
- [ ] One write result for project and Zotero writes, like the picker's delivery receipt. Word's part goes with the Word work.
- [ ] One page anchor type for the two page vocabularies (`page_label`/`page_index` in annotations, `pdf_page`/`cite_page` in reading), an Obsidian source adapter and a whole-library read ([0056](docs/decisions/0056-open-layer-for-research-material.md)).
- [ ] Strip symbols from release binaries (`strip = "symbols"` in both workspaces): the Linux command-line program drops from 63 to 51 MB at no build cost.
