# Check the native Windows app

Every check starts the staged app from [the development build](../README.md)
in its own temporary profile with invented libraries. Run them from the
checkout on an unlocked Windows desktop with Python 3 on PATH. A step that a
script can take belongs in `scripts/native_check.py`, so the Mac and GNOME run
it too. What is left here needs a person or Windows itself.

## Picker

```powershell
python -B native/windows/qualification/check-picker.py "$bundle/IbisPicker.exe"
```

It checks search, the previews, the focus order, adding and removing references
with undo, Keep My Order and Start Over. It types only while the picker or its
Settings window is in front. Exit status 2 means it could not start, or refused
to type.

Add `--bibliography` to check **Deliver Bibliography Entry** with paste turned
off.

## Reference actions and drag

On Windows 11 and Windows 10 22H2, search for `lanterns` in the matrix library.
Open Reference Actions by right-click, Shift+F10 and Ctrl+K followed by
Reference Actions. Each time, Copy Citation Key should copy `vale2024`.
Press Shift+Enter. With no result selected, open Peek, then Commands. Peek should
still show Vale. Run Reference Actions again and check the same key.

Choose Chicago Notes and Bibliography and search for `harbours`. In a blank
Microsoft 365 Word document, drop the result and then the citation shelf.
The first drop should cite only the book, the second both works. The book
title should be italic in both. A drag begun against a superseded search must
leave the document unchanged.

## Settings search

On the same desktop, run the focused Settings check with an invented profile:

```powershell
python -B native/windows/qualification/check-settings-search.py "$bundle/IbisPicker.exe" --shots target/settings-search-shots
```

It checks search, moving to a result, Back, and a toggle saved with the
keyboard, at both widths and in both themes.

## Capture review screens

On an unlocked Windows desktop, quit any running Ibis from the tray. Stage
the Windows picker and its engine as described above, then run:

```powershell
python -B native/windows/qualification/shots.py "$bundle/IbisPicker.exe" target/windows-shots
```

It saves the scenes of `fixtures/review-scenarios.json` as PNGs under `light/`
and `dark/`. Add `--only results settings-general` for some of them.

## Clear citation history

With a fresh test profile and the invented library, copy a citation. Open the
picker's Actions and check that **Change Last Citation** is available. Open
**Settings → General**, leave **Citation history** on, and
activate **Clear** on the **Clear citation history** card with the keyboard.
Close Settings and check that **Change Last Citation** is unavailable. Copy
another citation and verify that the command becomes available again.

Capture the card in light and dark for comparison with Mac and GTK, and check
the Clear button's focus and spoken label with NVDA.

## Check This Document

With the staged app and engine on an unlocked desktop, run:

```powershell
python -B native/windows/qualification/check-home.py "$bundle/IbisPicker.exe"
```

The check opens the Ibis window with Ctrl+Shift+L, chooses an invented Markdown
file in the Windows file dialog, and verifies that the offline check reports
the missing citation. It then opens an unreadable Word file and verifies that
it stays selected and the previous finding clears. It returns to Library and
reopens the Markdown file from recent documents. It uses a disposable
profile and library. Add `--shots target/windows-home-shots` to save the start,
checked, and check error views in light and dark appearance.

## Check Cited History

```powershell
python -B native/windows/qualification/check-cited.py "$bundle/IbisPicker.exe"
```

This check records invented citations from two editors in a disposable profile.
It opens Cited, verifies the saved references and styled bibliography in All
History, and uses the keyboard to cancel Save and export one group's references
as BibTeX and CSL-JSON to a disposable folder. It checks the contents of both
files and the engine's refusal to replace an existing export. It also copies a
citation in its originating app's APA format, checks plain text, HTML, and RTF,
and selects Since Opening to verify the empty state. Use `--without-copy` to
check Copy Citation focus while preserving the clipboard. Add
`--shots target/windows-cited-shots` to capture light and dark views.

## Check Library

```powershell
python -B native/windows/qualification/check-library.py "$bundle/IbisPicker.exe" --shots target/windows-library-shots
```

