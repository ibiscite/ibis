# 0065 One warm engine, thin native shells

**Decided** 2026-11-26 after research, outside review and a native macOS
prototype using `ibis serve`.

It supersedes the shell part of [0004](0004-desktop-shell.md). It builds on
[0057](0057-one-method-table.md), [0064](0064-one-citation-one-status-generated-surfaces.md)
and the connection runtime planned for 0.7.

**Amended** 2026-11-26 after testing the Tauri Mac Nightly. The native Mac shell
goes ahead because the web view's recreation of platform controls drifts with
macOS releases. See [Tauri maintenance and native
cutover](#tauri-maintenance-and-native-cutover) for the transition policy.

## Why

- **Every front end loads its own engine.** The app, `ibis`, and each AI
  app's MCP server each open their own library snapshot. At 100k references
  that is 374–433 MiB and 2.6–5.8 s per process
  ([architecture](../architecture.md)). The processes also collide on
  settings and Zotero locks (`SettingsError::Busy`, `StorageInUse`).
  `ibis toggle` polls a receipt file.
- **The web view redraws every macOS control in CSS.** Menus, pop-ups,
  scaling, materials and window behaviour were each measured, rebuilt and
  reviewed by hand. One day took three or more review rounds each on menus,
  scrolling and the Settings window lifetime. AppKit provides all of these.
- **The spike** (579 lines of Swift against about 845 lines of the
  comparable React and CSS):
  - native controls with zero custom metrics;
  - a first engine result 99 ms after spawning `ibis serve`;
  - an engine kept behind a process boundary, which preserves crash
    isolation without bindings.

  macOS has no per-app Dynamic Type; text size follows the system.
- **The current Mac shell fails 0032's memory budget.** The installed nightly
  (0.3.14-nightly.20261126075620, a real library, hidden and idle for four
  hours) measures about 255 MB of physical footprint across its processes,
  against a budget of 200 MiB hidden:

  | Process | Footprint |
  | --- | --- |
  | `ibis-desktop` (engine and shell) | 71 MB |
  | WebKit page, main | 136 MB |
  | WebKit page, second | 22 MB |
  | WebKit GPU | 19 MB |
  | WebKit networking | 7 MB |

  The web view costs about 184 MB, more than twice the engine. This is the
  release-gate failure 0004 names as the reason to change shells.

## The decision

1. **`ibisd`: one warm engine per person.**
   - **What it is:** a per-user daemon, started on demand by any client. It
     owns libraries, settings, recents, citation sessions (the Draft) and
     status.
   - **The contract:** the generated 0057/0064 contract over a same-user
     local socket (a Unix domain socket; a named pipe on Windows) with
     peer-credential checks. No network listener.
   - **Clients:** desktop shells, `ibis`, MCP, editor endpoints, and system
     extensions (Services, Shortcuts, launcher plugins).
   - **Isolation:** untrusted parsers stay in their child processes
     ([0055](0055-agent-layers-full-text-writes-remote.md),
     [0060](0060-one-document-pipeline.md)). A crashed daemon is restarted by
     the next client.
   - **`ibis serve --stdio`** remains for clients that cannot use the socket.
     It drains accepted replies after stdin closes. A failed reply write
     closes the connection even if the client keeps stdin open.
2. **Shells are thin clients.** They render state, own their windows and
   controls, send intents, and hold no rules of their own.
   - **macOS: a native SwiftUI/AppKit shell is the flagship.** It has a
     key-capable `NSPanel` picker, a `Settings` scene with grouped forms and
     a sidebar with search
     (0062), and the menu
     bar item, Services and App Intents. It updates through Sparkle (EdDSA),
     the Mac's standard. It targets macOS 26 and later (amended 2026-12-02,
     [0074](0074-latest-os-first.md)). Delivery
     (`ibis-native`: paste, focus and site reads, placement and drag) stays
     **in-process in each signed desktop shell**. The macOS Accessibility
     grant, hiding before posting and 0029's timing proofs belong to the
     app people granted. A native shell links it through a narrow Rust
     interface and never reimplements it in Swift.
   - **The Reader stays an isolated web view** in every shell
     ([0036](0036-reader-trust-boundary.md)): PDF.js receives raw bytes, and
     no native PDF parser runs beside the library. A native shell embeds it
     on demand.
   - **Windows and Linux: native apps follow the Mac** (amended 2026-11-28,
     [0066](0066-native-shells-use-system-parts.md) point 4): WinUI 3 after
     Mac parity, then GTK 4 with libadwaita, each over the same socket.
   - **Windows and Linux delivery** (amendment, #2497): Windows delivery
     lives in shared Rust `ibis-native`. WinUI will load it as a DLL with
     generated bindings. Linux GTK writes the GDK clipboard itself and
     stays copy-only. The daemon decides and performs no desktop effects.
     Windows and Linux leave the citation on the clipboard
     ([0009](0009-insertion.md)).
   - **Measurement is the baseline:** whole-process memory, idle wake-ups,
     and summon time to typeable on a 10k and a 100k library, for every
     shell, measured against 0032's budgets. Each native app must beat the
     Tauri app's numbers on its system.
3. **System integration is reuse, not rebuilding.** Each of these is a thin
   socket client:
   - **macOS:** Services, App Intents and Quick Look.
   - **Windows:** a PowerToys or Command Palette extension.
   - **Linux:** KRunner and the GNOME search provider.
   - **Everywhere:** Raycast, Alfred, VS Code and Obsidian plugins.
4. **Documents stay text-first.**
   - Ibis is the best companion to Pandoc, Quarto, Typst, LaTeX and Overleaf.
     Note styles, ibid. and legal citations are delegated to their compilers
     where they already solve them.
   - Formatted paste and copy are available in Word and Google Docs. The
     [roadmap](../../ROADMAP.md#definition-of-done-for-10) defines editable
     citation requirements for 1.0.
   - Mendeley and Citavi arrive through their exports, which Ibis already
     reads.

## Tauri maintenance and native cutover

Amended 2026-11-30.

- Tauri (`apps/desktop`) keeps its in-process engine and receives only
  essential Windows and Linux maintenance until the native app replaces it
  on each system at parity on the same user journeys. This covers install,
  startup, update, security, crashes and regressions in existing workflows,
  and mechanical binding updates needed to keep packages working. Native
  apps receive all new desktop features and UI polish. The
  [native cutover ledger](../native-parity.md) records each outcome. Run the
  [cutover check](../../RELEASING.md#before-replacing-a-tauri-package) before
  switching packages.
- At cutover, each native app starts with a fresh profile. Users reconnect
  their libraries and set their preferences again. Mac Nightly offers
  [reconnecting Zotero libraries from the previous Nightly](../../native/macos/README.md)
  during setup. General Tauri settings and state migration are out of scope
  before 1.0. See [0016](0016-settings.md) for settings compatibility.

## The daemon's contract

- **Identity and security:**
  - **Per user:** the socket is in a `0700` directory under
    `$XDG_RUNTIME_DIR` or the user's Library, with the peer's UID checked
    (`SO_PEERCRED`, `getpeereid`).
  - **Windows:** the named pipe uses `FILE_FLAG_FIRST_PIPE_INSTANCE`, a
    current-user-SID DACL, `PIPE_REJECT_REMOTE_CLIENTS` and a peer token
    check.
  - **No network listener.** Another user's session never reaches it.
- **Lifecycle:**
  - The first client starts `ibisd` under an exclusive lock, so racing
    clients join one instance.
  - Its residency follows 0032's idle budget: warm while a shell runs; after
    a measured idle period otherwise.
  - It needs no `systemd --user`, `launchd` agent or service. It lives inside
    the app bundle or package beside `ibis`.
- **Version skew:**
  - Every connection opens with a handshake carrying the protocol version
    and build ID.
  - On a mismatch the newer side asks the daemon to drain and restart.
  - Updates (Sparkle, the Tauri updater, packages) restart it.
- **Crashes:** a crash ends its parser children (process groups or Job
  Objects, as 0029 does). Clients reconnect with backoff. Live picker sessions
  end with the connection. Saved drafts, paste approvals and delivery records
  are kept in engine-owned files.
- **Ownership:**
  - `ibisd` owns `settings.json` writes, keeps watching for hand edits, and
    is the only writer of recents and sessions.
  - Revoking paste is synchronous: the daemon tells shells to drop pending
    deliveries before it answers.

## Order

1. Build `ibisd` beside `ibis serve`. The same method table serves both. The
   CLI, MCP and the native apps are clients.
2. Grow the macOS native shell from the spike to parity:
   1. picker;
   2. delivery and paste;
   3. Settings;
   4. Sparkle;
   5. signing.

   The native app has replaced Tauri in the single Mac Nightly stream. The
   complete writing workflows remain the parity target.
3. Measure every shell against 0032 (memory, wake-ups, summon to typeable).
4. Move the editor endpoint out of the Tauri app.
5. Build the Windows app in WinUI 3, then the Linux app in GTK 4 with
   libadwaita.
6. Add system extensions as thin clients.
