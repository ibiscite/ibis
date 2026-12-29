# Release test: from scratch, as a new user

Run this on each system before a release: macOS 27, Windows 11 and Ubuntu
26.04 (GNOME 50, Wayland). Use a clean user account or a fresh test profile,
the invented test library, and test copies of Zotero, Better BibTeX, Word,
LibreOffice and Obsidian. Never use the maintainer's own library or documents.

Write down for each step: pass, fail, or not run, with a screenshot of anything
that looks wrong. Note the build (version and commit) at the top.

A step passes only when the result is visible in the target app (the text
landed, the field updated, the file changed), not when Ibis says it did.

Don't run the developer test suites (such as `scripts/native-macos.sh test`)
while the installed app is open. They share the picker, and cites fall back to
"Copied".

## 1. Install and first run

1. Download the Nightly from the release page. On Mac open Ibis on the
   mounted disk image. On Windows open `Ibis-Windows-x64.exe`. On Ubuntu
   make `Ibis-Linux-x64.run` executable and run it. Check the system-managed
   .deb separately.
2. Open Ibis. Mac only: follow [first-run.md](first-run.md) for the one-time
   "Not Opened" prompt. Time from download to Welcome: under 2 minutes.
3. With a fresh test profile, check that Welcome chooses no library by
   itself, and that practice works without one.
   Opening or closing the guide must not request access or start login.
   Check both themes, larger text, a narrow window, reduced motion and
   keyboard navigation. Keep the bottom controls reachable.
   - Choose a writing app immediately. With a screen reader, practice
     “Shannon” and “Turing 433”. Each citation should be announced once
     in its sentence. Check the clipboard, history, library and draft
     stay unchanged. Change the style and check the whole example page.
   - Cancel the library chooser. Close and reopen Welcome from Help.
     Check that it returns to the same place. Choose Not Now.
   - On Ready, compare the shortcut and login choice with the OS.
     On Mac, use a disposable account and a signed build outside test
     mode for system prompts. Check full and limited access, denial
     and copy only. On a fresh install, leave automatic paste on and
     check for one request after Done. Repeat with paste off and expect
     no request. On GNOME with paste off, check the Ctrl+V hint.
   - Replay from Help. Skip the story and finish again. Check for no
     new request or setting change. On another fresh profile, skip
     practice and check that the first three picker openings show the
     citation shortcuts until typing starts. After completed practice,
     those reminders should stay hidden.
4. Deny shortcut, login, screen and paste access when explicitly requested.
   Verify the effective state and a usable fallback. On Mac open Accessibility
   in System Settings, return without granting, then grant and return. Check
   that the row refreshes and no helper window remains.

## 2. Cite in each place you write

For each target, open a new document, press the shortcut, search, press
Return, and check that exactly one citation landed at the cursor. With
**Restore the clipboard after pasting** on, copy a unique line of invented
plain text before summoning Ibis and check it returns a second after the paste.
Copy something new during that second and check the new copy stays, even
when it matches the citation. Turn restoration off or make the automatic
paste fall back to Copy and check Ctrl+V still pastes the citation.

On Ubuntu, run the restoration checks in a local X11 session with Text Editor.
Also try an unresponsive clipboard owner and a copy offering private or rich
formats. The citation must still paste and stay available. If the reader exits
before receiving the citation, check that Ctrl+V still works in a new window.
On Wayland and XWayland the switch is absent and the citation stays on the
clipboard.

| Target | Mac | Windows | Ubuntu |
| --- | --- | --- | --- |
| Plain text editor (TextEdit, Notepad, Text Editor) | | | |
| LaTeX editor (TeXShop or VS Code with a .tex file) | | | |
| Word (live field, see section 3) | | | n/a |
| LibreOffice Writer | | | |
| Google Docs sidebar, by its [try list](../plugins/google-docs/README.md#try-it-in-a-real-document) | | | |
| Obsidian (test vault, Ibis plugin on) | | | |
| LyX with its server pipe on (real citation inset) | | | |
| Browser text box (Google Docs or an issue form) | | | |
| Terminal (copies instead of pasting) | | | |

Then, on each system:

- Two references in one citation (Shift+Return adds, Return inserts).
- On Ubuntu, the format follows the app in front: Pandoc keys in VS Code or
  Obsidian, BibLaTeX keys in TeXstudio, formatted text in LibreOffice.
- A page locator (`p. 12`) and a prefix.
- Change the format inline; the next citation keeps the new format.
- Cmd/Ctrl+E reopens the last citation for editing.
- Escape with text clears the search; Escape again hides the picker.
- Peek (preview beside the picker) shows the reference; open its PDF at the page.
- Paste an identifier (DOI, arXiv id, ISBN): Ibis looks it up, shows the
  record with Save or Cancel, and after Save the reference is in the library.
- Paste a whole reference copied from a paper's reference list (with and
  without a DOI): Ibis offers that one work, or says it found nothing; it
  never offers a different paper.
