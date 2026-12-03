# Compatibility and limits

On macOS and Windows, Enter attempts to paste into the previous app. If the
target or permission cannot be verified, Ibis copies and says why. Linux
copies; paste it yourself. Clipboard managers may retain copied text; on the
Mac they skip a pasted citation, which stays on the clipboard unless
Settings › General › Pasting restores what was copied before.

## Interface languages

The Nightly and the next release speak English only until the interface
wording is frozen for the first numbered release; German and Arabic, which
0.3.13 still has, return then
([0073](decisions/0073-milestones-and-zotero-documents.md)). Citations keep their
style’s language, and text in any script or direction displays as written.

## Platforms: tested and targeted

A passing build does not establish keyboard, display or accessibility
behaviour on another desktop.

Ibis supports macOS 26 and 27, Windows 10 22H2 and the latest Windows 11, and
Ubuntu 26.04 LTS. Other Linux distributions with Ubuntu 26.04's glibc or newer
may work but are not tested. The window is deliberately narrow before the
beta and will widen later ([0074](decisions/0074-latest-os-first.md)). The
latest version of each comes first: macOS 27, Windows 11 and Ubuntu 26.04 with
GNOME.

| Platform | Packages | Primary version | Automated native scope |
| --- | --- | --- | --- |
| Windows | x64, Windows 10 22H2 and 11 | Windows 11, latest | Windows Server 2025 hosted runner (no Windows 11 hosted image exists), installation and native journey. |
| macOS | Apple silicon on macOS 26 and 27; Intel on macOS 26, its last version | macOS 27 | macOS 27 Apple silicon hosted runner. Intel is cross-built, without an installed-app test. |
| Linux | x64, built on Ubuntu 22.04 | Ubuntu 26.04 LTS, GNOME | Ubuntu 26.04, Xvfb/Openbox: `.deb` picker smoke and extracted AppImage startup. Native Wayland desktops are not qualified. |

