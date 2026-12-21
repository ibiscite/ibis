# To do

One living list, worked from the base up. Delete items as they land; ideas and
deferred work wait in [docs/later.md](docs/later.md).

## Scoreboard

A Nightly ships everywhere once each row reaches about 90% and the
[release test](docs/release-test.md) passes sections 1 to 3 on every system.

| Area | Done | Left before a release |
| --- | --- | --- |
| Engine (shared core) | 91% | Relay hardening; one write result for every destination |
| CLI and MCP | 80% | MCP setup checked in real AI apps |
| Zotero and Better BibTeX | 78% | Real-shaped test profile: closed, no BBT, groups, large, changed keys |
| Mac app | 90% | Login switch and Obsidian Welcome rechecked; Swift tests run on the Mac |
| Windows app | 66% | Settings and Ibis window match the Mac; Tidy and Check Library on a device; updates |
| Linux app (GNOME) | 72% | Settings and Ibis window match the Mac; Wayland paste; package on 24.04 and 26.04; updates |
| Word add-in | 75% | Mac add-in survives a Word restart; Windows passes in real Word |
| Collaboration | 75% | Pasted reference becomes one work; device checks |
| Settings | 96% | Mac and Windows look checks; Repair and Remove Ibis on each device |
| Install, update, uninstall | 72% | Windows and Linux updates after their first Nightly feed; Remove Ibis on each device |
| End-to-end user test | 20% | Mac sections 1 to 3 passed; Windows and Ubuntu from scratch |
| **Overall** | **76%** | _Updated 2026-12-12._ |

## Finish list

1. [ ] Ship a Nightly on Mac, Windows and Linux from main (by hand, `release.yml`).
2. [ ] Device pass on that Nightly, release test sections 1 to 3. Mac: Word pane bibliography (2 Undos, hanging indent), Open at Page in Ibis's reader, Welcome's last page, Update Citations, Insert Bibliography and Restyle from the picker. Windows: one Undo per citation and bibliography in real Word, Welcome's login switch and dots, Open at Page in Edge, Acrobat or SumatraPDF. Ubuntu: from scratch on GNOME 50, Open at Page in Papers.
3. [ ] Fix what the pass finds, then update the scoreboard.
4. [ ] Layers plan, left: Welcome as declared pages, the Word placement decision in the core, library opening that never blocks.

## Device checks owed

- [ ] Word for Mac loses the Ibis buttons: App Data protection blocks writing `wef/ibis-word.xml` (Finder drag or Full Disk Access fixes it), and Word drops a sideloaded add-in after a restart (office-js #6973). Check the Finder drag; Repair now fails with that step instead of saying done.
- [ ] Mac: Tab and Escape in the picker after #2938; the pane's "try that again" after a restart; the login notice no longer eats a Return (#2946); the first Return after an offer; the pane's "Invalid parameters" banner.
- [ ] Real Word on Mac and Windows: the bibliography heading (#2944) from the picker and `ibis word bibliography`; the first click after typing; "Loading." after Insert Bibliography; the Zotero highlight card; table of authorities.
- [ ] Windows: the Open Ibis shortcut button shows disabled (`SettingsRows.cs`); Mica through the title bar; text left selected when typing as the picker opens; Japanese IME; Cite Selection without BBT; LibreOffice in Writer; picker latency; the foreground check in `native/windows/qualification/shots.py`; five tests failing on the Predator (2 Obsidian, 1 PDF page image, 2 closed-Zotero annotation).
- [ ] Ubuntu: the row menu takes the keyboard and Orca reads its items.
- [ ] Every system: Settings choices side by side (#2960); Copy PDF Path, Save PDF As, Rename Attached Files, Get Free PDFs; Keep a .bib of Your Libraries and Add to refs.bib; Welcome captured on real machines; NixOS and Omarchy on a real machine or VM (AUR needs the maintainer's account).

## Build

- [ ] Tooling: Word setup and the Obsidian plugin call engine methods instead of parsing CLI JSON; CLI flags and MCP tools come from the method rows; one `scripts/dev.sh` for every task; one packaging script per system that CI calls.
- [ ] Picker commands with no runner yet. Windows (`CanRun`): RespondToNotice, QuickLookPdf, RowMenu, Library, ShareReferences, VerifyCitations, OpenReference, OpenAtPage, RevealInZotero, KeyboardHelp, LargerPicker, ReferenceList, AllowPaste, AllowFileAccess, CitationDetails, AddReference, CitedSinceOpening, ResetPosition. GNOME (`run_command`): QuickLookPdf, Library, VerifyCitations, OpenReference, OpenAtPage, RevealInZotero, KeyboardHelp, LargerPicker, ReferenceList, CitationDetails, AddReference, CitedSinceOpening, KeepOpen, ResetPosition, Word commands.
- [ ] Findings from the 2026-12-11 external review (full reports in git history under `docs/reports/`): a UTF-8 BOM in settings or the Obsidian vault list hides the language and vaults (`crates/ibis-native/src/language.rs` reads bytes straight to serde); an enabled link check reached the network under the test profile; the Mac Peek path drops the typed PDF page; Zotero Web can count duplicate rows toward a complete batch; long Unix socket paths break the Linux daemon (`crates/ibis-cli/src/daemon/unix.rs`); daemon tests wait on 2 to 3 s sleeps instead of signals.
- [ ] Base: trim app leftovers (the Mac review-state harness); each app builds from a clean checkout with one command and runs one hands-on journey.
- [ ] Engine: move remaining app logic into the engine; queued inputs coalesce in the engine session; push picker changes instead of the 100 ms suggestion poll; one relay process per app; relay hardening (own timeouts, the native writer holds the delivery fence, editor requests stay on their daemon); one write result for project and Zotero writes; MCP, CLI, agents, PDF preview and file access as thin layers over the same methods.
- [ ] Integrations: Zotero and BBT edge cases on a test profile; Word pane row menu and shared draft file; Word parity (caret editing, bibliography editor, delayed updates, Keep or Restore, refresh, notes, LibreOffice round trips); Obsidian, editors and RStudio on Windows and Linux; LibreOffice in real Writer on Mac and Windows; MCP setup in real AI clients.
- [ ] Apps, each to its own platform's guidelines with one Ibis identity: Windows and Linux picker, Settings and Ibis window matching the Mac, tray, Wayland and X11 paste, packages and updates; Mac empty states, citation details and library navigation; side-by-side shots reviewed by a second model.
- [ ] Experience: onboarding and permissions for keyboard and pointer users; VoiceOver, Narrator/NVDA, Orca and IME; "fix on the finding" on Windows, inline before and after, a Library start page, a document report; A/B shots of picker recents, chosen badge, row kinds, format chooser and palette groups; GNOME chosen band padding and the doubled "Select a reference first."
