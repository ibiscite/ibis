# Compatibility and limits

With automatic paste on, Enter attempts to paste into the previous app
from a native picker. If the target or permission cannot be verified, Ibis
copies and says why. On Linux, automatic paste starts off. Clipboard managers may
retain copied text. On the
Mac they skip a pasted citation. What was copied before comes back after the
paste, unless that is off in Settings › Citing.

## Interface languages

The Nightly speaks English. Arabic, Chinese, Japanese and Spanish follow with the
first release for all three systems. Citations keep their
style’s language, and text in any script or direction displays as written.

## Platforms: tested and targeted

A passing build does not establish keyboard, display or accessibility
behaviour on another desktop.

The native builds target macOS 27, Windows 10 22H2 and Windows 11,
and GNOME 50 on Ubuntu 26.04 LTS. Other Linux distributions with GTK 4.22,
libadwaita 1.9 and Ubuntu 26.04's glibc or newer may work.

| Platform | Current native build | Evidence |
| --- | --- | --- |
| macOS | Apple silicon Nightly | Release verifies the signed package, runs bundled CLI search and citation, and starts the app. |
| Windows | [WinUI Nightly](../native/windows/README.md) | CI builds WinUI. See [qualification](../native/windows/qualification/README.md) for desktop results. |
| Linux | [GTK Nightly](../native/linux/README.md) | CI builds GTK. The [release test](release-test.md) covers X11 and Wayland. |

Windows and Linux users should install the newest [Nightly](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true):
`Ibis-Windows-x64.exe` or `Ibis-Linux-x64.run`. Ibis 0.3.13 is the last release of the earlier app.

## Cross-platform behavior

Core workflows must give the same results, settings behavior and recovery
options across macOS, Windows and Linux. Each app uses its platform's controls
and shortcuts. Platform-only conveniences extend the shared workflow.

Start testing with a local bibliography and a plain editor. Check formatted
output and citation keys using the same invented references on each platform.
When an integration changes, repeat its handoff with the optional app set up
and unavailable. Check that Ibis explains any missing capability and offers
the available path. Keep app-specific choices scoped so they do not change
the rest of the user's workflow.

## First-citation check

Before a platform's first public test build, install or unpack the candidate
on that desktop and open it from the launcher with a fresh Ibis profile.
Use Welcome to choose `fixtures/website/sample.bib`. Open the picker, find
`vale2024lanterns`, and preview and deliver `(Vale, 2024)` in APA to a blank
editor. Verify the platform's supported copy or paste path. If automatic
paste requires permission, deny it once and check that manual paste works.
Reopen Ibis and confirm it remembers the library. Record the OS, candidate
commit and result with the release notes.

December 2026 local Nightly qualification used the shipped sample.

- A Windows computer ran the unpacked x64 ZIP from `4871c39e0674fb228454be0d2518db86c4df0a28` on Windows 10 build 19045. Native Welcome selected the library. The picker delivered exactly `(Vale, 2024)` to Notepad through direct paste and manual paste, then found the same reference after relaunch. The archive SHA-256 was `a80b48e9acfd912d98717ce12dba7a0557d69ce439d9831fa6fe5d9227bf924e`. Native Windows 11 x64 installation and signed MSIX upgrade still need qualification.
- The amd64 Debian package from `05b93df4b7f334e456633cda216abe003f8b6dff` passed the Release check on Ubuntu 24.04.5 X11. On Ubuntu 26.04.1 Weston Wayland, the packaged launcher reached Welcome, the picker copied exactly `(Vale, 2024)`, and relaunch kept the selected library. The archive SHA-256 was `994bbbb705f52b7b501eec092f4968a09c390057181b7fbaac8d8eb4aa928ea8`. The package showed GNOME's permission prompt. The headless GNOME clipboard control and the candidate both delivered empty input, so the native GNOME package paste path still needs qualification.

## Installation blocks

