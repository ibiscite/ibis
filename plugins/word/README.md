# Ibis for Word

Citations in Word are kept in Zotero's own format:
- each citation is a field holding its CSL citation data;
- the bibliography is a field of its own;
- the style is stored in the document's `ZOTERO_PREF_` properties.

So a document Ibis wrote keeps refreshing in Zotero, and one Zotero wrote
refreshes in Ibis. The clients below share `client.mjs`, which reads the
document's fields, asks `ibis call fields` what to write and writes it
([the method](../../docs/cli.md#citations-in-word-and-libreoffice)). The
style's footnotes become Word footnotes.

## Desktop Word

- `mac.mjs` drives the frontmost document through Apple Events, as Zotero's
  Mac integration does.
- `windows.mjs` drives the active document through COM using the Windows
  PowerShell that comes with Windows. Open Word and a document first, then
  switch focus to the terminal so Word registers for COM automation.

Both need Node and an `ibis` command. Set `IBIS` to its path if it is not on
the PATH. Options after `--` name the library, as for any `ibis` command.
Place the caret in the main text to insert a citation or bibliography.
Use `refresh --style STYLE` to set or change the style. `read` lists fields
as `b<n>` in the main text, `n<note>.<n>` in a footnote or `e<note>.<n>` in an
endnote, counting each story's fields from 1.

### Real Word check

Set `IBIS_CONFIG_DIR` to an empty temporary directory and open a blank Word
document. These commands use Windows. On a Mac, use `mac.mjs` in their place.

```powershell
node plugins/word/windows.mjs insert --style apa --key vale2024 --page 7 -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs insert --key muller2019 -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs edit --field b1 --key vale2024 --page 41 -- --file fixtures/matrix/bibtex.bib
```

Put the caret on a new paragraph for the bibliography and run these commands.

```powershell
node plugins/word/windows.mjs bibliography -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs refresh -- --file fixtures/matrix/bibtex.bib
node plugins/word/windows.mjs read
```

Ibis returns `notes-change` when a style change would move existing citations
between the main text and notes. To check the note style, start another blank
document and run these commands.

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
[Word field evidence](../../docs/testing.md#what-exists) for the Zotero
fixtures from Word for Mac.

## The Office add-in: `manifest.xml`, `taskpane.html`, `office.mjs`

The add-in writes the same fields through Office.js. It uses WordApi 1.5 for
field codes, `Addin` fields and footnotes, and WordApi 1.3 for document
properties. One manifest covers Word on Windows, Mac and the web.

`office.test.mjs` checks it against a stand-in for Word's object model and
the real `ibis` command. It has not run in a real Word yet, for these reasons:
- the pane reaches Ibis at the origin that serves it, and Ibis does not serve
  it yet;
- sideloading needs a trusted HTTPS certificate for `localhost`.

Microsoft's documentation says Word on the web supports WordApi 1.5. It also
says the web interface "primarily only supports fields as read-only". Whether
the web lets an add-in insert `Addin` fields is not documented and is
untested.