The check runs offline with invented BibTeX and CSL-JSON libraries. It checks
the start page, runs Check Library from the keyboard and verifies the last
check updates. Only BibTeX offers Tidy. In Cited it verifies the invalid DOI
and the proposed correction. Both source files must remain unchanged.

## Check editable citations in desktop Word

Use the staged WinUI build, a disposable `IBIS_CONFIG_DIR`, and
[`sample.bib`](../../../fixtures/website/sample.bib). Save a blank local DOCX
in desktop Word and place the caret in the main text. This check uses Word's
desktop automation and works without setting up the Office pane.
Switch focus away from Word before the first command-line call so Word
registers for automation.

1. Summon Ibis from Word with Ctrl+Shift+Y, search for `Reed islands` in APA,
   and press Return on **Insert Editable Citation**. In the same disposable
   profile, use the bundled `ibis.exe` to insert `vale2024lanterns` and
   `fen2023clouds` with `ibis word insert KEY`.
2. From the repository root run `node plugins/word/windows.mjs read`. Verify
   that the three citations are body fields with `ZOTERO_ITEM CSL_CITATION`
   codes and that the document preferences use APA. Set `IBIS` to the
   bundled `ibis.exe` and run the command below, substituting the actual
   field ID for the Vale citation. The result should read
   `(Vale, 2024, p. 41)`.

   ```powershell
   node plugins/word/windows.mjs edit --field b2 --key vale2024lanterns --page 41 -- --file fixtures/website/sample.bib
   ```

3. Put the caret in a paragraph containing invented prose. Run
   **Insert Bibliography** from the picker's commands. Confirm the prose
   stays together and the new `ZOTERO_BIBL` field starts on its own
   paragraph, with all three references and a half-inch hanging indent.
4. Select **Chicago (author-date)** in Format and run **Restyle Document**.
   The Vale field should read `(Vale 2024, 41)`. Run **Update Citations**,
   save, close and reopen the DOCX. Read the fields again and compare their
   codes, display text and style preferences.
5. For the note round trip, run `ibis word refresh --style
   chicago-notes-bibliography`. Read the document again and verify that
   the citations are now in separate footnotes and the bibliography
   remains in the main text. A repeated `ibis word refresh --json` should
   write zero fields. Restyle to APA. The citations should return to the
   body with the page locator intact. Attempt `ibis word insert
   fen2023clouds` while the caret is in a header. It should ask for the
   cursor in the main text and leave the fields unchanged. Return to the
   main text and verify that refresh succeeds.

## Drop a bibliography from Explorer

Use the staged build and a disposable `IBIS_CONFIG_DIR`. Start with
`fixtures/website/sample.bib` connected. Copy `fixtures/matrix/bibtex.bib` to a
temporary Explorer folder and put a malformed `.json` file in the same folder.

1. Summon the picker, choose **Commands → Keep Window Open**, then click the
   Explorer window. The picker should stay visible and above Explorer.
2. Drag the `.bib` file from Explorer onto the picker. Type `harbour` in the
   picker. The result should be *A Gazetteer of Invented Harbours*.
3. Drag the malformed `.json` file onto the picker. Check the warning and
   search for `harbour` again. The same result should still appear.
4. Turn off **Keep Window Open** and click Explorer. The picker should
   dismiss. Quit Ibis from the tray and launch it with the same profile.
   Search for `harbour` again to confirm the dropped library was saved.

## First use and NVDA