Ibis Nightly ships the native app for each system: a Mac disk image,
`Ibis-Windows-x64.zip` for Windows x64 and `Ibis-Linux-x64.deb` for Ubuntu
26.04 x64. Each Nightly build is unpacked or installed and its command line
and picker are run before it is published. Only the Mac Nightly updates
itself; on Windows and Linux, download the newest file to update. Unpack the
[Windows zip](../native/windows/package/README.md) and keep the folder together;
install the [Linux package](../native/linux/deb/README.md) with
`sudo apt install ./Ibis-Linux-x64.deb`. The numbered release for Windows and
Linux is the [newest numbered release](https://github.com/ibiscite/ibis/releases/latest).

The [WinUI 3 picker](../native/windows/README.md) opens an invented library
until you choose one. Its [qualification record](../native/windows/qualification/README.md)
tracks hosted keyboard and UI Automation evidence, Windows 10 and 11 desktop
acceptance, and NVDA speech separately. The Windows package row above refers
to the released desktop app.

On Windows 11 the same app is also built as a Microsoft Store package; it is
not in the Store yet. The package identifies its edition as Ibis
and lists Ibiscite as the publisher. That copy updates through the Store, starts at login
through Windows' startup task and puts `ibis` on PATH itself, so About says the
updater is off. Both copies keep one settings folder, so switching keeps your
choices. From Ibis 0.4.0, uninstalling the installer copy leaves that folder in
place when the Store copy is already installed; install the Store copy first.
With an older installer copy, leave "Delete app data" unticked when you
uninstall it. Windows 10 keeps the installer.

Windows needs Microsoft Edge WebView2. The installer downloads it when
missing; that step needs internet access. Its Microsoft update service is
separate from Ibis's update consent. Install WebView2 in advance for offline
setup.

## Installation blocks

Use packages from the [official releases](https://github.com/ibiscite/ibis/releases)
or [build with Nix](nix.md) (CLI on Linux/macOS, desktop on Linux, both x86_64
and aarch64).
Operating-system signing and updater signatures are separate; see
[code signing](code-signing.md).

- **macOS:** after moving Ibis to Applications, use System Settings › Privacy
  & Security › Open Anyway if Gatekeeper blocks it. Ibis Nightly is signed
  with Ibis's own certificate, not Apple's Developer ID, so macOS blocks its
  first opening: open it once, choose **Open Anyway** in Privacy & Security,
  confirm with your password or Touch ID, then click **Open** when macOS asks
  once more
  ([code signing](code-signing.md)).
  Open Ibis from Applications after copying it off the disk image. To allow
  pasting, turn on that copy in **Accessibility**. If it is missing, click
  **+** below the app list, choose the file and folder shown on the Ibis card,
  and click **Open**. **Show in Finder** locates the same copy. If Ibis still
  asks after you switch it on, quit and reopen Ibis. Until the grant is visible,
  Ibis copies citations for Command-V. If macOS turns off the grant during a
  Nightly update, Ibis opens Accessibility and its card after the restart,
  but only when the build it updated from had recorded the grant as on. If
  pasting stops after an update, turn Ibis Nightly on again in Accessibility,
  or add it with **+**.
- **Windows:** SmartScreen may offer More info › Run anyway. If system or
  organization policy blocks the unsigned installer, ask the administrator;
  keep security protections enabled.
- **AppImage/FUSE:** use the `.deb` on Debian/Ubuntu or run
  `APPIMAGE_EXTRACT_AND_RUN=1 ./Ibis-Linux.AppImage`. CI checks extracted
  startup, not the full picker through that fallback.
- **Missing `libGLESv2.so.2`:** AppImage needs system graphics libraries. On
  Debian/Ubuntu, `libgles2` and `libegl1` supply them. The `.deb` declares
  WebKitGTK dependencies.

## Linux shortcuts and tray

X11 uses a global shortcut through XKB. Wayland uses the XDG GlobalShortcuts
portal, preferring Ctrl+Shift+Y. Settings › Shortcuts shows the trigger the
desktop reports. Change… uses portal version 2; version 1 points to desktop
settings. Ibis does not save a portal trigger.

Missing permission, cancellation, session loss or an unusable trigger shows
binding instructions. Restart Ibis to retry; it does not poll or retry consent
in the background. Private-bus tests exercise protocol behaviour, not real
GNOME, KDE, Sway or Hyprland focus and consent.

Some desktops have no tray icon. The launcher, picker and More › Quit remain
available. Closing the picker hides it.

### Bind a system shortcut

`ibis toggle` starts the desktop app if needed, shows a hidden picker or hides
an open one, including a pinned picker. On Mac, both the bundled and standalone
CLI can toggle the native picker. The command succeeds when the app handles the
request. To choose a native Mac build, pass its app bundle path to
`ibis toggle --app PATH`. The Tauri Mac launcher also accepts an app name.
On Linux, bind the desktop executable directly if preferred:

```sh
ibis-desktop toggle
# AppImage: use its absolute path
"/path/to/Ibis-Linux.AppImage" toggle
```

Add that command to your desktop's custom shortcuts and choose an unused
combination. Use an absolute path if its PATH differs from your terminal.
Sway can use `bindsym --no-repeat Ctrl+Shift+y exec ibis toggle`.
Test closed → visible → hidden → visible with the same build/channel.

## Picker shortcuts

| Build | Default opening shortcut |
| --- | --- |
| Mac numbered preview (Ibis) and native Mac Nightly (Ibis Nightly) | Shift+Command+Y (⇧⌘Y) |
| Windows and Linux X11 | Ctrl+Shift+Y |

Open native Ibis Nightly from Applications to show the picker. On either Mac
build, you can also click its icon in the menu bar and choose **Open Ibis**.
Change the opening shortcut in **Settings →
Shortcuts**; an explicitly saved shortcut is kept. If Mac Nightly reports a
shortcut conflict, choose **Shortcuts…** from its menu bar icon. If you run Ibis
and Ibis Nightly together, give each app its own shortcut.

On macOS, letter shortcuts follow the active keyboard layout and its Command
layer. If no key types the letter, Ibis uses its US-key position and says so.
Non-English layout coverage is incomplete. Avoid Ctrl+Alt on Windows layouts
where it acts as AltGr.

## Library files

Files are read-only. Long-lived clients refresh local files after changes;
network/unknown mounts and failed watches require Reload or reopening the
picker. Download online-only files before choosing them. Files must be UTF-8
and at most 64 MiB. Skipped records produce warnings with line numbers.

| File | Citation keys | Notes |
| --- | --- | --- |
| BibTeX/BibLaTeX (`.bib`, `.bibtex`, `.biblatex`) | Entry keys | Duplicate keys make all entries under that key unavailable. |
| CSL-JSON (`.json`, `.csljson`) | Only `citation-key` | `id` identifies a record, not its citation key. |
| RIS (`.ris`, `.txt`) | None | Formatted citations only. |
| [CSV template](#csv-template) (`.csv`) | None | Formatted citations only. |
| [A folder of PDFs](#a-folder-of-pdfs) | Keys Ibis gives each PDF | Its `ibis-references.bib`, once kept. |

### A folder of PDFs

With no reference manager, a folder of PDFs is a library
([0061](decisions/0061-a-folder-of-pdfs-and-one-resolve.md)). Keep it once with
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
A DOI printed on a first page is never taken as the PDF's own. The desktop app
does not open folders yet.

### EndNote

Ibis reads EndNote 21 through its built-in [source adapter](source-adapters.md#endnote):
an open library on macOS (`--source endnote=Invented.enl`) or an XML export on
every system (`--source endnote=export.xml`). Journal articles, books and book
sections are read; other types are skipped and named. EndNote has no citation
keys, so citations are formatted, and key outputs refuse. The desktop app does
not read EndNote yet. On macOS, allow the program running `ibis` to control
EndNote when asked, or later in System Settings › Privacy & Security ›
Automation.

### RIS from a reference manager

Choose Zotero directly or a bibliography manager's `.bib` where available.
For other managers, export RIS and replace that file after library changes.
Ibis reads reference metadata and keeps access dates from `Y2` for every
reference type it reads. Ibis flags conflicting or unreadable access dates
and keeps the reference. RIS notes, attachments, abstracts and keywords are left
out. Unknown types and conflicting titles, years or page ranges skip that
record. Scopus `CONF` records are skipped. PubMed `.nbib` is not RIS.

### CSV template

Save as UTF-8 CSV with commas or semicolons. The header is case-insensitive;
`type` and `title` are required. Unknown or duplicate columns refuse the file.
Rows with missing required values, unknown CSL types, wrong cell counts or
unclosed quotes are skipped.

| Column | Value |
| --- | --- |
| `type`, `title` | CSL type (for example `book` or `article-journal`) and title. |
| `author`, `editor` | People separated by `;`, as `Family, Given` or a whole organisation name. |
| `issued` | `2026`, `2026-03` or `2026-03-14`; other text stays literal. |
| `container-title`, `collection-title` | Journal/book/site and series. |
| `volume`, `issue`, `page`, `number`, `edition` | Literal values. |
| `publisher`, `publisher-place` | Publisher and city. |
| `DOI`, `ISBN`, `ISSN`, `URL` | Identifiers; invalid DOI values warn and are omitted. |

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
| Word, LibreOffice, Google Docs, Pages, email | Formatted text | Static citations; they do not join a managed bibliography or update with a document's style. |
| Zotero RTF/ODF Scan add-on | `scannable-cite` markers | References read from Zotero; the separate RTF/ODF Scan add-on, not Zotero's built-in RTF Scan, reads these five-field markers. Not yet qualified end to end. |

The Before and After fields preserve literal `<` and `>` in LaTeX citation notes.

Ibis also writes org-cite, MyST, ConTeXt and other key syntaxes. Supported
forms and field losses depend on the output. Numeric styles give an
unnumbered reference entry; note styles give a full first note. Ibis cannot
determine a document's numbering, ibid. or year-letter disambiguation.
The picker does not inspect the document, edit live citation fields or place
footnotes.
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

## Editors (Cite as You Write)

Switch on Settings › Citations › Cite from your editor, copy its address and
configure the editor's full CAYW URL. A client that accepts only a Zotero port
cannot use it. [Supported parameters](parity.md#better-bibtex-cite-as-you-write)
are listed separately.

Requests reconstructed from VS Code Citation Picker for Zotero 0.2.1 are
replayed by `cayw_clients.rs`. This is protocol evidence, not an interactive
VS Code acceptance test. Its Check Connection and PDF commands require
Better BibTeX JSON-RPC, which Ibis does not provide.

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
  Ibis uses for Obsidian. If the selected reference changes while citing,
  Ibis asks you to search again and leaves the note alone. It runs on Obsidian's desktop apps only and is not
  yet in Obsidian's community directory, so it is installed by copying two
  files.

`fidelity.rs` renders a document through Pandoc 3.1 twice, once from the
`.bib` and once through the filter, and requires the same text.
`obsidian.rs` runs the plugin's own tests against the built command with a
stand-in for Obsidian's interface. Quarto 1.11 was checked by hand on macOS on
2026-11-28: with `citeproc: true` in the front matter, the references came from
a `.bib` named in `ibis:` and `@fig-plot` stayed a figure cross-reference.
RStudio and the Obsidian app are not yet checked.

## What the tests establish

[Testing](testing.md#native-journeys-and-installed-updates) describes the current native assertions.
A completed passing run establishes only its recorded scope. Hosted X11,
builds and protocol fakes do not prove native Wayland, screen-reader speech,
mixed-DPI displays, cloud/network provider behaviour or every editor.
