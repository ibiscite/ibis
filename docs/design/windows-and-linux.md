# Windows and Linux design guide

The Windows (WinUI 3) and Linux (GTK 4 with libadwaita) apps are the same Ibis
as the [Mac app](macos.md), built from each system's own parts. This page records
the choices that are special to them. The controls for each job are in
[the native control tables](../patterns.md#native-control-tables).

## Choices

1. **Windows picker:** a borderless popup on Acrylic with the system's corners, a quarter of the way down the screen, closed by clicking away or Escape, out of Alt+Tab while hidden. Not a titled window.
2. **GNOME picker:** the search entry is the header bar's title widget, with the bird at its start and the menu and close at its end. No window title.
3. **When Ibis is closed:** each system's own place. Windows has a notification-area icon. Linux shows the same menu through a StatusNotifierItem where the desktop hosts one (Plasma, Waybar, Ubuntu's extension). Stock GNOME has no tray, so the icon is never the only way in; Ibis asks the Background portal to keep running.
4. **One Linux app:** the GTK app runs on every desktop and uses portals for the shortcut, background running, login, accent, appearance, screenshots and file choosing. No second toolkit for Plasma. ([Linux desktops](../linux-desktops.md))
5. **Settings:** `NavigationView` with settings cards on Windows, `AdwNavigationSplitView` with preference groups on GNOME. The [pages](settings.md#native-settings) are the Mac's.
6. **Commands:** one searchable list in the picker, as on the Mac, opened with Ctrl+K. The reference's own actions use the system's menu.
7. **Materials:** Acrylic for the Windows popup and Mica for its long-lived windows; a solid background on GNOME. Glass is the Mac's.
8. **When Ibis can only copy:** the main button reads Copy. After copying, a line in the picker says how to paste.
9. **Peek** is a popup beside the picker on Windows and a pane in the results area on GNOME.
10. **System search:** Windows Search, the GNOME Shell search provider and KRunner find references when the person turns it on for a library, as Spotlight does on the Mac.

## Linux paste, packages and shortcut help

- **Paste on Linux** starts off. The setting applies to the whole desktop. With paste on, Ibis checks focus on X11 or asks for keyboard permission through the Remote Desktop portal on Wayland. When it cannot paste, it copies and explains why.
- **Flathub** (planned, [#47](https://github.com/ibiscite/ibis/issues/47)): updates come with the system, and folders are granted through the file chooser portal.
- **Shortcut help** is each system's own: `AdwShortcutsDialog` on GNOME (Ctrl+?), Settings › Shortcuts on Windows, and keys in menus and tooltips. No cheat sheet drawn by Ibis.

## Parts by surface

| Surface | Windows 11 | GNOME |
| --- | --- | --- |
| Opening shortcut | `RegisterHotKey`, with a recorder in Settings; Alt+Space is taken by the system | GlobalShortcuts portal; the desktop shows and stores the binding |
| Results | `ListView` with the Fluent selection indicator | `GtkListBox`, flat, accent-tinted selection |
| Citation details | In the picker, from the citation card | In the picker, from the citation card |
| Messages | `InfoBar` in the picker | A line in the action row; `AdwToast` in normal windows |

Review each app against its platform's guidelines and against the Mac with the
same invented library, in light and dark, with larger text, high contrast and
the screen reader.
