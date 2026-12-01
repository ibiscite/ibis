# Settings

## Native macOS app

Settings is a resizable native window opened from the Ibis menu, the menu bar item or ⌘,. An AppKit split view keeps search at the top of the sidebar. Its pages use grouped native controls. The Ibis menu opens the standard About window.

Settings opens on **General**, which groups the working shortcut, automatic paste and its access status, and Open at Login. **Libraries** and **Appearance** are available in the sidebar.

**Appearance** shows a live preview beneath its display controls, using the picker’s search symbol and result rows with invented references. Theme, Search field symbol, Rows and Larger text save through the daemon and update the picker. Larger text also scales the Settings search field, sidebar and grouped form together. ⌘+ and ⌘− are temporary picker zoom.

An open Peek follows the picker’s text size as it changes through Larger text or the keyboard shortcuts. It shows the venue and year when available.

**Libraries** shows the saved source and opens the file chooser as a sheet. Ibis checks that a replacement can open before saving the change. If the saved file moves, **Find** opens the chooser for a replacement. A source opened just for this session is identified separately from the saved source. Each file source includes its path so you can tell files with the same name apart. Settings reflects what the picker last confirmed for that source, including unreadable files. A successful replacement through Settings or the picker clears the previous replacement error. The source name, path and status are readable separately from the action.

Press ⌘F to search Settings by name or task. Up and Down move through matches. Return opens the page and focuses the matching control. Space changes a focused switch. In Libraries, Return focuses **Choose Library**, **Replace Library**, or **Find**. Space opens the chooser, and Escape returns focus to the same action. For **Paste access**, Return focuses **Open System Settings** when access is needed and the status when copying or ready to paste.

Shortcuts shows the working key for Open Ibis. Activate the button and type a new shortcut in the Settings window. Escape, Tab and leaving the recorder cancel. Ibis keeps the working shortcut until macOS has registered the replacement and the daemon has confirmed the saved choice. Use Default restores ⇧⌘Y when it is available. If the saved shortcut or default fails to register at startup, the menu reports the problem and offers Shortcuts… alongside Open Ibis.

Open at login starts Ibis in the menu bar and keeps the shortcut ready. macOS owns the choice, which starts off for new installations. Settings checks it again on return from System Settings. If macOS needs approval, the switch stays off and offers to open Login Items or remove the registration. The setting is available even when the library engine cannot start.

Pasting has a saved switch and a separate macOS permission status. With the switch off, Ibis copies. With it on, both Accessibility and the ability to post ⌘V must be available before Settings reports that Ibis can paste. The access explanation spans the card, with the Open System Settings button below it. The button requests access on demand. Ibis rechecks the grants when Settings regains focus. Return to the document and reopen Ibis to try a paste with the new permission. The shell and daemon still verify consent and the captured destination at delivery.

On macOS, Windows and GNOME, **Search field symbol** uses the same choices: **Ibis
bird**, **Magnifying glass**, and **None**. New profiles start with the Ibis
bird. If another version saved an unfamiliar symbol, the picker shows the bird
and Settings leaves the control unselected until you choose a symbol. You can
still view or change the library.

## Web settings

[C18] Its own window (in the Dock and Alt+Tab while open), opened with **Settings…** (⌘,) from More, the menu bar or tray. A sidebar of pages runs under the window buttons, as in System Settings. Every change applies at once and reaches an open picker.

