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
| Engine (shared core) | 90% | Relay hardening; one write result for every destination |
| CLI and MCP | 80% | MCP setup checked in real AI apps |
| Zotero and Better BibTeX | 78% | Edge cases on a real-shaped test profile (closed, no BBT, groups, large, changed keys) |
| Mac app | 87% | Login switch and Obsidian Welcome rechecked; Swift tests run on the Mac |
| Windows app | 58% | Settings and the Ibis window match the Mac; Tidy and Check Library tried on a device; updates |
| Linux app (GNOME) | 65% | Settings and Ibis window match the Mac; paste on Wayland checked; package on 24.04 and 26.04; updates |
| Word add-in | 72% | Document tab, highlight card and setup checked in real Word on Windows and Mac |
| Collaboration (missing citation, pasted refs, shared .bib, Word handoff) | 30% | Missing citation lands (#2924); the other three not started |
| Settings | 80% | Windows and Linux rows match the Mac; one control style per card and visual pickers; Remove, Reset and Repair in one place |
| Install, update, uninstall | 60% | Windows and Linux updates tried on a device after the first Nightly that publishes their feeds; `ibis uninstall` and Remove Ibis in Settings |
| End-to-end user test | 0% | [Release test](docs/release-test.md) run from scratch on all three systems |
| **Overall** | **70%** | |

_Updated 2026-12-11._

## 0. Tooling (make every change faster and safer)

Rethink order, each a small PR; delete what nothing uses as each lands.

- [x] `scripts/dev.sh verify`: the checks that cover the diff, plus the device checks still owed. GUIDE has the feature recipe.
- [ ] Integrations in the engine: Word setup, Obsidian plugin, AI app entries, uninstall and repair become engine methods with one plan, apply and receipt shape. The CLI, MCP and the three Settings windows call the same typed method instead of each app running the CLI and reading its JSON by hand. Settings gets Remove, Reset and Repair on top.
- [ ] Every app handles each generated case without a catch-all (settings actions, picker commands), so a new case fails to build until all three handle it.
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
- [ ] Install, update and remove on every system: updates on Windows and Linux (see [standard patterns](docs/patterns.md)), one Remove Ibis with Reset and Repair in Settings, and `ibis uninstall`; removing takes out what Ibis added to Word and Obsidian first.
- [ ] Screenshots of the same states on all three systems, side by side, reviewed by a second model before design changes land.

## 5. Experience

- [ ] Onboarding, settings and OS permissions: fast and obvious for keyboard and pointer users alike, on every system.
- [ ] Settings, one control style per card (the maintainer's design review): two or three choices side by side, more in a menu, actions as plain buttons, accent only on a page's main action. A tested start, with the engine rule, GNOME toggle groups and Windows `Segmented`, is in the project files at `settings/segmented-choices.patch`. Then visual pickers (accent swatches, Light/Dark/System thumbnails, density and text-size previews) and master switches with their dependent rows indented and dimmed while off. Post before and after shots on the design review.
- [ ] Settings: say on the picker or in a notice when newer settings wait in the backup folder, as the update notice does.
- [ ] Accessibility: VoiceOver, Narrator/NVDA and Orca; text input including Japanese IME.
- [ ] Ibis window, "fix on the finding" (chosen model): missing keys carry an Add fix on Mac and GNOME. Next: the same on Windows (its findings have no actions yet); inline before and after for one entry instead of the sheet; Review Changes sized to its content and kept for one batch per file; a Library start page when no document is open (source status, last check, recent documents, Tidy); a document report that jumps to each finding; tools reachable when detection finds nothing.
- [ ] Device checks: Keep a .bib of Your Libraries (Settings > Libraries > More options) and the finding's Add to refs.bib on each system; the table of authorities in real Word (TA fields, TOA at the `[table of authorities]` paragraph).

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
