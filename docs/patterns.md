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
| Write into the front app | Put text on the clipboard and send Cmd+V; terminals get a copy | Put text on the clipboard and send Ctrl+V with `SendInput` | Put text on the clipboard and send the key press through the remote desktop portal | On Mac, the restore option applies to Paste when Ibis safely captured the prior contents and still owns the clipboard |
| System search | Spotlight items and App Intents | Windows search or Command Palette extension | Search provider over D-Bus, activatable before the app runs | GNOME done; Mac and Windows on the ideas list |
| Settings | One window, sidebar of panes, controls from the system (SwiftUI `Form`) | Settings page with `SettingsCard` and `SettingsExpander` (WinUI community toolkit look) | `AdwPreferencesDialog` with pages and groups | All three, from one engine declaration |
| First run | Welcome: seven pages in three parts (Set up, Practice, Make it yours), two columns, one fixed size that fits 1280x720 at any scale, never scrolls; only Practice can be skipped | Same | Same | Welcome on all three |
| Updates | Sparkle-style check in Settings with a channel picker | MSIX or an installer that updates itself (winget for discovery) | Distribution package or Flatpak; the app does not update itself | Mac (Sparkle); Windows and GNOME: Ibis checks GitHub and says when a version is out; Windows swaps in the checked files and relaunches, GNOME hands the checked `.deb` to App Center or Software |
| Uninstall and reset | Drag to Bin plus a Reset in Settings; remove what the app added to other apps first | Settings > Apps runs the uninstaller | Package manager | Settings > Troubleshooting: Repair Ibis and Remove Ibis (takes out what Ibis added, turns off login, then hands over to the system's way); `ibis uninstall` and `ibis repair` |
| Office add-in | Task pane add-in from a manifest; ribbon buttons on Home and the tab that fits (References); sideloaded add-ins open once from Add-ins > Developer Add-ins | Same | n/a | Done; first-open help in Settings |
| Accessibility | Every control labelled, keyboard reachable, announcements for results | Same with UI Automation names | Same with AT-SPI | Partly checked |
| Help and feedback | Help menu; a menu bar app also puts Help in its status menu | A Help submenu in the notification-area menu | A Help submenu in the tray menu; Keyboard Shortcuts on Ctrl+? and About in the app | All three from one engine list (`declaration::help`); Report a Problem and Suggest an Idea open the public issue form with the version and system filled in, also from `ibis feedback` |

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
- The picker has at most one accented button, exactly the action Return runs.
  Every shell reads `PickerScreen.enter_action` from the engine. Only `Deliver`
  shows and accents Paste or Copy in the footer. `Recovery` accents the empty
  card's primary button. `ConfirmAddition` accents Save in the addition review.
  All other card buttons, including Cancel, stay secondary. `RunPalette` runs
  the highlighted row without an accented button. With no Return action,
  no button is accented.
- Cmd+K / Ctrl+K opens Commands, every command for the selected row; the
  primary one is first and destructive ones are marked.
- Rows are two lines (title, then people and venue) with a fixed trailing
  column. Every row has the same height.
- The selection is the system accent as a tint: blue with each system's
  default accent, scarlet with Settings > Accent > Ibis or a grey accent.
- Hover changes colour only. Nothing changes size, weight or position on hover,
  focus or click; controls that appear on hover fade in a reserved space.
- The panel keeps a fixed size; only the list scrolls. A band that appears
  (a notice, the preview) never squeezes the list below three rows.
- The citation being built rests as a card above the footer. Clicking it (or
  Citation Details) opens it downward: the card rises under Search and its
  references or the page editor take the results' place; a second click,
  Escape or the same key folds it back. The card is a disclosure (chevron
  down at rest, up while open; screen readers hear expanded or collapsed).
- The format button in the footer opens the format chooser in the panel
  itself, over the results: a search, the formats grouped by kind with a check
  on the current one, and beside them a live sample (an invented sentence with
  the citation, and its reference-list entry) for the highlighted format.
  Escape, the button again or a choice closes it and returns to Search.

### Messages

Every message spends the person's attention, so each one has to earn it. Three
questions decide how a message looks, where it goes and how long it stays:

1. **Who started it?** The person (a result of what they just did), the world
   (Zotero closed, a file moved) or Ibis (a tip, an offer). Results of the
   person's own action may be immediate and close to the action. Things Ibis
   wants to say wait for a calm moment.
2. **What is lost if it is missed?** Nothing (a tip), a little (a receipt), or
   the task (a library that can't be read). Prominence follows the loss, never
   the message's importance to Ibis.
3. **Is it about now or about a state?** An event fades; a state stays exactly
   as long as it is true and then leaves by itself.

From those, each message is one of nine kinds. The engine names the kind
(`PickerNoticeKind` in the picker), so all three apps give it the same weight,
place and lifetime, each with its own system's component.

| Kind | Example | Weight | Place | Leaves | How often |
| --- | --- | --- | --- | --- | --- |
| Receipt | "Pasted (Okafor & Lin, 2019)" | Low, success mark only | Near the action; outside the app if the panel closed | After 3 s, or at once if the panel closes | Every time |
| Undo receipt | "Removed Okafor & Lin. Undo" | Low | Same as receipt | After 6 s or the next action; the timer pauses on hover, focus or press, and the Undo key keeps working after it fades | Every time |
| Field hint | "Page numbers look like 12 or 12-15" | Low, secondary text | Under the field | When fixed | After the person stops typing, never before |
| Problem | "Can't find the library “Thesis”." | High, the one primary button | Where the results would be | When fixed | While true |
| Status | "Zotero is closed. Showing your last read." | Medium, neutral or warning | A band at the top of the content | When no longer true; no close button | While true |
| Confirmation | "Apply 2 changes to refs.bib?" | High, modal | A sheet or dialog on its window | On an answer | Only for what Undo can't reverse |
| Offer | "Start Ibis when you log in, so the shortcut always works." | Low, accent only on the yes | The empty picker, before typing (a setting offer); a staged update or crash report shows whenever no problem does | On an answer, on typing, or for good after 3 showings | One per opening, never two openings in a row |
| Tip | "Hold Option to see each row's key." | Lowest | The empty picker, before typing | On typing, on using the feature, or after 3 showings | At most one a day; off in Settings |
| Moment | "Your 100th citation. The bird approves." | Lowest | Inside the receipt | With the receipt | Rare, only after a success |

Tooltips are not messages: every icon-only control has one with its name, and
its key when it has one, in the system's own pattern (on GNOME every header-bar
control has one). Icon buttons have accessible names, and the same commands sit
in the labelled Commands list, which works by keyboard and touch. Nothing
essential lives only in a tooltip.

#### Rules

- **One transient message at a time per surface.** When two apply, the higher in
  the table wins: Problem, Status, Undo receipt, Receipt, Offer, Tip, Moment. A
  standing status never hides Undo, a field error sits by its field, and a
  partial failure sits beside the usable results; results are replaced only
  when none are usable.
- **Never in the way of the task.** A passive message never takes keyboard
  focus, never becomes the Return target, never covers the list, and never moves
  what the person is about to click. In the small picker it takes a reserved
  band. A confirmation is the exception: the system's dialog owns focus, gives
  it back on dismissal, and Escape is Cancel (on GNOME, Cancel comes before the
  affirmative button and the default response is set on its own).
- **Setting offers and tips only in a calm moment:** the empty picker before
  typing, with no citation being built. Never over results, an error or a
  confirmation. Typing hides them at once. A tip about what is on screen comes
  first, then an offer, then the daily tip. A shown offer that gets no answer
  comes back at most three times, then never.
- **Ask for a permission only when it is needed.** The system's permission
  prompts (Accessibility, Screen Recording, Automation, file access) are asked
  for at the moment a feature needs them, with one line on why, one button that
  opens the right place, and Ibis carrying on by itself once it is granted.
  Welcome asks for nothing: its practice citation lands in Welcome itself. On a
  denial or a cancelled portal, keep the citation and offer Copy; resume a
  waiting paste only after checking the destination again.
- **Undo beats confirm.** Anything reversible happens at once with Undo. A
  confirmation is only for what can't be reversed or touches another person's
  file, and its buttons say the verb ("Apply 2 Changes", "Delete Library"),
  never OK or Yes. A destructive button never is the default.
- **Status colours mean status.** Green only for done, yellow only for needs a
  look, red only for failed. Offers, tips and status that is fine stay neutral.
  The accent marks only the one way forward.
- **Leaves by itself when it can.** A state message clears when the state ends;
  no one has to close a message about a problem that is gone.
- **Routine success stays inline.** A paste receipt lives in the picker's own
  line or the Mac's pill; say "Pasted" only when the destination confirmed it.
  A known failure keeps the draft and says "Couldn't paste" with Copy Citation
  (and Retry where safe). System notifications are only for what still needs
  attention after the picker has closed.
- **Reversible means really reversible.** Call something undoable only while
  Ibis can restore it exactly.
- **Every message is spoken once** to screen readers, deduplicated across
  redraws, at the urgency of its kind (polite for receipts, tips, offers and
  state changes; assertive only for a failure that needs action now). A native
  dialog announces itself through focus.
- **Keys go to the text field first.** While an input method is composing
  (Japanese, Chinese), Up, Down, Return and Escape belong to it; picker commands
  run only on keys the field left unhandled. Once native controls pass Escape
  through, the picker tries closing a popover, closing citation details,
  closing Peek, leaving Commands, clearing search, clearing the draft, and
  hiding the picker, in that order. A held Escape takes one step.
- **Click-away keeps the draft.** The picker stays visible while pinned,
  reviewing an addition, reading the screen, using a chooser, or while one of
  its companion windows owns focus. The shell checks focus on its own system.
  The engine holds the pin through a warm hide and successful delivery, and
  resets the temporary Larger Picker size when the picker hides. After a
  successful delivery, a pinned picker reappears without taking focus or
  changing the captured destination.

#### By system

| Kind | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Receipt | Glass HUD pill under the menu bar when the panel closed; a line in the action row while it is open | A line in the action row; an app notification when the picker is put away | A line in the action row (`Receipt`); `AdwToast` in normal windows; a notification when put away |
| Undo receipt | Receipt line with an Undo button; Edit > Undo | `InfoBar` (Success) with Undo, or the action-row line | Action-row line with Undo; `AdwToast` with Undo in windows |
| Field hint | Secondary text under the field | `TextBox` description text | Row subtitle or `.error` label under the entry |
| Problem | `ContentUnavailableView` look in the list area, one prominent button | Centred empty-state panel, one `AccentButtonStyle` button | `AdwStatusPage` look, one `.pill.suggested-action` |
| Status | Inline banner at the top of the content | `InfoBar` Informational or Warning, not closable while true | `AdwBanner`, one button, no close |
| Confirmation | Sheet on its window (`.confirmationDialog` / alert) | `ContentDialog`, primary first | `AdwAlertDialog`, default last |
| Offer | One line: a text, an accent "Turn On", a close button | One line in the same band; `TeachingTip` style only in Settings | One line: label, flat accent button, close |
| Tip | TipKit look: title, one line, close | `TeachingTip` look, inline in the picker | Plain row with a dim bulb, close |
| Moment | Inside the receipt pill | Inside the receipt line | Inside the receipt line |

#### Words

- Say what happened, then what to do: "Can't find the library “Thesis”. It may
  have moved." with **Find File…**. No "Error:", no codes in the sentence (codes
  go under Details), no blame, no exclamation marks.
