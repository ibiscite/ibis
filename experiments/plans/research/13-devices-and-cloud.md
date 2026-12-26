# Ibis research 13: multiple devices, operating systems and the cloud

Written 2026-10-19. Builds on `00-feature-map.md`, `01-zotero-ecosystem.md` (local API, web API basics) and `07-integration-mechanisms.md` (Wayland, paste, browser extension), and does not repeat them. The sources are official docs, Zotero and Logseq forums, Apple developer docs and the Ibis repository (ADRs 0008, 0016, 0018 and 0019, `PRIVACY.md`, `.github/workflows/preview.yml`). Reddit and X could not be reached. Anything I could not confirm is marked **unverified**.

## Summary

| Scenario | What people do today | Main pain | Ibis proposal | Network ADR? | Value / effort |
|---|---|---|---|---|---|
| **Zotero web API** (no desktop Zotero: Chromebook Linux, locked-down work PC, Linux server, second laptop) | Logseq, Overleaf, Typst, iOS Shortcuts and zotero-mcp all call `api.zotero.org` with a key the user pastes in | Keys kept in plain text (env vars, `.env` files, app settings). Logseq users say cloud-only access "isn't privacy first". Overleaf and Typst charge for it. A runaway client got a whole account blocked (2025) | Opt-in, read-only web API source. Key kept in the OS keychain. Local cache filled with the documented `?since=` version sync; searches run locally, so queries never leave the machine | **Yes**, new ADR (a new endpoint and a credential) | High / M |
| **Mobile and tablets** | Zotero iOS/Android for reading; iPad users split the screen and copy, use Overleaf's paid integration, or write a Shortcut against the web API | Zotero staff say the word-processor plugins don't run on iPad; the request for "copy citation" from the share sheet (2023) is unanswered; the Android app (June 2025) has no citation generation yet | **Not now.** Make the core embeddable, document an iOS Shortcuts/web API recipe, and revisit a no-network iOS keyboard after 1.0 | Keyboard: no, if it reads a file only; with web API: yes (same ADR) | Medium / L, so defer |
| **Web-only environments** (Overleaf, Google Docs, Notion, Typst app; ChromeOS; school machines) | Paid Overleaf/Typst sync, ZoteroBib, Zotero's Linux app on Chromebooks (off by default on managed devices) | Zotero staff answered "No" to Google Docs via the web library (Oct 2025) and "no plans" for a standalone add-on (May 2026); managed Chromebooks block Linux | Static **Ibis Web** built from the same Rust core compiled to WASM: open a `.bib`/CSL-JSON file, data kept in the browser's origin-private storage, nothing uploaded. Hosted as plain static files (GitHub Pages) or installable as a PWA | No for local files only (no app network); hosting it needs a short decision record | High for students / M |
| **Several computers** | Zotero sync plus Better BibTeX exporting into Dropbox on each machine; settings re-made by hand | Different keys on each machine; Zotero warns its database corrupts in cloud folders; Ibis's settings hold absolute paths per machine (ADR 0016) | **Export/import a profile file** (styles, templates, shortcut, recent-cited identities), plus an optional "settings folder" pointing at a synced folder with per-machine overrides and conflict-file detection. No Ibis cloud | No | Medium / S–M |
| **Cross-OS reliability** | n/a | No Windows ARM or Linux ARM builds; AppImage built on Ubuntu 22.04; unsigned builds blocked or warned on by macOS 15 and SmartScreen; AppLocker blocks per-user installs in `AppData`; Flatpak lacks clipboard on some compositors; shortcuts swallowed in RDP/VMs; GNOME 49, Fedora 43 and Ubuntu 25.10 are Wayland-only | ARM64 builds, a "where Ibis works" matrix, a per-machine MSI and a portable zip, signing (already planned), Flatpak with portals, a remote-session hint, and `ibis toggle` (already planned) | No | High / S–M each |

