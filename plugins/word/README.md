# Ibis for Word

Citations in Word are kept in Zotero's own format:
- each citation is a field holding its CSL citation data;
- the bibliography is a field of its own;
- the style is stored in the document's `ZOTERO_PREF_` properties, and with the language in
  each citation, since Word's Undo brings back citations but not properties.

Ibis can read citations made with Zotero. To let Ibis manage them, choose
**Update Citations** in the pane and confirm. Declining leaves the document alone.
The native CLI and Office pane use the engine's fields
method. When a citation style uses notes, Ibis creates Word footnotes.
([The fields method](../../docs/cli.md#citations-in-word-libreoffice-and-google-docs).)

## Desktop Word

- **The picker.** With paste and **Editable citations in Word** enabled,
  choose a formatted citation and press Enter. The picker needs no Office
  add-in on Mac or Windows. On Mac, allow Ibis to control Word when macOS asks.
  The picker also offers **Insert Bibliography**, **Update Citations** and
  **Restyle Document**. The picker and command line use Apple Events on Mac
  and COM through Windows PowerShell on Windows.
- **The command line**, optional. `ibis word insert [--page PAGE] KEY...`,
  `ibis word bibliography` and `ibis word refresh [--style STYLE]` work on the
  front document. Refresh uses the references stored in the document.
  To bring in corrections, name a library explicitly, for example
  `ibis word refresh --zotero` or `ibis word refresh --file sources.bib`.
  References missing from that library keep their stored details.

`mac.mjs` and `windows.mjs` run the real Word check below. Both use
`ibis word` for every action, including reading the fields and editing one citation. They need Node and an
`ibis` command. Set `IBIS` to its path if it is not on the PATH. Options after
`--` name the library, as for any `ibis` command. Place the caret in the main
text to insert a citation or bibliography. `read` lists fields as `b<n>` in the
main text, `n<note>.<n>` in a footnote or `e<note>.<n>` in an endnote,
counting each story's fields from 1. On Windows, open Word and a document
first, then switch focus to the terminal so Word registers for COM
automation.

### Mac picker check in Word

1. In a test profile, choose `fixtures/matrix/bibtex.bib`, allow paste and
   enable **Settings › Editors › Editable citations in Word**. Open a blank Word
   document and leave the Office pane closed. Allow Ibis to control Word
   when macOS prompts. Check **System Settings › Privacy & Security ›
   Automation** if access was previously denied.
2. Type `Evidence` in the document and put the caret after it. Summon the
   desktop picker, choose APA, search for `Vale 2024 p7` and press Return on
   **Paste into Word**. Check for one space and one citation.
   Option+F9 (Fn if needed) should show one `ADDIN ZOTERO_ITEM CSL_CITATION`
   containing the locator. Toggle codes back.
3. Press Command+Z once and check that only `Evidence` remains. Redo, add a
   second citation, insert a bibliography and restyle to IEEE. Check that
   both citations and the bibliography update. Save, reopen and run
   **Update Citations**.
4. Open a second Word document. Summon the picker over the original
   document, then try switching documents or moving the original caret
   before delivery. Check that a live citation is placed only in the
   original window at the captured caret when the target is still valid.
   Confirm that a refused live write offers Copy. Repeat with Automation
   denied and with a protected document. Option+Return should copy directly.

### Real Word check

Set `IBIS_CONFIG_DIR` to the path printed by `python scripts/native_check.py profile` and open a blank Word
document. These commands use Windows. On a Mac, use `mac.mjs` in their place.

```powershell
node plugins/word/windows.mjs insert --style apa --key vale2024 --page 7 -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs insert --key muller2019 -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs edit --field b1 --key vale2024 --page 41 -- --file fixtures/matrix/bibtex.bib
```

Run these commands. The bibliography gets a paragraph of its own.

```powershell
node plugins/word/windows.mjs bibliography -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs refresh -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs read
```

Move the citations into footnotes and back. The text should read as it did.

```powershell
node plugins/word/windows.mjs refresh --style chicago-notes-bibliography -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs refresh --style apa -- --file fixtures/matrix/bibtex.bib
```

To check a new document in a note style, start another blank one and run these commands.

```powershell
node plugins/word/windows.mjs refresh --style chicago-notes-bibliography -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs insert --key vale2024 --page 41 -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs insert --key muller2019 -- --file fixtures/matrix/bibtex.bib
```

Put the caret on a new paragraph for the bibliography.

```powershell
node plugins/word/windows.mjs bibliography -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs refresh -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs read
node plugins/word/windows.mjs refresh -- --file fixtures/matrix/bibtex.bib
```

Expect two `n<note>.1` fields and a repeat refresh that writes zero fields.
Close the invented documents and remove the temporary profile. See
[Word field evidence](../../GUIDE.md#test) for the Zotero
fixtures from Word for Mac.

## The Office add-in

Setup requires desktop Word for Mac or Windows. On Mac, open Word and any
other Office app where you want the pane once before setup. In Ibis, open
Settings, then **Editors**, and choose **Set Up Word…**.
Setup makes a certificate for `localhost` and `127.0.0.1` in the Ibis
settings folder, has this account trust it (macOS asks for your password or
Touch ID, Windows shows its own warning), and adds the pane to Word, and to
PowerPoint and Excel when they are installed. Restart the Office app, open a
file, and choose **Ibis** on **Home**. Word also has the Ibis button on **References**.
If the button disappears after setup or an update, open **Home › Add-ins**.
In Word on Windows, choose **Developer Add-ins › Ibis** once to restore the button.
**Remove** undoes the setup.

The app serves the pane on `127.0.0.1:37477` while it runs. The pane reads
the libraries chosen in the app, Zotero included, through the same warm
engine as the picker. It answers only the pane that setup added: the add-in's
address holds a key that other accounts and apps can't read. After an update
that changes the add-in, Settings asks you to set up Word again. Word loads Microsoft's Office.js runtime. The pane's
[Fluent UI assets](vendor/README.md) are built into Ibis.

The same steps without the app: `ibis word setup`, `ibis word status`,
`ibis word remove`, and `ibis word serve [--file refs.bib]`.

### Use the pane

Word uses WordApi 1.5 for editable citations. Excel inserts citation text into
the current cell. PowerPoint inserts citation text on the current slide.

Once Ibis has been opened in a document, Control+Option+Command+I on a Mac
or Ctrl+Alt+Shift+I on Windows brings it back with the search ready, in
Office versions that share the pane's runtime (Word 16.88 or 2408 and later).

In **Cite**, search for a reference and use the arrow keys or click to
highlight it. Add a page, chapter, section or other locator if needed, or type it
after the search, like `see Vale 2024 ch. 3`. Press Enter or choose **Insert
Citation**. For a citation of several references, choose **Add** (Shift+Enter)
for each one before the last; **More** adds text before or after a reference and
can omit its author. Command+Enter or Ctrl+Enter opens the highlighted
reference's PDF. The style menu shows the document's style. Choose another style,
or type a CSL style ID, to restyle the whole document; a new document takes
the chosen style with its first citation.

With nothing typed, **Cite** shows the works this document already cites, one
click from citing again. The highlighted result shows where it appeared, its DOI,
abstract and tags. A citation typed straight after a word gets a space before it.

In **Cite** and **Swap**, highlight a result and press Shift+F10 to focus
its commands. Escape returns to the search. **Copy** puts just that result
on the clipboard. **Open PDF** opens the local attachment in your PDF reader
when available. Neither changes the references staged in the pane. Each
open pane keeps its own draft.

When the highlighted reference has a PDF with text, **Find in PDF** searches it.
Each match shows its page and sentence. **Show Page** shows the page itself
where Ibis can draw PDF pages, and its text elsewhere. **Cite** inserts the citation with that
page; **Quote** types the sentence in quotation marks, then the citation. Ibis
checks the words are on that page first, and says so when the PDF does not
give the printed page number. A citation Ibis refuses takes its quotation back
out.

In **Document**, citations are listed in order, under the heading each one
follows. Opening one selects it in the text. **Copy Cited Works** puts the works
the document cites on the clipboard as BibTeX, RIS, CSL-JSON or a reading list.
Place the caret inside a citation and open **Document** to edit its locator
or choose **Swap** to find a replacement. Highlight a replacement and press
Enter. **Update Citation** applies the changes. Use Word's Undo to reverse them.

If you edited the displayed text by hand, **Keep** protects that result
through refreshes. **Restore** formats it again from the reference carried
in the document, even if it has left the library. If the citation is missing
its reference details, use **Swap** to pick a replacement from the library.

Also in **Document**, **Citation language** writes the citations and bibliography
in another language, kept in the document as Zotero keeps it. **Unlink Citations**
turns every citation and the bibliography into plain text for a final copy; Word's
Undo brings them back. It needs a Word with WordApiDesktop 1.4.

If you can’t find a source yet, type what you remember in the desktop picker,
such as `Rivera, marsh maps, p. 42`. Select **Paste Placeholder** below the
results and press Return. If the row says **Copy Placeholder**, paste it
yourself. You can also find the action in Commands (⌘K or Ctrl+K) by
searching for “placeholder”. Keep writing, then add the source to your library.

You can also type a placeholder directly in your document, such as
`[cite: Rivera, marsh maps, p. 42]`, `[cite: 10.1234/abcd]` or
`[cite: Rivera p42; Vale lanterns, pp. 7-9]`. In **Placeholders**, **Find Placeholders** previews the
matches and locators. Clear a placeholder's checkbox to skip it, or choose a
different candidate and check the box to include it. **Cite All** writes
the checked placeholders in document order and leaves the rest as typed.

### Citations that became plain text

A document can come back from another app or person with its citations as plain
text: `(Rivera, 2021)` still reads well, but nothing updates it. In
**Placeholders**, **Find Citations** lists the ones with an author and a year.
A citation is checked only if the document's own reference list has one work for
it, your library has that same work, and the style writes the same words again.
**Repair** makes the checked ones live with one press.

The rest are under **Please look**, with the reason. Two works by one author
from one year are always there: choose which one is meant, then check the box.
If the style would write other words, Ibis shows them first and changes nothing
until you press **Repair** again. What you leave stays as text, and Word's Undo
takes a repair back. The old reference list stays as text too.

This reads only the main text, not footnotes, and no numbered citations.

### PowerPoint and Excel

PowerPoint and Excel have no fields, so the pane there shows only **Cite**
and puts each citation in as plain text at the cursor: in a slide's text, a
shape or a cell, after the cell's own text. Ibis keeps the citations it wrote
in the file's add-in settings, so a numeric style numbers on through the file
and **Insert Reference List** lists every work cited, in Excel one entry to a
cell. Ibis cannot see a citation deleted from the file, so the list still
includes its work. Text already in the file does not change when the style
does, so choose the style first. Quote and Find in PDF work as in Word.

### Checks and fixtures

`cargo test --locked -p ibis --test all -- --exact plugins::word` exercises the
Word object model stand-in and pane session against Cargo's build.
`taskpane.browser.mjs` works the real pane in Chromium over the same stand-in:
set `PLAYWRIGHT` to the folder of `playwright-core` and run the ignored test
`plugins::word_pane`, as GitHub does for every pull request. `prepare.py --file refs.bib
--key vale2024 --page 7 fixture.json` writes a citation, bibliography and
preferences in the Zotero-field fixture format. Use invented references
when making fixtures. The script also accepts `--zotero` for an invented
Zotero test library.

The Linux smoke checks cover the HTTPS endpoint only. Setup, the pane and
the picker's live citations need live checks in Word on Mac and Windows.
