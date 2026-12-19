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
| Mac app | 90% | Login switch and Obsidian Welcome rechecked; Swift tests run on the Mac |
| Windows app | 66% | Settings and the Ibis window match the Mac; Tidy and Check Library tried on a device; updates |
| Linux app (GNOME) | 72% | Settings and Ibis window match the Mac; paste on Wayland checked; package on 24.04 and 26.04; updates |
| Word add-in | 75% | Mac: the Ibis buttons gone on a fresh Word start (see Pending); Windows passes in real Word |
| Collaboration (missing citation, pasted refs, shared .bib, Word handoff) | 75% | Missing citation with fix buttons (#2924, #2951); a pasted reference becomes its one work; Word handoff Keep/Restore and foreign-field flag (#2940); shared .bib cleanup is `bib check`/`fix`. Device checks left |
| Settings | 96% | Mac and Windows look checks of the new choices; Repair and Remove Ibis checked on each device |
| [Interface languages](docs/later.md#1-languages) | 4/4 catalogues | Machine-translated previews in Simplified Chinese, Arabic, Spanish and Japanese. Two independent model reviews per language and device layout checks remain. |
| Install, update, uninstall | 72% | Windows and Linux updates tried on a device after the first Nightly that publishes their feeds (Windows updates in place since #2950); Remove Ibis tried on each device |
| End-to-end user test | 20% | Mac sections 1 to 3 passed; Windows and Ubuntu from scratch; Remove Ibis at the end with the maintainer |
| **Overall** | **76%** | |

_Updated 2026-12-12, 01:15 UTC._

## Finish list: what blocks the Nightly on all three systems

The maintainer's direction (2026-12-12): converge and finish what exists, no
new scope. Work top down; device lanes test one Nightly, not main.

1. [ ] Main green: core hardening PR #2964 (Recommended settings, Open at Page, one Word Undo, offline test engines) and the Linux check fix #2982.
2. [ ] Ship a Nightly on Mac, Windows and Linux from that main (by hand, `release.yml`); the Windows package check no longer calls the deleted probe.
3. [ ] Device pass on the Nightly, release test sections 1 to 3 ([docs/release-test.md](docs/release-test.md)):
   - Mac: Word pane bibliography takes 2 Undos and keeps its hanging indent; Open at Page shows the cited page in Ibis's reader; Welcome's last page fits; Update Citations, Insert Bibliography and Restyle from the picker.
   - Windows: one Undo per citation and per bibliography in real Word; Welcome's Open at Login switch and page dots; Open at Page in Edge, Acrobat or SumatraPDF; the five tests failing on the Predator (below).
   - Ubuntu: sections 1 to 3 from scratch on GNOME 50; Open at Page in Papers.
4. [ ] Fix what the pass finds (device-lane bugs go to Sol on that machine), then update this scoreboard and the per-system table.

After the Nightly, the rest of the layers plan, each a small PR on all three systems. Done in #2993: one test-profile switch (`IBIS_TEST_PROFILE`), one effect type for row menus and the palette, Tab-to-add decided in the core. Left: Welcome as declared pages (with the design thread), the Word placement decision in the core, library opening that never blocks (revision-tagged).

The maintainer has brought forward the headless PDF preview engine. The reader UI still waits for the Nightly finish list.

Deferred work (signing, website, Linux desktop search, change stream instead of polls, publishing extras) waits in [docs/later.md](docs/later.md), one self-contained brief each. Not before the finish list is done.

## Pending at the wrap-up (2026-12-11)

Unfinished or unchecked when work stopped. First things first.

- [ ] **Word for Mac loses the Ibis buttons (the maintainer's real Word).** Two causes. (1) macOS App Data protection silently refuses Ibis (CLI and ad-hoc signed app) writing Word's `wef/ibis-word.xml`; App Management does not help, only Full Disk Access or Finder does. Settings > Word now says "Word needs the add-in refreshed", and Show Files reveals a ready-named `ibis-word.xml` and the old copy to drag over; Repair fails with the same Finder step. Developer ID signing (maintainer) may change this. (2) Word keeps a sideloaded add-in for one session only (office-js #6973): after a restart, open Ibis once from Add-ins > Developer Add-ins (Settings > Word and docs/compatibility.md say so). Lasting fix: Office Store or centralized deployment, after 1.0. Check: the Finder drag brings the buttons back.
- [ ] Recheck on the Mac after #2938: Tab adds and clears the search; Escape clears the search, then the basket, then hides; the pane's "try that again" after Ibis restarts; Repair (Remove last, with the maintainer, then Set Up in Settings > Word to trust the certificate again).
- [ ] Recheck on the Mac: Repair said done (exit 0) while Word stayed broken, because macOS let the CLI see Word's copy but not read it. An unreadable copy now counts as needing repair, so Repair sets up again and either replaces it or fails (exit 1) with the Finder step.
- [ ] The login notice: one Return in 13 missed while "Open Ibis at login?" showed. #2946 shows offers only before typing; recheck that the miss is gone.
- [ ] Bibliography heading from the picker and `ibis word bibliography` (COM on Windows, AppleScript on Mac), as the pane does since #2944: written on the branch after #2938 as a draft PR; needs real Word on both before it merges.
- [ ] Word pane in real Word after #2938: the first click after typing in the document, and "Loading." after Insert Bibliography.
- [ ] Windows: "Open Ibis" shortcut button shows disabled (`openingPending` against `canEdit` in SettingsRows.cs); Mica through the title bar with the WinUI TitleBar control (Settings, Welcome, Ibis window); text left selected when typing straight after the picker opens; the Ibis window shows the missing-references additions.
- [ ] Windows checks not run: Japanese IME in the picker (Up, Down, Return, Escape stay with the input method); table of authorities in real Word; Cite Selection without Better BibTeX; the maintainer's LibreOffice plugin in Writer; latency of picker open, search and paste; fix the foreground check in `native/windows/qualification/shots.py`.
- [ ] Recheck on the real Ubuntu: the row menu (Menu key, Shift+F10, right-click) takes the keyboard and shows shortcut hints (the results subtree never takes focus, so the menu now hangs off Search). Its items are unnamed in AT-SPI (GTK model menus); check Orca reads them.
- [ ] Five tests fail on main on the Predator (Windows): 2 Obsidian plugin, 1 PDF page image, 2 closed-Zotero annotation.
- [ ] Settings: hands-on check on Mac and Windows of the side-by-side choices, visual pickers and indented dependent rows (#2960).
- [ ] Files: real-machine checks of Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs; file-action rules in docs/patterns.md.
- [ ] Welcome (five pages): real Mac and Windows captures.
- [ ] Qualify Plasma 6 and Hyprland on real Wayland sessions and run the NixOS GNOME, Plasma and Hyprland checks on KVM. Follow [Linux desktops](docs/linux-desktops.md). On Omarchy also try `makepkg -si` from `native/linux/arch`. Publishing `ibis-git` to the AUR needs the maintainer's AUR account.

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
  - [x] Moved the fingerprint and replaced-PDF checks to the engine and removed the unused Mac passage reader and its catalogue words. Peek still quotes selections.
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
- [ ] Google Docs [sidebar](plugins/google-docs/README.md) on Mac, Windows and Ubuntu. Run the Chrome connectivity spike with an invented document and a throwaway account. Check the Settings link, pairing, page edits, bibliography, refresh, restyle, Undo, reload and copying between documents. Note styles need Advanced Docs footnotes.
- [ ] Word parity, remaining: caret editing, bibliography editor, delayed updates, Keep or Restore for manual edits, refresh against current libraries, notes, LibreOffice round trips.
- [ ] Obsidian, editors and RStudio insertion on Windows and Linux as on macOS.
- [ ] LibreOffice add-on in real Writer on Mac and Windows: Add to LibreOffice in Settings, the picker inserting at the cursor, the Ibis menu, Undo. Cloud-tested on Linux only (`plugins/libreoffice/addon.test.mjs`). Flatpak and Snap LibreOffice are not covered.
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
- Files, left from the files work: device checks of Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs on each OS (Mac drag-out must hand over a copy); on real machines, Open at Page landing on the printed page, a cloud-only iCloud or OneDrive file named as such, and scanned-PDF reading on Ubuntu with Tesseract installed.
- Grow `verify`: US case citations through CourtListener, shared service budgets, journal and coauthor matching.
- More suggestion-row kinds: an identifier on the clipboard, the page of the PDF in front, the paper open in the browser.
- System search everywhere: per-result icons in GNOME, macOS Spotlight actions and App Intents, a Windows Command Palette extension, KRunner on Plasma and Walker on Hyprland.
- A browse view inspired by Zotero 8's library list, only if it stays smaller than opening Zotero.
- Writing apps: check the editor recipes in docs/compatibility.md and LyX's server pipe by hand (Mac, Windows named pipe, Flathub LyX); Linux app IDs are from Flathub and common packages, unchecked on a real desktop.
- Online trial-ID lookup (ClinicalTrials.gov), Wikipedia `archive-url` and `access-date`.
- GTK 4.16 and later read CSS variables, so the scaled CSS in `native/linux/src/icons.rs` can shrink.
