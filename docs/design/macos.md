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
libadwaita) follow in that order under [0066](../decisions/0066-native-shells-use-system-parts.md).

### The native recipe

The [native app](../../native/macos/README.md) is layout over the system's own
parts ([0066](../decisions/0066-native-shells-use-system-parts.md)). It draws
nothing that macOS already draws.

- **Window:** a non-activating `NSPanel`. Like Spotlight it closes when
  focus leaves it, except while its details popover or the library chooser is
  open. The picker and Peek share AppKit's active popover material and a
  continuous window corner. Inner surfaces use concentric corners. The
  system draws anchored popovers. Reduce Transparency and Increase Contrast
  follow the system. The app targets macOS 26 and later.
- **Content:** SwiftUI. It uses standard buttons (`.borderedProminent` for
  the one default action, `.bordered` otherwise), `Menu`, `Picker`, popovers, `ProgressView`,
  `ContentUnavailableView`, `Form` with the grouped style and
  `NavigationSplitView`. Text fields that need exact focus and caret control
  are `NSTextField`s.
- **Colour and symbols:** semantic system colours and the person's accent.
  Icons are SF Symbols. The bird is the brand's: the menu bar, the app icon
  and, by default, the search field. The search field shows the colour bird by
  default; Settings › Picker offers the magnifying glass or none (the
  maintainer, 2026-11-28, confirmed 2026-12-03). Layout places the icon
  against the search text, on its baseline and optical centre at every text
  size and in both directions, never by offsets tuned to one size. More
  appearance choices later, in the spirit of Alfred's themes.
