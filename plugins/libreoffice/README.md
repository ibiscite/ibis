# Ibis for LibreOffice Writer

## The add-on

**Settings › Editors › LibreOffice › Add to LibreOffice** (or `ibis libreoffice
setup`) hands LibreOffice the Ibis add-on in `extension/`. LibreOffice asks before
installing it; restart LibreOffice afterwards. Ibis never changes LibreOffice's
settings. `ibis libreoffice status` says whether it is installed and current.
Reinstall the add-on after updating Ibis so the helper and the menu use the same protocol.

In Writer:

- **Ibis › Add Citation…** opens the picker. Press Enter to insert an editable
  citation at the cursor. Each command can claim only its own citation. After
  0.9 seconds Ibis can paste plain text if it takes the request back. Once
  Writer claims it, Ibis never pastes a second copy. Check the document before
  retrying an interrupted command.
  The picker leaves at Enter, so you can type on at once: the citation goes where
  the cursor was, before the new words. If the words before that place have
  changed meanwhile, Ibis writes nothing and the picker comes back.
- **Ibis › Edit Citation…** opens the picker on the citation at the cursor, with
  its references in it. **Add Citation…** does the same when the cursor is in a
  citation. Find another paper and press Enter: it takes the place of the only one
  there, and keeps the words before it. Shift+Enter adds it beside instead. Remove
  references, and change their pages and the words around them. Press Enter to write the citation again, or Esc to
  leave it as it is. A reference your library doesn't have, or has another work
  for, keeps the details in the document. The answer goes only to that citation:
  if it changed or is gone, Ibis says so and changes nothing.
- **Ibis › Add Bibliography** adds a heading and a bibliography after the
  cursor, with the style’s hanging indent.
- **Ibis › Edit Bibliography…** lists its entries. Give one your own words, leave
  it out, or restore what the style writes. Your words stay when the
  bibliography is written again. They are plain text, without italics.
- A document has one bibliography. Asked for a second, Ibis says so and leaves
  the first as it is.
- **Ibis › Find Citations…** looks for citations with author and year that came
  back as plain text, as from another word processor, and lists them. The ones
  this document’s own reference list settles, in the same words, are ticked. Look
  at the others, pick the work, and tick what you want. **Repair** makes only
  those live, and one Undo takes them all back. What has a comment, bookmark,
  tracked change or formatting of its own stays as text. The old reference list
  stays as it is.
  The same list has every placeholder you left while writing, such as
  `[cite: Rivera, marsh maps, p. 42]`, with the citation it becomes. One with a
  single clear match in your library is ticked.
- **Ibis › Unlink Citations** asks before turning every Ibis and Zotero citation
  and the bibliography into plain text. The words and formatting stay as they
  are. Track Changes won’t show this step to a reviewer. One Undo brings back
  the live citations, bibliography and document preferences.
- **Ibis › Update Citations** updates citations and the bibliography from the
  details the document carries. With **Delay other updates** off, saving also
  updates an Ibis bibliography and citation numbers after you delete, move or
  put back citations Ibis has seen in this open document. One Undo reverses
  that update. The first save after opening checks the list again in case
  an earlier update failed. If Ibis spots a plain-text copy, a hidden citation
  or one marked for deletion, it leaves the numbers and list alone and tells
  you after saving. Use **Update Citations** for live citations pasted from
  another document.
- **Ibis › Update from Current Library** first reads the library Ibis uses,
  such as Zotero, and brings its corrections into the document. A reference it
  no longer holds keeps the details in the document.
- **Ibis › Restyle Document** lets you choose the citation style and language
  for this document. Choose **Style’s language** to use the style’s own language.
  You can include URLs for articles with page numbers and use MEDLINE journal
  abbreviations. **Apply** updates the citations and bibliography together.
  One Undo brings back the text and settings. Changing styles can move citations
  into or out of notes. A note that says anything else keeps its citations and text.
- Citations also work in table cells, frames such as a caption's, and headers.
  A caption, frame or header can't hold a note, so a notes style writes them in
  place there. To cite in a header, copy a citation there from the text.
- Tracked insertions and deletions, and comments on a citation or on a
  bibliography entry, stay when Ibis writes the text anew.
- **Ibis › Save a Copy for Word…** writes a `.docx` with live citations and
  leaves the open document as it is.

A citation or bibliography the person changed by hand stays as they left it, and
Ibis says so. **Update Citations** then offers to write it again.
One that holds more than Ibis can write again, such as a part marked as deleted, a
link, a note or a picture, is never rewritten or moved.
Writer pastes a copied citation as plain text, and the same words may be typed.
Ibis leaves both as they are and says once that they aren't live. Cite the
reference again instead of copying a citation.

