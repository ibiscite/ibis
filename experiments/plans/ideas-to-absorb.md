# Ibis ideas: deeper Zotero and what to absorb

Dec 11, 2026

Ibis already does most of what a Zotero helper does. This list adds the small pieces other tools and plugins do well, without installing anything into Zotero.

## Build order

Each line is one small PR, built in this order unless a card changes it.

1. **JabRef libraries on Welcome.** Open as PR 2919. Right after it, the GNOME fix for the squeezed list that Codex found.
2. **BibTeX for what you cited here.** In Overleaf or any LaTeX editor, one row copies the BibTeX of every reference cited there this session, ready to paste into references.bib.
3. **Over Zotero, search finds collections, highlights and notes.** Enter shows the collection, or opens the PDF at the highlight.
4. **More managers found on Welcome.** BibDesk's open files, and the .bib or .ris exports Mendeley and Paperpile leave in Downloads.
5. **Show in the Zotero web library.** A row action for synced items, for people who read on another computer.
6. **Remember the format per document.** Word and LibreOffice documents keep their own style, as Zotero's plugin does.
7. **Add from the browser.** The suggestion row offers the paper in the front tab; it waits on your card about a closed Zotero.
8. **Writing tools beyond Word.** Typst, Quarto and Pandoc keys from the project's .bib; this needs a card, because today Ibis never guesses a project from a window title.

## Deeper Zotero and Better BibTeX

Ibis only reads what Zotero, Better BibTeX and other plugins already keep, and writes only through Zotero's own write API with a diff and Undo. Nothing is installed into Zotero.

| Idea | Borrowed from | Helps | Size | Status |
| --- | --- | --- | --- | --- |
| Cite what is selected in Zotero | Better BibTeX's Cite as you write | Everyone | Small | Built |
| Recently read papers rank first | Zotero's read dates | Everyone | Small | Built |
| Retraction flag, even offline | Zotero's retraction list | Everyone | Small | Built |
| Citation keys, pinned keys and .bib export follow Better BibTeX | Better BibTeX | Power users | Small | Built |
| Highlights as quotes with the page | Zotero 9 Word plugin | Everyone | Medium | Next |
| Search finds collections, highlights and notes over Zotero | Zotero search, Better Notes | Everyone | Medium | Next |
| Show in the zotero.org web library | Zotero web library | Average users | Small | Next |
| Related items in Peek | Zotero's Related pane | Everyone | Small | Later |
| Reading status (to read, read) as a row mark and a search word | Zotero tags, Reading List plugin | Everyone | Small | Needs a check |
| Citation counts in Peek, read from the Extra field | Citation Counts plugin | Power users | Small | Needs a check |
| A Zotero collection from a manuscript's citations, added only, with Undo | Better BibTeX's AUX scan, which clears the collection first | Power users | Medium | Later |
| Wikipedia cite template from a Wikidata ID | Cita plugin | Wikipedia editors | Small | Later |

Reading status and citation counts depend on how each plugin stores its data; Ibis reads it only when the plugin is already there.

## Adding from the browser

On a paper's page, the suggestion row offers Add, not Cite; on a writing site such as Overleaf or Google Docs, Enter still cites. An added paper tops Recently added, so citing it later takes one key.

| When | Ibis does |
| --- | --- |
| Zotero is open | Saves through Zotero's own write API into the library and collection selected in Zotero, where the Zotero Connector would put it. Undo removes it. |
| The Zotero Connector is installed too | Ibis saves the record and leaves page snapshots and publisher PDFs to the Connector's button. Ibis cannot reach the extension and never asks it to. |
| Zotero is closed | Waits on your card. Recommended: hold the paper and save it when Zotero opens, with a pill that says so. |
| No Zotero, a .bib library | Appends the entry to the .bib, after a before/after view with Undo. |
| Several libraries are on | Adds to the first library in Settings. The row names it ("Add to thesis.bib"), and its menu picks another for this paper. |
| Already in a library (same DOI) | The row says "In Zotero" and Enter shows the item instead of making a duplicate. |
| Behind a paywall | Saves the record only. Ibis never signs in or downloads a PDF that needs an account; the university access link opens in the browser. |
| No DOI or identifier on the page | No suggestion. Search from Screen or pasting the title still finds it. |
| A private window | Ibis never reads the tab. |

