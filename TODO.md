# To do

One list, in order. How a line is worked is the
[recipe for one change](.agents/skills/one-change/SKILL.md): one owner, one small pull
request, merged the same day, at most two at once. Delete a finished line; what waits for
a release is hidden in one place, `crates/ibis-core/src/contract/resting.rs`. A new idea
goes under [Later](#later), not into the order.

Citing right in a real document comes first. A fault that puts a wrong citation in a
text, loses work or stops a person goes before every line here.

## 1. Make every later change smaller

Lines 1 and 2 only move code. Each merges while no other branch touches that file.

1. **Split the Linux picker** (`native/linux/src/main.rs`) into its window, keys, showing a
   reply, delivering, and the app itself. Proven by the same tests and one try on Ubuntu.
2. **Split the picker's connection** (`crates/ibis-engine/src/picker/connection.rs`) into
   opening, reading the library, checking a finding and delivering a citation. Each part
   takes its tests from `picker/tests.rs`.
3. **Run every core test on Windows for each merge.** First all pass on a Windows
   computer, then in `ci.yml`.
4. **Write a change to a .bib down before it starts**, attached PDFs included, and let the
   kept .bib use the same way (`write/`, `service/bibfile.rs`, `kept.rs`). A stop halfway
   then leaves all old or all new. Proven by `tests/stopped` on all three systems.
5. **Offer Undo from the core**, so it is still there after a window closes and the three
   apps stop keeping receipts. After 4.
6. **Keep a test build off the person's own Ibis for good** (`crates/ibis-os/src/own.rs`).
   Tell a person's own folder, chosen with `IBIS_CONFIG_DIR`, from a test profile; follow a
   link that stands for a single file; give the Mac test app an identifier, preferences and
   crash reports of its own. Try the Keychain, Credential Manager, start at login and Word.
7. **Take out what nobody uses**: names only tests reach (`node scripts/leftovers.mjs`), the
   generated copy of the whole command line, and the Word test programs with the Google
   Docs buttons that need them.

## 2. Features

8. **Decide in the core what the Reader does**: which page, what Return does, when a command
   is offered (`preview/shell.rs`). Return in the PDF cites the page and closes, Shift+Return
   adds it and goes back to the search, on all three.
9. **Draw PDF pages with the same part on all three.** Try a scan, a rotated page and a long
   PDF.
10. **Find words in Zotero highlights.** Return cites the highlight's page only when that is
    certain.
11. **Suggest collections and tags while typing** on Windows and Linux too. The core already
    sends them.
12. **Say when a PDF was searched only in part**, and find words in scans
    (`search/content.rs`).
13. **Obsidian**: insert highlights as the writer's own text, open the exact reference and
    come back, follow Ibis's style, show more than 100 citations. Try a vault with a note of
    150.
14. **Suggest the .bib beside the document**, one press to use it. Try a project with two.
15. **Show what to fix in a document's references with the fix beside it**, in one list.
16. **Name an unreadable citation and leave it alone** while the rest still work, and say so
    before typed changes in a bibliography are rebuilt (`service/document/fields.rs`).
17. **Let LibreOffice ask the running Ibis** instead of starting one for each citation
    (`plugins/libreoffice`). A citation takes about 3 seconds now, 5 to 7 with notes; aim
    for one. Time 100 and 1,000 citations.
18. **Ask the same choices when handing over references** in one window on all three.
19. **Run each AI app Ibis sets up once for real**, with an invented library.

## 3. Before the first numbered release

- Send title, author and year with each shared item, not only its id: a key that moves to
  another paper in that moment must not share the wrong one.
- Give the Linux package its lasting name, and say so in the notes: people allow the
  shortcut again.
- Open every finished package and check its notices, version and PDF part
  (`scripts/verify-packages.py`). Update Homebrew, which still offers 0.3.13.
- Leave Microsoft's AI parts out of the Windows download.
- Use each app once with a screen reader, at large text, and with the keyboard alone.
- Pass the [release test](docs/release-test.md) on one Nightly for all three systems.

## Questions for the maintainer

Ask these one at a time, once testers have used it: citing in PowerPoint and Excel; the
"Copied" bubble back on all three; one quick look at a PDF instead of two on Windows and
Linux; removing Import from Word and Return to Word in Google Docs.

## Later

Everything in `resting.rs`, and web, EPUB and Office previews; free copies through a
university's library; checking a quote against a free copy; KRunner and Walker; a Microsoft
Store package; Wikipedia's `{{cite Q}}`.
