# Ibis in Word, one simple story

Dec 5, 2026

## The answer in short

Make the picker the one way to cite, everywhere, Word included. Keep the Word pane, but as an optional extra, not a setup step.

- **One shortcut, every app.** In Word, Enter puts in an editable citation (a live field that updates). Everywhere else it pastes text, as today.
- **Word's document jobs move into the picker.** Insert bibliography, Update citations and Change style become picker commands. They run on the same engine code the pane uses, so nothing is built twice.
- **The pane becomes optional.** It is for people who want a panel beside the document, and later for Word on the web and iPad. Nobody needs a certificate or an add-in to cite editably on Mac or Windows.
- **Zotero stays the home for libraries and PDFs.** Ibis writes Zotero's own field format, so Zotero users can switch between Zotero's Word toolbar and Ibis in the same document.

This follows the rule that Ibis is a thin layer: Zotero's own Word plugin works the same way, by driving Word directly, and Ibis reuses its format.

## Picker and pane, side by side

Today the two overlap on the main job, citing, and split the rest. That overlap is the confusion.

| Job in Word | Picker today | Word pane today | Proposed |
| --- | --- | --- | --- |
| Find a reference | Yes, any app | Yes, Word only | Picker |
| Insert a citation | Text; live field only if the document already has citations | Live field | Picker, live field by default |
| Page or prefix | Yes | Yes | Picker |
| Insert bibliography | No | Yes | Picker command |
| Update citations, change style | No | Yes | Picker command |
| See and edit citations already in the document | No | Yes (In This Document) | Picker command first, pane for the full list |
| Turn typed clues like \[cite: Rivera p42\] into citations | No | Yes (Clues) | Picker command |
| Setup needed | None | Certificate, add-in, local server | None for the picker; pane is opt-in |
| Works in Word on the web | Text paste only | Not yet (needs a hosted page) | Same |

Preview is the same idea in both: the picker's preview line and the pane's preview show the citation exactly as it will land. Both come from the same engine call, so they always agree.

## Every kind of user

With the picker as the one path, every user follows the same three steps: pick a library, press the shortcut, press Enter. Only where the citations come from changes.

| Who | Library | In Word | What they install |
| --- | --- | --- | --- |
| Zotero user | Ibis reads Zotero directly | Editable citations in Zotero's format; Zotero's toolbar still works on the same document | Ibis only |
| Zotero with Better BibTeX | Same; Better BibTeX keys show in the picker | Same. Better BibTeX is not needed for Word | Ibis only |
| Has a .bib or CSL JSON file (BibDesk, JabRef, Overleaf) | Their file | Editable citations from their file | Ibis only |
| Has nothing yet | The sample library at Welcome, then paste a DOI or BibTeX to add (planned) | Same | Ibis only |
| Writes in Word on the web, Google Docs, LibreOffice | Any | Formatted text that does not update | Ibis only; Zotero's toolbar for live LibreOffice fields today |

Each citation field also carries the reference's details, so a shared document keeps its text even for a reader whose library lacks the reference. How Zotero treats such a citation on refresh still needs a live check.

## Do we need the add-in?

Not for citing. The picker now does the core job without it, the way Zotero's own Word plugin works. The pane is worth keeping, small and optional, for three things only it can do:

1. **A panel beside the document** that lists every citation, for people who like to see and fix them in one place.
2. **Word on the web and iPad.** Office add-ins are the only way into those. That needs the pane hosted on a website rather than this computer, which is a later, separate decision.
3. **Clue fixing at scale**, where seeing many matches at once in a panel is easier than one at a time.

What we drop from the default path: the certificate prompt, the add-in install and the always-running local server. They stay one button away in Settings for people who want the pane.

What this costs: on Windows, an editable citation likely takes up to a second longer than a paste (to be measured on a Windows computer), because Ibis starts Windows PowerShell to reach Word. If testing shows that, a later step moves the Word link into the Ibis app itself.

## Previews, PDFs and AI agents

| Area | What Ibis can do | What it should leave to others |
| --- | --- | --- |
| Citation preview | Show the citation exactly as it will land, in the picker and the pane, from one engine call | Nothing to hand off |
| Reference preview (Peek) | Show the reference's details before citing it | Editing references stays in Zotero or the person's manager |
| PDF preview | Show the first pages of the attached PDF inside Peek, using the system's own viewer (Quick Look on Mac, the preview handler on Windows, the desktop's thumbnailer on Linux) | Reading, highlighting and notes stay in Zotero's reader or the person's PDF app; Ibis opens it there in one click |
| Quotes and passages | Cite a page from a PDF's text where the text is reliable | Scanned PDFs without text, and OCR |
| AI agents | Search, format and preview citations through the local MCP server and CLI; propose an insert into Word that the person confirms in the picker | Writing into documents without a confirm; anything that sends library or document text off the computer by default |

The PDF preview is the one new primitive here. It is small because the operating system draws the page; Ibis only finds the file and shows the system's view.

## Decisions and next steps

Two choices are the maintainer’s.

1. **Should Enter in Word make an editable citation in every document,** or only in documents that already have citations (today's rule)? Recommended: every document, with a setting for plain text.
2. **Should the pane become optional,** with the picker as the one way to cite? Recommended: yes.

Next steps, in order:

- [x] Picker inserts live citations in Word documents that already have them (built, testing on a Windows computer)
- [x] Windows Welcome logo shows in Ibis scarlet instead of black
- [ ] Measure the extra time an editable citation takes on Windows and Mac
- [ ] Picker commands for Word: Insert bibliography, Update citations, Change style
- [ ] Settings: Word pane moves under an Optional heading; Word row explains the picker path first
- [ ] PDF preview in Peek through the system viewer
- [ ] Update the website's Word page to this one story