**Top recommendation:** do cross-OS reliability first (it's cheap and every user hits it). Next, a **read-only Zotero web API source** behind one network ADR, which unlocks Chromebooks, locked-down PCs and "Zotero isn't installed here". Then **Ibis Web (WASM, local files only)** for school computers. Mobile waits.

---

## 1. Zotero web API (api.zotero.org)

### What it is and what it allows

- **Keys.** Private libraries need a key, sent in the `Zotero-API-Key` header (recommended), as `Authorization: Bearer`, or as a `key` query parameter. `GET /keys/current` (or `/keys/<key>`) reports the user ID and the key's privileges; missing privileges give `403` ([basics][zapi-basics]). Keys are created at zotero.org → Settings → Security/Feeds-API, with per-library choices: library access, notes access, **write access** (separate), and per-group read or read/write. A read-only key is possible: leave write unchecked. (The exact settings layout is from Logseq's guide and general knowledge, so **partly unverified** for 2026.)
- **Groups.** `/users/<id>/groups` lists the groups a key can reach. Each group is a separate library at `/groups/<groupID>/…` with its own version ([basics][zapi-basics], [syncing][zapi-sync]).
- **Rate limits.** No published numbers. Clients must honour `Backoff: <seconds>` (it can arrive on successful responses), stop on `429` and wait `Retry-After`, and "make no more than 4 concurrent requests" ([basics][zapi-basics]). Staff did not answer "is 100 requests/minute OK?" (Aug 2024) and point developers to zotero-dev ([forum 470455][f-470455], [forum 518971][f-518971]).
- **Enforcement is real.** In Sept 2025 Zotero blocked a user's IP and account after "hundreds of thousands of resource-intensive search requests" (DOI searches, which have strict limits) sent by a custom tool that ignored 429s. The block also cut off their web library until they promised to fix the client. Staff advice: use the sync endpoints, and note that the local API "has no rate limits" ([forum 499809][f-499809]). **Lesson:** never send searches to the server on every keystroke. Sync once, then search locally.
- **Sync semantics** ([syncing][zapi-sync]): check the key → list groups with `format=versions` → for each library, ask `…/items?since=<v>&format=versions` → fetch changed items by key, at most 50 per request → apply `…/deleted?since=<v>` → if `Last-Modified-Version` changed during the download, start over → store the new version. `If-Modified-Since-Version` returns `304` when nothing changed, so an idle check costs one cheap request per library.
- **Paging and formats.** `limit` is 1–100 (default 25). Formats include `json`, `csljson`, `bibtex`, `biblatex` and `ris`; `include=citation,bib` with `style=` and `locale=` returns server-formatted citations (`format=bib` caps at 150 items) ([basics][zapi-basics]).
- **Citation keys.** Overleaf says imported data comes "as provided" by the web API, so keys may differ from a desktop Better BibTeX export ([Overleaf docs][overleaf-zotero]). Since Zotero 7/8 the native **Citation Key** field syncs and is visible in the API (see file 01). BBT keys that were never pinned are local only. **Ibis must warn when a web-API record has no citation key.** It must not invent one silently.

### Who uses it, and the complaints

| Tool | How it uses the web API | Key handling | Complaints |
|---|---|---|---|
| **Logseq** (built-in Zotero) | `/Zotero` searches the library online; needs the key and the numeric user ID ([Logseq blog][logseq-blog]) | Typed into Logseq settings (stored in its config, **unverified**: plain text) | "Zotero Integration Isn't 'Privacy First' At All": requiring the online system "seems not in keeping with the principles of Logseq"; users asked for local-first ([discuss 6656][logseq-privacy], Apr–May 2022). Notes access does not work; Pandoc keys can't be inserted as page refs |
| **Overleaf** | Imports My Library or one group as a read-only `.bib`; a **Refresh** button; no sub-collections; item/collection caps ([docs][overleaf-zotero]) | OAuth-style account link on Overleaf's servers | **Premium only**. Keys may differ from desktop BBT. It's the only "works on iPad" answer forum regulars give ([forum 465154][f-465154]) |
| **Typst web app** | "Sync from Zotero/Mendeley" creates a read-only BibLaTeX file, refreshed every 5 minutes while the project is open ([Typst docs][typst-sync]) | Account link | Creating the file needs **Typst Pro** |
| **zotero-mcp (kujenga)** | Local API with `ZOTERO_LOCAL=true`, otherwise the web API; 3 read tools ([PyPI][pypi-zmcp]) | `ZOTERO_API_KEY` in env vars or a `.env` file | Plain-text secrets in AI client config files; it doesn't explicitly promise read-only |
| **54yyyu/zotero-mcp** | Reads SQLite locally; **writes via the web API** (file 07) | Env vars | Writes to the library; not suitable for Ibis's model |
| **Notero** | A Zotero plugin that pushes items to Notion through the Notion API. It does not use the Zotero web API ([repo][notero]) | Notion integration secret stored in Zotero prefs | Sync errors in forum threads; not a picker |
| **Raycast "Search Zotero"** | Copies the local `zotero.sqlite`; no web API (file 05) | n/a | Mac only |
| **iOS Shortcuts recipes (2018–19)** | Shortcuts call `/users/<id>/items?q=…&include=citation`; regex turns the result into in-text citations ([forum 73960][f-73960]) | Key pasted into the shortcut | "Not found" and "invalid key" errors without fixes; Cyrillic broken in bibliography output |
| **Paperpile** | Its own cloud, not Zotero; iOS/Android apps exist, capabilities **unverified** ([review][pp-review]) | Google sign-in | Paid; Chrome-centric sign-up |

