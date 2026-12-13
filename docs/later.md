# Later: deferred work, ready to pick up

The language preview is in progress. The other briefs cover planned work. An agent can take one cold and finish it in its own PR, covering all three systems in that same PR. Read [GUIDE.md](../GUIDE.md) and [AGENTS.md](../AGENTS.md) first. The finish list in [TODO.md](../TODO.md) comes before anything here.

## 1. Languages

The plan for Ibis 1.0 includes four machine-translated previews alongside reviewed English.
The shared [Fluent catalogue](../locales/) supplies every interface. The CLI
and MCP still use English. New languages are paused for 1.0.

| Language | Glossary and review status |
| --- | --- |
| 简体中文 | [Simplified Chinese](../locales/glossary/zh-Hans.md) |
| العربية | [Arabic](../locales/glossary/ar.md) |
| Español | [Spanish](../locales/glossary/es.md) |
| 日本語 | [Japanese](../locales/glossary/ja.md) |

The [registration](../crates/ibis-core/src/contract/language.rs) determines
the tag, name, direction and review state. Each catalogue repeats the same
own names so people can find their language. Only a fluent human reviewer
can change a language from `Machine` to `Reviewed`.

| Surface | Language and preview label |
| --- | --- |
| Mac | macOS chooses the app language in System Settings. The Interface language row identifies a preview. |
| Windows and GNOME | Settings shows the preview beside each language choice and in the help for the active language. |
| Word | The pane server supplies the interface language, direction and words. Document Preferences shows the preview line. |
| LibreOffice | Ibis builds the Writer menu and macro messages in the current Ibis language. The menu title identifies a preview. Reinstall the add-on after changing languages. |
| Obsidian | The plugin uses Obsidian’s language and text direction. Its settings show the preview on desktop and mobile. |

### Keeping the catalogues current

When English changes, translate new messages and run
`node scripts/translations.mjs stale` to find old wording. Check each affected
message against English, including variables, references, selectors, plural
forms and platform names. Record the reviewed IDs with
`node scripts/translations.mjs record TAG ID ...` and regenerate with
`node scripts/gen.mjs`. The engine checks every registered machine preview for
missing and stale IDs. The shell guard keeps [the literal list](../fixtures/shell-literals.txt)
empty and checks App Intents defaults against the catalogue.

Run `cargo test -p ibis-engine --lib catalogue::tests`, the engine parity
tests, plugin tests, `node scripts/gen.mjs --check` and `scripts/dev.sh verify`.
On Mac, check the packaged locales, App Intents and strings files with
`node scripts/macos-system-words.mjs PATH_TO_BUILT_IBIS_APP`.

### Review before release

- Have two independent models per language compare each translation with
  English for meaning, variables, register, terminology and button length.
  Record disagreements and outcomes in the glossaries. Follow up with fluent speakers.
- On Mac, Windows and GNOME, check the picker, Settings, all seven Welcome
  pages, menu bar or tray, a toast and a change comparison at 200% text.
  Check the Word pane, Writer menu and Obsidian in their hosts too.
- Check mixed Arabic and Latin names and numbers, icon direction, key order,
  clipping and line breaks in Chinese and Japanese. Capture the review screens
  with invented data and use `scripts/dev.sh compare` for cross-platform review.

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
