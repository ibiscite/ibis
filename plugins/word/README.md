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

Run these commands. The bibliography gets a paragraph of its own.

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

## The Office add-in

The pane uses WordApi 1.5 on desktop Word for Mac and Windows. Run these commands
and keep the server open while you use the pane.

```sh
ibis word setup
ibis word serve --file refs.bib
```

Setup makes a certificate for `localhost` and `127.0.0.1` in the Ibis
settings folder and prints the path to `manifest.xml` beside it. Run the
trust command it prints once in your own account, or run
`ibis word setup --trust` to let the system handle trust. A repeat setup
reuses the certificate. It expires after about two years. To renew, stop
the server, remove the old certificate's trust in the system and move
the Word settings subfolder aside before running setup again.

Serve binds to `127.0.0.1:37477`. At startup it loads the local library files named
with `--file` or the files already chosen in the Ibis app. For a Zotero
library, pass a locally exported bibliography. Word loads Microsoft's
Office.js runtime. The pane's [Fluent UI assets](vendor/README.md) are built
into Ibis. The pane sends searches and document requests to Ibis
over localhost. Automatic startup with the daemon or app is a follow-up.

### Sideload the manifest

- On **Mac**, copy the printed `manifest.xml` into
  `~/Library/Containers/com.microsoft.Word/Data/Documents/wef`. Create
  `wef` if needed. Reopen Word and add Ibis from the add-ins menu.
  [Microsoft's Mac steps](https://learn.microsoft.com/en-us/office/dev/add-ins/testing/sideload-an-office-add-in-on-mac)
- On **Windows**, add a test folder as a trusted add-in catalog in Word, put
  the manifest there, then reopen Word and select Ibis under Shared Folder
  in the add-ins dialog.
  [Microsoft's Windows steps](https://learn.microsoft.com/en-us/office/dev/add-ins/testing/create-a-network-shared-folder-catalog-for-task-pane-and-content-add-ins)

### Use the pane

In **Cite**, search for a reference and use the arrow keys or click to
highlight it. Add a page if needed, then press Enter or choose **Insert
Citation**. Choose a citation style for a new document or type a CSL style ID.
A document with Zotero preferences keeps its own style.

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

The Linux smoke checks cover the HTTPS endpoint only. Certificate trust,
sideloading, real Word range replacement and save/reopen, and Zotero
round trips using the pane still need live checks on Mac and Windows.