### Who would want it from Ibis

- **Chromebook users** who can't or won't enable Linux. Managed devices have Crostini off by default ([Chrome Unboxed][cu-linux]), and Zotero's only answer is the Linux app ([forum 501804][f-501804]). (Ibis itself wouldn't run there either, so this mainly feeds **Ibis Web**, section 3.)
- **Work PCs** where Zotero can't be installed but a small portable app can, or where IT allows only one tool.
- **A second laptop or a Linux server/WSL/SSH box** (CLI `ibis search --json`, MCP for an AI assistant) without a Zotero install or the 23119 port.
- **Group members** who never installed Zotero but need the lab's group library.

### Proposal: opt-in, read-only, key in the OS keychain

1. **Source type `zotero-web`**, off by default. It's added in Sources with a short explanation: what is sent (the key and library IDs to `api.zotero.org`), what is not (search queries, selections and documents stay local), and a link to `PRIVACY.md`.
2. **Read-only by construction.** On setup, call `GET /keys/current`. If the key has **write** permission, explain that a read-only key is safer and offer a link to the key-creation page with read-only prefilled (Zotero supports prefill parameters on `/settings/keys/new`, **unverified**). Default to refusing write keys; never send anything except GET.
3. **Key storage.** Use the OS keychain (macOS Keychain, Windows Credential Manager, Linux Secret Service/libsecret via the maintained `keyring` crate; the exact crate and version are to be confirmed under the dependency policy). If no Secret Service exists (headless Linux, some tiling WMs), **don't fall back silently to a file**: say so, and offer "session only" (the key stays in memory until quit) or an env var for the CLI (`IBIS_ZOTERO_API_KEY`). The key never goes into `settings.json` or diagnostics; settings store only `{userID, libraries[], keychain_entry}`.
4. **Sync, then search locally.** Do a first full fetch by the documented version protocol, as CSL-JSON plus `data` for native keys. Store a **local cache** (one file per library, with its version), and search it with the existing core. Refresh when the picker opens, at most every N minutes, with `If-Modified-Since-Version` (one request per library when nothing changed). Honour `Backoff`/`Retry-After`, keep at most 2 concurrent requests, and send no per-keystroke requests. This avoids the Sept 2025 blocking pattern and works offline after the first sync.
5. **Visible state.** "Zotero web · synced 3 min ago · 12,430 items", "Offline: showing cache from yesterday", "Key revoked (403): remove or replace". Never fail silently.
6. **Identity.** Records are `zotero-web:<libraryID>:<itemKey>`. If the same library is also read locally, de-duplicate by Zotero item key and library, and say which source is shown.
7. **Formatting stays local** (Ibis CSL engine). Don't use `include=citation` from the server: it is slower, rate-limited and leaks which items you cite.
8. **Privacy notes.** Zotero already holds this data; the new flow is "Ibis on this device downloads your library metadata from Zotero's servers". The cache sits in Ibis's data directory, readable by the user's account, with "Remove cache" in settings. Attachments and notes are never fetched (notes may be added later, opt-in).
9. **Network ADR needed.** ADR 0008 permits opt-in features, but `PRIVACY.md` lists only GitHub (updates) and planned Crossref/OpenAlex. A new ADR should record: the endpoint, read-only GETs, credential storage, the cache location, refresh limits, CSP/capability scope (Rust process only, as in ADR 0019), and the refusal of write keys.

## 2. Mobile and tablets

### What exists

- **Zotero for iOS** (iPhone/iPad) syncs, reads and annotates PDFs. The support page lists generating citations and bibliographies in 10,000+ styles ([zotero.org/support/ios][z-ios]), but a 2023 request to put "Copy as Citation/Bibliography" in the share menu or the reader has no staff answer ([forum 446707][f-446707]). Exactly how copying works in the 2026 app is **unverified**.
- **Zotero for Android** was released on 5 June 2025: PDF annotation, reading mode, sync. "Citation/bibliography generation" is listed as **planned**. Users asked for F-Droid/APK access (China) and for OneDrive/Google Drive sync; staff said only Zotero Storage or WebDAV ([forum 124672][f-android]).
- **Word-processor citing on iPad.** "Most Zotero word processor integrations depend on the local desktop app" and won't work on iPad. The only exception named is Overleaf's paid integration ([forum 465154][f-465154], June 2024; [forum 424207][f-424207], Dec 2022). One user gave up and bought a Surface. Zotero staff say a Word add-in is built but held back by Microsoft bugs, and a Google Workspace add-on waits until it works on iOS ([forum 516070][f-516070], May 2026).
- **Bookends iOS** supports "temporary citations" pasted into a word processor, in split screen ([Sonny forum][bookends-ios]).
- **Android keyboards with citation features:** I found none from mainstream keyboards (Gboard, SwiftKey) or reference managers. Small BibTeX apps exist (e.g. "Eratosthenes", 2017, [LaTeX forum][erato]). Treat this as **no known product** (unverified beyond this search).

