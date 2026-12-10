# Ibis for Obsidian

Cite from Zotero, BibTeX, CSL-JSON or RIS while you write in Obsidian, and see
each citation and the reference list in the style you choose. The plugin works
with [Ibis](https://ibiscite.org), a free and open-source reference app, which
must be installed on the same computer. It runs on Obsidian for Mac, Windows
and Linux. On a phone or tablet, notes show their citations and reference
lists as a computer with Ibis last read them.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/hero-dark.png">
  <img alt="A note citing Turing, Shannon, LeCun and Vaswani in APA, with the reference list in the side panel and a hover card for Attention Is All You Need" src="https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/hero-light.png">
</picture>

**Ibis: Insert citation** searches your references with the `ibis` command
and inserts the citation at the cursor, in the format Ibis uses for Obsidian:
Pandoc keys such as `[@vale2024lanterns]` unless you chose another in Ibis.
Assign the command a hotkey in Obsidian's settings.

- **Enter** inserts the reference you chose, with any already chosen.
- **Shift+Enter** adds it and clears the search for the next one; Enter then
  cites them all together, in order: `[@vale2024lanterns; @fen2023clouds]`.
  **Backspace** in an empty search takes back the last one.
- **Cmd+Enter** (Ctrl+Enter on Windows and Linux) puts the author in the
  sentence: `@vale2024lanterns`.
- **Alt+Enter** inserts a link to the reference's note, `[[vale2024lanterns]]`.
- A page or a signal typed with the search goes into the citation:
  `see vale lanterns p 12` inserts `[see @vale2024lanterns, p. 12]`. A `-`
  before the search leaves out the author: `[-@vale2024lanterns]`.
- The references chosen wait above the search. Click one to change its page,
  chapter or other place, the words before and after it, or how the author
  shows; its × removes it. The line below them is the citation as it will be
  written.
- An empty search lists the references you cited lately.
- A DOI, arXiv ID or ISBN that no library has gets one row, **Look up …
  online**. Ibis looks it up, shows the entry it would add, and on **Apply**
  adds it to the first `.bib` file under Library files, or else to Zotero. The
  picker then shows the new reference, ready to cite. This needs Online actions
  turned on in Ibis › Settings › Permissions.

If a reference changes in the library before you insert it, Ibis leaves the
note alone and asks you to search again.

**Typing `@`** in a note lists matching references as you type, as Zettlr
does: `[see @vale` then Enter writes `[see @vale2024lanterns`. An `@` alone
offers the works this note cites, then those you cite most, recent ones
first. If another plugin, such as
Natural Language Dates, also answers `@`, set the trigger to `[@` (only inside
square brackets) or `@@` (Enter writes a single `@`).

![Typing @deep lists LeCun, Silver and Krizhevsky; Enter cites LeCun, a page is added, and the citation shows as (LeCun et al., 2015, p. 436)](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/picker.gif)

**Ibis: Edit citation at cursor** opens the picker on the citation the cursor
is in, with each reference, page, signal, words after and author form already
set. Add one, take one back or change one, and Enter writes the new citation
in its place. The command is offered only with the cursor in a citation, and
right-clicking a citation offers it too. It needs an `ibis` command newer
than 0.3.13; an older one says to update Ibis.

Hold the pointer over a citation key such as `@vale2024lanterns`, or over a
citation shown in its style, to see each reference it names, or that no
library has it. The status bar counts what the note cites, `3 cited · 1
missing`; click it, or run **Ibis: Show references in this note**, for a side
panel listing each reference once, with the lines citing it. Keys no library
has come first, and a line number takes you there. The panel follows the
note you are writing, and its buttons copy the list or insert it. A note's
properties, such as a reference note's `doi`, are not counted as citations.

With nothing typed, the picker offers the works this note already cites,
then those you cite most.

In Live Preview and reading view, each citation shows as the citation style
prints it in this note: `(Vale, 2024a, p. 12)`, `[3]`, or a note's number in a
footnote style. Numbers, year letters and later short forms come from the
whole note, as a finished document would have them, and the panel's list
agrees. The source shows when the cursor enters a citation, and on hover. A
citation whose reference is in no library is underlined in red. One the style
cannot write, such as a record whose author list ends in "and others", keeps
its source, underlined in amber, and its tooltip says why. A note's own
`csl` and `lang` properties, as Pandoc reads them (`csl: ieee.csl`,
`lang: en-GB`), choose its style and language. **Ibis: Choose citation style
for this note**, or the palette button in the panel, searches every style Ibis
carries, by name, field or journal, and writes the note's `csl` property. The
Browse all button beside **Citation style** in settings does the same for the
default style. This needs an `ibis` command newer than 0.3.13; with an older
one, citations show as written.

![The note's csl property changes from Chicago to IEEE to Nature to APA, and the citations, a callout and the reference list follow](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/styles.gif)

**A live reference list.** A code block named `ibis-bibliography` shows the
note's reference list in its style and writes it again whenever the note
changes. **Ibis: Insert live reference list** adds one. Lines inside it can
name a style and a language for the list alone, and list several notes, such
as a book's chapters, to number and list them as one manuscript:

````markdown
```ibis-bibliography
style: ieee
lang: en-GB
from: [[Chapter 1]], [[Chapter 2]]
```
````

Keys no library has, and notes that are not found, are named under the list.
**Ibis: Insert reference list** writes the list as plain text instead, which
stays as it is.

**Ibis: Copy note with formatted citations**, or the panel's copy-note
button, copies the note as a finished document reads it: each citation in the
note's style, a footnote style's citations as Markdown footnotes, and the
reference list where its live list stands, or else at the end under
References. Front matter is left out. It goes on the clipboard as Markdown and
as rich text, so it pastes into an email, Google Docs or Word with its
italics.

**Ibis: Quote from a reference's PDF** quotes the reference under the cursor,
or one you search for. Type words from its PDF, and each passage that holds
them is listed with the page it is printed on. Enter writes the words as the
PDF has them, in quotation marks, with the citation and that page:
`“Each tide rewrote the edge of the harbour” [@lee2026tidal, p. 42]`. A PDF
that does not say which printed page a passage is on gets a citation with no
page, and a notice asks you to add it. It reads the PDF files your library
links to, on this computer, with nothing sent anywhere.

**Ibis: Open reference note** opens one note for each reference, named by its
citation key: the key under the cursor, or one you search for, in the folder you choose (`References` unless you change it).
The first time, Ibis makes it from your template or its own: title, authors,
year, type, journal or publisher, DOI, the day it was added, and the abstract.
It never changes a note that is already there. The panel's **note** link opens
the same note.

The properties are typed, so [Bases](https://help.obsidian.md/bases) can sort
and filter them: authors are a list, the year a number and the day added a
date. **Ibis: Open references base** makes a base in the same folder that
lists your reference notes, newest first, with a second view grouped by type.
Change it as you like; Ibis makes it only once.

![The references base: eight reference notes with key, title, authors, year, type and venue, newest first](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/base.png)

With a reference note open, the panel also lists the notes that cite it, as
Backlinks lists the notes that link to one. Any note whose `citekey` property
names a key gets this list.

![The reference note for LeCun, Bengio and Hinton (2015), with its typed properties, cited in two notes](https://raw.githubusercontent.com/ibiscite/obsidian-ibis/main/media/citedin.png)

It needs Obsidian 1.8.7 or later on a desktop and an `ibis` command that
supports `cite --request --for-app` ([install](https://github.com/ibiscite/ibis/blob/main/docs/cli.md#install)).

**On a phone or tablet** there is no `ibis` to run, so the plugin only shows.
Each note a computer with Ibis has read keeps its citations, as its style
prints them, in the plugin's `data.json`, for the latest 200 notes. Once
the vault syncs, with Obsidian Sync's plugin settings, iCloud or git, the
phone shows those citations and the live reference list. Citations are found
again by what they were written as, so edits on the phone keep them. One
written on the phone shows as written until a computer reads the note.
Searching, inserting and the panel need a computer.

## Install

Install [Ibis](https://ibiscite.org) first. Then, in Obsidian, open
Settings › Community plugins, search for **Ibis**, install it and turn it on.

The plugin also comes with Ibis. To install that copy in a vault and turn it on:

```sh
ibis obsidian setup --vault ~/Notes
```

`ibis obsidian status` lists the vaults Obsidian knows and, for those you set
up, whether the plugin is up to date and on. `ibis obsidian update` brings
those copies up to date after Ibis updates, and `ibis obsidian remove --vault
FOLDER` takes it out again, keeping its settings. Ibis records the vaults you
set up in its own settings folder and looks inside no other vault, so a vault
in Documents or iCloud Drive you did not choose never asks for access. Reopen the vault after setup. If
Obsidian is in restricted mode, it asks you to turn on community plugins.

You can also copy `main.js`, `manifest.json` and `styles.css` into
`.obsidian/plugins/ibis/` in your vault, then turn on **Ibis** under
Settings › Community plugins.

## Settings

- **Library files:** a `.bib`, CSL-JSON or RIS file per line, as a full path,
  from `~/`, or in the vault (`References/library.bib`). Empty means the
  libraries chosen in the Ibis app. A file that is not there is left out, and
  a notice names it.
- **Zotero:** also search the local Zotero library, open or closed.
- **Suggest references as you type:** the trigger, `@`, `[@` or `@@`, and a
  switch to turn suggestions off.
- **Citation style:** the style citations show in, and the panel's list.
  **Show citations in the style** turns that off.
- **Reference notes › Folder** and **Template:** where reference
  notes go, and a note in the vault to start them from. The template may use
  `{{citekey}}`, `{{title}}`, `{{authors}}`, `{{year}}`, `{{venue}}`,
  `{{container}}`, `{{publisher}}`, `{{doi}}`, `{{url}}`, `{{abstract}}`,
  `{{type}}` and `{{date}}`. In its front matter each value is written as a
  typed YAML value, so write `title: {{title}}`. **References base** opens
  the base of reference notes.
- **ibis command:** the command's full path. Empty uses the Ibis app's own
  on a Mac, then finds it on PATH or where Ibis (`~/.local/bin`, or the
  Windows app's command alias) and Homebrew put it, since Obsidian opened from
  the Dock or Start menu does not see a terminal's PATH. Obsidian from
  Flathub reaches the computer's `ibis` through `flatpak-spawn` once it may
  talk to `org.freedesktop.Flatpak` (in Flatseal, or with `flatpak override`).

The command's path and the references you cite most stay on each computer, so
syncing a vault through Obsidian Sync, iCloud or git does not carry one
computer's path to another. Every other setting is in the vault's
`data.json` and syncs with it, with the citations kept for phones and
tablets.

To turn the inserted keys into a document, export with Pandoc and the
[Ibis filter](https://github.com/ibiscite/ibis/blob/main/plugins/pandoc/README.md), for example through the Pandoc plugin for
Obsidian.

## For other plugins and scripts

Templater, QuickAdd, Dataview and your own scripts can ask Ibis through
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
"page", value: "12" } })`. In a Templater template,
`<% await app.plugins.plugins.ibis.api.v1.pick() %>` inserts a citation where
the template runs.

## What it runs and reads

- **A program outside Obsidian.** The plugin needs the `ibis` command, which
  comes with the Ibis app, and runs it.
- **Files outside the vault.** Through `ibis`, it searches the library files
  you name and your local Zotero library, to find what you cite, and reads a
  reference's PDF when you quote from it. A reference
  you look up and apply is written to the first `.bib` file you name, or to
  Zotero. The plugin itself reads and writes none of them, and does not use Node's `fs`: Ibis opens each library file you name, and one that is not there is left out with a notice, so it does not stop the rest.
- **Network, only when you look a reference up.** Choosing **Look up … online**
  asks Ibis to resolve that one identifier with the services Ibis lists under
  Settings › Online: Crossref and DataCite for a DOI, arXiv for an arXiv ID,
  Open Library for an ISBN. Ibis sends nothing while Online actions is off,
  which is its default. The plugin itself makes no network requests.
- **The clipboard, only when you ask.** The panel's **Copy** button puts the
  reference list on the clipboard, and **Copy note with formatted citations**
  the whole note. The plugin never reads the clipboard.
- **No account, payment, ads or telemetry.**

The plugin is plain JavaScript with no build step and no dependencies. While
it is on, it keeps one `ibis serve --stdio` running so results follow your
typing, and stops it when Obsidian closes or the plugin is turned off. It
answers searches, hover cards and the panel, which it reads from the note's
text in the editor. It starts `ibis cite` to insert, and `ibis search` only to
explain a search that failed. It reads no library file itself, writes only
the reference notes and the base you open, and opens no network connection.

The plugin sends each chosen item's ID, full `expected_cite` fingerprint, and
any page and signal in the JSON for `ibis cite --request --for-app ID`. Omit
`output` from that request so Ibis supplies the app's format.
