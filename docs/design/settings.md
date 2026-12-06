# Settings

## Native macOS app

Open Settings from the Ibis menu, the menu bar item or ⌘,. The engine declares the sidebar, pages, fields, choices and search words. The Mac uses a native split view with search above the sidebar. The window opens at 760 × 540, resizes down to 560 × 400, and collapses the sidebar below 680 points. Larger text uses system text styles.

| Page | What it holds |
| --- | --- |
| General | The shortcut to open Ibis, login, interface language, and updates where an updater is available. |
| Picker | Theme, accent, text size, density, size, row fields, search icon, double-click, the `>` command prefix, Peek, remembered search and small surprises. One live preview shows the appearance choices. |
| Citing | Paste or copy, paste access, clipboard restore, default style, citation language, bibliography format, pinned styles and remembered choices. |
| Libraries | The saved library and its current status. Open its details for the path, Find or Replace, Reload, and the Zotero profile when applicable. |
| Connections | Word, LibreOffice, editors, AI assistants, and online lookups. Open a connection to see its status, choices and actions. |
| Shortcuts | The shortcut to open Ibis, followed by picker keys grouped by citing, navigation, library, view and help. |
| Privacy and Permissions | Entry points for paste access, screen reading, shortcut registration where needed, AI access, online lookups, the local editor listener and citation history. |
| Advanced | The settings file, command-line tool installation, backup and restore, diagnostics and reset. |
| About | The mark, creator, version, build, channel, licence, third-party licences and project links. Copy the version or diagnostics for a report. |

Common choices come first. **More options** keeps less-used choices visible. A changed setting has a dot and **Reset This Page** returns that page's settings to their defaults. Each picker key has its own reset. The engine refuses conflicts and names the binding already in use. **Reset All** in Shortcuts returns the picker keys to their defaults for this system.

Press ⌘F to search by label, help, related words or settings-file key. Use the arrow keys to choose a match. Return opens the page and focuses the row. Help ends with the settings-file key where one exists. The context menu copies the key, for example `row_year`. Use the same key in `ibis settings get row_year` and `ibis settings set row_year false`.

A remembered app or site has its own choice and **Forget** button. Pasting requires the main Paste switch, verified access and a verified destination. If Ibis copies, the picker gives the paste shortcut. **Restore the clipboard after pasting** puts back what was on the clipboard before delivery. [Delivery](delivery.md) describes the permission and recovery flow.

**Pause All AI Access** is available in Privacy and Permissions and the Mac menu bar. A managed assistant's detail page shows its connection, search and citation permission, proposal permission, and recent requests. File-text grants use the local library identity and the same permission check as MCP. **Allow Once** is consumed on a text read. **Remember** keeps the grant for that library. Activity is local and holds up to 100 entries per managed assistant. Include query text is off by default.

**Open Settings File** opens the versioned JSON file and its local schema. **Export Settings** saves a portable backup. **Import Settings** applies its choices through the settings owner. Device grants stay local. **Reset All Settings** keeps a backup and offers Undo for eight seconds. On the Mac, **Install Command Line Tool** asks for a directory on your PATH and links the bundled command there.

The About page serves the bundled project licence and the Rust licence inventory generated from the build's local, locked Cargo dependency graph. The licence list is searchable by package name, version and licence.
