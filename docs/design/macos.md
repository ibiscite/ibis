# macOS design guide

Use the Mac's own controls and interaction patterns as the reference for Ibis:
Spotlight for the picker, System Settings for Settings, Finder for tasks in a
window. Compare each screen with Apple's own app; it is not finished while one of
them does the same thing better. Apple's guidance is in
[Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos).

Shared behaviour is in [Picker](picker.md), [Delivery](delivery.md) and
[Settings](settings.md). This page holds what is special to the Mac.

## The native recipe

The [Mac app](../../native/macos/README.md) is layout over the system's own
parts. It draws nothing that macOS already draws, and it targets macOS 27.

- **Window:** a non-activating `NSPanel`. Like Spotlight it closes when focus leaves it. The picker and Peek share the system's popover material and a continuous window corner; inner surfaces use concentric corners. Reduce Transparency and Increase Contrast follow the system.
- **Content:** SwiftUI with standard controls: `.borderedProminent` for the one main action, `.bordered` otherwise, `Menu`, `Picker`, `ProgressView`, `Form` in the grouped style and `NavigationSplitView`. Fields that need exact focus and caret control are `NSTextField`s.
- **Colour and symbols:** semantic system colours, the person's accent and SF Symbols. The bird is the brand's: the menu bar, the app icon and, by default, the search field.
- **Alignment:** icons sit on their text's baseline and optical centre at every text size and in both directions, never by offsets tuned to one size.
- **Menus:** every command is in the menu it belongs to with its key, and the key is in the control's help tag. Keep the Mac's standard keys and modifier order (⌃⌥⇧⌘).

## Windows and the Dock

