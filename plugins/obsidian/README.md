# Ibis for Obsidian

**Cite as you write.** Search your Zotero or BibTeX library from any note,
see every citation in the style you choose, and keep a reference list that
updates itself. For students, researchers, writers and anyone who cites
sources, with no coding and no terminal.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/hero-dark.png">
  <img alt="A note citing Turing, Shannon, LeCun and Vaswani in APA, with the reference list in the side panel and a hover card for Attention Is All You Need" src="https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/hero-light.png">
</picture>

Works with [Ibis](https://ibiscite.org), a free and open-source reference app
that runs on the same computer. See [What you need](#what-you-need).

## Highlights

### Cite in seconds

Type `@` or press your hotkey, type a few letters of an author or title, and
press Enter. Add a page, cite several works at once, or put the author in the
sentence.

![Typing @deep lists LeCun, Silver and Krizhevsky; Enter cites LeCun, a page is added, and the citation shows as (LeCun et al., 2015, p. 436)](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/picker.gif)

### Any style, live

Over 10,000 citation styles, such as APA, Chicago, IEEE and Nature, in 63
languages. Switch a note's style and every citation and the reference list
follow at once.

![The note's csl property changes from Chicago to IEEE to Nature to APA, and the citations, a callout and the reference list follow](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/styles.gif)

### Your references as notes

One note per reference, with typed properties ready for Bases, and a list of
every note that cites it.

![The references base: eight reference notes with key, title, authors, year, type and venue, newest first](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/base.png)

## Everything it does

| Feature | What it does |
| --- | --- |
| **Cite** | Search by author, title, year, key or DOI. One work or several, with a page, chapter or "see". Pandoc keys by default, or another format you pick in Ibis. |
| **Your library** | Zotero 10 or newer, open or closed, with or without Better BibTeX. BibTeX, BibLaTeX, CSL-JSON or RIS files. Or whatever the Ibis app reads, such as EndNote XML, CSV or a folder of PDFs. |
| **See** | Citations show as your style prints them, `(Vale, 2024, p. 12)` or `[3]`, in Live Preview and reading view. Hover for the full reference. |
| **Edit** | Right-click a citation to change its works, pages or wording. |
| **Style** | Over 10,000 styles in 63 languages, per note or for the whole vault. |
| **List** | A reference list that rewrites itself as you write, even across chapter notes. |
| **Check** | The status bar counts what a note cites. A side panel lists each reference and flags any your library lacks, in red, with the key you likely meant, fixed in one click with Undo. |
| **Share** | Copy a note with finished citations and references, ready for email, Google Docs or Word. |
| **Quote** | Quote a passage from a reference's PDF, with its printed page. |
| **Notes** | A note per reference, with typed properties for Bases. |
| **Add** | Paste a DOI, arXiv ID or ISBN your library lacks, and Ibis looks it up and adds it. |
| **Phone** | Citations and reference lists show on phones and tablets too. |
| **Scripts** | Templater, QuickAdd and Dataview can search and cite through a small API. |

## Ibis does more than this plugin

The plugin is one doorway into Ibis. The same free app, on the same library,
also:

- **Cites in any app.** A shortcut opens the Ibis search over whatever you are
  writing in, and Enter puts the citation there: Google Docs, Pages, Notion,
  Ulysses, email.
- **Keeps Word documents live.** Citations and a bibliography that update and
  restyle, in Zotero's own field format, so Zotero and Ibis can both edit the
  same document.
- **Speaks LaTeX, Typst and Quarto.** BibLaTeX and natbib keys for Overleaf,
  Typst citations, and a Pandoc filter that builds the bibliography.
- **Reads PDFs with real page numbers.** Find words in a reference's PDF and
  cite the printed page, or quote the passage with its pages.
- **Checks your citations.** Compares the keys in a draft with your library.
- **Shares what you cite.** Export a document's sources as BibTeX, RIS,
  CSL-JSON or a reading list, or send a reading pack with the PDFs.
- **Works with AI apps, on your terms.** Claude, ChatGPT, Codex, Cursor and
  VS Code can search and cite from your library. They can add a reference,
  marked as added by AI with Undo, but never change or delete one.
- **Feels at home on a Mac.** Shortcuts, Spotlight, the Services menu, a menu
  bar icon and Control Center.

## What you need

On Mac, Windows or Linux, install [Ibis](https://ibiscite.org/get/) on the
computer where you write. On iPhone, iPad and Android, sync the plugin and
its settings with your vault to read citations and lists as the computer last
showed them.

Obsidian 1.8.7 or later. Your references can be in Zotero (with or without
Better BibTeX), or in a BibTeX, BibLaTeX, CSL-JSON or RIS file.

## What it does not do

- **It does not manage your library.** References stay in Zotero or your
  file. Ibis reads them, and adds a looked-up reference only when you say so.
- **It does not search or insert on phones and tablets.** There it shows
  what a computer with Ibis last read.
- **It does not export Word or PDF.** Copy the note with formatted citations,
  or use Pandoc with the
  [Ibis filter](https://github.com/ibiscite/ibis/blob/main/plugins/pandoc/README.md).
- **It does not work alone.** It needs the Ibis app on the same computer.
- **No account, cloud, ads or tracking.** Nothing leaves your computer unless
  you look a reference up online.

## Get started

1. Install [Ibis](https://ibiscite.org/get/).
2. In Obsidian, open Settings › Community plugins, search for **Ibis**,
   install it and turn it on.
3. Open a note in editing view. Click the Ibis bird in the left ribbon, type
   `@`, or run **Ibis: Insert citation** from the Command palette. You can
   give the command a hotkey in Obsidian Settings.

The plugin reads the libraries you chose in the Ibis app, such as Zotero, so
open Ibis once and pick one. To use a file or Zotero without the app's
choice, name the file under **Library files** or turn on **Zotero** in the
plugin's settings. When you turn the plugin on, it says whether Ibis is ready
or what to do first.

The plugin also comes with Ibis. In the Ibis app, open Settings › Editors ›
Obsidian: it lists the vaults Obsidian knows,
and turning one on installs the plugin there, turns it on and keeps it up to
date. If the vault was already open and Ibis does not appear, reopen the vault
so Obsidian reads the changed plugin settings. On the command line, `ibis obsidian setup --vault ~/Notes`,
`ibis obsidian status`, `update` and `remove --vault FOLDER` do the same. Ibis
checks only vaults you choose. You can also set up or remove a synced copy.
Removing Ibis keeps your notes and the plugin settings in `data.json`. Or copy `main.js`, `manifest.json` and
`styles.css` into `.obsidian/plugins/ibis/` and turn on **Ibis** under
Settings › Community plugins.

## Guide

### Insert a citation

**Ibis: Insert citation** opens a search and inserts Pandoc citations such as
`[@vale2024lanterns]`, unless you chose another format in Ibis. The new
citation briefly lights up in the editor. With reduced motion on, the
highlight stays still until it disappears.

| Key | Does |
| --- | --- |
| Enter | Insert the reference, with any already chosen |
| Shift+Enter | Add it and search for the next one: `[@vale2024lanterns; @fen2023clouds]` |
| Cmd+Enter (Ctrl+Enter) | Open the paper in the Ibis app |
| Option+Enter (Alt+Enter) | Cite differently: add it and type its page, its wording or how the author shows |
| Backspace in an empty search | Take back the last one chosen |

- Type a page or a signal with the search: `see vale lanterns p 12` inserts
  `[see @vale2024lanterns, p. 12]`. A `-` first leaves out the author.
- The details of a reference take the place of the search. They hold its page,
  the words before and after it, and where the author shows: in brackets, in
  the sentence (`@vale2024lanterns`) or left out. The citation below follows as
  you type. Enter inserts it, Shift+Enter keeps the change and goes on
  searching, and Esc goes back. **Link to Its Note** writes
  `[[vale2024lanterns]]`.
- Click a reference above the search, or Tab to it and press Enter, to open its
  details. Its arrows change the order.
- An empty search lists the works this note cites, then those you cite most.
- A DOI, arXiv ID or ISBN no library has gets a **Look up … online** row. Ibis
  shows the entry and, on **Apply**, adds it to your first `.bib` file or
  Zotero. This needs Online actions on in Ibis › Settings › Libraries, as they
  are at first.

**Type `@`** to get suggestions as you write, as in Zettlr. Enter writes
`@vale2024lanterns`. Shift+Enter adds it to a citation in brackets and suggests
the next one: `[@vale2024lanterns; @fen2023clouds]`. Cmd+Enter (Ctrl+Enter)
opens the paper and writes nothing. Option+Enter (Alt+Enter) writes the
citation and opens its details. For one reference in
brackets, type `[@`. If another plugin also answers `@`, set the trigger to
`[@` or `@@`.

**Ibis: Edit citation at cursor**, or right-click a citation, opens it in the
search with its references and locators filled in. Enter applies the edit in
place. If you leave the citation as it was, Ibis keeps its original Markdown.
Use Obsidian's Undo to restore the citation after an edit.

### See citations in style

Each citation shows as the style prints it in this note, with numbers, year
letters and short forms counted across the whole note. The source shows when
the cursor enters it. Red means no library has the reference. Amber means
the style cannot write it, and its tooltip says why.

**Ibis: Choose citation style for this note**, or the palette button in the
panel, searches every style by name, field or journal and writes the note's
`csl` property. A `lang` property, such as `lang: en-GB`, sets the language.
Both work the way Pandoc reads them.

### Reference lists

**Ibis: Insert live reference list** adds a block that rewrites the list
whenever the note changes. It can name its own style and language, and list
several notes, such as a book's chapters, as one manuscript:

````markdown
```ibis-bibliography
style: ieee
lang: en-GB
from: [[Chapter 1]], [[Chapter 2]]
```
````

**Ibis: Insert reference list** writes plain text that stays as it is.

### Check a note

The status bar shows `3 cited · 1 missing`. Click it, or run **Ibis: Show
references in this note**, for a panel listing each reference once with the
lines that cite it, missing ones first. Under a missing key it names the
library key you likely meant, such as `@vale2024lanterns` for a mistyped
`@vale2024lantern`: click it to write that key wherever the note cites the
mistyped one, and **Undo** in the message puts it back. Its buttons copy or
insert the list, choose the style, and copy the note.

### Share a finished note

**Ibis: Copy note with formatted citations** copies the note as a reader
would see it: citations in style, footnotes for footnote styles, and the
reference list at its block or at the end. It pastes with italics into email,
Google Docs or Word, and as Markdown into plain text. If a citation cannot
be formatted, choose it from the list to go there. The clipboard stays as it was.

### Open a reference

Right-click a citation key or use **Open cited reference in Zotero or Ibis**.
If two libraries use the key, choose the paper. For a PDF, Ibis uses the
page in the citation. Without a PDF, Zotero selects the reference.

### Fill in citations later

When you don't remember the source, write a mark such as
`[cite: Rivera, marsh maps, p. 42]` and go on. **Ibis: Fill in the next
citation** opens the search on the next mark with its words typed in, and
Enter writes the citation in its place. The side panel lists every mark in the
note.

### Insert highlights from Zotero

Put the cursor on a key or search for a reference. In **Insert highlights
from Zotero**, press Enter on a highlight to insert it. Use Shift+Enter to
mark several, then Enter on the last one. The first row inserts all highlights
missing from the note. Ibis checks the quoted words, citation and comment
together, so you can quote the same words from different sources or pages.
If you’ve edited a quotation’s citation or comment and Ibis can’t tell which
highlight you used, it shows you the words and leaves them alone. You can
still select individual highlights to insert.

Each quotation has a citation and any comment follows in its own paragraph.
If Zotero gives no page, Ibis tells you and leaves the page out. The words
are yours to edit. Ibis never updates or removes them.

### Quote from a PDF

**Ibis: Quote from a reference's PDF** finds the words you type, shows each
passage that holds them with its printed page, and quotes just those words:
`“Each tide rewrote the edge of the harbour” [@lee2026tidal, p. 42]`. It reads
the PDFs your library links to, on this computer only.

### Reference notes and Bases

**Ibis: Open reference note** opens a note named by the citation key, in
`References` or a folder you choose, made from your template or Ibis's own:
title, authors, year, type, venue, DOI, date added and abstract. It never
changes a note that already exists, and it opens one you already have: a
note whose `citekey` property is the key, or one named `@key` as Zotero
Integration and Citations name them, wherever it is in the vault. **Ibis: Open references base** makes a
[Base](https://help.obsidian.md/bases) of them, newest first. With a reference
note open, the panel lists the notes that cite it.

![The reference note for LeCun, Bengio and Hinton (2015), with its typed properties, cited in two notes](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/citedin.png)

### Phones and tablets

A computer with Ibis keeps each note's styled citations in the plugin's
`data.json`, for the latest 200 notes. Once the vault syncs (Obsidian Sync with
plugin settings, iCloud or git), the phone shows them and the live list, even
after edits on the phone. A citation written on the phone shows as written
until a computer reads the note.

## Settings

- **Library files:** a `.bib`, CSL-JSON or RIS file per line: a full path,
  from `~/`, or in the vault. Empty uses the libraries chosen in the Ibis app.
  A missing file is left out with a notice.
- **Zotero:** also search the local Zotero library, open or closed.
- **Suggest references as you type:** the trigger (`@`, `[@` or `@@`), or off.
- **Libraries in use:** what this vault searches now, and where a new reference
  goes.
- **Citation style:** as in Ibis, or one of the vault's own, with **Browse
  all**. A change in Ibis shows when you come back to Obsidian. **Show
  citations in the style** turns styled display off.
- **Reference notes:** folder and template. A template may use `{{citekey}}`,
  `{{title}}`, `{{authors}}`, `{{year}}`, `{{venue}}`, `{{container}}`,
  `{{publisher}}`, `{{doi}}`, `{{url}}`, `{{abstract}}`, `{{type}}` and
  `{{date}}`, written as `title: {{title}}` in front matter.
- **ibis command:** a full path, if Ibis is not found. The plugin looks in the
  Mac app, on PATH, in the usual local and Homebrew bin directories, and in
  the Linux .deb package's install directory.
  On Windows, extract the ZIP so that `ibis.exe` sits in
  `%LOCALAPPDATA%\Programs\Ibis`, use **Install Command Line Tool** in Ibis to
  add the extracted folder to PATH, or set the full path to `ibis.exe` here.
  Obsidian from Flathub looks for Ibis on the host through `flatpak-spawn` once
  allowed to talk to `org.freedesktop.Flatpak` (in Flatseal or with
  `flatpak override`).

The command path and your citation history stay on each computer. Ibis
manages citation history. Other settings sync with the vault.

With an Ibis older than the plugin needs, a feature says to update Ibis.

## For other plugins and scripts

Templater, QuickAdd, Dataview and your scripts can use
`app.plugins.plugins.ibis.api.v1`:

| Call | Answers |
| --- | --- |
| `search(words, { limit })` | References matching words, a key or a DOI, best first |
| `cite(references)` | The citation as the plugin writes it, for references from `search` or keys such as `"vale2024lanterns"` |
| `pick()` | Opens the picker; the chosen citation's text, or `null` |
| `references(path)` | A note's reference list in its style, one Markdown entry each |
| `written(text, path)` | Each citation in a text and its list, in the style the note names |
| `finished(text, path)` | The text as a finished document reads it, as **Copy note with formatted citations** copies it |

A reference from `search` can carry a page: `cite({ ...found, locator: { term:
"page", value: "12" } })`. In Templater,
`<% await app.plugins.plugins.ibis.api.v1.pick() %>` inserts a citation.

## Privacy and what it runs

- **A program outside Obsidian.** The plugin runs the `ibis` command, which
  comes with the Ibis app. The command connects Obsidian to the Ibis
  engine on your computer for suggestions and the citation picker.
- **Files outside the vault.** Through Ibis, it reads the library files you
  name, your local Zotero library, and a reference's PDF when you quote it.
  The plugin itself does not use Node's `fs`. In the vault it writes only
  reference notes and the base you open.
- **Network, only when you look a reference up.** Ibis asks Crossref or
  DataCite (DOI), arXiv or Open Library (ISBN), and only with Online actions
  on in Ibis. The plugin itself opens no connection.
- **The clipboard, only when you ask** to copy a list or a note. It never
  reads the clipboard.
- **No account, payment, ads or telemetry.**

The plugin is plain JavaScript. Running `node scripts/gen.mjs` in the Ibis
repository joins its source files and the shared picker into `main.js`.