### Platform constraints for an Ibis mobile piece

- **iOS custom keyboard without "Full Access":** no network, **read-only access to the containing app's shared container**, and keystrokes go only to the host app ([Apple docs][apple-kbd]). That's a good fit for privacy: the containing Ibis app imports a `.bib`/CSL-JSON (Files app, iCloud Drive, a WebDAV export) into the app group, and the keyboard searches it read-only. Memory is about 60 MB, and going over terminates the extension ([Fleksy][fleksy]). The keyboard can't read the document's context beyond the text around the cursor. Users distrust third-party keyboards in general, and many apps block custom keyboards in secure fields (general knowledge).
- **A share/action extension** fits "cite the paper I'm reading" better (share a DOI or PDF and get a citation back), but it means matching against the library.
- **Tauri 2 targets iOS/Android apps**, but keyboard and share extensions are native Swift/Kotlin targets. The Rust core would be linked as a static library through a C/UniFFI layer. That's a second UI stack to maintain, plus App Store accounts and fees (a reserved maintainer decision).

### Proposal

- **Now:** none. Record in the roadmap that the core stays free of GUI, OS and network dependencies (already an architecture rule), so it can be compiled for iOS, Android and WASM later.
- **Small and useful:** a documented **iOS Shortcuts / Android "share to" recipe** using `ibis-web` (section 3) as a home-screen PWA. On iPad, Ibis Web in Safari's split view plus copy-paste covers Pages, Word, Notion and Overleaf-in-Safari with no install.
- **After 1.0, experiment:** an **iOS keyboard without Full Access** that reads a library exported into the app group. It needs no network and so no ADR. Gate it on demand evidence, and on the maintainer's decision about a paid Apple developer account (reserved: it costs money and creates accounts).
- **Skip:** an Android IME (much less demand; IMEs see all typing, a heavy trust burden) and a mobile app with web API sync (it duplicates Zotero's own apps).

## 3. Web-only environments

### What people do today

- **Overleaf:** paid Zotero/Mendeley import, otherwise upload a `.bib` and use `\cite{` autocomplete (keys only on the free tier, file 03).
- **Google Docs:** the Zotero connector + desktop app; on a Chromebook, the Linux app. Staff answered "No" to a web-library-only route (Oct 2025) and "We have no plans to do that, no" to a standalone add-on (May 2026), though a future Connector "will likely" support Google Docs with the web library ([forum 501804][f-501804], [forum 516070][f-516070]).
- **Notion:** Notero pushes items into a Notion database; no inline citation picker (file 04).
- **Typst web app:** Pro-only Zotero sync, otherwise upload a `.bib` ([Typst docs][typst-sync]).
- **ZoteroBib** (zbib.org) is free and stores a bibliography in browser storage; a past thread reports lost entries ([forum 81146][f-zbib]).
- **School-managed machines:** Linux off on managed Chromebooks unless IT enables it ([Chrome Unboxed][cu-linux]); Windows labs block per-user installs with AppLocker/WDAC rules on `AppData` ([MS Tech Community][ms-applocker]).

### Proposal: Ibis Web, the same core compiled to WebAssembly, local files only

- **What it is:** a static page (HTML + WASM, no backend) with the picker UI. It **opens a `.bib`, BibLaTeX, CSL-JSON or RIS file** (and later a BBT `lib.json`), searches and formats it locally with the same `ibis-core`, and copies plain + rich text. It's installable as a PWA, so it works offline after the first load.
- **Storage:** Chromium (Chrome, Edge, ChromeOS) can use `showOpenFilePicker` and keep the file handle, so "reopen my library" and change detection work. **Firefox and Safari lack it** ([web.dev][webdev-files]); they fall back to `<input type=file>` plus a copy in the **origin-private file system (OPFS)**, with a visible "library copied into this browser on <date>; re-open to refresh". Recently-cited identities go in OPFS/IndexedDB, can be cleared and are never synced.
- **No network from the app:** strict CSP (`connect-src 'none'`). Static hosting sees only the page load. It can be self-hosted from a `.zip` for schools. Hosting on GitHub Pages under the project needs only a short decision record (it's not new app network use, and no account or cost is involved), but **adding the web API source to Ibis Web would need the network ADR** plus CORS checks (whether `api.zotero.org` allows browser CORS is **unverified**), and the key would sit in browser storage. Defer that.
- **Fit with the architecture:** the core must compile to `wasm32-unknown-unknown` (no `std::fs` in search/format paths; I/O stays at the edges). This is a good forcing function for mobile too. Add a CI check that `ibis-core` builds for wasm32.
- **What it can't do:** global shortcut, insertion into other apps, reading the Zotero database. It's a tab you keep beside Google Docs/Overleaf. Make that explicit.
- **Later:** the planned browser extension (file 07) could reuse the same WASM bundle as a popup on Overleaf/Docs pages, with no native host on ChromeOS.

## 4. Several computers without a cloud service

### What people do today

- They rely on Zotero sync for data, and Better BibTeX on **each** machine auto-exporting into a Dropbox folder. A forum regular says "Why not just have auto updating in BBT enabled there, too?" and the user reports it "seems to work" ([forum 410785][f-410785], June 2022). When only one machine exports, keys don't match on the other ([forum 423744][f-423744], Dec 2022).
- Zotero warns **never to put its data directory in a cloud folder**: sync tools ignore file locks and can corrupt the database, and the copies can't be merged ([Zotero KB][z-cloud]). Ibis's planned closed-Zotero reader should **detect a data directory inside Dropbox/OneDrive/iCloud and show this warning** (read-only, but snapshot reads can still see half-synced files).
- Ibis today stores `settings.json` in the platform config folder, `%APPDATA%` (roaming) on Windows; absolute library paths are machine-specific by design (ADR 0016/0018).

### Proposal

1. **Export/Import profile (S):** one versioned JSON file (`ibis-profile.json`) holding shortcut, output format, destination profiles, custom templates/styles, the source list *with paths marked per machine*, and (separately checked) recent-cited **identities only** (source + native key, per the data model). Import shows a diff and asks per section. No library content is ever included.
2. **"Use settings from a folder" (M, optional):** point Ibis at a folder the user already syncs (Dropbox, Syncthing, iCloud Drive, a USB stick). Shared parts live there; machine-specific values (library paths, shortcut on a different OS) live in a local overlay keyed by a machine label. Write atomically (as ADR 0016 does). **Detect sync-conflict copies** (`* (conflicted copy)*`, `*.sync-conflict-*`, `* 2.json`) and show them instead of picking one silently. History is append-only per machine (`history.<machine>.jsonl`), so no two machines write the same file, and merging is a union by timestamp.
3. **Paths across OSes:** let a source be "relative to the settings folder" or "by name in this synced folder", so a `.bib` in Dropbox resolves on both Mac and Windows.
4. **Format change → ADR:** this extends the persisted settings format, so it needs a superseding settings ADR. No network ADR: Ibis never talks to the sync service.
5. **Skip:** an Ibis account or cloud sync.

## 5. Cross-OS reliability

| Area | Reality (Oct 2026) | Ibis status / proposal |
|---|---|---|
| **Windows on ARM** | Zotero shipped a native ARM64 build with Zotero 7 (beta May 2024, released Aug 2024) ([forum 464432][f-arm]). WebView2 is available on ARM64. | Ibis's preview matrix builds **only x86_64 Windows and Linux** (`preview.yml`). x64 emulation works on Windows 11 ARM, but global hooks and paste injection under emulation are **unverified**. **Add `aarch64-pc-windows-msvc`** (GitHub has Windows ARM runners, **unverified** availability for this repo) and a Linux ARM64 AppImage (Raspberry Pi, ARM Chromebook Linux, Asahi). |
| **macOS versions** | Tauri uses the system WKWebView; old macOS versions get no WebKit updates ([Tauri][tauri-wv]). On macOS 15, Control-click no longer bypasses Gatekeeper, so users must go to Settings → Privacy & Security → "Open Anyway". Some 15.1 reports say even that disappeared, though reports conflict ([OSnews][osnews]). ADR 0019 notes ad-hoc signing re-asks for Accessibility after each update. | State a minimum macOS version and test it. Notarisation (needs an Apple account, a reserved decision) is the real fix; until then, a step-by-step "Open Anyway" page with screenshots. |
| **Linux distros** | AppImage built on Ubuntu 22.04 needs glibc ≥ 2.35 and a compatible WebKitGTK 4.1, so it won't start on RHEL/Alma 8 or Ubuntu 20.04 (inference from the build runner). GNOME 49 removed the X11 session; Ubuntu 25.10 and Fedora 43 GNOME are Wayland-only, and RHEL 10 already is ([The Register][reg-x11]). | Publish the distro floor. Treat **Wayland as the default case**: GlobalShortcuts portal where present, `ibis toggle` elsewhere (planned, file 07). Test the portal on GNOME 49+ and KDE 6. |
| **Flatpak / Snap** | Flatpak apps can't reach `zwlr_data_control` on Hyprland/Niri/COSMIC, so clipboard copy can fail there. GNOME works through a portal workaround, and KDE works ([Bitwarden #21288][bw-flatpak]). Global shortcuts must go through the portal. Reading `~/Zotero/zotero.sqlite` or `127.0.0.1:23119` needs `--filesystem` / network permissions that Flathub reviewers question. | A Flathub build is worth it (discoverability) with: portal shortcuts, `--share=network` justified *only* for loopback Zotero + opt-in features, read-only `--filesystem=~/Zotero:ro`. Inside the sandbox, detect clipboard failure and show the text to copy by hand. |
| **Enterprise Windows** | Per-user installers writing to `AppData`/`LocalAppData` run without admin unless AppLocker/WDAC blocks user-writable paths, which is the standard recommendation ([MS Tech Community][ms-applocker]). Intune/Company Portal is the sanctioned channel. WebView2 may be centrally pinned or disabled, **unverified**. | Offer a **per-machine MSI** (IT can deploy it, and it lives in Program Files) alongside the per-user installer. Publish the SHA-256 hashes and a signer for allow-listing. Make the WebView2-missing error explicit. |
| **Antivirus / SmartScreen** | Unsigned new binaries get "Windows protected your PC" and occasional heuristic flags, worse for apps that register global hotkeys and simulate keystrokes (general pattern; no Tauri-specific report verified). ADR 0019 already plans Authenticode via SignPath Foundation. | Keep the signing plan. Submit false positives to Microsoft/vendors. Make keystroke injection (0.4) opt-in per profile, both to keep heuristics quiet and to be honest. |
| **Remote desktops and VMs** | An RDP/Citrix/VNC client grabs keyboard focus and forwards keys to the remote machine, so local app hotkeys may never fire. One RDM user found only an "exotic key combination" worked ([Devolutions][rdm]). Zotero staff blame slow behaviour on Citrix-hosted Zotero ([forum 336756][f-large]). Inside the remote session, paste injection crosses two clipboards. | Detect remote sessions (Windows `SM_REMOTESESSION`, `$SSH_CONNECTION`, Citrix env vars, **unverified per product**), say "running in a remote session: the shortcut may be captured by your RDP client; run Ibis inside the session or use a different shortcut", and default to copy-only there (fits the 0.4 detection item). |

## Lessons for Ibis (adopt-rethought / complement / skip)

| Item | Verdict | Why |
|---|---|---|
| Zotero web API source, read-only, keychain, local cache | **Adopt-rethought** | It unlocks "no Zotero installed" cases. Sync-then-search-locally respects rate limits and keeps queries private. Needs a network ADR |
| Refuse or warn on write-enabled keys | **Adopt** | Ibis never writes; least privilege |
| Server-formatted citations (`include=citation`) | **Skip** | Slow, rate-limited, leaks which items you cite; Ibis has its own CSL engine |
| Per-keystroke server search (Logseq style) | **Skip** | Exactly the pattern that got an account blocked in 2025, and it sends queries off the device |
| Warn when a web-API item lacks a citation key | **Adopt** | Overleaf shows keys differ from desktop BBT; never invent a key silently |
| Ibis Web (WASM, local files, OPFS, PWA) | **Adopt** (after 0.5) | The only realistic Ibis for managed Chromebooks, school PCs and iPads; reuses the core |
| CI check that `ibis-core` builds for wasm32 | **Adopt now** | Cheap; keeps mobile and web options open |
| iOS keyboard without Full Access | **Complement later** | Privacy-friendly by platform design, but costs money and accounts (reserved) and needs a second UI stack |
| Android IME, mobile sync app | **Skip** | Low demand evidence; Zotero's own apps cover reading and sync |
| Profile export/import | **Adopt** | Small; solves "new laptop" without a cloud |
| Settings-in-synced-folder with per-machine overlay and conflict detection | **Adopt-rethought** | Users already have Dropbox/Syncthing; Ibis only has to be conflict-aware and never fail silently |
| Warn when the Zotero data dir is in a cloud folder | **Adopt** (with #14) | Zotero's own KB says it corrupts; a read-only reader can see half-synced files |
| ARM64 builds (Windows, Linux) | **Adopt** | Zotero already ships ARM64; Copilot+ PCs and Pis are common |
| Per-machine MSI, hashes for allow-listing, minimum OS table | **Adopt** | Lets IT approve Ibis instead of users working around policy |
| Flathub build with portals and read-only Zotero mount | **Adopt-rethought** | Reach on Linux; must handle clipboard failure on wlroots compositors explicitly |
| Remote-session detection → copy-only with an explanation | **Adopt** (0.4) | A known silent-failure cause |
| Ibis cloud account or settings sync service | **Skip** | Against offline-first; costs money; the network ADR would be large |

## Ranked list (value to users ÷ effort, within the principles)

1. **Cross-OS basics** (S each, no ADR): Windows ARM64 + Linux ARM64 builds; a published minimum-OS/distro table; per-machine MSI; remote-session and Flatpak-clipboard failure messages; macOS "Open Anyway" guide until notarised.
2. **Wayland-first shortcut path** (`ibis toggle` + GlobalShortcuts portal) tested on GNOME 49+ and KDE 6. Already planned (#33); raise priority, since mainstream GNOME distros are now Wayland-only.
3. **Read-only Zotero web API source** (M, **network ADR**): keychain key, write-key refusal, version-based sync to a local cache, `Backoff`/`429` handling, no per-keystroke requests, visible sync state, groups included.
4. **Profile export/import** (S, settings ADR): styles, templates and profiles move between machines; recent-cited identities optional.
5. **`ibis-core` builds for wasm32 in CI** (S): keeps web and mobile possible at almost no cost.
6. **Ibis Web**: a static WASM picker for local `.bib`/CSL-JSON/RIS with OPFS and PWA (M; a short hosting decision, no app network). Serves Chromebooks, school PCs and iPad split-view.
7. **Settings folder in a synced directory** with a per-machine overlay, per-machine history files and conflict-copy detection (M, settings ADR).
8. **Warn on Zotero data dir in a cloud-synced folder** (S, with #14).
9. **Flathub package** with portals and a read-only Zotero filesystem permission (M).
10. **iOS keyboard extension without Full Access**, reading an exported library (L; after 1.0; needs the maintainer's decision on an Apple developer account).
11. Skip: Android IME, Ibis cloud sync, server-side formatting, web API inside Ibis Web (revisit after the ADR, if CORS allows).

## Sources

- [zapi-basics]: https://www.zotero.org/support/dev/web_api/v3/basics
- [zapi-sync]: https://www.zotero.org/support/dev/web_api/v3/syncing
- [f-470455]: https://forums.zotero.org/discussion/comment/470455 (rate limits question, Aug 2024)
- [f-518971]: https://forums.zotero.org/discussion/comment/518971/ (sync best practices → zotero-dev)
- [f-499809]: https://forums.zotero.org/discussion/comment/499809/ (account blocked for excessive API use, Sept 2025)
- [overleaf-zotero]: https://docs.overleaf.com/integrations-and-add-ons/reference-manager-integrations/zotero
- [typst-sync]: https://typst.app/docs/web-app/reference-sync/
- [logseq-blog]: https://blog.logseq.com/citation-needed-how-to-use-logseqs-zotero-integration/
- [logseq-privacy]: https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656
- [pypi-zmcp]: https://pypi.org/project/zotero-mcp/
- [notero]: https://github.com/dvanoni/notero
- [f-73960]: https://forums.zotero.org/discussion/73960/ (iOS Shortcuts with the web API, 2018–19)
- [pp-review]: https://www.educatorstechnology.com/2026/09/paperpile-review.html
- [z-ios]: https://www.zotero.org/support/ios
- [f-446707]: https://forums.zotero.org/discussion/comment/446707/ (iOS share-menu citation request, 2023)
- [f-android]: https://forums.zotero.org/discussion/124672/now-available-zotero-for-android (June 2025)
- [f-465154]: https://forums.zotero.org/discussion/comment/465154 (iPad-only citing, June 2024)
- [f-424207]: https://forums.zotero.org/discussion/comment/424207/ (iPad word processors, Dec 2022)
- [f-516070]: https://forums.zotero.org/discussion/comment/516070/ (Google Docs without desktop, Jan–Jul 2026)
- [f-501804]: https://forums.zotero.org/discussion/comment/501804 (Chromebook + Google Docs, Oct 2025)
- [bookends-ios]: https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=21640
- [erato]: https://latex-community.org/forum/viewtopic.php?p=107597
- [apple-kbd]: https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard
- [fleksy]: https://fleksy.com/blog/limitations-of-custom-keyboards-on-ios
- [cu-linux]: https://chromeunboxed.com/enabling-linux-for-your-managed-chromebooks/
- [webdev-files]: https://web.dev/articles/files/open-one-or-multiple-files
- [f-zbib]: https://forums.zotero.org/discussion/81146/zoterobib-lost-bibliography-entries
- [ms-applocker]: https://techcommunity.microsoft.com/t5/tech-community-discussion/blocking-user-mode-installation/m-p/4493228
- [f-410785]: https://forums.zotero.org/discussion/comment/410785/ (BBT auto-export from several computers)
- [f-423744]: https://forums.zotero.org/discussion/comment/423744 (keys differ between computers)
- [z-cloud]: https://www.zotero.org/support/kb/data_directory_in_cloud_storage_folder
- [f-arm]: https://forums.zotero.org/discussion/comment/464432 (Zotero Windows ARM64)
- [tauri-wv]: https://v2.tauri.app/reference/webview-versions/
- [osnews]: https://www.osnews.com/story/141055/bug-or-intentional-macos-15-1-completely-removes-ability-to-launch-unsigned-applications/
- [reg-x11]: https://www.theregister.com/2025/06/12/ubuntu_2510_to_drop_x11/
- [bw-flatpak]: https://github.com/bitwarden/clients/issues/21288
- [rdm]: https://forum.devolutions.net/topics/52552/configured-shortcuts-do-not-work-inside-rdp-session
- [f-large]: https://forums.zotero.org/discussion/comment/336756/ (large library, Citrix)
- Ibis repository: `docs/adr/0008-network-policy.md`, `0016-settings-format.md`, `0018-settings-format-2.md`, `0019-update-checks.md`, `PRIVACY.md`, `.github/workflows/preview.yml`

[zapi-basics]: https://www.zotero.org/support/dev/web_api/v3/basics
[zapi-sync]: https://www.zotero.org/support/dev/web_api/v3/syncing
[f-470455]: https://forums.zotero.org/discussion/comment/470455
[f-518971]: https://forums.zotero.org/discussion/comment/518971/
[f-499809]: https://forums.zotero.org/discussion/comment/499809/
[overleaf-zotero]: https://docs.overleaf.com/integrations-and-add-ons/reference-manager-integrations/zotero
[typst-sync]: https://typst.app/docs/web-app/reference-sync/
[logseq-blog]: https://blog.logseq.com/citation-needed-how-to-use-logseqs-zotero-integration/
[logseq-privacy]: https://discuss.logseq.com/t/zotero-integration-isnt-privacy-first-at-all/6656
[pypi-zmcp]: https://pypi.org/project/zotero-mcp/
[notero]: https://github.com/dvanoni/notero
[f-73960]: https://forums.zotero.org/discussion/73960/
[pp-review]: https://www.educatorstechnology.com/2026/09/paperpile-review.html
[z-ios]: https://www.zotero.org/support/ios
[f-446707]: https://forums.zotero.org/discussion/comment/446707/
[f-android]: https://forums.zotero.org/discussion/124672/now-available-zotero-for-android
[f-465154]: https://forums.zotero.org/discussion/comment/465154
[f-424207]: https://forums.zotero.org/discussion/comment/424207/
[f-516070]: https://forums.zotero.org/discussion/comment/516070/
[f-501804]: https://forums.zotero.org/discussion/comment/501804
[bookends-ios]: https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=21640
[erato]: https://latex-community.org/forum/viewtopic.php?p=107597
[apple-kbd]: https://developer.apple.com/documentation/uikit/configuring-open-access-for-a-custom-keyboard
[fleksy]: https://fleksy.com/blog/limitations-of-custom-keyboards-on-ios
[cu-linux]: https://chromeunboxed.com/enabling-linux-for-your-managed-chromebooks/
[webdev-files]: https://web.dev/articles/files/open-one-or-multiple-files
[f-zbib]: https://forums.zotero.org/discussion/81146/zoterobib-lost-bibliography-entries
[ms-applocker]: https://techcommunity.microsoft.com/t5/tech-community-discussion/blocking-user-mode-installation/m-p/4493228
[f-410785]: https://forums.zotero.org/discussion/comment/410785/
[f-423744]: https://forums.zotero.org/discussion/comment/423744
[z-cloud]: https://www.zotero.org/support/kb/data_directory_in_cloud_storage_folder
[f-arm]: https://forums.zotero.org/discussion/comment/464432
[tauri-wv]: https://v2.tauri.app/reference/webview-versions/
[osnews]: https://www.osnews.com/story/141055/bug-or-intentional-macos-15-1-completely-removes-ability-to-launch-unsigned-applications/
[reg-x11]: https://www.theregister.com/2025/06/12/ubuntu_2510_to_drop_x11/
[bw-flatpak]: https://github.com/bitwarden/clients/issues/21288
[rdm]: https://forum.devolutions.net/topics/52552/configured-shortcuts-do-not-work-inside-rdp-session
[f-large]: https://forums.zotero.org/discussion/comment/336756/
