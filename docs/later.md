# Later: deferred work, ready to pick up

These are planned, not started. Each brief stands alone. An agent can take one cold and finish it in its own PR, covering all three systems in that same PR. Read [GUIDE.md](../GUIDE.md) and [AGENTS.md](../AGENTS.md) first. The finish list in [TODO.md](../TODO.md) comes before anything here.

## 1. Languages

**Goal.** Interface text comes from the shared Fluent catalogue. Mac, Windows, GNOME, Word and Obsidian use the same registered languages. The CLI and MCP use the catalogue’s English.

**Add an interface language.** Register a tag, its own name, direction and review state in the `interface_languages!` list in [language.rs](../crates/ibis-core/src/contract/language.rs). Add `locales/<tag>.ftl` and put its `language-name-<tag>` entry in `locales/en-US.ftl` so every Settings language menu displays the name as its readers know it. Add the Fluent plural forms for the language. Run `node scripts/translations.mjs record <tag>` and `node scripts/gen.mjs`. The same registration defines the wire language, Settings choice and path to the embedded catalogue. Each shell consumes those definitions or their generated output.

| Surface | How it picks up the registration |
| --- | --- |
| macOS | Generated Swift picker and Settings tables plus `SystemWords.json`. The generator puts the same system-word tags in `CFBundleLocalizations` so the app and control each bundle their `.lproj` files. macOS chooses the app language in System Settings. |
| Windows | Generated C# contract and Settings tables. The Rust FFI negotiates the language and returns its direction. |
| GNOME | The GTK app reads the core catalogue, Settings declaration and direction at runtime. |
| Word | The pane server returns the chosen language’s words and direction in `words.mjs`. |
| Obsidian | The plugin bundles a generated word table, including for mobile. The engine matches Obsidian’s host language tags to the registered languages. |

**Check propagation.** Run `cargo test -p ibis-engine --lib catalogue::tests` to check that all registrations have matching catalogue files, Settings choices and own names, that translations fit Fluent and its plural rules, and that arguments retain their direction. Run `node scripts/gen.mjs --check` to compare the checked-in outputs with fresh generation. That generation compiles each platform’s Settings for every language and emits the platform and plugin resources. On Mac, `node scripts/macos-system-words.mjs PATH_TO_BUILT_IBIS_APP` additionally checks the packaged locales, App Intents metadata and strings files.

A temporary French registration exercised the same path. The Linux Settings declaration and the Word and Obsidian word providers returned the test messages. Generation put the tag and test words in the Swift and WinUI tables, the macOS bundle language list, and Obsidian’s host mapping. The probe was removed after the check. An Arabic test checks all six whole-number plural categories and both isolated UI text and plain copied text for a mixed-script title.

**Check the device layouts.** Select each interface language through macOS Language & Region or the existing Language setting on Windows and GNOME. Check the picker, Settings, Welcome and tray or menu bar. Check the Word pane and the Obsidian plugin in their host apps. At 200 percent text size, look for clipping, Arabic text mixed with Latin names and numbers, mirrored icons and key-cap order, and Chinese and Japanese line breaks. Use the existing review capture scripts and `scripts/dev.sh compare` where available.

**Remaining catalogue work.** Put shell and plugin messages into the catalogue as the English literal list in `fixtures/shell-literals.txt` shrinks. Generated tables and system metadata have their own checks. Use `node scripts/translations.mjs stale` to find translations that follow older English. Review the draft translations with fluent speakers before marking them reviewed.

## 2. Signing and notarization

**Goal.** Ibis opens without warnings: Developer ID and notarization on the Mac, a trusted signature on Windows.

**Where things are.** `docs/code-signing.md`, `scripts/macos-sign.sh`, `scripts/macos-signing-setup.sh`, `scripts/sparkle.sh`, `scripts/build-msix.ps1` and `.github/workflows/release.yml`.

**Needs the maintainer.** The maintainer handles the Apple Developer ID and Windows certificate accounts. Ask before changing any secrets.

**Test.** Install a fresh download on a clean user account on each system, with no Gatekeeper or SmartScreen prompt. On the Mac, check that Accessibility and Automation grants survive an update from one Nightly to the next (`docs/code-signing.md`, "Qualification").

**Done when** a Nightly installs and updates silently on the Mac and Windows.

## 3. Website

**Goal.** A small public site: what Ibis does, downloads, privacy.

**Where things are.** Draft PR 2795, the Cloudflare preview that every PR builds, and `PRIVACY.md` as the source for the privacy page.

**Test.** Check the Cloudflare preview on a phone and a desktop. Check every download link against the latest release assets.

**Done when** the maintainer approves it and it is published.

## 4. Google Docs