- Name things as the person sees them: the library's or document's own name, in
  quotes; the app's display name, never its ID.
- An offer leads with the gain, not the setting: "Start Ibis when you log in, so
  the shortcut always works" rather than "Enable Open at Login?".
- Buttons are verbs that say what happens ("Turn On", "Find File…", "Look Up
  Online"). The way out is "Not Now" for offers, "Cancel" for confirmations.
- One name per thing. A surface or command is called the same in every tip,
  menu and help line as on screen: Commands (never Actions) for the list on
  Cmd+K / Ctrl+K, Check Citations (never Verify Citations). A shared name is a
  Fluent term (`-commands-name`) or a reference to the command's own message,
  so translations follow too; a catalogue test refuses the old names.
- Command names are titles on every system ("Look Up Online", "Search from
  Screen"): each word capitalised except articles, joining words and
  prepositions of four letters or fewer. A key test checks every command.
- A little warmth is welcome where nothing is at stake: receipts, moments and
  tips may smile (the bird, a small fact). Problems and confirmations stay
  plain.

### Files

| Action | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Show a file | "Show in Finder" (`NSWorkspace.activateFileViewerSelecting`) | "Show in File Explorer" (`explorer /select,`) | "Show in Folder" (`GtkFileLauncher.open_containing_folder`) |
| Open a file | Default app (`NSWorkspace.open`) | Default app (`Launcher.LaunchFileAsync`) | Default app (`GtkFileLauncher.launch`) |
| Save a copy | `NSSavePanel` sheet, the system asks before replacing | The common Save dialog (`IFileSaveDialog`), which asks before replacing | `GtkFileDialog.save`, the portal asks before replacing |

- The person's own Open, Show and Copy work on their files wherever they are.
  AI apps and packs read only inside library folders unless the setting allows
  more, and never get a path.
- A saved copy takes the reference's name (`Lee 2026 - An Invented Atlas.pdf`)
  and replaces a file only when the person chose that file.
- Renaming, moving or downloading files for a `.bib` library shows the change
  first, does all of it or none, and has Undo. Undo leaves a file the person
  has changed since. Files Zotero keeps are Zotero's: Ibis never writes there.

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

- Smallest clickable thing: see [Design rules](#design-rules). Icon-only
  buttons keep that size too.
- Button order in dialogs: macOS and GNOME put the default button last (right);
  Windows `ContentDialog` puts the primary button first (left) and Close last.
- Materials: macOS Liquid Glass for the panel; Windows Mica for windows and
  Acrylic for the transient picker and flyouts; GNOME plain libadwaita surfaces.
  Windows windows draw their own `TitleBar` (icon, name, back and sidebar
  buttons) so Mica runs under the caption, as in Windows 11 Settings.
- Touch, lightly: nothing is reachable only by hover or right click. Press and
  hold opens the row menu (Windows `ContextRequested`, GNOME
  `GestureLongPress`), and after a tap Windows shows every row's buttons until
  the mouse returns.
- Empty states: `ContentUnavailableView` / centred title, line and one button
  / `AdwStatusPage`.
- Keys: Cmd on the Mac, Ctrl elsewhere. Settings is Cmd+, / Ctrl+,. Help is
  Cmd+? / F1 / Ctrl+?.

### Status icon

| macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- |
| `MenuBarExtra` with a monochrome template image | Notification-area icon; left click opens the picker, right click shows the menu | No tray in stock GNOME; Ubuntu ships the AppIndicator extension, so the icon is a bonus, never the only way in |

The menu holds the same places in the same order everywhere, as
`declaration::status_menu` declares them: open the picker, search from the
screen, the Ibis window, add a reference; recent citations; the library and
what fixes it; AI additions to review, Undo of a project append; paste and AI
access; Settings and a waiting update; Help; Quit. A place with nothing to show
is left out with its separator. What a system still lacks is in
`fixtures/parity-gaps.txt`.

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

## Design rules

A proportion system, so sizes come from rules and each system's own scale
instead of one-off numbers. Every value below is the system's default, measured
or taken from its guideline: AppKit and the HIG on macOS 26, the WinUI 3 theme
resources and Fluent 2 on Windows 11, the libadwaita 1.9 stylesheet (Ubuntu's
Yaru build) on GNOME 50. Shared window sizes stay in the generated layout tokens
([layout.md](design/layout.md)); this section says how each app fills them.

### The scale

| Rule | macOS 26 | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Spacing steps | 4 pt grid: 4, 8, 12, 16, 24 | 4 epx grid: 4, 8, 12, 16, 24, 32 | 6 px rhythm: 6, 12, 18, 24 |
| Body text | 13 pt SF Pro | 14 epx Segoe UI Variable (Body) | 11 pt Adwaita Sans (`.body`) |
| Small text | 11 pt (callout 12) | 12 epx (Caption) | 82 % (`.caption`) |
| Headings | Title 3 15, Title 2 17, Title 1 22 | Subtitle 20, Title 28 | `.title-4` 118 %, `.title-2` 136 %, `.title-1` 181 % |
| Picker search text | body × 1.4 (18 pt) | 18 epx | 18 px |
| Row title / byline | 13 semibold / 11 | 14 BodyStrong / 13 | 14 px semibold / 13 px |
| Standard control | regular 24 pt; the picker uses large 28 pt | 32 epx (buttons, text boxes, combo boxes) | 34 px (buttons, entries) |
| Search field | 28 pt frameless line, as Spotlight | 40 epx `TextBox` | 40 px entry in the header bar (47 px) |
| Smallest target | 24 × 24 pt inline in rows and cards (the regular control), 28 × 28 pt in the search bar and footer; never under 20 | 32 × 32 epx with a mouse, 40 × 40 for touch | 34 × 34 px |
| Icon in a control | SF Symbol at the control's text style, `.medium` scale | Segoe Fluent Icons 16 in a 32 button | Symbolic 16 px |
| Icon in a list's lead column | 20 pt | 20 epx | 16 px (24 px for an app icon) |
| Corners | window and picker panel 16, controls capsule or 8, nested shapes concentric | window and overlays 8, controls and list items 4 | window 15, cards and boxed lists 12, buttons and entries 9 (Ubuntu) |
| Hairlines | 1 px separator colour | 1 epx `DividerStrokeColorDefault` | 1 px `--border-color` |

### Rules that follow from the scale

1. **Name the design role.** Use the generated roles for custom spacing,
   insets and corners. Keep native defaults when they supply the spacing. The
   engine's design-scale test scans Swift, XAML, C#, Rust and GTK CSS for
   literals. Use the system's capsule for pills and dots.
2. **Concentric corners.** A shape inside a rounded shape takes the outer radius
   minus the inset between them (the Mac's Liquid Glass rule; Fluent's
   "progressively rounded"; libadwaita's 12 card holding 9 buttons).
3. **Accessories match their field.** An icon inside or beside the search field
   is drawn at the field's text size and weight, not the body size, and its
   button is at least the smallest target. The leading glyph and the trailing
   tools are one optical size.
4. **One icon family per system, named by meaning.** SF Symbols on the Mac,
   Segoe Fluent Icons on Windows, the Adwaita symbolic set on GNOME. One meaning
   keeps one glyph across a system; the three systems' glyphs for a meaning are
   listed in the icon table below.
5. **Text never shrinks below the system's small size** (11 pt, 12 epx, 82 %),
   and secondary text uses the system's secondary colour, never a typed grey.
6. **One accent per surface.** The primary action and the selection carry the
   accent; everything else is neutral. Status uses the system's status colours
   (success, warning, error), never the accent.
7. **Accent and theme.** Every system follows its accent by default. Settings >
   Accent > Ibis switches all three to Ibis Scarlet: `#C23A1C` fills with white
   text in both modes, `#F2552F` for accent text and rings in dark. The flat bird
   is always scarlet; nothing else is scarlet unless the person chose it.
8. **Materials by lifetime.** A panel that comes and goes (the picker, Peek,
   menus) uses the system's transient material: Liquid Glass, Acrylic, the
   solid libadwaita popover. A window that stays (Settings, the Ibis window)
   uses the long-lived one: the Mac's window background, Mica, the solid
   window. Never glass on glass, and never glass behind reading content: the
   results list and Peek's text sit on a standard background; glass is for
   controls, navigation, menus and popovers, and gives way to the system's
   Reduce Transparency and Increase Contrast.
9. **Text size scales everything together.** Smaller and Larger multiply text,
   rows, the search field and icons in controls by the same factor (0.85, 1.5),
   and the window grows to fit; nothing else changes. The system's own text
   scaling (up to 225 % on Windows) is followed too: rows have minimum heights
   and wrap rather than clip, trailing row buttons move into Commands
   when narrow, and the picker never outgrows the work area; it scrolls.
10. **Motion is short and only fades or unfolds:** 120 to 240 ms, the system's
    easing, off with Reduce Motion. Nothing moves the layout.

### Icons by meaning

| Meaning | macOS (SF Symbols) | Windows (Segoe Fluent Icons) | GNOME (symbolic) |
| --- | --- | --- | --- |
| Search | `magnifyingglass` | `E721` Search | `system-search` |
| Read text from the screen | `text.viewfinder` | `EE6F` | `applets-screenshooter` |
| Choose a library | `books.vertical` | `E8F1` Library | `accessories-dictionary` |
| Add to the citation | `plus` | `E710` Add | `list-add` |
| Remove from the citation | `minus` | `E738` Remove | `list-remove` |
| Cited (in the citation) | `checkmark` | `E73E` CheckMark | `object-select` |
| Peek (details beside) | `eye` (`eye.fill` while open) | `E8A1` Preview | `view-dual` |
| Open the PDF | `doc.richtext` | `EA90` PDF | `x-office-document` |
| Drag the attached file out | `paperclip` | `E723` Attach | `mail-attachment` |
| Commands | `ellipsis.circle` | `E712` More | `view-more` |
| Settings | `gearshape` | `E713` Setting | `preferences-system` |
| Undo | `arrow.uturn.backward` | `E7A7` Undo | `edit-undo` |
| Done (receipt) | `checkmark.circle.fill` in green | `E930` Completed, success colour | `object-select` with `.success` |

### Row buttons

A result row shows up to three quiet buttons at its end, on hover and on the
highlighted row, in a space kept for them so nothing moves:

- **Add / Remove** (plus, minus): put the reference in the citation being built,
  or take it out, without delivering yet (Shift+Return). This is how one
  citation holds several references.
- **Peek** (eye): show the reference's details and PDF beside the picker
  (Cmd+Y, Alt+P).
- **Drag the file** (paperclip, Mac today): drag the attached PDF into another
  app, such as a mail or a chat.

Each keeps its key and its place in Commands, so the buttons are a mouse
shortcut, never the only way. They are not configurable: a row is a fixed
grid and the same three meanings everywhere teach faster than a choice would.

## One product by construction

Consistency that depends on remembering breaks; consistency that a build or a
test checks lasts. Anything the person sees on more than one system is
declared once in the engine, and each app only draws it with its own
controls. Each app handles every declared case without a catch-all, so a new
case fails to build until all three show it.

| What | Declared in | Kept honest by |
| --- | --- | --- |
| Words, in every language | `locales/*.ftl` | Catalogue tests and generation checks for literal native lookups |
| Picker commands, their keys and where each runs | `keys.rs` (`defaults`, `available`) | Key tests; Settings > Shortcuts and the keyboard help read the same table |
| Settings pages, rows, controls and actions | `settings/declaration.rs` | Generated per system; exhaustive `Action` handling |
| Welcome's pages, parts, row budgets and keys | `declaration::onboarding` | Same |
| Help (and where feedback goes) | `declaration::help` | Order test in the engine, exhaustive `HelpCommand` handling and five-language native menu tests |
| Messages: kind, weight, place, lifetime | `PickerNoticeKind` and [Messages](#messages) | One notice band per app |
| Sizes shared across systems | `picker::layout` tokens | Generated layout constants for each token's applicable shells |
| Menu bar and tray menu: places and order | `declaration::status_menu` | Order test in the engine; exhaustive `StatusCommand` handling |
| What one system still lacks | `fixtures/parity-gaps.txt` | `tests/parity.rs` checks the ledger against current capabilities and the PR base. Native CI exercises picker command handlers. |

When a second app needs something the first app built by hand, move it into
a declaration before copying it.

### Building a feature

- A feature lands on the Mac, Windows and GNOME in the same change. Its
  logic lives in the engine: what to show, when it is allowed and what each
  click does. Each app draws it with a few native building blocks (a list of
  rows, a finding with its buttons, a before/after view, a settings row, a
  menu item) and forwards the click.
- `fixtures/parity-gaps.txt` records the remaining gaps. Closing a gap
  deletes its line. CI rejects additions, including when both a declaration
  and the ledger change in the same PR.
- An app never offers a command it does nothing with. The commands it cannot
  run yet sit in one arm under the line `// Not built on this system yet`, and
  `tests/parity.rs` checks that `keys::available` keeps each of them off that
  system, so they show as gaps rather than as dead buttons.
- One feature is one piece of work across all three systems. Work for a
  single system is for what only that system has: its integration (Spotlight,
  Windows Search, the portal) and its polish.
- The apps stay native. Ibis does not move to a cross-platform UI toolkit.

### Help and feedback

- Help has the same items, order and words everywhere: Welcome to Ibis,
  Keyboard Shortcuts, What's New, then Report a Problem…, Suggest an Idea…,
  Copy Diagnostics, then About where the system has no About of its own
  (the Mac keeps it in the app menu). The Mac adds the Demo.
- Keyboard Shortcuts opens the system's own place for keys: GNOME's shortcuts
  window, Settings > Shortcuts on the Mac and Windows, where each key can
  also be changed.
- Feedback goes to the public issue form, never to an Ibis server. Ibis fills
  in only its version and the system's name and version; the person reads the
  whole page and nothing leaves until they submit it. With no engine, the
  empty form opens. Copy Diagnostics stays a separate step the person chooses.

## How to use this

- When building a feature, find its row first and follow that system's usual
  way. Only invent when no row fits, and add the row.
- When the usual way needs a permission, ask at the moment it is needed, say
  why in one sentence, and work in a reduced way when refused.
- Keep shared behaviour in the engine; a row's per-system column is the only
  code each app should need.
