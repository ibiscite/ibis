# To do

One living list, worked layer by layer from the base up. Tick items as they
land; add new ones to the layer they belong to. Ideas wait at the bottom.

## Scoreboard

Rough progress toward "every existing feature works on all three systems",
updated when a milestone lands. A Nightly ships everywhere once each row
reaches about 90% and the [release test](docs/release-test.md) passes its
first three sections on every system. Build new parts the
[standard way](docs/patterns.md) for each system.

| Area | Done | Left before a release |
| --- | --- | --- |
| Engine (shared core) | 91% | Relay hardening; one write result for every destination |
| CLI and MCP | 80% | MCP setup checked in real AI apps |
| Zotero and Better BibTeX | 78% | Edge cases on a real-shaped test profile (closed, no BBT, groups, large, changed keys) |
| Mac app | 88% | Login switch and Obsidian Welcome rechecked; Swift tests run on the Mac |
| Windows app | 63% | Settings and the Ibis window match the Mac; Tidy and Check Library tried on a device; updates |
| Linux app (GNOME) | 70% | Settings and Ibis window match the Mac; paste on Wayland checked; package on 24.04 and 26.04; updates |
| Word add-in | 70% | Mac: the Ibis buttons gone on a fresh Word start (see Pending); Windows passes in real Word |
| Collaboration (missing citation, pasted refs, shared .bib, Word handoff) | 40% | Missing citation lands (#2924); the other three not started |
| Settings | 84% | Windows and Linux rows match the Mac; one control style per card and visual pickers; Repair and Remove Ibis checked on each device |
| Install, update, uninstall | 72% | Windows and Linux updates tried on a device after the first Nightly that publishes their feeds (Windows updates in place since #2950); Remove Ibis tried on each device |
| End-to-end user test | 20% | Mac sections 1 to 3 passed; Windows and Ubuntu from scratch; Remove Ibis at the end with the maintainer |
| **Overall** | **74%** | |

_Updated 2026-12-11, 21:30 UTC, at the wrap-up._

## Pending at the wrap-up (2026-12-11)

Unfinished or unchecked when work stopped. First things first.

- [ ] **Word for Mac loses the Ibis buttons (urgent, the maintainer's real Word).** Word keeps add-in commands by id and version, so a changed manifest under 0.4.2.0 lost the Home button and the References tab. Since #2938 the version's last part follows the content, `word status --json` lists every place Word, PowerPoint and Excel keep a copy, and the app replaces an older or unreadable copy itself, logging each step (`log show --predicate 'subsystem == "org.ibiscite.ibis" AND category == "word"'`). On the maintainer's Mac, macOS App Data protection silently refuses the write for both the CLI and the ad-hoc signed app (no prompt), so Settings > Word says "Word needs the add-in refreshed" with Show Files. Two fixes: allow Ibis under System Settings > Privacy & Security > App Management, or copy the new manifest over each `wef/ibis-word.xml` by hand; then restart Word. Developer ID signing (maintainer) may change this. Check: the Settings > Word message shows, either fix brings back both buttons without Developer Add-ins; else read the log.
- [ ] Recheck on the Mac after #2938: Tab adds and clears the search; Escape clears the search, then the basket, then hides; the pane's "try that again" after Ibis restarts; Repair (Remove last, with the maintainer, then Set Up in Settings > Word to trust the certificate again).
- [ ] Recheck on the Mac: Repair said done (exit 0) while Word stayed broken, because macOS let the CLI see Word's copy but not read it. Since #2938 an unreadable copy counts as needing repair, so Repair sets up again and either replaces it or fails (exit 1) naming App Management and the copy by hand.
- [ ] The login notice: one Return in 13 missed while "Open Ibis at login?" showed. #2946 shows offers only before typing; recheck that the miss is gone.
- [ ] Bibliography heading from the picker and `ibis word bibliography` (COM on Windows, AppleScript on Mac), as the pane does since #2944: written on the branch after #2938 as a draft PR; needs real Word on both before it merges.
- [ ] Word pane in real Word after #2938: the first click after typing in the document, and "Loading." after Insert Bibliography.
- [ ] Windows: "Open Ibis" shortcut button shows disabled (`openingPending` against `canEdit` in SettingsRows.cs); Mica through the title bar with the WinUI TitleBar control (Settings, Welcome, Ibis window); text left selected when typing straight after the picker opens; the Ibis window shows the missing-references additions; after a row-menu action the next summon keeps the old query unselected, so typing appends to it.
- [ ] Windows checks not run: Japanese IME in the picker (Up, Down, Return, Escape stay with the input method); table of authorities in real Word; Cite Selection without Better BibTeX; the maintainer's LibreOffice plugin in Writer; latency of picker open, search and paste; fix the foreground check in `native/windows/qualification/shots.py`.
- [ ] GNOME: the row menu has no keyboard focus and no shortcut hints.
- [ ] Five tests fail on main on the Predator (Windows): 2 Obsidian plugin, 1 PDF page image, 2 closed-Zotero annotation.
- [ ] Settings: one control style per card, visual pickers, grouped switches; hands-on check on Mac and Windows.
- [ ] Files: real-machine checks of Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs; file-action rules in docs/patterns.md.
- [ ] Welcome (five pages): real Mac and Windows captures.
- [ ] Tooling from the Sol review: CI builds all three apps when `ibis-core` contracts change (GNOME imports them directly); the Mac `ContractFixtureTests` method list is written by hand, so a new shell method fails there late: generate it.

## 0. Tooling (make every change faster and safer)

Rethink order, each a small PR; delete what nothing uses as each lands.

- [x] `scripts/dev.sh verify`: the checks that cover the diff, plus the device checks still owed. GUIDE has the feature recipe.
- [x] Uninstall and repair: `ibis uninstall`/`ibis repair` and one engine method, `system/maintenance` (plan, then apply that plan by its fingerprint). Settings > Advanced > Troubleshooting has Repair Ibis and Remove Ibis on all three systems; the engine writes the dialog's words.
- [ ] Word setup and the Obsidian plugin follow the same shape: the Mac Word and Obsidian panes and the Windows Word pane call engine methods instead of running the CLI and reading its JSON by hand.
- [x] Every app handles each generated case without a catch-all (settings actions, picker commands), so a new case fails to build until all three handle it. Windows turns CS8509 into an error.
- [ ] Picker commands with no runner yet, now named in code. Windows (`CanRun`): RespondToNotice, QuickLookPdf, RowMenu, Library, ShareReferences, VerifyCitations, OpenReference, OpenAtPage, RevealInZotero, KeyboardHelp, LargerPicker, ReferenceList, AllowPaste, AllowFileAccess, CitationDetails, AddReference, CitedSinceOpening, ResetPosition. GNOME (`run_command`, some run earlier by the palette): QuickLookPdf, Library, VerifyCitations, OpenReference, OpenAtPage, RevealInZotero, KeyboardHelp, LargerPicker, ReferenceList, CitationDetails, AddReference, CitedSinceOpening, KeepOpen, ResetPosition, Word commands.
- [ ] CLI flags for plain methods come from the method rows; hand-written commands only where the terminal needs its own words. Each MCP tool names the row it calls.
- [ ] One `scripts/dev.sh` for every machine and task (build, run, shots, smoke, verify, check, package); fold `check.sh`, `native-macos.sh` entry points and one-off scripts into it or delete them.
- [ ] Release: one packaging script per system that CI and a local machine run the same way; the workflow only calls it. Still released by hand.

## 1. Base

- [x] One way for every app to reach the engine: every app starts `ibis __picker_daemon` / `__library_daemon`, which relay to the warm engine or fall back to a private one.
- [x] Delete the process layer: decision records, parity ledger, review-capture CI, Nix, fuzzing.
- [x] Cut test matrices and property tests; keep citation output, library reading and per-app end-to-end checks.
- [x] Delete engine code that only tests reached.
- [ ] Trim app leftovers: the Mac review-state harness, old experiments mixed with new code.
- [x] One dev command on every machine (`scripts/dev.sh build|run|shots`): build, start the app with an invented library, and capture the same named screens, so the three systems compare side by side.
- [ ] Each app builds from a clean checkout on its OS with one command, and runs one hands-on journey: open the picker, search, cite into a text editor and Word, open Settings.

## 2. Engine

- [ ] Move remaining app-side logic into the engine so every feature behaves the same on all three systems. Only OS-only features (Spotlight, Shortcuts) stay per app.
  - Return in one turn (parked): `picker/act` Enter would carry the delivery and answer with the grant as a held turn. It needs a two-shape reply on a held turn, so the relay and every app's delivery code change for about 30 lines saved per app; revisit with the inputs below.
  - Then: inputs the app queues (search, move, highlight) coalesce in the engine session, not in three app queues.
- [ ] Push picker changes to apps instead of polling (the suggestion row is polled every 100 ms on every system, only while a suggestion read is pending). A blocking wait call would hold the single-turn queue and delay typing, so this waits for unsolicited frames in the state machine above.
- [ ] One relay process per app instead of one per connection (the Mac runs five; each idle relay costs about 3 MB private memory).
- [ ] Relay hardening (review of the one-way-in change): its own timeout for forward, grant and acknowledgement; the app doing the native write holds the delivery fence through its last effect (a held Word insert today ends after it); an editor request stays on the daemon that issued its id when the picker runs on a private engine.
- [ ] One write result for project and Zotero writes, like the picker's delivery receipt.
- [ ] Simplify the concepts behind MCP, the CLI, AI agents, PDF preview and file access, so each is one small layer over the same engine methods.

## 3. Integrations (most important)

- [ ] Zotero and Better BibTeX: test with real-shaped libraries (a test profile, never the maintainer's own data) and edge cases: Zotero closed, BBT missing, group libraries, large libraries, changed keys.
- [x] Word add-in: the Cite tab and Swap are a picker shell. The engine's picker session draws the rows, preview, keys and locators; a grant's `word` citation goes into the document through `client.mjs` fields.
- [ ] Word add-in in real Word on Windows and Mac: note where they differ. Then the pane's remaining gaps: the row menu (copy, open PDF) and the pane's daemons sharing the desktop picker's draft file. The lookup review and notices landed in #2926. Real Word check also covers the Zotero highlight card (a passage highlighted in the last 10 minutes shows at the top of the pane).
- [ ] Word parity, remaining: caret editing, bibliography editor, delayed updates, Keep or Restore for manual edits, refresh against current libraries, notes, LibreOffice round trips.
- [ ] Obsidian, editors and RStudio insertion on Windows and Linux as on macOS.
- [ ] MCP setup in real AI clients.

## 4. Apps

The Mac app is the general reference, not the final word. Windows and Linux are early and may be rebuilt. Each app follows its own platform's current guidelines (macOS HIG, Windows 11 Fluent, GNOME HIG and libadwaita) with one shared Ibis identity. Form follows function.

- [ ] Windows: picker, Settings and the Ibis window (Tidy File and Check Library's Review Changes, Apply and Undo are new and untried on a device) matching the Mac; Word pane preferences; tray status; per-user install and updates.
- [ ] Linux: picker, Settings and the Ibis window matching the Mac; tray and background behaviour; paste on Wayland and X11; package and desktop launch on Ubuntu 24.04 and 26.04.
- [ ] Mac: picker empty states, citation details, native Settings rows and library navigation; Developer ID signing before 1.0.
- [ ] Install, update and remove on every system: updates on Windows and Linux (see [standard patterns](docs/patterns.md)), Remove and Repair Ibis in Settings and `ibis uninstall` are built; try them on each device.
- [ ] Screenshots of the same states on all three systems, side by side, reviewed by a second model before design changes land.

## 5. Experience

- [ ] Onboarding, settings and OS permissions: fast and obvious for keyboard and pointer users alike, on every system.
- [ ] Settings, one control style per card (the maintainer's design review): two or three choices side by side, more in a menu, actions as plain buttons, accent only on a page's main action. A tested start, with the engine rule, GNOME toggle groups and Windows `Segmented`, is in the project files at `settings/segmented-choices.patch`. Then visual pickers (accent swatches, Light/Dark/System thumbnails, density and text-size previews) and master switches with their dependent rows indented and dimmed while off. Post before and after shots on the design review.
- [ ] Settings: say on the picker or in a notice when newer settings wait in the backup folder, as the update notice does.
- [ ] Accessibility: VoiceOver, Narrator/NVDA and Orca; text input including Japanese IME.
- [ ] Ibis window, "fix on the finding" (chosen model): missing keys carry an Add fix on Mac and GNOME. Next: the same on Windows (its findings have no actions yet); inline before and after for one entry instead of the sheet; Review Changes sized to its content and kept for one batch per file; a Library start page when no document is open (source status, last check, recent documents, Tidy); a document report that jumps to each finding; tools reachable when detection finds nothing.
- [ ] Device checks: Keep a .bib of Your Libraries (Settings > Libraries > More options) and the finding's Add to refs.bib on each system; the table of authorities in real Word (TA fields, TOA at the `[table of authorities]` paragraph).
- [ ] Welcome's five pages captured on a real Mac, Windows and Ubuntu (built, GNOME checked in the container only).
- [ ] Ibis window visuals on all three: Library start page, document report, findings with their next action, Review Changes sized to its list.
- [ ] Windows Settings: the Open Ibis shortcut button renders disabled; title bar should carry Mica (WinUI TitleBar).
- [ ] A/B with real shots: empty picker recents with one quiet tip line; chosen count badge vs chips; result rows by item type; format chooser Use Once/Remember split; palette groups; missing library keeps searching others.
- [ ] GNOME: chosen band padding and chip size; palette band says "Select a reference first." twice.
- [ ] Mac: the first Return after an offer; the Word pane's "Invalid parameters" banner.

## Ideas

- Open any identifier (`ibis open`); web citing with an archive snapshot; law and medicine sources.
- A Zotero collection from a manuscript's citations; Wikipedia `{{cite Q}}` from a Wikidata QID.
- Secret Gist beside Upload to Zenodo; a Highlights list in each reference's menu.
- Files, left from the files work: device checks of Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs on each OS (Mac drag-out must hand over a copy); open a PDF at its printed page; say why a cloud-only file is missing; BibDesk `bdsk-file-N` and Mendeley `:Users/` paths; EPUB, HTML and DOCX text for `.bib` libraries; OCR on Linux.
- Grow `verify`: US case citations through CourtListener, shared service budgets, journal and coauthor matching.
- More suggestion-row kinds: an identifier on the clipboard, the page of the PDF in front, the paper open in the browser.
- System search everywhere: a D-Bus activation file so GNOME search works before Ibis starts, per-result icons; macOS Spotlight actions and App Intents; a Windows Command Palette extension; KRunner and Hyprland (Walker, layer-shell) once Linux grows past GNOME.
- A browse view inspired by Zotero 8's library list, only if it stays smaller than opening Zotero.
- Writing apps: a Cite as You Write guide for editors, LyX through its lyxpipe, front-app detection on Linux.
- Online trial-ID lookup (ClinicalTrials.gov), Wikipedia `archive-url` and `access-date`.
- GTK 4.16 and later read CSS variables, so the scaled CSS in `native/linux/src/icons.rs` can shrink.
