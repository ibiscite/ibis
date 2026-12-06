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

Ibis writes into the front Word document itself, through Apple Events on a
Mac (as Zotero's Mac integration does) and COM on Windows (through the
Windows PowerShell that comes with Windows):

- **The picker.** In Word, Enter puts the citation in as a live field, in
  Zotero's format, in any document. Turn off **Editable citations in Word**
  in Settings to paste plain text instead. If Word cannot take the field, the
  text pastes. In front of Word, the picker's Actions (Ctrl+K or Command+K)
  also offer Insert Bibliography, Update Citations and Restyle Document.
- **The command line**, optional: `ibis word insert KEY...`,
  `ibis word bibliography` and `ibis word refresh [--style STYLE]` work on the
  front document with the app's libraries, or those named with `--file`.

`mac.mjs` and `windows.mjs` are the older Node clients, kept for the real
Word check below and its `edit` and `read` steps. They need Node and an
`ibis` command. Set `IBIS` to its path if it is not on the PATH. Options after
`--` name the library, as for any `ibis` command. Place the caret in the main
text to insert a citation or bibliography. `read` lists fields as `b<n>` in the
main text, `n<note>.<n>` in a footnote or `e<note>.<n>` in an endnote,
counting each story's fields from 1. On Windows, open Word and a document
first, then switch focus to the terminal so Word registers for COM
automation.

### Real Word check

Set `IBIS_CONFIG_DIR` to an empty temporary directory and open a blank Word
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

A restyle between note and in-text styles moves the citations, as Zotero does:
into a new footnote at each citation's place, or out of each note to its
reference (a note left with nothing else goes). The pane and `ibis word refresh
--style` on Windows do this; Word for Mac from the picker or CLI still refuses it
until it has been tried there. To check the note style, start another blank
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

## The Office add-in

The pane uses WordApi 1.5 on desktop Word for Mac and Windows. In the Ibis
app, open Settings, then **AI & Integrations**, and choose **Set Up Word…**.
Setup makes a certificate for `localhost` and `127.0.0.1` in the Ibis
settings folder, has this account trust it (macOS asks for your password or
Touch ID, Windows shows its own warning), and adds the pane to Word. Restart
Word and choose Ibis on the Home tab. **Remove** undoes all three.

The app serves the pane on `127.0.0.1:37477` while it runs. The pane reads
the libraries chosen in the app, Zotero included, through the same warm
engine as the picker. Word loads Microsoft's Office.js runtime. The pane's
[Fluent UI assets](vendor/README.md) are built into Ibis.

The same steps without the app: `ibis word setup`, `ibis word status`,
`ibis word remove`, and `ibis word serve [--file refs.bib]`.

### Use the pane

In **Cite**, search for a reference and use the arrow keys or click to
highlight it. Add a page if needed, then press Enter or choose **Insert
Citation**. The style menu shows the document's style. Choose another style,
or type a CSL style ID, to restyle the whole document; a new document takes
the chosen style with its first citation.

In **In This Document**, open a citation to edit its pages or choose **Swap**
to find a replacement. **Save** applies the changes. **Fix** restores
formatted text from the reference carried in the document, even if it has
left the library. If the citation is missing its reference details, use
**Swap** to pick a replacement from the library.

In your document, type a clue such as
`[cite: Rivera, marsh maps, p. 42]`, `[cite: 10.1234/abcd]` or
`[cite: Rivera p42; Vale lanterns, pp. 7-9]`. In **Clues**, **Find Clues** previews the
matches and locators. Clear a clue's checkbox to skip it, or choose a
different candidate and check the box to include it. **Cite All** writes
the checked clues in document order and leaves the rest as typed.

### Checks and fixtures

`IBIS=target/debug/ibis node --test plugins/word/` exercises a Word
object model stand-in against the built engine. `prepare.py --file refs.bib
--key vale2024 --page 7 fixture.json` writes a citation, bibliography and
preferences in the Zotero-field fixture format. Use invented references
when making fixtures. The script also accepts `--zotero` for an invented
Zotero test library.

The Linux smoke checks cover the HTTPS endpoint only. Setup, the pane and
the picker's live citations need live checks in Word on Mac and Windows.