## Absorbed from other apps and plugins

Most of these are already in Ibis; the rest are small because Ibis hands off to the tool that does the job.

| App or plugin | What people use it for | What Ibis takes | Status |
| --- | --- | --- | --- |
| Raycast and Alfred Zotero extensions | Search Zotero from anywhere, open the PDF, copy a citation | The picker over any app; over Zotero, Enter opens the PDF | Built |
| ZoteroBib | Cite a DOI or link with no library | Cite by identifier, then save it as a separate step | Built |
| Overleaf's paid Zotero sync | References in an Overleaf project | BibTeX for what you cited here, free, with any library | Next |
| Citation checkers for Word | Citations with no entry, entries never cited | Check Document in the Ibis window and the CLI | Built |
| Zoplicate, JabRef duplicate check | Duplicates | One row per DOI across libraries; Check Library flags the rest | Built |
| JabRef cleanup, Zotero Attanger | Tidy fields and file names | Tidy File and Check Library, with Apply and Undo | Built |
| Mendeley and Paperpile | Their exported .bib or .ris files | Found on Welcome, read as a library | Next |
| Connected Papers, ResearchRabbit | Related papers | A Related Works action that opens OpenAlex; no graph of our own | Later |
| Obsidian citation plugins | Cite in notes | The Ibis Obsidian plugin | Built |
| Spotlight, GNOME and Windows search | Find a paper from the system | GNOME search works; Spotlight and the Windows Command Palette follow | Next |

## Average user and power user

Both use the same picker; the power user's extras stay out of sight until typed or opened.

| Moment | Average user sees | Power user can also |
| --- | --- | --- |
| First run | Welcome lists the libraries it found (Zotero, JabRef, BibDesk, exports) with one Use button each | Add several libraries, edit the commented settings file |
| Opening the picker | One suggestion row (the Zotero selection, the paper on screen), then Cited here recently | Type `>` or Cmd/Ctrl+K for commands; `a:`, `y:`, `#tag`, `in:` in search |
| Citing | Enter pastes in the app's usual style; the first paste says "Pasted in APA · Change" | Formats per app, site, project or document; keys for LaTeX, Typst and Pandoc |
| Over Zotero | Enter opens the PDF; collections and highlights follow the papers | `>open at page 42`; a highlight cited as a quote with its page |
| Adding | The suggestion row's Add, with Undo | Paste a list of DOIs or BibTeX; `ibis add --to thesis.bib` |
| Before submitting | Check Document in the Ibis window | `ibis check` in a build script; AI apps through MCP |

Defaults: suggestions, recent citations and learning from what you cite are on; basic online lookups are on; account-based and extra online sources are opt-in.

## Overleaf, especially the free plan

