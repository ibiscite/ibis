# Roadmap

Ibis makes your own research material searchable and citable from any app.
The [README](../README.md) and [compatibility guide](compatibility.md) describe
what works today. [TODO](../TODO.md) lists open work and [GUIDE](../GUIDE.md)
covers development, tests and releases.

Finish and qualify the Mac first, then ship the same workflows on Windows and
Linux. The first numbered release is for the Mac. The public 1.0 follows
qualification on all three platforms.

## How we build

- Ibis works with files alone and improves with Zotero and Better BibTeX
  ([0059](decisions/0059-works-with-nothing-better-with-more.md)).
- Put shared behavior in the engine and system integration in each native shell.
  Derive bindings, words and views from their owners
  ([0052](decisions/0052-engine-owns-library-and-citations.md)).
- Build the smallest correct feature and remove the path it replaces. Before
  1.0, change contracts and settings directly when needed.
- Keep search and citation fast and keyboard-first. Add document and sharing
  actions where they help. Require the whole document for numbering,
  disambiguation and ibid.
- Work [offline by default](decisions/0008-offline-by-default.md).
  [AI app writes](decisions/0055-agent-layers-full-text-writes-remote.md)
  add references, ask before adding unverified metadata and require
  permission to append to a project.
- Test supported workflows with invented data in the systems and apps
  people use. Fix recurring failures at their source.

## Milestones

### M0 Stable main

Small changes land when the required Checks job passes. Run Nightly by hand. Publication
requires the installed Mac app to launch. The [guide](../GUIDE.md#release)
owns the procedure.

### M1 One contract for all shells

Swift and C# use generated bindings, and GTK uses the Rust contract. The
shared [method table](decisions/0057-one-method-table.md) and
[warm daemon](decisions/0065-one-warm-engine-thin-shells.md) serve the shells.
The engine supplies picker rows, settings, interface words and delivery.
Exercise native decoding, races and recovery with shared reply fixtures.

### M2 The native Mac app, the first numbered release

- A tester can install Nightly, practice, grant paste permission and cite
  in their own app. Sparkle updates preserve settings and paste permission.
- Finish multi-reference citations, prefix and suffix, locators, style
  previews, per-app formats, projects and selection shared across clients.
  Libraries search together and duplicate DOIs share a row.
- Qualify VS Code, a TeX editor, Obsidian, Overleaf and Word with Zotero
  running and closed and with BibTeX alone. Verify setup, recovery, VoiceOver
  and Copy Diagnostics. Keep first-run help current.
- Test with a small group before the numbered Mac release. Keep Nightly
  self-signed and require Developer ID and notarization for public 1.0.

### M3 Documents by the standard

- Check citations and export cited records from Markdown, Quarto, LaTeX,
  Typst, DOCX and ODT. Keep bibliography updates in the project with Undo.
  Use the project's reference set for records, keys and fingerprints across
  coauthors and portable packs.
- Insert, edit and refresh editable citations in Word and LibreOffice using
  [Zotero's field format](decisions/0073-milestones-and-zotero-documents.md).
  Verify both directions with Zotero's plugin, with and without Better BibTeX.
  Keep the static `ibis format` output separate from the original document.
- Qualify Pandoc, Quarto, Typst and LaTeX builds, ODF Scan and LibreOffice
  readback. Expose document operations through the shared engine and MCP.

### M4 Native Windows and Linux

Bring the same citation, library, document and agent workflows to WinUI 3
and GTK 4. Record desktop-specific limits in the compatibility guide.
Publish each platform after installation, launch and citation pass.

- **Windows:** qualify the direct download, launcher, paste and accessibility
  on Windows 11. Timebox one Windows 10 22H2 build and native test before
  committing to support. Qualify Store and winget after the direct download.
- **Linux:** qualify the Ubuntu package first. Check X11 and GNOME and KDE
  Wayland paste, clipboard fallback and Orca. Record when Wayland can name a
  target. Qualify Flathub after the direct download.
- **Both:** check ARM64, input methods, non-US layouts, sleep and wake, and
  slow or unavailable library storage.

### M5 Depth, then 1.0

- Search and cite passages from your own PDFs and Zotero annotations.
  Open a precise anchor in the preferred viewer. Keep printed and physical
  pages distinct. Finish portable packs and evidence briefs.
- Add collection, tag and selection browsing, reference notes, EndNote
  and improved CJK search. Trial portable folders before in-place file
  organization. Build the [read-only viewer](decisions/0036-reader-trust-boundary.md)
  after search, anchors and quotations work.
- Qualify Claude, Cursor, Codex and an outside MCP client. Verify the editor
  endpoint, Pandoc and Quarto filters and Obsidian plugin in their hosts.
  Keep remote library use opt-in and handled separately from development.

### 1.0 Stable

Ship after the qualification below, with Developer ID and notarization on
Mac. Qualify Windows signing and distribution. Document installation,
troubleshooting and update recovery. From 1.0, updates keep user settings.

## Definition of done for 1.0

- **Systems:** qualify native workflows on the Mac, Windows and Ubuntu versions
  in the [compatibility guide](compatibility.md). Verify ARM64 and record
  platform-specific limits.
- **Sources:** qualify Zotero 7 through 10, running and closed, with and
  without Better BibTeX, alongside BibTeX, CSL-JSON, RIS, EndNote and local
  PDFs. Enforce the 10,000-reference budget and report results at 50,000.
- **Writers:** qualify editable Word insertion, locator edits, save and
  reopen, bibliography refresh and coauthor exchange with Zotero and BibTeX.
  Verify LibreOffice and the LaTeX, Typst, Pandoc and Markdown workflows.
- **Accessibility:** VoiceOver, NVDA and Orca, CJK input methods, large text,
  contrast, reduced motion, scaling and bidirectional text.
- **Operations:** verify installation and update with settings preserved.
  Ship licence notices and verify provenance. Rehearse signing-key recovery
  and measure startup, search, citation and idle resource budgets on
  named machines.

## Later, on request

- Trial coauthor citation edits in [Google Docs](https://github.com/ibiscite/ibis/issues/2196)
  and check transfer from Word separately.
- Zotero-authorized writes, retraction metadata, local semantic search, other
  reference managers' annotations, EPUB and web snapshots stay deferred.
- Defer launcher and command plugins, client SDKs, WebAssembly and extra remote
  tooling until a workflow needs them. Add languages as translators offer them.
- A web reader comes [after 1.0](decisions/0067-whatever-people-have.md).

## Do not build

Ibis stays a companion to people's libraries. Keep reference storage and
sync, PDF and annotation editing, hosted sharing and accounts, telemetry,
browser extensions, a language server, a plugin marketplace, automated
literature review and general-purpose citation or document editors outside
its scope. Defer an Ibis Zotero plugin until after 1.0.
