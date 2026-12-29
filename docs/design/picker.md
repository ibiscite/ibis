# Picker

Search, results, the citation and actions share one engine screen
(`PickerScreen`). It gives each app the body, the citation, what Return does,
whether the action row shows, and the one message with its place, all revised
together. The parts and their order are in [Layout](layout.md#picker).
[Delivery](delivery.md) covers what happens after Return, and
[Citation details, Peek and Preview](inspector-and-reader.md) what opens beside
the list.

Each press of Return, Paste or Copy, including a copy from a row menu, has a fixed identity that the picker checks alongside the clipboard’s change count just before writing. Escape, leaving for another app, a new summon, opening the format list or losing the editor retires it before any work is queued, while typing, moving between the picker’s own windows and handing focus back for delivery leave it valid.

## Search bar

- Search takes the keyboard on open. Text typed while Ibis opens is kept.
- While Search is empty, Choose Library sits at its trailing end. Commands and the field’s menu offer clipboard and screen search. The chooser goes once typing starts, so Search never changes width. The Clear button leaves the draft alone.
- Finished filters such as `author:`, `year:`, `type:`, `in:` and `#` show under Search as chips in words: `y:>2018` reads "since 2019". Pressing one takes it away. `in:`, `#` and `lib:` offer completions from the library. Tab reaches a choice and Return inserts it; on Windows and GNOME the arrow keys move between them. Until then Return still cites. The syntax is in [the command line guide](../cli.md#commands).
- **Search from Screen** reads a drawn box on this device and puts the title or DOI in the search. It picks the likeliest title: lines that continue one another count as one, and the most title-like run wins over labels such as "Notes:". Colons on screen are dropped, so they never read as search syntax. On the Mac, Ibis hides its windows while you draw; without Screen Recording access, take a screenshot to the clipboard and choose **Use Copied Screenshot**. On Linux, the screenshot portal takes the whole screen, the person drags over the text, and Ibis deletes the portal's file. Escape cancels.
- **Selected words start the search** on the Mac: a short selection in an app that can receive a paste opens as the search, all selected, so typing replaces it. It replaces an older search, never the citation ([delivery](delivery.md#copying-and-pasting)).
- **Opened on a citation** of the document, the picker shows it on the shelf. A match takes the place of its only paper, in the citation line too, and Return writes that. A line above the new citation shows the one it replaces: "(Vale, 2021) becomes". The new paper keeps the writer's words on both sides and the form, not the page. A paper the search names, or gives a page, stays beside the others. Adding keeps both. A citation of several papers gets the match beside them. When Ibis can't read the citation, it says so and cites as usual. Return writes only the citation the picker was opened on: when it changed, or several are alike and the document's citations changed, nothing is written. Another paper never goes under wording that a person changed by hand or that holds a tracked change; Ibis says so instead.
- **In LaTeX, Markdown and Typst** the same works for a citation in the line of the cursor, where the app lets Ibis read and select text. Ibis takes it up only if it would write the same characters again, or the same LaTeX page (`[3]` becomes `[p.~3]`), and every key is one reference of the library. The new citation keeps the command. Just before the paste the app selects the old text and looks at it once more. If it changed, nothing is written. Ibis keeps nothing else of the line.
- With Search empty, **Check Document** names a supported document when the app can identify it. Otherwise it opens a file chooser. Cancelling returns to the picker. Practice and requests from an editor leave this control out.

## Results

With Search empty, the footer can show how many entries need checking. **Check Library** beside the count opens the report. Closing the Library returns to the same citation, including its references, order and locators. The count is also in Library and Choose Library. With no citation in progress, the day’s tip can use that space when there is no count. Both yield to other notices and disappear on typing. The rows stay put.

**Show tips** in Settings turns tips off. Ibis chooses at most one unused tip each day. Dismissing it, using the feature or seeing it three times retires it. Search and formats still report incomplete results, problems with the chosen work and delivery failures.

- **Rows.** Two steady lines show the title, then people, year and venue. The engine orders the parts and protects the year. Cut the venue first. Match evidence replaces it in upright secondary text. The tooltip and screen readers get every name, the kind and the citation key. The type icon stays in place through hover and selection; a reference in the citation shows a check. Settings › Citing › Result Details chooses which parts show.
- **Row size** has three steps in Settings. It changes the rows only, and all rows of a size are equally high. Small is one line: the title with who and the year. Medium, the default, is the two lines above. Large adds the first sentence of the abstract, or the sentence the reference was found by.
- **One record summary.** Rows, `ibis search`, `ibis show` and agents read a record's title, authors, year and container from one engine summary. Display and spoken titles omit formatting tags. Formatted citations retain the source italics. The year is the date's year, else the source's own date text ("circa spring 1890s").
- **Why it matched** shows when it helps: "Spelling match" or the field that matched. A match in the title or authors needs no reason. A paper with only some of the words says which: "Missing “2019”", then "Matches “moss”, “tides”". The missing words show in every row size. A plural, another form, a likely misspelling and words in the abstract, notes or PDF count as matched. Filters are never listed.
- **Found by what it says.** When the words are in the abstract, a note, a highlight or the PDF, the sentence that has them leads the row with the words marked, and where it stands ("Highlight, p. 12") takes the place of the reason. The title follows. Words that stand far apart in a PDF show no sentence, because nothing says they belong together.
- **A page is never asked for.** A citation without one is complete. A page Ibis knows, typed or from the highlight the paper was found by, stands in the citation. "Add page" shows in the citation line, where the style writes its page, only when a page is likely wanted: four or more searched words stand together in the paper's PDF or a highlight, or at least half of the works last cited in this document have pages. A setting offers it always. Otherwise the page is one key away, with Option/Alt and Return. Pressing the words opens the page field. They are never delivered, and a style that leaves pages out shows none.
- **Closest passages** follows all reference matches and precedes commands. Suggestions arrive without moving the highlight. “Similar, not exact” and “near page 12” invite the person to check the PDF. Return waits for a choice and never adds that page to the citation.
- **Marks.** A retraction, correction, expression of concern or dead link shows a mark on the row.
- **Hover** only tints a row and shows its buttons. Add and Peek also appear on selection or focus, with space reserved throughout. A click highlights, so reaching across rows never changes what is copied. Double-click delivers what the citation shows, when that is on in Settings.
- **List scrolling.** Only the keyboard scrolls the highlight into view, and only as far as needed to show the whole row. Hover never scrolls. A clicked result stays under the pointer.
- **Typing keeps the picker still.** Rows, headings and the citation stay until the next reply. A click on a row from an earlier query does nothing.
- **Empty search** offers up to five whole citations made in this document, newest first, under **Cited in this document**. Return cites the marked one again. Its page can be changed first. The row, preview and Return use the current format and citation language. Changing the language cancels a Return pressed on the previous screen. Below the citation are the first work’s title and how long ago it was cited.
- **Citation history** needs a document identity for a whole repeat. On the Mac this follows the path, so renaming a file starts a new list and reusing a path can bring the old list back. When selected or recognised text supplied the search, Ibis delivers the citation but remembers it only if it has no page, prefix, suffix or other detail. This includes details typed by hand. Clearing the search starts a fresh one.
- **The same work** must still be in the library. A fingerprint checks the DOI, authors and year. Without a DOI or authors it checks the title too. A corrected title with the same DOI, authors and year is fine. One uncertain work or a page outside the recorded range rules out the whole repeat. Reopen Last keeps its usual check.
- **Clearing or turning off citation history** withdraws repeats and prepared deliveries in open pickers too. Dismissing a picker keeps a draft with a repeat like any other draft. Clearing removes the remembered entries and their undo and redo positions, leaving the other papers in place. If removal fails, Ibis reports it and retries until a clear succeeds, even in another running copy. The switch stays off. Search learning has its own switch and clearing action.
- **A document without repeats, or an app that gives no document identity,** starts with **Cited here recently**, then **Recently added**, up to twelve in all. So does an empty search once the citation holds something. The first eligible paper is selected. With no library, choose one or try the sample. An empty library offers a first reference and a library choice. With no suggestions, try an author, title or DOI.
- **No full match.** If a filter hides the results, the picker names it first, counts what it hides and offers to search again without it. Return accepts that offer. No filter comes off by itself.
- **Most of the words.** When a paper has two or more of the words typed, a year included, up to four of the closest papers are listed together, those with the most words first whatever the sort.
- **By word.** Otherwise the first two words that find papers each get a heading, such as **Only lanterns** with **See all 12** or **1 paper** at the other end. Press the heading to search for that word alone. Show two papers under the first and one under the second, or one and two if the first has only one. A single group shows up to four. Mark the matching word in heavier type. The rows use the chosen size and the window keeps its frame.
- **Choosing a result.** These suggestions stand in for the results of ordinary searches. A likely spelling stays available with its label. Neither suggestion is chosen for you. The marked row below them offers to look online for what you typed. With no suggestions, it stands beside Add Reference in the list. Arrows move to a paper and the footer shows its citation and destination. Return cites that choice. An existing citation stays available when the next search finds nothing.
- **Look Online.** The footer shows exactly the words that will leave, and to which service. Local tags, keys and collections stay here. Text from another app and Add Reference wait for the disclosure and a press too. An identifier such as a DOI goes at once. When online actions are off, Ibis asks for consent. Where lookup is unavailable there is no online row. A search by words shows up to five works as ordinary rows, best first, under “Found online. Choose the one you mean.” Return or a double click chooses one, and only then can it be saved or cited; Cancel goes back to the others.
- **A new paper.** A pasted DOI, link or PDF that isn't in the library shows at once what will be written and where: the open `.bib` file, or Zotero. Return saves it and cites it exactly as the citation shows. Save Reference only saves, and Cancel goes back to the result. If the file or the citation changed meanwhile, the new one is shown first and the next Return decides. The next opening offers Undo Addition.
- **Dragging.** Drag a row to drop that reference in the app's format, or drag the citation to drop all of it: the same plain and rich text that Return delivers. A refused citation cannot be dragged. On the Mac a row's paperclip drags its PDF.
- **Sorting** by relevance, year (newest first) or date added is in Commands.

### Rows by reference type

| Type | Byline after the people | Date |
| --- | --- | --- |
| Journal article | Journal volume(issue) | Year |
| Web page | Site and host, in place of people | Publication date, else "read" and the access date |
| Everything else | The book, publisher or other container | Year |

A missing part is left out. The Mac adds the kind for a dataset or software.

## Search rules

Built in `ibis-core`, so every client shares them.

- Words match in any order. Case, accents and letter variants fold (`mueller` finds Müller), and "et al." is ignored. Every word must match.
- A word matches whole, then from its start, then inside a word. One or two letters match only a word's start. One typo is forgiven in words of five or more letters. Numbers, years, identifiers and tags are never guessed.
- `a:` people, `t:` title, `j:` journal, `k:` key, `#` tag, `y:` year or range, `type:`, `in:` collection, `has:`, `lib:` library, `sort:`. A closed range or a decade ("1990s") is a date without a prefix, and so are words: "since 2015", "before 2000", "between 2010 and 2015", "last 5 years"; a title that says the same words matches too. Quotes keep a phrase.
- An exact key comes first, then an exact title, then matches as typed, then typos, then notes, abstracts and attachment text. **Learn from what I cite** orders equally good matches by your own citations.
- **Pasted lists** of keys, citations or identifiers stay in paste order, up to 1,000 entries, and name the ones Ibis could not find. References separated by `;` add several at once.
- **Typed with the search**: a signal before the words ("see", "cf.") and a locator after them ("vale 417", "vale ch 2", "vale pp. 417-419") become the reference's prefix and locator when it is added. `ibis search --shorthand` and the MCP search read the same.
- **A title keeps its own words.** "See You Later 22" is page 22 with no signal, and "Room p53, 22" is page 22 of "Room p53".

## Building a citation

- ⇧↩ adds the highlighted reference, or every reference a finished search names, and clears the search for the next one. It never removes. ⌘-click adds or removes. Tab only moves. In an empty search, ⌫ removes the last one added.
- The card shows exactly what Return delivers, and a count when it holds several. It stays, in secondary ink, while a search catches up, and it survives a search with no matches.
- The citation itself says when finished text leaves out a page or year letters. A screen reader speaks the explanation. A receipt or tip can still stand in the notice line. Live Word citations use the document’s numbering and year letters.
- One Return cites what was marked on screen when it was pressed, even while the preview is being prepared. A Return that beats the search shows the match first, and the next one cites it. When the last letters didn't change the match, it is cited at once. If Return beats the explanation, the receipt gives it in the same words, once.
- **Keep My Order** turns on when a person moves a reference in a style that sorts, and is in Commands. Keys always keep the order. `ibis cite --keep-order` matches.
- Undo and Redo step through changes to the citation.

## Commands and formats

- **Commands**, ⌘K, open one searchable list in the same window: every action, grouped by its job, with its key, and what acts on the highlighted reference first. It is found by its name or a common word for it ("preferences" finds Settings). `open at page 42` there opens a PDF at that page.
- Search answers with commands too: up to three whose name or common word is typed stand below the references. A command is highlighted only when the person moves to it or no reference fits, so Return on a word from a title cites the paper. What acts on one reference is left to the list above. A setting turns this off.
- **Format** turns Search into the format search. The highlighted format shows the current citation, or the highlighted reference when the draft is empty. Filtering keeps the selected format while it still matches. Escape restores the search as it was.
- A right click or Shift+F10 opens a reference's own actions: copy it in several forms, open its link or PDF, or show it in its library.
- **Read** beside a saved web page, EPUB, Word (.docx), OpenDocument text or plain text file in **Attachments…** shows its words in a reading view, in parts of up to 32 KiB. The view is plain text and loads nothing from the web. The file is read once when the view opens, so its parts never mix two versions, and the words are forgotten when it closes. **Open Original** opens the file itself in its own app. A file outside the library’s folders needs the same setting as other reading. PDFs keep using the Reader.
- **Highlights** in a local Zotero reference’s menu shows its saved highlights and underlines across attachments, with page labels and comments when present. If Zotero can’t be read, the sheet says so. Closing it leaves the search and citation alone.
- **Open source** names its target: "Open thesis.bib", "Open Zotero". Ibis never reveals Zotero's data folder.

## Keys

The four Enter keys mean the same everywhere in Ibis: Enter cites, Shift+Enter
adds and keeps going, ⌘/Ctrl+Enter opens the paper, and ⌥/Alt+Enter cites
differently. In the citation details, ⌥/Alt+Enter goes back to Search.

`contract/picker_commands.rs` holds every command and its default keys. All of
them can be changed in Settings › Shortcuts, and no default takes a key people
type with, such as Ctrl+Alt on Windows and Linux.

| Action | Mac | Windows and Linux |
| --- | --- | --- |
| Open Ibis | ⇧⌘Y | Ctrl+Shift+Y |
| Deliver the citation | ↩ | Enter |
| Add the reference and search for the next | ⇧↩ | Shift+Enter |
| Open the paper | ⌘↩ | Ctrl+Enter |
| Cite differently: page, words around it, name in the text | ⌥↩ or ⌘L | Alt+Enter or Ctrl+L |
| Copy the citation, when no text is selected | ⌘C | Ctrl+C |
| Copy the bibliography entry | ⇧⌘C | Ctrl+Shift+C |
| Deliver a visible row | ⌘1 to ⌘9 | Alt+1 to Alt+9 |
| Peek | ⌘Y | Alt+P (F9 on Linux) |
| Add a reference to the library | ⌘N | Ctrl+N |
| Ibis window | ⇧⌘L | Ctrl+Shift+L |
| Format | ⇧⌘F | Ctrl+Shift+F |
| Commands | ⌘K | Ctrl+K |
| Reopen the last citation | ⌘E | Ctrl+E |
| Undo, Redo | ⌘Z, ⇧⌘Z | Ctrl+Z, Ctrl+Y (Ctrl+Shift+Z on Linux) |
| Search from Screen | ⇧⌘S | Ctrl+Shift+S |
| Choose a library | ⇧⌘O | Ctrl+Shift+O |
| Reload the library | ⌘R | Ctrl+R or F5 |
| Keyboard guide | ⌘/ | Ctrl+/ (Ctrl+? on Linux) |
| Settings | ⌘, | Ctrl+, |

- Holding ⌘ or Alt alone for half a second shows the numbers of the first nine rows wholly in view.
- Escape steps back one layer at a time ([order](../patterns.md#rules)).
- Typing always goes to Search, except in a field or a PDF. An input method's confirming Return never delivers.

## Window behaviour

- **Moving** (Mac): drag the header to remember a position for that display. Beside a line a move holds only until the picker closes. **Reset Picker Position** in Commands forgets it. If the saved place no longer fits, or its display is gone, the picker centres. Settings › General can open it in a corner instead.
- **Clicking away or Escape** hides Ibis and keeps the draft for ten minutes: the references, their details and order, and a one-time format. A delivery or **Start Over**, in Commands and the citation’s own menu, clears it, and Undo brings back what Start Over cleared. A citation of several references says how many on the button, so one kept from before is never inserted unseen. The stay-open cases are in [the shared rules](../patterns.md#rules).
- **Keep Window Open** in Commands keeps the picker beside the document. It returns after a delivery without taking the keyboard, and a pin shows in the action row.
- **Dropping a file** (Mac): a library file opens as the library, and a PDF is looked up.
- Ibis never opens by itself, and hidden Ibis does no polling.
- Windows copies instead of typing into apps run as administrator. Other limits are in [compatibility](../compatibility.md#platforms-tested-and-targeted).

## Where it opens

The engine decides the opening frame through `picker/place`. With **Sentence** selected, the picker opens 8 points below the writing line, or 8 points above when only that side fits. It stays centred on the document near the caret. If neither side fits, the picker shortens on the roomier side or opens beside the line. The whole window, including the paper pane, stays in the free area and clear of the line.

The Mac asks for the line only for **Sentence**. It asks for positions alone. When the app cannot give a line, the search row opens a quarter of the way down the display. Settings also offers the centre, a side and the corners. On Wayland the compositor decides.

## Native macOS app

- Search, titles, card words and hints share one text column. The search mark, row and card symbols and the citation's beak share one icon column. Clear, row actions and dismiss buttons share a trailing column. Text Size scales all of them together.
- Scarlet quotes lead the two-line citation on the same quiet system fill as state cards, right above the action row, so a message that leaves never moves it. Click it, press ⌥↩ or ⌘I, or Tab to it and press Return, to open the [citation details](inspector-and-reader.md#citation-details) in the middle. The disclosure says Edit, the locator or the number of works. Most citations carry no page. Where one is likely wanted, as for a paper found by its words, **add page** stands in the citation where it will be. It opens one small field: Return keeps the page, Escape does not. It is never part of what is delivered. Choose a work to edit its page first. Back or Escape restores the results and selection while the citation stays put.
- The format list sits beside its sample at the same picker width, one line per format, ending on a whole line.
- The keyboard guide has two columns, cut only between groups. It scrolls within the picker.
- The window is one sheet of Liquid Glass with a frosted layer inside, so small text stays readable over a picture. **Reduce Transparency** makes it solid and **Increase Contrast** adds an edge.
- Every list of references stands under one heading line, which also holds the count and how the search was read. The first row therefore keeps its place from opening to results, and a standard window ends on a whole row.
- Standard opens 640 by 432 pt, whatever it shows, and keeps a 16 pt margin on the display. A short display takes room from the list first. **Larger Picker** in Commands lasts until the picker hides.
- Peek is the window's right half, 380 pt wide and wider with larger text, its buttons on one line with the picker's. On a small display the list gives up to 80 pt of its width for it. Where even that is not enough, it lies over the results, never over the citation or its buttons. Peek follows the highlighted result or the reference just added. Search keeps focus. Title, people, year and venue precede the matching sentence. A note, abstract or highlight uses the words and source in `PickerPeek.sentence`. A PDF uses the sentence from the opened page, or shows the page when there is no sentence. **Open PDF** opens the paper beside the text being written: in the room its window leaves, otherwise over the side the caret is not on. Without a PDF, Peek shows the abstract, publication details and identifiers. The menu holds the key, citation, bibliography, key origin and history.

## Native Linux app

The results list takes the room between Search and the action row, so neither
moves while the person types. The window can be resized while the
arrow keys move the selection.

## Review scenarios

The [review list](../../fixtures/review-scenarios.json) defines the states to
compare on every system, the shared format, and one
[invented library](../../native/macos/Review.csljson). Resolve `fixture` from the
repository root and drive the `scenarios` in order. An `add` list gives the
searches to confirm before the final query. A `queries` list gives successive
searches in one opening. `formatQuery` and `actionQuery` go to their own search
fields.

On the Mac, `bash scripts/native-macos.sh shots` captures them in light and dark.
`--only STATE` selects one and `--all` adds the extra Mac cases. The capture
measures geometry and checks text contrast.
