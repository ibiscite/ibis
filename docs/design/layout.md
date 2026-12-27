# Layout

Compare the same completed task on Mac, Windows and GNOME. Preserve the
order, words, meaning and outcome. Follow the [native control tables](../patterns.md#native-control-tables)
for each system's controls and [the scale](../patterns.md#the-scale) for its
sizes. Native controls measure the translated text.

## Collapse order

[`picker::layout`](../../crates/ibis-engine/src/picker/layout.rs) holds the
opening sizes, minimum sizes and the ordered `CollapseRole` values. Apply the
steps in order as space runs out. A split view folds independently of a picker
in another window.

| Role | When space runs out | What stays available |
| --- | --- | --- |
| Tools | Move duplicate trailing actions into Commands | Search, active result, target and primary action |
| Sample | Stack the live example below the choice | Full distinguishing words, current selection, scope and accept action |
| Sidebar | Collapse to native navigation with Back | Selected item, field and error, or the page being read |
| Content | Scroll the content and let action rows wrap | Keyboard access to every action, including recovery and Cancel |

Keep controls mounted through resize. Preserve selection, scroll position,
edit buffer and focus by ID. Back restores the originating selection. Never
shrink a surface below its text. Wrap long titles, help, errors and action
names. Give reading space to the page, choosing space to the list and editing
space to the field and its error.

## Opening sizes

| Surface | Size |
| --- | --- |
| Picker | 640 wide on the Mac, 680 on Windows and GNOME; 432 high |
| Compact and Large picker | 560 wide on the Mac and 600 elsewhere; 760 × 600 |
| Settings | 760 × 540 (840 wide on Windows), minimum 320 × 240; the sidebar folds below 680 |
| Welcome | 900 × 620 on the Mac, 760 × 540 on Windows and GNOME |

## Picker

Open over the editor with Search focused, at one size that stays the same while
the person types: Search at the top, the action row at the bottom, and results
scrolling between them. Aim for three complete rows when space permits. Row heights are
minimums. The system restores focus after dismissal. Respect the work area and
the editor's display. Never guess which editor is in front or invent a position
on Wayland.

| Part | Structure on all three | Windows (WinUI 3) | GNOME (GTK 4, libadwaita) |
|---|---|---|---|
| Search | Bird, search text, then small tools while empty and Clear while typing | Native TextBox with its focus indicator | Header bar entry, with Close on the side the desktop chose |
| Section headings | Only when they tell groups apart; a lone "Best matches" is not shown | Caption, secondary ink | caption-heading, dim |
| Result rows | Icon, title, then one byline with the match reason. Trailing: Add or Remove, and Peek, on hover or selection | ListView item, selection pill | ListBox row, accent tint |
| Citation card | Above the action row: the bird's beak or quote mark, the styled citation, a count when several are chosen, a disclosure. No chips | Card with the brand quote | Card with ibis-quote-symbolic |
| Chosen, nothing typed | Only the card. Opening it shows the chosen references; there is no second list of them | | |
| Citation details | The card opens in place and rises under Search. Each reference is a row with its editor beneath it. Keep My Order sits in the card's own menu | | |
| Action row | Format leading. Commands and the main action trailing. One accent button | Buttons, AccentButton | Buttons, suggested-action |
| No matches, missing library | A card in the results area: symbol, title, one line, then its buttons, main one first | Card | Boxed card |
| Format chooser | Search becomes the format search (a leading "Aa"), never a second field. A list with headings and a pin, then a live sample beside or below it. Footer: Back to References, Format Options, Remember, Use Once | | |
| Commands | Rows with symbol, name and trailing keys, under headings by job | | |
| Peek | Beside the picker on Mac and Windows; inside the frame on GNOME, as Wayland cannot place a second window | Popup | Pane in the results area |

Place messages so that nothing is said twice. [Messages](../patterns.md#messages)
holds the kinds, order and words.

- A blocked library (missing, unreadable or not chosen) owns the body with one fix. Search, the citation and the action row hide.
- A tip, a failed refresh that still has usable references, a refused citation, or a copy where a paste was expected has one place: under the results, above the citation and the action row.
- "No matches" keeps its heading, even when another message shows.
- Standing state is never a message: the main button already says Copy when pasting is off, and Settings › Shortcuts says when the global shortcut is unavailable.
- A resumed draft says nothing unless the destination app changed; then it offers Start Over.

The keys are in [Picker](picker.md#keys).

## Long-lived windows

Library and documents share one resizable Ibis window. Each PDF opens in its
own Preview window. Only Peek follows the selection. Restore size and
maximized state by window role within the current work area. Leave placement to
the compositor on Wayland.

### Library and Add Reference

Start the list directly below the toolbar. Keep Copy Citation in place and
disable it until a reference is selected. Keep toolbar items in place when
switching pages. At the usual window size all primary actions should fit.
When the text or the work area leaves too little room for two columns,
Details replaces the list. Use the same rule for the comparison in Add
Reference. Back returns to the list. Announce count changes and notices once.
Read the current scope with Filter and Sort.

| Part of the window | Where to find it |
|---|---|
| Window controls, frame, glass, spacing, split lines, insets, scrollbars, selection, focus, caret and sheet dimming | The system draws them. |
| Sidebar toggle, books, Library, Documents, document icons and names, Choose Document and drop | Stay together in the sidebar and window. |
| Library title and count | The collection name and matching count, or “3 of 325 selected”. The subtitle includes filters and an explicit sort. |
| Magnifier, search prompt, query and clear button | Search in the toolbar. Clearing the query clears constraints. |
| Show, All, filter lines, sort and arrows | Filter and Sort beside search, including Clear Filters. No second row. |
| Plus and menu arrow | Add offers manual entry, Paste to Add, Import Files and Start a References File. |
| Refresh, overlapping pages, style selector and arrows | Copy Citation stays in the toolbar. Copy Bibliography, Citation Style and Refresh are in Actions. |
| Share, info, ellipsis, menu arrows and overflow | Details and Actions stay in the toolbar. Keep Share in Actions and beside search on Mac when it fits. Leave overflow to the system when space runs out. |
| Title, author, year, dots, key, source and PDF | Title above year, author and journal. Keep the year visible and let distinguishing keys wrap. Skip blank fields. Show source across libraries and keep the PDF mark. Details names the key. Rows that would look alike also name it, even across pages. |
| Grey box, rule, checkmark, saved count, attachments, applied changes, errors, paths, Undo and close | One result over the bottom of the list. Keep the last row scrollable above it. Use the file name for file actions. A receipt lasts three seconds, or six with Undo. A problem stays until resolved or dismissed, even when a later command succeeds. |
| Add Reference heading, counts, ticks, titles, new papers, file name, disclosures, Review References, Cancel and Save | Show the destination first, then nonzero counts and groups with decisions first. Name a common file once. Select a paper to compare it beside the list. Tick to include it. Keep Review References for unfinished entries, Cancel and a counted Save. |

Actions starts with selection commands and Undo. Copy Bibliography, Citation
Style, Share and Export follow. Use the selection when present and otherwise
the complete filtered list, including pages still to load. Then come Check
Library, its results and tools, and finally Refresh. For more than 1,000
matches, keep the commands and explain the limit before opening a dialog.
Refresh and sort follow the selected references across pages. Offer only
the engine’s current Undo and name its library or document.

For a large import show at most 1,000 individual candidates. The row for
the rest counts only eligible papers toward Save. Never save a decision
through that row. Ask about both sides of a conflict. Keep drafts across
Look Up and ask again when the compared record changes. Check the named
destination before saving a form or batch. Recheck after a title is supplied. After saving, select
the added references when all their identities are known and they fit the
1,000-reference selection limit. Otherwise keep the previous selection.

## Settings

Keep search and direct links working with a collapsed sidebar. An exact link
reveals the row, opens its group and puts focus on the control. The pages are in
[Settings](settings.md#native-settings).

## Welcome

The Mac follows [the introduction](choice-screens.md#welcome-window). Windows and GNOME:
show the current step, its explanation and its controls in reading order, the
explanation on one side and the controls on the other, both starting at the top.
The title then stays in place from step to step, and what a choice reveals appears
below it, so the choice stays under the pointer. Only one chosen app's setup shows at
a time; the others keep a Set Up button in their row. Cards end where the buttons end. A step fits at the usual
text size; larger text makes the window larger. Only then stack the sides or
scroll, keep Back, Skip and Continue reachable, and go to the top on a step change. Starting locally and
practising never need an account.

## Device review

Use invented data. Repeat the same search, choose a format, deliver a
citation, go Back and restore a window on each system.

- Try a narrow and short work area, a large monitor, long translated labels,
  Arabic, a Japanese input method and 200% text (also 225% on Windows). Check
  wrapping, keyboard order, default action, first result, scroll, errors and recovery.
- Inspect native chrome, drag and close targets, menu placement and visible
  keyboard focus. Dismiss back to the editor. Repeat with a screen reader.
- Change the system accent, including grey, while a menu is open. Check light,
  dark, high contrast, reduced motion and reduced transparency.
- Resize, maximize, reopen and remove a monitor. Check that the chosen item and
  any unsaved edit survive without moving off screen.