- The picker uses the [shared regions](picker.md#native-macos-app). The Standard frame is 640 pt wide and fits its content up to 432 pt. It grows downward and keeps a 16 pt margin on the usable display. A drag on the header remembers the position for that display. Commands offers **Larger Picker**. Settings has Compact, Standard and Large presets. Text Size scales picker type, rows, symbols and companion surfaces together. Arrow navigation scrolls the highlighted row into view.
- The search header holds a system search field with Clear and an aligned leading icon. The formatted citation occupies one line in the Liquid Glass shelf beneath the results, with the count by the beak for several chosen references. The shelf opens a popover with the full citation, bibliography entry and reference edits. Format leads the separate footer row. Commands and delivery trail, with Paste prominent when available. Option+Return copies. The command list uses the same window.
- Picker and Peek use the active system popover material. Metadata Peek keeps the picker focused. An [embedded PDF](inspector-and-reader.md#pdf-in-mac-peek) takes the keyboard when the reader is chosen.
- Click the shelf, press ⌘I, or Tab to the shelf and press Return. In the popover, arrows reach each reference, Return edits it, Option+Left or Right reorders, and Delete removes it. ⌘L still edits the locator for the current reference from search. ⌘E restores the last confirmed citation, and the menu bar lists up to five citations to re-copy while the engine is running.
- The current format name opens an inline mode at the same picker width. Search filters the styles, and the citation and bibliography preview sit to the right. **Why this format?** stays in Format Options and Commands. Click **Commands**, press ⌘K or type `>` to open the same list. ⇧⌘F opens Format. ⌘/ opens grouped keyboard help, and holding ⌘ reveals keycaps in place.
- The engine names a blocked library and provides its recovery. The card owns the window body and hides search and delivery. A failed refresh with usable data appears under search. A citation problem or unexpected copy fallback appears beside the preview. **No matches** keeps its heading. A copy receipt names ⌘V, and a removal offers Undo for eight seconds.
- Settings opens at 760 × 540 pt with a 560 × 400 pt minimum and a 240 pt sidebar. General, Picker, Citing, Libraries and Connections & Privacy hold the preferences, with About in the bottom section. Welcome opens at 520 × 440 pt.
- The [review gallery](picker.md#review-scenarios) uses the same ten scenarios and invented library as the shared review list. `--all` also runs the Larger Text, Increase Contrast, right-to-left and engine failure cases. The contrast checker measures the composited PNGs. See the [departures table](../design.md#where-ibis-departs-from-macos) for system-drawn text excluded by the checker.

### Native app direction

The bar is the best app on the Mac ([0066](../decisions/0066-native-shells-use-system-parts.md)
point 7): each screen is compared with Apple's own apps (Spotlight, Finder,
System Settings, Preview) and is not finished while one of them does the same
thing better.

The maintainer chose these from A/B mock-ups on 2026-11-28 (round four). Each
item below is an issue in the tracking issue's **Backlog**, built in that
order; this page stays the design they follow.

- **Opening Ibis shows the picker** (the maintainer, 2026-11-30,
  [#2339](https://github.com/ibiscite/ibis/issues/2339)), except on first run,
  when no library is saved: then the [Welcome window](choice-screens.md#welcome-window)
  opens instead (the maintainer, 2026-12-04). Open Ibis from
  Applications to show the picker, including when Ibis is already running.
  With no library found, the picker offers sample references: Return starts
  a practice citation inside Ibis, and **Use Your Own Library** opens the
  chooser. macOS asks for paste permission at the first real paste. Decision
  [0071](../decisions/0071-native-consolidation.md) point 3 extends practice
  to the person's own library, listing the libraries Ibis found and ending by
  teaching the shortcut ([#2363](https://github.com/ibiscite/ibis/issues/2363)). Open at
  Login starts Ibis quietly in the menu bar. If Settings is the main window,
  clicking Ibis in the Dock brings Settings forward.
- **Settings opens on General the first time.** The working shortcut and
  startup choices are on General. Citing shows paste access and the formats
  remembered for apps and sites. Libraries shows the current and saved
  sources. An app or library opens its own detail page from its row, and
  search finds settings across the sidebar. See the [shared Settings layout](layout.md#settings-keeps-every-option-grows-by-drill-down).
- **Your clipboard comes back:** a pasted citation is marked transient so
  clipboard managers skip it. **Restore the clipboard after pasting**, off by
  default, puts back what you had copied a second after the paste: no signal
  says when the app has read the paste, and restoring too early would paste
  the old contents ([delivery](delivery.md)).
- **The opening key is a chord** (as ⌥ Space is), offered with an
  alternative when it is taken.
- **Selected words start the search:** in a Mac app that can receive Paste,
  a short selection fills the picker's search when it opens. Type to replace
  that query. If you leave it untouched, it clears when the picker closes.
- **Shortcuts on from the start.** Spotlight starts off. A switch in Library
  settings enables it for each library on this Mac.
- **Checking a document is a line in the picker:** with an empty query, the
  first row reports the document in front (“2 citations aren’t in
  thesis.bib · Fix”); ↩ opens the findings, where each fix is accepted on its
  own, and nothing in the document changes until it is.
- **AI additions are visible.** A receipt names the app and reference and
  offers Undo. Unverified metadata gets one confirmation with the app,
  reference, reason and destination. The menu bar and Settings › AI Apps
  show the review count. Keep, Remove and Keep All act on additions that are
  already citable.
- **Check Citations** displays clipboard citations in the picker. Rows show
  whether the citation is in the library, differs from the record, was
  found online or could not be found. Fix applies the supported correction,
  Add saves a verified online match, and Copy Corrected Text preserves
  the surrounding prose.
- **More ways in:** a Cite control in Control Center, a Services item for
  selected text, and a short glow at the caret after a paste, beside the menu
  bar item.
- **Three places, three jobs** (finding and reading, the same day): the
  picker cites, Peek glances, and the Ibis window and reader open when asked
  for. A titled window brings Ibis to the Dock and ⌘-Tab. Closing the last
  titled window returns Ibis to the menu bar.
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
- **The Ibis window is a workspace for writing:** an AppKit split view and
  toolbar hold [document tasks, Cited and Share](../design.md#the-ibis-window).
  Add Reference is available from the window toolbar, Welcome, Commands and the menu bar.

The menu bar starts with **Open Ibis** and the working shortcut, followed by
**Add Reference…** and **Open Ibis Window**. It offers a route to Shortcuts when
registration fails. Recent Citations copies the selected citation. Hold Option
to copy its bibliography entry where available. The Library section names the
confirmed source and offers Open, Reload, Switch Library, or a recovery action.
**Allow Paste…** appears when automatic paste still needs consent, and Pause AI
Access appears when an assistant is connected. Settings and Quit end the menu.

The app menu bar, shown while an Ibis window is open, has the Ibis, Edit,
Window and Help menus. The Ibis menu offers **Copy Version**, which copies
the app version and build commit on one line. **Edit › Redo** repeats the
last undone citation edit in the picker (⇧⌘Z). Help holds **Welcome to Ibis**, which opens the Welcome window at
its first step, and **Copy Diagnostics**, which copies the engine's offline
report with the app's own facts and shows “Diagnostics copied”. When no engine
answers it still copies the app's facts, updater facts included, in the
same lines, rendered by the engine code linked into the app.

Quality-of-life choices (the maintainer, 2026-11-28, all twelve as proposed).
The engine owns the citation and what it remembers; the app owns windows,
placement and focus.

- **Placement:** the picker opens in Spotlight's place on the screen being
  written on; a drag moves it there for that display. Reset Picker Position
  is in Commands and on a long press of the search bird. If the search
  field at the saved position falls off screen, the picker opens at the centre.
- **Click away keeps the draft:** the search, added references and their
  details, selected row and one-time format return if the shortcut is pressed
  less than ten minutes after the picker hides. Commands offers Start Over,
  and a changed destination app gets a short Start Over hint. Clicking away,
  toggling the picker closed or pressing Esc on an empty search hides it. Closing Peek or the details popover
  leaves it open. Start Over or a successful copy or paste clears the draft.
- **Keep Open** (planned): a small floating picker beside the document that stays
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
- **Drag and drop:** drag a row out to drop the citation in the target's
  format. Hold ⌥ to drop the PDF.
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
- **Add references** ([0078](../decisions/0078-reference-addition-providers.md)):
  start with an identifier, web URL, legal citation, reference text, or title
  in the picker or the Ibis window. Drop a PDF on either window or the menu
  bar bird. The picker shows the citation, then the exact addition for the selected destination.
  It offers Cite Existing when that destination already holds the reference,
  and Undo after saving when the destination supports it.
- **Share menu:** Share… on a row, the references menu and a document's list
  opens the system share sheet with Reference and link, PDF, or Reading pack,
  all built on `ibis pack`, plus Copy Link.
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
- **Make commands discoverable from the keyboard and pointer.** Put every
  command in the appropriate menu with its key equivalent, and name the key in
  the control’s help tag. Preserve the Mac’s standard key equivalents and modifier order
  (⌃⌥⇧⌘). Support Full Keyboard Access and give controls a visible press
  state and meaningful accessible names. See [Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards).
- **Follow the person’s appearance and accessibility settings.** Follow the
  system accent, contrast, transparency and motion by default. Ibis offers its
  own System, Light and Dark appearance choice. **Larger Text** selects larger
  system styles in the picker and Settings. Controls keep their native metrics.
  Check that content fits and controls remain reachable at both text sizes.
  See Apple’s [Accessibility guidance](https://developer.apple.com/design/human-interface-guidelines/accessibility).
- **VoiceOver follows the picker.** Moving through results reads the title and
  first author. Holding an arrow key reads the latest selection when movement
  settles. VoiceOver reads the result count after typing, new notices and
  changes to the citation, including Undo and Start Over. ⇧↩ reads the
  reference it added; Tab moves focus.
- **Updates apply when nobody is using Ibis, and say what they are doing.**
  Sparkle downloads and verifies an update in the background. Ibis installs it
  and relaunches, quietly, once the picker is hidden with no citation in
  progress and no Settings or Ibis window, shortcut recording or permission
  guide is open. No update window ever opens. Settings › General › Updates
  shows the engine's words for each phase (not checked, last checked, checking,
  available, downloading with a progress bar, ready, couldn't check) with its
  one button: Check Now, Install and Relaunch, or Restart to Update. Keep Ibis
  up to date turns automatic downloads off; a found update then waits for
  Install and Relaunch. The Ibis menu offers Check for Updates… on demand. The
  menu bar shows Restart to Update when an update is staged. A staged update offers
  one picker notice. **Restart to Update** applies it at once when the picker
  is closed and no citation is in progress. If macOS dropped the paste permission during the
  update, the permission alert opens after the relaunch, but only when the build
  it updated from had recorded the permission as on; otherwise the person turns
  Ibis on again in Accessibility. See [0019](../decisions/0019-updates.md).

## Platform building blocks

| Block | Rule |
| --- | --- |
| Windows and toolbars | Use the system window controls and keep working content clear of them. Group related toolbar commands and give the primary action its own place. Keep the window title meaningful to the current view. [Windows](https://developer.apple.com/design/human-interface-guidelines/windows), [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) |
| Settings and sidebar | Open Settings with `⌘,`. Settings is a `NavigationSplitView`, as System Settings is: a fixed leading sidebar of panes with search at its top (⌘F), and each pane a grouped `Form` with a section per group. Panes, groups and rows come from the engine's declaration, each row drawn by its kind of control with its help line under the label, so a new row needs no Swift (the maintainer, 2026-12-04). A search result opens its pane and tints the row. The window is resizable within limits and reopens on the last pane chosen. Use short labels, grouped rows, inset dividers and a detail line where the label needs it. Separate navigation groups with space. [Settings](https://developer.apple.com/design/human-interface-guidelines/settings), [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) |
| Search and lists | Name what the field finds, show results on input and make clearing discoverable. Keep row alignment and geometry through hover, focus and selection. [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields), [Focus and selection](https://developer.apple.com/design/human-interface-guidelines/focus-and-selection) |
| Menus and pop-ups | Use short command names and an ellipsis when the command needs more input. Dim unavailable menu commands and use checkmarks for their state. A pop-up shows the current choice from a list of mutually exclusive values. [Menus](https://developer.apple.com/design/human-interface-guidelines/menus), [Pop-up buttons](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons) |
| Popovers and sheets | Keep brief detail adjacent to the control that opened it. Use a window-modal sheet for a scoped task. Use a panel when the person needs to watch the results while editing. Give modal tasks one clear route to finish and one to cancel. [Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers), [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets) |
| Buttons and selection controls | Use a distinct style for the primary action. Use switches for prominent on/off settings, checkboxes for independent choices and radio buttons when a few exclusive options benefit from being shown together. [Buttons](https://developer.apple.com/design/human-interface-guidelines/buttons), [Toggles](https://developer.apple.com/design/human-interface-guidelines/toggles) |
| Status and empty states | Use inline status for ordinary feedback and reserve alerts for critical information that needs an answer. Give a blank screen one clear next step. Use words or symbols as well as colour. [Feedback](https://developer.apple.com/design/human-interface-guidelines/feedback), [Writing](https://developer.apple.com/design/human-interface-guidelines/writing) |
| Materials and colour | Place system material at the window or floating control layer. Keep content legible over it. Use semantic system colours and preserve their meaning in each appearance. [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Color](https://developer.apple.com/design/human-interface-guidelines/color), [Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/) |
| Motion | Make transitions brief and interruptible. Keep focus and selection instant. Under Reduce Motion, use a short fade or show the end state immediately. [Motion](https://developer.apple.com/design/human-interface-guidelines/motion) |

## macOS reference measurements

These are Apple reference values, measured at 1× on macOS 27.2.1. AppKit
values come from [`macos-metrics.swift`](../macos-metrics.swift) and
[`macos-controls.swift`](../macos-controls.swift). Capture values come from
System Settings. Use AppKit and SwiftUI for native control metrics.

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
macOS. Use the system text styles.
See [Typography](https://developer.apple.com/design/human-interface-guidelines/typography)
and [Ibis accessibility](foundations.md#accessibility).

### Spacing and controls

| Reference | Measurement (pt) | Source |
| --- | --- | --- |
| Push button and pop-up heights | 16 mini, 20 small, 24 regular, 28 large | AppKit |
| Search field heights | 24 small, 25 regular, 28 large | AppKit |
| Menu | 24 row, 10 extra padding total, 11 separator | AppKit |
| Plain window title bar | 32 high, close button 14 × 14 at (9, 9) | AppKit |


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
2. Use the standard AppKit or SwiftUI control where it fits. Measure a missing reference before choosing
   new metrics. Record the source and macOS version alongside the reference.
3. Review the smallest window with an invented long German title, many authors
   and Arabic text. Include light and dark appearances, right-to-left layout,
   Larger Text, 200% text, Increase Contrast, Reduce Transparency and Reduce
   Motion. Check that keyboard focus stays visible and the next key works as
   soon as the control appears.
4. Exercise the visible outcomes with platform UI checks and VoiceOver. Record any deliberate
   departure in [Design](../design.md#where-ibis-departs-from-macos).
5. On a major macOS release and its first point release, rerun the AppKit
   measurement scripts, recapture System Settings, Spotlight and a system menu,
   and reread the linked HIG pages. Update changed references alongside the
   corresponding shared part or token.
