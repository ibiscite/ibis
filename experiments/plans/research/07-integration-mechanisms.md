# 07. Integration mechanisms for a local desktop citation app

Research date: 2026-10-19. Subject: the **ways** Ibis can connect to other apps, not competing products. Each mechanism is ranked by reliability and effort and assessed for security, platform coverage and maintenance cost. Facts I could not confirm from a primary source are marked **(unverified)**. Ibis context is taken from the repository (ADR 0003 one engine with thin front ends, ADR 0007 citeproc-js, ADR 0008 network policy, ADR 0009 insertion, ADR 0012 single process, ROADMAP 0.4/0.5).

## Summary table

Reliability: how often it works without user fiddling. Effort: Ibis engineering, from S (days) to XL (months, ongoing).

| # | Mechanism | Reaches | Reliability | Effort | Security risk | Maintenance | Verdict |
|---|---|---|---|---|---|---|---|
| 1a | Copy to clipboard (plain + HTML + RTF) | Every app | Very high | S (exists) | Low | Low | Keep as the floor |
| 1b | Simulated paste with clipboard save/restore | Most desktop apps | High (macOS/Windows/X11), patchy on Wayland | M | Medium (needs Accessibility/input rights) | Medium (per-app profiles) | **Planned 0.4, right call** |
| 1c | Typing by simulated keystrokes | Short ASCII text | Medium (IME, auto-close brackets, layouts) | S | Medium | Medium | Fallback only, short keys |
| 1d | Accessibility-API text insertion (AX, UIA, AT-SPI) | Native text fields | Low to medium, app-dependent | L | Medium | High | Skip for insertion; use AX/UIA only to **detect** password fields and targets |
| 1e | Wayland RemoteDesktop portal / uinput | Wayland desktops | Medium (portal), high but unsafe (uinput) | M | Portal OK; uinput high | Medium | Portal only, opt-in; never uinput |
| 2 | Word: live fields (Office.js / COM / VSTO) | Word | Office.js blocked by Microsoft bugs per Zotero; COM is Windows-only | XL | Medium | High | Defer; test a Zotero-compatible **RTF field paste** first |
| 3 | LibreOffice UNO extension | Writer | High once built | L | Low | Medium | Defer; Zotero already covers it |
| 4 | Google Docs add-on or extension | Docs | Low for live citations | XL | High (OAuth, Marketplace) | High | Skip; rich-text paste is enough |
| 5 | Browser extension + native messaging | Web editors (Overleaf, Notion, Docs) | High transport, per-site insertion fragile | L | Medium | High (store reviews, editor changes) | Later (already post-1.0) |
| 6a | CAYW-compatible HTTP endpoint | VS Code, TeXstudio, Emacs, Vim, Sublime, Obsidian plugins that take a URL | High | S–M | Medium (local HTTP) | Low | **Ship (0.5)** with a token in the URL path |
| 6b | Citation Language Server (`ibis lsp`) | Any LSP editor: VS Code, Neovim, Helix, Zed, Emacs, Kate | High | M | Low (stdio, no port) | Low–medium | **Strong add**: no maintained cross-editor citation LSP exists |
| 6c | URL scheme (`ibis://`) | Anything that can open a link | Medium (OS registration quirks) | S | Medium (any web page can trigger it) | Low | Small, read-only actions only |
| 7 | MCP server (`ibis mcp`, stdio) | Claude, ChatGPT desktop, Cursor, VS Code agents | High | S–M | Prompt injection from library text | Medium (spec churn) | **Ship (0.5)** read-only |
| 8 | Launcher adapters (Raycast, Alfred, PowerToys CmdPal, KRunner, GNOME search) | Launcher users | High | S each, via CLI | Low | Medium (N ecosystems) | CLI JSON first; KRunner/Alfred thin adapters; others community |
| 9 | Typst: `.bib` / Hayagriva YAML | Typst | High | S | Low | Low | Emit correct Typst syntax; no Hayagriva export needed |
| 10 | Ibis-owned Zotero plugin | Zotero | High while maintained | L | High (plugins have full privileges) | High (Zotero 7, 8, 9, 10 in ~2 years) | **Do not ship**; use local API + read-only SQLite |

Most important finding: **one local engine with three transports** covers almost everything at low cost. The transports are stdio (LSP, MCP, CLI and launchers), a loopback HTTP endpoint guarded by a token (CAYW and future extensions) and the OS clipboard (everything else). Deep Word, Docs and LibreOffice integration is expensive and fragile, and Zotero already does it.

---

## 1. OS-level insertion

### 1.1 Simulated paste with clipboard save/restore (the main path)

**How it works:** capture the frontmost window or process when the picker opens. On accept, write all formats (plain, HTML, RTF) to the clipboard, hide the picker, give focus back to the target, send the paste shortcut, wait, then restore the previous clipboard if nothing else has changed it. ADR 0009 already specifies this, including "restore only if unchanged" and refusals for secure input, elevated windows and lost targets.

