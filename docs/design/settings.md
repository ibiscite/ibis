# Settings

## Native Settings

The engine declares the sidebar, pages, groups, rows, choices, help and search
words in [`settings/declaration.rs`](../../crates/ibis-engine/src/settings/declaration.rs),
and each app draws them with its own controls. [Settings parts](../patterns.md#settings)
lists those controls. Every system has the same pages in the same order. A row a
system cannot use is left out.

| Page | Groups |
| --- | --- |
| General | Startup (shortcut, login, language, where the picker opens on the Mac), Appearance, Updates, Privacy, More Options |
| Libraries | Library sources and their details, zotero.org, a shared bibliography, system search, Online Actions, More Options |
| Citing | Paste access, formats, remembered apps and sites, projects, Result Details, picker behaviour, More Options |
| Editors | Word, Obsidian, Writer, Google Docs and the local editor connection |
| Settings backups | Backup folder, settings import and export |
| Shortcuts | The opening shortcut and the picker's keys, grouped by task |
| AI Apps | Pause, connected apps and their permissions |
| About | Version, licences, links and diagnostics |

- Settings opens on General unless a link names a page or row.
- Changes apply at once. A failed save restores the previous value.
- **More Options** and **Result Details** start closed. Common choices come first.
- A changed setting says so to assistive tools. **Reset This Page** returns that page to its defaults.
- **Reset All Settings** asks first, because it changes many preferences at once. It keeps a backup and offers Undo for eight seconds.

## Search

Search finds rows by label, help, related words or settings-file key, ranked by
the engine: an exact label or key first, then the start of a label, then the
rest, with single picker keys last. Arrows choose a match. Return opens the page
and focuses the row.

A row's help ends with its settings-file key where it has one, and the context
menu copies it. Use the same key on the command line:
`ibis settings set row_year false`. Structured settings take JSON, such as
`ibis settings set pinned_styles '["apa","ieee"]'` or
`ibis settings set library.zotero '["user",{"group":42}]'`.

## Shortcuts

Every command can be given a key. Each key has its own reset, and **Reset All**
returns them to this system's defaults. The engine refuses a conflict and names
the command that already uses the key.

## Apps and sites

A remembered app or site has one row and one detail page. **Forget** removes its
saved format and any delivery rule. Pasting needs the main Paste switch, the
system's permission and a checked destination ([delivery](delivery.md)).

**Load Style** imports an independent CSL file into this computer's styles. It
then appears in the format choices and can be pinned.

## AI Apps

**Pause All AI Access** is on this page and in the menu bar or tray. An app's
page shows its connection, permissions and recent requests. Reading file text
can follow the library's default or the app's own **Off**, **Allow Once** or
**Remember**; one request uses up Allow Once. Activity stays on this computer,
and query text is not kept by default.

Each app has an **Add references** switch, on by default. A project must allow
additions to its own BibTeX file. Additions wait for review in the Ibis
window under **AI Requests**, with Keep, Remove and Keep All. The menu shows the
same count. **Propose edits to this library** starts off for each connected
app. It lets the app request title and year changes in the selected BibTeX
library. The person reviews each field and decides whether to apply it.

## Files and tools

- **Check Import File** (Libraries) shows accepted and rejected entries from a BibTeX, RIS or EndNote XML file before any import.
- **Open Settings File** opens the versioned JSON file and its local schema. **Export Settings** saves a portable copy; **Import Settings** applies one. Permissions granted on this computer are never exported.
- **Install Command Line Tool** links the bundled command into a folder you choose on the Mac and into `~/.local/bin` on Linux. On Windows it adds the app's folder to your user PATH.
- About shows the project licence and the licences of everything in the build, searchable by package, version or licence.
