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

We want the complete local app, engine and Ibis integrations to stay free
without an Ibis account or subscription. Other apps and services may have
their own terms.

## Install

### Mac

Ibis is a native Mac app for Apple silicon, on macOS 27. It has two
update channels: Nightly, built from the latest changes, and numbered releases.
Both are the same app, so installing one replaces the other.
Download the disk image from the [newest Nightly](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true).
For an Intel Mac, [0.3.13](https://github.com/ibiscite/ibis/releases/tag/v0.3.13) is the last version.

1. Open the disk image and drag Ibis to Applications.
2. Open it from Applications. It is signed with Ibis's own certificate, not
   Apple's, so macOS blocks the first opening. Choose System Settings ›
   Privacy & Security › Open Anyway and confirm with your password or Touch
   ID. When macOS asks once more, click **Open**. [Step by step](docs/first-run.md).
3. Welcome opens. Choose where you write, practise with two sample papers,
   then choose Zotero or a library file.
4. With automatic paste left on, macOS asks for permission when you finish:
   turn on Ibis in the list. Until then Ibis copies the citation for ⌘V.

Updates download in the background. A downloaded update
installs by itself and restarts Ibis while you are not using it, or
at once when you close the picker and choose **Restart to Update** in the
menu bar. To choose the moment yourself, turn off **Keep Ibis up to date** in
Settings › General. If macOS turns off paste permission during an update, Ibis opens
Accessibility after the restart, but only when the build it updated from had
recorded the permission as on. If pasting stops after an update, open System
Settings › Privacy & Security › Accessibility and turn Ibis on, or add
it with **+**. macOS 27.3 and later have their own page for this ([installation help](docs/compatibility.md#installation-blocks)).
To report a problem, choose Help › **Copy Diagnostics**,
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
   attempt to paste; when unavailable, Ibis copies and explains why. On Linux,
   Ibis copies until you turn on pasting in **Settings › Citing**.

The format menu offers key syntaxes and formatted citations. A remembered
format belongs to the app you came from; an unidentified app uses the default key
format (Pandoc), while Word, LibreOffice and other known document apps start with APA.
An optional project adds its output and bibliography check. Open
the citation in the picker to edit its page, form, prefix and suffix. Command+/ (Ctrl+/ elsewhere)
shows the keys.

To add your own **Copy as** action to the highlighted reference’s menu,
[write a text template](docs/cli.md#copy-the-highlighted-reference). Your
citation and its format stay as they are.

A formatted citation you paste is static text. In Word and LibreOffice Writer,
Ibis inserts [editable citations](docs/compatibility.md#word-and-libreoffice)
that update with their bibliography. Keys need a matching bibliography in
your document's tools, or the [Pandoc and Quarto filter](plugins/pandoc/README.md),
which fills one in from your library. Obsidian has its own
[plugin](plugins/obsidian/README.md). [Writing-app limits](docs/compatibility.md#writing-apps)
and citation features explain the differences.

## Use with Zotero

Ibis reads Zotero 10 or newer, open or closed, including selected group libraries.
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

To read a saved web page, EPUB, Word (`.docx`), OpenDocument text or plain text
file without leaving Ibis, open the reference's menu, choose Files ›
Attachments… and then Read. Ibis shows only the text. Open Original opens the
file in its own app.

Keys come from Zotero's Citation Key field, Extra or Better BibTeX. Conflicts
block key output until resolved in Zotero. You can also choose a `.bib` export;
Ibis reads local changes automatically where file notifications work.

## Command line

The `ibis` command installs through Homebrew, Nix or a download and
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

## Citing Ibis

If you used Ibis in your research, choose **Cite this repository** on
[GitHub](https://github.com/ibiscite/ibis) or use [CITATION.cff](CITATION.cff).
Credit **Ibis contributors** and include the version you used. For a Nightly
build, link to its commit so readers can find the code after the download changes.

## Help and feedback

[Ask a question](https://github.com/ibiscite/ibis/discussions/categories/q-a),
[share an idea](https://github.com/ibiscite/ibis/discussions/categories/ideas)
or [report a problem](https://github.com/ibiscite/ibis/issues/new?template=bug_report.yml).
Without a GitHub account, email [diyanko@ibiscite.org](mailto:diyanko@ibiscite.org).
Use made-up examples and leave out private data.
[Report security problems privately](SECURITY.md).

You can [help shape Ibis](CONTRIBUTING.md) by trying a workflow, checking a
translation or describing a citation that looks wrong. Small fixes, tests
and documentation are welcome too. See [open work](https://github.com/ibiscite/ibis/issues/3373)
and the [development guide](GUIDE.md).

## License

The app and engine use [AGPL-3.0-or-later](LICENSE). Several integrations,
including [Obsidian](plugins/obsidian/LICENSE) and the [AI plugin](plugins/ibis/LICENSE),
use MIT. Check the licence in the component you want to reuse. See [notices](NOTICE.md),
[name and logo policy](TRADEMARKS.md), [security](SECURITY.md) and
[plugin notice](docs/plugin-terms.md).
