# Windows and Linux design guide

The Windows (WinUI 3) and Linux (GTK 4 with libadwaita) apps are the same Ibis
as the [native Mac app](macos.md), built from each system's own parts
([0066](../decisions/0066-native-shells-use-system-parts.md)). This page records
how each part of Ibis maps onto Windows 11 and GNOME. The maintainer chose
these from A/B mock-ups on 2026-11-29.

## The ten choices

1. **Windows picker:** a borderless popup on Acrylic with the system's 8 px
   corners, centred in the upper third, closed by clicking away or Escape, out
   of Alt+Tab while hidden. Not a titled window. [#2277](https://github.com/ibiscite/ibis/issues/2277)
2. **GNOME picker:** the search entry is the header bar's title widget, with
   the bird at its start and the menu and close at its end; no window title.
   [#2278](https://github.com/ibiscite/ibis/issues/2278)
3. **When Ibis is closed:** each system's own place. Windows has a
   notification-area icon whose menu matches the Mac's menu bar menu. GNOME
   lists Ibis under Background Apps through the Background portal, with no
   extension. Plasma shows a StatusNotifierItem with the same menu. [#2279](https://github.com/ibiscite/ibis/issues/2279)
4. **One Linux app:** the GTK and libadwaita app runs on every desktop and uses
   portals for the shortcut, background running, accent, appearance and file
   choosing. No second toolkit for Plasma.
5. **Settings:** a sidebar that grows into Libraries and Apps groups (one page
   per library and per app, [#2110](https://github.com/ibiscite/ibis/issues/2110)),
   with search over every option: `NavigationView` with settings cards on
   Windows, `AdwNavigationSplitView` with `AdwSidebar` on GNOME. Until then,
   General, Appearance and Library ([#2216](https://github.com/ibiscite/ibis/issues/2216)).
   The options, their words, groups and search words are declared once in
   the engine, and each app draws them with its own controls
   ([#2303](https://github.com/ibiscite/ibis/issues/2303)).
6. **Actions:** each system's own menu (`MenuFlyout`, `PopoverMenu`), opened
   with Ctrl+K and built from the engine's command table, so a new command
   reaches all three apps at once. No palette drawn by Ibis.
7. **Materials:** each system's own rule. Glass on the Mac, following the
   system's transparency setting; Acrylic for the Windows popup and Mica for
   its long-lived windows; a solid background on GNOME.
8. **When Ibis can only copy:** the main button reads Copy and one line says
   why before Enter; after copying, a line in the picker (an `InfoBar`, an
   `AdwToast`) says how to paste. No system notification. [#2280](https://github.com/ibiscite/ibis/issues/2280)
9. **Library window:** designed for all three now, with the Mac's job lists
   (This document, Reading now, Needs a fix, Suggestions) in each system's
   split view; built on Windows and Linux after picker parity.
10. **System search:** “Cite” is one engine command that each system's search
    calls: App Intents and Spotlight on the Mac, App Actions and Windows search
    once the Store package ships, the GNOME Shell search provider and KRunner.
    Launcher plugins come after.

## Linux paste, packages and shortcut help

Chosen on 2026-11-29 with the rows ([picker](picker.md#rows-by-reference-type)),
first run ([choice screens](choice-screens.md)) and updates
([0019](../decisions/0019-updates.md)), which hold on all three systems.

- **Paste on Linux:** comes before the header bar: say that Ibis copies
  ([#2280](https://github.com/ibiscite/ibis/issues/2280)), then paste, then
  [#2278](https://github.com/ibiscite/ibis/issues/2278). It uses the RemoteDesktop portal, asked once. Ibis puts the
  citation on the clipboard and sends Ctrl+V, as on the Mac and Windows; the
  desktop asks once and keeps the answer. Refused, Ibis copies and says why.
  Works on GNOME and Plasma; an input method that types the citation stays a
  later trial. [#2284](https://github.com/ibiscite/ibis/issues/2284)
- **Linux packages:** Flathub once the GTK app pastes. It updates with the
  system, and the Zotero and `.bib` folders are granted through the file
  chooser portal. [#47](https://github.com/ibiscite/ibis/issues/47)
- **Shortcut help:** each system's own way. Keys in every menu on the Mac, the
  shortcuts dialog on GNOME (Ctrl+?, `AdwShortcutsDialog`), accelerators in
  menus and tooltips on Windows. No Ibis cheat sheet; one tip at a time
  ([#1496](https://github.com/ibiscite/ibis/issues/1496)) teaches the rest.

## Parts by surface

| Surface | Windows 11 | GNOME |
| --- | --- | --- |
| Opening shortcut | `RegisterHotKey`, recorder in Settings; Alt+Space is taken by the system | GlobalShortcuts portal; the desktop shows and stores the binding |
| Results | `ListView` with the Fluent selection indicator | `GtkListView`, flat, accent-tinted selection |
| Citation details | `Flyout` from the footer | `GtkPopover` from the footer |
| Peek | `Flyout` beside the popup | `GtkPopover`, or a bottom sheet when narrow |
| Status | `InfoBar` in the picker | Status row or `AdwBanner`, `AdwToast` after a copy |

Review each app against its platform's guidelines and against the Mac with the
same invented library, in light and dark, with larger text, high contrast and
the screen reader ([0066](../decisions/0066-native-shells-use-system-parts.md)
point 7).