**How the established tools do it:**
- **Espanso** (Rust, open source) offers two backends, `inject` (keystrokes) and `clipboard` (paste), plus `auto`, which switches to the clipboard above `clipboard_threshold` = 100 characters. Defaults: `pre_paste_delay` 300 ms, `restore_clipboard_delay` 300 ms, `preserve_clipboard: true`, `paste_shortcut` configurable per app, `paste_shortcut_event_delay` 10 ms. On Wayland it injects through evdev/uinput and needs the `input` group or `CAP_DAC_OVERRIDE` (espanso.org/docs/configuration/options; NixOS discourse). Lesson: delays are per app and must be configurable; 300 ms is a conservative default.
- **Raycast** exposes `Clipboard.paste()` to extensions, which pastes into the frontmost app. Internally it is a simulated paste **(implementation unverified)**.
- **PowerToys Advanced Paste** sets the clipboard and then sends Ctrl+V **(unverified)**.
- **TextExpander** stops expanding entirely while macOS Secure Input is on, and tells the user which app holds it (textexpander.com).

**Known pitfalls and what to do:**

| Pitfall | Effect | Mitigation |
|---|---|---|
| macOS Secure Event Input (password fields, Terminal "Secure Keyboard Entry", 1Password, sometimes stuck after unlock; Cursor leaked it in 2026 per forum.cursor.com) | Synthetic events are dropped silently | Check `IsSecureEventInputEnabled()`. If on, end as "copied" with the reason, naming the app if known (TextExpander does this) |
| macOS permissions | `CGEventPost` needs the Accessibility (TCC) grant | First-run explanation and deep link; copy-only until granted |
| Windows UIPI | A medium-integrity Ibis cannot send input to an elevated window, and it fails silently (codenote.net, 2026) | Compare the target's integrity level before pasting, then copy with a reason (already in ADR 0009) |
| Clipboard managers and Win+V history | Transient citation data and restored data pollute history; cloud clipboard may sync it | macOS: add `org.nspasteboard.TransientType` (nspasteboard.org). Windows: set `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`=0, `CanUploadToCloudClipboard`=0 (Microsoft clipboard-formats docs) |
| Clipboard held open by another process (Windows `OpenClipboard` fails) | Write or restore fails | Bounded retry, then "copied" or "clipboard not restored" warning; never silent |
| Delayed rendering / lazy formats in the saved clipboard (Office, images, file lists) | Restore loses formats or blocks | Save only formats that can be materialised within a byte cap; say "previous clipboard could not be fully restored" |
| Restore races (target reads the clipboard late: Electron apps, RDP, VMs) | Paste inserts the *old* clipboard | Per-destination `restore_delay`; verify the change count/sequence number before restoring |
| RDP, Citrix, VMware/VirtualBox/Parallels windows | Clipboard sync to the guest is asynchronous, so the paste can arrive before sync | Built-in destination profiles: longer delay or copy-only for `mstsc`, `CDViewer`, `vmware`, `VirtualBox`, `prl_client_app` **(per-app values unverified, need testing)** |
| Terminals | Paste is Ctrl+Shift+V (Linux) or bracketed paste | Destination profile key; rules are data per ADR 0009 |
| Keyboard layouts | "V" sits elsewhere on Dvorak/AZERTY; on macOS "Dvorak-QWERTY ⌘" changes it | Resolve the key code for "v" from the current layout (ADR 0009 says layout-aware) |
| X11 clipboard is owner-served | Data disappears if the owner exits | Ibis is long-running (ADR 0012), so this is fine; keep serving until restore |
| Wayland clipboard | Only the focused client can set/read it; background access needs `wlr`/`ext-data-control` (wlroots, KDE; **not GNOME/Mutter**, mutter issue #524) | Set the clipboard while the picker has focus; saving the previous clipboard is possible at summon because Ibis is focused; restore may be impossible on GNOME, so warn |

### 1.2 Typing via simulated keystrokes

This is reliable only for short ASCII. It breaks with IMEs (CJK), dead keys and non-Latin layouts, and with editor auto-pairing: typing `[@key]` into VS Code, Overleaf or Obsidian can give `[@key]]`, because the editor auto-closes `[`. It is also slow above about 100 characters, which is why espanso switches backends. Use: an opt-in per-destination fallback for apps that block paste. Otherwise skip.

### 1.3 Accessibility APIs for insertion

- **macOS AX:** setting `kAXSelectedTextAttribute` on the focused element inserts text in many Cocoa text views. Chromium/Electron, Java and custom-drawn editors often ignore it or behave inconsistently **(unverified per app)**. It needs the same Accessibility grant as paste.
- **Windows UI Automation:** `ValuePattern.SetValue` replaces the *whole* value and `TextPattern` is read-only, so there is no reliable "insert at caret" (Microsoft UIA documentation, unverified detail).
- **Linux AT-SPI:** `EditableText.InsertText` exists but app support is spotty **(unverified)**.
- **Verdict:** do not use AX/UIA/AT-SPI to insert. **Do** use them to read the focused element's role and "is password" flag (`AXSecureTextField`, UIA `IsPassword`). Then the "refuse to inject into secure input" rule also works where Secure Input is not active, for example web password fields on Windows and Linux.

### 1.4 Wayland

- **Global shortcut:** the xdg-desktop-portal **GlobalShortcuts** portal shipped in portals 1.16. KDE Plasma implements it well. **GNOME added it in GNOME 48** (release.gnome.org/48/developers). Hyprland's version is mostly IPC and wlroots lacks it (dec05eba.com, 2024). Tauri's `global-hotkey` crate still had no Wayland support as of Sept 2025 (tauri discussion #10017; PR #162 pending). **Recommendation:** use the portal where present. Everywhere else, offer an `ibis toggle` command (IPC to the running app) that the user binds in their desktop's own shortcut settings. That works on every compositor and is easy to document.
- **Injection:** the **RemoteDesktop portal** can send keyboard events after a user consent dialog. Version 2 adds persistence via `restore_token` (KDE MR 223). GNOME persistence for keyboard-only sessions is **unverified**, and screen-sharing products report repeated GNOME dialogs. The **InputCapture** portal is for capturing input (Synergy-like) and is **irrelevant** to insertion. wlroots compositors offer `virtual-keyboard-unstable-v1` **(unverified per compositor)**.
- **uinput/evdev** (espanso, ydotool) works everywhere but needs the `input` group or root. That lets the app read every keystroke on the system, which is a keylogger-class privilege. **Never require it**; ADR 0009 already makes copy-only acceptable here.

---

## 2. Microsoft Word

### 2.1 How citation managers store citations

| Tool | Storage | Notes |
|---|---|---|
| **Zotero** | Word field `ADDIN ZOTERO_ITEM CSL_CITATION {json}` (or bookmarks `ZOTERO_BREF_*` as an alternative) | The JSON holds `citationID`, `properties` (`formattedCitation`, `plainCitation`, `noteIndex`), `citationItems[]` with `id`, `uris` (e.g. `http://zotero.org/users/<id>/items/<KEY>`, `…/groups/<id>/items/<KEY>`), **`itemData` (CSL-JSON copy of the item)**, `locator`, `label`, `prefix`, `suffix`, and `schema` (csl-citation.json). Document preferences (style, locale, note type, `storeReferences`) live in document data (custom properties / document data, see `setDocumentData` in the protocol). The bibliography field is `ADDIN ZOTERO_BIBL {json} CSL_BIBLIOGRAPHY`. Zotero matches citations to the library by **URI**. If no match is found, it renders from embedded `itemData` and the citation is "unlinked" (zotero.org kb/citations_not_updating). `storeReferences` embeds `itemData` (Zotero commit "Closes #1086"). |
| **Mendeley Desktop (legacy)** | Field codes, CSL-JSON based | Zotero can read them; Mendeley **Cite** (the Office.js add-in) uses a different mechanism Zotero cannot read (dstillman, forums.zotero.org/discussion/97363) |
| **EndNote CWYW** | Field codes `ADDIN EN.CITE` with a "Traveling Library" copy of each cited reference | Reformatting breaks if the document is saved by an incompatible word processor (docs.endnote.com) |
| **Paperpile** | Word add-in / Google Docs extension | Format **unverified** |

### 2.2 Add-in technologies

- **Office.js add-ins** run on Windows, Mac, web and iPad from one HTML/JS codebase. `range.insertField(..., Word.FieldType.addin)` exists and an Addin field has a hidden `data` property (learn.microsoft.com fields-guidance). Field support on Word for the web is limited. **Zotero built an Office.js Word plugin "a couple years ago" and still cannot release it because Microsoft has not fixed critical API bugs** (dstillman, 22 Aug 2026, forums.zotero.org/discussion/comment/517130). Content controls work but Zotero rejects them as unsuitable. Office.js add-ins must load from HTTPS, and talking to a local app from the add-in's webview raises localhost/mixed-content and Chrome-style Local Network Access issues **(unverified for each Office host)**. Distribution: sideloading by manifest is awkward for users; AppSource is a Microsoft review process.
- **COM/VSTO:** Windows-only, needs .NET, an installer and Office bitness handling. Zotero's Windows plugin is a `.dotm` template with VBA calling into Zotero. Zotero 9.0.5 had to fix "Word integration broken by Microsoft's June 9 Windows security updates" and 9.0.6 a "Custom UI Runtime Error". The maintenance cost is real even for Zotero.
- **macOS:** Zotero uses a `.dotm` plus AppleScript/Apple Events bridge; 10.0 needed a fix for "macOS 27".

### 2.3 Could Ibis write Zotero-compatible citations that Zotero's plugin refreshes?

**Technically yes**, because the format is plain JSON in a field and Ibis already uses citeproc-js and CSL-JSON (ADR 0007). Considerations:
- For items whose source is Zotero, Ibis knows the library (user or group) and item key and can write a `uris` entry Zotero will match. The local user URI form for an unsynced library (`/users/local/<id>/`) and how to obtain the user ID offline are **unverified** and must be tested.
- For `.bib`/RIS/CSL-JSON sources, only embedded `itemData` is possible. Zotero will show such citations as "unlinked" (still rendered and refreshable for style changes, not for metadata).
- **Delivery without an add-in:** Ibis could put an **RTF clipboard flavour containing `{\field{\*\fldinst ADDIN ZOTERO_ITEM CSL_CITATION {...}}{\fldrslt ...}}`**, so a normal paste into Word creates a live Zotero citation. This is a **hypothesis, unverified**: it needs a prototype and fixtures. Word may drop or rewrite ADDIN fields on paste, and Zotero requires document preferences to exist (BBT's pandoc docs: "open document preferences and click OK before refreshing", else a prompt per citation).
- **Proven alternative:** Better BibTeX's `zotero.lua` Pandoc filter turns `[@key]` Markdown into a .docx/.odt with live Zotero citations (needs Zotero + BBT running). Users report occasional "corrupt" .docx and that LibreOffice does not recognise Zotero citations in .docx (only .odt).
- **Risks:** the format is Zotero's internal format, not a public contract. A subtle mismatch is a P2 (silently wrong citation after refresh). Interop also invites support load.
- **Recommendation:** treat this as a post-1.0 experiment behind a flag. Write fixture tests that round-trip through a real Zotero, and do not build an Office add-in before Microsoft fixes the APIs Zotero is waiting on.

---

## 3. LibreOffice

- Zotero's LibreOffice extension (`.oxt`, Java) connects to **Zotero on TCP port 23116** using a framed protocol: a 32-bit transaction ID, a big-endian length, then JSON or "ERR:" (zotero.org wire-protocol page).
- Citations are stored as **reference marks** (default) or bookmarks. LibreOffice may add `__UnoMark__*` bookmarks that multiply and confuse Zotero (2019 forum thread). Zotero 9.0.6 fixed citing in tables at document start.
- **Ibis option:** a Python UNO extension can insert text or reference marks at the cursor and talk to Ibis over HTTP or stdio. That is moderate effort, but Writer users already have Zotero's mature plugin, and Ibis's paste insertion covers formatted text.
- **Verdict:** skip a dedicated extension. A Writer destination profile for paste is enough.

## 4. Google Docs

- **Zotero's design** (github.com/zotero/zotero-google-docs-integration): the **Zotero Connector browser extension** adds UI and inserts placeholder **links** because the backend cannot see the cursor. An **Apps Script "API executable"** backend makes the text edits. **Field codes and document preferences are stored as named ranges** (serialized into range names), and footnotes are converted by the backend. Zotero speaks to the Connector over its "HTTP Citing Protocol" (`/connector/document/execCommand` and `/respond` on port 23119; zotero.org http_integration_protocol).
- **Apps Script add-ons run on Google's servers** and cannot reach `127.0.0.1`. Only the sidebar iframe runs in the browser, and it would hit Chrome's Local Network Access prompt (Chrome 142) **(unverified for add-on iframes)**. Publishing requires Workspace Marketplace review and OAuth scope verification **(cost and effort unverified)**.
- Google Docs renders to canvas, so a browser extension cannot simply insert into the DOM.
- **Verdict:** skip live Google Docs citations. Rich-text paste from Ibis already works in Docs; for live citations, users have Zotero.

## 5. Browser extension with native messaging

- **Native messaging** (developer.chrome.com): the extension's service worker launches a host executable declared in a JSON manifest. Only extensions listed in `allowed_origins` can connect (no wildcards), and the caller's origin is passed as the first argument. Messages are length-prefixed JSON: up to 64 MiB to the host and **1 MB from the host**. Manifest locations differ for Chrome, Chromium, Edge, Brave and Firefox (Windows uses registry keys). APIs are not available in content scripts: the service worker must validate `sender.origin`/`sender.url` and sanitise before forwarding.
- **Versus HTTP to localhost from an extension:** native messaging needs no port, no token and no exposure to web pages, and the browser authenticates the extension. HTTP from page context now hits Chrome's **Local Network Access** permission prompt (since Chrome 142, covering `127.0.0.0/8`), which is a good reason not to call Ibis from web pages at all.
- **Pitfalls:** Flatpak/Snap browsers sandbox native messaging hosts **(support state unverified for 2026)**. Each browser family needs its own install step. Store reviews for Chrome, Firefox and Edge.
- **Per-site insertion:** Overleaf uses CodeMirror 6, Notion and Docs use custom editors, and each changes without notice. OS paste already works in all of them. An extension's unique value is **context**: reading the current document's `.bib` or keys in Overleaf, or a cite button inside the page.
- **Security model for Ibis:** a small `ibis-native-host` binary forwards to the running app over local IPC. Expose read-only search/format only, cap response size under 1 MB and list it in `PRIVACY.md`.
- **Verdict:** post-1.0 (already in ROADMAP). Do it only after the local endpoint exists, reusing its API.

## 6. Editor protocols

### 6.1 Better BibTeX "Cite as you Write" (CAYW)

- Endpoint `http://127.0.0.1:23119/better-bibtex/cayw` (Juris-M: 24119). Parameters: `format`, `probe` (returns `ready`), `clipboard`, `minimize`, `texstudio`, `selected`, `select`, `command` (natbib default `cite`, biblatex default `autocite`), `brackets` (pandoc), `translator`, `template` (Eta). Formats: `natbib`, `latex`/`cite`, `citep`, `citet`, `biblatex`, `mmd`, `pandoc`, `asciidoctor-bibtex`, `typst`, `jupyter`, `scannable-cite`, `formatted-citation`, `formatted-bibliography`, `translate`, `json`, `eta`. Locator, prefix, suffix and suppress-author come from the picker. Since Zotero 5.0.71 browsers cannot call it; curl and editors can (retorque.re).
- **JabRef implemented a compatible endpoint (July 2025)** on port 23119 with a subset of formats (`biblatex` default, `natbib`, `latex`, `cite`, `citep`, `citet`, `simple-json`, `mmd`, `pandoc`, `typst`) and `application=` to push into emacs, lyx, sublime, texmaker, texshop, texstudio, texworks, vim, vscode or winedt (docs.jabref.org). This is precedent that a non-Zotero app can be a CAYW provider.
- **Clients:** VS Code "Citation Picker for Zotero" (mblode, MIT) stores a **full URL** setting, default `http://127.0.0.1:23119/better-bibtex/cayw?format=pandoc`. TeXstudio macros, Emacs and Vim snippets, Sublime and Obsidian plugins are common clients. Obsidian Zotero Integration (mgmeyers) requires BBT; whether its port is configurable is **unverified**.
- **Port conflict:** Ibis **must not bind 23119**, because Zotero owns it and Ibis is meant to run alongside Zotero. JabRef's choice of 23119 conflicts with Zotero. Use an Ibis port and document "replace the URL". Clients that take a full URL work immediately; clients hard-coding 23119 do not.
- **Token:** CAYW clients send no auth headers. Put the token **in the path**: `http://127.0.0.1:<port>/<token>/better-bibtex/cayw?format=pandoc`. Any client that takes a URL carries it unchanged, and AGENTS.md's "local endpoints require a token" holds.
- **Behaviour:** like BBT, CAYW **blocks** until the user picks. Ibis should open the picker, return the formatted keys, and return a distinct empty/cancelled response (BBT returns an empty body on cancel **(unverified)**). Never time out silently.

### 6.2 Language Server Protocol (citation LSP)

- The only dedicated citation LSP, `citation-langserver` (Python, BibTeX/BibLaTeX, completion/hover/definition/references), last released **April 2021**. A 2024 Zotero forum request for a Zotero LSP got no implementation. A Zotero team member said LSPs "hadn't totally panned out" because rich features need editor plugins (forums.zotero.org/discussion/comment/470195). texlab covers LaTeX only. zotcite (Neovim, GPL-3, active March 2026) reads Zotero's SQLite with `sqlite3` and completes keys in Markdown, Quarto, Rmd, LaTeX and **Typst**.
- **Ibis opportunity:** an `ibis lsp` subcommand over stdio, built entirely on `ibis-core`, with no network, no port and no window. It can provide:
  - completion after `@`, `[@`, `\cite{`, `\autocite{` and `#cite(<`, with author/year/title in the detail;
  - hover with a formatted reference (CSL style from settings);
  - **diagnostics for unknown or duplicate keys** (fits "nothing fails silently" and the health checks);
  - go-to-definition into the `.bib` (read-only);
  - a code action "Open picker…" that calls the running app via the endpoint.
- Coverage: Neovim, Helix and Emacs (eglot) need only config. VS Code and Zed need a tiny client extension (the Zed extension and VS Code `vscode-languageclient` are thin). Maintenance is low because LSP is stable.
- **Verdict:** high value for the Markdown/LaTeX/Typst audience. It reuses core search and is cheaper than per-editor plugins.

### 6.3 Plugins for VS Code, Obsidian, Neovim and Emacs

- These are thin adapters over the endpoint or the LSP. Obsidian plugins can call loopback HTTP from the app (Obsidian's `requestUrl` bypasses CORS **(unverified detail)**). Obsidian mobile has no local Ibis, so the plugin must degrade cleanly.
- **Verdict:** do not write per-editor plugins early. Ship CAYW compatibility so existing plugins work with a URL change, plus the LSP.

### 6.4 URL schemes

- `zotero://select/library/items/<KEY>` and `zotero://open-pdf/...` are widely used by notes apps. An `ibis://` scheme can be registered by Tauri's deep-link plugin on all three OSes **(Linux needs a `.desktop` MimeType entry)**.
- **Security:** any web page can launch a URL scheme. Allow only harmless actions (`ibis://open`, `ibis://search?q=` that just opens the picker pre-filled). No insertion, no file paths, no export. Validate and length-cap all parameters.

### 6.5 Zotero's connector server (port 23119)

- It serves the connector endpoints (`/connector/ping`, `saveItems`, the citing protocol) and the local API (`/api/`). Zotero rejects browser-originated "simple" requests: a request with `Origin` or a `Mozilla/` User-Agent and a form/text content type gets 403 unless it carries `X-Zotero-Connector-API-Version` or `Zotero-Allowed-Request` (Zotero commit "Additional protections for HTTP endpoints").
- **Ibis should mirror this:** reject any `Origin` header, require the token, check `Host` is `127.0.0.1`/`localhost` (against DNS rebinding) and accept only expected content types.
- **Zotero local API status (important for Ibis's Zotero source):** read access at `http://localhost:23119/api/` with the "Allow other applications…" setting. Zotero 8 (Jan 2026) added annotations and `/fulltext` endpoints. **Zotero 10 (17 Aug 2026) added local API write support**, behind per-client API keys approved in a dialog. Every response carries `Zotero-Server-ID`, and object versions are local. Zotero 9 (Apr 2026) added **citation-key search to Zotero's own citation dialog**. Ibis must keep never writing, regardless of the new write support.

## 7. AI: Model Context Protocol

- **Current spec revision 2026-07-28:** stdio (newline-delimited JSON-RPC over a client-launched subprocess) and Streamable HTTP. The new revision is stateless per request and **servers no longer initiate requests** (modelcontextprotocol.io transports). stdio needs no port, no token and no exposure.
- **Existing Zotero MCP servers** (mcp.directory 2026 guide):
  - kujenga/zotero-mcp (Python, MIT): local API or Web API, 3 read-only tools (search, metadata, full text; full text needs Zotero 7.1+).
  - 54yyyu/zotero-mcp: reads the SQLite DB directly, semantic vector search, PDF annotations, **writes** via the Web API.
  - kaliaboi/mcp-zotero: Web API only.
  - All run as local stdio subprocesses and all need Zotero running or cloud credentials.
- **Ibis design:** `ibis mcp`, a stdio subcommand of the CLI that loads sources through `ibis-core`. It works with Zotero closed (0.3 offline reading) and with `.bib`, RIS and CSL-JSON files.
  - Tools: `search_references`, `get_reference` (CSL-JSON), `format_citation` (style, locator, keys syntax), `check_citations` (unknown or duplicate keys in a given text), `list_sources`. No write tools and no network.
- **Security:** library text (titles, abstracts, notes) is attacker-controllable, which makes it a prompt-injection channel. Return it as clearly delimited data, cap sizes, never return file paths beyond what is needed, and do not expose attachments or full text by default. MCP security writing in 2026 reports many CVEs across MCP servers (forkast.news); a read-only, local-only server avoids most of those classes.
- **Verdict:** ship in 0.5 as planned. Low effort, high visibility, and the differentiator is working without Zotero running plus correct citeproc formatting.

## 8. Launcher APIs (brief; product detail is in research file 05)

| Launcher | Mechanism | Platform | Notes for Ibis |
|---|---|---|---|
| Raycast | React/TypeScript extensions; `Clipboard.paste`; store requires a PR to the open-source extensions repo | macOS; **Windows public beta since 20 Nov 2025**, most extensions cross-platform | Adapter calls `ibis search --json` / `ibis cite` |
| Alfred | Script Filter: a script prints JSON `{items:[{title,subtitle,arg}]}` | macOS, Powerpack (paid) | Trivial over CLI JSON |
| PowerToys Command Palette | Out-of-process .NET extension via WinRT/COM, packaged app with `com.microsoft.commandpalette` app extension; List/Detail/Form pages | Windows | Heavier: .NET + MSIX packaging; community-owned |
| KRunner | D-Bus runner (`org.kde.krunner1`, `Match`/`Run`/`Actions`), `.desktop` file in `~/.local/share/krunner/dbusplugins/` | KDE Plasma | Ibis's running process can expose this directly with no extra binary |
| GNOME Shell search provider | D-Bus `org.gnome.Shell.SearchProvider2` **(not researched in depth)** | GNOME | Results in Activities search; activation can open the picker |

- **Verdict:** make the CLI's JSON output stable and documented (it is a public contract and needs an ADR). Ship KRunner and the GNOME search provider from the app itself because they are cheap D-Bus. Let the community own Raycast, Alfred and CmdPal adapters, or ship them later.

## 9. Typst

- Typst reads both BibLaTeX `.bib` and **Hayagriva YAML** (`hayagriva` crate 0.10.x, MIT/Apache, CSL with 2,600+ styles; `io::from_biblatex_str` converts). Citations are `@key` or `#cite(<key>, supplement: [p. 5])`. Keys with characters outside Typst's label syntax need `#cite(label("key"))` **(exact allowed charset unverified; test with fixtures)**.
- **Verdict:** no Hayagriva export needed, because Typst reads `.bib`. Make sure `ibis-core::cite` falls back to the `label("…")` form and warns instead of emitting invalid `@key`. Packages: the Typst Universe package ecosystem cannot call local apps (Typst is sandboxed, no network/IO beyond the project), so integration is via editor (LSP/CAYW) only.

## 10. A Zotero plugin as companion?

- **Capabilities:** Zotero 7+ bootstrap plugins have **"full access to platform internals (XPCOM, file access, etc.)"**, lifecycle hooks, item-pane sections and a reader API, and they can register HTTP endpoints on 23119 (as BBT and ZotServer do). Zotero 8 added self-uninstall via update manifests; Zotero 10 lets plugins join undo history.
- **What a plugin would add for Ibis:** live change notifications, citation keys without BBT (now native since Zotero 9 dialog search), annotations (already in local API since 8.0), and reading while Zotero is busy.
- **Costs:** four major Zotero releases in about 21 months (7, 8 Jan 2026, 9 Apr 2026, 10 Aug 2026) each changed plugin APIs. Plugins are fully privileged, so an Ibis plugin is a high-value target and a reviewed-supply-chain burden. It also blurs "never write to user libraries".
- **Verdict:** **do not ship one.** Use the local API while Zotero runs and a read-only copy of `zotero.sqlite` when it is closed (0.3). Revisit only if a concrete, measured gap appears (e.g. change notifications) that the local API cannot fill.

---

## Lessons for Ibis

| Topic | Action | Why |
|---|---|---|
| Paste with save/restore (espanso, Raycast) | **Adopt, rethought** (already ADR 0009) | Per-destination delays as data; 300 ms defaults; mark transient clipboard data for macOS and Windows history managers |
| Secure input / password fields | **Adopt** | Check `IsSecureEventInputEnabled` and the AX/UIA password role; say which app holds Secure Input, as TextExpander does |
| Typing keystrokes | **Skip** except per-app opt-in | Auto-closing brackets and IMEs corrupt citations |
| AX/UIA/AT-SPI insertion | **Skip**; use them only for detection | Inconsistent across apps; detection improves "never fail silently" |
| Wayland global shortcut | **Adopt** portal where available, plus `ibis toggle` for desktop-bound shortcuts | Works on every compositor; Tauri lacks Wayland hotkeys |
| Wayland injection | **Adopt** RemoteDesktop portal opt-in; **skip** uinput | uinput is a keylogger-class privilege |
| RDP/VM/terminal quirks | **Adopt** built-in destination profiles | Most "it pasted the old clipboard" reports come from async clipboard sync |
| CAYW endpoint | **Adopt** on a non-23119 port, token in the path | Existing editor integrations work by changing a URL; avoids Zotero port clash |
| Endpoint hardening | **Adopt** Zotero's rules | Reject `Origin`/browser UAs, check `Host`, require token, loopback only |
| Citation LSP | **Adopt (new)** | No maintained cross-editor citation LSP; reuses core; diagnostics fit health checks |
| MCP | **Adopt** read-only stdio | Works with Zotero closed and with `.bib`; treat library text as untrusted |
| Launchers | **Complement** | Stable CLI JSON; KRunner/GNOME search via D-Bus from the app; others community |
| Word live fields | **Defer** (experiment: RTF paste of Zotero-compatible fields) | Zotero itself is blocked on Office.js; COM is Windows-only and fragile |
| LibreOffice / Google Docs live fields | **Skip** | Zotero covers them; Docs needs a server-side Apps Script that cannot reach local Ibis |
| Browser extension | **Later** via native messaging | Avoids Chrome LNA prompts and web exposure; paste already covers web editors |
| `ibis://` URL scheme | **Adopt, minimal** | Open/search only; anything a web page can trigger must be harmless |
| Zotero plugin | **Skip** | Privilege and churn; local API (reads, annotations, full text) is enough |
| Zotero 10 local API writes | **Note** | Ibis must keep refusing to write even though it is now possible |

## Recommended integration architecture

```
            ibis-core (search, normalize, cite, CSL via citeproc-js worker, health)
                 │ (in-process)
  ┌──────────────┼───────────────────────────────┬───────────────────────────┐
  │ Desktop app (single process, ADR 0012)       │ CLI binary (stdio, no app needed)
  │  • picker + global shortcut / `ibis toggle`  │  • ibis search/cite --json   (launchers)
  │  • insertion state machine + clipboard       │  • ibis lsp                 (editors)
  │  • loopback endpoint 127.0.0.1:<port>        │  • ibis mcp                 (AI assistants)
  │      /<token>/better-bibtex/cayw  (CAYW)     │  • ibis toggle / pick → IPC to app
  │      /<token>/v1/search, /v1/cite (JSON)     │
  │  • D-Bus: KRunner, GNOME search provider     │
  │  • ibis:// open/search only                  │
  └──────────────┬───────────────────────────────┘
                 │ later: ibis-native-host (browser native messaging → IPC)
```

Rules:
1. **One endpoint**, loopback only, random high port chosen once and persisted. Token plus port go in a runtime file (`0600`, user config dir) that the CLI and adapters read. Reject `Origin`, check `Host`, cap request and response sizes, and keep a minimal JSON API versioned under `/v1`. CAYW lives under the same token prefix.
2. **stdio first** for anything that can launch a process (LSP, MCP, launchers). There is no port or token, and it works when the app is not running. Only "open the picker" needs the app (IPC).
3. **Everything else goes through the clipboard and the insertion state machine**, with destination profiles as data.
4. **No adapter contains logic**: formatting, escaping and warnings come from the core (ADR 0003), so CAYW, LSP, MCP and paste produce identical output for the same input.
5. The endpoint, the CLI JSON schema and the URL scheme are public contracts, so record them in an ADR before 0.5.

## Integrations ordered by value and effort

1. **Clipboard + paste insertion with destination profiles** (0.4): reaches every app. Effort M.
2. **`ibis toggle` / Wayland GlobalShortcuts portal**: makes the shortcut work on all Linux desktops. Effort S.
3. **CAYW-compatible endpoint** (0.5): instant reach into VS Code, TeXstudio, Emacs, Vim, Sublime and Obsidian via URL change. Effort S–M.
4. **Read-only MCP server `ibis mcp`** (0.5): high visibility and works without Zotero running. Effort S–M.
5. **Citation LSP `ibis lsp`**: completion, hover and unknown-key diagnostics in every LSP editor. Effort M; tiny VS Code/Zed clients.
6. **Stable `--json` CLI + KRunner/GNOME search provider**: launchers; Raycast/Alfred/CmdPal by community. Effort S each.
7. **`ibis://` open/search scheme**: notes apps and scripts. Effort S.
8. **Browser extension via native messaging** (post-1.0): Overleaf context, in-page cite button. Effort L, ongoing.
9. **Zotero-compatible Word citations** (experiment): RTF field paste prototype; an Office.js add-in only if Microsoft fixes the APIs Zotero is waiting on. Effort L–XL.
10. **LibreOffice extension, Google Docs add-on, Ibis Zotero plugin**: not recommended.

## Sources

- Better BibTeX CAYW: https://retorque.re/zotero-better-bibtex/citing/cayw
- Better BibTeX JSON-RPC: https://retorque.re/zotero-better-bibtex/exporting/json-rpc/
- Better BibTeX Pandoc filter (zotero.lua): https://retorque.re/zotero-better-bibtex/exporting/pandoc/
- JabRef CAYW: https://docs.jabref.org/cite/cite-as-you-write ; https://blog.jabref.org/2025/07/25/cayw-endpoint/
- Zotero local API: https://www.zotero.org/support/dev/web_api/v3/local_api
- Zotero HTTP citing protocol: https://www.zotero.org/support/dev/client_coding/http_integration_protocol
- Zotero LibreOffice wire protocol: https://www.zotero.org/support/_export/raw/dev/client_coding/libreoffice_plugin_wire_protocol
- Zotero field codes KB: https://www.zotero.org/support/kb/word_field_codes
- Zotero unlinked citations: https://www.zotero.org/support/kb/citations_not_updating
- Field code contents (forum): https://forums.zotero.org/discussion/comment/158906
- storeReferences commit: https://ayakael.net/mirrors/zotero/commit/fa602e49849b96a56b5e75bd771a89b840f67263
- Zotero HTTP endpoint protections commit: https://ayakael.net/mirrors/zotero/commit/2603373b860acb555062c01a5bb434d6c712aa3e
- Zotero bookmarks / LibreOffice: https://forums.zotero.org/discussion/comment/327570
- Zotero Word Online plugin status (Aug 2026): https://forums.zotero.org/discussion/comment/517130/
- Mendeley Cite not readable by Zotero: https://forums.zotero.org/discussion/97363
- Live citations from Markdown: https://forums.zotero.org/discussion/82817/convert-plaintext-citekey-to-live-ms-word-citation/p1 ; https://forum.obsidian.md/t/instructions-for-exporting-to-word-with-live-zotero-citations/81619
- Zotero LSP request: https://forums.zotero.org/discussion/comment/470195
- Zotero changelogs: https://www.zotero.org/support/8.0_changelog ; https://www.zotero.org/support/9.0_changelog ; https://www.zotero.org/support/10.0_changelog
- Zotero 7 for developers: https://www.zotero.org/support/dev/zotero_7_for_developers
- Zotero Google Docs integration: https://github.com/zotero/zotero-google-docs-integration
- EndNote field codes: https://docs.endnote.com/docs/endnote/2025/v1/macos/en/content/09word/field_codes.htm
- Word fields in Office.js: https://learn.microsoft.com/en-us/office/dev/add-ins/word/fields-guidance
- Chrome native messaging: https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging
- Chrome Local Network Access: https://developer.chrome.com/blog/local-network-access
- MCP transports (2026-07-28): https://modelcontextprotocol.io/docs/concepts/transports
- Zotero MCP servers guide: https://mcp.directory/blog/zotero-mcp-complete-guide-2026
- MCP CVEs article: https://forkast.news/mcp-ships-40-cves-into-a-protocol-about-to-lock-them-in/
- citation-langserver: https://pypi.org/project/citation-langserver
- zotcite: https://github.com/jalvesaq/zotcite
- VS Code Citation Picker: https://github.com/mblode/vscode-zotero
- Obsidian Zotero Integration: https://github.com/mgmeyers/obsidian-zotero-integration
- Espanso options: https://espanso.org/docs/configuration/options
- Espanso on Wayland (NixOS): https://discourse.nixos.org/t/using-espanso-on-wayland-nixos/55268
- TextExpander Secure Input: https://textexpander.com/learn/troubleshooting/mac/secure-input-on-macos-why-textexpander-stops-expanding-snippets
- Cursor Secure Input leak: https://forum.cursor.com/t/cursor-leaks-secure-event-input-breaks-all-system-wide-input-taps-until-quit-or-screen-lock/167585
- nspasteboard conventions: https://nspasteboard.org/
- Windows clipboard formats: https://learn.microsoft.com/nl-nl/windows/win32/dataxchg/clipboard-formats
- UIPI and synthetic input: https://codenote.net/en/posts/windows-admin-elevation-blocks-chatgpt-computer-use-uipi/
- Wayland global shortcuts critique: https://dec05eba.com/2024/03/29/wayland-global-hotkeys-shortcut-is-mostly-useless/
- Portals 1.16: https://discourse.flathub.org/t/portals-1-16-0-release-is-out/3404
- GNOME 48 developers: https://release.gnome.org/48/developers/
- KDE RemoteDesktop v2 persistence: https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/merge_requests/223
- GNOME persistent remote desktop MR: https://gitlab.gnome.org/GNOME/xdg-desktop-portal-gnome/-/merge_requests/88
- Mutter data-control issue: https://gitlab.gnome.org/GNOME/mutter/-/issues/524
- wl-clipboard-rs: https://docs.rs/wl-clipboard-rs
- Tauri Wayland global shortcuts: https://github.com/tauri-apps/tauri/discussions/10017
- PowerToys Command Palette extensibility: https://learn.microsoft.com/en-us/windows/powertoys/command-palette/extensibility-overview
- Raycast for Windows: https://raycast.com/blog/raycast-for-windows
- KRunner D-Bus template: https://lxr.kde.org/source/frameworks/krunner/templates/runner6python/README.md
- Hayagriva: https://docs.rs/crate/hayagriva/latest/source/README.md
- OverCite (Overleaf extension): https://addons.mozilla.org/firefox/addon/overcite/
