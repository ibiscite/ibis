<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/exports/ibis-logo-on-dark.svg">
    <img src="brand/exports/ibis-logo.svg" alt="Ibis" width="240">
  </picture>
</h1>

<p align="center"><strong>Your next citation, a shortcut away.</strong><br><a href="https://ibiscite.org">ibiscite.org</a></p>

Ibis is a free app that searches your reference libraries and gives you a
citation where you write. No account, no uploads, no telemetry; sources read without changes.
[Privacy](PRIVACY.md) explains local data and optional updates.

## Install

### Ibis Nightly for Mac

Ibis Nightly is the native Mac app, for macOS 26 and 27. Download the disk image
for [Apple silicon](https://github.com/ibiscite/ibis/releases/download/nightly/Ibis-macOS-Apple-silicon.dmg)
or [Intel](https://github.com/ibiscite/ibis/releases/download/nightly/Ibis-macOS-Intel.dmg).

1. Open the disk image and drag Ibis Nightly to Applications.
2. Open it from Applications. It is signed with Ibis's own certificate, not
   Apple's, so macOS blocks the first opening. Choose System Settings ›
   Privacy & Security › Open Anyway and confirm with your password or Touch
   ID. When macOS asks once more, click **Open**.
3. The picker opens. Choose Zotero or a library file. If Ibis finds no
   library, press Return to practise with sample references.
4. Your first real paste asks for Accessibility: turn on Ibis Nightly in the
   list. Until then Ibis copies the citation for ⌘V.

Updates download in the background, with no switch. A downloaded update
installs by itself and restarts Ibis Nightly while you are not using it, or
at once when you close the picker and choose **Restart to Update** in the
menu bar. If macOS turns off paste permission during an update, Ibis opens
Accessibility after the restart, but only when the build it updated from had
recorded the permission as on. If pasting stops after an update, open System
Settings › Privacy & Security › Accessibility and turn Ibis Nightly on, or add
it with **+** ([installation help](docs/compatibility.md#installation-blocks)).
To report a problem, open Settings and choose Help › **Copy Diagnostics**,
then paste it into the report.

### Ibis Nightly for Windows and Linux

The native Windows and Linux apps are early Nightly builds. They do not update
themselves yet: to update, download the newest file again.

- **Windows 10 and 11, x64:** download
  [Ibis-Windows-x64.zip](https://github.com/ibiscite/ibis/releases/download/nightly/Ibis-Windows-x64.zip),
  unpack it and open `IbisPicker.exe`. Keep the folder together; its
  `ibis.exe` is the command line. To update, quit Ibis and replace the folder.
- **Ubuntu 26.04, x64:** download
  [Ibis-Linux-x64.deb](https://github.com/ibiscite/ibis/releases/download/nightly/Ibis-Linux-x64.deb)
  and install it with `sudo apt install ./Ibis-Linux-x64.deb`. Open
  **Ibis Nightly** and choose a BibTeX library. The command line is
  `/usr/lib/ibis-nightly/ibis`. To update, install a newer download the same way.

### Numbered release and other systems

For the numbered preview on Windows and Linux, use the
[newest numbered release](https://github.com/ibiscite/ibis/releases/latest).
On Mac, Ibis and Ibis Nightly install as separate apps. Both are early previews.
See [how to recognise official Ibis](TRADEMARKS.md#how-to-recognise-official-ibis).

| System | Ibis download |
| --- | --- |
| macOS Apple silicon | [Disk image](https://github.com/ibiscite/ibis/releases/download/stable/Ibis-macOS-Apple-silicon.dmg) |
| macOS Intel | [Disk image](https://github.com/ibiscite/ibis/releases/download/stable/Ibis-macOS-Intel.dmg) |
| Windows x64 | [Installer](https://github.com/ibiscite/ibis/releases/download/stable/Ibis-Windows-setup.exe) |
| Linux x64 | [AppImage](https://github.com/ibiscite/ibis/releases/download/stable/Ibis-Linux.AppImage); `.deb` on the release page |

On macOS, drag Ibis to Applications. On Windows, run the installer. On Linux,
make the AppImage executable (`chmod +x Ibis-Linux.AppImage`) and open it.
See [installation help and tested systems](docs/compatibility.md) for security
warnings, WebView2, FUSE and Wayland shortcuts.

[Install with Nix](docs/nix.md): `nix profile add github:ibiscite/ibis` installs
the CLI on Linux and macOS (x86_64 and aarch64). Add `#ibis-desktop` for the
Linux desktop app.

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
   guide is in Settings › General › Pasting.

The format menu offers key syntaxes and formatted citations. A remembered
format belongs to the app you came from; an unidentified app uses the default key
format (Pandoc), while Word, LibreOffice and other known document apps start with APA.
An optional project adds its output and bibliography check. The
Inspector edits page, form, prefix and suffix. Command+/ (Ctrl+/ elsewhere)
shows the keys.

Formatted citations are static text. Keys need a matching bibliography in
your document's tools, or the [Pandoc and Quarto filter](plugins/pandoc/README.md),
which fills one in from your library. Obsidian has its own
[plugin](plugins/obsidian/README.md). [Writing-app limits](docs/compatibility.md#writing-apps)
and [citation features](docs/parity.md) explain the differences.

## Use with Zotero

Ibis reads Zotero 7–10, open or closed, including selected group libraries.
While sharing is off, the desktop offers the Zotero profile with a saved
copy. You can search its personal library and see when Ibis last read it.
For a running Zotero, enable Settings › Advanced › Allow other applications
on this computer to communicate with Zotero to get current references.

Keys come from Zotero's Citation Key field, Extra or Better BibTeX. Conflicts
block key output until resolved in Zotero. You can also choose a `.bib` export;
Ibis reads local changes automatically where file notifications work.

## Command line

The desktop app puts the matching `ibis` command in `~/.local/bin` on macOS and
Linux (Settings shows the line to add if that folder is not on your PATH) and on
PATH on Windows. The command also installs on its own (Homebrew, winget, Nix
or a download) and works without the app:

```sh
ibis search lantern --file refs.bib
ibis cite vale2024lanterns --file refs.bib --style apa
```

See the [CLI reference](docs/cli.md) for installation, JSON, projects,
JSON-RPC and the [agent plugin](docs/cli.md#ai-agents-mcp).
Connect the AI apps on your computer in **Settings › AI Apps** or with
`ibis agents setup` (the same actions and settings), or follow the
[setup guide](https://ibiscite.org/setup), or paste this prompt:

```text
Set up Ibis for me: https://ibiscite.org/setup
```

## Help and feedback

Use [GitHub issues](https://github.com/ibiscite/ibis/issues/new/choose),
[Discussions](https://github.com/ibiscite/ibis/discussions) or
[diyanko@ibiscite.org](mailto:diyanko@ibiscite.org). Public reports need
invented examples; omit private library records and document text.

Ibis is a solo project: the maintainer and their AI agents write it, and pull
requests from others are not accepted ([0075](docs/decisions/0075-solo-project.md)).
Future work lives in [ROADMAP.md](ROADMAP.md).

## License

[AGPL-3.0-or-later](LICENSE). See [notices](NOTICE.md),
[name and logo policy](TRADEMARKS.md), [security](SECURITY.md) and
[plugin notice](docs/plugin-terms.md).
