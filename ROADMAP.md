# Roadmap

Ibis is a local companion for papers, manuals, PDFs, saved links and other
reference material. One shortcut finds the source someone half remembers,
opens it in their preferred app, and lets them check a passage, cite it or
share it. Their folders, bibliography files and connected reference managers
hold the records. Ibis serves academics, journalists and other researchers
through the same fast, keyboard-first workflow.

Like FFmpeg, Ibis is a hard-core engine that handles all of this, and every
front end is a client of it: the command line, MCP server, editor endpoint and
desktop app ([0056](docs/decisions/0056-open-layer-for-research-material.md)).

The [README](README.md), [architecture](docs/architecture.md) and
[compatibility guide](docs/compatibility.md) describe what works now.
The milestones below order the work. Nightly is public while Ibis is being
built, and the beta is the native Mac Nightly given to a few named testers
([M2](#m2-the-native-mac-app-the-first-numbered-release)). The native Mac app is the first numbered release, followed by
native Windows and then Linux with the same workflows. The full public stable
release is 1.0, after the product in milestones M0 to M5 is complete and
qualified on real systems and apps (the maintainer, 2026-11-28).

## How we build

- **Works with nothing, better with more.** Every capability is useful to
  someone who has only Ibis and their files, with no Zotero and no Better
  BibTeX. It gets better by itself when more is installed and wanted. Ibis never
  asks which tools a person has, and nobody installs several tools to do one
  small thing ([0059](docs/decisions/0059-works-with-nothing-better-with-more.md)).
- **Simplest correct form.** Build the smallest useful feature that is right.
  Cases nobody has met wait. Functionality first, then polish.
- **Subtract before adding.** One owner and one way to do each job. Delete the
  code, tests and docs a replacement makes unnecessary. Before 1.0, keep no
  compatibility code for Ibis's own formats, and settings may reset on update.
- **Define once.** Derive contracts, wording, interface values and checks from
  their owner. Remove layers and process steps that make changes harder.
- **Engine first.** Shared facts and behavior live in Rust; front ends submit
  requests, show results and own their system effects
  ([0052](docs/decisions/0052-engine-owns-library-and-citations.md)).
- **Only correct output.** A wrong citation is worse than none. Document-wide
  numbering, ibid. and generated year suffixes need document-wide knowledge.
- **Reveal as needed.** Search and cite first; documents, pages and sharing
  appear when useful. Plain words and shared interface parts throughout.
- **Offline by default.** Online lookup follows
  [0008](docs/decisions/0008-offline-by-default.md). Libraries change only
  through proposals the person confirms in Ibis
  ([0055](docs/decisions/0055-agent-layers-full-text-writes-remote.md)). Ibis
  writes only two files itself: a project's own `.bib`, when that project turns
  on appending, and the `.bib` it keeps for a folder of PDFs.
- **Claim demonstrated support.** Use invented data for checks; qualify native
  behavior on the systems and apps the compatibility guide names. A support
  claim is a target row with recorded evidence.

## The engine

```
inputs → model → operations → outputs → thin front ends
```

- **Inputs:** sources (Zotero, `.bib`, CSL-JSON, RIS, EndNote, adapters, a
  folder of PDFs) and documents (Markdown, Quarto, LaTeX, Typst, DOCX, ODT).
  Untrusted parsers run in a child process of `ibis`.
- **Model:** five nouns
  ([0059](docs/decisions/0059-works-with-nothing-better-with-more.md)). A
  **Source** is a snapshot with declared capabilities.
  A **Selection** is ordered references with optional anchors, prefixes,
  suffixes and forms. An **Anchor** is a place inside content; a locator is a
  projection of it. A **Context** resolves optional facts (app, site, project,
  explicit choice) to format, style, locale and bibliography. An **Output** is
  written to a **Sink**: clipboard and paste, editor reply, file, standard
  output, drag or open.
- **Operations:** `find`, `locate`, `render`, `scan` and `propose`. Check,
  format, export and share are compositions of `scan` and `render`.
- **Four declared tables:** methods
  ([0057](docs/decisions/0057-one-method-table.md)), sources, outputs and
  targets. Rows say what they offer or `needs`, their `network` use and whether
  they are a `palette` verb. Consent screens, PRIVACY.md, MCP tools, the ⌘K list
  and the compatibility guide derive from them.
- **Front ends** are projections with no handlers of their own. Settings have
  one schema; everything Ibis says reaches people as a `Problem` in the notice
  slot.

Adding a manager costs one adapter and the conformance suite; a document type,
one scanner and fixtures; an output, one row and one writer; an app, one target
row with evidence; a front end, one projection.

## Milestones

The work runs in this order ([0073](docs/decisions/0073-milestones-and-zotero-documents.md)).
Each foundation lands just before the first feature that needs it. When items
compete, reliability of an existing flow wins over new breadth
([0072](docs/decisions/0072-standards-and-reliability-first.md)), and the first
person to serve is an academic writing in LaTeX or Markdown; Ibis should feel
like an invisible utility: summon, cite, gone, with depth only when asked. The
tracking issue holds the order. The open pull request list shows active work.

Every capability says what a person gets at each rung. **Rung 0:** Ibis with
files, PDFs or a `.bib`. **Rung 1:** plus Zotero. **Rung 2:** plus Better
BibTeX or the ODF/DOCX Scan plugin for Zotero. A rung is detected from what a
read returns, never asked; a verb whose needs are unmet is not offered, or
refuses with a reason and the next-best verb. Delivery, context, packs, the
reader and agents work the same at every rung, on whatever the engine can open.

### M0 Stable main

**Payoff:** main stays green, so every Nightly is worth judging.

- The flaky Mac CI jobs fixed. Main's CI result judges the source, and checks
  of installed packages report as Nightly qualification
  ([#2425](https://github.com/ibiscite/ibis/issues/2425)).
- Nightly qualification and the installed-update test green.
- Then a merge queue on main, one group at a time, keeping the checks on
  pushes to main and the scheduled checks.

### M1 One contract for all shells

**Payoff:** a field or action added in the engine reaches every app through
generated code; no shell decodes or words anything by hand. Mac feature work
waits only for steps 1 to 4 of [#2427](https://github.com/ibiscite/ibis/issues/2427) (wire types in core, one
reply fixture per method, picker rows in the method table, the engine answering
picker connections); the row features ([#2417](https://github.com/ibiscite/ibis/issues/2417),
[#2423](https://github.com/ibiscite/ibis/issues/2423)) also wait for its finished rows (step 9). Mac
reliability and proof work goes ahead now, and the WinUI, GTK and relay steps
do not block the Mac
([0073](docs/decisions/0073-milestones-and-zotero-documents.md#amended-2026-12-02)).

- Native bindings generate without Tauri (done).
- Picker, settings and screen wire types live in `ibis_core::contract`, and
  picker rows join the one method table
  ([0057](docs/decisions/0057-one-method-table.md)) with dispatch in the engine.
- C# is generated as Swift is, GTK uses the core types, and one reply fixture
  per method is decoded by every shell in CI.
- Rows are a finished view model: what a row draws, with its second line
  decided by the engine; raw fields and platform keys leave the wire.
- WinUI and GTK reach the engine through the warm daemon
  ([0065](docs/decisions/0065-one-warm-engine-thin-shells.md)).
- No literal interface text in a shell: words come only from the catalogue
  ([0064](docs/decisions/0064-one-citation-one-status-generated-surfaces.md)).
- **Checks:** tests of supported outcomes instead of source or CSS text;
  generated action and race sequences for the picker, Settings and delivery,
  with fake time and reviewed engine snapshots.

### M2 The native Mac app, the first numbered release

**Payoff:** a stranger installs Ibis on a Mac and cites in their own app, and
every support claim has proof. Only the native Mac app is in this release.

**Beta first.** Before this release, the native Mac Nightly on macOS 26 and 27
goes to a few named testers once the beta gate in
[#2443](https://github.com/ibiscite/ibis/issues/2443) passes.

| Capability | Rung 0 | Rung 1 | Rung 2 |
| --- | --- | --- | --- |
| Every citation form | several references with prefix, suffix and form; every locator; real style previews | the same | the same |

- **Cite path:** practice first, then paste after one system consent
  ([0071](docs/decisions/0071-native-consolidation.md)); one delivery ticket;
  the paste gives back what the person had copied.
- **Formats per app:** one resolution over optional facts: app, site,
  project, editor request and explicit choice. A site is a fact about the
  target, and a site with a project is the Overleaf writer's context.
  Overleaf's downloaded `.bib` works on free plans.
- **Citations:** the citation dialog, every locator and real style previews,
  with projects directly in the format palette; multi-reference citations with
  prefix and suffix, taught. The Selection request replaces the separate item
  shapes of `cite`, `records` and `share`, and one output descriptor replaces
  the output booleans.
- **Settings:** the five panes of 0071, from one settings schema; libraries
  searched together, with one row for the same DOI in several of them;
  Zotero while it is open always clear and never blocking.
- **Updates:** Sparkle, quiet and automatic, keeping settings and the paste
  permission.
- **Editors:** the editor endpoint served by the native app, without Tauri.
- **Proof:** target rows with evidence (app, version, system, date), and the
  compatibility guide's writing-apps table generated from them. Recordings on
  macOS for VS Code, one TeX editor, Obsidian, Overleaf and Word, with Zotero 7
  and 10 running and closed. Nothing claims live citations that only a marker
  test covers.
- **Release:** every package ships its licence notices, using the standard SPDX
  text where a dependency ships no file; every package is verified on its system
  before publishing; parsers are fuzzed nightly; releases carry provenance and
  SBOMs, and stable ones cannot change. Until signing is decided near 1.0, macOS
  uses the self-signed identity, so the project's own Homebrew tap and Nix come
  first and the official cask waits.
- **Help:** a documentation site covering install (with pictures of the
  first-launch block), first use, privacy and troubleshooting; an offline Copy
  Diagnostics from one engine report instead of telemetry; help screenshots
  kept current.
- **Last,** once screens stop changing: the design-system pass, VoiceOver on
  the cite path, and translations refreshed after a string freeze.
- **Out:** the Library window, Peek extras and the reader.
- **Then** a user study of the whole experience; its results reorder M3 to M5.

### M3 Documents by the standard

**Payoff:** a submission-ready document with only Ibis and a `.bib`, and
co-authors on different managers working from one reference set.

| Capability | Rung 0 | Rung 1 | Rung 2 |
| --- | --- | --- | --- |
| Check and export | `ibis check` on Markdown, Quarto, LaTeX, Typst, DOCX and ODT; export what a document cites to BibTeX, Hayagriva or CSL-JSON; missing keys minted into the project's reference set, never the library | Zotero's own keys | pinned Better BibTeX keys |
| Cite in Word and LibreOffice | citations in Zotero's own field format, which Ibis inserts, edits and refreshes | documents Zotero made open and refresh in Ibis, and Ibis's in Zotero | the same |
| Finish a document | `ibis format` makes a static DOCX or ODT copy and never edits the original; rerunning on the original restyles it | the same | Scan markers that the Scan plugin turns into Zotero citations |
| Keep the project's `.bib` complete | append a cited entry to the project's own `.bib`: append-only, with Undo, off by default per project | the same | the same |
| Is this in my library | a pasted identifier, reference or dropped PDF resolves to candidates; a held DOI cites at once; online lookup only after asking | Zotero's records | the same |
| Share | a pack with a readable list, a `.bib` and the PDFs, from the app and the command line | imports cleanly into Zotero | the same |

- **Zotero's document format** ([0073](docs/decisions/0073-milestones-and-zotero-documents.md)
  point 2): fields carrying the CSL citation JSON and Zotero's document
  preferences, wherever the client can write them. Ibis content controls only
  where the Word add-in cannot write fields, which is checked first.
- **The reference set:** cited records, keys and fingerprints in one artifact
  that serves as the lock file, the project snapshot and the pack manifest. Ibis
  opens a set as a library, which serves co-authors and round-trip tests. A
  changed key is a `check` finding against the set, with Forget; Ibis never
  infers a BibTeX rename from matching titles or identifiers.
- **Everywhere a document goes:** Pages and Scrivener through `format` on an
  exported DOCX or ODT; document operations as MCP tools.
- **Google Docs:** trial opt-in citation editing scoped to one open document,
  with no Ibis account, storing citations as Zotero does where possible. In an
  invented document, have two coauthors prove direct insertion of an editable
  citation, reopening the document, changing the citation's locator and
  refreshing the bibliography before choosing how to distribute the
  integration. [Google Docs trial (#2196)](https://github.com/ibiscite/ibis/issues/2196).
- **Qualification:** Pandoc, Quarto, Typst and LaTeX builds end to end; Zotero's
  own plugin refreshes an Ibis-made document, and Ibis a Zotero-made one, on
  Word for Mac and Windows and on LibreOffice; Google Docs round trips; Zotero
  10 ODF Scan with Ibis's own LibreOffice readback.
- **Foundations:** document parsers move from the CLI crate into
  `ibis-sources`, behind a feature only `ibis` enables, so no untrusted parser
  links into the app; one engine document module for `scan`, `check`, rendering
  and packs; `format` and DOI lookup re-land as rows, lookup as `resolve`'s
  network tier; Zotero attachments linked relative to its base directory
  resolve.

### M4 Windows, then Linux, native

**Payoff:** the same Ibis on every desktop.

Native Windows and then Linux apps match the Mac's user-facing features and
workflows, each with its system's controls, and prove the same journeys on that
system. Tauri is deleted on each system when its parity ledger closes.

- **Delivery:** automatic paste on Windows, X11, and GNOME and KDE on Wayland
  after a one-time system consent. Sway and Hyprland copy and say so until
  their desktops offer the portal. Wayland names no target app, so there paste
  is one choice for all apps. A Linux trial (X11, then GNOME Wayland) settles
  its delivery ticket.
- **Windows:** tailored windows, focus and setup text; Windows 10 and 11
  qualified with NVDA; the Microsoft Store, which signs its copy for free, and
  winget.
- **Linux:** tailored windows and setup text, the desktop accent, Orca; paste
  qualified on X11, GNOME and KDE; Flathub.
- **Every system:** ARM64 builds and declared oldest systems; non-US keyboard
  layouts and input methods, sleep and wake, cloud and network-drive recovery;
  LibreOffice readback on Mac and Windows.

### M5 Depth, then 1.0

**Payoff:** find a passage, quote it and cite its page without leaving Ibis,
from any library or a folder of PDFs, in every app and every agent.

| Capability | Rung 0 | Rung 1 | Rung 2 |
| --- | --- | --- | --- |
| Beside Zotero | not applicable | ⌘K with Zotero in front: search, reveal, open at the page, copy, share; the selected collection | Zotero's selected items through Better BibTeX |
| Cite a folder of PDFs | each PDF's own metadata or DOI, read locally; lookup only after asking; results kept in a small Ibis-owned `.bib` the person can see and take elsewhere | not needed | not needed |
| Passage and page | text of PDFs linked from a `.bib` or in a folder, by the child extractor | Zotero's text cache; Zotero highlights, notes and comments with their page; open at the page in Zotero | the same |
| Read and quote | the built-in read-only reader on all three systems; Copy Quote with Reference | the same, on Zotero attachments | the same |

- **More of the library:** collections, tags, saved searches, filters and
  Zotero's selection; sources carry highlights and notes in the whole-library
  read; Obsidian reference notes as the second adapter; EndNote in the app;
  Chinese, Japanese and Korean names by romanized reading.
- **Passages:** the Library groups matches under one row per source, with
  matching passages shown beneath it by default. Each passage keeps its own
  anchor for opening and citing, through the whole Anchor type that replaces
  the two page vocabularies. Quotes stay distinct from notes, and physical and
  printed pages stay distinct. A dropped PDF finds its reference; the evidence
  brief is a pack of anchors; add a note instead of a citation; `ibid` recall;
  opt-in agent access to passages per library.
- **Opening:** open at an anchor in the person's chosen viewer or editor, with
  a menu when a reference has several PDFs. Open actions are named by their
  target, a failed open offers alternatives, and an unknown printed page asks.
- **File organization trial:** start with a portable project folder whose
  PDFs have readable names and whose bibliography links still work after the
  folder is moved. Test whether people also need in-place renaming in folders
  they own, with a preview and a verified way to undo it.
- **The reader** comes last, through
  [the reader boundary](docs/decisions/0036-reader-trust-boundary.md): PDF.js
  only paints in its own window, and the engine is the only source of text,
  page labels and anchors.
- **Agents:** MCP as a projection of the table, with argument renames recorded
  once; a "May propose changes" switch in Settings › AI Apps beside the
  `--allow-writes` flag, with its review sheet; a library on another computer
  through `ssh HOST ibis mcp`; then the MCP Registry listing.
- **Every client:** Claude, Cursor and Codex qualified, and one real outside
  client on the stable tier; VS Code Citation Picker for Zotero qualified
  against the editor endpoint. The Pandoc and Quarto filter and the Obsidian
  plugin, thin clients of `ibis` already in `plugins/`, qualified inside
  Quarto, RStudio and Obsidian; the plugin listed in Obsidian's community
  directory, which needs a repository of its own. On request: a same-user
  socket to the running app (no network listener) and thin editor clients.
- **Also:** customizable shortcuts; accessibility with NVDA, Orca and input
  methods across the whole product; published engine and CLI limits for start,
  search, cite and memory in the performance checks.

### 1.0 Stable

Everything in M0 to M5 qualified, then the maintainer promotes it. Paid signing
is decided near 1.0: Developer ID and notarization on macOS, Windows signing,
then the official Homebrew cask and Windows App Actions. The documentation site
is complete. From 1.0, an update keeps settings.

## Definition of done for 1.0

1.0 serves both kinds of writer equally (the maintainer, 2026-11-26): people
in Word and Google Docs, whose coauthors must be able to keep editing a
manuscript and its citations, and people in LaTeX, Typst, Pandoc and Markdown.
Word qualifies direct editable citation insertion and bibliography refresh
with both Zotero and BibTeX. Test reopening, locator edits and refresh across
coauthors without a shared library. Google Docs must qualify the direct
editable workflow in [the trial](#m3-documents-by-the-standard). Word-to-Docs transfer
is a separate interoperability check. [Word](https://github.com/ibiscite/ibis/issues/2213) ·
[Google Docs](https://github.com/ibiscite/ibis/issues/2196).

Every row of the generated compatibility table has recorded evidence on the
exact release.

- **Systems:** Native releases for macOS, Windows and Linux, on the supported
  versions ([0074](docs/decisions/0074-latest-os-first.md): macOS 26 and 27,
  Windows 10 22H2 and the latest Windows 11, and Ubuntu 26.04 LTS), reach feature parity across the required workflows and follow current
  platform design guidance using system controls and conventions
  ([ADR 0066](docs/decisions/0066-native-shells-use-system-parts.md)). Linux
  supports automatic paste on X11 and on GNOME and KDE Wayland. ARM64 builds
  are required.
- **Sources:** Zotero 7 to 10, running and closed, with and without Better
  BibTeX; `.bib`, CSL-JSON, RIS, EndNote and a folder of PDFs; 10,000
  references enforced and 50,000 reported.
- **Apps:** VS Code, a TeX editor, Overleaf, Obsidian, Typst, RStudio and
  Quarto, Word, LibreOffice and Google Docs; the reader on all three systems.
- **Agents:** Claude, Cursor and Codex; one real outside client on the stable
  tier.
- **Accessibility:** VoiceOver, NVDA and Orca; Chinese, Japanese and Korean
  input methods; large text, contrast, reduced motion, scaling, right-to-left
  and mixed-direction text.
- **Operations:** a real update on each system keeping settings and the paste
  permission; licence notices, SBOMs and immutable releases; the update-key
  rotation and loss procedure rehearsed; latency, idle CPU, wakeups and memory
  measured on named machines; before each numbered release, the nightly checked
  on all three systems with at most 45 risk-ordered scenarios.

## Later, on request

- **Add by identifier, and proposals for Zotero,** through Zotero's local write
  API: it needs Zotero 10's write authorization and its own review.
- **EPUB and web snapshots in the reader:** PDFs come first.
- **Retraction and status display:** needs a dated data source and its own
  network entry.
- **Local meaning-based search** ([0010](docs/decisions/0010-search.md)):
  keyword search comes first.
- **A Word clipboard field and real footnotes on paste:** plausible but
  unproven and large; the Scan and generated-document routes come first.
- **Other managers' annotations** (Paperpile, JabRef, BibDesk and Skim, EndNote,
  Mendeley, Citavi): each through its adapter, when its users ask.
- **Word Sources.xml:** one output row when Word users ask.
- **Launcher extensions:** `ibis://` links and the command line already serve
  launchers.
- **Command plugins** (`ibis-foo` on PATH, built-ins first): they wait for a
  second outside use.
- **Python and npm clients:** the command line and JSON-RPC serve scripts today.
- **WebAssembly builds** of the rules and readers: no client needs them yet.
- **SSH beyond `ssh HOST ibis mcp`:** the person's own SSH covers the first need.
- **More interface languages:** as translators offer them.
- **A web version for reading and citing** ([0067](docs/decisions/0067-whatever-people-have.md)):
  planned after 1.0 over the same engine; nothing before 1.0 may block it.

## Do not build

- **An Ibis Zotero plugin before 1.0.** Exact selection comes from Better
  BibTeX where present.
- **Reference storage, import or sync,** or a replacement reference manager.
- **A PDF or annotation editor.** The reader is read-only.
- **A browser extension,** blocked on Overleaf's written agreement.
- **A language server.**
- **The Zotero Web API, iCloud settings sync** or a plugin marketplace.
- **Hosted share links or accounts.** A pack is a file.
- **Telemetry.**
- **An AI literature-review writer** or discovery index.
- **A citation-style editor** or general document converter.
