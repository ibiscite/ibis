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

## Interface patterns

How each system's own apps do the everyday parts of a window. Use the named
control first; draw your own only when the system has none, and add the row.
The Mac is a reference for behaviour, not for components: each app uses its
own system's control for the same job.

### Picker (launcher panel)

Spotlight, Raycast, PowerToys Command Palette and GNOME Search agree on these.

- Search has focus the moment the panel opens; its text is slightly larger
  than body text (18 px).
- Up and Down move the selection; Return runs the primary action; Escape
  closes (or steps back out of a submenu first).
- Cmd+K / Ctrl+K opens every action for the selected row; the primary action
  is the first in that list and destructive ones are marked.
- Rows are two lines (title, then people and venue) with a fixed trailing
  column. Every row has the same height.
- The selection is the system accent as a tint: blue with each system's
  default accent, scarlet with Settings > Accent > Ibis or a grey accent.
- Hover changes colour only. Nothing changes size, weight or position on hover,
  focus or click; controls that appear on hover fade in a reserved space.
- The panel keeps a fixed size; only the list scrolls. A band that appears
  (a notice, the preview) never squeezes the list below three rows.

### Feedback

| Message | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Something just happened ("Copied") | Small HUD pill near the top, 3 s | Inside the picker: a line in the action row; picker put away: an app notification | Normal window: `AdwToast`; the small picker: a line in the action row; picker put away: a notification |
| An ongoing state ("Zotero is closed") | Inline banner in the window | `InfoBar` (Informational or Warning), not closable while true | `AdwBanner` at the top of the content |
| A change with Undo | Receipt row with Undo, and Edit > Undo | Success `InfoBar` with an Undo button | Success-tinted row with Undo; `AdwToast` with Undo for quick edits |
| An error that stops the task | Sheet alert | `ContentDialog` | `AdwAlertDialog` |
| A one-time tip | Popover (TipKit look) | `TeachingTip`, rarely, a few words | `GtkPopover` |

- A message never covers what the person is working on. In a small panel it
  takes a reserved band, not an overlay.
- A receipt never outlives its panel: a put-away panel shows no old toast when
  it reopens.
- Screen readers hear every message once (NSAccessibility announcement, UIA
  `LiveSetting`, GTK `announce`).

### Settings

| Part | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Window | Sidebar of panes, SwiftUI `Form` (grouped) | `NavigationView` left, a page of `SettingsCard`s, width held near 1000 px | `AdwPreferencesDialog` or a split view of `AdwPreferencesPage`s |
| A group | `Section` with a header | BodyStrong header over cards | `AdwPreferencesGroup` |
| A switch, choice or button | Trailing `Toggle`, `Picker`, button | `SettingsCard` with the control at the end | `AdwSwitchRow`, `AdwComboRow`, `AdwActionRow` with a suffix |
| More options (closed) | `DisclosureGroup` at the page foot | `SettingsExpander`, one level only | `AdwExpanderRow` at the page foot |
| A page per thing (a library, an app) | Navigation link row | Clickable `SettingsCard` with a chevron | `AdwActionRow` with a chevron, pushes a subpage |
| Save | Changes apply at once; no Save or Cancel | Same | Same |
| Search | Search field in the sidebar | `AutoSuggestBox` at the top | `AdwPreferencesDialog` search |

### Windows and sizes

- Smallest clickable thing: the system's standard control (macOS 28 pt
  regular, Windows 32 px, GNOME 34 px). Icon-only buttons keep that size too.
- Button order in dialogs: macOS and GNOME put the default button last (right);
  Windows `ContentDialog` puts the primary button first (left) and Close last.
- Materials: macOS Liquid Glass for the panel; Windows Mica for windows and
  Acrylic for the transient picker and flyouts; GNOME plain libadwaita surfaces.
- Empty states: `ContentUnavailableView` / centred title, line and one button
  / `AdwStatusPage`.
- Keys: Cmd on the Mac, Ctrl elsewhere. Settings is Cmd+, / Ctrl+,. Help is
  Cmd+? / F1 / Ctrl+?.

### Status icon

| macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- |
| `MenuBarExtra` with a monochrome template image | Notification-area icon; left click opens the picker, right click shows the menu | No tray in stock GNOME; Ubuntu ships the AppIndicator extension, so the icon is a bonus, never the only way in |

### Small touches from other pickers

Easy wins taken from Raycast, Alfred, PowerToys and Spotlight. Tips and
surprises stay optional (Settings > Show Tips, Small Surprises), never block
typing and never slow the picker.

In Ibis now:

- Recent references on an empty search ("Cited here recently", "Recently
  added"), as Raycast and Spotlight show recents.
- Command+1 to 9 / Alt+1 to 9 deliver a visible row (Alfred); holding the
  modifier for half a second shows the numbers (Raycast). On Windows and GNOME
  the keycaps cover the year, so the row does not move.
- One actions list for the selected row on Cmd+K / Ctrl+K and `>` (Raycast).
- Peek beside the picker (Quick Look); reopen the last citation with Cmd+E /
  Ctrl+E (Alfred's "previous").
- A daily tip, shortcut tips after a few uses, milestones and bird facts.

Next, in order (each small, all three systems):

1. While the modifier is held, the action row's buttons show their keys too:
   Windows through `AccessKey` KeyTips, GNOME through mnemonics, the Mac's
   keycaps as now.
2. Search syntax becomes a token in the field once typed (`a:Vale` turns into
   an "Author: Vale" chip), as Spotlight and Mail show search tokens.
3. Pin a reference to the top of the empty picker (Raycast favourites).
4. A quiet bird fact when someone searches "ibis" (Small Surprises only).

Sources: [GNOME HIG toasts](https://developer.gnome.org/hig/patterns/feedback/toasts.html),
[WinUI InfoBar](https://learn.microsoft.com/windows/apps/design/controls/infobar),
[WinUI teaching tip](https://learn.microsoft.com/windows/apps/design/controls/dialogs-and-flyouts/teaching-tip),
[Windows app settings guidelines](https://learn.microsoft.com/windows/apps/design/app-settings/guidelines-for-app-settings),
[SettingsCard](https://learn.microsoft.com/dotnet/communitytoolkit/windows/settingscontrols/settingscard),
[Raycast action panel](https://manual.raycast.com/action-panel),
[PowerToys Command Palette](https://learn.microsoft.com/windows/powertoys/command-palette/overview).

## How to use this

- When building a feature, find its row first and follow that system's usual
  way. Only invent when no row fits, and add the row.
- When the usual way needs a permission, ask at the moment it is needed, say
  why in one sentence, and work in a reduced way when refused.
- Keep shared behaviour in the engine; a row's per-system column is the only
  code each app should need.