**Goal.** Live citations in Google Docs, like the Word pane: a Docs add-on that talks to the local engine. It needs the same placement plan as Word; see the layers plan, move 2.

**Where things are.** There is nothing yet. Start from the Word pane in `plugins/word` (`taskpane.mjs`, `session.mjs`). Keep the logic in the engine; the add-on only renders and runs steps.

**Test.** Use a throwaway Google account with an invented document: insert, refresh, add a bibliography, and Undo. Check from Chrome on all three systems.

**Done when** inserting and refreshing match the Word pane's behaviour tests.

## 5. PDF reader

**Goal.** A fuller reader than Peek: highlights, notes and cite-from-selection, opening at printed page labels.

**Where things are.**
- Mac: `PeekPDFReader` (PDFKit).
- Windows and GNOME open the person's own PDF app at a page (`PdfPageOpener.cs`, GTK `open_link`).
- The engine's page links are in `picker/session/palette.rs`.

**Test.** Use an invented PDF with printed page labels that differ from its page indices. Open at a cited page, select text, cite it, and check the locator.

**Done when** every system opens the printed page and cites a selection with its page.

## 6. NixOS and other Linux desktops

**Goal.** NixOS support (flake in PR 2988), then desktops beyond GNOME: KDE (KRunner), Hyprland (Walker, layer-shell).

**Where things are.** `docs/nix.md`, `flake.nix`, `.github/workflows/nix.yml`. The tray already uses StatusNotifierItem (`native/linux/src/tray.rs`); the global shortcut uses the portal.

**Test.** Use a NixOS VM, which needs KVM (the Ubuntu box has none). Run `nix run`, then the `check-picker.py` journey. On KDE, run the same journey plus KRunner search.

**Done when** release-test sections 1 to 3 pass on that desktop.

## 7. Change stream instead of polls (architecture move 8)

**Goal.** The engine tells the apps when something changed, instead of the apps asking again and again.

**What polls today:**

| What | Where | Every |
|---|---|---|
| Windows Settings | `PickerWindow.Setup.cs` | 2 s |
| GNOME Settings | `main.rs` | 15 s |
| Windows Peek render, while pending | `PickerWindow.Peek.cs` | 35 ms |
| Zotero highlight (Mac, Windows) | | 100 ms |
| Ibis window jobs | | 220 ms |

The `serve` path already pushes `ibis/libraryChanged`; the native picker connection has no push yet.

**Shape.** Use revision-tagged notices on the daemon connection ("settings changed", "peek ready", "job progressed"). Never block the picker queue. A late result for an old revision is dropped. This follows Sol's review in the layers plan.

**Test.**
- Change a setting with `ibis settings` while Settings is open on each system.
- Open Peek on a slow PDF.
- Run a long Ibis window job and cancel it.
- Measure idle CPU before and after.

**Done when** none of these timers remain and the behaviour tests pass on all three systems.

## 8. Publishing extras

- **MCP Registry** listing: publish with the next stable release (`scripts/mcpb.mjs`).
- **Claude plugin directory:** waits on a verified organisation and a name further from "lois".
- **Narrator pass on Windows** (issue 2639): listen to the picker and Settings with Narrator and fix what it reads wrong.

## 9. Ideas

Not yet briefed; moved from TODO.md. Brief one before building it.

- Open any identifier (`ibis open`); web citing with an archive snapshot; law and medicine sources.
- A Zotero collection from a manuscript's citations; Wikipedia `{{cite Q}}` from a Wikidata QID.
- Secret Gist beside Upload to Zenodo; a Highlights list in each reference's menu.
- Files, left from the files work: device checks of Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs on each OS (Mac drag-out must hand over a copy); on real machines, Open at Page landing on the printed page, a cloud-only iCloud or OneDrive file named as such, and scanned-PDF reading on Ubuntu with Tesseract installed.
- Grow `verify`: US case citations through CourtListener, shared service budgets, journal and coauthor matching.
- More suggestion-row kinds: an identifier on the clipboard, the page of the PDF in front, the paper open in the browser.
- System search everywhere: a D-Bus activation file so GNOME search works before Ibis starts, per-result icons; macOS Spotlight actions and App Intents; a Windows Command Palette extension; KRunner and Hyprland (Walker, layer-shell) once Linux grows past GNOME.
- A browse view inspired by Zotero 8's library list, only if it stays smaller than opening Zotero.
- Writing apps: check the editor recipes in docs/compatibility.md and LyX's server pipe by hand (Mac, Windows named pipe, Flathub LyX); Linux app IDs are from Flathub and common packages, unchecked on a real desktop.
- Online trial-ID lookup (ClinicalTrials.gov), Wikipedia `archive-url` and `access-date`.
- GTK 4.16 and later read CSS variables, so the scaled CSS in `native/linux/src/icons.rs` can shrink.
