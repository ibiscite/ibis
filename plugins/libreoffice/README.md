# Ibis for LibreOffice Writer

The runner inserts and refreshes citations in a saved `.odt` through Writer’s
UNO API. It uses Zotero reference marks for citations, a `ZOTERO_BIBL` text
section for the bibliography and `ZOTERO_PREF_` document properties for the
style. A notes style inserts citations in Writer footnotes.

Close the document in Writer before running a command. Each command opens the
file headlessly with its own temporary LibreOffice profile. Successful changes
are saved to the file in place. The runner needs Node, `ibis` and LibreOffice
with its bundled Python. Set `IBIS` if the command is outside your PATH. On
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
$env:CARGO_BUILD_JOBS = '8'
$env:CARGO_TARGET_DIR = Join-Path $PWD 'target'
cargo build --locked -p ibis --bin ibis
node --test plugins/libreoffice/writer.test.mjs
```

The check creates its own BibTeX library, Writer documents and Ibis config in a
temporary directory. It runs APA and Chicago notes through the runner, reopens
the saved files to inspect their fields and bibliography, and checks that repeat
refreshes write zero fields. It skips when LibreOffice with bundled Python is
unavailable.
