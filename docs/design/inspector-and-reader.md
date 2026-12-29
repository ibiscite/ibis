# Citation details, Peek and Preview

What opens beside the list ([the model](../design.md#the-model)).

## Citation details

Details belong to this citation and are forgotten after delivery: the locator,
text before, text after and **Show as** (parenthetical, in the sentence, author
only, year only and so on).

The citation card opens in place. The citation stays on top, its references sit
below as rows, and the open one has its editor beneath it. One reference opens
with its fields visible. Arrows reach each reference, Return opens it, Delete
removes it, and moving one changes the order (⌥← and ⌥→ on the Mac). **Page**
(⌘L or Ctrl+L) goes straight to the locator. Undo stays available. A reference
shows only its own warnings.

## Peek

Peek shows the highlighted reference in full: title, authors, venue, year and
key, the citation and bibliography entry, and a PDF page when there is one. On the
Mac, with citation history on, it also says where the reference was last cited. It follows the highlight
and leaves typing with Search. On the Mac it is the right half of the picker's own window, as
tall as the list; it sits beside the picker on Windows and inside the frame on GNOME. It hides while the format list or citation details
are open. Settings › Citing can keep it open with the picker on the Mac and
Windows.

A reference found by what it says is shown by that sentence alone, with where it
stands. It answers one thing: is this the right passage? The page is one press away.

### PDF in Peek

Search keeps the keyboard. When a search found a passage, Peek shows just the
matched sentence and its location in place of the sheet. Otherwise it can show
a page. **Open PDF** opens the independent window at that exact place. Further
changes of highlight stay in Peek. Both views ask the engine for the formatted
citation and its action. Tab reaches **Open PDF** and the citation button.
Peek has no Page field. When a printed number is missing it shows the same
prompt that citing would give. One press opens the window to enter it.

## Preview

The writer checks the words on the paper, verifies the source and citation,
then returns to writing. Each PDF has its own window and a separate process
draws its pages. Opening the same PDF again keeps the window's size. On the
Mac it can open beside the writing with the sidebar closed.

- **Navigation.** The title and byline identify the reference. A quiet **1 of 3**
  opens **Go to Page** and is read as “PDF page 1 of 3”. A single sheet omits
  this control. Go to Page also explains printed labels, repeated numbers and
  corrections. Long author lists shorten before the year. A physical sheet
  number never supplies a missing printed number.
- **Contents.** Authored bookmarks stay intact. For guessed contents, a first
  line repeated in the same position and type size on most sampled pages,
  or most pages on one side of a book, appears once. A short alternating
  sequence needs matching heads on both sides and separate headings below.
  A chapter with the same name at a different height or size remains.
  Empty contents fall back to Pages. Matches appears during a search, with
  a page label on each snippet.
- **Paper.** A page fits its window up to 850 points wide and fits again after
  resizing until manually zoomed. On the Mac the surround uses the window
  background, with 16 points around and between sheets. The sidebar retains
  its 150, 210 and 350 point minimum, preferred and maximum widths. It folds
  below 650 points of window width.
- **Citation.** The footer uses one row when the page area fits a readable
  citation and the controls at the current text size. Otherwise it uses two.
  The quotation action has space even before selection. On the Mac the minimum
  heights are 52 and 68 points. The result comes first, then space for a secondary action, then
  **Page** and the prominent **Copy Citation**, or **Cite** when a picker is open. A loose
  PDF offers **Cite**, which continues after linking, and **Link to Reference**
  for linking alone. The Mac citation opens as selectable text.
- **Review before delivery.** The engine formats the proposed copy or the
  picker's draft with this reference added. It checks the proposal again at
  delivery. If it changed, review the new result and press again. Adding goes
  back to the picker. Copying leaves the window available.
- **Page** holds the printed number or the selected pages. Type a correction,
  a Roman numeral or a range. Clearing Page gives a complete citation without
  a locator. When a passage could not be found, typing the suggested number
  again confirms it. Refreshing the window cannot confirm it. An explicit
  correction can be remembered locally for that PDF.
  Counting from it can help navigation. Only a known or confirmed number can
  supply a citation. A quotation needs a page.
- **Selection.** The paper gets the keyboard on an ordinary open. Return on
  the paper or in Page cites once. On the Mac ⌘↩ does nothing. ⌘C copies the
  words. **Copy Quotation** copies the selected words with their own source's
  citation, even while adding to a group. If a selection crosses a page Ibis
  can’t read, Ibis names the page and refuses the selection. Choose text on
  one side of that page before copying, citing or sharing.
  Without a selection the same space
  can offer **Cite Through This Page** (⌥↩), starting at the last citation.
  Both commands remain in the actions menu.
- **Passages.** The window marks the matched words in place. A separate
  passage is only needed when the words cannot be marked. A page typed in
  Search comes first. A page already cited is kept if it has the words.
  Several possible pages or an incomplete search get a notice. If the words
  cannot be located, check the page before citing.
- **Comparison Note.** Select a passage and choose **Start Comparison Note**.
  In another PDF, select a passage and choose **Add to Comparison Note**.
  Each time, the whole list is copied as Markdown: the words of each passage
  with its key and page. Paste it into the note. The Obsidian plugin opens
  each citation at its page. Ibis keeps the list only while it is running.
- **Two Languages.** Select a passage and choose **Use as Original**. Keep
  that selection open. In another PDF, select the corresponding words and
  choose **Compare Translation with Original**. Each passage shows its
  source and its own page numbers. Choose **Show Original** or **Show
  Translation** to return to the passage. Changing the original selection
  or closing its window clears the pairing. Ibis keeps it only for this
  session and does not translate the text.
- **Highlights are read only.** Preview shows what was marked in Zotero in this PDF, and not in the reference's other PDFs. A highlight whose place on the page isn't known is never drawn on a guess. When Zotero can't answer, the PDF opens without them.
- **Go to a page** (⌥⌘G on the Mac, Ctrl+G on Windows, Ctrl+L on Linux) reads a printed number. With no such page it says so and offers the PDF page with that number as a named choice. It never jumps silently.
- **Find** (⌘F, Ctrl+F) shows a count and moves with ⌘G and ⇧⌘G on the Mac, F3 and Shift+F3 on Windows, Ctrl+G and Ctrl+Shift+G on Linux. To find a quotation in a new edition, open that PDF and put the original words in double quotation marks in Find. Matches shows each occurrence with its page, nearby text and an Exact or Approximate label. Choose one to inspect it. A quotation across a page break shows both PDF page numbers and opens at its first words. A search leaves the original citation alone. A page without text says it is an image, never "no matches". **Page Text** shows a page's words to read and copy, recognised ones too.
- **Zoom** has Fit Width and Actual Size; ⌘+, ⌘− and ⌘0 (Ctrl elsewhere). The sidebar shows contents, thumbnails with their printed numbers and, when the reference has any, its highlights.
- Share, Print and Save As use the system's own dialogs.
- The paper keeps its own colours in dark mode, and pages never mirror in right-to-left languages.

When a PDF cannot open, the window says why in one sentence and offers one fix:
no PDF, a file that is missing or not on this computer, a password, damage, a file
too large, or one that took too long. A single page that fails says so and the
rest stay.

### Where each part of the window went

| Part | Where it is now |
| --- | --- |
| Corners, traffic lights and title bar | Native window, with the unified Mac toolbar |
| Sidebar button and divider | Split view, with the existing widths |
| Back and forward chevrons and surround | Navigation group, disabled at the ends of history |
| Reference title | Window title |
| Author and year | Secondary byline |
| Find magnifier | Toolbar |
| Zoom magnifier and disclosure | Zoom menu, in Actions at narrow Mac widths |
| Ellipsis and disclosure | Actions, including Go to Page |
| Contents, Pages, Matches and selected segment | Leading segmented control or native menu on the Mac, Matches during search |
| Inferred heading | Quiet “Contents found from headings” at the foot of guessed contents |
| Repeated Tidal Notebook title | One destination for the running head |
| Measuring the shoreline, The edge of the harbour, The last marker | Three separate chapter destinations |
| Sidebar background, selection and empty space | Plain Mac rows over sidebar material with native selection |
| Thumbnails, placeholders, page labels and snippets | Pages and Matches, snippets now include the page |
| Paper, title, byline, rule, heading, sentences and margins | Original rendered sheet, independent of library metadata |
| Black gutter and sheet edge | System window surround and sheet separator |
| Scroll track and thumb | System scrolling |
| Passage, search marks, selection and Zotero marks | Marks on the page, separate text when marking fails |
| Find field, progress, count, previous, next and close | Find bar |
| Bottom strip | Citation footer under the paper |
| Printed number and physical count | Formatted citation below, position above, details in Go to Page |
| Number field and border | Visible Page field |
| Copy Citation, or Cite with a picker | Prominent primary button |
| Range link, Link to Reference and status | Contextual actions and feedback, with Copy Quotation for selected words |
| Go to Page field, button, explanation and choices | Mac popover or native page prompt |
| Loading, failure, recovery and failed sheet | Local progress, opening recovery and per-sheet errors |

No command was removed. GNOME keeps Copy, Cite Selection and Share beside
a selection as well as in the actions and context menus. The reader announces
the settled page, search result, selection, citation and outcome. Returning
to an unchanged window leaves the citation quiet.