- Opening Ibis shows the picker, also when it is already running. On first run [Welcome](choice-screens.md#welcome-window) opens instead. Open at Login starts Ibis quietly in the menu bar.
- Three places, three jobs: the picker cites, Peek glances, and the Ibis window and Preview open when asked for. A titled window brings Ibis to the Dock and ⌘-Tab. Closing the last one returns Ibis to the menu bar.
- The Ibis window is an AppKit split view and toolbar ([what it holds](../design.md#the-ibis-window)).

## Menu bar

The [menu's places and order](../patterns.md#status-icon) are shared. On the Mac:

- Recent Citations copies the chosen citation. Holding Option copies its bibliography entry where there is one.
- Text or a PDF dropped on the bird starts Add Reference. A library file dropped there opens as the library.
- **Allow Paste…** shows while automatic paste still needs permission.
- The app menu bar shows while a window is open. The Ibis menu has **Copy Version**. **Edit › Redo** repeats an undone citation edit. Help has **Copy Diagnostics**, which still works when the engine does not answer.

## Receipts

A copy that hides the picker shows one glass capsule near the top of the screen:
a check, "Copied", and the citation between the bird's beaks. It never takes
focus, and a long reason wraps. VoiceOver hears the whole sentence.

## VoiceOver

Moving through results reads the row. Holding an arrow key reads the last row when
movement settles. VoiceOver reads the result count after typing, new notices, and
changes to the citation. ⇧↩ reads the reference it added.

## More ways in

A control in Control Center opens the picker. The Services menu takes selected
text. App Intents and Spotlight find references; both start off, each with its
own switch for each library. Every App Intent that reads a library, checks
included, has only those that are on; without one, its error says where the
switch is.

## Updates

Sparkle downloads and verifies an update in the background. Ibis installs it and
relaunches, quietly, once the picker is hidden with no citation in progress and no
window or permission alert is open. No update window opens by itself. Settings ›
General › Updates shows each phase with its one button. A waiting update shows
**Restart to Update** in the menu bar and one picker offer. If macOS dropped the
paste permission during an update, the permission alert opens after the relaunch,
but only when it had been on before.

## Planned

Chosen by the maintainer. The engine owns the citation and what it remembers; the
app owns windows, placement and focus.

- **Edit the citation at the caret:** inside `\cite{…}` or on a Word citation the picker opens with that citation and ↩ replaces it; inside `\cite{a,|}` it inserts only the new key.
- **Typed prefix:** text just before the caret that starts a citation ("(Okafor", "@oka", "\cite{oka") becomes the search and is replaced.
- **Per document:** each document remembers its library and format, falling back to the app's. "In this document" is the first section of an empty search, in an order that never moves while typing.
- **Checking a document is a line in the picker:** with an empty search, the first row reports the document in front ("2 citations aren't in thesis.bib · Fix"). Nothing in the document changes until a fix is accepted.
- **"This page" row:** with a browser in front and an empty search, the page can be added and cited. Today Ibis suggests it only when it is already in the library. Nothing is fetched. Writing to a manager's local port or using the network waits for the maintainer's yes.
- **Link format:** beside APA and LaTeX. With words selected ↩ links them to the DOI or URL; with nothing selected it pastes the title as a link.
- **Passages in the same search:** Closest passages shows a sentence and a nearby PDF page to inspect. Move to a suggestion to cite the reference. Select words in the PDF to cite their page.
- **Peek shows more:** the passage that matched, the person's own notes and highlights, and a reference's story: where it was first cited, read, added and found, all from local data.
- **Citation to PDF:** with the caret on a citation, ⌘O opens the PDF at the cited page, with a quoted passage highlighted.
- **Quote cards:** a passage selected in Preview shares as an image card (quote, citation, DOI) or text, from the Share menu only.
- **A short glow at the caret** after a paste.
- **Small surprises,** behind their switch: "Your year in references" each December, and the bird looks up when "ibis" is typed. All local; no sounds, seasonal icons or confetti.

## Platform building blocks

| Block | Rule |
| --- | --- |
| Windows and toolbars | Use the system window controls and keep working content clear of them. Group related toolbar commands and give the primary action its own place. Keep the window title meaningful to the current view. [Windows](https://developer.apple.com/design/human-interface-guidelines/windows), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) |
| Settings and sidebar | Open Settings with `⌘,`. Settings is a `NavigationSplitView`, as System Settings is: a leading sidebar of panes with search at its top (⌘F), and each pane a grouped `Form` with a section per group. The engine declares panes and rows ([Settings](settings.md)). A search result opens its pane and marks the row. The window is resizable. Use short labels, grouped rows, inset dividers and a detail line where the label needs it. Separate navigation groups with space. [Settings](https://developer.apple.com/design/human-interface-guidelines/settings), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) |
| Search and lists | Name what the field finds, show results on input and make clearing discoverable. Keep row alignment and geometry through hover, focus and selection. [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields), [Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection) |
| Menus and pop-ups | Use short command names and an ellipsis when the command needs more input. Dim unavailable menu commands and use checkmarks for their state. A pop-up shows the current choice from a list of mutually exclusive values. [Menus](https://developer.apple.com/design/human-interface-guidelines/menus), [Pop-up buttons](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons) |
| Popovers and sheets | Keep brief detail adjacent to the control that opened it. Use a window-modal sheet for a scoped task. Use a panel when the person needs to watch the results while editing. Give modal tasks one clear route to finish and one to cancel. [Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers), [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets) |
| Buttons and selection controls | Use a distinct style for the primary action. Use switches for prominent on/off settings, checkboxes for independent choices and radio buttons when a few exclusive options benefit from being shown together. [Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons), [Toggles](https://developer.apple.com/design/human-interface-guidelines/toggles) |
| Status and empty states | Use inline status for ordinary feedback and reserve alerts for critical information that needs an answer. Give a blank screen one clear next step. Use words or symbols as well as colour. [Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback), [Writing](https://developer.apple.com/design/human-interface-guidelines/writing) |
| Materials and colour | Place system material at the window or floating control layer. Keep content legible over it. Use semantic system colours and preserve their meaning in each appearance. [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Color](https://developer.apple.com/design/human-interface-guidelines/color), [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) |
| Motion | Make transitions brief and interruptible. Keep focus and selection instant. Under Reduce Motion, use a short fade or show the end state immediately. [Motion](https://developer.apple.com/design/human-interface-guidelines/motion) |

## macOS reference measurements

These are Apple reference values, measured at 1× on macOS 27.2.1 on 2026-11-26. Use the
current system when reviewing a change. AppKit
values come from [`macos-metrics.swift`](../macos-metrics.swift) and
[`macos-controls.swift`](../macos-controls.swift). Use AppKit and SwiftUI for native control metrics.

### Type

| macOS style | Size / line (pt) | Weight |
| --- | --- | --- |
| Large Title | 26 / 32 | Regular |
| Title 1 | 22 / 26 | Regular |
| Title 2 | 17 / 22 | Regular |
| Title 3 | 15 / 20 | Regular or emphasised Semibold |
| Headline | 13 / 16 | Bold |
| Body | 13 / 16 | Regular |
| Callout | 12 / 15 | Regular |
| Subheadline | 11 / 14 | Regular |
| Footnote and captions | 10 / 13 | Regular or Medium |

Apple recommends 13 pt by default and a 10 pt minimum for custom type on
macOS. Use the system text styles.
See [Typography](https://developer.apple.com/design/human-interface-guidelines/typography)
and [Ibis accessibility](foundations.md#accessibility).

### Spacing and controls

| Reference | Measurement (pt) |
| --- | --- |
| Push button and pop-up heights | 16 mini, 20 small, 24 regular, 28 large |
| Search field heights | 24 small, 25 regular, 28 large |
| Menu | 24 row, 10 extra padding total, 11 separator |
| Plain window title bar | 32 high, close button 14 × 14 at (9, 9) |

### Semantic colours

These AppKit readings describe the reference appearances. Use the semantic
colour in the app.

| AppKit colour | Light | Dark |
| --- | --- | --- |
| Label | Black 84.7% | White 84.7% |
| Secondary label | Black 49.8% | White 54.9% |
| Tertiary label | Black 25.9% | White 24.7% |
| Separator | Black 10% | White 12% |
| Quaternary system fill | Black 2.7% | White 2.7% |
| Window background | `#FFFFFF` | `#1E1E1E` |
| Default accent | `#007AFF` | `#007AFF` |
| Keyboard focus indicator | `#0067F4` at 49.8% | `#1AA9FF` at 49.8% |
| System green, yellow, red | `#34C759`, `#FFCC00`, `#FF383C` | `#30D158`, `#FFD600`, `#FF4245` |
| System orange and blue | `#FF8D28`, `#0088FF` | `#FF9230`, `#0091FF` |

## Review a change against the Mac

1. Name the system counterpart and read its HIG page. Check its behaviour in
   the running system at the relevant control size and appearance.
2. Use the standard AppKit or SwiftUI control where it fits. Measure a missing reference before choosing
   new metrics. Record the source and macOS version alongside the reference.
3. Review the smallest window with an invented long German title, many authors
   and Arabic text. Include light and dark appearances, right-to-left layout,
   Larger Text, 200% text, Increase Contrast, Reduce Transparency and Reduce
   Motion. Check that keyboard focus stays visible and the next key works as
   soon as the control appears.
4. Exercise the visible outcomes with platform UI checks and VoiceOver. Give any custom
   part [a written reason](../patterns.md#native-or-standard-first-custom-only-with-a-written-reason).
5. On a major macOS release and its first point release, rerun the AppKit
   measurement scripts, recapture System Settings, Spotlight and a system menu,
   and reread the linked HIG pages. Update changed references alongside the
   corresponding shared part.