- **Window**: 920 × 560 by default, minimum 800 × 400, each limited to the screen's work area less a margin, so a small or scaled screen (1440 × 900 at `GDK_SCALE=2` is 720 × 450) never puts a control off it. A two-column shell with a reserved `--titlebar-height` (macOS only, where the window buttons sit over the content); the sidebar background runs full height. Nothing slides behind the title bar; only the page and the sidebar list scroll.
- **Display choice** (#1770): choose Settings’ target display and origin before creating the window, so its first logical size uses that display’s DPI. On Windows, use the nearest visible origin that resolves uniquely to that display; logical rectangles can overlap at mixed scales. If an earlier display completely shadows it in logical coordinates, the current Tauri builder cannot select it reliably; retain the fitted target centre as best effort. That case still needs a creation API accepting a physical position.
- **Pages** (in this order): **General** (opening shortcut, Open at Login, Where Ibis opens, pasting, and an **Advanced** group with Open settings file), **Appearance** (one live picture, then Appearance, Accent, Rows, Window size and Text size), **Libraries**, **Citations** (your format per kind, key formats first and both always shown, remembered apps with Forget, projects only when any exist, and Recent citations), **AI Apps** (Command line, Apps on this computer, then Attachment text), **Shortcuts**, then after a gap **Advanced** and **About Ibis**. A page with no built controls stays out of the sidebar.
- **Only built settings appear**: no disabled promises or "Coming soon" rows, and nothing unbuilt in the search index.
- `settings/rows` (moving into the engine for every app, [#2303](https://github.com/ibiscite/ibis/issues/2303)) declares each generated preference exactly once (page, group, order, label, help, control, default and search words); a default is the engine's own (`settings::DEFAULTS` or the choice's `Default`, generated as `DEFAULT_PREFERENCES`), never retyped, and the file names only choices that differ from it; help is part of the declaration's type, so a row cannot be declared without its line; `SettingRows` renders its row and reset. Native settings supply their saved state through the same renderer. Search and backup previews use the same names and choices. Unrecognised saved fields appear read-only in General.
- **Groups and rows** [D17]: `ui/Layout` sections of `Group` cards (`--r-large`, `--surface-grouped`) of `Row`s: a label, an optional description, one control at the end. A card's children are rows; words about a row (a path, why it failed, a shortcut's echo) are the row's own `note`, `problem` and `echo`, and the card draws a divider above every row but its first. A page's parts are `--section-gap` apart, owned by the page alone, as a sheet's are. Cards keep their natural height; rows grow with text; controls move below a label that does not fit. No page opens with more than eight rows; rarer rows go behind **Details…**, a disclosure row in its own card whose chevron turns down while its rows show; it takes rows, never a section of its own. Every group but a page's first lone row has a title (General: **Behaviour**, **Pasting**); the **Details…** toggle and its expanded content share one card.
- A setting that differs from its default shows **Use Default** (`reset`, ↺) with Undo
  right before its control, as macOS places it [C24]. Only that row shows it: a
  setting at its default has nothing to undo. Every setting that can reset keeps
  that room at its default too, so its control never moves when ↺ appears and
  every control still ends on the card's one trailing edge; a row that cannot
  reset (an action, the desktop's own shortcut) keeps none. Search finds every
  resettable setting by "reset" or "default". Restoring a default never opts into background network use. Settings and `settings.json` show the
  same saved choices. A valid file edit applies live, retires an older Undo
  and updates open controls; a problem stays visible and refuses saves until
  repaired.
- **Search** (decision 0047) heads the sidebar; ⌘F / Ctrl+F focuses it. It uses the palette’s folded, every-word matching over rendered row definitions and localized synonyms ("dark mode", "startup"); results replace the page list, grouped by page. ↑↓ move and Enter or a click opens the page and any containing **Details…**, scrolls only the page, briefly fades the shared highlight fill and focuses the control. Esc clears, then leaves search. No match says **No settings match ‘…’** with the query. "ibis" or "thoth" opens About.
- A page opens at its top with a `--type-display-*` heading that stays put while the page scrolls under it, as System Settings keeps its title in the toolbar; a hairline appears under it once anything has scrolled beneath. Clicking the current page in the sidebar returns it to the top.
- **Appearance** is one group: **one live picture** of the picker at the top, inset on the rows’ edge and scaled by `--preview-live` within the card width, showing the window’s top (`--preview-live-crop`: the search band and first rows) so every choice under it stays in view in a 560 px window (`ui/PictureChoice`’s preview); for System it is two pictures side by side, light and dark, so no edge between them crosses any words, answering "what will this look like?" for every choice under it, then one plain control per row: Appearance (System, Light, Dark as three small thumbnails, System split diagonally; Ibis keeps its own choice), Accent, Rows, Window size and Text size as segmented controls. The picture takes the chosen window's shape, rows and theme.
- **Previews** (`settings/PickerPicture`, `ui/PictureChoice`): a preview is the real picker at one window shape, scaled (`--preview-window`), so every picture on the page reads alike; a picture choice inside a card draws the picture and its ring, never a second box.
- **Title bar**: only macOS draws its window buttons over Settings, so only there does the sidebar leave `--titlebar-height` above its search field; elsewhere it keeps `--inset`.
- **Accent**: a segmented choice of **Follow the Mac** (the default) and **Ibis scarlet**. No other hues, free colour picker, custom fonts, themes or CSS.
- A setting whose saved value is not known yet shows no value at all (a switch's empty track, a choice with nothing chosen, the row busy), never a default that then flips by itself. A settings file Ibis cannot read is said once, at the top of every page, through `ui/Status` in its warning tone, with its one recovery, **Open**. It is the picker's engine Problem; the catalogue's `.settings` attribute explains that an invalid `settings.json` keeps the last good settings. The **Open settings file** row also labels its button **Open**. Remembered apps are named at display time by the picker's native resolver (the installed Mac bundle's display name, then the destination table, then the ID); settings store only the app ID and format. A failed save shows an alert and restores the saved choice; queued choices finish saving (at most two seconds) before the window closes. Its **Use Default** is named with its setting for assistive technology and says "Use Default" on hover; a confirmed reset offers eight-second Undo [D16]. File choices have no default. Automatic update checks reset to off; window-size Undo preserves Custom dimensions with a native revision ticket.

**Shortcuts.** Settings › Shortcuts has a search field, then grouped cards in one order (`SHORTCUT_GROUPS`: Open Ibis, While searching, In the citation, Your library, Anywhere in Ibis, In a menu); the keys sheet shows the same groups, named the same, in the same order, less In a menu, which every menu shares. Open Ibis holds one row, "From any app", with the opening shortcut. Only the opening-shortcut recorder edits a key; fixed keys are plain secondary text at body size, as menus write key equivalents, in full ink under Increase Contrast. Group headings scroll with their cards, never sticking over a card's edge. Keys and the "or" between them share one baseline with equal gaps. General and Shortcuts share `ui/ShortcutSetting`. The Keyboard Shortcuts sheet (⌘/) uses `ui/Sheet` and the shared window frame [C13]. Its body has two equal columns of groups, folding to one when they no longer fit; Back or Esc returns to the picker.

- The recorder shows the shortcut in system notation; clicking says **Type a shortcut…**; Esc, Tab or leaving cancels.
- A shortcut needs Control, Option or Command; **⌘ + one key is refused**, as are picker commands and, on Windows, Ctrl+Alt with a printable key (AltGr). Refusals name the owner and keep the working shortcut.
- **Use Default** appears only for a different shortcut. On Wayland the desktop owns the shortcut: show its trigger text verbatim or **Not assigned**, with **Change…** where the portal supports it.

**Permissions.** A guide in Settings › General › Pasting says why in one sentence, names the system's list in its current words, shows a picture of the switch, opens the pane with one button, notices the change by itself and confirms in words. Mac auto-paste needs PostEvent and Accessibility; Settings says allowed only after both read back. The Ibis icon beside **Open System Settings** can be dragged into the list ("If Ibis is not in the list, drag it there."). Granting never replays a paste: return to the document, open Ibis again and press Enter.

**Citations › Cite from your editor.** A switch, off by default. On, it shows the address to paste into the editor's Cite as You Write URL setting, with **Copy Address**, and says who can use it: editors on this computer, never web pages. While an editor waits, the picker's notices say "Citing for your editor in Pandoc" and the preview is in that format; Enter sends it, Esc answers with nothing. The format palette, paste and the app question step aside for that one citation.

**General.** **Open at Login** is off until turned on and read from the system, never `settings.json`. **Where Ibis opens** offers Centre (the default) and the four corners in one pop-up; a deliberate move remains remembered for that display. **Language** offers Same as the system (the default), English, Deutsch and العربية, each by its own name; it applies the next time Ibis opens and never changes a citation’s language ([0058](../decisions/0058-interface-language.md)). **Bird facts and milestones** closes the same card. **Show in menu bar** is on by default; while it is off, opening Ibis from Applications opens Settings. The menu bar icon is a one-colour bird from `brand/` opening a native menu (decision 0050): **Open Ibis** with the global shortcut as its key equivalent (the actual key on the active layout; a character Tauri cannot represent stays in the label); a separator; a **Library** heading, the library name · reference count (**No library yet** before choosing), then inline checked choices for Zotero when detected or in use and up to five recent files from this run by filename, newest first, then **Choose File…**; a separator; **Settings…**, **Check for Updates…**, **Help**; a separator; **Quit Ibis** (the nightly names itself). Checks follow the library actually open, including while another choice opens or fails. A failed library names the problem in one plain sentence and puts its one fix directly underneath: updates for a newer Zotero database, Choose File for a missing file, Try Again for a failed refresh, or **Fix in Ibis…** for Zotero profile, sharing and group choices in the picker. Move an existing action instead of repeating it. Reading warnings offer **Fix 1 Problem…** or **Fix N Problems…**, opening the searched source for editing. Files are watched, so there is no Reload Library item. Automatic checks and Open at Login live only in Settings. Help groups Keyboard Shortcuts (Settings › Shortcuts), What’s New (release notes), a separator, Report a Problem…, Suggest an Idea…, a separator, Reset Window Position, a separator, and the full build, which copies on click. Native items update in place; only changed choices or action order require insertion/removal. The Mac button’s accessibility title speaks the same library status: **Ibis, reading thesis.bib**, **Ibis, ready**, **Ibis, no library yet**, or the library’s problem. Windows uses the tray tooltip for this state; Linux’s tray API has no tooltip support. On macOS, text dropped on the bird opens the picker and searches for it, using the same single-line, 200-character limit as Search with Ibis. A supported library-file drop keeps opening that file. The bird raises its head only over an accepted drop and restores its reading or resting pose on exit or drop; unsupported files (including PDFs), malformed file URLs and empty text change nothing and never search for a file path. These are event-driven updates, with no hidden polling. On Windows left-click opens the picker and right-click opens the menu; AppIndicator on Linux may open the menu on either click, with Open Ibis first. There is no ⌥ alternate or subtitle in the menu. **Copy Again** waits for the engine’s citation sessions (decision 0052).

**The ibis command.** In Settings › AI Apps › Command line, macOS and Linux offer
**Install the ibis command** once as a persistent row (its button says **Install**), without repeated prompts. It creates a
per-user `~/.local/bin/ibis` symlink to the bundled command; AppImage uses an
owned copy there so the command survives unmounting. Linux packages register
nothing on PATH as root. Windows installers add the command to the user's PATH.
Foreign commands are preserved. The row shows not installed, the installed
version matching this app, a different installed version, or the location of
another `ibis` (version unavailable). **Remove Command** removes only Ibis-owned
artifacts. If `~/.local/bin` is absent from PATH on macOS or Linux, show the exact
shell-profile line with **Copy**; no elevation or profile editing. Refresh only on a visit or
window focus, never while hidden. All controls use `ui/Layout` and `ui/Button`.

**AI Apps.** Settings and `ibis agents setup|status|remove` share the engine
and saved app settings (decision 0055, maintainer direction 2026-11-15).
**Command line** comes first, then **Apps on this computer**: every supported AI app, found ones first.
Rows offer **Connect**, **Disconnect**, **Repair** for stale paths or **Replace…**
for different entries. Replace shows the before/after Note; pressing it confirms
without another dialog. The shown entry and proposed command are fingerprinted
so changed settings require review. Blocked files show why; plugins explain the
existing connection; apps configured in their own window show steps.

Failed changes keep the list. If a client removes an entry before adding its
replacement fails, recovery text appears under that app only, never in logs.
Action names include the app for accessibility. Apps needing `ibis` on PATH
point to Command line in a note under their row. One Note explains preserved settings, private numbered
backups and the shared terminal behavior. The engine rechecks changes and uses
`ibis_os::atomic_file` for writes. Desktop discovery includes installer PATH
locations and `~/.local/bin`; full paths name the CLI, never the desktop or a
temporary mount/translocation. Without a durable CLI, full-path apps say
**Install the ibis command first**. Visit, visible focus and successful command
changes refresh the list. A shared Settings request hook rejects late reads
and completions after closing; refreshes during an AI app change wait for it.
Search finds agents, MCP, app names and command line.

**Attachment text.** After AI Apps, one switch per open library says **Let AI
apps read attachment text**, with its display name. It is off by default:
The help beside it says this covers connected AI apps, which receive text
with page numbers, never files; a terminal running `ibis` needs no opt-in. No library shows **No library is open.** The app and CLI share the
device-only `attachment_text` setting, applied to the running MCP gate. Only
complete IDs previously listed and still open can change. Failed saves restore
the saved choice; late saves cannot undo newer choices. Search finds attachment,
full text and PDF.

One further switch, **Allow attachment text outside the library’s folder**, controls the device-only `attachment_text_outside_library` permission for both CLI and MCP; it is off by default, including when no library is open.

**Proposed changes** follows Attachment text. One row names the proposing
app, target library (never its path), summary and time, with the engine's
before/after text in a Note in code. **Apply** is the confirmation, without a
second dialog; nothing in a library changes before that press. The row keeps
the result: **Applied; backup kept as NAME**, or the engine's refusal sentence.
**Reject** removes a waiting proposal. After all proposal rows, each app with
two or more waiting proposals has one row, **App · N proposals**, with one
**Reject All** button. It rejects that app’s pending proposals across libraries,
preserving applied receipts; applied rows do not count toward the threshold.
Proposal rows keep only **Apply** and **Reject** in their control area
(maintainer direction 2026-11-16). Only `.bib` libraries take proposals
(maintainer direction 2026-11-15). An empty group has one row,
**No proposed changes**. Refresh on a visit, visible window focus or
visibility change, without letting late reads replace newer decisions or erase
an Apply receipt. Search finds the group by proposals, changes and add reference.

**Another computer.** Settings › General’s **Details…** holds, as rows in its card, **Back up settings** (Back Up…, a save dialog that starts in iCloud Drive on macOS, OneDrive on Windows, otherwise Documents) and **Restore settings** (Restore…). A chosen backup is checked whole, then the row lists every change as "Setting: before → after" with notes (a bibliography not on this computer, a shortcut kept for this system), **Cancel** and the primary **Restore and Restart**. Nothing changes before that button; a bibliography shows by its file name only. Refusals say why in one line and change nothing ([moving to a new computer](../moving-to-a-new-computer.md)).

**About**. One centred column, as System Settings' About: the actual app icon, the name, a **Version x** button that copies it, drawn as a button (a secondary plate), since quiet words read as a label (⌥ shows and copies the full build), **Check for Updates** under the version, as Mac apps place it, with its result under it, then the mission line and the line on the name, which keeps the room of two lines so a new fact never moves the page. Under it, the Updates group (one row: the automatic-checks switch) is the same card as every page, and the links and the free-software note are centred at the foot. The mission line is the hero's lead, in the text colour; the line on the name is secondary. The icon is the page's only bird. It fits 920 × 560 without scrolling. **Check for Updates…** in the tray and menu bar checks at once and leaves Settings closed: an update found is the offer (install now or later); otherwise one native prompt says Ibis has the newest version, could not check, is already checking, or does not update itself. Automatic update offers never show or focus the picker; they wait for empty, idle input, and **Later** is the default for every key (decision 0019).
