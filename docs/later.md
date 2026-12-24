# Later

Finish the current work in [TODO.md](../TODO.md) first. Follow
[GUIDE.md](../GUIDE.md) and [AGENTS.md](../AGENTS.md) when picking up a check
or a change.

## 1. Languages

Ibis has reviewed English and four machine-translated previews in the shared
[Fluent catalogue](../locales/). The CLI and MCP use English. New languages
are paused for 1.0.

| Language | Glossary and review status |
| --- | --- |
| 简体中文 | [Simplified Chinese](../locales/glossary/zh-Hans.md) |
| العربية | [Arabic](../locales/glossary/ar.md) |
| Español | [Spanish](../locales/glossary/es.md) |
| 日本語 | [Japanese](../locales/glossary/ja.md) |

The [language registry](../crates/ibis-core/src/contract/language.rs) defines
each tag, name, direction and review status, and `catalogue::source` bundles
its words. Only a fluent human reviewer
can change a language from `Machine` to `Reviewed`.

### Keeping the catalogues current

The drafts rest until after the first release. A new message needs none:
English says it. When English changes, run `node scripts/translations.mjs stale`,
then remove the old draft and its record, or redo it. To redo one, check it against English, including variables, references,
selectors, plural forms and platform names. Record reviewed IDs with
`node scripts/translations.mjs record TAG ID ...` and regenerate with
`node scripts/gen.mjs`.

Run `cargo test -p ibis-engine --lib catalogue::tests`, the parity and
plugin tests, `node scripts/gen.mjs --check` and `scripts/dev.sh verify`.
On Mac, check packaged locales and App Intents with
`node scripts/macos-system-words.mjs PATH_TO_BUILT_IBIS_APP`.

### Review before release

- Have two independent models per language review meaning, variables,
  register, terminology and button length. Record disagreements and outcomes
  in the glossaries and follow up with fluent speakers.
- Check the picker, Settings, every Welcome step, menu bar or tray,
  a toast and a change comparison at 200% text on all three systems.
  Check the preview label in the active language, in Word's Document
  Preferences and in Writer's menu. Reinstall the Writer add-on after
  switching Ibis languages. Check Obsidian settings in the host language.
- Check mixed Arabic and Latin names and numbers, icon direction, key order,
  clipping and line breaks in Chinese and Japanese. Capture invented review
  screens and compare with `scripts/dev.sh compare`.

## 2. Signing and notarization

Qualify Developer ID and notarization on the Mac and trusted signing on
Windows when the maintainer has configured the accounts. On a clean user
account, check that a fresh install opens without Gatekeeper or SmartScreen
warnings and updates successfully. On Mac, check that Accessibility and
Automation grants survive an update between Nightlies. Follow the
[signing qualification](code-signing.md#qualification-before-claiming-permission-survival).

## 3. Website

Check the [website build and preview](../website/README.md) on a phone and
a desktop. Verify install links against the published release assets and
check the response headers and indexing rules before deployment.

## 4. Google Docs

Google Docs already receives formatted citations through the picker. Check
format selection and paste in Chrome on all three systems. Use an invented
Word document in a test account for the
[handoff trial](design/delivery.md#editable-citations-in-word-planned).
Change a locator in Docs, then verify the citations and bibliography after
returning to Word.

For live Docs editing, compare the [sidebar](../plugins/google-docs/README.md)
with the Word behaviour tests for insert, refresh, bibliography and Undo.

## 5. PDF Preview

The [engine Preview code](../crates/ibis-engine/src/preview/) manages PDF
revisions and tiles and routes rendering through the PDFium child. Each
app draws its own Preview window and Peek.

Build and qualify the packaged reader on all three
systems. Open a cited page in an invented PDF whose printed labels differ
from its page indices. Select text and cite it, then check the locator.
Exercise Peek and the full window, including a scan and a long PDF.
Check that each package loads its bundled renderer and carries its notices.

## 6. Linux desktop search

Reuse the GNOME search provider's engine connection to extend desktop search
to KRunner and evaluate Walker. Use the
[Linux desktop device checks](linux-desktops.md) for picker and focus behaviour.

## 7. Change notifications

Defer transport work until the shared Ibis window model is in place. Its
three shells poll job progress every 220 ms. Windows also polls pending
Peek results, and GNOME refreshes tray AI additions every 15 seconds.
Windows Settings already watches for changes, and the engine's `serve`
path emits `ibis/changed`.

When replacing polls with revision-tagged notices, check that a setting
changed through the CLI appears in an open Settings window, a slow PDF
leaves the picker responsive, and a cancelled Ibis window job cannot apply
late results. Measure idle CPU before and after.

## 8. Publishing checks

- Verify the MCP Registry listing and bundle links after a numbered release.
  The Release workflow already publishes them.
- Check the Claude plugin directory listing once the verified organisation
  is ready.

## 9. Folder sync

The engine's side is in `crates/ibis-engine/src/sync/`. No app shows it yet, so
`restore_review` and `approve_restore` in `folder.rs`, which wait for a person
to look at restored changes, have no screen. They get one with folder sync.

## 10. Ideas

- Build a Zotero collection from a manuscript's citations and export Wikipedia
  `{{cite Q}}` from a Wikidata QID.
- Add a Highlights list to each reference's menu.
- Extend verification to US case citations, shared service budgets, and
  journal and coauthor matching.
- Suggest the page of the PDF or the paper in the browser in front.
- Start GNOME search on demand through D-Bus and add per-result icons.
- Evaluate a library browse view and ClinicalTrials.gov lookup.
- Simplify scaled GTK CSS when the supported GTK versions read CSS variables.

## 11. Test builds and the person's own Ibis

After the tester version, close what the guard in `crates/ibis-os/src/own.rs`
leaves open. It cannot tell a person's own profile, chosen with
`IBIS_CONFIG_DIR`, from a test profile, and it does not follow a link that
stands in place of a single file, such as the library itself. The Mac test app
still shares its identifier, preferences, update marker and crash reports with
the installed one; give it an identifier of its own. Then try each part in the
real apps: the Keychain, Credential Manager, start at login, and Word.
