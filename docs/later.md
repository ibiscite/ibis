# Later: deferred work, ready to pick up

These are planned, not started. Each brief stands alone. An agent can take one cold and finish it in its own PR, covering all three systems in that same PR. Read [GUIDE.md](../GUIDE.md) and [AGENTS.md](../AGENTS.md) first. The finish list in [TODO.md](../TODO.md) comes before anything here.

## 1. Languages

**Goal.** Every word a person reads comes from `locales/`. Adding or finishing a language is then one change in the core, and the Mac, Windows, GNOME, the Word pane, Obsidian and the command line all pick it up.

**Where things are.**
- The language list is the `languages!` macro in `crates/ibis-core/src/contract/language.rs`. Each entry has a tag, its own name, its direction and its review state. Today there are five: English (`en-US`, reviewed) and four machine drafts, Arabic (right to left), Simplified Chinese, Spanish and Japanese.
- Messages live in `locales/<tag>.ftl` (Fluent). `locales/<tag>.from.json` records which English each translation follows. `node scripts/translations.mjs stale|record` lists or records messages whose English has changed since they were translated.
- `node scripts/gen.mjs` writes the words into the apps:
  - Mac: `PickerWords.swift` and `SettingsDeclaration.swift`.
  - Windows: `SettingsContract.g.cs`.
  - GNOME reads `ibis_engine::catalogue` directly.
  - The Word pane gets its words from the engine (`words.mjs`).
- The person's choice is the `InterfaceLanguage` setting, which defaults to the system language.
- `fixtures/shell-literals.txt` lists every English phrase an app or plugin still writes itself. `crates/ibis-engine/tests/parity.rs` keeps that list exact and lets it only shrink, so new hard-coded English fails CI. It scans:
  - Swift, C#, XAML and Rust in `native/`;
  - `plugins/word`, `plugins/obsidian` and `plugins/libreoffice`.

**Steps.**
1. Empty `fixtures/shell-literals.txt`. Move each sentence into `locales/en-US.ftl` and read it through the generated words. Product and file names may stay.
   - The largest block is `plugins/obsidian/main.js`, which carries its own English and Spanish table. Serve those words from the engine, as the Word pane does.
   - Mac App Intents and Shortcuts titles (`System/IbisIntents.swift`, `IbisShortcuts.swift`) must be static. Generate them as a String Catalog from `locales/` in `gen.mjs`.
   - Windows engine errors in `PickerEngine.cs` and the LibreOffice macro messages also need catalogue entries.
2. Add a language: add one line to `languages!`, then add `locales/<tag>.ftl`, then run `translations.mjs record <tag>`. Each language needs its CLDR plural categories; `catalogue/parity.rs` checks this.
3. Right to left: Arabic already sets the direction in each app (Mac layoutDirection, Windows FlowDirection, GTK default direction). Check mirrored icons, key-cap order and the citation shelf.

**Test on each system.** For each language, set Settings > Language. Then check the picker, Settings, Welcome, the tray or menu bar, the Word pane, Obsidian, and `ibis --help`. Take screenshots with `scripts/dev.sh shots` (GNOME) and the Mac and Windows shot scripts, and compare them with `scripts/dev.sh compare`. On every system, look for:
- clipped text at 200 percent text size;
- mixed-direction text in Arabic;
- CJK line breaking.

**Done when:**
- `shell-literals.txt` holds only names;
- every language passes the catalogue tests;
- one screenshot pass per system shows no English in a non-English interface.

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
