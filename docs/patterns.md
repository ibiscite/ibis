# Standard patterns

Ibis is a launcher-style helper: a background app with a global shortcut, a
small panel over the app you write in, and a write back into that app. Tools
like Spotlight, Raycast, Alfred, PowerToys Command Palette, password managers
and clipboard managers solved these problems long ago. Follow their tried
patterns instead of inventing new ones. Each row names the usual way on each
system and what Ibis does today.

| Concern | macOS | Windows 11 | GNOME 50 | Ibis today |
| --- | --- | --- | --- | --- |
| Start at login | `SMAppService.mainApp`; the user can switch it off in System Settings > Login Items | Packaged: `StartupTask`; unpackaged: `HKCU\...\Run` with a launch argument so the app knows it started at login | Background portal `RequestBackground` with `autostart` | All three, on by default |
| Global shortcut | Carbon hot key or a key-equivalent monitor; the user changes it in the app | `RegisterHotKey`; refuse keys Windows owns | GlobalShortcuts portal (GNOME 48 and later): the system asks once and owns the binding | All three |
| Panel over other apps | Non-activating floating panel; Escape hides; focus returns to the previous app | Topmost tool window without a taskbar button; Escape hides | Layer-less normal window (GNOME has no layer shell); the shortcut or tray brings it back | All three |
| Write into the front app | Send Cmd+V. When enabled, restore only a complete, safely captured clipboard while Ibis still owns the paste | Send Ctrl+V with `SendInput` and restore supported formats when enabled | Use the remote desktop portal on Wayland and leave the citation available. On local X11, restore ordinary text only after a transfer while Ibis still owns the selection | Terminals get Copy. Copy never restores previous content |
| System search | Spotlight items and App Intents | Windows search or Command Palette extension | Search provider over D-Bus, activatable before the app runs | All three, off until chosen for a library. Windows uses the Command Palette extension |
| Settings | One window, sidebar of panes, controls from the system (SwiftUI `Form`) | Settings page with `SettingsCard` and `SettingsExpander` (WinUI community toolkit look) | `AdwPreferencesDialog` with pages and groups | All three, from one engine declaration |
| First run | [An introduction](design/choice-screens.md#welcome-window) on the page the person writes in | Same | Same | All three, from one engine declaration |
| Updates | Sparkle-style check in Settings with a channel picker | MSIX or an installer that updates itself (winget for discovery) | Distribution package or Flatpak; the app does not update itself | Mac (Sparkle); Windows and GNOME: Ibis checks GitHub and says when a version is out; both swap in the checked files and relaunch; a copy from a package is updated by its package manager |
| Uninstall and reset | Drag to Bin plus a Reset in Settings; remove what the app added to other apps first | Settings > Apps runs the uninstaller | Package manager | Settings > General > More Options: Repair Ibis and Remove Ibis (takes out what Ibis added, turns off login, then hands over to the system's way); `ibis uninstall` and `ibis repair` |
| Office add-in | Task pane add-in from a manifest; ribbon buttons on Home and the tab that fits (References); sideloaded add-ins open once from Add-ins > Developer Add-ins | Same | n/a | Done; first-open help in Settings |
| Accessibility | Every control labelled, keyboard reachable, announcements for results | Same with UI Automation names | Same with AT-SPI | Partly checked |
| Help and feedback | Help menu; a menu bar app also puts Help in its status menu | A Help submenu in the notification-area menu | A Help submenu in the tray menu; Keyboard Shortcuts on Ctrl+? and About in the app | All three from one engine list (`declaration::help`); Report a Problem and Suggest an Idea open the public issue form with the version and system filled in, also from `ibis feedback` |

## Interface patterns

The engine owns task order, meaning and outcomes. Each system chooses the
presentation that fits the available space and the person's preferences.
See the [control tables](#native-control-tables) and [review checklist](#design-review-checklist).

### Picker (launcher panel)

Spotlight, Raycast, PowerToys Command Palette and GNOME Search agree on these.

- Search has focus the moment the panel opens; its text is slightly larger
  than body text (18 px).
- Up and Down move the selection; Return runs the primary action; Escape
  closes (or steps back out of a submenu first).
- The picker has at most one accented button, exactly the action Return runs.
  The engine names it: `main` in the scene for the footer, the first button of
  an empty list's card, and the first button of a question. All other buttons,
  including Cancel, stay secondary. In a menu Return runs the marked row and no
  button is accented.
- Cmd+K / Ctrl+K opens Commands, every command for the selected row; the
  primary one is first and destructive ones are marked.
- Give the title, byline and match reason room to wrap. Keep the named row
  actions available through Commands.
- The selection looks as each system draws it: solid accent with white text on
  the Mac, a grey row with a small accent bar on Windows, a light accent tint on
  GNOME. It follows the system's accent, a grey one too, and is scarlet with
  Settings > Accent > Ibis only. Beside it only the main button is strong.
- Hover changes colour only. Nothing changes size, weight or position on hover,
  focus or click; controls that appear on hover fade in a reserved space.
- Aim for three complete results when space allows. Keep Search and delivery
  stable and follow the [collapse order](design/layout.md#collapse-order).
- The citation being built rests as a card above the footer. Clicking it (or
  Citation Details) opens it downward: the card rises under Search and its
  references or the page editor take the results' place; a second click,
  Escape or the same key folds it back. The card is a disclosure (chevron
  down at rest, up while open; screen readers hear expanded or collapsed).
- The format button in the footer opens the format chooser in the panel
  itself, over the results: a search, the formats grouped by kind with a check
  on the current one, and beside or below them a live sample (an invented sentence with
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

From those, each message is one of nine kinds. The engine orders them and
decides how long each stays. In the picker it tells the apps only how to draw
one (`PickerSayKind`: a problem, something done, or an offer), so all three give
it the same weight and place, each with its own system's component.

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
  Practice stays inside Welcome. On Mac, Ready explains automatic paste
  and offers Copy Only. Request access once after saving first-run setup
  with automatic paste enabled. Replay never requests it. On denial or a
  cancelled portal, keep the citation and offer Copy. Resume a waiting paste
  only after checking the destination again.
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
  closing Peek, leaving Commands, going back to the search, clearing it, and
  hiding the picker, in that order. It never discards the citation: only Start
  Over does, and Undo brings it back. A held Escape takes one step.
- **Click-away keeps the draft.** The picker stays visible while pinned,
  reviewing an addition, reading the screen, using a chooser, or while one of
  its companion windows owns focus. The shell checks focus on its own system.
  The engine holds the pin through a warm hide and successful delivery, and
  resets the temporary Larger Picker size when the picker hides. After a
  successful delivery, a pinned picker reappears without taking focus or
  changing the captured destination.

#### By system

| Kind | macOS | Windows 11 | GNOME 50 |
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

| Action | macOS | Windows 11 | GNOME 50 |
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

| Part | macOS | Windows 11 | GNOME 50 |
| --- | --- | --- | --- |
| Window | Sidebar of panes, SwiftUI `Form` (grouped) | `NavigationView` Auto with `SettingsCard`s | `AdwPreferencesDialog` or a split view of `AdwPreferencesPage`s |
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

| macOS | Windows 11 | GNOME 50 |
| --- | --- | --- |
| `MenuBarExtra` with a monochrome template image | Notification-area icon; left click opens the picker, right click shows the menu | No tray in stock GNOME; Ubuntu ships the AppIndicator extension, so the icon is a bonus, never the only way in |

The menu holds the same places in the same order everywhere, as
`declaration::status_menu` declares them: open the picker, search from the
screen, the Ibis window, add a reference; recent citations; the library and
what fixes it; AI additions to review, Undo of a project append and
each cited reference its file still lacks; paste and AI access; Settings and a waiting update; Help; Quit. A place with nothing to show
is left out with its separator. What a system still lacks is in
`fixtures/parity-gaps.txt`.

### Small touches from other pickers

Easy wins taken from Raycast, Alfred, PowerToys and Spotlight. Tips and
surprises stay optional (Settings > Show Tips, Small Surprises), never block
typing and never slow the picker.

- Recent references on an empty search ("Cited here recently", "Recently
  added"), as Raycast and Spotlight show recents.
- Command+1 to 9 / Alt+1 to 9 deliver a visible row (Alfred); holding the
  modifier for half a second shows the numbers (Raycast). On Windows and GNOME
  the keycaps cover the year, so the row does not move.
- One actions list for the selected row on Cmd+K / Ctrl+K (Raycast). Commands also
  answer in Search, always below the references (Spotlight).
- Peek beside the picker (Quick Look); reopen the last citation with Cmd+E /
  Ctrl+E (Alfred's "previous").
- A daily tip, shortcut tips after a few uses, milestones and bird facts.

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
or taken from its guideline: AppKit and the HIG on macOS 26 (check against 27 when you use a value), the WinUI 3 theme
resources and Fluent 2 on Windows 11, the libadwaita 1.9 stylesheet (Ubuntu's
Yaru build) on GNOME 50. Shared window sizes stay in the generated layout tokens
([layout.md](design/layout.md)); this section says how each app fills them.

### The scale

| Rule | macOS | Windows 11 | GNOME 50 |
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
9. **Measure at the chosen text size.** Native font settings and the Ibis
   preference both apply. Wrap, collapse and scroll within the work area.
   Preserve the focused control, its value and any error.
10. **Motion is short and only fades or unfolds:** 120 to 240 ms, the system's
    easing, off with Reduce Motion. Nothing moves the layout.

### Icons by meaning

| Meaning | macOS (SF Symbols) | Windows (Segoe Fluent Icons) | GNOME (symbolic) |
| --- | --- | --- | --- |
| Search | `magnifyingglass` | `E721` Search | `system-search` |
| Read text from the screen | `text.viewfinder` | `EE6F` | `edit-find` |
| Choose a library | `books.vertical` | `E8F1` Library | `accessories-dictionary` |
| Add to the citation | `plus` | `E710` Add | `list-add` |
| Remove from the citation | `minus` | `E738` Remove | `list-remove` |
| Cited (in the citation) | `checkmark` | `E73E` CheckMark | `object-select` |
| Peek (details beside) | `eye` | `E7B3` | `view-reveal` |
| Open the PDF | `doc.richtext` | `EA90` PDF | `x-office-document` |
| Drag the attached file out | `paperclip` | `E723` Attach | `mail-attachment` |
| Commands | `ellipsis.circle` | `E712` More | `view-more` |
| Settings | `gearshape` | `E713` Setting | `emblem-system` |
| Undo | `arrow.uturn.backward` | `E7A7` Undo | `edit-undo` |
| Done (receipt) | `checkmark.circle.fill` in green | `E930` Completed, success colour | `object-select` with `.success` |

### Row buttons

A result row shows up to three quiet buttons at its end, on hover and on the
highlighted row, in a space kept for them so nothing moves:

- **Add / Remove** (plus, minus): put the reference in the citation being built,
  or take it out, without delivering yet (Shift+Return adds). This is how one
  citation holds several references.
- **Peek** (eye): show the reference's details and PDF beside the picker
  (Cmd+Y, Alt+P).
- **Drag the file** (paperclip, Mac today): drag the attached PDF into another
  app, such as a mail or a chat.

Each keeps its key and its place in Commands, so the buttons are a mouse
shortcut, never the only way. They are not configurable: a row is a fixed
grid and the same three meanings everywhere teach faster than a choice would.

## Native or standard first. Custom only with a written reason.

Use the system or host control, symbol, service or dialog for the job. Let it own focus, keyboard input, accessibility, contrast, motion, placement and permission prompts. For shared machinery, use the standard library or a maintained, compatible implementation of the relevant standard. Keep action meaning, eligibility, consent and outcomes in the engine. Keep OS calls and drawing in the native adapters. A shared behavior can have three different native presentations.

Before adding custom drawing, a simulated control or a second parser, look for a stock part that does the job. If none does, say why in one comment beside the code, with what would let us delete it. A visual preference alone is insufficient. System calls are the native way and need no reason. Never bypass a system refusal or add a parity gap.

Use this rule for host controls, pickers, sharing, notifications, credentials,
shortcut portals, autostart and search. Check high contrast before applying an
accent override. Preserve system keyboard focus, including in Search.

## Design review checklist

Review like a UX researcher, not a checker. For every element and variant, answer:

1. Does form follow function? Is this the right primitive in the right place, showing the right information in the right way?
2. What other component, pattern or design system could we have used? Why not that one? Name it and link the platform guideline.
3. What works, and why?
4. Edge cases: empty, one item, thousands of items, long titles and non-Latin text, missing PDF, offline, no Zotero, errors, slow responses.
5. Screen sizes: small laptop, narrow window, large monitor, large text and zoom.
6. Customizability: what can a user change, and should they be able to?
7. What it means for each kind of user: new, occasional, power user, keyboard-only, screen-reader, low vision, people without Zotero.
8. Navigation: does it make the app easier or harder to get around? How many steps for the common task?
9. Practicality: is it quick for the real task, or decorative?
10. Native feel on this system; and what is shared vs. distinct across Windows, GNOME and the Mac.
11. Consistency and combination: can it merge with another feature or pattern to reduce surface area? Does it stay consistent with the rest of Ibis?
12. Recommendation, with the next experiment worth trying.

## Native control tables

The first entry in each cell is the pick. A slash introduces an available alternative. A lone entry is the only candidate retained for that job. Prefer a shared native control family when it fits all three. Use the same concept and label with the closest equivalents otherwise. W uses WinUI 3 and Fluent, G uses GTK 4 and libadwaita, M uses SwiftUI and AppKit. SettingsCard and SettingsExpander are Windows Community Toolkit controls.

### Windows and navigation

| Element | Windows control | GNOME control | Mac control | Why |
|---|---|---|---|---|
| Ibis and Settings destinations | NavigationView Auto / TabView | AdwNavigationSplitView + AdwSidebar / AdwViewStack | NavigationSplitView + List / TabView | Frequent switching, room for named files |
| Detail and Back | Frame / nested NavigationViewItem | AdwNavigationView / GtkStack | NavigationStack / sheet | One path, restore focus |
| Picker | Window + AppWindow, tool-window style / Flyout | AdwWindow / GtkPopover | NSPanel / NSPopover | Keyboard launch without anchor |
| Peek or inspector | SplitView / Flyout | AdwOverlaySplitView / AdwDialog | inspector / NSPopover | Follows selection, folds over content when narrow |
| Reader | Window + AppWindow / TabView | AdwApplicationWindow / AdwTabView | NSWindow / WindowGroup | Keep open independently |
| Toolbar | CommandBar + AppBarButton / MenuBar | AdwToolbarView + AdwHeaderBar / bottom bar | toolbar + ToolbarItem / NSToolbar | Native overflow and dragging |
| Welcome steps | Frame + TextBlock / PipsPager | AdwNavigationView + GtkLabel / AdwCarousel | NavigationStack + Text / TabView | Named step and progress without custom dots |

### Lists and settings

| Element | Windows control | GNOME control | Mac control | Why |
|---|---|---|---|---|
| Search with existing results | TextBox / AutoSuggestBox | GtkSearchEntry / GtkEntry | NSSearchField / searchable | One focused field, no second suggestion list |
| Short and long result lists | ListView / ItemsRepeater | GtkListView / GtkListBox | List / NSTableView | Native selection, recycling and keyboard access |
| Multi-select | ListView Multiple / checkboxes | GtkMultiSelection / GtkCheckButton | List(selection:) / Toggle | Select many without a drag |
| Settings page and group | ScrollViewer + SettingsCard / Grid | AdwPreferencesPage + AdwPreferencesGroup / AdwPreferencesDialog | Form + Section / NSGridView | System wrapping and alignment |
| More options | SettingsExpander / Expander | AdwExpanderRow / GtkExpander | DisclosureGroup / NSButton disclosure style | One level, exposes expanded state |
| Citation disclosure | Expander / ToggleButton | GtkExpander / GtkToggleButton | DisclosureGroup / NSButton | Whole labelled summary opens details |

### Actions and choices

| Element | Windows control | GNOME control | Mac control | Why |
|---|---|---|---|---|
| Run, default or icon | Button / AppBarButton | GtkButton / AdwButtonRow | Button / NSButton | Accent only the current affirmative action |
| Immediate on/off | ToggleSwitch / CheckBox | AdwSwitchRow / GtkSwitch | Toggle(.switch) / NSSwitch | Applies now |
| Include in a pending set | CheckBox / ToggleButton | GtkCheckButton / GtkToggleButton | Toggle(.checkbox) / NSButton | Commit with the set |
| Two choices, or short comparison | RadioButtons / Toolkit Segmented | grouped GtkCheckButton / AdwToggleGroup | Picker(.radioGroup) / segmented Picker | Read both before choosing, stack on wrap |
| Compact single choice, 3+ | ComboBox / ListBox | AdwComboRow in forms, GtkDropDown elsewhere / grouped checks | Picker(.menu) / NSPopUpButton | Closed value names the selection |
| Long or rich choice | TextBox + ListView / AutoSuggestBox | GtkSearchEntry + GtkListView / searchable AdwComboRow | NSSearchField + List / NSComboBox | Show sample, current value and search together |
| Commands and shortcuts | ListView + KeyboardAccelerator / MenuFlyout | GtkListView + GtkShortcutLabel / GtkPopoverMenu | List + keyboardShortcut / NSMenu | Searchable actions with real bindings |
| More, row and submenu | MenuFlyout + MenuFlyoutSubItem / CommandBarFlyout | GtkMenuButton + GtkPopoverMenu / GtkPopover | Menu + contextMenu / NSMenu | Same ordered actions for mouse, key and touch |
| Checked menu choice | RadioMenuFlyoutItem / ToggleMenuFlyoutItem | stateful GAction + GMenu / grouped checks | Picker in Menu / NSMenuItem state | Distinguish current from highlighted |

### Editing and reading

| Element | Windows control | GNOME control | Mac control | Why |
|---|---|---|---|---|
| Text, notes | TextBox single or multiline / RichEditBox | AdwEntryRow, GtkTextView / GtkEntry | TextField, TextEditor / NSTextView | Text editing, selection and Undo |
| Secret | PasswordBox | AdwPasswordEntryRow / GtkPasswordEntry | SecureField / NSSecureTextField | Never prefill, use OS credential store |
| Page labels | TextBox / NumberBox | GtkEntry / GtkSpinButton | TextField / Stepper | Roman and duplicate labels need text |
| Reading aids switcher | RadioButtons / ComboBox | AdwToggleGroup / GtkDropDown | Picker(.segmented) / Picker(.menu) | Show comparable panes together, compact choice when narrow |
| PDF canvas | ScrollViewer + Image / ScrollView | GtkScrolledWindow + GtkPicture / GtkDrawingArea | NSScrollView + NSView / ScrollView | Same PDFium tiles, native scroll, text and selection overlays |
| Outline and thumbnails | TreeView, ListView / GridView | GtkTreeListModel + GtkListView / GtkGridView | OutlineGroup + List / NSOutlineView | Preserve outline hierarchy and current page |
| File and citation drop | UIElement.Drop + DataPackage / clipboard | GtkDropTarget / paste | dropDestination / NSDraggingDestination | Same validation as Open and Paste |
| Source and result links | HyperlinkButton / Hyperlink | GtkLinkButton / GtkLabel link | Link / NSTextView with links | Ordinary system link handling |
| Files and folders | FileOpenPicker, FileSavePicker, FolderPicker / common dialogs | GtkFileDialog open, save, select_folder | NSOpenPanel, NSSavePanel / fileImporter | System permission and overwrite UI |

### Messages and review

| Element | Windows control | GNOME control | Mac control | Why |
|---|---|---|---|---|
| Review or Share | ContentDialog / in-page detail | AdwDialog / navigation page | sheet / detail | Bounded transaction attached to origin, long edits use detail |
| Irreversible confirmation | ContentDialog | AdwAlertDialog | confirmationDialog / NSAlert | Native order and safe Cancel |
| Busy | ProgressBar / ProgressRing | GtkProgressBar / AdwSpinner | ProgressView / NSProgressIndicator | Show amount only if known |
| Blocked or empty | StackPanel + TextBlock + Button / InfoBar | AdwStatusPage / boxed row | ContentUnavailableView / Label | One recovery, inline in compact picker |
| Persistent status | InfoBar / TextBlock | AdwBanner / ActionRow | inline Label + Button / safeAreaInset | Lasts while true |
| Receipt and Undo | inline InfoBar / TextBlock | AdwToastOverlay + AdwToast / inline label | inline Label + Button / HUD panel | Transient event, inline in picker |
| Status menu | Shell_NotifyIcon + popup menu | optional AppIndicator + GMenu equivalent | MenuBarExtra / NSStatusItem | Desktop integration, never the sole entry |

Guidelines checked online 19 December 2026. The choices above apply them to Ibis.

- Microsoft’s [NavigationView](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/navigationview) adapts the pane. Use [CommandBar](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/command-bar) for overflow, [combo boxes](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/combo-box) for compact one-line choices, [SettingsCard](https://learn.microsoft.com/en-us/dotnet/communitytoolkit/windows/settingscontrols/settingscard) for preferences and [InfoBar](https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/infobar) for status.
- GNOME recommends [sidebars](https://developer.gnome.org/hig/patterns/nav/sidebars.html) for switching, [utility panes](https://developer.gnome.org/hig/patterns/containers/utility-panes.html) for supporting tools, [drop-downs](https://developer.gnome.org/hig/patterns/controls/drop-downs.html) for three or more choices and [toasts](https://developer.gnome.org/hig/patterns/feedback/toasts.html) for events. Follow [scaling](https://developer.gnome.org/hig/guidelines/adaptive.html) and [keyboard](https://developer.gnome.org/hig/guidelines/keyboard.html) guidance.
- Apple distinguishes [panels](https://developer.apple.com/design/human-interface-guidelines/panels) for quick access from anchored [popovers](https://developer.apple.com/design/human-interface-guidelines/popovers). Use hideable [sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars), [standard toolbar items](https://developer.apple.com/design/human-interface-guidelines/toolbars) and [pop-up buttons](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons) for a selected value. A shortcut panel over another app is an Ibis-specific use of NSPanel.

## One product by construction

Consistency that depends on remembering breaks; consistency that a build or a
test checks lasts. Anything the person sees on more than one system is
declared once in the engine, and each app only draws it with its own
controls. A new case fails to build on the Mac and GNOME until the app shows
it. C# builds anyway, so on Windows a test in `tests/parity.rs` looks for the
name of each settings control and action. It can't see whether the code
behind the name works: try that by hand.

| What | Declared in | Kept honest by |
| --- | --- | --- |
| Words, in every language | `locales/*.ftl` | Catalogue tests and generation checks for literal native lookups |
| Picker commands, their keys and where each runs | `contract/picker_commands.rs` evaluated by `picker/citing/commands.rs` | Key tests; Settings > Shortcuts and the keyboard help read the same table |
| Settings pages, rows, controls and actions | `settings/declaration.rs` | Generated per system; exhaustive `Action` handling |
| Welcome's opening, places, moments, sentences and keys | `declaration::onboarding` | Same |
| Help (and where feedback goes) | `declaration::help` | Order test in the engine, exhaustive `HelpCommand` handling and five-language native menu tests |
| Messages: order, weight, lifetime | `PickerSay` in the scene and [Messages](#messages) | One notice band per app |
| Starting bounds, minima and collapse priority | `picker::layout` tokens | Generated layout constants for each token's applicable shells |
| Menu bar and tray menu: places and order | `declaration::status_menu` | Order test in the engine; exhaustive `StatusCommand` handling |
| What one system still lacks | `fixtures/parity-gaps.txt` | `tests/parity.rs` compares the ledger with the three native picker dispatchers. Native CI exercises picker command handlers. |
| What holds a citation back in a document | `fixtures/held.json` | Word on each system, the Word side pane, Writer and Google Docs each put everything on it in a citation and expect it to stay and be named |
| Which command does what a window does | `fixtures/command-windows.txt` | One test in `ibis-cli` reads it both ways: no command without a window or a reason, no window action without a command or a reason |

When a second app needs something the first app built by hand, move it into
a declaration before copying it.

### Building a feature

- A feature lands on the Mac, Windows and GNOME in the same change. Its
  logic lives in the engine: what to show, when it is allowed and what each
  click does. Each app already draws the shared card and form with its
  own native controls and forwards the click, so a new feature adds no window.
  Only the picker, the PDF window and the Library are made by hand.
- An idea may start hidden on one system, with a line in
  `fixtures/parity-gaps.txt`. It is on all three before it is shown.
- `fixtures/parity-gaps.txt` records the remaining gaps. Closing a gap
  deletes its line. While a part is rebuilt, what a system lacks gets a line;
  a numbered release stops while one is left.
- `fixtures/not-on-this-system.txt` names what a system has no use for, with
  the reason. The same test reads both lists.
- Offer a command only where the app can run it. For example, Windows and
  GNOME declare PDF copy and share separately in `PickerPresentation`.
  The picker test reads the handlers in `SceneDriver.swift`, `PickerTasks.cs`,
  `PickerWindow.Tasks.cs` and GNOME's `picker/tasks.rs`. It compares the task,
  capture and permission cases they handle with the contract. Both a new
  refusal and a stale line fail the test. The ledger includes refusals of
  platform-specific requests, even when the engine never sends them there.
  The test also checks the listed gaps in document capture, correction and
  sample layout. It cannot prove a handler succeeds on a device.
- One feature is one piece of work across all three systems. Work for a
  single system is for what only that system has: its integration (Spotlight,
  Windows Search, the portal) and its polish.
- The apps stay native. Ibis does not move to a cross-platform UI toolkit.

### Adding an ability

Something new a person can ask for goes in one folder, `crates/ibis-engine/src/abilities/<name>`.
The build finds it, and deleting the folder takes it out again. `docs/cli.md` and
`crates/ibis-cli/tests/commands.json`, which holds the shape of its answers, are generated.

- `mod.rs` declares its name, what it takes (a project, references, a document), what else it asks
  a person, when to offer it, which services it sends to, and whether AI apps may ask for it. It holds one function:
  from what it is given to a report, rows to show, or a change.
- What it asks is an option of the command and a line of the window's form, filled into the same
  answers. A question declares its control and whether it needs an answer. While an answer
  can’t be used the function returns `Answer::Ask` with the form’s starting values.
- When a form lists what will be sent, the window keeps a fingerprint of that list with its
  offer. Compare the list from the fresh read with that fingerprint before sending. If it
  differs, return `Answer::Ask` with the new list and send nothing.
- One that takes a document is offered in the window beside a checked document, while its services
  are on. An app never gets it.
- `words/en-US.ftl` holds its words, `help.md` its page in the guide, `tests.rs` its tests.
- It never writes. A change is a plan; the engine shows it, waits for a yes, writes it, keeps it
  in the logbook and undoes it.
- One that sends a pack to a service declares the services and their accounts, and how to hand over
  the files. The engine shows what goes to whom, takes one yes from a person, and gives it exactly
  the files that were shown. Settings, `ibis accounts` and the Share sheet list what is declared.
  Give each service its row in [PRIVACY.md](../PRIVACY.md).

`run` in the declaration says how it is started. Take the first row that fits:

| What a person gets | `run` | Copy |
|---|---|---|
| A list, a report, a question or a change they then confirm | `Plan` | `reading_week` |
| A button beside a checked document or one of its findings | `Document` | `repair_key` |
| A switch of `ibis bib fix` | `Fix` | `sort_entries` |
| A command of `ibis bib` with values of its own | `Bib` | `change_keys` |
| A form or a dropped file in the Library | `Library` | `attach_pdf` |
| A pack sent to a service | `Send` | `upload` |

The other ways each belong to one or two features that a window treats in its own way, such as
a button that opens a file dialog (`reply`) or a report on the whole library (`check_library`).
Don't copy them. They were weighed against one common way and kept: a common one would end an
open report when the window refreshes, or still need the file dialog beside it.

To try it: write `mod.rs` and its words, run `node scripts/gen.mjs`, then
`cargo nextest run -p ibis-engine -E 'test(abilities::)'`. Every folder here can be deleted and
Ibis still builds; keep it so. What the compiler then calls unused was only there for that
feature and goes with it.

The command, the menu entries, the window's view or card and the AI tool are made from the
declaration on every system. A picker command that runs one names its folder under
`needs` in `picker_commands.rs`, and goes when the folder does. Copy the ability there that is nearest to yours.

### A press in the picker

`picker/citing/press.rs` lists every press once. An open question takes a press first
(`settle`). A press that needs more than a few lines gets a function: beside the list, or in
`composing.rs` when it changes or hands over the citation. Before it acts, it checks its screen:
`unchanged` for the search, `add_stands` for what Add offered. The random test presses every
button, also on old screens.

### Help and feedback

- Help has the same items, order and words everywhere: Welcome to Ibis,
  Keyboard Shortcuts, What's New, then Report a Problem…, Suggest an Idea…,
  Copy Diagnostics, then About where the system has no About of its own
  (the Mac keeps it in the app menu). Every system has the Demo.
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
