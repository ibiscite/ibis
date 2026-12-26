# 14. Long-term technology stack review (application stack)

Date: 2026-10-19. Scope: the desktop application stack (shell, UI toolkit, process model, packaging) and, at the architecture level only, where the citation engine runs. Search/index algorithms and citeproc speed are covered in `11-speed-and-technology.md` and are not repeated here.

Repository state reviewed (read-only, `main` at 2026-10-19): `README.md`, `docs/architecture.md`, `docs/design.md`, `docs/native-appearance.md`, `docs/compatibility.md`, ADRs 0003, 0004, 0007, 0009, 0012, `Cargo.toml` files, `apps/desktop/package.json`, `scripts/smoke-budgets.json`, issue #9.

## Verdict in one paragraph

**Keep Tauri 2 + Rust core + React/TypeScript. Adjust three things now.** For a keyboard-first picker that must be accessible on three desktops, handle every script and IME, use native materials, and be built largely by AI agents, nothing on the market in October 2026 beats "Rust core + system webview + thin native escape hatches" on the combined criteria. The only stacks that are clearly better on single criteria (fully native per platform for look and latency; Electron for consistent rendering and Wayland shortcuts) cost far more on others (three UIs, or 300 MB bundles). Rust-native toolkits are the most interesting long-term alternative but none has finished accessibility for text input yet. The adjustments: (1) move CSL formatting out of the webview so the CLI, MCP server and CAYW endpoint can format citations without a window (this is the one real architecture defect today); (2) define real product budgets and measure release builds (issue #9 is still open; the current numbers are CI ceilings, not budgets); (3) keep pushing desktop-crate orchestration into the core so a different shell stays a contained swap.

## Summary table

Scores are relative for Ibis's use (5 = best). "Verified" means a source below supports the key claim; anything else is marked.

| Option | Show latency | Idle memory | Native look (Glass/Mica) | Screen readers (Win/mac/Linux) | IME + RTL | Global shortcut / insertion | Packaging/updates | Contributors + AI friendliness | Long-term risk | Web/mobile reuse | Migration cost from today | Overall for Ibis |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **Tauri 2 (current)** | 4 (window kept hidden) | 3 (~124 MiB hidden on macOS, ADR 0004 probe) | 4 (Mica + Liquid Glass in 2.12) | 4/4/3 (browser a11y; WebKitGTK improving) | 5 (browser text stack) | 3 (X11/Win/mac fine; Wayland plugin missing) | 4 (bundler + signed updater) | 5 (React/TS + Rust) | 3 | 4 (web: yes; mobile: partial) | 0 | **Keep** |
| Electron | 3 | 2 (~448 MiB visible, ADR 0004 probe) | 3 | 5/5/4 | 5 | 4 (Wayland portal on by default) | 5 | 5 | 4 (very stable) | 4 | medium (UI reused, Rust via N-API) | Fallback only |
| Native per platform (SwiftUI/AppKit + WinUI + GTK4) + Rust core via UniFFI | 5 | 5 | 5 | 5/5/4 | 5 | 5 | 3 (three pipelines) | 2 (three skill sets) | 3 (WinUI churn) | 2 (mobile yes, web no) | very high (3 UIs) | No (now); partial later |
| Hybrid "own native shell + webview UI" (Raycast 2.0 model) | 4 | 3 | 5 | 4/4/3 | 5 | 5 | 3 | 3 | 4 | 4 | high | Not needed; Tauri escape hatches give most of it |
| Slint | 5 | 5 | 2 (no system materials, unverified) | 3/3/3 (AccessKit; text input incomplete) | 3 (unverified for complex IME) | 3 (needs global-hotkey crate) | 3 | 3 (own DSL) | 3 (company-backed, GPL/royalty-free/commercial licences) | 2 | high (UI rewrite) | Revisit 2027 |
| egui | 5 | 5 | 1 | 3 (AccessKit) | 2 (unverified, historically weak) | 3 | 3 | 4 | 3 | 3 (web via WASM) | high | No |
| Iced | 5 | 5 | 1 | 1 (upstream issue #552 open) | 3 | 3 | 3 | 3 | 3 | 2 | high | No |
| GPUI (Zed) | 5 | 5 | 2 | 1 (no upstream support) | 3 | 3 | 2 | 2 (moving API) | 1 | 1 | high | No |
| Dioxus (desktop = wry webview) / Blitz native | 4 / ? | 3 / ? | 3 / 1 | same as Tauri / early | same / early | same as Tauri | 3 | 4 | 3 | 4 | medium-high | No (no gain over Tauri) |
| Freya / Xilem | ? | ? | 1 | early / research (unverified) | early | ? | 2 | 2 | 1 | 1 | high | No |
| Flutter | 4 | 3 | 2 | 4/4/2 (Ubuntu installer Orca bugs 2025-26) | 4 | 3 (plugins) | 4 | 4 (Dart) | 3 | 5 | high (Dart UI + FFI) | No |
| Avalonia (.NET) | 4 | 3 | 3 | 4/4/4 (docs claim full AT-SPI2) | 4 | 3 | 3 | 3 (C#) | 3 | 3 | high | No |
| .NET MAUI | — | — | — | no Linux | — | — | — | — | — | — | — | Excluded (no Linux) |
| Qt (QML) + cxx-qt | 4 | 4 | 3 | 4/4/4 | 5 | 3 | 3 | 2 (C++/QML/CMake) | 4 | 2 | very high | No |
| Compose Multiplatform | 3 | 2 (JVM) | 2 | 2/5/**0** (Linux "Not supported") | 4 | 3 | 3 | 4 (Kotlin) | 3 | 4 | high | Excluded |

## What Ibis has today (facts from the repository)

- **Core:** `crates/ibis-core` (≈7,200 lines of library code; ≈11,300 including tests) with no GUI or network dependency, plus `ibis-zotero-local` and the `ibis` CLI. `unsafe_code = "forbid"` across the workspace. This is exactly the "one engine, thin front ends" shape of ADR 0003 and is the main thing keeping options open.
- **Desktop:** Tauri 2.12 with React 19 + TypeScript 7 + Vite 8 (`apps/desktop/package.json`). Typed bindings via `tauri-specta`/`specta` **2.0.0-rc.25 pinned** (a release candidate; small maintenance risk). Rust shell ≈3,400 lines in `apps/desktop/src-tauri/src` (≈1,400 in `library.rs`, of which ≈750 are tests), UI ≈1,100 lines of non-test TS.
- **Native escape hatches already in use:** `tauri-nspanel` (macOS NSPanel so the picker can appear over full-screen apps, #198), `window-vibrancy` (Mica/vibrancy with failure reporting), `objc2-app-kit` and `windows` crates for safe accessibility-preference queries, `x11rb` for X11 focus queries. This shows the pattern works: when Tauri lacks an API, a small safe Rust crate fills the gap without leaving the stack.
- **Process model:** single process with hidden window (ADR 0012), a later split into a small engine process + on-demand picker (ADR 0004) kept as an option.
- **Citation engine:** citeproc-js (Zotero build, pinned by hash, `apps/desktop/vendor/csl`) runs **in a Web Worker inside the webview** (`apps/desktop/src/format/worker.ts`) with a watchdog. The CLI has `ibis csl` (CSL-JSON export) but cannot format citations. See "Citation engine placement" below.
- **Measurements:** ADR 0004 probes: Electron ~290 MiB bundle / ~448 MiB visible; Tauri ~11 MiB bundle / ~170 MiB visible / ~124 MiB hidden on macOS. `scripts/smoke-budgets.json` holds hosted-CI debug ceilings (startup up to 25 s observed, memory up to 506 MiB on Windows), explicitly "not release budgets". Issue #9 ("measure and budget engine and picker resources") is **open**; `docs/architecture.md` refers to budgets it does not yet contain.
- **Wayland:** no GlobalShortcuts portal integration yet; X11/XWayland works; `ibis pick` fallback planned (`docs/compatibility.md`).
- **Design target:** Glass on macOS, Mica on Windows, flat on Linux; one anatomy, 120 ms appear animation (`docs/design.md`).

## Option by option

### Tauri 2 (current)

**Status.** Active and shipping regularly: 2.11.0 (2026-04-30) to 2.12.3 (2026-10-10). 2.12.0 added macOS Liquid Glass window effects (Regular and Clear, with an interactive option on macOS 27+), and 2.12.1 removed the need for the macOS private API for transparency and fullscreen. 2.11 added multi-window and file associations on iOS and Android. [Tauri releases](https://v2.tauri.app/release/tauri/)

**Strengths for Ibis**
- Small bundle (ADR 0004: ~11 MiB vs ~290 MiB Electron) and moderate memory.
- The best text stack available anywhere: browser text shaping, bidi/RTL, IME composition and the browser accessibility tree come free on all three platforms. A citation picker is mostly text input plus a list, which is where web engines are strongest and where Rust-native toolkits are weakest.
- Rust shell talks to the Rust core directly, with no FFI layer. Native gaps are filled with small Rust crates (already done for NSPanel, Mica, accessibility preferences, X11 focus).
- React + TypeScript + Rust is the best-represented stack in AI coding tools, which matters because ADR 0015 makes agents the main contributors.

**Weaknesses (verified)**
- **Linux WebKitGTK.** Tauri's own docs list blank windows, flicker, resize crashes and Wayland "Error 71" on NVIDIA drivers, with environment-variable workarounds that trade away acceleration. [Tauri Linux graphics](https://v2.tauri.app/develop/debug/linux-graphics/) A 2026 Hacker News thread repeats "Linux support is hellish" alongside a user who finds it "very adequate and smooth". [HN digest](https://brianlovin.com/hn/48626137)
- **Wayland global shortcuts.** `global-hotkey` has no Wayland support. A maintainer said "Not yet" on 2025-09-29 and gave no estimate. An outside PR implementing the XDG GlobalShortcuts portal (tested on KDE 6.4.4 and GNOME 48.5) is still open. [discussion #10017](https://github.com/tauri-apps/tauri/discussions/10017), [global-hotkey PR #162](https://github.com/tauri-apps/global-hotkey/pull/162). The portal itself now exists on GNOME 48+ and KDE. [GNOME 48 developers](https://release.gnome.org/48/developers/). ADR 0004 already plans to call the portal directly, so this does not need a stack change.
- **Memory is the webview's, not Tauri's.** WebKit uses more memory than Chromium for the same web app, and WebView2 is roughly equal to Electron. [tauri#5889](https://github.com/tauri-apps/tauri/issues/5889). A 2026 benchmark of the same app on macOS measured Tauri 109 MB idle (36 MB main process + WebKit helpers) vs Electron 128 MB, startup 311 ms vs 273 ms. [Better Stack, updated 2026-07-20](https://betterstack.com/community/guides/scaling-nodejs/tauri-vs-electron-vs-deno-vs-electrobun/). In other words, Tauri's memory advantage is real but modest. Its large, certain advantage is bundle size.
- **Three engines to test** (WKWebView, WebView2, WebKitGTK), including with screen readers. ADR 0004 already accepts this.
- **No alternative engine on Linux yet.** `tauri-apps/cef-rs` exists (CEF bindings for Linux, macOS and Windows, actively developed) but no supported Tauri CEF runtime has been announced. [cef-rs](https://github.com/tauri-apps/cef-rs). This is the most likely future fix for WebKitGTK pain and should be watched.

**Accessibility.** WebKitGTK gained accessibility support (including in Flatpak), and Orca's keyboard shortcuts work on Wayland from GNOME 48. [GNOME accessibility update, 2025](https://discourse.gnome.org/t/an-accessibility-update/29588). On Windows and macOS, WebView2 and WKWebView expose the browser accessibility tree. Unverified: how VoiceOver behaves in a non-activating NSPanel hosting a webview. This needs a native check (it is already a cell in the compatibility checklist).

### Electron

- Best rendering consistency (one Chromium everywhere) and the most mature Wayland shortcut story: `GlobalShortcutsPortal` is **on by default**; GNOME asks for consent once, KDE binds silently, bindings persist. [Electron globalShortcut](https://www.electronjs.org/docs/latest/api/global-shortcut)
- Cost: ADR 0004 probe ~290 MiB bundle and ~448 MiB visible. Rust core reachable through N-API (napi-rs), so the core and the React UI would carry over; the Rust shell code would not.
- Raycast rejected it for a launcher: "We didn't want to bundle Chromium on macOS when we could use the system's WebKit instead", and needed deeper OS integration (hotkeys, accessibility APIs, non-focus-stealing panels). [Raycast deep dive](https://raycast.com/blog/a-technical-deep-dive-into-the-new-raycast)
- **Role for Ibis:** the fallback if WebKitGTK becomes untenable on Linux and Tauri has not shipped a CEF runtime. Even then, a Linux-only Chromium build is a narrower move than switching everything.

### Fully native per platform, Rust core via UniFFI

- Best possible quality on every criterion that users notice: instant panels, real Liquid Glass and Mica, full screen-reader semantics, system IME, at-cursor placement.
- UniFFI is mature (0.32.2, 2026-09-23). Kotlin, Swift, Python and Ruby are built in, C# via NordSecurity's generator, and Mozilla uses it "extensively" in Firefox mobile and desktop. [UniFFI](https://docs.rs/crate/uniffi/latest)
- WinUI is being modernised: at Build 2026 Microsoft dropped the "3", prioritised bugs, performance and memory, and planned a phased move to open-source development. [Dr. Windows, 2026-06-04](https://www.drwindows.de/news/build-2026-microsoft-kuendigt-weitreichende-modernisierung-von-winui-an). Raycast still judged WinUI 3 "risky" and chose WPF for its Windows shell.
- Cost: three UIs, three toolchains, three accessibility audits, three agent skill sets. Raycast, a funded company, explicitly ruled out native-only for this reason. For a volunteer-plus-agents AGPL project, this would triple UI maintenance for gains most users only feel as polish.
- **Role for Ibis:** not as the main UI. Use it narrowly where the platform requires it, for example a future iOS keyboard or share extension, or a macOS Services/AppIntents hook, all calling the same core through UniFFI.

### Hybrid native shell + webview UI (Raycast 2.0)

Raycast 2.0 uses Swift/AppKit with WKWebView on macOS and C#/.NET 8/WPF with WebView2 on Windows, one React UI, a Node backend and a Rust core for the data layer and indexer. Costs they state: "Raycast v2 uses more memory than v1" (350-450 MB vs 200-300 MB). With the window hidden, the WebView still takes 120-200 MB. "Some native behaviors (accessibility, drag and drop, IME) need explicit work". Inactive windows are torn down, so cold opens are slower. [Raycast deep dive](https://raycast.com/blog/a-technical-deep-dive-into-the-new-raycast). Users worried about lost fluidity. [MacG, 2026-08](https://www.macg.co/logiciels/2026/08/raycast-2-une-mise-jour-majeure-qui-fait-le-plein-dia-et-fache-les-puristes-310469)

**Lesson:** a commercial launcher with full native freedom converged on the same shape as Ibis (native host + web UI + Rust core). Tauri is a shared, open-source version of that host. The memory numbers also show that a hidden webview costs on the order of 100-200 MB on every stack, which is why ADR 0004's process split is the right lever if memory becomes a problem, not a toolkit change.

### Rust-native toolkits

- **Slint** (1.18.1 docs current): AccessKit-based accessibility exists, but **accessibility for text input widgets is still open** ([#2895](https://github.com/slint-ui/slint/issues/2895)), which is the picker's central control. A known performance cost of the accessibility tree on large lists was mitigated but remains open ([#3867](https://github.com/slint-ui/slint/issues/3867)). A VoiceOver navigation panic was also reported ([#6922](https://github.com/slint-ui/slint/issues/6922), status unverified). Licences are GPLv3, royalty-free or commercial, and AGPL is compatible with the GPL option (unverified for the exact combination; check before adopting). Mica and Glass would need native code underneath, so the escape-hatch work would be repeated. ADR 0004 already says to re-evaluate in 2027, which is right.
- **egui:** immediate mode, AccessKit, excellent for tools, but not a native-feeling picker. IME and complex-script quality are historically weak (unverified for 2026).
- **Iced:** "Implement accessibility support" ([#552](https://github.com/iced-rs/iced/issues/552)) is still open. No maintainer comment since June 2024; System76's COSMIC fork carries AccessKit, but it has not been merged upstream. Excluded on accessibility.
- **GPUI (Zed):** Zed 1.0 shipped 2026-04-29 on all three OSes ([Linuxiac](https://linuxiac.com/zed-code-editor-hits-1-0-with-gpu-accelerated-ui/)), but GPUI as a general toolkit has "thin documentation and a moving API", and screen-reader support exists only in community forks. One 2026 write-up reports that Zed paused GPUI work for uses outside Zed (single source, treat as unverified). [DEV, 2026-10](https://dev.to/dishant0406/gpui-by-zed-the-electron-killer-that-never-left-home-209o). Excluded.
- **Dioxus:** desktop mode is wry, the same webview as Tauri, so it brings no runtime gain and gives up the React ecosystem. Dioxus Native (Blitz) is "still very young", lacks some CSS and has known rendering bugs (0.7, 2025-09-08). [Dioxus 0.7](https://dioxuslabs.com/blog/release-070)
- **Freya, Xilem:** early or research-stage (unverified detail). Not candidates before 2028.

### Flutter

Strong for mobile reuse, and Canonical builds Ubuntu's installer with it. Desktop screen-reader quality on Linux is weak in practice: the Flutter-based Ubuntu 25.10 and 26.04-daily installer dropdowns were unreadable by Orca (Dec 2025-Jan 2026, still reported unfixed). [Ubuntu Discourse](https://discourse.ubuntu.com/t/accessibility-flutter-based-ubuntu-25-10-installer-dropdown-menus-are-not-readable-by-orca-manual-disk-partitioning/73970). Flutter's own docs list desktop screen readers only for Flutter web. [Flutter docs](https://docs.flutter.dev/ui/accessibility/assistive-technologies). It would mean Dart plus flutter_rust_bridge, and native materials would come from plugins. Not recommended.

### Avalonia / .NET MAUI

- **Avalonia** has improved: its docs now claim "Full support" for UIA, NSAccessibility and AT-SPI2. A native Wayland backend is opt-in from 12.1 and "at an early stage"; by default it runs through XWayland. [Avalonia accessibility](https://docs.avaloniaui.net/docs/app-development/accessibility), [Avalonia Linux](https://docs.avaloniaui.net/docs/platform-specific-guides/linux). ADR 0004 grouped Avalonia's .NET sibling MAUI with toolkits that have no Linux accessibility, so Avalonia deserves the fairer note that it is now viable. It would still mean a C# UI over a Rust core via FFI, with no gain over the current stack for a picker.
- **MAUI** has no Linux target. Excluded.

### Qt (QML) with cxx-qt

Mature accessibility on all three platforms, excellent text and IME, LGPL usable from AGPL. KDAB's cxx-qt gives safe Rust bindings. ADR 0004's probe found the embedded citation engine too slow in Qt's JS engine. Costs: C++/QML/CMake toolchain, smaller and older contributor pool, weaker agent support, a large bundle, and a full UI rewrite. Not recommended.

### Compose Multiplatform

Kotlin's own docs list desktop accessibility as macOS full, Windows via Java Access Bridge (off by default), **Linux "Not supported"**. [Kotlin docs](https://kotlinlang.org/docs/multiplatform/compose-desktop-accessibility.html). It also brings a JVM memory baseline. Excluded, as ADR 0004 already says.

## Cross-cutting criteria

| Criterion | What decides it | Implication |
|---|---|---|
| Show-window latency | Keeping the window alive and pre-rendered matters more than the toolkit. Raycast's teardown-on-hide makes cold opens slower. | Keep ADR 0012's hidden window. Measure shortcut-to-focused-input in **release** builds; CI debug startup (20-25 s under automation) says nothing about this. |
| Idle memory | A hidden webview costs ~100-200 MB on any stack (ADR 0004 probe, Raycast). | The lever is the ADR 0004 split: tiny engine process, picker started on demand. It costs some summon latency, so measure both. |
| Native look | Tauri 2.12 has Liquid Glass. `window-vibrancy` provides Mica. Outer corners on macOS are still open (`docs/native-appearance.md`). | Good enough. Native shells only win on details such as the corner silhouette. |
| Screen readers | Browser engines have the deepest accessibility trees. Rust-native toolkits still lack text-input accessibility. | Strongest reason to keep a web UI. |
| IME, RTL, scripts | Browser text stack | Same. A picker that searches "in any language" needs this. |
| Global shortcut + insertion | Shell-independent native code: portals, CGEvent/SendInput, AX/UIA. | Write it once in Rust (in the desktop crate or an `ibis-platform` crate), reusable by any shell. |
| Packaging, signing, updates | Tauri bundler + signed updater (ADR 0019); Homebrew/winget/Flathub planned. | Fine. Flatpak/Snap sandboxing affects every stack equally (portals). |
| Contributors + AI | React/TS + Rust are the best-covered languages in AI tools. A DSL (Slint), a moving API (GPUI) or three native stacks are worse. | Favours the current stack. |
| Long-term risk | Tauri: one organisation, but active monthly releases, commercial backers, and wry/tao are reusable. The webviews are maintained by Apple, Microsoft and WebKit. | Medium-low. Mitigated by keeping logic in the core. |
| Web reuse | React UI + core compiled to WASM (ADR 0003 already anticipates this). | Keep the core free of threads/filesystem assumptions behind traits where cheap. |
| Mobile reuse | Tauri mobile exists (2.11 multi-window), but a mobile picker is really a keyboard or share extension, which is native-only. | Keep the core UniFFI-friendly (plain data types, no Tauri types), and do not commit to Tauri mobile. |

## Citation engine placement (architecture level only)

**Problem.** Formatted citations run only inside the webview (`apps/desktop/src/format/worker.ts`). That conflicts with ADR 0003 ("logic needed by two front ends belongs in the core"): the CLI, the planned MCP server and the CAYW-compatible endpoint (roadmap 0.5) will all need formatted output, and none of them has a webview. Leaving it there would either duplicate the engine or force those front ends to open a hidden window.

**Options**

1. **Keep citeproc-js, but host it in an embedded JS engine on the Rust side** (for example QuickJS through `rquickjs`, or Boa) in a separate crate such as `ibis-format`, called by every front end. This keeps Zotero-identical output and ADR 0007's 8,002-style evaluation. QuickJS has no JIT, so setup and render will be slower than JavaScriptCore or V8. The speed impact is for report 11 to measure. A new dependency and a security boundary need an ADR.
2. **Rust CSL processor.** `hayagriva` 0.10.1 (Typst) claims support for all official CSL styles, but users report bibliography gaps, for example year-suffix display ([hayagriva#255 via Typst forum, 2025-04](https://forum.typst.app/t/why-does-hayagriva-with-this-csl-file-not-produce-year-disambiguation/3779)). `citeproc-rs` describes itself as work in progress, does not fully pass the CSL test suite, and needs nightly Rust. [citeproc-rs](https://github.com/zotero/citeproc-rs). Neither matches citeproc-js today.
3. **Status quo** (webview only). Acceptable for 0.3, but it blocks MCP and CAYW formatting.

**Recommendation.** Put a `Formatter` boundary (plain-data request and reply, which `client.ts` already approximates) behind a core-level crate before 0.5. Implement it with option 1. Keep the webview worker only as long as it is measurably faster for live preview. Re-run the existing all-styles corpus against hayagriva once a year (see tripwire T8).

## Recommendation

**Keep** Tauri 2 + React/TypeScript + Rust core. The current choice is right, for evidence-based reasons, not inertia:
- Text input, IME, RTL and screen readers are the hardest parts of a picker and the parts web engines do best.
- A commercial peer with full freedom (Raycast 2.0, 2026) chose the same shape.
- Every native gap found so far has been closed with a small safe crate without leaving the stack.
- Agents are the main contributors, and this stack is their strongest.

**Adjust now (cheap, keeps options open)**
1. **Move CSL formatting behind a core-side `Formatter` crate** (embedded JS engine + citeproc-js), shared by the desktop app, CLI, MCP server and CAYW endpoint. Needs an ADR, since it adds a dependency and a security boundary.
2. **Finish issue #9 with product budgets**, separate from CI ceilings. Measure on release builds and on real hardware for each OS: shortcut to focused input (p50/p95, warm), first result, hidden-window PSS/USS, CPU wakeups per minute while hidden. Write the numbers into `docs/architecture.md`, which already refers to them.
3. **Keep the shell swappable.** Move the library-session orchestration in `apps/desktop/src-tauri/src/library.rs` (request sequencing, retry, Zotero refresh decisions) into the core or a shared crate, because the MCP server and CAYW endpoint need the same behaviour. Keep core types free of Tauri and specta-only concerns (specta is already feature-gated, which is good). Put platform code (portal shortcuts, insertion, AX/UIA caret lookup) in a crate that does not depend on Tauri, so it would survive a shell change.
4. **Implement the Wayland GlobalShortcuts portal directly** (as ADR 0004 says) rather than waiting for `global-hotkey` PR #162. Upstream it if useful.
5. **Plan for a hidden-picker memory reduction path:** ADR 0004's split stays the first lever, before any toolkit change.

**Do not do now:** rewrite in Slint, GPUI or Iced; port to Electron; build native per-platform UIs; adopt Tauri mobile.

## Tripwires (measurable triggers to reconsider)

| # | Trigger | Measured how | Action |
|---|---|---|---|
| T1 | Warm summon (shortcut → focused, painted search field) p95 > 150 ms on any OS in a release build after optimisation | #9 harness, real hardware, 50 summons | Profile. If the webview paint is the cause, prototype a native host window for the search bar only. |
| T2 | Hidden idle memory (PSS) > 150 MiB macOS / 200 MiB Windows / 200 MiB Linux, or > 10 wakeups/min while hidden | #9 harness | Implement the ADR 0004 split first. Change toolkit only if the split cannot meet the budget **and** summon latency together. |
| T3 | WebKitGTK-specific bugs (blank window, crash, rendering) make up > 25% of Linux bug reports across two releases, or block a Linux release | Issue labels `platform:linux` + `webview` | Evaluate a Tauri CEF runtime if one exists. Otherwise ship a Linux-only Chromium build (CEF or Electron) with the same UI. |
| T4 | A screen-reader or IME check fails on a platform because of webview limitations and stays unfixable upstream for two releases | Compatibility checklist cells | Native host for that platform's picker window (Raycast model), same core. |
| T5 | Tauri health: no stable release for 6 months, or security fixes lag > 30 days | Release page, advisories | Plan migration to wry/tao directly, or to Electron. The core is unaffected. |
| T6 | Slint closes text-input accessibility (#2895) **and** passes Ibis's IME/RTL fixtures **and** can host Mica/Glass | Spike in 2027 (as ADR 0004 plans) | Prototype the picker in Slint. Switch only if T1/T2 improve by ≥ 2× with no accessibility regression. |
| T7 | Mobile becomes a goal | Roadmap decision | Native extensions (Swift/Kotlin) over the core via UniFFI, not the desktop UI. |
| T8 | A Rust CSL processor matches citeproc-js on ≥ 99.5% of Ibis's all-styles corpus, including disambiguation and locators | Annual re-run of the ADR 0007 corpus | Replace the embedded JS engine and drop the JS runtime. |

## Migration cost from where Ibis is now (for reference)

- **Core, CLI, Zotero adapter:** reusable by any option (Rust; UniFFI or N-API wrappers where needed).
- **Rust shell (~2,600 non-test lines):** the native helpers (panel, placement, native feel, X11 focus, updater logic) are reusable in any Rust-hosted shell. Electron or native UIs would rewrite the shell glue.
- **React UI (~1,100 non-test lines plus tests):** reusable in Electron, a Raycast-style hybrid and the web. Lost in Slint, Flutter, Qt, Avalonia and native UIs.
- **Native evidence and CI harnesses** (screenshot, appearance and accessibility probes) would mostly need redoing for a different toolkit. This is a hidden but large cost, since they took many iterations.

## Sources

- Tauri releases: https://v2.tauri.app/release/tauri/
- Tauri Linux graphics issues: https://v2.tauri.app/develop/debug/linux-graphics/
- Tauri Wayland shortcuts discussion: https://github.com/tauri-apps/tauri/discussions/10017
- global-hotkey Wayland PR: https://github.com/tauri-apps/global-hotkey/pull/162
- Tauri vs Electron memory discussion: https://github.com/tauri-apps/tauri/issues/5889
- Tauri/Electron/Deno/Electrobun benchmark (updated 2026-07-20): https://betterstack.com/community/guides/scaling-nodejs/tauri-vs-electron-vs-deno-vs-electrobun/
- Older Tauri/Electron app measurements (2022): https://www.levminer.com/blog/tauri-vs-electron
- HN discussion on webviews/CEF (2026): https://brianlovin.com/hn/48626137
- cef-rs: https://github.com/tauri-apps/cef-rs
- Electron global shortcuts on Wayland: https://www.electronjs.org/docs/latest/api/global-shortcut
- Raycast 2.0 architecture: https://raycast.com/blog/a-technical-deep-dive-into-the-new-raycast
- Raycast 2.0 reception: https://www.macg.co/logiciels/2026/08/raycast-2-une-mise-jour-majeure-qui-fait-le-plein-dia-et-fache-les-puristes-310469
- GNOME 48 global shortcuts: https://release.gnome.org/48/developers/
- GNOME/GTK accessibility update (2025): https://discourse.gnome.org/t/an-accessibility-update/29588
- Slint accessibility issues: https://github.com/slint-ui/slint/issues/32, https://github.com/slint-ui/slint/issues/2895, https://github.com/slint-ui/slint/issues/3867, https://github.com/slint-ui/slint/issues/6922
- Slint docs (1.18.1): https://docs.slint.dev/latest/docs/rust/slint/language/enum.AccessibleRole
- Iced accessibility issue: https://github.com/iced-rs/iced/issues/552
- Zed 1.0: https://linuxiac.com/zed-code-editor-hits-1-0-with-gpu-accelerated-ui/
- GPUI as a toolkit (2026): https://dev.to/dishant0406/gpui-by-zed-the-electron-killer-that-never-left-home-209o
- Dioxus 0.7: https://dioxuslabs.com/blog/release-070
- UniFFI: https://docs.rs/crate/uniffi/latest
- WinUI at Build 2026: https://www.drwindows.de/news/build-2026-microsoft-kuendigt-weitreichende-modernisierung-von-winui-an
- Flutter accessibility docs: https://docs.flutter.dev/ui/accessibility/assistive-technologies
- Flutter Ubuntu installer Orca report: https://discourse.ubuntu.com/t/accessibility-flutter-based-ubuntu-25-10-installer-dropdown-menus-are-not-readable-by-orca-manual-disk-partitioning/73970
- Avalonia accessibility and Linux: https://docs.avaloniaui.net/docs/app-development/accessibility, https://docs.avaloniaui.net/docs/platform-specific-guides/linux
- Compose Multiplatform accessibility: https://kotlinlang.org/docs/multiplatform/compose-desktop-accessibility.html
- hayagriva: https://docs.rs/hayagriva/ and Typst forum report https://forum.typst.app/t/why-does-hayagriva-with-this-csl-file-not-produce-year-disambiguation/3779
- citeproc-rs: https://github.com/zotero/citeproc-rs

Unverified items, flagged in the text: VoiceOver behaviour in a webview NSPanel; egui IME quality in 2026; Slint material support and licence fit; Freya/Xilem maturity; the claim that Zed paused GPUI work for outside users; QuickJS speed for citeproc-js (left to report 11).
