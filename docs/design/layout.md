# Layout

Compare the same completed task on Mac, Windows and GNOME. Preserve the
order, words, meaning and outcome. Follow the [native control tables](../patterns.md#native-control-tables)
for each system's units, typography, materials, spacing, focus, title bar,
menu placement and dialog order. The engine owns eligibility, consent,
selection and recovery. Native controls measure the translated text.

## Collapse order

`picker::layout` supplies opening hints, control minima and the ordered
`CollapseRole` values. Apply the relevant steps in order as space runs out.
A native split view can fold independently of a picker in another window.

| Role | When space runs out | What stays available |
| --- | --- | --- |
| Tools | Move duplicate trailing actions into Commands | Search, active result, target and primary action |
| Sample | Stack the live example below the choice | Full distinguishing words, current selection, scope and accept action |
| Sidebar | Collapse to native navigation with Back | Selected item, field and error, or the page being read |
| Content | Scroll the content and let action rows wrap | Keyboard access to every action, including recovery and Cancel |

Keep controls mounted through resize. Preserve selection, scroll position,
edit buffer and focus by ID. Back restores the originating selection. Use
native measurements and text scaling. Never shrink the surface to fit.
Wrap long titles, help, errors and action names. Give reading space to the
page, choosing space to the list and editing space to the field and error.

## Picker

Open over the editor with Search focused. Start near 640 points on Mac or
680 logical units on Windows and GNOME. The standard frame opens 432 units
high. Search stays at the top and delivery at the bottom across results,
no matches, the draft and citation details. Results scroll inside the frame.
Aim for three complete rows when space permits. Row heights are minima. The OS places windows and
restores focus after dismissal. Respect the work area and the editor's
display. Never infer an editor identity or invent a Wayland position.

| Part | Structure, all three | Windows (WinUI 3) | Linux (GTK 4, libadwaita) |
|---|---|---|---|
| Search | Bird, search text, then the small tools (screen search, library) while empty, Clear while typing | Native TextBox with its focus indicator | Header bar entry with Close as the only window control |
| Section headings | Only when there is more than one section; a lone "Best matches" is not shown | Caption, secondary ink | caption-heading, dim |
| Result rows | Icon, title, then one byline: people · venue · date, match reason in italics after it. No date column. Trailing: chosen check, then Add and Peek on hover or selection | ListView item, selection pill | ListBox row, accent tint |
| Citation card (shelf) | Rests above the footer: beak, the styled citation, a count when several are chosen, chevron. No chips at rest | Card with the brand quote | Card with ibis-quote-symbolic |
| Chosen, nothing typed | Only the card. Opening the card shows the chosen references; there is no separate Chosen references list | | |
| Citation details (card open) | Card rises under Search; rows show a leading check and a Remove button on hover or selection; no chevrons. Footer: Add Reference leading, Copy and the main action trailing. Keep My Order sits in the card's own menu | | |
| Footer | Format button leading. Commands (a labelled button) and the main action trailing. One accent button | DropDownButton, Button, AccentButton | MenuButton, Button with label "Commands", suggested-action |
| No matches, missing library | An inline card in the results area: symbol, title, one line, then its buttons under the text, main one first. Never a centred page | InfoBar-like card (Card style) | boxed card, not AdwStatusPage |
| Format chooser | Search becomes the format search (a leading "Aa"), never a second field. List with headings and a pin star, then a live sample beside or below the list. Footer: Back to References, Format Options, Remember for This App, Use Once | | |
| Commands | Wrapping rows with symbol, name, keycaps trailing. Headings by job | Keycaps as KeyboardAccelerator text | Keycaps as dim shortcut labels, trailing |
| Peek | Beside the picker on Mac and Windows; inside the frame as a right pane on Linux (Wayland can't place a second window) | | |

Notices (one at a time, never duplicated)
- A blocked library (missing, unreadable or unchosen) owns the body and gets one fix. Hide the search field, preview and action row, and show no notice bar.
- A tip, failed refresh with usable references, citation refusal or unexpected copy fallback appears below the citation shelf and above the action row.
- "No matches" always keeps its heading in the body, even when another notice shows.
- Never show standing state as a notice:
  - "Pasting is off": the button label already says Copy.
  - "Global shortcuts are unavailable": this belongs in Settings › Shortcuts and Welcome.
  - "Where you left off": the draft section shows it. Give a one-time Start Over hint only when the destination app changed.
- After Copy, show a 3-second receipt that names the paste key. Undo lasts 8 seconds.

Keys
- Search has focus on open. Arrows highlight, Shift+Enter adds or removes the highlighted reference, and Tab reaches the controls.
- Enter delivers the citation shown in the preview. Double-click on a row also sends it, as today. It is an option in Settings › Citing; with several chosen it sends the whole draft, as the preview shows.
- Esc closes the current surface, then clears the query, then dismisses.
- Cmd/Ctrl+K opens "Search actions" in the same frame, and typing ">" in search does the same (an option in Settings › Citing). The action row hides and Enter runs the command. The empty search hint says you can search by anything.
- Cmd/Ctrl+Shift+F opens Format. Everything else is listed in Actions with its key.

## Long-lived windows

Keep the collection and documents in one resizable Ibis window. Share acts
on the current set. Open a separate resizable Reader for each PDF and
reuse it by attachment and revision. Only Peek follows selection. Restore
size and maximized state by window role within the current work area.
Keep reading position separate. Leave placement to the compositor on Wayland.

## Settings

Use the [single destination map](settings.md#native-settings). Keep search
and direct links working with a collapsed sidebar. An exact link reveals
the existing row, expands its group and puts focus on the control.

## Welcome

Start near 760 × 520 including native chrome. Show the current step,
its explanation and its controls in reading order. Stack groups when they
do not fit side by side. Scroll long pages, keep Back, Skip when eligible
and Continue reachable, and reset the page scroll on a step change.
The engine declares which steps can be skipped. Starting locally and
practising with invented works must be possible without an account.

## Device review

Use invented data. Repeat the same search, choose a format, deliver a
citation, navigate Back and restore a window on each system.

- Try a narrow and short work area, a large monitor, long translated labels,
  Arabic, Japanese IME and 200% text (also 225% on Windows). Check wrapping,
  keyboard order, default action, first result, scroll, errors and recovery.
- Inspect native chrome, drag and close targets, menu placement and visible
  keyboard focus. Dismiss back to the editor. Repeat with a screen reader.
- Change system accent, including grey, while a flyout is open. Check light,
  dark, high contrast, reduced motion and reduced transparency.
- Resize, maximize, reopen and remove a monitor. Verify the chosen item,
  unsaved edit and reading position survive without moving off screen.
