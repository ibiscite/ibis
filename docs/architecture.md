# Architecture

Ibis has a Rust engine, a command line, native desktop shells for macOS
(AppKit and SwiftUI), Windows (WinUI 3) and Linux (GTK 4 and libadwaita), and
the Tauri desktop app, which gets maintenance only until the native shell
replaces it on each system
([0065](decisions/0065-one-warm-engine-thin-shells.md#tauri-maintenance-and-native-cutover)).
This page describes this checkout. Plans live in [ROADMAP.md](../ROADMAP.md).

## Layers

Each layer uses only the ones below it and is usable without the ones above;
`engine_boundary.rs` in `ibis-engine` checks the crate graph and that core
does no I/O. Each library crate's documentation opens with an example that
uses it alone, and `cargo test` runs it.

| Layer | Crates | Usable alone as |
| --- | --- | --- |
| Core | `ibis-core` | The nouns and pure rules: no file, socket, process, clock or platform branch |
| Readers and formatter | `ibis-sources`, `ibis-csl` | A library file or Zotero read into a snapshot; a snapshot formatted with a CSL style |
| Engine | `ibis-engine` | One `Engine` answering every method of the table and holding citation sessions, in process |
| Transports and background engine | `ibis serve`, `ibis mcp` and `ibis daemon` in `ibis-cli` | The same methods over JSON-RPC, MCP and a same-user socket ([below](#warm-local-engine)) |
| Apps | `ibis-cli`, the native shells, the Tauri app, `ibis-native` | The `ibis` command, the picker, native paste |

`ibis-os` sits beside core under everything else: the operating system calls
the layers share (private atomic writes, bounded filesystem work, contained
parser and worker panics, the `ibis` command's place on the system), so core stays pure.
The versioned surface is the contract's JSON ([the CLI reference](cli.md#output-for-scripts-and-agents));
the Rust crates are not published and their APIs may change before 1.0
([0056](decisions/0056-open-layer-for-research-material.md)).

## Crates and clients

| Location | Responsibility |
| --- | --- |
| `crates/ibis-core` | Shared model, citation requests/results, key syntaxes, search and delivery rules. |
| `crates/ibis-os` | Whole-file private writes, the bounded filesystem worker, parser and worker panic containment, and installing the `ibis` command and its toggle receipt. Depends on no Ibis crate. |
| `crates/ibis-sources` | Read-only file and Zotero readers (`zotero_local`: the local API and its rules, the closed database and Better BibTeX), discovery, database snapshots and file watches. Includes the built-in EndNote [source adapter](source-adapters.md) and, behind the `pdf-reader` feature, the PDF parser that only `ibis __extract-pdf` runs. Each reader declares what its library offers. |
| `crates/ibis-csl` | citeproc-js in QuickJS, ICU4X collation, bundled CSL styles and locales. |
| `crates/ibis-engine` | Typed methods, source lifecycle, prepared citations and citation sessions, settings owner, recents, frame and result budgets. Speaks no transport. |
| `crates/ibis-cli` | The `ibis` executable, its JSON-RPC server and MCP runtime over the engine's public calls, its same-user daemon and the child processes for PDFs, documents and built-in source adapters. Depends on core and engine, and enables the EndNote reader, the document readers and the PDF reader in `ibis-sources` for those processes. |
| `crates/ibis-native` | Native paste with no window toolkit: the target capture, its proofs and their platform calls, and every `unsafe` block they need. The host supplies windows, the paste setting and the keyboard layout. Depends on core only. |
| `crates/ibis-native-ffi` | The Mac picker’s in-process C ABI and the macOS clipboard writer shared by the desktop shells. It uses `ibis-os` to verify and answer the CLI’s toggle request. |
| `native/macos` | The native Mac app. AppKit owns the window and shortcut, SwiftUI presents the picker, and the daemon handles the library and citations. |
| `native/windows` | The WinUI 3 picker and Settings. Starts `ibis.exe __picker_daemon`, which relays the framed picker stream between its pipes and the warm engine (`IbisPicker/PickerEngine.cs`). |
| `native/linux` | The GTK 4 and libadwaita picker and Settings. Starts `ibis __picker_stdio`, a child with its own engine, and reads its replies with the core and engine types (`src/engine.rs`). |
| `apps/desktop/src-tauri` | The Tauri app, in maintenance: native windows, clipboard, paste delivery through `ibis-native`, shortcuts, settings dialogs and updates. Depends on core, engine, native and its command macro crate. |
| `apps/desktop/src` | The Tauri app's React interface, shared controls in `ui/`, tokens in `tokens.css`. |

**Tauri app lifecycle (maintenance).** The Tauri app runs the engine in its own
process and manages `ibis_engine::library::Owner`: commands submit intents and
read its current library or view. The owner publishes library status; the app
adds its settings notice and schedules picker and tray effects on the main thread.
Settings-dependent state is created after the plugins and before the event
loop runs (`create_state` in `main.rs`), so no handler, command or second
launch can read it before it exists; setup starts effects. Handed-over
launches are answered one at a time, in order, by `instance::Handoff`: one that
arrives during setup or while another is answered waits its turn.
Every command is `async` unless marked `#[command(main)]`, which answers at IPC
receipt and never waits; settings reads use the owner's published view
(`settings::Owner::view`), so the picker never waits behind a settings write.

The Tauri app links the engine in process, with generated TypeScript bindings;
it is given no PDF reader, so PDF parsing never runs in the app ([0055](decisions/0055-agent-layers-full-text-writes-remote.md)).
Documents (manuscripts for `check` and `export`) are parsed only in `ibis __document`, the
command line's child; the readers sit behind the `documents` feature of `ibis-core` and
`ibis-sources`, which only `ibis-cli` enables, and a desktop test proves them absent ([0060](decisions/0060-one-document-pipeline.md)).
Contracts for the CLI, JSON-RPC and MCP are in [the CLI reference](cli.md); the
desktop also provides the [editor endpoint](parity.md#better-bibtex-cite-as-you-write).
Library results carry `source_health` from the state they read; later refresh
failures cannot change it.

The [Python stdio client](testing.md#python-stdio-client) is a reference consumer
of `ibis serve --stdio`. It frames requests and reads replies through the CLI process.

## Warm local engine

The command line, MCP and native Mac picker share a background `ibis daemon` process under
[decision 0065](decisions/0065-one-warm-engine-thin-shells.md). A client starts
it on demand. The public socket protocol uses the same JSON-RPC dispatcher
and method table as `ibis serve --stdio`. The CLI uses the engine's typed
replies for its terminal output. Each `ibis mcp` still speaks MCP over stdio
to its AI app and relays that session to the daemon's existing MCP runtime.
The WinUI picker reaches the daemon through `ibis __picker_daemon`; the GTK
picker still starts its own `ibis __picker_stdio` child.
[M1](../ROADMAP.md#m1-one-contract-for-all-shells) plans to move it.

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
  An AppImage mounts anew at every launch, so its image file names the
  installation instead of its folder.
  Every instance shares the person's files. A startup lock serializes launches. The daemon holds a separate
  lock for its lifetime. Both ends exchange a protocol version and build
  identity before dispatch. A newer client of the same installation asks an
  older daemon to finish accepted work, then starts the replacement. Clients reconnect with backoff
  after a crash. A lost reply to a write leaves its outcome uncertain.
  The private Settings RPC has separate methods for reads and changes. Native
  Mac Settings retries reads and discovery on reconnect. If a change reply is
  lost, the client can read back the exact requested value to confirm the
  write. It sends the change once.
- The engine stays warm while a client is connected and exits after 60
  seconds without clients. That interval covers short terminal workflows and
  keeps residency bounded under [0032](decisions/0032-release-gates.md).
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
and clears stored recents when the saved switch is off. The Tauri app keeps
its in-process engine until its [native replacement](decisions/0065-one-warm-engine-thin-shells.md#tauri-maintenance-and-native-cutover).
When engines use the same profile, settings and recents use the settings
file lock. A recents save rewrites only the apps that engine recorded and
keeps every other app's list, so two engines never drop each other's history. Paste approvals in
`apps.json` belong to `ibis_engine::grants`, which keeps no copy in memory:
every answer reads the file and every change rewrites it under
`apps.json.lock`, so two processes never undo each other's choices. A writer
that times out waiting for the delivery lock retries once if another writer
saved during the wait.

A shell that writes the clipboard itself, such as the
[WinUI picker](../native/windows/README.md), starts `ibis __picker_daemon`
(with `--nightly` for the Linux Nightly's profile). It authenticates the
same-user socket or named pipe and relays one picker session, from search
through Copy, to the warm engine. The engine checks the same preview ticket
as on the private stream and waits for the shell's word on its clipboard
write, which the relay passes on; a shell that never answers closes the
connection. Such a connection copies only: the engine never grants it a
paste, whatever it asks. While a delivery waits for that word, a drain for a
newer build waits too. When no daemon can be reached, the relay serves the
shell with an engine of its own, as `ibis __picker_stdio` does.
The engine interprets captured app identifiers on the running operating
system for both format selection and paste policy.

The daemon is meant to be a speed-up, never a requirement.
`ibis __picker_stdio` is a private engine that answers the same picker turns
on its standard streams. The Mac shell starts one when no daemon can be
started (`PrivateEngine` in `Engine/DaemonSocket.swift`). It never stands in
for a newer engine, or for a runtime directory or socket that is not the
person's own: those are reported instead. The engine keeps the search and
highlight in the picker's connection. A summon less than ten minutes after
the window hides can resume the session. With Recent citations on, picker
connections save added references and their details to `picker-draft.json`
as they change. The Mac
shell continues with `resume` after a reconnect, and the replacement engine
reads each saved reference afresh.
Every Return carries a new
`DeliveryId`. Before granting the paste, `ibis_engine::delivered` claims it in
`deliveries.json` under a lock all processes share. A Return asked for again
with the same ID, of the same or another engine, can copy but never paste a
second time.

## Data and identity

`ibis_core::contract` defines records, attachments, notes, annotations,
collections, tags and saved searches. A type existing in the contract does
not mean a source supplies it: Zotero readers currently load references,
not annotations or notes.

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

Generated TypeScript treats `ItemRef.key` as an opaque `RecordId`, incompatible
with strings and React children. Display labels and citation keys are separate.
Format previews use prepared engine text; another output shows its labeled
example until a prepared result is available. MCP fallback refs are opaque
digests resolved against the current snapshot, never embedded lookup IDs.

Native command infrastructure has a closed operation enum with its own catalogue
messages. Backup recovery chooses a backup, downloads it, retries or upgrades;
shortcut recovery chooses a shortcut, retries or opens Ibis. The command registry
wraps these failures at the IPC boundary and tests every generated error schema.

## Sources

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
except proposals ([0061](decisions/0061-a-folder-of-pdfs-and-one-resolve.md)).
`ibis_sources::folder` lists the PDFs, and a read warns `pdfs-not-kept` when
one has no entry. Only `Engine::keep_folder` writes it, appending entries for
new PDFs from what the PDF child (`ibis __extract-pdf --details`) read, through
the proposal writer's lock, change check, atomic replace and backups.

File formats and limits are in [compatibility](compatibility.md#library-files). Files are bounded to 64 MiB; parsers report skipped records without discarding valid neighbours.

Zotero reads use the same pinned Zotero-to-CSL mapping in both modes:

- **Running:** the local API. Zotero 10 reconciles item versions and fetches
  changed records; Zotero 7–9 reread records. A changed API instance or
  backwards counter forces a full read.
- **Closed:** reuse one private file set in the per-user app cache, shared by
  the desktop and CLI. Refresh when the database, sidecars or Better BibTeX
  files change in size, modification time or sampled SHA-256 fingerprint.
  Refresh stages and flushes private files, checks the source stayed unchanged,
  then renames the set with its stamp published last under one cache lease.
  SQLite checks and reads only the cache; the live database is never opened.
  Changed copies are retried at most three times ([5A](decisions/0006-sources.md#closed-zotero-cache-5a)).
  Schemas newer than the tested ceiling read with a
  source warning after required table, column and lookup shapes validate;
  incompatible layouts are refused.

The source path owner supplies the OS cache directory; the reader creates
`ibis-zotero-closed` beneath it. All files use core's private creator (0600 on
Unix; inherited per-user cache security on Windows). An existing lock is never
deleted; a Windows lock Ibis cannot open reports its own error with the
"Open Zotero, then reload" recovery.
Missing Zotero groups fail instead of falling back; several closed profiles require a named choice. Disagreeing citation keys stay visible and block key output.

Readers accept a change after two identical reads; network and unknown mounts use manual refresh and report `live-refresh-off`. Cloud placeholders are refused before reading. Each file load shares two seconds of waiting on filesystem calls; its own work between calls (comparing reads, settling, parsing) does not count, and a library read that delivers at least 1 MiB every two seconds keeps going, so each read at the 64 MiB limit waits at most about 130 seconds, and a reload, which reads twice, about 260. A read that runs out of time reports `file-read-timeout`, never the online-only advice. Calls share eight slots and optional attachment batches can hold at most four slots and skip immediately when capacity is unavailable, leaving availability `unknown`. Desktop loads carry the request's cancellation token through every file open and have a two-minute deadline, four per source family. Decoding is pure: the source probes attachments in one batch under the load's deadline, capped at 256, and unchecked ones stay with `unknown` availability. A failed refresh keeps the previous snapshot and reports its health; stale results cannot publish.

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
required to preserve both explicit particle roles on reimport.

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

The desktop warms its saved default style, locale and runtime in the background,
independently of the library, and shares that formatter for the session. Warm-up
publishes no citation; a foreground request retires it. The idle worker sleeps
while Ibis is hidden.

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
The picker submits `deliver_citation` once for Enter, with its checked preview
and native presentation. Rust re-cites, commits the copy and decides dismissal
in one main-thread task, then pastes and publishes the receipt. It returns one
typed outcome: pasted, copied-only with its native reason, retained in the
picker, sent to an editor, refused with a `Problem`, or cancelled. Pins and
warnings retain the picker; receipt
tokens stay in Rust, and inline confirmations receive its display summary.
Bibliographies name unrenderable records in `left_out` and retain the rest;
their shown receipt pins the selected records, including those left out.

Receipts, `--strict` and caller-supplied records are specified in the
[CLI reference](cli.md#receipts-and-strict-citations); records open no library
and never combine with `--keep-order`.

One locator parser serves search, the Page field and the CLI (all 29 CSL terms, ranges, quoted labels; a typed label overrides the default type).

A project (stored under `writings` in `settings.json`) is an optional name, format and read-only `.bib` in `settings.json` ([decision 0042](decisions/0042-formats-apps-and-writings.md)); the engine remembers one per app, and CLI/editor clients select one explicitly. `ibis_engine::app_context::Owner` accepts one typed `ContextRequest` and returns the project, format and bibliography observation together for the captured app. It owns project edits, session-only selection, bibliography reads and stale-context refusals. The desktop adds native destination names and delivery facts, opens file dialogs and writes the clipboard. Editor requests carry their own context and never borrow the captured app's bibliography. Projects grant no paste authority and receipts never carry paths. Bibliography checks, `--strict` and stale-identity rules are in [project commands](cli.md#projects).

<a id="task-contexts-planned"></a>
Cross-client task-context plans are in [the roadmap](../ROADMAP.md#m2-the-native-mac-app-the-first-numbered-release).

## Desktop app

The interface uses React, React Aria controls and a pure citation-session
reducer read through `useSyncExternalStore`. A headless controller and native
adapters own I/O with session and operation identities. Search and preview
cancellation reaches engine workers; late completions cannot replace newer
work. Library notifications use channels rather than polling.

State that newer work replaces has one owner: `ibis_core::epoch::Epoch` in
Rust and `latest()` in `apps/desktop/src/latest.ts`. The owner holds the state;
work reserves a stamp when it is asked for and commits its result, success or
failure, through that stamp. Beginning newer work, hiding or closing retires
older stamps, whose updates then never run. There is no setter and no way to
ask whether work is still current.

`locales/en-US.ftl` supplies interface text and messages for the CLI, MCP and
native app. Until the wording is frozen it is the only catalogue; a
translation is another file with the same messages, and the app speaks one
language per run ([0058](decisions/0058-interface-language.md)). Generated bindings and output lists come from Rust; front ends
do not maintain separate output vocabularies.

`ibis_engine::settings::Owner` serializes settings changes; engine settings hold
the cross-process lock and perform atomic saves. Backup validation and preparation
are shared; desktop owns dialogs and single-use restore previews.

The engine's Settings declaration owns the pages, rows, controls and Fluent
messages. Every row declares a capability. The engine returns the rows the
native shell supports and resolves their wording for its platform and language.
`scripts/gen.mjs` generates Swift, C# and TypeScript types and checks the data
against the schema. Mac Settings search indexes the same rows as the form,
including help and choice labels. If the saved Search field symbol ID is
unfamiliar, the engine supplies the effective symbol for the picker. Settings
leaves the choice unselected and keeps Libraries available.

The engine chooses one output: the selected project, the app's remembered format, the person's
format for its kind (keys or documents), then a suggestion, naming its source. Key formats come first: an app Ibis does not list is suggested the engine's default key output; Word, LibreOffice and other listed document apps a style.
First run asks nothing; the first successful suggested paste remembers the
app's format and reports it once per kind. Delayed delivery cannot overwrite
newer choices. Formats per app live in `settings.json`; paste choices live in
`apps.json`. Nothing polls while hidden. Storage and data flows are documented
in [PRIVACY.md](../PRIVACY.md).

Native copy writes the prepared result. Paste uses a one-use proof tied to
the target, picker presentation and clipboard generation:

- **macOS:** requires Accessibility and paste-event authorization. Captured
  document and input-surface identities must still match. Secure input,
  intervening key/button input, changed clipboard, expired proof or uncertain
  focus causes copy with a reason. Identity checks read no document titles or
  field values. Selected text is read separately for search. Foreign-window
  checks and posting are sequential, so programmatic changes inside one
  surface are not fully detectable.
- **Windows:** captures HWND, process and integrity level. A guarded Ctrl+V
  requires that target in front, an unchanged clipboard sequence and no held
  keys. Elevated targets, password fields and uncertain checks copy instead.
- **Linux:** copies and reports why; the person pastes.

Paste refusals do not retry; permission recovery needs a fresh summon and
Enter. Platform coverage is in [compatibility](compatibility.md).

## Native macOS shell

The [native Mac app](../native/macos/README.md) is an AppKit menu-bar app with a
key-capable, non-activating `NSPanel`. SwiftUI and AppKit render stock
controls. The shell owns selection, focus, scrolling and window lifetime.
The daemon supplies result summaries, recent references, settings, formats
and citation previews over JSON-RPC. `scripts/gen.mjs` generates the Swift
request and reply types from the picker rows in `ibis-engine/src/method.rs`.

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
effect is in flight. Drain lets an admitted delivery finish. An acknowledgement deadline
bounds the guard at two seconds. EOF also releases it. The C ABI writes the engine's plain text, HTML and RTF in the app
with the Accessibility grant. It then uses the existing focus, clipboard and
timing proofs in [0029](decisions/0029-native-calls.md) to paste after the
panel hides. A lost delivery reply is never replayed. Nor is a picker intent:
a reconnect starts a new, empty session, so the shell refuses the intent and
opens again rather than change a citation the engine no longer holds.

The native bundle has its own settings profile and Accessibility grant.
The Reader remains planned as a separate, isolated web view under
[0036](decisions/0036-reader-trust-boundary.md).

## Performance checks

`crates/ibis-engine/tests/perf.rs` measures what a person feels, on the engine
path the desktop calls, with invented BibTeX libraries of 10,000 and 100,000
references. Each case runs in a fresh release process:

- `open_ms`: a new engine reads the file until it can search;
- `first_search_ms` and `summon_ms`: the first query after summoning the
  picker, and the recently added rows it shows first;
- `typing_p50_ms` and `typing_p95_ms`: every prefix of five queries, 252
  searches;
- `first_cite_ms`: the first citation on a formatter warmed at startup, as the
  app does it, and `format_p50_ms` over 30 warm two-reference citations;
- `refresh_ms`: re-reading the edited file while copies keep committing;
- `rss_mib` and `idle_cpu_percent`: resident memory after opening and
  searching, and CPU over 10 s with the library open and watched.

Window paint, the webview and the desktop command layer are outside it; read
from the code, the desktop adds a few cloned library summaries and 50 row
conversions per search.
`scripts/picker-budget.mjs` limits the picker's entry JavaScript and CSS to
400 KiB gzipped, and `ibis-engine/tests/library_memory.rs` counts heap bytes
at 10,000 records.

`scripts/perf.mjs` owns every limit:

```sh
node scripts/perf.mjs run                 # medians of three rounds
node scripts/perf.mjs check windows       # this machine class's budgets
node scripts/perf.mjs compare origin/main # head against a base, same machine
```

**What fails.** Release checks run on every pull request, push and nightly. A
pull request runs `compare` against its base commit on the same runner: both
sides build with the pull request's harness and run in alternating rounds. A
metric fails when its median is more than 20% slower than the base **and**
slower by more than a fixed floor (2–3 ms for searching, 10 ms for citing,
30 ms for warming the formatter, 50–75 ms for opening and refreshing, 15 MiB
of memory) in both the first comparison and a second comparison that starts
with the opposite build. This reduces the effect of short bursts of shared
runner load. When the build inputs are unchanged or the base cannot build or
run the first comparison, the pull request is measured alone. A failure running
the pull request's harness fails the check. Every measured batch must also
meet the `shared` budgets, and pushes and nightlies `check shared`.

Budgets are 2× a fixed machine's median and at least 3 ms over it (a second
session on the Windows laptop ran twice as slow with background work), memory
1.2×, idle 0.5% of a core, and never above what a person notices: typing
50 ms; first search, first citation and warm formatting 100 ms. Shared-runner
budgets are 2.5× the hosted median and at least 5 ms over it, memory 1.2×,
idle 1%. Run `check` on an idle machine; it prints the load average.

Two runs of the same engine on the Windows laptop differed by at most 11% on
the judged metrics; a build that sleeps 5 ms in each search fails `compare`.

**Measured 2026-11-18**, medians of three rounds:

| Metric | Windows 10k | Windows 100k | Hosted 10k | Hosted 100k | Linux desktop |
| --- | --- | --- | --- | --- | --- |
| Open | 586 ms | 5.83 s | 249 ms | 2.58 s | pending |
| First search | 1.8 ms | 14.5 ms | 0.8 ms | 10.1 ms | pending |
| Recent rows | 0.2 ms | 1.7 ms | 0.1 ms | 1.9 ms | pending |
| Typing p50 / p95 | 1.3 / 2.0 ms | 15.5 / 22.2 ms | 0.7 / 1.1 ms | 5.6 / 9.6 ms | pending |
| First citation (warmed) | 19 ms | 21 ms | 11 ms | 14 ms | pending |
| Warm two-reference citation p50 | 51 ms | 55 ms | 30 ms | 32 ms | pending |
| Formatter warm-up at startup | 205 ms | 199 ms | 115 ms | 113 ms | pending |
| Refresh | 781 ms | 5.57 s | 459 ms | 2.40 s | pending |
| Resident memory | 45 MiB | 374 MiB | 51 MiB | 433 MiB | 52 / 432 MiB |
| Idle CPU | 0% | 0% | 0% | 0% | 0% / 0.1% |

Windows is a 4-core i7-7700HQ laptop on Windows 10, quiet. Hosted is GitHub's
`ubuntu-24.04` runner in a release check. The Linux desktop has 8 threads and
was measured at load averages of 8–48, so only its memory is recorded. Both
`check linux` and `check mac` fail with the list of pending budgets. Use `run`
to collect measurements for either system.

Two numbers miss earlier targets that nothing enforced: opening or refreshing
100k references takes about 6 s on the Windows laptop against 3 s, and Linux
memory at 100k is 433 MiB against 400 MB. The budgets stop both getting worse;
they do not accept them. A profile of opening shows one thread doing the
BibTeX work (converting entries about half, parsing a quarter, resolving
crossrefs a sixth) and then the snapshot's per-record fingerprints. Converting
entries on several threads gave the same records but no faster open on the
Windows laptop. A two-reference citation takes 2.5× a single one: each of
citeproc's text, HTML and RTF passes costs four to five times more with the
second reference.

### Daemon measurements

Measured on arm64 macOS on 2026-11-26 with a release build and the 10,000
invented references produced by `library` in `crates/ibis-engine/tests/perf.rs`.
Times include the entire `ibis search avery --file … --json` invocation.
Cold starts use a fresh daemon with the file already in the OS cache. Warm
searches reuse its loaded library and index.

| Measurement | Median | Samples |
| --- | ---: | ---: |
| Cold CLI search | 354.9 ms | 7 |
| Warm CLI search | 93.7 ms | 35 |
| One daemon RSS after searches | 64.1 MiB | 7 |
| Three concurrent `ibis serve --stdio` processes, combined RSS | 221.9 MiB | 3 |

RSS was sampled with `ps` after the same search and counts shared pages in
each process. The daemon exited 60.1 seconds after its last client disconnected.

### App measurements

These are the Tauri app's numbers against
[0032](decisions/0032-release-gates.md)'s budgets. Each native shell has to
beat them on the same system.

On Linux, the nightly from 2026-11-27 (`d03da33f`) ran with 10,000 references
from the generator in
[`macos-nightly-budget.swift`](../scripts/macos-nightly-budget.swift), so all
three systems use the same library. It used a disposable profile with update
checks off. The protocol is the same as on the Mac: start, wait 15 s, hide,
then sample over 240 s.

The installed native Mac Nightly report uses the same 10,000-reference fixture.
It verifies a search in the picker, hides it with the bundled CLI, and measures
the Swift shell and the Rust engine for its private socket together. The report
names the verified disk image digest and bundle version. A sample is unavailable
if either process cannot be identified or changes during measurement. This
report is separate from the installed citation journey.

The machine is a 4-core, 8-thread i7-4770 with 15 GiB of RAM, running Ubuntu
26.04 and WebKitGTK 2.52. The app ran under Xvfb and Openbox on X11, with
software rendering and the accessibility bridge on, at load averages below
1.3. Memory is the summed PSS of the app and every child process, including
the WebKit web, network and sandbox helpers. Wake-ups are context switches
summed over all threads, so they are an upper bound.

| Measurement | Linux 10k | Linux 50k | Budget |
| --- | --- | --- | --- |
| Hidden memory (PSS) | 413–425 MiB | 730 MiB | ≤ 200 MiB |
| Hidden idle CPU | 0.27% of a core | 0.29% | ≤ 0.2% |
| Hidden wake-ups | 24.7/s | 24.8/s | ≤ 1/s |
| Shortcut to keyboard focus, p50 / p95 | 62 / 86 ms | p95 86 ms | p95 ≤ 100 ms |

- **Memory:** at 10k, `ibis-desktop` uses 221 MiB, about 90 MiB of it for the
  library. The WebKit page uses 167–180 MiB and the network process 19 MiB.
- **Wake-ups:** about 20 a second are on the app's main thread, which matches
  a 50 ms timer.
- **Opening:** the figures time Ctrl+Shift+Y to the app holding X keyboard
  focus and include up to 23 ms of probe overhead. "avery", typed at that
  moment, arrived whole 5 times out of 5. A full accessibility check that
  Search has focus adds an AT-SPI tree walk of 90–180 ms, which is too slow to
  judge a 100 ms budget.
- **100k:** not measured, because 100k generated references exceed the app's
  64 MiB library file limit.
- **Windows:** pending.

On macOS, the installed nightly from 2026-11-26 used 255 MB of physical
footprint after four hours hidden with a real library
([0065](decisions/0065-one-warm-engine-thin-shells.md)), against the same
200 MiB budget.

## Vocabulary

A **deep module** hides much behaviour behind a small **interface**; a **seam**
is where two modules meet and behaviour can be swapped. Apply the **deletion
test**: if removing a module only moves its complexity to its callers, it earns
its place. One adapter is a hypothetical seam; add the seam when a second
exists.