The free plan has no Zotero or Mendeley link and no Git, GitHub or Dropbox sync; those are paid ([premium features](https://cn.overleaf.com/learn/how-to/Overleaf_premium_features), [plan limits](https://cn.overleaf.com/learn/how-to/Overleaf_plan_limits)). Adding a file "From external URL" and pressing Refresh appears to work on every plan, which is how JabRef syncs a .bib to Overleaf ([Overleaf help](https://www.overleaf.com/learn/how-to/How_to_upload_a_file_using_an_external_URL), [JabRef](https://blog.jabref.org/2025/12/04/overleaf-support/)); this still needs a test on a free account. The free compile limit is 10 seconds, so a small .bib also compiles faster.

| Idea | What the person does | Size | Status |
| --- | --- | --- | --- |
| Overleaf is recognised as a site, and its format is remembered for overleaf.com | Nothing | Small | Built |
| Key form remembered per Overleaf project, named from the tab title (`\cite`, `\autocite`, `\citep`) | Choose once | Small | Next |
| BibTeX for what you cited here, the first time all of it, after that only the new entries | One row, then paste into references.bib | Small | Next |
| Missing entries: Ibis knows which keys it pasted and which BibTeX it handed over, so it says "3 cited keys are not in references.bib yet" | Nothing | Small | Next |
| Paste Overleaf's "Citation undefined" warnings into search: found ones offer their BibTeX, the rest say "Not in your libraries" | Copy the log lines | Small | Next |
| A live references.bib that Overleaf refreshes (see the card) | Set up once | Medium | Needs a check |
| A downloaded Overleaf project or its references.bib opens as a library, for co-authors' entries | Drop the file | Small | Built |

## Shared libraries, with and without Zotero

Ibis reads every shared library it can see and writes only where the person names, with a diff and Undo; it never runs a server.

| Situation | What Ibis does | Status |
| --- | --- | --- |
| Zotero group libraries | Searched with the rest; each row names its library; read-only groups are never offered as a save target | Built |
| One lab .bib in Git, Dropbox, Drive or Syncthing | Read as a library and reloaded when it changes; a save re-reads the file first and refuses if it changed since the preview | Needs a check |
| A folder of .bib files, one per lab member | Read as one library, each row labelled with its file; each person writes only their own file, so edits never collide; an option for labs that want it | Later |
| The same key naming two different works across libraries | A warning on the row and in Check Citations, before it reaches a paper | Next |
| Co-authors on different managers | A "cited in this paper" pack: .bib, RIS and CSL-JSON plus PDFs where allowed, with one line per manager on how to import | Needs a check |
| A shared reading list | The Reading list output for one paste, or a Zotero group collection as the living list | Built |
| Offline | Zotero's database when Zotero is closed; cloud-drive .bib files from their local copy; nothing needs the network to cite | Built |
| Papers only in the Zotero cloud | Read-only through the Zotero web API with the person's key | Later |

## Messy collaboration

Real papers are rarely one tidy library: co-authors type keys by hand, paste BibTeX from Google Scholar, copy formatted references, and send Word files to advisors who have no Zotero. Ibis should work with whatever is already in the document or project, and never require co-authors to install anything.

| Situation | What goes wrong today | What Ibis can do | Status |
| --- | --- | --- | --- |
| A shared Overleaf project where everyone edits references.bib by hand | Duplicates, broken entries, missing DOIs, keys in the text with no entry | Paste or drop the .bib: Ibis lists duplicates, broken and incomplete entries, and offers a cleaned copy to paste back. Existing keys are never renamed, because co-authors already cite them. | Later |
| Someone types `\cite{smith2020deep}` with no entry | "Citation undefined" | The pasted warning, or the key alone, is searched by its author, year and word; found ones offer their BibTeX. | Next |
| Formatted references pasted from a website or another paper | Plain text with no record behind it | Paste the list: each line is matched in your libraries, then through Crossref's free-text search, and becomes a record you can cite or save. | Later |
| A Word file goes to an advisor without Zotero or Ibis | Citations still read fine; refreshing is impossible there | Ibis writes Zotero-format fields that carry each record, so the advisor's Zotero or Ibis can refresh and restyle with no library. This works today. | Built |
| The advisor edits a citation's text by hand | The next refresh would overwrite it | Keep or Restore for each hand edit, as Zotero asks. | Later |
| The document went through Google Docs or copy-paste and lost its fields | Citations are plain text | Point to Zotero's own transfer steps before a document goes through Google Docs. Rebuilding citations automatically is not attempted; Ibis helps reinsert confirmed ones. | Later |
| A co-author used Mendeley or EndNote in the same Word file | Two kinds of citation fields; neither app refreshes the other's | Ibis flags them and leaves them intact. A converter for every manager is out of scope. | Later |
| Nobody uses a reference manager at all | References live only in the document | Any document's own citations and bibliography become a library to cite from, so the next citation matches the others. | Later |

Codex’s view, which holds up: build **Fix a missing citation** first. When a project cites `\cite{smith2020deep}` with no entry, Ibis shows where the key occurs, tells a likely typo from a truly missing record, finds the record, and adds it under that exact key after a review with Undo. Unclear cases stay open. In a local project Ibis reads the .tex and .bib itself; on free Overleaf it copies only the reviewed entry, and Overleaf's history is the safety net. Pasted references and Word repairs reuse the same review later.

## Why people stay with a tool, and how Ibis frees them

People rarely choose a reference tool for its features. They stay because of where their co-authors are, what their documents are tied to, and the one habit that saves them time. Ibis can loosen each tie without asking anyone to switch.

| Tool | Why people use it | What actually holds them | How Ibis loosens it |
| --- | --- | --- | --- |
| Zotero | Free, the browser button, PDFs and highlights in one place | The capture button and years of highlights | Save Paper into any library; highlights readable and exportable as Markdown |
| Overleaf | No LaTeX install, co-authors edit together, advisors comment | Co-authors are there; the free plan has no sync | Cite into Overleaf from any manager; the same project works locally, with the .bib and keys checked |
| Word | Journals, advisors and track changes expect .docx | Citation fields tied to one plugin | Zotero-format fields that carry their records, so any computer can refresh them |
| EndNote, Mendeley | Institution licences, old libraries | Old papers whose citations only that app refreshes | Read their libraries and exports; flag their fields so nothing breaks silently |
| Google Docs, Paperpile | Real-time editing in the browser | Everything lives in one company's cloud | Plain citations and a .bib you own, ready to move to Word or LaTeX later |
| Notes apps, blogs, newsrooms, courts | Writing outside academia | Each has its own citation habit | One picker for web pages, books, cases and videos, with archive snapshots and the right format per app |

### Ideas for more freedom

- **Cite with the project's key.** When a paper is already in the project's .bib under a co-author's key (same DOI), Ibis pastes their key, not yours, so co-authors with different managers and key rules never collide.
- **An exit door.** One Export Everything: every library as CSL-JSON, BibTeX and RIS, with PDFs and highlights as Markdown, in a plain folder. It works for leaving Ibis too.
- **Local LaTeX, Typst and Pandoc as first-class.** The suggestion row binds the project's .bib with one press; checks run on save; the language server gives completion in any editor. Compiling stays with latexmk, Tectonic or Typst.
- **Works with editor plugins people already have.** Ibis already answers Better BibTeX's Cite as You Write address, so VS Code, Vim and Emacs plugins built for it work without Zotero.
- **The operating system as the interface.** System search, the share sheet ("Add to Ibis"), Services, Shortcuts, and `doi:` links that open the right place.
- **No account, offline by default.** Online lookups are a choice, never a requirement, and nothing is stored on an Ibis server, because there is none.

### What this means for the engine

1. One record model in CSL-JSON, with lossless round trips to BibTeX, biblatex, RIS and Typst's Hayagriva.
2. Readers for every library and document format; writes only to open files or through official write APIs, always with a diff and Undo.
3. Identity across sources at the core: DOI, ISBN, arXiv, PMID, and which keys in which libraries name the same work.
4. Documents carry their own references, so a file is never stranded on a computer without the library.
5. Stable, documented ways in: CLI, MCP, Cite as You Write, a language server, and later a WebAssembly build for web editors.
6. Local-first and fast, so the engine can run inside any of these without anyone noticing it.

## Settings and power-user options

Every choice falls into one of three kinds. Steady preferences become settings, with a sensible default and a commented line in the settings file. Choices that depend on the document are made once in the picker and remembered. Safety rules stay fixed.

| Option | Default | Kind |
| --- | --- | --- |
| Co-author keys: the project's key, ask, or mine | The project's key | Setting |
| Saving while Zotero is closed: open Zotero, or save to a .bib | Open Zotero | Setting |
| Where new papers go: ask, one library, follow the project, or rules per app or site | One library | Setting |
| Tags or a Zotero collection added on save | None | Setting |
| Project suggestions in the suggestion row | On | Setting |
| Picker columns: tags, key, DOI (today); collection path, reading status, citation count, library (new) | Off | Setting |
| Filter chips for tag, collection, library and type | Off (typed `#tag`, `in:` work always) | Setting |
| A document's style; a project's .bib; Overleaf's key form | Detected, or the app's usual | Made in place, remembered |
| Diff and Undo for every change; never renaming keys co-authors cite; no silent rebuilding | Always | Fixed |

LaTeX key forms already include `\cite`, `\autocite`, `\parencite`, `\textcite`, `\citep` and `\citet`. For local projects Ibis reads the preamble (biblatex or natbib) and picks the form automatically. On Overleaf it remembers the form chosen for each project.

## Bolder ideas

- **A citation language server.** One small `ibis lsp` gives `\cite`, `@key` and `[@key]` completion, hover details and missing-key warnings in VS Code, Neovim, Zed, Helix and Emacs, from every library at once. It reuses the engine's search and project checks.
- **Upgrade preprints.** Check Citations finds arXiv or bioRxiv preprints that now have a journal version (OpenAlex and Crossref link them) and offers the published one, with a diff and Undo.
- **Cite the quote you just copied.** Copying text from a PDF in Zotero or the system PDF app makes the suggestion row offer that paper with the page as a locator.
- **Reviewer comments.** Paste a reviewer's paragraph; every paper it names becomes a search row to cite or add.
- **Bibliography diff.** Compare two drafts' reference lists: added, removed, changed keys, ready for a response letter.
- **The reference list of a PDF.** Drop a colleague's paper and pick which of its references to add; this needs a parser such as GROBID, so it waits until Ibis can hand the job to one already installed.

## Codex’s review

Codex’s main rule holds: make Enter predictable before making search clever. Its points, sorted by what Ibis does with them:

**Taken**

- A late suggestion never takes the highlight, and the action button always names what Enter does and where.
- One Save Paper flow for the browser hint, a pasted DOI and a pasted link. When Zotero is closed, an Open Zotero button launches it and the save continues.
- Search scope never picks where a paper is saved; the save names its library and collection, and Undo never touches a newer edit.
- Over Zotero: collections show a folder mark and their path; highlights and notes sit under their paper with the page, a few per paper. Exact keys and titles rank first, then collection names, then the rest.
- Linking a bibliography shows the file and the key form (`\cite{key}`, `@key`, `[@key]`) before it is used, prefers Better BibTeX keys, and stops a missing key with a reviewed add.
- Check Citations lists findings by file and line, and says what it checked.
- Leave page capture to the Zotero Connector.

**Already in Ibis**

- One row per DOI across libraries, with the library names. Enter's label over Zotero already says "Open PDF, or show item in Zotero". Recently cited here leads the empty search.

**Not taken**

- A plain-text label for Word documents without fields: Word citations are live fields in every document, by your earlier pick.
- Skipping the welcome tour or the Office step: both stay.

**Riskiest failures to test for**

1. Enter acts on the wrong app, row or out-of-date preview.
2. A save lands in the wrong shared library.
3. A citation quietly binds to the wrong work or bibliography.

Codex also caught a GNOME bug on the real Ubuntu: with the preview and a paste notice both showing, the list shrinks to one row and the Recently added heading is cut. It is fixed next.

## Beyond academia: law, medicine, Wikipedia and others

What Ibis already does for these people: Wikipedia `{{cite}}` output; US case, U.S.C., public law and bill citations parsed on the device; ECLI; OSCOLA and Bluebook styles; US, EP and WO patent numbers; PMID and PubMed lookups; Vancouver and AMA styles; retraction flags; web pages, news, video and podcasts; archive snapshots (opt-in).

What is missing, by group. Each one is local first and reuses the document check, the picker row or the online lookups.

**Lawyers and law students**

- **Table of Authorities.** Builds the list a brief needs from the document check: cases, statutes, rules and other authorities, each with the pages that cite it. Word can only do this by hand-marking every citation. This is the biggest gap for lawyers.
- **Short forms that follow the rules.** Id., supra and short case names in the picker and the Word pane, with Bluebook or OSCOLA as the choice.
- **More jurisdictions on the device.** UK neutral citations and legislation.gov.uk, EU CELEX and EUR-Lex, and Canadian neutral citations next to ECLI.
- **Case lookup.** CourtListener with a free token in Settings. Already planned in the verify engine.
- **Not taken:** "is this still good law". That needs paid citators (KeyCite, Shepard's), so Ibis flags it and never pretends.

**Medicine and health**

- **Trial registrations.** NCT numbers from ClinicalTrials.gov and ISRCTN numbers become references. Journals ask for them.
- **NLM journal abbreviations.** Vancouver and AMA lists get the right abbreviations from NLM's journal list, kept offline.
- **Search imports for reviews.** Import PubMed (.nbib) and RIS search results, remove duplicates against the library, and show the counts a PRISMA chart needs.
- **Notices on the row.** Errata and expressions of concern sit next to the retraction flag.

**Wikipedia editors**

- **Named refs.** Ibis reuses `<ref name="…"/>` for a work already cited on the page, and can write `{{sfn}}` short notes for long articles.
- **Archive by default for web sources.** Fills `archive-url`, `archive-date` and `access-date` when snapshots are on.
- **Cite Q and Wikidata.** Uses the QID in a Zotero item's Extra field (item 8 on the Zotero list).

**Journalists, policy and everyone else**

- **Source log.** One file per story or brief: every source used, its snapshot and when it was checked.
- **Government and NGO reports.** Report numbers and series (GAO, CRS, UN documents, WHO), with lookups where they are free.
- **Scripture and classics.** Book, chapter and verse locators, and Perseus links for classical texts.
- **School essays.** MLA works cited with a plain "I just need the list" path.

### Research: how these people work today, and the best way in

**Law: the Table of Authorities**

- **What the courts require.** US federal appeals rules (FRAP 28(a)(3)) require a table of authorities in every brief: cases in alphabetical order, then statutes, then other authorities, each with the brief pages that cite it. Reply briefs need one too. State courts and circuit checklists follow the same shape. "Passim" replaces the page list when an authority is cited on many pages; Word's own cutoff is five.
- **How lawyers do it now.** Word has a built-in Table of Authorities, but every citation has to be marked by hand (a hidden TA field each, with a category: cases, statutes, other authorities, rules, treatises, regulations, constitutional provisions). Paid add-ins (Lexis for Microsoft Office, Best Authority) find the citations for you. They are Windows-first, and reviewers say the table still needs manual cleanup.
- **What makes it hard.** Briefs are typed by hand, not cited from a reference manager. Later citations use short forms (Id., supra, a short case name, a pin cite), and each one has to be traced back to its full authority. That is why both add-ins have a review screen.
- **Best way for Ibis.** Let Word do the page numbers. Ibis reads the brief, finds the authorities (it already parses US cases, U.S.C. sections, public laws and bills), traces short forms back, and shows a review list grouped by category. After you confirm, it writes Word's own TA fields and one TOA field per category, so Word fills in pages and passim and updates them like any other table. Diff and Undo, as always. Word first, because that is where briefs are written; Markdown and LaTeX get a plain list later.
- **Not taken:** checking that a case is still good law. That needs paid citators.

**Medicine: trial IDs and journal abbreviations**

- **Trial registration.** ICMJE journals only publish trials that were registered before the first patient enrolled. The registration number goes in the text the first time the trial is named, not in the reference list. ClinicalTrials.gov numbers are NCT plus eight digits, and PubMed records carry them. ClinicalTrials.gov has a free JSON API that needs no key.
- **Best way for Ibis.** The check finds trial numbers in the manuscript, confirms they exist, and flags a trial named by acronym with no number. A trial's record can still be looked up and cited when an author needs to cite its registry entry or posted results.
- **Journal abbreviations.** Vancouver and AMA use NLM's abbreviations ("N Engl J Med"). NLM publishes one file of every PubMed journal with its abbreviation and ISSN, so Ibis can keep a copy and abbreviate offline. When a journal has none, AMA's rules and the ISSN Centre's word list cover it. This is the everyday win for medical writers.

**Wikipedia editors**

- **How they cite now.** Most use Wikipedia's own Cite button, which fills a template from a URL, DOI, ISBN or PMID. RefToolbar helps in the source editor, reFill fixes bare links, Citation bot adds missing fields, and Zotero can already export templates.
- **Where Ibis helps.** It covers the steps editors still do by hand: reusing a named ref for a work already cited on the page, writing short notes (`{{sfn}}`) plus a full Sources list for long articles, and citing from their own library offline with consistent templates.
- **Cite Q** (citing a Wikidata item) is used on about 52,000 pages, but it is contested and its deletion discussion asked for careful vetting. Ibis offers it only when someone turns it on.
- **Archive links.** Bots already add archive links when web sources die, so Ibis adds `archive-url` only when snapshots are on.

**Order after research:** 1) Word Table of Authorities, with review and short-form tracing. 2) NLM abbreviations offline, then trial number checks. 3) Wikipedia named refs and sfn, with Cite Q and archives opt-in.

