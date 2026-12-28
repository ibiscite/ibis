<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/exports/ibis-logo-on-dark.svg">
    <img src="brand/exports/ibis-logo.svg" alt="Ibis" width="240">
  </picture>
</h1>

<p align="center"><strong>Your next citation, a shortcut away.</strong><br><a href="https://ibiscite.org">ibiscite.org</a></p>

Ibis is a free app that searches your reference libraries and gives you a
citation where you write. Library search and citation formatting work offline.
Ibis has no account or telemetry. Optional online actions send the identifier
or link you ask Ibis to look up, check, or archive.
[Privacy](PRIVACY.md) explains each data flow.

## Install

### Mac

Ibis is a native Mac app for Apple silicon, on macOS 27. It has two
update channels: Nightly, built from the latest changes, and numbered releases.
Both are the same app, so installing one replaces the other. The native app
ships on the Nightly channel for now.
Download the disk image from the [newest Nightly](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true).
On an Intel Mac, use the [latest numbered release](https://github.com/ibiscite/ibis/releases/latest).

1. Open the disk image and drag Ibis to Applications.
2. Open it from Applications. It is signed with Ibis's own certificate, not
   Apple's, so macOS blocks the first opening. Choose System Settings ›
   Privacy & Security › Open Anyway and confirm with your password or Touch
   ID. When macOS asks once more, click **Open**. [Step by step](docs/first-run.md).
3. The picker opens. Choose Zotero or a library file. If Ibis finds no
   library, press Return to practise with sample references.
4. Your first real paste asks for Accessibility: turn on Ibis in the
   list. Until then Ibis copies the citation for ⌘V.

Updates download in the background, with no switch. A downloaded update
installs by itself and restarts Ibis while you are not using it, or
at once when you close the picker and choose **Restart to Update** in the
menu bar. If macOS turns off paste permission during an update, Ibis opens
Accessibility after the restart, but only when the build it updated from had
recorded the permission as on. If pasting stops after an update, open System
Settings › Privacy & Security › Accessibility and turn Ibis on, or add
it with **+** ([installation help](docs/compatibility.md#installation-blocks)).
To report a problem, open Settings and choose Help › **Copy Diagnostics**,
then paste it into the report.

### Other systems

Every release is an early preview.
See [how to recognise official Ibis](TRADEMARKS.md#how-to-recognise-official-ibis).

Take the newest [Nightly](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true).

- Windows 10 (22H2) and 11: open `Ibis-Windows-x64.exe`.
- Ubuntu 26.04: allow `Ibis-Linux-x64.run` to run as a program, then run it.

Both install for you alone, without administrator rights. [ibiscite.org/get](https://ibiscite.org/get/) downloads the same files.

On NixOS or with Nix, `nix run github:ibiscite/ibis` builds the GTK app. See [Nix and NixOS](docs/nix.md).
For KDE Plasma, see [Linux desktops](docs/linux-desktops.md).
On Arch Linux or Omarchy (Hyprland), see [Arch, Omarchy and Hyprland](docs/arch.md).

## First use

1. Open Ibis with Command+Shift+Y on macOS or Ctrl+Shift+Y on Windows/X11.
   Wayland uses the desktop shortcut portal or a
   [system binding](docs/compatibility.md#bind-a-system-shortcut).
2. Choose Zotero or a [library file](docs/compatibility.md#library-files).
   Sample references let you try Ibis without a library.
3. Search by author, title, year, key or identifier. Pick with the arrow keys.
   Shift+Enter adds references to a citation.
4. Choose the output beside search, then press Enter. macOS and Windows
   attempt to paste; when unavailable, Ibis copies and explains why. Linux
   copies. The very first Enter pastes into a practice line inside Ibis, so
   you see what it does before macOS asks for Accessibility; the permission
   guide is in Settings › Citing › Pasting.

The format menu offers key syntaxes and formatted citations. A remembered
format belongs to the app you came from; an unidentified app uses the default key
format (Pandoc), while Word, LibreOffice and other known document apps start with APA.
An optional project adds its output and bibliography check. The
Inspector edits page, form, prefix and suffix. Command+/ (Ctrl+/ elsewhere)
shows the keys.

To add your own **Copy as** action to the highlighted reference’s menu,
[write a text template](docs/cli.md#copy-the-highlighted-reference). Your
citation and its format stay as they are.

Formatted citations are static text. Keys need a matching bibliography in
your document's tools, or the [Pandoc and Quarto filter](plugins/pandoc/README.md),
which fills one in from your library. Obsidian has its own
[plugin](plugins/obsidian/README.md). [Writing-app limits](docs/compatibility.md#writing-apps)
and citation features explain the differences.

## Use with Zotero

Ibis reads Zotero 10, open or closed, including selected group libraries.
While sharing is off, the desktop offers the Zotero profile with a saved
copy. You can search its personal library and see when Ibis last read it.
For a running Zotero, enable Settings › Advanced › Allow other applications
on this computer to communicate with Zotero to get current references.

Papers you read lately in Zotero's reader come first
among equally good matches, fading over a month. Words you marked or
commented in Zotero's reader find the paper too, below matches in its title
or authors, and the citation gets the highlight's page when only one fits.
`ibis highlights` and the
AI apps' `highlights` tool list what you highlighted and noted in Zotero's
reader, each passage with a citation at its page, loaded only when asked. An
AI app gets them only after you turn that on for it in Settings.

Choose **A Week of Reading** in the Library menu to see PDF highlights and
underlines added in the last seven days across your selected local Zotero
libraries. Filter to marks with comments, or follow a paper’s title back to
the exact mark in Zotero. `ibis reading-week` prints the same list with links.
Both show up to 100 marks, newest first, with creation times in UTC. Only PDFs
attached to a reference are included. Standalone PDFs are skipped. A shared
group library can include marks from other readers. AI apps have no weekly view.

To read a saved web page, EPUB, Word (`.docx`), OpenDocument text or plain text
file without leaving Ibis, open the reference's menu, choose Files ›
Attachments… and then Read. Ibis shows only the text. Open Original opens the
file in its own app.

Keys come from Zotero's Citation Key field, Extra or Better BibTeX. Conflicts
block key output until resolved in Zotero. You can also choose a `.bib` export;
Ibis reads local changes automatically where file notifications work.

## Command line

The `ibis` command installs through Homebrew, winget, Nix or a download and
works without the desktop app:

```sh
ibis search lantern --file refs.bib
ibis cite vale2024lanterns --file refs.bib --style apa
```

See the [CLI reference](docs/cli.md) for installation, JSON, projects,
JSON-RPC and the [agent plugin](docs/cli.md#ai-agents-mcp).
Connect the AI apps on your computer in **Settings › AI Apps** or with
`ibis agents setup`. Ibis asks you to confirm each proposed
reference before adding it. Review additions or turn off an app’s
adding permission in the same settings pane. For setup details, follow the
[setup guide](https://ibiscite.org/setup), or paste this prompt:

```text
Set up Ibis for me: https://ibiscite.org/setup
```

## Help and feedback

Bug reports and feature requests are welcome through the [GitHub issue forms](https://github.com/ibiscite/ibis/issues/new/choose).
The maintainer triages reports. Use invented examples and omit private library records and document text.
For questions, use [Discussions](https://github.com/ibiscite/ibis/discussions) or
email [diyanko@ibiscite.org](mailto:diyanko@ibiscite.org).
Report vulnerabilities through the [private channels in the security policy](SECURITY.md).

Ibis is a solo project. The maintainer and their AI agents write it.
Report public bugs through [GitHub Issues](https://github.com/ibiscite/ibis/issues). For development, see [GUIDE.md](GUIDE.md).
Future work lives in the roadmap.

## License

[AGPL-3.0-or-later](LICENSE). See [notices](NOTICE.md),
[name and logo policy](TRADEMARKS.md), [security](SECURITY.md) and
[plugin notice](docs/plugin-terms.md).
