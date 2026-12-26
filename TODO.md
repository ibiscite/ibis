# To do

One list, in order. How a line is worked is the
[recipe for one change](.agents/skills/one-change/SKILL.md): one owner, one small pull
request, merged the same day, at most two at once. Delete a finished line; what waits for
a release is hidden in one place, `crates/ibis-core/src/contract/resting.rs`. A new idea
goes under [Later](#later), not into the order.

Citing right in a real document comes first. A fault that puts a wrong citation in a
text, loses work or stops a person goes before every line here.

## 1. Make every later change smaller

- **Run every core test on Windows for each merge.** First all pass on a Windows
  computer, then in `ci.yml`.
- **Write a change to a .bib down before it starts**, attached PDFs included, and let the
  kept .bib use the same way (`write/`, `service/bibfile.rs`, `kept.rs`). A stop halfway
  then leaves all old or all new. Proven by `tests/stopped` on all three systems. Undo
  too: stopped before it is noted, the same Undo could later take out an equal new entry.
- **Name an added PDF the same every time** (`write/saved.rs`): add, undo and add can leave
  "Atlas 2" beside "Atlas 3", and an entry that names its file in parts gets no PDF.
- **Show only the core's Undo.** It outlives the window (`home/library/adding.rs`), but
  the three apps still keep receipts of their own, and what the picker adds isn't in it.
  After the change above.
- **Keep a test build off the person's own Ibis for good** (`crates/ibis-os/src/own.rs`).
  Tell a person's own folder, chosen with `IBIS_CONFIG_DIR`, from a test profile; follow a
  link that stands for a single file; give the Mac test app an identifier, preferences and
  crash reports of its own. Try the Keychain, Credential Manager, start at login and Word.
- **Take out what nobody uses**: names only tests reach (`node scripts/leftovers.mjs`), and
  the Word test programs with the Google Docs buttons that need them.

## 2. Features

- **Decide in the core what the Reader does**: which page, what Return does, when a command
  is offered (`preview/shell.rs`). Return in the PDF cites the page and closes, Shift+Return
  adds it and goes back to the search, on all three.
- **Draw PDF pages with the same part on all three.** Try a scan, a rotated page and a long
  PDF.
- **Say when a PDF was searched only in part**, and find words in scans
  (`search/content.rs`).
- **Obsidian**: insert highlights as the writer's own text, open the exact reference and
  come back.
- **Suggest the .bib beside the document**, one press to use it. Try a project with two.
- **Show what to fix in a document's references with the fix beside it**, in one list.
- **Name an unreadable citation and leave it alone** while the rest still work, and say so
  before typed changes in a bibliography are rebuilt (`service/document/fields.rs`).
- **Let LibreOffice ask the running Ibis** instead of starting one for each citation
  (`plugins/libreoffice`). A citation takes about 3 seconds now, 5 to 7 with notes; aim
  for one. Time 100 and 1,000 citations.
- **Ask the same choices when handing over references** in one window on all three.
- **Run each AI app Ibis sets up once for real**, with an invented library.

## 3. Before the first numbered release

- Give the Linux package its lasting name, and say so in the notes: people allow the
  shortcut again.
- Open every finished package and check its notices, version and PDF part
  (`scripts/verify-packages.py`). Update Homebrew, which still offers 0.3.13.
- Move the Windows app to Windows App SDK 2, because Microsoft stopped updating 1.8, and leave
  Microsoft's AI parts out of the download.
- Use each app once with a screen reader, at large text, and with the keyboard alone.
- Update one Nightly to the next through Ibis on a Mac, and paste a citation before and
  after without allowing Ibis again ([how](docs/code-signing.md#qualification-before-claiming-permission-survival)).
- Pass the [release test](docs/release-test.md) on one Nightly for all three systems.

## Questions for the maintainer

Ask these one at a time, once testers have used it: citing in PowerPoint and Excel; the
"Copied" bubble back on all three; one quick look at a PDF instead of two on Windows and
Linux; removing Import from Word and Return to Word in Google Docs.

## Later

Everything in `resting.rs`, and web, EPUB and Office previews; free copies through a
university's library; checking a quote against a free copy; KRunner and Walker; a Microsoft
Store package; Wikipedia's `{{cite Q}}`.

Any file attached to a source: open, look at, show or save it, as with a PDF
(`picker/session/row_menu.rs`); then a ready question to paste into the person's own AI app;
then dropping a file on a source to attach it.

Two rare cases of saving an export, both only when its name is taken in the very moment it is
saved: it can be read by others in its folder for that moment; and on a disk that has neither
an exclusive rename nor links, as most USB sticks, the other new file is overwritten. Taking
the name first with an empty file would make the second rarer.
