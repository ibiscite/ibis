# macOS design guide

Use the Mac’s own controls and interaction patterns as the reference for Ibis.
Spotlight is the reference for the picker, System Settings for searchable
grouped forms, and Finder for window-modal tasks. The reference measurements
on this page come from macOS 27.2.1 on 2026-11-26. Use the current system when
reviewing a change. Ibis’s product rules and recorded departures are in the
[design index](../design.md). Apple’s platform guidance is in
[Designing for macOS](https://developer.apple.com/design/human-interface-guidelines/designing-for-macos).

On the Mac, Ibis is a native AppKit/SwiftUI app
([0065](../decisions/0065-one-warm-engine-thin-shells.md), amended
2026-11-26): there, use Apple's standard controls at their own metrics rather
than measuring and copying them. Windows (WinUI 3) and Linux (GTK 4 with
libadwaita) follow in that order under [0066](../decisions/0066-native-shells-use-system-parts.md)
and the [native cutover policy](../decisions/0065-one-warm-engine-thin-shells.md#tauri-maintenance-and-native-cutover).

### The native recipe

The [native app](../../native/macos/README.md) is layout over the system's own
parts ([0066](../decisions/0066-native-shells-use-system-parts.md)). It draws
nothing that macOS already draws.

- **Window:** a non-activating `NSPanel` on Liquid Glass (`NSGlassEffectView`),
  and an opaque window under Reduce Transparency. Like Spotlight it closes when
  focus leaves it, except while its details popover or the library chooser is
  open. Its corners are 26 pt. Increase
  Contrast adds a separator outline. The app targets macOS 26 and later: any
  API newer than 26 goes through a shared part with an availability check
  (`SystemGlass`, `.systemGlass(corner:)`), never a screen alone.
- **Content:** SwiftUI. It uses standard buttons (`.borderedProminent`,
  `.borderless` and `.link`), `Menu`, `Picker`, popovers, `ProgressView`,
  `ContentUnavailableView`, `Form` with the grouped style and
  `NavigationSplitView`. Text fields that need exact focus and caret control
  are `NSTextField`s.
- **Colour and symbols:** semantic system colours and the person's accent.
  Icons are SF Symbols. The bird is the brand's: the menu bar, the app icon
  and, by default, the search field. The search field shows the colour bird by
  default, on the icon column; Settings › Appearance offers the magnifying glass
  or none (the maintainer, 2026-11-28). More appearance choices later, in the
  spirit of Alfred's themes.
- **Menus:** Actions (⌘K), the format menu and row menus are `NSMenu`s, opened
  at the control that owns them, with system section headers.
- **Grid:** one scale multiplies every size, so Larger Text and ⌘+ scale the
  whole picker. One grid (`PickerGrid`) sets every x: icons, section headings
  and the footer start on `edge` (18 pt); the search glyph, kind symbols and
  status symbol share the 30 pt icon column; the query, hint, titles and
  bylines start on `title` (58 pt); the selection fill keeps `rowInset` (8 pt).
  Review shots fail when the glyph and the first row's icon, or the query and
  its title, differ by more than half a point. On a short display, the
  results viewport takes the space left after search, status and delivery.
  After the engine accepts an arrow key move, a clipped row scrolls fully into
  view at the nearest edge. Moving to a row already in view keeps the scroll position.
- **Type on glass:** named styles in `PickerGrid` set the font and ink for
  the picker and Peek. Text starts at 12 pt. Headings, bylines, dates and
  notices use quiet ink derived from the system label and kept opaque over
  glass. Settings blends its quiet ink against the Settings card. On the selection,
  the system accent determines which ink has stronger contrast. Inline text
  actions use medium-weight label ink with an underline. Filled buttons and
  menu controls keep their native cues.
- **Footer:** the footer stays while a library is ready. The citation uses
  primary text on the panel's own glass. Pending references use the quiet
  style, and the count includes added references. The delivery button owns
  the ↩ key cap. A click opens Details for one reference and the references
  menu for several. The delivery button falls back to one word ("Paste",
  "Copy") rather than clip, reads "Copy Citation ⌥↩" while Option is held, and
  sits beside a labelled "Actions ⌘K". Without a citation, the bar shows a
  disabled Copy Citation action. A removal says "Removed Vale · Undo ⌘Z"
  for four seconds.
- **Empty states:** a search that misses keeps the previous results height and
  offers Clear Search and Open Library. Before a library is chosen, the search
  field says “Choose a library to search” and typing opens the chooser. When
  the saved file is unreadable, the picker names it and offers Choose Library.
  When the file is missing, Find File opens the file chooser for the saved
  library. A library file dropped from Finder opens as the chooser would open it. Peek
  follows ↑ and ↓.
- **Review:** `scripts/native-macos.sh shots --before origin/main` makes one
  offline [gallery](../../native/macos/README.md) with light and dark captures
  of the picker, Settings and first run, including Settings at Larger Text,
  with Increase Contrast, in a right-to-left layout and after a failed engine
  read. The captures use invented data. The command checks column alignment
  and measures text from every composited PNG against a 4.5:1 floor. In
  General it also checks that the Open at login supporting text reaches
  4.5:1 and stays at or below 70% of its label’s contrast, including with
  Increase Contrast. See the
  [departures table](../design.md#where-ibis-departs-from-macos) for any
  system-drawn text the checker excludes.

### Native app direction

The bar is the best app on the Mac ([0066](../decisions/0066-native-shells-use-system-parts.md)
point 7): each screen is compared with Apple's own apps (Spotlight, Finder,
System Settings, Preview) and is not finished while one of them does the same
thing better.

The maintainer chose these from A/B mock-ups on 2026-11-28 (round four). Each
item below is an issue in the tracking issue's **Backlog**, built in that
order; this page stays the design they follow.

- **Opening Ibis shows the picker** (the maintainer, 2026-11-30,
  [#2339](https://github.com/ibiscite/ibis/issues/2339)). Open Ibis from
  Applications to show the picker, including when Ibis is already running.
  With no library found, the picker offers sample references: Return starts
  a practice citation inside Ibis, and **Use Your Own Library** opens the
  chooser. macOS asks for paste permission at the first real paste. Decision
  [0071](../decisions/0071-native-consolidation.md) point 3 extends practice
  to the person's own library, listing the libraries Ibis found and ending by
  teaching the shortcut ([#2363](https://github.com/ibiscite/ibis/issues/2363)). Open at
  Login starts Ibis quietly in the menu bar. If Settings is the main window,
  clicking Ibis in the Dock brings Settings forward.
- **Settings open on General.** On 2026-11-30 the maintainer chose General as
  the opening pane. The working shortcut and its status appear on the shortcut
  row, paste readiness on the paste row, and the current and saved sources on
  the Library row. General groups the shortcut, paste access and startup
  choices. Settings has five panes, each added once it has content: General,
  Citations, Libraries, Appearance, and AI Apps and Command Line. Citations
  lists the apps and sites Ibis has learned and Libraries lists every library
  with its status; each app or library is a row in its pane, never a sidebar
  entry ([0071](../decisions/0071-native-consolidation.md) point 2). Depth
  sits behind each row's **Details…**, and search finds every option.
- **Your clipboard comes back:** a pasted citation is marked transient so
  clipboard managers skip it. Restoring what you had copied waits for a
  setting, off by default: no signal says when the app has read the paste,
  and restoring too early would paste the old contents
  ([delivery](delivery.md)).
- **The opening key is a chord** (as ⌥ Space is), offered with an
  alternative when it is taken.
- **Selected words start the search:** in a Mac app that can receive Paste,
  a short selection fills the picker's search when it opens. Type to replace
  that query. If you leave it untouched, it clears when the picker closes.
- **Shortcuts on from the start; Spotlight asked once per library**
  (the maintainer, 2026-11-28, after Sol and Astra noted that Spotlight makes
  unpublished titles findable outside Ibis): when a library is first added,
  one switch asks whether its references show in Spotlight on this Mac.
  Settings can change it per library.
- **Checking a document is a line in the picker:** with an empty query, the
  first row reports the document in front (“2 citations aren’t in
  thesis.bib · Fix”); ↩ opens the findings, where each fix is accepted on its
  own, and nothing in the document changes until it is.
- **Agent suggestions wait in one review list** (optional AI): each with
  before and after, Accept, Reject and Undo; nothing changes until accepted.
- **More ways in:** a Cite control in Control Center, a Services item for
  selected text, and a short glow at the caret after a paste, beside the menu
  bar item.
- **Three places, three jobs** (finding and reading, the same day): the
  picker cites, Peek glances, and the Library and reader open only when asked
  for. Ibis stays in the menu bar until the Library or reader opens; then it
  shows in the Dock and ⌘-Tab, and leaves again when they close.
- **Peek shows everything useful at once:** the first page, the passage that
  matched with its page, the person's own notes and highlights, and where it
  is already cited, read by VoiceOver as one summary.
- **Passages are found in the same search:** matches inside PDFs appear as
  “In the text” with the sentence and page; ↩ cites with that page.
- **Ibis has its own quick reader:** a normal Mac window that opens at the
  page, with contents and highlights; selected text cites with its page or
  quote. Pages are drawn in the isolated renderer
  ([0036](../decisions/0036-reader-trust-boundary.md)), never by a PDF parser
  beside the library; Open in Preview stays one click away.
- **The Library window is a workspace for writing:** lists by job first
  (This document, Reading now, Added this week, Needs a fix, Suggestions),
  then each manager's collections and files. Agent suggestions and document
  reports live there.

The menu bar starts with **Open Ibis** and the working shortcut. It offers a
route to Shortcuts when registration fails. Its Library section shows the
confirmed source and offers Open Library when available, Choose Library for
setup, or one recovery for an unavailable source. The menu bar button speaks
the same source status. **Allow Paste…** appears when automatic paste is on and
macOS still needs consent. Settings and About follow, and Quit is last.

Quality-of-life choices (the maintainer, 2026-11-28, all twelve as proposed).
The engine owns the citation and what it remembers; the app owns windows,
placement and focus.

- **Placement:** the picker opens in Spotlight's place on the screen being
  written on; a drag moves it there for that display. Reset Picker Position
  is in the menu bar menu and on a long press of the bird. If the search
  field at the saved position falls off screen, the picker opens at the centre.
- **Click away keeps the draft:** the search, added references and their
  details, selected row and one-time format return if the shortcut is pressed
  less than 10 minutes after the picker hides. One line says “Where you left
  off, 3 minutes ago · Start Over ⌘⌫”. Clicking away, toggling the picker closed, or Esc when nothing
  remains to close or clear hides it. Closing Peek or the details popover
  leaves it open. Start Over or a successful copy or paste clears the draft.
- **Keep Open** (⌘K): a small floating picker beside the document that stays
  across pastes; ↩ pastes and clears, a pin shows in the field, Esc closes it.
- **Edit the citation at the caret:** inside `\cite{…}` or on a Word citation
  the picker opens with that citation and ↩ replaces it; inside `\cite{a,|}`
  it inserts only the new key.
- **Typed prefix:** text just before the caret that starts a citation
  (“(Okafor”, “@oka”, “\cite{oka”) becomes the search and is replaced.
- **Browser sites:** the page address comes from Accessibility, with no new
  permission; each site keeps its own format, storing only the host.
- **Per document:** each document remembers its library and format, falling
  back to the app's; “In this document” is the first section with an empty
  search, in an order that never moves while typing.
- **Unreadable library:** the last good copy stays searchable and citable,
  under one line naming the cause and the fix (“Zotero is syncing · showing
  the copy from 9:12 · Open Zotero”).
- **Drag and drop:** a row dragged out drops the citation in the target's
  format, ⌥ drops the PDF; a PDF, DOI or title dropped in is searched for.
- **“This page” row:** with a browser in front and an empty search, the page
  (title, site, date read, from the window, nothing fetched) can be added and
  cited. Writing to a manager's local port or any network use waits for the
  maintainer's yes.
- **Link format:** beside APA and LaTeX; with words selected ↩ links them to
  the DOI or URL, with nothing selected it pastes the title as a link. In this
  format the selection is the link text, not the search.
- **Small surprises, rare and quiet,** behind their switch: a short note at
  milestones (the 100th citation, a reference list passing 200), “Your year in
  references” each December in the Library, and the bird looks up when “ibis”
  is typed. All local; no sounds, seasonal icons or confetti.
- **Built without asking:** a display unplugged moves the picker to the
  remaining one; an app that can't take text makes the button Copy and says
  why first; switching apps never pastes into the wrong window; Secure
  Keyboard Entry is named when it blocks the shortcut; a library still
  downloading shows its progress; a `.bib` with broken entries loads the rest
  and lists the lines; a retracted item says so before it is cited; a
  scannable placeholder format for Scrivener and Ulysses; full screen, Spaces
  and Stage Manager are checked on each review.

Sharing and sources (the maintainer, 2026-11-28, all eight as proposed):

- **DOI links in pastes:** in rich-text apps the citation and every
  bibliography entry link to the DOI or URL; plain text and LaTeX stay plain;
  one switch per app.
- **Pasted DOI lookup** ([0069](../decisions/0069-doi-lookup.md)): a missing
  DOI gets one “Look up” row, asked once, sending only the DOI to `doi.org`.
- **Share menu:** Share… on a row, the references menu and a document's list
  opens the system share sheet with Reference and link, PDF, or Reading pack,
  all built on `ibis share`, plus Copy Link.
- **Reading packs, clean by default:** PDFs named “Author Year – Title.pdf”,
  `references.bib`, `references.ris` and a contents page; own notes and
  highlights only when ticked.
- **Quote cards:** a passage selected in the reader shares as an image card
  (quote, citation, DOI) or text, from the Share menu only.
- **A reference's story in Peek:** newest first, where it was first cited,
  read, added and found, all from local data.
- **Time locators:** video and audio take a time where books take a page
  (“12:34”); “This page” on a video offers the current time.
- **Citation to PDF:** with the caret on a citation, ⌘O opens the PDF in the
  reader at the cited page, with a quoted passage highlighted.

## What the interface does

- **The picker is a launcher.** Keep the field, results and delivery in that
  order. Show results while typing, keep keyboard focus visible and keep the
  search and first result in place as details open. A result always shows its
  title and the metadata that distinguishes similar works. Selection changes
  paint only. Compact and Comfortable change the density of every row in the
  list. See [Picker](picker.md) and [0062](../decisions/0062-closed-parts-owned-space-fitted-layers.md).
- **Content leads.** Let type, alignment and space establish hierarchy. Give
  each surface one paint owner and each container ownership of the gaps and
  dividers between its children. Keep a single floating layer open and fit it
  to the region it belongs to. The result of a Settings search stays visible
  when its form settles. See [0062](../decisions/0062-closed-parts-owned-space-fitted-layers.md).
- **Make commands discoverable from the keyboard and pointer.** Show a
  command’s key beside its control and include the command in the appropriate
  menu. Preserve the Mac’s standard key equivalents and modifier order
  (⌃⌥⇧⌘). Support Full Keyboard Access and give controls a visible press
  state and meaningful accessible names. See [Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards).
- **Follow the person’s appearance and accessibility settings.** Follow the
  system accent, contrast, transparency and motion by default. Ibis offers its
  own System, Light and Dark appearance choice. **Larger Text scales the whole
  interface proportionally**, including words, rows, controls, icons and
  spacing, in the picker and Settings. Apply one scale at the root. Check
  scrolling, focus and control access at 200% text as well. See the amended
  answer in [0062](../decisions/0062-closed-parts-owned-space-fitted-layers.md)
  and Apple’s [Accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility).
- **VoiceOver follows the picker.** Moving through results reads the title and
  first author. Holding an arrow key reads the latest selection when movement
  settles. VoiceOver reads the result count after typing, new notices and
  changes to the citation, including Undo and Start Over. Tab reads the
  reference it added.
- **Updates apply when nobody is using Ibis.** Sparkle downloads and verifies
  an update in the background. Ibis installs it and relaunches, quietly, once
  the picker is hidden with no citation in progress and no Settings, Library or
  About window, shortcut recording or permission card is open. **Restart to
  Update** in the menu bar applies it at once when the picker is closed and no
  citation is in progress. If macOS dropped the paste permission during the
  update, the permission card opens after the relaunch, but only when the build
  it updated from had recorded the permission as on; otherwise the person turns
  Ibis on again in Accessibility. See [0019](../decisions/0019-updates.md).

## Platform building blocks

| Block | Rule | Current Tauri owner |
| --- | --- | --- |
| Windows and toolbars | Use the system window controls and keep working content clear of them. Group related toolbar commands and give the primary action its own place. Keep the window title meaningful to the current view. [Windows](https://developer.apple.com/design/human-interface-guidelines/windows), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) | `panel.rs`, `settings_window.rs`, `ui/Frame`, `ui/Window.css` |
| Settings and sidebar | Open Settings with `⌘,`. Keep its leading sidebar with search. Use short labels, grouped rows, inset dividers and a detail line where the label needs it. Separate navigation groups with space. [Settings](https://developer.apple.com/design/human-interface-guidelines/settings), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) | `ui/SideNavigation`, `ui/SettingsSearch`, `Section`, `Group` and `Row` in `ui/Layout.tsx` |
| Search and lists | Name what the field finds, show results on input and make clearing discoverable. Keep row alignment and geometry through hover, focus and selection. [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields), [Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection) | `ui/SearchBar`, `ui/Option`, `ui/Band` |
| Menus and pop-ups | Use short command names and an ellipsis when the command needs more input. Dim unavailable menu commands and use checkmarks for their state. A pop-up shows the current choice from a list of mutually exclusive values. [Menus](https://developer.apple.com/design/human-interface-guidelines/menus), [Pop-up buttons](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons) | `ui/Menu`, `ui/PopupButton`, `ui/Layer`, native `menu_bar.rs` |
| Popovers and sheets | Keep brief detail adjacent to the control that opened it. Use a window-modal sheet for a scoped task. Use a panel when the person needs to watch the results while editing. Give modal tasks one clear route to finish and one to cancel. [Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers), [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets) | `ui/Drawer`, `ui/Sheet`, `ui/ViewFrame`, `ui/layers` |
| Buttons and selection controls | Use a distinct style for the primary action. Use switches for prominent on/off settings, checkboxes for independent choices and radio buttons when a few exclusive options benefit from being shown together. [Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons), [Toggles](https://developer.apple.com/design/human-interface-guidelines/toggles) | `ui/Button`, `ui/IconButton`, `ui/Switch`, `ui/Segmented` |
| Status and empty states | Use inline status for ordinary feedback and reserve alerts for critical information that needs an answer. Give a blank screen one clear next step. Use words or symbols as well as colour. [Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback), [Writing](https://developer.apple.com/design/human-interface-guidelines/writing) | `ui/NoticeSlot`, `ui/Status`, `ui/ChoiceList`, `ui/UndoNotice` |
| Materials and colour | Place system material at the window or floating control layer. Keep content legible over it. Use semantic system colours and preserve their meaning in each appearance. [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Color](https://developer.apple.com/design/human-interface-guidelines/color), [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) | `native_feel.rs`, `nativeAccent.ts`, `--layer-base`, `--layer-overlay`, `--layer-view` |
| Motion | Make transitions brief and interruptible. Keep focus and selection instant. Under Reduce Motion, use a short fade or show the end state immediately. [Motion](https://developer.apple.com/design/human-interface-guidelines/motion) | `--dur-*`, `--ease-*`, `ui/Overlay`, `ui/ViewFrame` |

In the Tauri shell, the picker’s window uses native material. `native_feel`
uses Liquid Glass on supported systems, falls back to popover vibrancy where
appropriate and uses an opaque surface with Increase Contrast or Reduce
Transparency. The WKWebView uses a surface tint for readable text and its
overlay blur samples the app’s own content. Settings is opaque. In an
AppKit/SwiftUI shell, use the platform’s control styles, materials and scroll
edge effects directly. The same hierarchy and accessibility rules apply.

## macOS reference measurements

These are Apple reference values, measured at 1× on macOS 27.2.1. AppKit
values come from [`macos-metrics.swift`](../macos-metrics.swift) and
[`macos-controls.swift`](../macos-controls.swift). Capture values come from
System Settings. Ibis’s implemented values live in
[`tokens.css`](../../apps/desktop/src/tokens.css). For native controls, let
AppKit or SwiftUI supply the metrics for the running system.

### Type

| macOS style | Size / line (pt) | Weight | Ibis role where applicable |
| --- | --- | --- | --- |
| Large Title | 26 / 32 | Regular | |
| Title 1 | 22 / 26 | Regular | Search |
| Title 2 | 17 / 22 | Regular | Lead |
| Title 3 | 15 / 20 | Regular or emphasised Semibold | Title |
| Headline | 13 / 16 | Bold | |
| Body | 13 / 16 | Regular | Body |
| Callout | 12 / 15 | Regular | Label |
| Subheadline | 11 / 14 | Regular | |
| Footnote and captions | 10 / 13 | Regular or Medium | |

Apple recommends 13 pt by default and a 10 pt minimum for custom type on
macOS. Both Ibis shells follow Ibis’s readability floor, target sizes and
contrast rules.
See [Typography](https://developer.apple.com/design/human-interface-guidelines/typography)
and [Ibis accessibility](foundations.md#accessibility).

### Spacing and controls

| Reference | Measurement (pt) | Source |
| --- | --- | --- |
| Push button and pop-up heights | 16 mini, 20 small, 24 regular, 28 large | AppKit |
| Search field heights | 24 small, 25 regular, 28 large | AppKit |
| Settings switch | 36 × 16, thumb about 22 × 14 | Capture |
| Menu | 24 row, 10 extra padding total, 11 separator | AppKit |
| Plain window title bar | 32 high, close button 14 × 14 at (9, 9) | AppKit |
| System Settings toolbar | 52 high, title 15 bold, window buttons centred at 25 | Capture |
| Sidebar | About 232 wide including 10 inset. Row pitch 32 medium, 24 small, 40 large. Icon 20 with an 8 gap. Groups add about 12. | Capture and AppKit source list |
| Settings content and cards | 20 margin, radius about 10, quaternary grouped fill, 10 between cards | Capture |
| Settings section heading | 13 semibold primary, about 8 above the card and 30 below the preceding card | Capture |
| Settings row | 10 side inset, inset hairline divider, about 38 for one line, 52–58 with detail, 49 with icon and chevron | Capture |

Spotlight’s result row pitch, the menu’s padding split, and popover and menu
corners and shadows still need measurements. `NSSwitch.sizeToFit` reported
54 × 24 across control sizes, so the mini Settings switch uses the capture as
its reference.

### Semantic colours

These AppKit readings describe the reference appearances. Use the semantic
colour in native controls and the matching role in the web interface.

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

Ulysses and System Settings were also observed on the reference Mac. Ulysses
uses a strong title and quiet preview to organise its list, groups related
toolbar controls, and separates sidebar groups with space. System Settings
uses that same sidebar grouping and gives each form row a standard control.
Those patterns transfer to the picker’s bylines, the Settings sidebar and the
grouping of controls around the search field.

## Review a change against the Mac

1. Name the system counterpart and read its HIG page. Check its behaviour in
   the running system at the relevant control size and appearance.
2. Use a shared part or semantic token in Tauri and a standard control in
   AppKit/SwiftUI where it fits. Measure a missing reference before choosing
   new metrics. Record the source and macOS version alongside the reference.
3. Review the smallest window with an invented long German title, many authors
   and Arabic text. Include light and dark appearances, right-to-left layout,
   Larger Text, 200% text, Increase Contrast, Reduce Transparency and Reduce
   Motion. Check that keyboard focus stays visible and the next key works as
   soon as the control appears.
4. Use the Tauri design and ownership tests for shared tokens and the canvas
   for behaviour it can observe. Exercise the same visible outcomes with
   platform UI checks and VoiceOver in a native shell. Record any deliberate
   departure in [Design](../design.md#where-ibis-departs-from-macos).
5. On a major macOS release and its first point release, rerun the AppKit
   measurement scripts, recapture System Settings, Spotlight and a system menu,
   and reread the linked HIG pages. Update changed references alongside the
   corresponding shared part or token.