Ibis can read citations made with Zotero. To let Ibis manage them, choose
**Update Citations** and confirm. Declining leaves the document alone.
Each command groups its field and preference changes into one Undo step.
The add-on calls the hidden `ibis libreoffice edit` helper over bounded
standard input and output. Only a request identifier travels in the picker’s
script URL. The helper uses the same field engine as Word. When moving fields
between hosts, Ibis changes the field wrapper and document preferences,
retaining the embedded references, locators and bibliography.

### Word files

Writer keeps citations as reference marks, Word as fields. An open document
always has reference marks, because Writer loses a field's code when a person
undoes its deletion. `ibis_files.py` runs when Writer opens or saves a document:

- Opening a `.docx` or `.rtf` turns its citation fields into reference marks.
- **Save** and **Save As** in those formats write fields. The open document gets
  its reference marks back at once, along with its Undo list. Redo is emptied.
  A citation with a note, a picture or a field in it is written as plain text.
  If the save would lose the last live copy of a citation, Ibis first keeps the
  earlier file beside it and names it. Writer lets no extension stop a save.
- Any other format, such as `.doc`, holds only the text of the citations. Ibis
  says so once the file is saved.

This also covers citations Zotero manages, which stay Zotero's. LibreOffice does
not tell an extension which format **File › Save a Copy**, **Export** or
**Email as Microsoft Word** writes, so those files have plain text citations.
Use **Ibis › Save a Copy for Word…** instead. Ibis in Word recognises such a file
and says what to do.

Ubuntu and Debian package LibreOffice's Python support separately. Without
`libreoffice-script-provider-python`, LibreOffice refuses the add-on, so Ibis names
the package instead of offering setup. Ibis's own `.deb` recommends it. Flatpak and Snap LibreOffice are not covered
yet.

`addon.test.mjs` installs the add-on into a real LibreOffice with a throwaway
profile, cites through the picker request, adds and updates a bibliography and
checks Undo. It needs a display (for example `xvfb-run -a`), LibreOffice's Python
scripting and a non-root user. Run it against Cargo's CLI with

```sh
xvfb-run -a cargo test --locked -p ibis --test all -- --ignored --exact plugins::libreoffice_addon
```

## The file runner

The runner inserts and refreshes citations in a saved `.odt` through Writer’s
UNO API. It uses Zotero reference marks for citations, a `ZOTERO_BIBL` text
section for the bibliography and `ZOTERO_PREF_` document properties for the
style. A notes style inserts citations in Writer footnotes.

Close the document in Writer before running a command. Each command opens the
file headlessly with its own temporary LibreOffice profile. Successful changes
are saved to the file in place. The runner needs Node, `ibis` and LibreOffice
with Python UNO. On Ubuntu install `libreoffice-writer` and `python3-uno`. Set `IBIS` if the command is outside your PATH. On
Windows the runner looks in LibreOffice’s standard `program` folder. Set
`LIBREOFFICE_PROGRAM` to the directory containing `soffice` and bundled Python
for a different installation.

`--at N` inserts after the text of body paragraph N, counting from 1 and skipping
empty paragraphs and the bibliography. The default is the last such paragraph. A bibliography starts
under its own heading. Use `read` to find the field ID for `edit`. Main text fields
are numbered `b1`, `b2` and so on. Footnote fields use `n<note>.<field>`.
The first citation needs `--style`. Use `refresh --style STYLE` to change it.

```powershell
node plugins/libreoffice/writer.mjs insert --document draft.odt --at 1 --style apa --key vale2024 --page 7 -- --file invented.bib
node plugins/libreoffice/writer.mjs read --document draft.odt
node plugins/libreoffice/writer.mjs edit --document draft.odt --field b1 --key vale2024 --page 41 -- --file invented.bib
node plugins/libreoffice/writer.mjs bibliography --document draft.odt -- --file invented.bib
node plugins/libreoffice/writer.mjs refresh --document draft.odt -- --file invented.bib
```

## Headless check

```powershell
cargo test --locked -p ibis --test all --test writer -- plugins::libreoffice
```

The check creates its own BibTeX library, Writer documents and Ibis config in a
temporary directory. It runs APA and Chicago notes through the runner, reopens
the saved files to inspect their fields and bibliography, and checks that repeat
refreshes write zero fields. Without LibreOffice with Python UNO these tests
are counted as ignored, and `node plugins/libreoffice/needs.mjs` says what is
missing.

The four `plugins::libreoffice_and_word_files` tests each install the add-on in a
headless Writer with its own profile. Each opens a Word file with the fields of
`fixtures/zotero/word`, saves it, takes it through `.odt`, `.rtf` and `.doc`, and
checks every code, the formatting, Undo and the open document.
