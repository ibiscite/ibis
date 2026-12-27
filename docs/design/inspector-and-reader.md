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

### PDF in Mac Peek

Search keeps the keyboard, so typing and the arrows go on while the page changes. The page is as wide
as the pane, below the details, with Zotero's highlights. When only the PDF explains the match, the
sentence with the searched words stays above the page, with its page number. A click on it, or **Open PDF**,
opens the full window at the same place. Tab goes from the picker's last button to **Open PDF** and
**Cite This Page**; Return or Space presses them and Escape goes back to Search.

## Preview

Preview is Ibis's own PDF window on all three systems, for looking at a source
and choosing its page. Each PDF has its own window. A separate process draws the
pages, never the picker or the library. Ibis never edits a PDF that belongs to
the library or Zotero. Highlights and notes are made in Zotero, and Preview only shows them. **Open in
Zotero** and **Open in…** stay one click away.

- **The page to cite.** Preview shows printed and PDF pages apart: "p. 417 · PDF page 8 of 312", or "PDF page 8 of 312 · no printed page". A PDF page number is never used as the citation page. Where the number comes from is named: the PDF's own labels, or a page the person confirmed.
- **A page fits its window, up to 850 points wide.** Wider lines are hard to read, so a larger window gives the page more room at its sides. It fits again when the window or sidebar changes, until the person zooms.
- **A search inside a PDF opens at its words.** When only the PDF explains why a reference was found, Peek and Preview open at the page with the words and mark them. A page typed in the search comes first, and a page already cited is kept if it has the words. When the words are on several pages, or not every page could be read in time, it says so. When they are not found it says that too, and **Cite** asks for the page once instead of citing the one that happens to show.
- **One Cite, with a page field.** The field beside **Cite** already holds the page's number, or the pages of the selected text, and Return in it cites. An empty field cites no page; a copied quotation needs one. On a PDF without its own numbers, a number typed for a page is that page's from then on: the pages around it count from it, and typing another corrects it. Ibis remembers it, and the page last read, on this computer. Where there is no field, as in Quick Look, a page without a number opens the reader with the field ready.
- **Choosing is explicit**, never by scrolling. **Cite** (↩) cites the page in view or the selected text, while the page and not a field or button has the keyboard. The key that opens the reader (⌘↩) does nothing in it, so pressing it twice never cites. **Cite Through This Page** (⌥↩), also offered beside the field as the pages it would cite, begins where the last citation did. Selected text can also be copied, or copied with its citation.
- **Highlights are read only.** Preview shows what was marked in Zotero in this PDF, and not in the reference's other PDFs. A highlight whose place on the page isn't known is never drawn on a guess. When Zotero can't answer, the PDF opens without them.
- **Go to a page** (⌥⌘G, Ctrl+G) reads a printed number. With no such page it says so and offers the PDF page with that number as a named choice. It never jumps silently.
- **Find** (⌘F, Ctrl+F) shows a count and moves with F3 and Shift+F3. A page without text says it is an image, never "no matches". **Page Text** shows a page's words to read and copy, recognised ones too.
- **Zoom** has Fit Width and Actual Size; ⌘+, ⌘− and ⌘0 (Ctrl elsewhere). The sidebar shows contents and thumbnails with their printed numbers.
- Share, Print and Save As use the system's own dialogs.
- The paper keeps its own colours in dark mode, and pages never mirror in right-to-left languages.

When a PDF cannot open, the window says why in one sentence and offers one fix:
no PDF, a file that is missing or not on this computer, a password, damage, a file
too large, or one that took too long. A single page that fails says so and the
rest stay.

## Planned

- **A window for evidence** ([#2116](https://github.com/ibiscite/ibis/issues/2116)): open a passage from search. A suggested passage takes you near the words. Select text in the PDF to cite its page.
- **Choosing pages by thumbnail**: a click cites that page, ⇧-click a range, ⌘-click adds or removes one.
- **A page outside the reference's own pages** is cited only after the person says so.
