# Ibis for LibreOffice Writer

## The add-on

**Settings › Connections › LibreOffice › Add to LibreOffice** (or `ibis libreoffice
setup`) hands LibreOffice the Ibis add-on in `extension/`. LibreOffice asks before
installing it; restart LibreOffice afterwards. Ibis never changes LibreOffice's
settings. `ibis libreoffice status` says whether it is installed and current.
Use Add to LibreOffice to update an earlier copy of the add-on.

In Writer:

- Pick a citation in the Ibis picker and press Enter. The add-on asks Ibis to claim
  the citation from a private folder inside Ibis's settings folder and insert it at
  the cursor as a live citation. Ibis waits up to 0.9 seconds for the claim, then
  takes back an unclaimed citation and pastes it as text. If Writer reports an
  error after the claim, you can paste the citation from the clipboard.
- **Ibis › Add Citation…** opens the picker.
- **Ibis › Add Bibliography** adds the bibliography after the cursor, under a heading the style names (such as References), with hanging indents as in Word.
- **Ibis › Refresh Citations** updates every citation and the bibliography.

Each command is one Undo step, named as the menu names it. The macros use the
`ibis` that built the add-on or a copy in a standard install location. They run
the hidden `ibis libreoffice edit` command and answer its read and write requests
on Writer's open document, the same steps the Word integration uses. Citations
are stored as Zotero stores them, so Zotero's own toolbar can keep working on
the same document.

Ubuntu and Debian package LibreOffice's Python support separately. Without
`libreoffice-script-provider-python`, LibreOffice refuses the add-on, so Ibis names
the package instead of offering setup. Flatpak and Snap LibreOffice are not covered
yet.

`addon.test.mjs` installs the add-on into a real LibreOffice with a throwaway
profile, cites through the picker request, adds and updates a bibliography and
checks Undo. It needs a display (for example `xvfb-run -a`), LibreOffice's Python
scripting and a non-root user, and skips otherwise.

```sh
IBIS=$PWD/target/debug/ibis xvfb-run -a node --test plugins/libreoffice/addon.test.mjs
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
on its own paragraph. Use `read` to find the field ID for `edit`. Main text fields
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
cargo test --locked -p ibis --test all -- --exact plugins::libreoffice
```

The check creates its own BibTeX library, Writer documents and Ibis config in a
temporary directory. It runs APA and Chicago notes through the runner, reopens
the saved files to inspect their fields and bibliography, and checks that repeat
refreshes write zero fields. It skips when LibreOffice with Python UNO is
unavailable.
