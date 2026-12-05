# Settings

**AI & Integrations** shows the connection configured for each supported app
Ibis finds. The pane refreshes when opened and has a **Refresh** button.
Each app shows its current status, with a button when Ibis can change the
connection. A repair or replacement shows the proposed new entry before
saving it. **Copy Manual Setup** copies a local MCP server entry for other apps.

## Native macOS app

Settings is a resizable native window opened from the Ibis menu, the menu bar item or ⌘,. An AppKit split view keeps search at the top of the sidebar. Its pages use grouped native controls. The Ibis menu opens the standard About window.

Settings opens on the last pane viewed. The available panes come from the engine and depend on the system.

**Appearance** shows a live preview beneath its display controls, using the picker’s bird and result rows with invented references. Its **Picker** group holds Theme, Rows, **Text size** (Smaller, Default, Larger) and switches for showing authors, year, and journal or site in each result row. They save through the daemon and update the picker. The engine leaves hidden details out of each row’s lines on every system. Search and screen readers keep them. Larger also scales the Settings search field, sidebar and grouped form together. In the picker ⌘+, ⌘− and ⌘0 step through the same sizes and save them.

**Open Peek alongside the picker** starts off. Turn it on to see the highlighted reference’s rendered citation and bibliography entry while searching. The setting is available on macOS and Windows. On the Mac, an open Peek follows the picker's text size. The Peek command changes its visibility for the current opening.

**Open Settings File** in **Advanced** opens the settings in the app that edits JSON. The file links to a schema beside it so the editor can show settings, values and help locally. The row names unknown settings and describes unreadable files that need repair. **Reset All Settings** asks for confirmation on macOS and GTK and offers **Undo** for eight seconds after applying. The previous file goes to `settings.json.bak`. The library, writings, permissions and grants stay.

**Small surprises** in **Appearance** controls the occasional milestone note in the picker.

**Libraries** shows the saved library by name with the engine’s one status line, such as “Ready · 1,204 references” or “Can’t find this file”, and opens the file chooser as a sheet. Ibis checks that a replacement can open before saving the change. If the saved file moves, **Find** opens the chooser for a replacement. The status reflects what the picker last found for that library, including unreadable files. A successful replacement through Settings or the picker clears the previous replacement error. The source name, path and status are readable separately from the action.

Press ⌘F to search Settings by name or task. Up and Down move through matches. Return opens the page and focuses the matching control, with or without Keyboard navigation. Space changes a focused switch and starts recording on the opening shortcut. Menus and segmented choices take focus only with Keyboard navigation on, as elsewhere in macOS; with it off, the row is highlighted and search keeps the keyboard. In Libraries, Return focuses **Choose Library**, **Replace Library**, or **Find**. Space opens the chooser, and Escape returns focus to the same action. For **Paste access**, Return focuses **Open System Settings** when access is needed and the status when copying or ready to paste.

Shortcuts shows the working key for Open Ibis. Activate the button and type a new shortcut in the Settings window. Escape, Tab and leaving the recorder cancel. Ibis keeps the working shortcut until macOS has registered the replacement and the daemon has confirmed the saved choice. Use Default restores ⇧⌘Y when it is available. If the saved shortcut or default fails to register at startup, the menu reports the problem and offers Shortcuts… alongside Open Ibis.

Below it, **In the picker** lists every picker command a person may change: record a new key the same way, or Reset to the default. The engine refuses a combination the system, text editing or another Ibis key already uses, and says which. Each system has its own defaults and fixed aliases (F5 for Reload, F9 for Peek on Linux); a custom key replaces only the first. Every picker, on every system, reads its keys from the engine.

Open at login starts Ibis in the menu bar and keeps the shortcut ready. macOS owns the choice, which starts off for new installations. Settings checks it again on return from System Settings. If macOS needs approval, the switch stays off and offers to open Login Items or remove the registration. The setting is available even when the library engine cannot start.

Pasting has a saved switch and a separate macOS permission status. With the switch off, Ibis copies. With it on, both Accessibility and the ability to post ⌘V must be available before Settings reports that Ibis can paste. The access explanation spans the card, with the Open System Settings button below it. The button requests access on demand. Ibis rechecks the grants when Settings regains focus. Return to the document and reopen Ibis to try a paste with the new permission. The shell and daemon still verify consent and the captured destination at delivery. A second switch, **Restore the clipboard after pasting**, off by default, puts back what was copied before a paste ([delivery](delivery.md)).

**App delivery** in **General › Pasting** lists remembered apps on macOS and Windows. After delivering a citation from an app, choose **Paste** or **Copy Only** for that app. **Forget** removes its saved delivery choice and restores the app’s default. Paste still requires the main Pasting switch, system permission and a verified destination. Linux uses one Pasting switch for the desktop.