Use packages from the [official releases](https://github.com/ibiscite/ibis/releases).
On NixOS and other Linux with Nix, the flake builds the app and the command; see [Nix and NixOS](nix.md).

Operating-system signing and updater signatures are separate; see
[code signing](code-signing.md).

- **macOS:** after moving Ibis to Applications, use System Settings › Privacy
  & Security › Open Anyway if Gatekeeper blocks it. Ibis is signed
  with Ibis's own certificate, not Apple's Developer ID, so macOS blocks its
  first opening: open it once, choose **Open Anyway** in Privacy & Security,
  confirm with your password or Touch ID, then click **Open** when macOS asks
  once more
  ([code signing](code-signing.md), [first run](first-run.md)).
  Open Ibis from Applications after copying it off the disk image.
  Automatic paste is on by default. Turn it off during setup to copy only.
  If you leave it on, Ibis asks macOS for access when you finish setup.
  You can decline and paste manually with Command-V.

  To review access, open **System Settings → Privacy & Security**. On macOS
  27.3 or later, check **System & App Protection Override** for Ibis.
  [Apple explains the scope of access](https://support.apple.com/en-us/149699)
  and how to choose specific apps when that option is available. On older
  systems, check **Accessibility** for the copy in Applications. If pasting
  stops after an update, check that the writing app is still allowed.

### Bind a system shortcut

On macOS, `ibis toggle` opens or hides the picker. To select a specific build,
pass its bundle path to `ibis toggle --app PATH`.

For native Linux builds, see the
[GTK shortcut setup](../native/linux/README.md). Historical installer and
shortcut instructions are available with [0.3.13](https://github.com/ibiscite/ibis/blob/v0.3.13/docs/compatibility.md).

## Picker shortcuts

| Build | Default opening shortcut |
| --- | --- |
| Mac | Shift+Command+Y (⇧⌘Y) |
| Windows and Linux X11 | Ctrl+Shift+Y |

On Mac, open Ibis from Applications to show the picker, or click its icon in
the menu bar and choose **Open Ibis**. Change the opening shortcut in
**Settings › Shortcuts**; an explicitly saved shortcut is kept. If Ibis reports
a shortcut conflict, choose **Shortcuts…** from its menu bar icon.

On macOS, letter shortcuts follow the active keyboard layout and its Command
layer. If no key types the letter, Ibis uses its US-key position and says so.
Non-English layout coverage is incomplete. Avoid Ctrl+Alt on Windows layouts
where it acts as AltGr.

## Local Zotero libraries

Ibis supports Zotero 10 or newer, open or closed, for personal and group libraries.
If you have an older version, update Zotero and open your library in
Zotero once before reloading it in Ibis. Better BibTeX is optional. Ibis
reads Zotero’s citation key field and can use Better BibTeX keys for read-only
groups.

## Library files

Files are read-only. Long-lived clients refresh local files after changes;
network/unknown mounts and failed watches require Reload or reopening the
picker. Download online-only files before choosing them. Files must be UTF-8
and at most 64 MiB. Skipped records produce warnings with line numbers.

| File | Citation keys | Notes |
| --- | --- | --- |
| BibTeX/BibLaTeX (`.bib`, `.bibtex`, `.biblatex`) | Entry keys | Of several entries under one key the first is read, as in BibTeX and Biber. |
| CSL-JSON (`.json`, `.csljson`) | Only `citation-key` | `id` identifies a record, not its citation key. |
| RIS (`.ris`, `.txt`) | None | Formatted citations only. |
| [EndNote XML](#endnote) (`.xml`) | None | Formatted citations only. |
| [CSV template](#csv-template) (`.csv`) | None | Formatted citations only. |
| [A folder of PDFs](#a-folder-of-pdfs) | Keys Ibis gives each PDF | Its `ibis-references.bib`, once kept. |

Better BibTeX's **Better CSL JSON** export, with **Keep updated** ticked, is
a CSL-JSON library: add the file in **Settings › Libraries** or pass it with
`--file`, and its `citation-key` fields are the keys. Better CSL YAML and
Pandoc's YAML `references` are not read; export as Better CSL JSON instead.

### JabRef, Mendeley and EndNote files

In **Settings › Libraries**, look under **Found on This Computer** and
choose **Use**. Ibis offers recent JabRef libraries and looks for common
export names such as `My Collection.bib` and `My EndNote Library.xml` in
your home folder, Documents and Downloads. It also checks the top level of
JabRef, Mendeley, Mendeley Desktop, Mendeley Reference Manager and EndNote
folders there. You can choose a file anywhere else. Ibis leaves each
manager's settings alone.

Open a JabRef `.bib` directly. Search a saved group with
`in:"Estuary maps"`. Ibis reads saved memberships and skips dynamic
group queries. For Mendeley, export BibTeX. **Open PDF** follows local
file links in both formats. Keep the linked PDFs in place when moving
an export, including any folders named by relative paths.

For [EndNote](#endnote), export XML. To update a Mendeley or EndNote
export, export again to the same file.

### A folder of PDFs

With no reference manager, a folder of PDFs is a library. Keep it once with
`ibis sources keep --file FOLDER`: Ibis reads each PDF's own details (its
title, authors, journal, date and DOI as the file states them, in a separate
process) and appends one entry per PDF to `ibis-references.bib` in the folder,
with a key and the PDF as its file. Then `--file FOLDER` opens that file like
any `.bib`; Zotero, JabRef and Overleaf import it with its PDFs. Keeping again
adds only new PDFs, never changes an entry and never touches a PDF, so your own
edits to the file stay. If another program creates the bibliography during the
first save, Ibis leaves that file in place and asks you to run Keep again.
Subfolders are read four levels deep. Links and hidden files are left out. A PDF whose details say nothing is still listed and its
text searchable, but it is not cited until its entry has a title, author or
editor: any library's reference without one refuses with `missing-details`.
A DOI printed on a first page is never taken as the PDF's own. Choose the
folder in the Mac library chooser to keep it. Drop a PDF on the picker, or on any page but Library, to match
its kept entry or a reference in the open library. For an unmatched
identifier, Ibis asks before looking it up online. Files dropped on the Library
page are added to it instead, each PDF as a new reference named after its file.

### EndNote

Open an EndNote XML export in the desktop library chooser or with
`--file export.xml`. Ibis reads journal articles, books and book sections.
EndNote exports have no citation keys. Use a formatted style or give the
reference a project key. The built-in [source adapter](source-adapters.md#endnote)
can also read an open EndNote 21 library on macOS with `--source endnote=Invented.enl`.
Allow the program running `ibis` to control EndNote when asked or in System
Settings › Privacy & Security › Automation.

### RIS from a reference manager

Choose Zotero directly or a bibliography manager's `.bib` where available.
For other managers, export RIS and replace that file after library changes.
Ibis reads reference metadata and keeps access dates from `Y2` for every
reference type it reads. Ibis flags conflicting or unreadable access dates
and keeps the reference. RIS notes and attachments are left out. Unknown types
and conflicting titles, years or page ranges skip that record. A `CONF` record
is read as a paper when it names authors, proceedings and a first page, as
IEEE's do; other `CONF` records are skipped. PubMed `.nbib` is not RIS.

### CSV template

Save as UTF-8 CSV with commas or semicolons. The header is case-insensitive;
`type` and `title` are required. Unknown or duplicate columns refuse the file.
Rows with missing required values, unknown CSL types, wrong cell counts or
unclosed quotes are skipped.

| Column | Value |
| --- | --- |
| `type`, `title` | CSL type (for example `book` or `article-journal`) and title. |
| `author`, `editor` | People separated by `;`, as `Family, Given` or a whole organisation name. |
| `issued`, `accessed` | `2026`, `2026-03` or `2026-03-14`; other text stays literal. |
| `container-title`, `collection-title` | Journal/book/site and series. |
| `volume`, `issue`, `page`, `number`, `edition` | Literal values. |
| `publisher`, `publisher-place` | Publisher and city. |
| `DOI`, `ISBN`, `ISSN`, `URL` | Identifiers. Invalid DOI values warn and are omitted. |
| `ibis` | Ibis writes `1` on exported rows. Leave this cell blank for rows you enter yourself. Other values skip the row. |

Ibis writes the same template with `ibis cite KEY --format csv`, in reference
packs (`References.csv`) and from the app's Export menu. It writes every
column, with dates as `YYYY-MM-DD`, and puts `'` before a cell that starts
with `=`, `+`, `-` or `@`, so spreadsheets keep it as text.

Keep the `ibis` column when rearranging or removing columns. On rows marked
`1`, Ibis removes the added apostrophe and reads its encoded names and date
ranges. Without the marker, it reads ordinary spreadsheet text, preserving
literal apostrophes, organisation names and dates such as `~2019/2021`.

```csv
type,title,author,issued,container-title,volume,page,DOI
article-journal,Invented tides,"Doe, Jane; Roe, Rafael",2026-03-14,Journal of Invented Studies,12,101-118,10.0000/invented.1
```

## Writing apps

`ibis outputs` lists shipped outputs and forms. This table explains what the
text means; it is not certification of every writing app.

| Destination | Output | Requirement |
| --- | --- | --- |
| Markdown, Quarto, R Markdown (RStudio, Positron), Obsidian | Pandoc keys | Matching bibliography when building the document, or the [Ibis filter](#pandoc-quarto-and-obsidian). |
| LaTeX (TeXShop, TeXstudio, Texifier), Overleaf | BibLaTeX, Natbib or LaTeX keys | Matching project `.bib`. |
| Typst | Typst keys | Matching bibliography. |
| Google Docs | Citations that update, or formatted text | The [Ibis sidebar](../plugins/google-docs/README.md) in the document, or paste. |
| Pages, Notion, email | Formatted text | Paste into the document or message. |
| Zotero RTF/ODF Scan add-on | `scannable-cite` markers | References read from Zotero; the separate RTF/ODF Scan add-on, not Zotero's built-in RTF Scan, reads these five-field markers. Not yet qualified end to end. |

Use **Choose Document for Citations** in the picker to select a saved LaTeX,
Markdown, Quarto or Typst manuscript that names one `.bib` in the same folder.
Press **Use Library** to cite from it for this opening. With Citation history on, Ibis
remembers a fingerprint of each path on this computer. Clear citation history
to forget these choices. When you use the shortcut over
a manuscript, the empty picker can offer the bibliography it names, also the
first time. You decide each time, and a new manuscript you leave alone is
offered three times while Ibis runs.

The Mac uses the focused window’s document URL with existing Accessibility
access. On Windows, Word can report a saved file in the captured window.
On GNOME Wayland, the active AT-SPI window itself must supply a document
URL. If the app gives only a title, you use X11, or the file or bibliography
has moved, use **Choose Document for Citations** again.

The Before and After fields preserve literal `<` and `>` in LaTeX citation notes.

Ibis also writes org-cite, MyST, ConTeXt, `[[@key]]` wiki links and other key syntaxes. Supported
forms and field losses depend on the output. Numeric styles give an
unnumbered reference entry; note styles give a full first note. Ibis cannot
determine a document's numbering, ibid. or year-letter disambiguation.
These limits apply to fixed text. For editable fields and footnotes, see
[Word and LibreOffice](#word-and-libreoffice).
Formatted text is checked against what Zotero's own Quick Copy gives for 297
invented records in each curated style, read from Zotero and from an exported
CSL-JSON file; [every difference](../fixtures/zotero/quick-copy/README.md) is
listed. As in Zotero, URLs and DOIs are links in formatted HTML, and a copied
bibliography keeps its style's hanging indent and line spacing when pasted.
In Word for Mac, a pasted APA bibliography keeps its half-inch hanging indent
and double spacing on every entry, the last included, from the HTML and from
the RTF alone.
Tests prove that Ibis writes the markers the add-on documents
(`{ prefix | Author, Year | locator | suffix | zu:0:KEY }`, `zg:GROUP:KEY` for a group); they do not
prove that a scan turns them into live Zotero citations in a particular
Zotero, add-on or word-processor version. Zotero's built-in RTF Scan reads
author-date placeholders such as `{Smith, 2009}` instead.

In a browser on macOS or Windows, the website in front chooses the format
when Ibis can read its site name: Overleaf and the Typst web app take keys,
Google Docs, Gmail and Outlook on the web take formatted text, and a format you
choose on any site is remembered for that site. Without the macOS
Accessibility permission, on Linux, or when the site cannot be read, the
browser is one app.

On Linux the app in front chooses the format too: Ibis knows common writing
apps by their Flathub ID or, for a distribution package, by their program
name. Obsidian, Typora, Zettlr, VS Code, VSCodium, Sublime Text, Zed, RStudio
and Positron take Pandoc keys; TeXstudio, Texmaker, Kile, TeXworks and Setzer
take BibLaTeX keys; Logseq takes `[[@key]]`; LibreOffice, ONLYOFFICE, AbiWord,
Calligra Words, mail apps (Thunderbird, Evolution, Geary, KMail) and browsers
take formatted text. An app Ibis does not know, such as another code editor,
takes keys by default. If you chose **Anywhere** in Welcome, unlisted apps
use your document style instead. The desktop still decides whether Enter pastes,
except in terminals (Ptyxis, GNOME Terminal, Console, Konsole and others),
where Ctrl+V would not paste and the citation is copied instead.

### Word and LibreOffice

Paste gives fixed text that never updates. Editable citations keep the
citations and the bibliography updating. Ibis writes them in Zotero's own
format, so Zotero and Ibis can each refresh a document the other wrote.

| What you have | How to insert editable citations |
| --- | --- |
| Word, any library Ibis reads | Use the Mac or Windows picker's **Paste into Word**, the Word pane, or `ibis word insert`. On Mac, allow Ibis to control Word in Privacy & Security → Automation. [Details](../plugins/word/README.md) |
| Zotero | The picker, or Zotero's own toolbar in Word or LibreOffice, in the same document. |
| Zotero with Better BibTeX | The same. Better BibTeX supplies keys. |
| LibreOffice, any library Ibis reads | **Settings › Editors › LibreOffice › Add to LibreOffice** hands LibreOffice the Ibis add-on, and LibreOffice asks before installing it. In Writer, the picker then inserts editable citations where you type, and the **Ibis** menu adds a bibliography or refreshes every citation. One Undo takes back each change. Flatpak and Snap LibreOffice are not covered yet. [Details](../plugins/libreoffice/README.md) |

The picker inserts into the Word window it opened for. If the window or
selection changes or Word refuses the insertion, reopen the picker and
choose **Copy** for fixed text. If Word might already have inserted a field,
check the document before retrying.

Word keeps an add-in it was not given from the Office Store for one session
only: since Word's late-2026 updates, the Ibis buttons can be gone after Word
restarts ([office-js #6973](https://github.com/OfficeDev/office-js/issues/6973)).
Open Ibis once from **Add-ins > Developer Add-ins** after Word starts; the
buttons then stay until Word quits. On a Mac, macOS can also keep Ibis from
updating Word's copy of the add-in: Settings › Editors › Word then says so, and **Show
Files** opens both folders so you can drag the new `ibis-word.xml` onto the old
one in Finder.

## A .bib Zotero keeps current

For LaTeX, Pandoc or Overleaf, a Zotero user can have the Better BibTeX
plugin rewrite a `.bib` whenever the library changes. In Zotero, export the
library or a collection as **Better BibLaTeX** (biblatex and Biber) or
**Better BibTeX** (natbib and pdfLaTeX) and tick **Keep updated**. Ibis
never installs the plugin or sets up the export; it shows where things stand in
**Settings › Libraries**, in the Zotero library's details:

| Keep a .bib current | Meaning |
| --- | --- |
| Better BibTeX is not installed | **How** opens Better BibTeX's installation page. |
| No automatic export yet | **How** opens Better BibTeX's page on automatic export. |
| Better BibTeX keeps it current | Lists the files its exports rewrite. |

Ibis reads such a file like any `.bib` but never changes it: adding a
reference, appending a project's citations, `ibis bib fix`, `replace` and
`merge` refuse it, because the next export would undo the change. Add
references in Zotero instead, or let Ibis keep a `.bib` of its own with
`ibis bib export`. Ibis finds the exports in Zotero's preferences file, so
a new export counts once Zotero has saved that file.

### A .bib Ibis keeps of your libraries

To keep one `.bib` of every library Ibis opens, choose a file in **Settings ›
Libraries › More options › Keep a .bib of Your Libraries**, or run
`ibis bib export --all --to FILE`. Ibis writes every reference that has a
citation key, sorted by key, and rewrites the file after a picker turn finds
the libraries changed. It never writes over a `.bib` it did not write, and a
file that is already current is left untouched, so a synced folder sees no
edit. Zettlr, Typst, VS Code, Neovim, Emacs and Pandoc can read that file. A
Zotero reference needs a citation key, which Better BibTeX gives it.

## Editors (Cite as You Write)

In **Settings › Editors**, turn on **Cite from your editor**. Use **Copy
Address** and paste it into your editor extension's Cite as You Write URL
setting. The extension requests the citation format in its query. With Ibis
running, invoke a citation from the editor, choose a reference in the picker
and press Enter to send it in the editor's format.
Escape closes the picker and cancels the request.

The address works on this computer. Turning the switch off and back on
creates a new address. Add `?format=` and one of these to choose what comes
back:

| `format` | Writes |
| --- | --- |
| `pandoc` (the default) | `@key`; add `&brackets=true` for `[@key]` |
| `latex` or `cite` | `\cite{key}` |
| `biblatex` | `\autocite{key}`; `&command=parencite` or `textcite` for those |
| `natbib`, `citep`, `citet` | `\citep{key}`, `\citet{key}` |
| `typst` | `@key` |
| `mmd` | MultiMarkdown `[#key][]` |
| `asciidoctor-bibtex` | `cite:[key]` |
| `scannable-cite` | a Zotero ODF Scan marker, `{ \| Author, 2026 \| \| \| zu:… }` |
| `json` | the chosen keys as JSON, `[{"citationKey":"key"}]` |
| `formatted-citation`, `formatted-bibliography` | text in your citation style |

`&clipboard=true` also puts the citation on the clipboard.

### Editors without an extension

Any editor that can run a command and insert what it prints can use the
address with `curl`. Below, `ADDRESS` is the one **Copy Address** gives. Each
binding opens the picker; Enter inserts the citation and Escape inserts nothing.

- **Neovim**, in `init.lua`:
  ```lua
  vim.keymap.set("i", "<C-g>c", function()
    local cite = vim.fn.system({ "curl", "-s", "ADDRESS?format=pandoc&brackets=true" })
    if vim.v.shell_error ~= 0 or cite == "" then return end
    local buffer, glow = vim.api.nvim_get_current_buf(), vim.api.nvim_create_namespace("ibis")
    local row, column = unpack(vim.api.nvim_win_get_cursor(0))
    vim.api.nvim_put({ cite }, "c", false, true)
    vim.api.nvim_buf_set_extmark(buffer, glow, row - 1, column, { end_col = column + #cite, hl_group = "IncSearch" })
    vim.defer_fn(function() pcall(vim.api.nvim_buf_clear_namespace, buffer, glow, 0, -1) end, 800)
  end)
  ```
- **Vim**: `inoremap <C-g>c <C-r>=system('curl -s "ADDRESS?format=pandoc&brackets=true"')<CR>`
- **Emacs**:
  ```elisp
  (defun ibis-cite ()
    (interactive)
    (require 'pulse)
    (let ((start (point)) (pulse-flag nil))
      (insert (shell-command-to-string "curl -s 'ADDRESS?format=latex'"))
      (pulse-momentary-highlight-region start (point))))
  ```
- **Helix**: `:insert-output curl -s "ADDRESS?format=pandoc&brackets=true"`, or bind it to a key in `config.toml`.
- **Zed, Sublime Text, Kate and others**: run the `curl` line from a task or
  shortcut with `&clipboard=true`, then paste.

In Neovim and Emacs the new citation is marked for a moment, or until the next
key. The mark is not part of the text and adds no Undo step.

Editors that complete keys from a `.bib`, such as LaTeX Workshop in VS Code,
citar in Emacs, VimTeX or telescope-bibtex in Neovim, and Zettlr, can read
[the `.bib` Ibis keeps](#a-bib-ibis-keeps-of-your-libraries) instead, so their
completion sees every library Ibis opens. The Neovim and Emacs recipes were run
in Neovim 0.9 and Emacs 29 on Linux with a stand-in address. The others follow
the editors' own documentation and have not yet been checked.

| Client | Status |
| --- | --- |
| Citation Picker for Zotero 0.2.1, VS Code | Works. In its **Port** setting, paste the address followed by `?format=pandoc`. |
| Zotero Integration 3.2.1, Obsidian | Cannot connect: it takes only a port number, not an address. Use the [Obsidian plugin](#pandoc-quarto-and-obsidian). |

Citation Picker for Zotero was checked in VS Code 1.149 on macOS on
2026-12-08, with invented references and the picker answered through its
protocol: Markdown, LaTeX and formatted citations, two references in one
citation, a search in Japanese and Escape all inserted what was chosen or left
the document unchanged. A wrong token or Ibis closed left the document
unchanged. Zotero Integration's other commands read notes, attachments and
collections from Zotero itself, which Ibis does not serve.

## Pandoc, Quarto and Obsidian

Two small plugins in the repository run the `ibis` command and hold no
citation logic of their own:

- The [Pandoc and Quarto filter](../plugins/pandoc/README.md) fills in the
  references a document cites from the libraries Ibis reads, Zotero
  included, before citeproc formats them (in Quarto, with `citeproc: true`).
  A project's own `bibliography` and `references` win over it. It needs
  Pandoc 3.1.1 or later.
- The [Obsidian plugin](../plugins/obsidian/README.md) adds **Insert
  citation**, which searches with Ibis and inserts the citation in the format
  Ibis uses for Obsidian: one reference or several, with a page and a signal
  such as "see" typed after the search, words after the page, the author in
  the sentence or left out, a live preview of what it will write, and the
  references cited lately. Typing `@` in a note suggests references, and
  **Edit citation at cursor** reopens a citation with all its parts. A hover
  card and a side panel show what a note cites and mark keys no library has,
  and each reference can have a note made from a template. Live Preview and
  reading view show each citation as the chosen style prints it in that note,
  numbered and lettered as the whole note is, with the note's reference list
  to match; a note's `csl` and `lang` properties choose its style. If the selected
  reference changes while citing, Ibis asks you to search again and leaves the
  note alone. On desktop you can open a cited reference and insert Zotero
  highlights. Phones and tablets show citations and lists as a computer last
  showed them when you sync the plugin and its settings. The plugin is not yet in
  Obsidian's community directory. Settings › Editors › Obsidian, or `ibis obsidian setup --vault FOLDER`, installs the copy
  that comes with Ibis and turns it on; Obsidian from Flathub or the Snap Store
  is found too, and `ibis obsidian update`
  keeps the copies in the vaults set up from Ibis current, looking inside no
  other vault. It leaves a newer copy, such as one Obsidian updated, as it is.

Zettlr, Typora, iA Writer, Logseq and Ulysses have no plugin interface for
Ibis. The Ibis picker pastes Pandoc keys into each of them, and into Logseq a
`[[@key]]` page link, the page name Logseq's Zotero import gives a reference
(see [Writing apps](#writing-apps)). Zettlr's own `@` completion reads a `.bib` or
CSL-JSON file: point it at [the `.bib` Ibis keeps of your
libraries](#a-bib-ibis-keeps-of-your-libraries), or at a Better BibTeX export
Zotero keeps current. Neither has been checked by hand in
Zettlr yet.

LyX takes a citation through its LyXServer pipe, as JabRef and Zotero's LyX
tools use it. Turn the server on in LyX's **Preferences › Paths › LyXServer
pipe** (for example `~/.lyx/lyxpipe`) and restart LyX. With LyX in front,
Enter in the picker then sends `citation-insert` with the chosen keys, and LyX
makes a real citation inset at its cursor; the citation is on the clipboard
too. Ibis reads the pipe from LyX's preferences, or uses the `.lyxpipe` in
LyX's user folder (`~/.lyx`, `~/.config/LyX`, or for the Flathub build its
folder under `~/.var/app/org.lyx.LyX`), and never changes them. The citation
goes to the LyX build in front, and when LyX answers that it could not insert
one, as with no document open, the citation is pasted as text instead. With the server off, or a
reference without a citation key, the picker pastes the citation as text, as
in any other app. This is checked against a stand-in pipe; it has not yet been
checked by hand in LyX.

`fidelity.rs` renders a document through Pandoc 3.1 twice, once from the
`.bib` and once through the filter, and requires the same text.
`obsidian.rs` runs the plugin's own tests against the built command with a
stand-in for Obsidian's interface. Quarto 1.11 was checked by hand on macOS on
2026-11-28: with `citeproc: true` in the front matter, the references came from
a `.bib` named in `ibis:` and `@fig-plot` stayed a figure cross-reference.
The plugin was checked in Obsidian 1.15.1 on macOS on 2026-12-08 with
invented references: it inserted the chosen key from a `.bib` and from a
Better CSL JSON file, found a Japanese title, left the note unchanged on
Escape, showed the reason for a missing file in its list, and inserted nothing
when the reference's title or key changed after it was shown. RStudio is not
yet checked.

## What the tests establish

[Testing](../GUIDE.md#test) describes the current native assertions.
A completed passing run establishes only its recorded scope. Hosted X11,
builds and protocol fakes do not prove native Wayland, screen-reader speech,
mixed-DPI displays, cloud/network provider behaviour or every editor.
