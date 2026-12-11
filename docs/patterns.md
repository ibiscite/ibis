# Standard patterns

Ibis is a launcher-style helper: a background app with a global shortcut, a
small panel over the app you write in, and a write back into that app. Tools
like Spotlight, Raycast, Alfred, PowerToys Command Palette, password managers
and clipboard managers solved these problems long ago. Follow their tried
patterns instead of inventing new ones. Each row names the usual way on each
system and what Ibis does today.

| Concern | macOS 26 | Windows 11 | GNOME 50 | Ibis today |
| --- | --- | --- | --- | --- |
| Start at login | `SMAppService.mainApp`; the user can switch it off in System Settings > Login Items | Packaged: `StartupTask`; unpackaged: `HKCU\...\Run` with a launch argument so the app knows it started at login | Background portal `RequestBackground` with `autostart` | All three, on by default |
| Global shortcut | Carbon hot key or a key-equivalent monitor; the user changes it in the app | `RegisterHotKey`; refuse keys Windows owns | GlobalShortcuts portal (GNOME 48 and later): the system asks once and owns the binding | All three |
| Panel over other apps | Non-activating floating panel; Escape hides; focus returns to the previous app | Topmost tool window without a taskbar button; Escape hides | Layer-less normal window (GNOME has no layer shell); the shortcut or tray brings it back | All three |
| Write into the front app | Put text on the clipboard, send Cmd+V, put the old clipboard back; terminals get a copy | Same with `SendInput` Ctrl+V | Remote desktop portal for the key press | All three; restore is the rule |
| System search | Spotlight items and App Intents | Windows search or Command Palette extension | Search provider over D-Bus, activatable before the app runs | GNOME done; Mac and Windows on the ideas list |
| Settings | One window, sidebar of panes, controls from the system (SwiftUI `Form`) | Settings page with `SettingsCard` and `SettingsExpander` (WinUI community toolkit look) | `AdwPreferencesDialog` with pages and groups | All three, from one engine declaration |
| First run | A short welcome that asks for permissions only when needed, with a way to skip | Same | Same | Welcome on all three |
| Updates | Sparkle-style check in Settings with a channel picker | MSIX or an installer that updates itself (winget for discovery) | Distribution package or Flatpak; the app does not update itself | Mac only; Windows and Linux missing |
| Uninstall and reset | Drag to Bin plus a Reset in Settings; remove what the app added to other apps first | Settings > Apps runs the uninstaller | Package manager | Settings > Troubleshooting: Repair Ibis and Remove Ibis (takes out what Ibis added, turns off login, then hands over to the system's way); `ibis uninstall` and `ibis repair` |
| Office add-in | Task pane add-in from a manifest; ribbon buttons on Home and the tab that fits (References); sideloaded add-ins open once from Add-ins > Developer Add-ins | Same | n/a | Done; first-open help in Settings |
| Accessibility | Every control labelled, keyboard reachable, announcements for results | Same with UI Automation names | Same with AT-SPI | Partly checked |

## How to use this

- When building a feature, find its row first and follow that system's usual
  way. Only invent when no row fits, and add the row.
- When the usual way needs a permission, ask at the moment it is needed, say
  why in one sentence, and work in a reduced way when refused.
- Keep shared behaviour in the engine; a row's per-system column is the only
  code each app should need.