- Read text from screen: pick an area with a reference in it; the likeliest
  title is searched.
- The suggestion row: select two items in Zotero, open the picker; "Cite
  Selection" shows at the top and Return cites both. Typing hides it.
- Type at once after opening the picker: the text replaces the last search. On Windows, choose
  a word with a Japanese IME: its Up, Down, Return and Escape never reach the results.
- From the tray or menu bar, copy a recent citation, then Undo an earlier one: the newer one
  stays as it is.

## 3. Word (Mac and Windows)

1. Settings > Editors > Word > Set Up Word. Confirm the system security prompt. The row
   says Ready.
2. Open Word. Click Ibis on the Home tab (or the References tab). If it is not
   there, open it once from Add-ins > Developer Add-ins.
3. Cite tab: search, Return inserts a live field. Shift+Return between two searches
   makes one citation of both. A Zotero highlight from the last 10 minutes
   shows as a card; with an empty search, Return cites it. Two words of an older
   highlight find its paper, and the citation has the page the PDF shows.
4. Document tab: the count matches the citations. Insert Bibliography, then
   the button reads Go to Bibliography and goes there.
5. Document Preferences: change the style; every citation and the bibliography
   restyle. With Track Changes on, this is not tracked and Ibis says so, and
   tracking stays on. A citation inserted meanwhile, or one whose page or
   source changed, can be rejected, also after a change to a note style and
   back.
6. Edit a citation's text by hand, Refresh: Ibis keeps or offers to restore it.
7. Save the .docx, open it on a computer with Zotero's Word plugin: Zotero
   reads and refreshes the citations.
8. Unlink Citations asks first and leaves plain text.
9. End the pane server's process while Ibis runs: Settings > Editors > Word starts it
   again or shows Stopped, and Restart fixes it without a security prompt.
10. PowerPoint and Excel: the pane inserts plain-text citations.
11. With Track Changes on, in the text and in a note: change a citation's source and page,
    restore an edited one, and leave an entry out of the bibliography. Accept some, reject
    others, then Refresh: each citation is there once and right.
12. Click in the pane straight after typing: the first click counts. Undo takes back a
    citation, and the bibliography with its heading and indents.

## 4. Zotero and Better BibTeX

With the test Zotero profile:

- Zotero open, Better BibTeX on: citation keys are Better BibTeX's.
- Better BibTeX off: Ibis still cites, and explains what it is missing.
- Zotero closed: Ibis works from the last read library.
- A group library and a library of 5,000 or more items: search stays instant.
- Change a key in Better BibTeX: the next search shows the new key.
- Add an item in Zotero: it shows in Ibis within a few seconds.
- Over Zotero, Return copies the citation, because Zotero has nowhere to paste
  it, and says so. Cmd or Ctrl+Return opens the PDF or shows the item.

## 5. Ibis window and library tools

- Home lists the open document's citations; Cited, Inbox and Share sections fill.
- Check Library on a .bib with problems: Review Changes shows before and
  after; Apply changes the file; Undo restores it exactly (compare the file).
- Tidy File: same review, Apply and Undo.
- A missing citation in a document: Ibis suggests matches, and the finding's
  Add to refs.bib button adds one under the cited key; the document is checked
  again and the finding is gone. Undo brings it back.
- A typo key in a Markdown or LaTeX manuscript: the finding shows the line
  before and after and Use the right key; the file changes only on that line,
  and Undo restores it byte for byte.
- Export: BibTeX, biblatex, RIS and CSL-JSON open in their usual tools.
- Open a cited page in an invented PDF whose printed page numbers differ from its page
  count. Select text and cite it: the citation has the printed page. Try a scan and a long PDF.
- Copy PDF Path, Save PDF As, Rename Attached Files and Get Free PDFs do what they say. On
  Mac, dragging a PDF out hands over a copy.
- Cloud-only PDFs (device only; CI just fakes the offline flag): put an
  invented PDF in OneDrive on Windows or iCloud Drive on the Mac, set it to
  online only (Free up space or Remove Download), and attach it to a test
  entry. Search, Peek, the PDF text index and citing must say the file is
  online only, and the file must stay cloud-only afterwards (the cloud icon
  in File Explorer or Finder is unchanged).

## 6. Settings

- Open General. Search by label, synonym, help and setting key. Use arrows
  then Enter on a folded result. Verify the actual control gets focus, even
  with similar labels on another page. Clear a search with no matches.