Do this on Windows 10 and Windows 11, once with
[NVDA](https://www.nvaccess.org/about-nvda/). Record the results in the pull
request that asked for them.

1. Launch the staged app with a fresh profile and confirm Welcome opens.
   Use **Choose Library…** to select the staged `sample.bib` and finish Welcome.
   If a menu opens, choose **Choose a Library File…** first.
   Reopen Ibis in the signed-in test session. The picker
   should come forward with search ready to type. Tab should move from search
   to the highlighted result, the citation, Format, Actions and Copy Citation,
   then back to search. Shift+Tab from search should
   go to the citation and walk back from there. Type `vale` and select **APA**
   if the Format control shows another output.
   Down and Up should change the selected row and preview between
   `(Reed & Vale, 2025)` for *Maps of islands that drift* and `(Vale, 2024)` for
   *Lantern gardens and the rhythm of imaginary cities*. Repeat at the desktop's
   larger display scale.
2. On a build with checked copy, replace the search with `vale` and highlight
   the first result. Press Down then Return without pausing. Paste manually
   into an invented Notepad document and check `(Vale, 2024)`. Search for
   `vale`, highlight the first result again, and choose **Copy citation**.
   Close the picker, then verify `(Reed & Vale, 2025)` by pasting it manually.
   Reopen the picker, set an invented clipboard sentinel, search for
   `zzznomatch`, and press Return. Manual paste should still give the sentinel.
3. Run the same journey with NVDA. Confirm it identifies the search field,
   the result titles and selection, and can read the citation preview. On a
   build with checked copy, confirm the Copy citation button and successful
   copy feedback are understandable without watching the window. Use
   [NVDA Speech Viewer](https://download.nvaccess.org/documentation/userGuide.html#SpeechViewer)
   to record only the invented fixture's spoken output.

## Search from screen

Use a temporary `IBIS_CONFIG_DIR` and the bundled invented library. In Notepad,
type *Lanterns at the Edge of Maps* and its DOI,
`10.0000/invented.lantern`, from `fixtures/matrix/bibtex.bib`. Choose that
library in Settings. Use an invented clipboard sentinel before each
capture. Close the test windows and delete the temporary profile afterward.

Run separately from the installed ZIP and from Start in the installed MSIX.
Record the build, Snipping Tool version, and package identity of **both**
IbisPicker and its IbisOCR child (use the Package name column in Task Manager
while reading an invented scanned PDF). Keep a citation with a locator staged.

| Channel | Check | Expected |
| --- | --- | --- |
| ZIP without identity | Search from Screen, then Use Copied Screenshot with the invented image | Capture unavailable, then the picker reads the copied image. Typing still works. No overlay or inferred image. |
| MSIX | Choose **Search from screen** from the tray and snip the title and DOI | The picker searches the DOI alone and highlights *Lanterns at the Edge of Maps*. |
| MSIX | From Notepad, open the picker and use **Search from screen** in Actions | Check the command name and shortcut. Snip the title across two lines. The picker hides during capture and reopens with the joined title and matching reference. |
| MSIX | With an empty draft, check the clipboard after capture and press Return | The sentinel remains before Return. The picker offers **Paste into Notepad** and inserts `(Vale & Øster, 2024)` in the original Notepad window. |
| MSIX | Escape, then try a new request. Also summon again during capture | Cancellation and late results leave the draft intact. No earlier result appears in the new opening. |
| MSIX | Disable or remove Snipping Tool on the disposable device | Capture unavailable offers explicit Use Copied Screenshot. Read the known image with that button. |
| MSIX | Repeat with no supported OCR language, then with a blank image and a working language | Missing recognition and no text give different messages. |
| Both | Copy unrelated text and an unrelated image during the request | Neither becomes an automatic search. Ibis never restores or overwrites the newer copy. |
| Both | Open an invented PDF, render a page and request recognition | Both work. Without a recognizer for the language, rendering still works and recognition says it is unavailable. |

Verify the staged citation, locator and query after each cancellation or failure.
Check that the blank-image notice is announced. Ibis reads the clipboard
for **Use Copied Screenshot** only on request. Windows controls its snipping
and clipboard history settings.

## My Library and documents

Run the Home journey against a staged build on an unlocked Windows desktop.

```powershell
python -B native/windows/qualification/check-home.py "$bundle/IbisPicker.exe"
```

It uses an isolated profile and invented references and documents. It checks
offline creation, a note edit, citation copy, search, refresh, a named search,
Trash and Restore, and selection after narrow Back and after visiting a
document. It checks a recent manuscript and its citation report after a prose
edit, then restarts Ibis and reopens the restored reference and its notes.

For the delayed file-provider check, use invented files and a provider that
delays returning StorageItems. Drop a bibliography into My Library, then switch
to Documents or Cited while the provider is pending. When the drop finishes,
return to My Library and verify that the imported references are searchable and
the unrelated document did not open. Repeat with a cancelled provider and
verify that no reference or recent document was added.
