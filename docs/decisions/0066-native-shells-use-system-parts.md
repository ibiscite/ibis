# 0066 Native shells use the system's own parts

**Decided** 2026-11-28 after testing the native Mac draft (#2063). Use
platform controls and materials throughout the app, and review the result
as a whole. This refines the shell part of
[0065](0065-one-warm-engine-thin-shells.md).

## Why

- The first native picker was AppKit drawn by hand: frames computed in
  points, custom buttons, capsules, rules, tokens and selection fills, PDF
  copies of the web icons, a scarlet accent and a 70% tint over the glass.
  It rebuilt the web view's imitation one level down, so it inherited the
  same drift.
- Spotlight and System Settings feel native because their parts are the
  system's: the window material, text, symbols, menus, popovers, focus and
  accent all come from the OS, and the app only decides layout and content.
- Every system has one first-party toolkit that owns those parts: SwiftUI and
  AppKit on macOS, WinUI 3 (Windows App SDK) on Windows, GTK 4 with
  libadwaita on GNOME. Cross-platform toolkits that draw their own controls
  (Flutter, Slint, Qt Quick, a web view) reproduce the same imitation problem.

## The decision

1. **A shell is layout over system parts.** It uses the platform's controls,
   materials, symbols, menus, popovers, focus rings, selection colours and
   accent at their own metrics. It draws nothing the system already draws.
   The only custom shapes are the ones the platform has no part for (the
   citation token, the results selection row), and they take their colours
   from the system's semantic roles.
2. **macOS: SwiftUI first, AppKit where SwiftUI has no part.** SwiftUI owns
   the picker's content and Settings (`Form` with the grouped style, sidebar
   lists, `Toggle`, `Picker`, buttons, popovers). AppKit owns the
   non-activating `NSPanel`, its glass (`NSGlassEffectView` on macOS 26,
   `NSVisualEffectView` before), native `NSMenu` pop-ups, text fields that
   need exact focus and caret control, the hot key and the menu bar item.
   Icons are SF Symbols; the bird and the beak stay the brand's.
3. **The engine owns everything a second shell would otherwise copy.** State
   projections, words (the Fluent catalogue, generated per language), status
   and fixes already come from the engine. The command table (names, groups,
   search words, enablement) moves there next, with key bindings declared per
   system, so a Windows or Linux shell renders the same commands.
   **The picker session is the engine's** (the maintainer, 2026-11-28, after
   the first native build kept its own copy of the citation and raced the
   engine): one session per picker connection owns the query, the results,
   the highlighted row, the references added with their pages, prefixes,
   suffixes and forms, the format and the preview. A shell sends intents
   (type, move, add, remove, reorder, edit details, choose a format, undo,
   deliver) and draws the state each reply carries. It keeps only what is its
   own: windows, focus, hover and keys.
4. **Native on every system: Mac, then Windows, then Linux** (the
   maintainer, 2026-11-28). Windows follows Mac parity in WinUI 3 (C#, Mica
   and Fluent controls, a Store MSIX); Linux follows Windows in GTK 4 with
   libadwaita (gtk4-rs). Each is a thin client of `ibisd` with the contract
   generated for its language. [0065](0065-one-warm-engine-thin-shells.md)
   defines the performance baseline and the
   [Tauri maintenance and native cutover policy](0065-one-warm-engine-thin-shells.md#tauri-maintenance-and-native-cutover).
5. **macOS 26 and later** (the maintainer, 2026-12-02, narrowing the
   support window before the beta in [0074](0074-latest-os-first.md); it was
   macOS 15 from 2026-11-28): one app for every supported Mac, on Liquid
   Glass. An API newer than 26 goes through a shared part with an
   availability check (`SystemGlass`). No Tauri build is kept for older Macs.
6. **The app is called Ibis.** The native Mac Nightly uses the
   `com.ibiscite.ibis.native` bundle ID and a separate settings profile, so it
   can run alongside the numbered preview.

7. **The same Ibis, built with each system's parts** (the maintainer,
   2026-11-29). Keep the visual hierarchy, labels and workflow familiar across
   systems. In the picker, the Ibis bird and search come first, results keep
   the same title and metadata priorities, and the selected citation preview
   and primary action follow. Typing, selection, delivery and dismissal have
   the same outcomes, using each system's key conventions. Let native controls
   determine metrics, typography, materials, focus and window chrome. Judge
   each app against its platform's guidelines and compare the same picker
   states side by side with the same sample library. Check that the hierarchy
   and actions hold in light and dark, with larger text, high contrast and the
   native screen reader. Use the system integrations that help people cite,
   and measure each shell against the performance baseline linked in point 4.
8. **The platform's own guidelines are the authority** (the maintainer,
   2026-12-03). Apple's Human Interface Guidelines decide the Mac app and
   Microsoft's Windows app design guidance (Fluent, WinUI) decide the Windows
   app. When a guideline recommends a pattern, control or behaviour, use it.
   Never tune hard-coded sizes, colours or timings to imitate a look: fix the
   structure so the system part does the work. Features stay at full parity
   and the design stays the same concept on each system; elegance comes from
   doing it each platform's way.

## Consequences

- The Mac shell's custom drawing, the picker PDF icon set and the scarlet
  accent are deleted. The accent is the person's system accent.
- Design review on the Mac is the running app, not the web playground; the
  playground stays for the Tauri shell.
- [macOS design guide](../design/macos.md) records the native recipe.

## The Mac app's parts

The maintainer, 2026-12-03, after a review of every native Mac screen against
Apple's guidelines. Each is built as its own change; until then the app may
still show the old part.

- **Shortcuts live in menus.** The footer and notices draw no key caps. The
  delivery action is the window's default button, so Return is implied; every
  other command's key appears in its menu and in the control's help tag.
- **Settings is Apple's standard `Settings` scene**: a toolbar of tabs, each a
  grouped `Form`. It moves to a sidebar once Settings has a page per library.
- **Text uses the system text styles and semantic colours.** No custom type
  scale, no 12 pt floor and no hand-mixed inks.
- **Materials:** glass for the search field and the footer, a standard
  material under the results. The exact material is chosen from a capture over
  a real wallpaper and a document window, not the review harness's gradient.
- **Search icon:** the bird (the default), the magnifier or none. The icon is
  placed by layout against the search text, never by offsets tuned to one size.
- **Keys follow Mac conventions on every system.** The engine's command table
  binds them, so the Windows and Linux pickers change with the Mac: Start
  Over has no key and lives in Actions; nothing binds ⌘⌫ or ⌃⌫; ⌘I opens
  details and ⌘O chooses a library; Tab moves focus and ⇧↩ or the command's
  menu key adds a reference; Redo joins Undo; engine words never spell a key.

The Tauri-specific rules ended with [the removal of the app](https://github.com/ibiscite/ibis/issues/2510).
