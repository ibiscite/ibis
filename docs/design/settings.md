# Settings

## Native macOS app

Settings is a resizable native window opened from the Ibis menu, the menu bar item or ⌘,. An AppKit split view keeps search at the top of the sidebar. Its pages use grouped native controls. The Ibis menu opens the standard About window.

Settings opens on **General**, which groups the working shortcut, automatic paste and its access status, and Open at Login. **Libraries** and **Appearance** are available in the sidebar.

**Appearance** shows a live preview beneath its display controls, using the picker’s search symbol and result rows with invented references. Theme, Search field symbol, Rows and Larger text save through the daemon and update the picker. Larger text also scales the Settings search field, sidebar and grouped form together. ⌘+ and ⌘− are temporary picker zoom.

An open Peek follows the picker’s text size as it changes through Larger text or the keyboard shortcuts. It shows the venue and year when available.

**Libraries** shows the saved source and opens the file chooser as a sheet. Ibis checks that a replacement can open before saving the change. If the saved file moves, **Find** opens the chooser for a replacement. A source opened just for this session is identified separately from the saved source. Each file source includes its path so you can tell files with the same name apart. Settings reflects what the picker last confirmed for that source, including unreadable files. A successful replacement through Settings or the picker clears the previous replacement error. The source name, path and status are readable separately from the action.

Press ⌘F to search Settings by name or task. Up and Down move through matches. Return opens the page and focuses the matching control, with or without Keyboard navigation. Space changes a focused switch and starts recording on the opening shortcut. Menus and segmented choices take focus only with Keyboard navigation on, as elsewhere in macOS; with it off, the row is highlighted and search keeps the keyboard. In Libraries, Return focuses **Choose Library**, **Replace Library**, or **Find**. Space opens the chooser, and Escape returns focus to the same action. For **Paste access**, Return focuses **Open System Settings** when access is needed and the status when copying or ready to paste.

Shortcuts shows the working key for Open Ibis. Activate the button and type a new shortcut in the Settings window. Escape, Tab and leaving the recorder cancel. Ibis keeps the working shortcut until macOS has registered the replacement and the daemon has confirmed the saved choice. Use Default restores ⇧⌘Y when it is available. If the saved shortcut or default fails to register at startup, the menu reports the problem and offers Shortcuts… alongside Open Ibis.

Open at login starts Ibis in the menu bar and keeps the shortcut ready. macOS owns the choice, which starts off for new installations. Settings checks it again on return from System Settings. If macOS needs approval, the switch stays off and offers to open Login Items or remove the registration. The setting is available even when the library engine cannot start.

Pasting has a saved switch and a separate macOS permission status. With the switch off, Ibis copies. With it on, both Accessibility and the ability to post ⌘V must be available before Settings reports that Ibis can paste. The access explanation spans the card, with the Open System Settings button below it. The button requests access on demand. Ibis rechecks the grants when Settings regains focus. Return to the document and reopen Ibis to try a paste with the new permission. The shell and daemon still verify consent and the captured destination at delivery. A second switch, **Restore the clipboard after pasting**, off by default, puts back what was copied before a paste ([delivery](delivery.md)).

On macOS, Windows and GNOME, **Search field symbol** uses the same choices: **Ibis
bird**, **Magnifying glass**, and **None**. New profiles start with the Ibis
bird. If another version saved an unfamiliar symbol, the picker shows the bird
and Settings leaves the control unselected until you choose a symbol. You can
still view or change the library.
