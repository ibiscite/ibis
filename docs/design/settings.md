# Settings

## Native Settings

The engine declares the sidebar, pages, fields, choices and search words. The same declaration describes live detail pages, including each assistant and remembered app or site. Native controls use it to navigate, send Settings changes, or perform a system action such as copying text or choosing a file. The Mac uses a split view with sidebar search and system text styles. Windows uses Settings cards in a NavigationView. GTK uses a navigation split view and preference groups.

| Page | What it holds |
| --- | --- |
| General | The shortcut to open Ibis, login, interface language, and updates where an updater is available. |
| Picker | Theme, accent, text size, density, size, row fields, search icon, double-click, the `>` command prefix, Peek, remembered search and small surprises. One live preview shows the appearance choices. |
| Citing | Paste or copy, paste access, clipboard restore, default style, citation language, bibliography format, custom and pinned CSL styles, and one list of remembered apps and sites. |
| Libraries | The saved library and its status. Open its details for the path, Find or Replace, Reload, and Zotero profiles, groups and Better BibTeX keys when applicable. |
| Connections | Word, LibreOffice, editors, AI assistants, and online lookups. Open a connection to see its status, choices and actions. |
| Shortcuts | The shortcut to open Ibis, followed by picker keys grouped by citing, navigation, library, view and help. |
| Privacy and Permissions | Entry points for paste access, screen reading, shortcut registration where needed, AI access, online lookups, the local editor listener and citation history. |
| Advanced | The settings file, command-line tool installation, backup and restore, diagnostics and reset. |
| About | The mark, creator, version, build, channel, licence, third-party licences and project links. Copy the version or diagnostics for a report. |

On Mac, Shortcuts is a drill-down in General. General also holds the settings file, backup, CLI and diagnostics controls. Connections & Privacy groups writing and AI apps, Online Actions, screen reading and history. Settings search finds these controls in their new locations.

Common choices come first. **More options** keeps less-used choices visible. A changed setting has a dot and **Reset This Page** returns that page's settings to their defaults. Each picker key has its own reset. The engine refuses conflicts and names the binding already in use. **Reset All** in Shortcuts returns the picker keys to their defaults for this system.

Search by label, help, related words or settings-file key. Use the arrow keys to choose a match. Return opens the page and focuses the row. Detail pages also offer search where they contain a catalogue, remembered choices or assistant controls and activity. Help ends with the settings-file key where one exists. The context menu copies the key, for example `row_year`. Use the same key in `ibis settings get row_year` and `ibis settings set row_year false`. Structured settings also take JSON, for example `ibis settings set pinned_styles '["apa","ieee"]'` and `ibis settings set library.zotero '["user",{"group":42}]'`.

A remembered app or site has one row and one detail page. **Forget** removes its saved format and any remembered delivery rule. Pasting requires the main Paste switch, verified access and a verified destination. If Ibis copies, the picker gives the paste shortcut. **Restore the clipboard after pasting** puts back what was on the clipboard before delivery. [Delivery](delivery.md) describes the permission and recovery flow.

**Load Style** imports an independent CSL file into this computer's style catalogue. Its name appears in the format choices and it can be pinned. Zotero groups can be added to or removed from a selection while at least one library is selected. Reload the library after changing whether it uses Better BibTeX keys.

**Pause All AI Access** is available in Privacy and Permissions and the Mac menu bar. A managed assistant's detail page shows its connection, permissions and recent requests. File-text access can follow the default for a library or use the assistant's own **Off**, **Allow Once** or **Remember** choice. A text request consumes Allow Once. Grants made through Settings or the CLI show their source and time when recorded. Activity is local and holds up to 100 entries per managed assistant. Query text is off by default.

**AI Apps** under Connections lists detected apps with their connection
status and latest request. Pause is available from this list. Each app has
an **Add references** switch, on by default. A project must allow additions to
its own BibTeX file. **Added by AI** lists additions to review, with Keep,
Remove and Keep All; the menu bar shows the same count.

**Check Import File** under Libraries previews accepted and rejected entries
from a BibTeX, RIS or EndNote XML file before any import.

**Open Settings File** opens the versioned JSON file and its local schema. **Export Settings** saves a portable backup. **Import Settings** applies its choices through the settings owner. Device grants stay local. **Reset All Settings** keeps a backup and offers Undo for eight seconds. **Install Command Line Tool** links the bundled command into a directory you choose on the Mac and into `~/.local/bin` on Linux. On Windows it adds the packaged engine's directory to your user PATH.

About serves the bundled project licence and the Rust licence inventory generated from the build's local, locked Cargo dependency graph. Packaged builds add their native notices. macOS includes the Sparkle licence in builds with Sparkle. The Swift package uses only project targets and system frameworks. Windows includes restored NuGet and runtime notices. Linux Debian packages include the GTK and libadwaita runtime copyright files. Search by package name, version or licence.
