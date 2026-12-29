# Architecture

Ibis shares a Rust engine across the CLI and native desktop shells for macOS
(AppKit and SwiftUI), Windows (WinUI 3) and Linux (GTK 4 and libadwaita).
This page describes this checkout.

## Layers

Each layer uses only the ones below it and is usable without the ones above.
Core does no I/O. Each library crate's documentation opens with an example that
uses it alone, and `cargo test` runs it.

| Layer | Crates | Usable alone as |
| --- | --- | --- |
| Core | `ibis-core` | The nouns and pure rules: no file, socket, process, clock or platform branch |
| Readers and formatter | `ibis-sources`, `ibis-csl` | A library file or Zotero read into a snapshot; a snapshot formatted with a CSL style |
| Engine | `ibis-engine` | One `Engine` answering every method of the table and holding citation sessions, in process |
| Transports and background engine | `ibis serve`, `ibis mcp` and `ibis daemon` in `ibis-cli` | The same methods over JSON-RPC, MCP and a same-user socket ([below](#warm-local-engine)) |
| Apps | `ibis-cli`, the native shells, `ibis-native` | The `ibis` command, the picker, native paste |

`ibis-os` sits beside core under everything else: the operating system calls
the layers share (private atomic writes, bounded filesystem work, contained
parser and worker panics, the `ibis` command's place on the system), so core stays pure.
The versioned surface is the contract's JSON ([the CLI reference](cli.md#output-for-scripts-and-agents));
the Rust crates are not published and their APIs may change before 1.0.

## Crates and clients

| Location | Responsibility |
| --- | --- |
| `crates/ibis-core` | Shared model, citation requests/results, key syntaxes, search and delivery rules. |
| `crates/ibis-os` | Whole-file private writes, the bounded filesystem worker, parser and worker panic containment, and the Mac toggle receipt. Depends on no Ibis crate. |
| `crates/ibis-sources` | Read-only file and Zotero readers (`zotero_local`: the local API and its rules, the closed database and Better BibTeX), discovery, database snapshots and file watches. Includes the built-in EndNote [source adapter](source-adapters.md) and, behind the `pdf-reader` feature, the PDF parser that only `ibis __extract-pdf` runs. Each reader declares what its library offers. |
| `crates/ibis-csl` | citeproc-js in QuickJS, ICU4X collation, bundled CSL styles and locales. |
| `crates/ibis-engine` | Typed methods, source lifecycle, prepared citations and citation sessions, settings owner, recents, frame and result budgets. Speaks no transport. |
| `crates/ibis-cli` | The `ibis` executable, its JSON-RPC server and MCP runtime over the engine's public calls, its same-user daemon and the child processes for PDFs, documents and built-in source adapters. Depends on core and engine, and enables the EndNote reader, the document readers and the PDF reader in `ibis-sources` for those processes. |
| `crates/ibis-native` | Native paste with no window toolkit: the target capture, its proofs and their platform calls, and every `unsafe` block they need. The host supplies windows, the paste setting and the keyboard layout. Depends on core only. |
| `crates/ibis-native-ffi` | The pickers’ in-process C ABI: the Mac app’s static library with the macOS clipboard writer, and the WinUI picker’s `ibis_native_ffi.dll` with the Windows capture, clipboard write and checked paste. On the Mac it uses `ibis-os` to verify and answer the CLI’s toggle request. |
| `native/macos` | The native Mac app. AppKit owns the window and shortcut, SwiftUI presents the picker, and the daemon handles the library and citations. |
| `native/windows` | The WinUI 3 picker and Settings. Starts `ibis.exe __picker_daemon`, which relays the framed picker stream between its pipes and the warm engine (`IbisPicker/PickerEngine.cs`), and loads `ibis_native_ffi.dll` to paste (`IbisPicker/NativePaste.cs`). |
| `native/linux` | The GTK 4 and libadwaita picker and Settings. Starts `ibis __picker_daemon`, which relays to the warm engine, and sends and reads its turns with the core and engine types (`src/engine.rs`). |

Documents are parsed in `ibis __document`. Those readers are behind the
`documents` feature, enabled by the CLI. See the
[CLI reference](cli.md) for CLI, JSON-RPC and MCP contracts.
Library results carry `source_health` from the state they read; later refresh
failures cannot change it.
The engine opens a document without following any link. A file a person names
or picks becomes a `Chosen` first: its links are followed once, there, and the
real place is what is used and saved. A link that leads off this computer's
disks or to another kind of file is an error, never a guess. Only code that
holds the person's own choice makes a `Chosen`; it can't be read from a request.
A path from a document or a library never becomes one. In `check` and
`bib_check` a path from an AI app is a `NamedByApp`, which is read where it says,
refusing links, unless it leads into the folder of an open library or a
project's `.bib`.

The [Python stdio client](../GUIDE.md#test) is a reference consumer
of `ibis serve --stdio`. It frames requests and reads replies through the CLI process.

## Warm local engine

The command line, MCP and every native app share a background `ibis daemon` process. A client starts
it on demand. The apps reach it one way on every OS: they start the bundled
`ibis __picker_daemon` on their
standard streams, which relays frames to the daemon, holds the delivery fence
and, when no daemon of its own build can be used (none starts, it is full, or
another build runs it), serves the app from an engine of its own. The public socket protocol uses the same JSON-RPC dispatcher
and method table as `ibis serve --stdio`. The CLI uses the engine's typed
replies for its terminal output. Each `ibis mcp` still speaks MCP over stdio
to its AI app and relays that session to the daemon's existing MCP runtime.
Native shells call the shell section of the same method table. The engine
answers each picker connection (`ibis_engine::picker::connection`); the daemon
and `__picker_stdio` keep only framing, the delivery fence and the
acknowledgement deadline. Every `library/open` starts a check of the open
library beside the reply, one at a time per process, so a reference added in
a running Zotero is found as the person types. The check only reads: the
connection takes up what it found at the next search or opening, so every
other turn acts on the rows the shell last showed. It reads only what Zotero
reports changed; a read that would start over (Zotero restarted, sharing back
on) runs whole on an engine of its own, which the next opening without a
citation in progress takes up. A slow, closed or refusing Zotero never delays
the picker or its copies.
`library/open` returns the opening immediately. Its `revision` stays fixed
while the revision of each picker state advances with input. When a read is
needed, the first reply says `loading`. A matching last good snapshot stays
searchable. A different file, profile or Zotero selection starts empty.
The engine reads on a worker and accepts the result between turns, preserving
the current query and restoring the draft only once the library is ready.
It pushes the completed opening as an `opened` event with the same opening
revision, also to a connection that never subscribed. A replacement opening cancels the read and
the engine discards even an already queued completion for an older revision.
A delivery and its acknowledgement stay together on the stream. Word takes
the same change through one HTTP subscription outside the pane's turn queue.

Every picker reads and writes the Nightly app's settings folder, the one
`--app-libraries` reads (`settings::Channel`). A summon of the GTK picker's
hidden window opens again on its connection, so the warm engine checks the
library and resumes the search; a connection that ended while hidden starts
again once and resumes there, never replaying a copy or a settings change.

An opt-in editor endpoint lives in the daemon. A shell waits on a separate
picker connection, so search and delivery keep their ordered stream. A
tokened loopback request binds the opening to the editor's chosen format
and form. The same delivery turn checks the citation before returning it
over HTTP, after the shell acknowledges any requested clipboard write.
The last waiting shell's departure closes the listener.

- Linux uses a `0700` directory at `$XDG_RUNTIME_DIR/ibis`. macOS uses a
  `0700` directory at `$TMPDIR/ibis-<uid>` with a short `/tmp` path when the
  socket name would exceed `sun_path`. Each end checks the peer UID with
  `SO_PEERCRED` on Linux and `getpeereid` on macOS.
- Windows uses a local named pipe with `FILE_FLAG_FIRST_PIPE_INSTANCE`,
  `PIPE_REJECT_REMOTE_CLIENTS`, a DACL for the current user SID and a token
  SID check on each end. [Win32 named pipe access rights](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)
- Each installed Ibis keeps its own engine: the configuration directory and
  the folder the program lives in choose the instance, named by 16 hex digits
  of their hash so socket paths and pipe names stay short. A command linked
  elsewhere, such as `~/.local/bin/ibis`, joins the installation it points
  to, so the native app and an installed Nightly never refuse each other.
  Every instance shares the person's files. A startup lock serializes launches. The daemon holds a separate
  lock for its lifetime. Both ends exchange a protocol version and build
  identity before dispatch. A newer client of the same installation asks an
  older daemon to finish accepted work, then starts the replacement. Clients reconnect with backoff
  after a crash. A lost reply to a write leaves its outcome uncertain.
  The private Settings and picker format RPCs have separate methods for reads and changes. Native
  Mac Settings retries reads and discovery on reconnect. If a change reply is
  lost, the client can read back the exact requested value to confirm the
  write. It sends the change once.
- The engine stays warm while a client is connected and exits after 60
  seconds without clients. That interval covers short terminal workflows and
  bounds how long it stays in memory.
  On Unix the parser supervisor uses a pipe to end the process group even
  after a hard crash.
  Windows uses the existing kill-on-close Job Objects.

The daemon retains up to four recent CLI and MCP library selections so
matching clients reuse the same index. Different selections see their own
records and health, even when they share parsed file records. File opens check
the current bytes before reuse. Folder libraries and files with attachments
are reread on open so changes to their other files are visible. The process
shares the formatter and keeps citation sessions scoped to their connections.
CLI and MCP source adapters start in the invoking process's working directory.
Direct socket clients supply absolute file paths.

The daemon owns CLI settings writes, watches settings files for hand edits
and clears stored recents when the saved switch is off.
When engines use the same profile, settings and recents use the settings
file lock. A recents save rewrites only the apps that engine recorded and
keeps every other app's list, so two engines never drop each other's history. Paste approvals in
`apps.json` belong to `ibis_engine::grants`, which keeps no copy in memory:
every answer reads the file and every change rewrites it under
`apps.json.lock`, so two processes never undo each other's choices. A writer
that times out waiting for the delivery lock retries once if another writer
saved during the wait.

A shell that writes the clipboard itself, such as the
[WinUI picker](../native/windows/README.md) or [GTK picker](../native/linux/README.md),
starts `ibis __picker_daemon`. It authenticates the same-user socket or
named pipe and relays the picker session to the warm engine. The engine checks
the preview ticket and waits for the shell to acknowledge the grant.
Each method row supplies a monotonic deadline for the request and reply.
For Word, a held acknowledgement frees the connection for field requests.
The relay retains the delivery fence until it forwards the matching receipt
reply, the shell disconnects or the held write expires. A successor waits
for that fence before opening its listener. If no daemon of its build can be used, the relay serves the shell
with an engine of its own, as `ibis __picker_stdio` does.
The engine interprets captured app identifiers on the running operating
system for both format selection and paste policy.

The daemon is meant to be a speed-up, never a requirement.
`ibis __picker_stdio` is a private engine that answers the same picker turns
on its standard streams; every relay falls back to it. It never connects to
a runtime directory or socket that is not the person's own. The engine keeps the search and
highlight in the picker's connection. A summon less than ten minutes after
the window hides can resume the session. With Citation history on, picker
connections save added references and their details to `picker-draft.json`
as they change, one citation for each library: another library starts with its
own, and coming back finds the one that waited. Shells ask for `resume: true, summoned: true` on a fresh
opening. On a new connection, the engine restores a saved citation younger
than ten minutes, resolves its references afresh and reports it through
`state.resumed`. For a reconnect during the same opening, shells send
`resume: true, summoned: false`. The saved citation carries its references,
details, order and one-time format. A citation staged from a document's own
history also carries its app and document identity: an opening elsewhere, or
one that doesn't name the document, drops it and keeps the other references.
Every request of an opening names the same `history_document`, including a reload.
For Writer’s Add Citation command, the shells pass a random `writer_token`
instead. The engine takes the matching name and path digest once, only over
Writer, and keeps them for reloads on that connection. Before inserting,
the add-on checks the original live document and saved location again.
A window alone cannot confirm a Writer document. When the add-on is
outdated, the handoff has expired or the format has no editable fields,
the picker offers Copy and leaves the paste to the person.
The typed search lives in the warm session.
The Mac PDF preview reports the page it shows and any printed page typed there
through `picker/pdf-place`; `ibis_engine::picker::pdf_places` keeps the page
and a learned printed-page offset per attachment in `pdf-places.json`, and
Peek returns them with the PDF. Verified page labels win over an offset.
Every Return carries a new
`DeliveryId`. Before granting a delivery, `ibis_engine::delivered` claims it in
`deliveries.json` under a lock all processes share. A repeat of a recorded ID
returns `already-delivered`, even after a restart. That a collected citation
leaves for a document is flushed to disk before it goes. After a power cut Ibis
then never offers one that went out; with a damaged record it offers it and
says to check the document. A held Word write stays
unknown on disk until the engine receives its outcome.

## Data and identity

`ibis_core::contract` defines records, attachments, notes, annotations,
collections and tags. Both Zotero readers load references,
tags and collections.

Objects use `ItemRef { library, key }`. Library IDs are opaque tokens, not
paths or citation keys. A private `library-ids.key` makes them repeatable on
one computer. File IDs follow canonical paths; Zotero IDs identify the profile
and selected personal or group library across live and closed reads. If the
key cannot be stored, IDs last only for that process. `doctor` reads the key
without creating or repairing it.

Snapshots are immutable and share unchanged objects. Each object has a
`cite` fingerprint for citation data and a `full` fingerprint for all shown
data. Search metadata can change without invalidating a citation. Citation
keys retain their source and aliases; conflicting or ambiguous keys are
refused for key output.

Errors and citation refusals carry a stable code, a catalogue message id with
arguments, exactly one `Recovery` action and a `FocusTarget`. Core maps every
`ErrorCode`, `ErrorReason` and `CitationError` exhaustively; a new variant needs
a recovery before it compiles. The JSON envelope, refusal outcomes, source-health
refresh failures, MCP tool errors and native command errors carry these facts.
Desktop status also carries `failure` and `retained_failure` alongside its
rendered status text; preview refusals carry `failure`. Clients render the
message from the catalogue in `locales/` and dispatch the declared recovery. Each
error's recovery and focus are in `crates/ibis-core/src/contract/recovery.rs`.

Treat `ItemRef.key` as opaque. Display labels and citation keys are separate.
Format previews use prepared engine text; another output shows its labeled
example until a prepared result is available. MCP fallback refs are opaque
digests resolved against the current snapshot, never embedded lookup IDs.

Native command infrastructure has a closed operation enum with its own catalogue
messages. Backup recovery chooses a backup, downloads it, retries or upgrades;
shortcut recovery chooses a shortcut, retries or opens Ibis. The command registry
wraps these failures at the IPC boundary and tests every generated error schema.

## Sources

Ibis keeps no references of its own. The app, picker, document add-ins and
commands read the place a person chose: Zotero, a library file, or a folder of
PDFs. A new reference goes there too, through Zotero's own API or as an entry
appended to the `.bib`, and Undo takes it back while it is unchanged. A
reference is changed in Zotero or in its file, which **Edit** opens.
No entry can stop the others from being read: one that is broken is left out and
named. Of two entries with one
key the first is read, as in BibTeX and Biber, and a different second one is
named so the person can give it its own key. Two entries with one DOI are two
references. A document keeps its own copy of what it cites, so a citation still
renders when its source is gone, and a key that has moved to another work names
that new work only in new citations.
AI apps and desktop search read the chosen source, under its original IDs and
attachment permissions.

Every reader returns one `LoadedLibrary`: its id, kind, the capabilities it
declares, an immutable snapshot and warnings. The engine asks a library's
capabilities, never its kind, whether agents may read its attachment text or
propose changes to it; the kind only chooses which reader serves a request.
BibTeX named as such declares proposals; BibTeX and CSL-JSON declare native
keys and attachment text; RIS and CSV declare records only; Zotero declares
its keys, aliases, conflicts and attachment text in both read paths. Each
library's `revision` is its snapshot's full fingerprint.

[Source adapters](source-adapters.md) are separate programs that read a
manager Ibis has no reader for and answer one whole-library read over stdio
(`ibis_core::contract::adapter`). The engine resolves built-in names and
the absolute executable paths approved in the person’s device configuration.
`ibis_sources::adapter` bounds the whole read to 64 MiB and two minutes, and
keeps identity (a keyed digest of the adapter's name and `scope`), CSL
validation, the private-link filter and key claims to itself. Adapter
libraries declare records, and keys only when the adapter says it has them.
They are read on open and on reload; a failed read keeps the last good one.

A folder of PDFs is a library of kind `folder` whose records are its
`ibis-references.bib`, read by the BibTeX reader with BibTeX's capabilities
except proposals.
`ibis_sources::folder` lists the PDFs, and a read warns `pdfs-not-kept` when
one has no entry. Only `Engine::keep_folder` writes it, appending entries for
new PDFs from what the PDF child (`ibis __extract-pdf --details`) read, through
the proposal writer's lock, change check, atomic replace and backups.

File formats and limits are in [compatibility](compatibility.md#library-files).
Files are bounded to 64 MiB. Parsers report skipped records without discarding
valid neighbours. Import preflight uses the same file readers and EndNote
adapter, without publishing a library or opening its attachments.

The PDF reader owns a private on-disk indexing queue keyed by the opened
file's identity and modification stamp. The warm engine resumes queued PDFs.
The worker publishes text after a stable read. A page helper (Vision on Mac,
Windows OCR on Windows, Poppler and Tesseract on Linux when both are installed)
receives the same bounded PDF input and returns one physical page per call,
so each recognized page can be checkpointed. Model startup and recognition
share a three-minute per-page limit in the worker. File access and MCP
attachment grants are checked again when a client requests passages.

Both local readers require Zotero 10 and use the same pinned Zotero-to-CSL
mapping. An older local API or database prompts the person to update Zotero.

- **Running:** Ibis checks the server ID and local transaction counters,
  including unsynced edits. A matching inventory skips item reads. Better
  BibTeX keys outside Zotero’s own field are checked separately. A changed
  API instance or backwards counter forces a full read.
- **Closed, or running without its API:** Ibis copies Zotero's database, and
  its log when the log holds changes, to a private temporary folder, closes
  Zotero's files and lets SQLite read the copy. It takes no lock, writes
  nothing beside the database and removes the copy after the read. A copy counts
  only when the log is the same before and after, or is empty and the database
  reads the same twice, and the database is still the same file; otherwise the
  copy starts again, at most three times. A refresh with no change since the
  last one copies nothing.
  Userdata schemas below 129 predate Zotero 10. Schemas above 131 read with a
  source warning after required table, column and lookup shapes validate;
  incompatible layouts are refused.

Missing Zotero groups fail instead of falling back; several closed profiles require a named choice. Disagreeing citation keys stay visible and block key output.

Readers accept a change after two identical reads; network and unknown mounts use manual refresh and report `live-refresh-off`. Cloud placeholders (the file system's own online-only flags, or an iCloud stub name) are refused before reading with `online-only-file`, the only reason whose words ask for a download; a file still being saved reports `file-changing`, a refused open `file-permission`, a moved file `missing-file`, and any other read failure no reason. Each file load shares two seconds of waiting on filesystem calls; its own work between calls (comparing reads, settling, parsing) does not count, and a library read that delivers at least 1 MiB every two seconds keeps going, so each read at the 64 MiB limit waits at most about 130 seconds, and a reload, which reads twice, about 260. A read that runs out of time reports `file-read-timeout`. Calls share eight slots and optional attachment batches can hold at most four slots and skip immediately when capacity is unavailable, leaving availability `unknown`. Desktop loads carry the request's cancellation token through every file open and have a two-minute deadline, four per source family. Decoding is pure: the source probes attachments in one batch under the load's deadline, capped at 256, and unchecked ones stay with `unknown` availability. A failed refresh keeps the previous snapshot and reports its health; stale results cannot publish.

## Citations

One `CitationRequest` holds ordered items, fingerprints, locators, prefixes,
suffixes, forms, output and locale. Repeated references are allowed. The
engine returns text, HTML/RTF where supported, display markup, per-item
outcomes, losses, notices and a content hash. Unsupported forms are refused;
fields an output cannot carry produce typed losses.

Key syntax capabilities live in `ibis_core::syntax::CAPABILITIES`. The engine's
`outputs` list supplies IDs, names and supported forms to CLI, MCP, menus and
settings. Formatted output uses citeproc-js on one worker with a bounded
queue, cancellation, time and memory limits. The compressed style bundle
loads the requested style and locale. Formatting, MCP reference views and record
writers require immutable `CitableFields`, constructed only by the privacy
filter: no notes, annotations, private links or device paths in values. Source
identities and citation keys stay separate from metadata. Zotero differential fixtures
check output independently of the renderer.

The decoded projection checks visible text and markup attributes before keeping
any rich-text runs. `PublicUrl` owns URL parsing and refuses local names and
special-purpose literal addresses (IPv6 requires native global unicast).
`DoiLink` owns DOI identity and resolver links; dot path segments are refused
before any serializer, including citeproc. BibTeX identifiers and keys use
verbatim values, with balanced literal braces and no TeX commands; prose keeps
TeX escaping. Names are normalized once with both particles retained. When
both occupy one name, BibLaTeX's single prefix holds the dropping particle and
the protected family includes the non-dropping particle, keeping particles
out of given-name initialization. This keeps every name word; CSL-JSON is
required to preserve both explicit particle roles on reimport. Reading BibTeX,
a lowercase von-part is a non-dropping particle, as Zotero and Better BibTeX
read it ("van der Berg" in APA); only an explicit `useprefix=false` makes it
drop, which is where Ibis differs from Pandoc's BibLaTeX reading.

`engine.citations()` owns a bounded registry: one picker session and up to 64
connection sessions. Submission reserves order before workers run. A newer
preview retires the session's previous preview, its forms and queued
bibliography work. Running bibliography work keeps its own cancellation owner;
closing a session stops all its work. Connections close their registry entries.
One-shot RPC/MCP cite calls reserve independent operations and answer every
accepted request; interactive preview supersession does not swallow their replies.
Session failures carry a typed `Problem` with its catalogue message, recovery and
focus. BibTeX and DOI links use the same preview and checked commit as citations;
record exports pass through `ibis_core::citable::share_fields`
(`crates/ibis-core/src/citable.rs`), which drops notes, annotations and device links.

A pack of references (`Engine::share`, [#1953](https://github.com/ibiscite/ibis/issues/1953))
plans its files once for both the preview and the write: the reading list page
from the formatter's display tree, escaped by the pack writer with links only
from `DoiLink` and `PublicUrl`; `References.bib` from the `bibtex` output; and,
when asked, PDFs located by the source's own attachment rules with
`outside_library` off and opened by `pdf::LocalPdf`. It creates a new zip
(`zip`, stored entries) or folder and never replaces one; its answer names
files inside the pack, never a location.

The idle worker sleeps while Ibis is hidden.

Desktop drafts, previews, display trees, locators and all six citation forms
come from core through generated bindings. Output and locale resolve together
before item formatting; the formatter receives the validated style and bundled
locale. Human CLI record renderers receive only presentation rows made from
`RecordSummary` and citation-key status, without lookup identities or raw JSON.

A prepared citation pins its request and fingerprints. Commit re-cites it
against current data and requires the shown hash. Changed or removed items,
ambiguous keys and changed Zotero generations refuse it, including a changed
record that would produce identical text. Checked content retains its session
identity and the citable revision checked during commit; the app holds the engine's final freshness guard while writing the
clipboard on the main thread. Clipboard and paste proof remain native-owned.
Enter sends one `picker/deliver` with the shown ticket and content hash. The
engine re-cites and commits the citation, checks it against the project keys it already knows, claims the
delivery ID and returns one grant containing the text with its
HTML and RTF, the plan (paste, or copy with its reason) and any Word field.
The shell writes the clipboard, pastes when the plan says so and answers with
one receipt.

A Return never opens the project's `.bib`, which can be large or in a cloud
folder. `ibis_engine::additions` writes a row per cited reference to
`cited-references.json` before the grant; the row also reserves the key against
another work. A confirmed citation makes its rows wanted, a declined one removes
them, and one without an answer stays for the person to decide, also after a
crash. One worker per file then reads it afresh, appends every wanted reference
under exactly the cited key, and removes a row only once a read finds it. That
runs after a citation, at start, when a picker opens on the project and on Try
Again. A key the file gives to another work is never written or replaced. Two
different DOIs refuse the citation when the file was already read; every other
clash is told afterwards, also for a project that adds nothing. The
rows still open are what `project-additions` and the picker's notice show, and
`picker/project-decide` answers them.

Bibliographies name unrenderable records in `left_out`
and keep the rest; their receipt pins the selected records, including those
left out.

Receipts, `--strict` and caller-supplied records are specified in the
[CLI reference](cli.md#receipts-and-strict-citations); records open no library
and never combine with `--keep-order`.

One locator parser serves search, the Page field and the CLI (all 29 CSL terms, ranges, quoted labels; a typed label overrides the default type).

A project (stored under `writings` in `settings.json`) is an optional name, format and `.bib` in `settings.json`; the engine remembers one per app, and CLI/editor clients select one explicitly. The engine reads a project's `.bib` in the background when a picker opens on it, and a delivery asks only for the keys known by then. `ibis_engine::additions` appends the cited references afterwards; see [the grant](#desktop-app). Editor requests carry their own context and never borrow the captured app's bibliography. Projects grant no paste authority and receipts never carry paths. Bibliography checks, `--strict` and stale-identity rules are in [project commands](cli.md#projects).

## Desktop app

Native shells use their system controls and share each platform's own views
([design](design.md)). Logos and icons come from `brand/`.

The picker and citation previews reserve work before it starts and discard stale results.

`locales/en-US.ftl` supplies interface text and messages for the CLI, MCP and
native app. Until the wording is frozen it is the only catalogue; a
translation is another file with the same messages, and the app speaks one
language per run. Generated bindings and output lists come from Rust; front ends
do not maintain separate output vocabularies.

`ibis_engine::settings::Owner` serializes settings changes; engine settings hold
the cross-process lock and perform atomic saves. Backup validation and preparation
are shared; desktop owns dialogs and single-use restore previews.

The engine's Settings declaration owns the panes (with each system's icon),
groups, rows, one help line and a longer tooltip per row, search words,
controls and Fluent messages. A shell draws each row by its control kind
(toggle, choice, shortcut, library, status, text, action), so a setting of a
kind the shell already draws needs no shell code. Every row declares a
capability and may be dimmed until a switch is on; the engine returns the panes
and rows the shell supports, leaves out empty panes, and resolves their wording
for its platform and language. A status row lists its states, each with its
words and at most one fix. Each saved library comes back from `settings/read`
with one status line and at most one fix, a `PickerFix` id with its label.
`scripts/gen.mjs` generates Swift, C# and TypeScript types and checks the data
against the schema. The engine ranks Settings search across the same rows that appear in each
form, including help and choice labels.

The AI connections row reads `settings/ai` separately from Ibis preferences.
`ibis_engine::agent_apps` shares discovery and edits with `ibis agents`. The
reply gives each app's status, any proposed replacement and the request for
its button, pinned to the observed connection by a revision. The shell sends
that request once and displays the fresh reply. Direct file edits recheck the
observed entry inside the writer lock before staging a private backup and
replacement. The engine prepares the manual setup text and shells write it
to the system clipboard on request.

The engine chooses one output: the selected project, the app's remembered format, the person's
format for its kind (keys or documents), then a suggestion, naming its source. Key formats come first: an app Ibis does not list is suggested the engine's default key output; Word, LibreOffice and other listed document apps a style.
First run asks nothing; the first successful suggested paste remembers the
app's format and reports it once per kind. Delayed delivery cannot overwrite
newer choices. Formats per app live in `settings.json`; paste choices live in
`apps.json`. Nothing polls while hidden. Storage and data flows are documented
in [PRIVACY.md](../PRIVACY.md).

The picker screen's `DeliveryPlan` names the action, target and any reason
for Copy. Return carries the plan that was shown. The engine can revoke an
offered paste before granting the checked write, and a shown Copy stays Copy.
After acknowledging the write, shells send a typed `DeliveryEffect` to
`picker/delivery-receipt` with the original delivery ID. A lost reply never
triggers another native write. Paste uses a one-use proof tied to
the target, picker presentation and clipboard generation:

- **macOS:** requires Accessibility and paste-event authorization. Captured
  document and input-surface identities must still match. Secure input,
  intervening key/button input, changed clipboard, expired proof or uncertain
  focus causes copy with a reason. Identity checks read no document titles or
  field values. Selected text is read separately for search. Foreign-window
  checks and posting are sequential, so programmatic changes inside one
  surface are not fully detectable.
- **Windows:** `ibis-native` owns the clipboard and guarded Ctrl+V. The guard
  checks target identity, clipboard sequence and held keys.
- **Linux:** paste starts off. With paste enabled, GTK checks focus on X11
  or uses the keyboard granted by the desktop's Wayland portal. It uses the
  same held delivery turn with a desktop-wide permission. Where the
  destination's process names an app (a Flatpak ID, else the program's file
  name, found through XRes on X11 or the accessibility bus on Wayland), the
  app ID chooses formats and recent citations, never the paste choice.
  Interpreters, sandboxes and bus proxies name no app.

Paste refusals do not retry; permission recovery needs a fresh summon and
Enter. Platform coverage is in [compatibility](compatibility.md).

## Native macOS shell

The [native Mac app](../native/macos/README.md) is an AppKit menu-bar app with a
key-capable, non-activating `NSPanel`. SwiftUI and AppKit render stock
controls. The shell owns selection, focus, scrolling and window lifetime.
The daemon supplies result summaries, recent references, settings, formats
and citation previews over JSON-RPC. `scripts/gen.mjs` generates the Swift
request and reply types from the picker rows in `ibis-engine/src/method.rs`.

The Mac format chooser sends its query and the shown revision to
`picker/format-menu`. The engine returns matching formats grouped by
suggestion, recent choices, pins and catalogue section. Pins are shared with
Settings. Recent choices include formats selected for one citation during
the daemon’s lifetime and remembered app formats. Choices that cannot be
remembered go through
`picker/act` with `{"intent":"use-format","id":…}`. The **Share references**
group contains the record outputs, including DOI links, Reading list and
BibTeX. They copy the current references and clear on successful delivery.
Reading list uses the same share-safe fields and default APA bibliography
formatter as the CLI share pack. To show a live preview, send
`picker/format-preview` with the choice's `id` and the shown state's
`revision`. The engine returns a bounded, styled citation and bibliography
entry when the output has one. An empty draft previews the highlighted
reference. The read is cached for the shown revision and leaves the delivery
ticket alone. Shells discard replies when the highlight or revision changes.

Return, the main button, a delivery command and a chosen row all send `enter`,
with the shell's input count (`press`), the revision on screen (`shown`), the
variant asked for and whether the keys that copy were down (`copy`). The engine remembers what its last screens showed, so
it alone decides whether the press delivers: now, or with the library when the
picker is still opening. It answers with `deliver`, the ticket and intent to
send, and the shell has one rule: deliver if nothing was typed, moved, composed
or closed since that press. Running a command the same way returns the query to
display and feedback in `reads_as` or the notice; a chosen row sends its ID.
After a refused search or move the engine also refuses what was typed ahead,
until the shell reads `picker/format` and shows what was kept. That reply, and
the reply to a press that ran a command, retire every press made on an earlier
screen, so a second Return cannot act on what the first one uncovered.
If the shell needs to do something, `effect` names it, once, after applying
that reply: run a command as its key would, open a link or file (at a page),
copy text, Quick Look, reveal a file, or save a copy. Row menus, the palette
and Return all answer in this one vocabulary, so each shell has one executor.

Citation Redo is a `picker/act` intent `{"intent":"redo"}`, with
`state.can_redo` and the `redo` action's `enabled` and `keys` describing
its availability and bindings. It repeats one edit restored by Undo.

The bundled `ibis` finds or starts the daemon through its existing startup
lock and build-skew policy. The app opens its own picker connection with the
same handshake and verifies the server's effective UID. The connection has
its own library selection and preview, and shares the daemon's file and
formatter caches. After a disconnect, reads restore that selection on a new
connection. Enter always needs a preview from the current connection.

Delivery begins with the shown preview's one-use ticket. The daemon recites
it and keeps the checked preview, library publication lock and settings
writer lease through the shell's acknowledgment. The shell holds a local
file lock that keeps a replacement daemon from starting while the native
effect is in flight. The initial acknowledgement is due within the delivery
budget. A held Word insertion has its own deadline through the receipt reply. The C ABI writes the engine's plain text, HTML and RTF in the app
with the Accessibility grant. It then uses the existing focus, clipboard and
timing checks to paste after the panel hides. A lost delivery reply is never
replayed. Nor is a picker intent:
a reconnect starts a new, empty session, so the shell refuses the intent and
opens again rather than change a citation the engine no longer holds.

The native bundle has its own settings profile and Accessibility grant.
The Reader draws PDF pages with each system's own views
([Citation details, Peek and Preview](design/inspector-and-reader.md)).

### Ibis window jobs

The [Ibis window](design.md#the-ibis-window) uses the `home/*` shell
contract in `ibis-core/src/contract/home.rs`. Its connection is independent
of the picker so a document check or pack leaves search and citation delivery
available. `home/model` supplies sections and labels from the engine.
`changes/subscribe` is asked once on a connection. From then on `ibis/changed`
carries one event at a time: first what stands now, then each change. A
connection that ends is replaced by a new one, which hears what stands again.
`home/start` returns a job ID, and `job` events carry the current phase,
selected document and final result. Cancelling
a job or replacing a document check invalidates its worker before signalling
cancellation. Closing the connection drops the job and its document data.
The shell reads results on the original connection and handles clipboard,
open and reveal actions in response to the person’s request.

The engine uses the same document scan, export, static formatter and pack
writer as the CLI. The window’s check can collect links and citation keys
in one scan. Online checks use the existing policy and client for web
links and Crossref. Cited projects the acknowledged delivery history with
the open library’s records. When macOS can identify a local document for a
delivery, history holds its file name and a digest of its path, and the
last five citations made in it with their pages, for the picker to offer
again. Each group can also hold a version, date and DOI for each recent
keyed dataset or versioned work, with a fingerprint of its identity. Check
Library compares these locally, including in apps without a known document.
History never holds the written citation. The
`recent_citations` setting gates the history and the saved picker draft.

### AI additions

The engine's `write` module owns the add boundary for MCP and native review.
An add resolves an authoritative identifier when Online actions allow it,
checks the destination for duplicates and either appends a verified record or
saves a pending confirmation. App settings govern whether the request may
reach publication. BibTeX additions preserve existing bytes and use the
backed-up file writer. Zotero 10 additions use the authorized desktop API with
a version precondition. Receipts pin Undo to the added entry and version.

The `system/action` read returns confirmation, receipt and review rows from the
local journal. The desktop shell performs `system/reference-change` only for a
person's decision. MCP has no edit, delete, approve or Undo method. Citation
verification also uses the system contract: the engine supplies statuses and
precise correction spans, and the picker copies the corrected text.

Shortcuts on the Mac sends its own actions: `for_shortcuts` in
`system_actions.rs` lists them, and a document check is
`check-document-for-shortcut`. They run on `Engine::open_granted`, an engine
of its own that finds which chosen libraries are in `shortcuts_libraries`
before it reads any, opens only those, and refuses any other file. Libraries
that are off are never read or synced, and the app's own session stays as it
was. With several Zotero profiles only the signed-in account tells them apart,
so one without an account, or with an empty personal library, is refused, and
each read checks the account in the selected local database before reading
items. The live API would return a personal item just to identify the account. The Spotlight switch,
`spotlight_libraries`, grants only titles.
Suggestions and online checks made from it can't draw on the rest. A new
intent that reads a library belongs there too.

## Engine model

```
inputs → model → operations → outputs → thin front ends
```

- **Inputs:** sources (Zotero, `.bib`, CSL-JSON, RIS, EndNote, adapters, a
  folder of PDFs) and documents (Markdown, Quarto, LaTeX, Typst, DOCX, ODT).
  Untrusted parsers run in a child process of `ibis`.
- **Model:** five nouns. A
  **Source** is a snapshot with declared capabilities.
  A **Selection** is ordered references with optional anchors, prefixes,
  suffixes and forms. An **Anchor** is a place inside content; a locator is a
  projection of it. A **Context** resolves optional facts (app, site, project,
  explicit choice) to format, style, locale and bibliography. An **Output** is
  written to a **Sink**: clipboard and paste, editor reply, file, standard
  output, drag or open.
- **Operations:** `find`, `locate`, `render`, `scan` and `propose`. Check,
  format, export and share are compositions of `scan` and `render`.
- **Four declared tables:** methods, sources, outputs and
  targets. Rows say what they offer or `needs`, their `network` use and whether
  they are a `palette` verb. Consent screens, PRIVACY.md, MCP tools, the ⌘K list
  and the compatibility guide derive from them.
- **Front ends** are projections with no handlers of their own. Settings have
  one schema; everything Ibis says reaches people as a `Problem` in the notice
  slot.

Adding a manager costs one adapter and the conformance suite; a document type,
one scanner and fixtures; an output, one row and one writer; an app, one target
row with evidence; a front end, one projection.

## Vocabulary

A **deep module** hides much behaviour behind a small **interface**; a **seam**
is where two modules meet and behaviour can be swapped. Apply the **deletion
test**: if removing a module only moves its complexity to its callers, it earns
its place. One adapter is a hypothetical seam; add the seam when a second
exists.
