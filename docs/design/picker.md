# Picker

Search, results, the citation and actions share one engine screen
(`PickerScreen`). It gives each app the body, the citation, what Return does,
whether the action row shows, and the one message with its place, all revised
together. The parts and their order are in [Layout](layout.md#picker).
[Delivery](delivery.md) covers what happens after Return, and
[Citation details, Peek and Preview](inspector-and-reader.md) what opens beside
the list.

## Search bar

- Search takes the keyboard on open. Text typed while Ibis opens is kept.
- While Search is empty, Choose Library sits at its trailing end. Commands and the field’s menu offer clipboard and screen search. The chooser goes once typing starts, so Search never changes width. The Clear button leaves the draft alone.
- Finished filters such as `author:`, `year:`, `type:`, `in:` and `#` show under Search as chips in words: `y:>2018` reads "since 2019". Pressing one takes it away. `in:`, `#` and `lib:` offer completions from the library. Tab reaches a choice and Return inserts it; on Windows and GNOME the arrow keys move between them. Until then Return still cites. The syntax is in [the command line guide](../cli.md#commands).
- **Search from Screen** reads a drawn box on this device and puts the title or DOI in the search. It picks the likeliest title: lines that continue one another count as one, and the most title-like run wins over labels such as "Notes:". Colons on screen are dropped, so they never read as search syntax. On the Mac, Ibis hides its windows while you draw; without Screen Recording access, take a screenshot to the clipboard and choose **Use Copied Screenshot**. On Linux, the screenshot portal takes the whole screen, the person drags over the text, and Ibis deletes the portal's file. Escape cancels.
- **Selected words start the search** on the Mac: a short selection in an app that can receive a paste opens as the search, all selected, so typing replaces it. It replaces an older search, never the citation ([delivery](delivery.md#copying-and-pasting)).

## Results

Library and Choose Library show the count of entries to check. Search and formats still report incomplete results, problems with the chosen work and delivery failures.

- **Rows.** Two steady lines show the title, then people, year and venue. The engine orders the parts and protects the year. Cut the venue first. Match evidence replaces it in upright secondary text. The tooltip and screen readers get every name, the kind and the citation key. The type icon stays in place through hover and selection; a reference in the citation shows a check. Settings › Citing › Result Details chooses which parts show.
- **Row size** has three steps in Settings. It changes the rows only, and all rows of a size are equally high. Small is one line: the title with who and the year. Medium, the default, is the two lines above. Large adds the first sentence of the abstract, or the sentence the reference was found by.
- **One record summary.** Rows, `ibis search`, `ibis show` and agents read a record's title, authors, year and container from one engine summary. Display and spoken titles omit formatting tags. Formatted citations retain the source italics. The year is the date's year, else the source's own date text ("circa spring 1890s").
- **Why it matched** shows when it helps: "Closest match", "Spelling match" or the field that matched. A match in the title or authors needs no reason.
- **Found by what it says.** When the words are in the abstract, a note, a highlight or the PDF, the sentence that has them leads the row with the words marked, and where it stands ("Highlight, p. 12") takes the place of the reason. The title follows. Words that stand far apart in a PDF show no sentence, because nothing says they belong together.
- **A page is never asked for.** A citation without one is complete. A page Ibis knows, typed or from the highlight the paper was found by, stands in the citation. "Add page" shows in the citation line, where the style writes its page, only when a page is likely wanted: four or more searched words stand together in the paper's PDF or a highlight, or at least half of the works last cited in this document have pages. A setting offers it always. Otherwise the page is one key away, with Option/Alt and Return. Pressing the words opens the page field. They are never delivered, and a style that leaves pages out shows none.
- **Marks.** A retraction, correction, expression of concern or dead link shows a mark on the row.
- **Hover** only tints a row and shows its buttons. Add and Peek also appear on selection or focus, with space reserved throughout. A click highlights, so reaching across rows never changes what is copied. Double-click delivers what the citation shows, when that is on in Settings.
- **List scrolling.** Only the keyboard scrolls the highlight into view, and only as far as needed to show the whole row. Hover never scrolls. A clicked result stays under the pointer.
- **Typing keeps the picker still.** Rows, headings and the citation stay until the next reply. A click on a row from an earlier query does nothing.
- **Empty search** shows the last five citations made in this document, whole and with their pages, under **Cited in this document**. Return cites the marked one again; a page can be changed first. The row is the citation as the format in use writes it, over the title of its first work and how long ago it was made. One with a work that is no longer in the library is left out. Where the system doesn't tell Ibis which document is open, they are the last ones made in the app, under **Cited in this app**.
- **A document without citations** starts with **Cited here recently**, then **Recently added**, up to twelve in all. So does an empty search once the citation holds something. The first eligible paper is selected. The first three openings can show one quiet reminder of the cite and add keys. With no library, choose one or try the sample. An empty library offers a first reference and a library choice. With no suggestions, try an author, title or DOI.
- **No matches** always offers a next step: Look Up Online or Add Reference, and Clear Search. Before anyone looks online, the card shows the whole text that would be sent. Text from another app and Add Reference wait for that line and one press too; an identifier such as a DOI goes at once. When the filters are to blame, the card names the one that hides the matches, says how many there are without it, and Return searches again without it. It never lifts a filter by itself. When nothing matches every word, the nearest results show as closest matches. A closest match, a spelling match or a tie waits for the person to confirm it.
- **A new paper.** A pasted DOI, link or PDF that isn't in the library shows at once what will be written and where: the open `.bib` file, or Zotero. Return saves it and cites it exactly as the citation shows. Save Reference only saves, and Cancel goes back to the result. If the file or the citation changed meanwhile, the new one is shown first and the next Return decides. The next opening offers Undo Addition.
- **Dragging.** Drag a row to drop that reference in the app's format, or drag the citation to drop all of it: the same plain and rich text that Return delivers. A refused citation cannot be dragged. On the Mac a row's paperclip drags its PDF.
- **Sorting** by relevance, year (newest first) or date added is in Commands.

### Rows by reference type

What the engine sends today:

| Type | Byline after the people | Date |
| --- | --- | --- |
| Journal article | Journal volume(issue) | Year |
| Web page | Site and host, in place of people | Publication date, else "read" and the access date |
| Everything else | The book, publisher or other container | Year |

A missing part is left out. The Mac adds the kind for a dataset or software.

Planned, chosen by the maintainer from mock-ups: the byline's middle part follows
the type. Books show publisher and edition; chapters "in" the editor and book;
theses the degree and institution; reports the series and number; video and
audio the host and length; preprints the server and the word "Preprint";
software its version.

### One work in several libraries

Planned ([#2423](https://github.com/ibiscite/ibis/issues/2423)): when libraries
are searched together, records with exactly the same DOI share one row that lists
their libraries, and the person chooses which to cite from. Records are never
merged, and nothing groups on titles, authors or near matches. What Return does
before that choice is still open.

## Search rules

Built in `ibis-core`, so every client shares them.

- Words match in any order. Case, accents and letter variants fold (`mueller` finds Müller), and "et al." is ignored. Every word must match.
- A word matches whole, then from its start, then inside a word. One or two letters match only a word's start. One typo is forgiven in words of five or more letters. Numbers, years, identifiers and tags are never guessed.
- `a:` people, `t:` title, `j:` journal, `k:` key, `#` tag, `y:` year or range, `type:`, `in:` collection, `has:`, `lib:` library, `sort:`. A closed range or a decade ("1990s") is a date without a prefix. Quotes keep a phrase.
- An exact key comes first, then an exact title, then matches as typed, then typos, then notes, abstracts and attachment text. **Learn from what I cite** orders equally good matches by your own citations.
- **Pasted lists** of keys, citations or identifiers stay in paste order, up to 1,000 entries, and name the ones Ibis could not find. References separated by `;` add several at once.
- **Typed with the search**: a signal before the words ("see", "cf.") and a locator after them ("vale 417", "vale ch 2", "vale pp. 417-419") become the reference's prefix and locator when it is added. `ibis search --shorthand` and the MCP search read the same.
- **A title keeps its own words.** "See You Later 22" is page 22 with no signal, and "Room p53, 22" is page 22 of "Room p53".

## Building a citation

- ⇧↩ adds the highlighted reference, or every reference a finished search names, and clears the search for the next one. It never removes. ⌘-click adds or removes. Tab only moves. In an empty search, ⌫ removes the last one added.
- The card shows exactly what Return delivers, and a count when it holds several. It stays, in secondary ink, while a search catches up, and it survives a search with no matches.
- An early Return waits for the results and runs once.
- **Keep My Order** turns on when a person moves a reference in a style that sorts, and is in Commands. Keys always keep the order. `ibis cite --keep-order` matches.
- Undo and Redo step through changes to the citation.

## Commands and formats

- **Commands**, ⌘K, open one searchable list in the same window: every action, grouped by its job, with its key, and what acts on the highlighted reference first. It is found by its name or a common word for it ("preferences" finds Settings). `open at page 42` there opens a PDF at that page.
- Search answers with commands too: up to three whose name or common word is typed stand below the references. A command is highlighted only when the person moves to it or no reference fits, so Return on a word from a title cites the paper. What acts on one reference is left to the list above. A setting turns this off.
- **Format** turns Search into the format search. The highlighted format shows the current citation, or the highlighted reference when the draft is empty. Filtering keeps the selected format while it still matches. Escape restores the search as it was.
- A right click or Shift+F10 opens a reference's own actions: copy it in several forms, open its link or PDF, or show it in its library.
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
| Citation details | ⌘I | In Commands |
| Peek | ⌘Y | Alt+P or Ctrl+I (F9 on Linux) |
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

- **Opening** (Mac): 8 pt under the line being written, or above it where only that side has room, and never over it. It is centred on the document and stays near the caret. It asks the app only for the caret's place, never for text, and waits at most a moment.
- **Opening** elsewhere, and where an app doesn't say where the caret is: on the display of the window being written in, centred, with the search row a quarter of the way down. Its size and place hold until it closes, unless the person asks for another size. On Wayland the compositor decides.
- **Moving** (Mac): drag the header to remember a position for that display. Beside a line a move holds only until the picker closes. **Reset Picker Position** in Commands forgets it. If the saved place no longer fits, or its display is gone, the picker centres. Settings › General can open it in a corner instead.
- **Clicking away or Escape** hides Ibis and keeps the draft for ten minutes: the references, their details and order, and a one-time format. A delivery or **Start Over**, in Commands and the citation’s own menu, clears it, and Undo brings back what Start Over cleared. A citation of several references says how many on the button, so one kept from before is never inserted unseen. The stay-open cases are in [the shared rules](../patterns.md#rules).
- **Keep Window Open** in Commands keeps the picker beside the document. It returns after a delivery without taking the keyboard, and a pin shows in the action row.
- **Dropping a file** (Mac): a library file opens as the library, and a PDF is looked up.
- Ibis never opens by itself, and hidden Ibis does no polling.
- Windows copies instead of typing into apps run as administrator. Other limits are in [compatibility](../compatibility.md#platforms-tested-and-targeted).

## Where it opens

The picker opens under the sentence being written: below it, else above, shorter where there
is little room, else beside it, and never on it. In an app or on a system that does not say
where that is, it opens in the middle. Settings also offers the middle, a side and the corners.
One rule in the engine, `picker/place`, decides for every system.

## Native macOS app

- Search, titles, card words and hints share one text column. The search mark, row and card symbols and the citation's beak share one icon column. Clear, row actions and dismiss buttons share a trailing column. Text Size scales all of them together.
- Scarlet quotes lead the two-line citation on the same quiet system fill as state cards, right above the action row, so a message that leaves never moves it. Click it, press ⌥↩ or ⌘I, or Tab to it and press Return, to open the [citation details](inspector-and-reader.md#citation-details) in the middle. The disclosure says Edit, the locator or the number of works. Most citations carry no page. Where one is likely wanted, as for a paper found by its words, **add page** stands in the citation where it will be. It opens one small field: Return keeps the page, Escape does not. It is never part of what is delivered. Choose a work to edit its page first. Back or Escape restores the results and selection while the citation stays put.
- The format list sits beside its sample at the same picker width, one line per format, ending on a whole line.
- The keyboard guide has two columns, cut only between groups. It scrolls within the picker.
- The window is one sheet of Liquid Glass with a frosted layer inside, so small text stays readable over a picture. **Reduce Transparency** makes it solid and **Increase Contrast** adds an edge.
- Every list of references stands under one heading line, which also holds the count, how the search was read and the first openings' hint. The first row therefore keeps its place from opening to results, and a standard window ends on a whole row.
- Standard opens 640 by 432 pt, whatever it shows, and keeps a 16 pt margin on the display. A short display takes room from the list first. **Larger Picker** in Commands lasts until the picker hides.
- Peek is the window's right half, 380 pt wide and wider with larger text, its buttons on one line with the picker's. On a small display the list gives up to 80 pt of its width for it. Where even that is not enough, it lies over the results, never over the citation or its buttons. Peek follows the highlighted result or the reference just added. Search keeps focus. Title, people, year and venue precede the sentence the search found, large enough to read at a glance, or the page where there is none. **Open PDF** opens the paper beside the text being written: in the room its window leaves, otherwise over the side the caret is not on. Without a PDF, Peek shows the abstract, publication details and identifiers. The menu holds the key, citation, bibliography, key origin and history.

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