- Read named appearance options with the screen reader. Change density,
  text size and result details. Compare the single sample with picker results.
- Check the same editor in Welcome and Editors before setup, after cancellation
  or refusal, after handing off a file, and after restarting the editor.
  Verify readiness by citing in the real host. Check repair and removal.
- Check About shows the creator, mission, version, build and channel once.
  Compare Copy Version, follow the links and open the project licence.
  Find a notice by package, version and licence, then read its text.
- Dismiss the picker after delivery. Check for no routine desktop banner.
  With notifications disabled, locate Copy or Undo by keyboard and screen
  reader and run it. Verify a failed paste still explains how to recover.
- Refuse a settings write. The previous value returns. Reset General with
  login off and confirm system grants remain unchanged.
- Change a setting, quit and reopen: it stuck. The settings file is readable
  JSON, and an edit made in the file shows in Settings.
- Reset a row, reset a page, Reset All, and Undo within the time shown.
- Keyboard only: every row reachable with Tab, every control usable.
- Screen reader: VoiceOver, Narrator or NVDA, Orca read each row's name and state.
- On Ubuntu, a row's menu opens with the Menu key, Shift+F10 and a right-click, and Orca
  reads each action.
- Language: Settings offers none while the drafts rest. With a pseudo-language
  (`IBIS_PSEUDO_LANGUAGE`), long words still fit.

### Windows native checks

- **Dialogs**. Open a file, choose a folder and save from each owning window.
  Check modality, focus on return, filters, existing paths, no Recent entry,
  Cancel and both overwrite answers using disposable files. Repeat after
  closing and reopening the owner. Check for leaked handles and COM errors.
- **Tray**. Check Unicode labels, keyboard and pointer menus, DPI changes,
  Explorer restart, activation and shutdown. Check for duplicate icons,
  stale callbacks and leaked handles separately from the dialog run.

## 7. Command line and AI apps

- `ibis --version`, `ibis search`, `ibis cite` work from a fresh terminal.
- On Windows, Start search finds Ibis, and a separate MSIX install stays as it was.
- `ibis word status` names the certificate, trust, add-in and server apart.
- MCP: add Ibis to Claude Desktop (or another MCP client) the way Settings
  shows; the AI app can search and cite, never sees file paths, and anything
  it adds is tagged "Added by AI" with Undo.
- With two invented BibTeX records, allow one app to propose edits. Request a
  title change and a year change on different records. In AI Requests, check
  both before and after values. Apply one, decline the other and undo the
  first. Compare the file byte for byte. Repeat with a target edited outside
  Ibis before approval and check that Ibis refuses the stale request.
- On each desktop, open Settings > AI Apps with an invented BibTeX library.
  Have an app propose two different books by title only. Check that the count
  reaches two. Open Review and check that both requests appear together, each
  naming its book, destination and what Add will do. Reopen Review and check
  that the file is unchanged. Decline the second request and check that the
  first still waits and the count drops to one. With Settings
  still open, decline the other with `ibis proposals reject ID` using its ID
  from `ibis proposals list`. Review must disappear. A stale prompt must never
  add the rejected book. Restart the engine and check the count stays clear.
- Propose two more books, decline one and add the other. Check that only the
  chosen book was appended and leave it unreviewed. Reopen Settings > AI Apps. Tab to
  Review and check that the screen reader identifies the action and count.
  It must open the same review as the tray or menu bar and leave the file
  unchanged until you make a decision. Choose Remove and confirm. Check that
  the file matches its original bytes and the app reports the addition as undone.

## 8. Update

- Check the channel and Check Now in Settings > General > Updates. A system-managed
  copy names its package manager.
- Install the previous Nightly and leave automatic updates on. Check that
  Ibis waits until idle to restart and keeps settings, library choices and Word
  setup. On Mac this requires a signed Sparkle feed.

## 9. Remove

- Settings > Editors > Word > Remove takes the add-in and certificate out; Word no
  longer lists Ibis.
- Use Settings > General > More Options > Repair Ibis to restore a missing per-user launcher.
  After deleting the Obsidian plugin folder by hand, check that Repair lists
  that vault and puts the plugin back.
- Settings > General > More Options > Remove Ibis lists what it will take out, including
  the Writer add-on if installed. Check that the per-user installation, launcher
  and CLI entry are gone. Check Windows Installed apps and the user PATH.
- For a Mac bundle, move the revealed app to the Bin. For MSIX or a Debian
  package, finish in Installed apps or App Center. Nothing is left running,
  no login item stays, and the other apps are as they were.

## Result

Count passes per section and system. A release needs every step in sections
1 to 3 passing on every system, and no data loss anywhere.
