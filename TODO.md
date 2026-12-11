# To do

One living list, worked layer by layer from the base up. Tick items as they
land; add new ones to the layer they belong to. Ideas wait at the bottom.

## Scoreboard

Rough progress toward "every existing feature works on all three systems",
updated when a milestone lands. A Nightly ships everywhere once each row
reaches about 90%.

| Area | Done | Next milestone |
| --- | --- | --- |
| Engine (shared core) | 88% | Push picker changes instead of polling; relay hardening |
| CLI and MCP | 80% | MCP setup checked in real AI apps |
| Zotero and Better BibTeX | 75% | Edge cases on a real-shaped test profile |
| Mac app | 85% | Hands-on check beside an older engine; trim leftovers |
| Windows app | 55% | Settings match the Mac; Ibis window complete |
| Linux app (GNOME) | 62% | Wayland only; Settings and Ibis window match the Mac |
| Word add-in | 58% | The pane shows the picker session (server side done) |
| **Overall** | **69%** | |

_Updated 2026-12-11._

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
  - First slice: Return in one turn. Today each app runs Enter, reads `deliver`, then sends `picker/deliver` (GTK `next()` Submit branch, Mac PickerStore, WinUI). Let `picker/act` Enter carry the delivery id and intent and answer with the grant when it delivers, as a held turn, so the two-step dance and its retries leave every app.
  - Then: inputs the app queues (search, move, highlight) coalesce in the engine session, not in three app queues.
- [ ] Push picker changes to apps instead of polling (the Zotero highlight is polled every 100 ms on Mac and Windows, and only while a suggestion read is pending, at most 3 s). A blocking wait call would hold the single-turn queue and delay typing, so this waits for unsolicited frames in the state machine above.
- [ ] One relay process per app instead of one per connection (the Mac runs five; each idle relay costs about 3 MB private memory).
- [ ] Relay hardening (review of the one-way-in change): its own timeout for forward, grant and acknowledgement; the app doing the native write holds the delivery fence through its last effect (a held Word insert today ends after it); an editor request stays on the daemon that issued its id when the picker runs on a private engine.
- [ ] One write result for project and Zotero writes, like the picker's delivery receipt.
- [ ] Simplify the concepts behind MCP, the CLI, AI agents, PDF preview and file access, so each is one small layer over the same engine methods.

## 3. Integrations (most important)

- [ ] Zotero and Better BibTeX: test with real-shaped libraries (a test profile, never the maintainer's own data) and edge cases: Zotero closed, BBT missing, group libraries, large libraries, changed keys.
- [ ] Word add-in: make it behave like the picker (same search, rows, formats and keys). Test on Windows and Mac and note where they differ.
  - Plan: the pane becomes a fourth picker shell. `ibis word serve` relays `POST /picker` frames to an `ibis __picker_daemon` child per pane, so the engine's picker session (rows, preview, keys, actions, locators) drives the Cite tab. A grant's `word` citation goes into the document through `client.mjs` fields. Then the pane's own search code goes.
- [ ] Word parity, remaining: caret editing, bibliography editor, delayed updates, Keep or Restore for manual edits, refresh against current libraries, notes, LibreOffice round trips.
- [ ] Obsidian, editors and RStudio insertion on Windows and Linux as on macOS.
- [ ] MCP setup in real AI clients.

## 4. Apps

The Mac app is the general reference, not the final word. Windows and Linux are early and may be rebuilt. Each app follows its own platform's current guidelines (macOS HIG, Windows 11 Fluent, GNOME HIG and libadwaita) with one shared Ibis identity. Form follows function.

- [ ] Windows: picker, Settings and the Ibis window (Tidy File and Check Library's Review Changes, Apply and Undo are new and untried on a device) matching the Mac; Word pane preferences; tray status; per-user install and updates.
- [ ] Linux: picker, Settings and the Ibis window matching the Mac; tray and background behaviour; paste on Wayland and X11; package and desktop launch on Ubuntu 24.04 and 26.04.
- [ ] Mac: picker empty states, citation details, native Settings rows and library navigation; Developer ID signing before 1.0.
- [ ] Screenshots of the same states on all three systems, side by side, reviewed by a second model before design changes land.

## 5. Experience

- [ ] Onboarding, settings and OS permissions: fast and obvious for keyboard and pointer users alike, on every system.
- [ ] Accessibility: VoiceOver, Narrator/NVDA and Orca; text input including Japanese IME.

## Ideas

- Small controls such as image OCR inside the search bar, possibly shown only when useful.
- Open any identifier (`ibis open`); web citing with an archive snapshot; law and medicine sources.
- Cite what is selected in Zotero (BBT `item.citationkey("selected")`); a Zotero collection from a manuscript's citations; Wikipedia `{{cite Q}}` from a Wikidata QID.
- Secret Gist beside Upload to Zenodo; a Highlights list in each reference's menu.
- Grow `verify`: US case citations through CourtListener, shared service budgets, journal and coauthor matching.