Sources: FRAP 28 (law.cornell.edu/rules/frap/rule\_28), Sixth Circuit brief checklist, Microsoft's TOA field docs, LexisNexis and Best Authority product pages and reviews, ICMJE trial registration recommendations, NLM journal list notes (J\_Medline), ClinicalTrials.gov API v2 write-ups, Wikipedia Help:Citation tools and Template:Cite Q.

## Writing apps: what their users do today, and where Ibis fits

New feature intake is closed, so this is a short ranked list. Only the first item is built.

**What people do now**

- **Zettlr, VS Code, Neovim, Emacs, Typst:** completion reads a .bib or CSL JSON file that Better BibTeX keeps current. When that auto-export breaks (Zotero 8 broke it for a while), citing breaks.
- **Obsidian:** the Citations or Zotero Integration plugins, with one note per reference named by its key. The Ibis plugin already does this.
- **Logseq:** the Zotero import makes a page named `@key` for each reference, and people cite with `[[@key]]`.
- **Ulysses, iA Writer, Typora:** type Pandoc keys and build with Pandoc. Ulysses users find that step painful.
- **LyX:** citations are LyX's own insets, sent by JabRef or a Zotero plugin through LyX's pipe. A pasted `\cite{}` is plain text there.
- **TeXstudio, TeXShop:** no plugin; Better BibTeX's Cite as You Write plus a macro.
- **Scrivener:** split between Zotero's RTF scan markers and Pandoc-based workflows. No single standard.
- **Quarto, RStudio:** the visual editor inserts from Zotero directly.
- **Pages, Google Docs:** formatted text, or Zotero's Google Docs connector.

**Ranked ideas**

1. **Logseq gets `[[@key]]` links (built, in PR 2940).** The picker now pastes Logseq's own link form instead of Pandoc keys, which Logseq does not render.
2. **A library file Ibis keeps current.** One setting: "Keep a .bib (or CSL JSON) of my libraries at this path". Zettlr, VS Code, Neovim, Emacs and Typst then read Ibis's libraries without depending on Better BibTeX's auto-export. One small engine job helps five apps.
3. **Editor guide for Cite as You Write.** Ibis already answers Better BibTeX's Cite as You Write address. A short page per editor (VS Code, Neovim zotcite, Emacs, TeXstudio, Sublime) shows the one line to point it at Ibis. Docs only.
4. **LyX citations through LyX's pipe.** Enter in LyX inserts a real citation inset, the way JabRef does. Small native step on Mac and Linux.
5. **Linux knows the front app.** Today the per-app paste formats only work on Mac and Windows. GNOME has no simple way to read the focused app, so this needs research first; until then Linux copies.

**Pulled back:** Scrivener (no standard to follow), Ulysses-specific export (Pandoc already does it), Google Docs live citations (deferred on the roadmap).
