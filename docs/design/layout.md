# Layout

One layout for the picker, Settings, Welcome and the Ibis window on macOS, Windows and Linux. The three apps look and work alike and have the same features. Each one is still built from its own system's parts and follows its own guidelines. A person moving between systems should find the same things in the same places, and each app should feel at home where it runs.

## How the three stay alike and native

The order of the parts, the words, the keys and the numbers are shared. Each system draws them with its own controls, type, materials and motion. When a system's guideline and this page disagree on a detail that only one system has, such as window chrome, focus rings or menu placement, follow the guideline.

| | macOS | Windows | Linux |
|---|---|---|---|
| Guideline | [Apple Human Interface Guidelines](https://developer.apple.com/design/human-interface-guidelines/), current macOS release, Liquid Glass | [Windows app design](https://learn.microsoft.com/en-us/windows/apps/design/) and [Fluent 2](https://fluent2.microsoft.design/), Windows 11 | [GNOME Human Interface Guidelines](https://developer.gnome.org/hig/) and [libadwaita](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/) 1.9 or later |
| Toolkit | SwiftUI and AppKit (NSPanel for the picker) | WinUI 3 with the Windows App SDK | GTK 4 and libadwaita |
| Picker surface | Borderless glass panel, as Spotlight; follows Reduce Transparency | Borderless popup with Acrylic and 8 px corners; no Win32 frame or bevel | Solid surface; the header bar holds search and the close control |
| Selection | System selection fill | Rounded list item fill with the 3 px accent pill inside it | Accent-tinted row fill |
| Primary button | Default (accented) button | AccentButton | suggested-action |
| Settings | Split view with sidebar search, as System Settings | NavigationView with settings cards, as Windows Settings | AdwNavigationSplitView with AdwPreferencesPage, as GNOME Settings |
| Ibis window | NavigationSplitView with a grouped form and toolbar, as Mail | NavigationView with Mica | AdwNavigationSplitView with AdwSidebar |
| Key help | Keys in menus, Cmd+/ overlay | Keys in tooltips and menus, Ctrl+/ overlay | AdwShortcutsDialog on Ctrl+? |
| After a copy | Small HUD | InfoBar, then a toast | AdwToast |
| Text size | System fonts and a shared picker size | Type ramp, follows text scaling | Font scale and libadwaita style classes |
| Motion and contrast | Reduce Motion, Increase Contrast | Animation effects setting, contrast themes | Reduced motion, high contrast |

Rules that keep the details right without hand-tuning:

- Shared window dimensions and caps come from the generated layout tokens. Each platform supplies the spacing and metrics for its own controls.
- Use the platform's own control for each job, at its default metrics: text box, list item, button, popover, switch, navigation view. Restyle only colour, and only through theme resources, so light, dark and high contrast stay correct.
- Everything in a row shares one vertical centre line. Each shell's screenshots check baseline and centre alignment as well as size.
- One accent button at a time. Other actions use the neutral style.
- Focus is set by code on open, with no keyboard focus ring until a key is used.
- Icons and help text meet 4.5:1 contrast in light, dark and high contrast.
- The same ten review states are captured on all three systems from one scenario list and fixture, and checked side by side.

Units below are points on macOS, effective pixels on Windows, and pixels on GTK. On Mac, system controls keep their natural dimensions.

### macOS layout

- Use the 4 pt grid as the reference for spacing. The picker scales reading text, icons, insets and popover widths from a shared 15 pt reading size at Default. The search and results share their icon, text and trailing action rails. The beak follows the icon rail and the regular icon-to-text gap. An inset corner subtracts its inset from the outer radius.
- Controls in a row share a height and centre line. The footer uses native Regular, Large and Extra Large controls as Text Size increases. Reserve result action space while the actions are hidden. Preview notices take up space only when present.
- Fit the picker down from its stationary top edge when its content requires more or less height. Hover, selection, editing the draft and opening a popover keep the search, result rows and footer in place when the result count is unchanged.

| Surface or control | macOS material and style |
|---|---|
| Picker and Peek panels | System popover material with the same continuous outer corner |
| Citation shelf | One inset regular Liquid Glass surface with pointer interaction. The footer is below it on the panel. |
| Format mode | Same picker surface and width, with a split content area and a stock GroupBox for the preview. |
| Citation details and other popovers | System popover chrome. Rendered output sits in a standard GroupBox in citation details. Peek shows the title and byline, then one compact glass card with three rows, Key, Citation and Bibliography, each under a small secondary label and copied from one trailing column. Peek is as tall as its content, top-aligned with the picker and capped at the display's visible height; only then does it scroll, with the system overlay scroller. |
| Results and buttons | System selection colours, plain row actions, and stock borders for footer controls. Paste uses the prominent border. |
| Settings, Welcome, Ibis window and menu bar | System window, grouped form, toolbar and menu materials. The main window action uses the prominent border. |

## Picker

### One structure on all three (2026-12-12)

The Mac's picker is the reference for structure: the same parts sit in the same
places on all three systems, drawn with each system's own controls. Where a
line further down this page describes a different arrangement for Windows or
Linux, this section wins.

| Part | Structure, all three | Windows (WinUI 3) | Linux (GTK 4, libadwaita) |
|---|---|---|---|
| Search | Bird, search text, then the small tools (screen search, library) while empty, Clear while typing | TextBox without its underline | Header bar entry; the window close stays in the header |
| Section headings | Only when there is more than one section; a lone "Best matches" is not shown | Caption, secondary ink | caption-heading, dim |
| Result rows | Icon, title, then one byline: people · venue · date, match reason in italics after it. No date column. Trailing: chosen check, then Add and Peek on hover or selection | ListView item, selection pill | ListBox row, accent tint |
| Citation card (shelf) | Rests above the footer: beak, the styled citation, a count when several are chosen, chevron. No chips at rest | Card with the brand quote | Card with ibis-quote-symbolic |
| Chosen, nothing typed | Only the card. Opening the card shows the chosen references; there is no separate Chosen references list | | |
| Citation details (card open) | Card rises under Search; rows show a leading check and a Remove button on hover or selection; no chevrons. Footer: Add Reference leading, Copy and the main action trailing. Keep My Order sits in the card's own menu | | |
| Footer | Format button leading. Commands (a labelled button) and the main action trailing. One accent button | DropDownButton, Button, AccentButton | MenuButton, Button with label "Commands", suggested-action |
| No matches, missing library | An inline card in the results area: symbol, title, one line, then its buttons under the text, main one first. Never a centred page | InfoBar-like card (Card style) | boxed card, not AdwStatusPage |
| Format chooser | Search becomes the format search (a leading "Aa"), never a second field. List with headings and a pin star on the left, live sample on the right. Footer: Back to References, Format Options, Remember for This App, Use Once | | |
| Commands | One-line rows: symbol, name, keycaps trailing. Headings by job | Keycaps as KeyboardAccelerator text | Keycaps as dim shortcut labels, trailing |
| Peek | Beside the picker on Mac and Windows; inside the frame as a right pane on Linux (Wayland can't place a second window) | | |

Frame
- Width: Mac 640. Windows and Linux 680. The extra width covers native control padding and fits longer titles.
- On Mac the picker fits its current content up to 432, or up to 600 in Large. Results scroll when they exceed the available height. The search and the window's top edge stay in place.
- Windows and Linux use a fresh height of 232 and a results height of 432. Start Over returns to 232.
- It fits within the usable display with a 16 margin, shrinking the list first.
- Placement: centred horizontally on the display of the app being written in. The search midpoint sits a quarter of the way down. On Wayland the compositor places it.
- No resize handles. Actions offers Larger Picker (760 × 600).
- Esc and click-away dismiss it on Mac and Windows. Linux keeps the system close control in the header.

Search header
- Mac uses a frameless system search field. Default pairs 21 pt search with 15 pt titles. Larger pairs 24 pt search with 17 pt titles. The leading mark shares the result icon column. Windows and Linux use a native text box 40 tall with 18 text.
- The leading icon follows Settings (bird, magnifier or none). The placeholder is "Search references" on all three.
- An inset Clear button appears only when there is text. The text follows the leading edge even when it is written in the opposite direction from the layout. Clear returns focus to search and keeps the draft.
- Commands contains screen search and Settings with their shortcuts. Settings is also available from the tray or menu bar.
- On Linux, Clear and Close must not look alike. Close is the header's own control.

Rows
- Mac sizes rows from their title, byline and density. The date appears with the authors and venue. The chosen check has an accessible name and the active row uses the system accent with selected-control text.
- On Windows and Linux, comfortable rows are 52 and compact rows are 44. Title is 14 semibold, with a 13 regular byline that ends with the date, and a trailing chosen check.
- The active row uses the native selection fill and must be clearly visible:
  - Windows: Fluent fill plus the 3 px accent pill, at 3:1 or better.
  - Linux: accent-tinted fill.
- The item-type icon becomes a row field: "Show item type" in Settings › Picker, available on all three. It defaults on for Mac, as today, and off for Windows and Linux until their icons land; then one default applies.
- Hover or selection reveals Add or Remove and Peek at the trailing edge on Mac, with 28 pt targets at Default. The other shells show a 36-unit Add or Remove target. A single click highlights.
- Show the match reason ("Matched in the DOI") only when the match is outside the title or authors.

Draft and preview
- On Mac, the shelf shows the styled citation with the chosen count by the beak for several references. Click the shelf or press ⌘I to read or copy the full citation, see warnings or edit references. The bibliography entry expands below the references. The other shells do the same.
- The shelf stays in place in secondary ink during a pending search. When no matches are confirmed, a chosen draft keeps its citation and an unchosen preview leaves with the results.
- The Ibis beak leads the shelf above the independent action row. Warnings use the disclosure affordance and appear in the details popover.
- With nothing to deliver there is no strip and no primary button. A disabled Copy never shows.

Action row
- Mac uses stock pop-up buttons for Format at the leading edge and Actions beside the delivery button. Paste is prominent and Copy uses a border.
- The other shells use a 48-unit row with Format leading, and Commands and delivery trailing. WinUI uses an AccentButton and GTK uses suggested-action.
- The disabled state is neutral grey, never tinted orange.
- A tooltip, or the Option/Alt hint, shows "Copy instead".
- Format opens an anchored, searchable popover with a live preview. It lists the engine's ranked choices and the grouped catalogue.
  - A "Remember for this app" checkbox and a labelled Format Options menu share the footer on Mac. The list uses the extra width for longer style names and the live sample. Project and language choices are in the menu.
  - A pick otherwise applies to this citation.
  - On Mac the system places it next to the owning control. On Windows and Linux it takes the results' place, under the same search, as on the Mac.

Notices (one at a time, never duplicated)
- A blocked library (missing, unreadable or unchosen) owns the body and gets one fix. Hide the search field, preview and action row, and show no notice bar.
- A failed refresh that still has usable references gets one banner, 36–48 tall, under search.
- A citation refusal or an unexpected copy fallback sits by the preview, on its own line on Mac.
- "No matches" always keeps its heading in the body, even when another notice shows.
- Never show standing state as a notice:
  - "Pasting is off": the button label already says Copy.
  - "Global shortcuts are unavailable": this belongs in Settings › Shortcuts and Welcome.
  - "Where you left off": the draft section shows it. Give a one-time Start Over hint only when the destination app changed.
- After Copy, show a 3-second receipt that names the paste key. Undo lasts 8 seconds.

Keys
- Search has focus on open. Arrows highlight, Shift+Enter adds or removes the highlighted reference, and Tab reaches the controls.
- Enter delivers the citation shown in the preview. Double-click on a row also sends it, as today. It is an option in Settings › Picker; with several chosen it sends the whole draft, as the preview shows.
- Esc closes the current surface, then clears the query, then dismisses.
- Cmd/Ctrl+K opens "Search actions" in the same frame, and typing ">" in search does the same (an option in Settings › Picker). The action row hides and Enter runs the command. The empty search hint says you can search by anything.
- Cmd/Ctrl+Shift+F opens Format. Everything else is listed in Actions with its key.

## Settings (keeps every option; grows by drill-down)
- Nothing is removed. Every option, toggle and all 21 picker keys stay, each in the place people look for it.
- Settings opens at 760 × 540 on Mac and Linux and 840 × 540 on Windows. The minimum is 560 × 400. The sidebar is 240 wide on Mac and 200 on Windows and Linux. Mac lets grouped form rows size to their content. Page insets on Windows and Linux are 24, and rows are at least 48 tall.
- Each OS keeps its native pattern:
  - Mac: split view with sidebar search, like System Settings. Larger text uses the system text styles, not a scaleEffect.
  - Windows: NavigationView with settings cards, pane toggle hidden, content max width 600, no "On"/"Off" text beside switches.
  - Linux: AdwNavigationSplitView with AdwPreferencesPage. Settings and Welcome are ordinary windows, not modal.
- Eight pages, with About at the sidebar foot. Pages grow by drill-down: a new library, app or remembered site adds a row that opens its own detail page.
  - General: summon shortcut, open at login, updates and channel, interface language.
  - Picker: theme, accent, text size and density with one live preview; row fields (authors, year, venue, item type, citekey, DOI, tags); search icon; size preset; double-click sends; ">" commands; Peek; remember last search; small surprises.
  - Citing: paste or copy, clipboard restore, default style, citation language, bibliography format, pinned and custom (.csl) styles. Also one list of per-app and per-site rules with Forget. Each remembered app or site drills down to its own page.
  - Libraries: every library, with its status and whether search includes it. Each library drills down to a page with path, Find, Replace and Reload, plus Zotero profile, groups and Better BibTeX keys.
  - Connections: writing apps, AI apps and online services, each with its status. Each drills down to its own page:
    - Word, LibreOffice and editors.
    - Each AI assistant: capabilities and activity (see the add list).
    - Each lookup service.
  - Shortcuts: summon key, then every picker key grouped by task (citing, navigation, library, view, help). Conflicts are flagged; each key has its own reset, plus Reset All.
  - Privacy and Permissions: one overview of every grant, each row jumping to the page that owns it:
    - paste access, shortcut portal, screen reading
    - AI apps, online, editor listening
    - citation history (with Clear and an off switch)
    - Pause All AI Access
  - Advanced: settings file, Install Command Line Tool, backup and restore, diagnostics, reset, experimental.
- Rules that keep Settings learnable as it grows:
  - Common rows come first. Rare rows sit visibly in a "More options" group below, never hidden behind a switch.
  - Every row shows its settings-file key (for example picker.rows.year) at the end of its help, with Copy Setting Key. `ibis settings get` and `ibis settings set` take the same key.
  - Changed rows show a dot, and the page shows Reset This Page.
  - Search finds labels, help, synonyms and keys. Enter jumps to the row and focuses it. Cmd/Ctrl+F focuses search.
  - Per-context values say where they come from, for example "APA, remembered for Word", with Forget beside it.
- Icons and help text meet 4.5:1 contrast in light, dark and high contrast.

## About (a full page in Settings, the same on all three)
- The Ibis logo at 64, the name, then the version, build, commit and channel (Nightly or stable) with a Copy Version button. Check for Updates sits beside them where updates exist.
- Creator: Diyanko Bhowmik. The tagline: one shortcut to cite from your library in any app.
- Licence: GNU AGPL 3.0 or later, with View Licence.
- Open source licences: a searchable list of every bundled third-party component with its licence and text. It is generated at build time from the Rust, Swift, NuGet and GTK dependencies, so it never goes stale.
- Links: website, source code, changelog, report a problem, privacy, trademarks.
- Copy Diagnostics, for bug reports.

## Welcome
- One Mac window at a fixed 3:2 size, Settings' height less a form inset above and below, so the densest step (the library) fills it with that inset of room and lighter steps don't float; one step a page, so nothing scrolls or resizes. Every step uses one template: a hero (illustration, title, one line) above the step's content in the shared Welcome column, centred together over a soft wash of the bird's colour. Each page leads with what matters there: light steps (the intro, Office and ready) get the large hero, the places, library and features, where the rows and tiles are the point, a small one, and the shortcut step shows the picker itself. One spacing rhythm from the shared metrics runs through all of them. Pages change with a short blur, or a fade with Reduce Motion. Step dots sit at the bottom left, Back and Continue at the bottom right; Continue is the default button.
- The library choices, each with its icon and one line saying what it is:
  - Use Zotero (when found, first, with Zotero's icon and a Recommended pill)
  - Open a Library File (also a folder of PDFs, or an EndNote export)
  - Start Fresh
  - Try Sample References (eight famous papers)
- The steps on Mac:
  1. **Welcome to Ibis**: the bird, the job line and why Ibis in four tiles (one shortcut in any app, your own library, works offline, AI apps too), then one line saying it is not a reference manager. Get Started moves on.
  2. **Where do you write?**: LaTeX, Markdown or Pandoc, Word, Google Docs and anywhere else, each with how it cites; any number can be chosen. The first that takes keys sets the key format, Word brings the Office step, and the footer says everything else stays one switch away in Settings.
  3. **Choose your library**: the library choices. The active source has a trailing check, and Continue waits for a choice.
  4. **Cite with one shortcut**: a small picker with the shortcut's key cap, then the shortcut with the same recorder as Settings (its warnings under the row) and Open at Login, on by default with a Recommended pill.
  5. **Cite in Office**: the installed Office apps' icons and Add to Office; only where Word was chosen and Word, PowerPoint or Excel is installed.
  6. **What else Ibis can do**: the engine's four feature tiles (Peek, share a reading list, check citations, copy a bibliography) in two columns, and how the first place chosen cites.
  7. **You’re ready**: the shortcut to press and three tips (Peek, Commands, Format) with their keys. Try It Now opens the picker.
- Rows in a step share one height and baseline: a label with one trailing mark, value or control.
- Optional Setup opens a second page in the same window with paste access, open at login, Word, AI apps and the shortcut card. The live practice field shows a sample citation there. Done returns to the library choices.
- Paste access is also offered at the first paste, and start at login after a first successful citation.

## What we should add
1. Format menu: search, the suggested and recent formats first, and pinned favourites. Highlighting a style shows a live preview of the current citation, plus its bibliography entry, in that style. Per-app memory is visible, with a "Remember for this app" choice.
2. Preview: rich text (italics, small caps, superscripts) on all three. It can show the bibliography entry or note as well as the in-text citation, with warnings inline. Copy either one.
3. Row fields: alongside authors, year and venue, optional item-type icon, citekey, DOI and collection or tags. Rows can sort by relevance, year or date added.
4. Filters: typed filters (author:, year:, type:, in:collection), shown as removable chips under search.
5. Keyboard help: Cmd/Ctrl+/ shows every key in the current context, generated from the engine's key registry.
6. AI apps: each app gets a card showing:
   - whether it is installed and connected
   - exactly what it may do, with a toggle for each: search the library, read citation data, read attachments and full text, add to the library
   - recent requests
   - Repair, Remove and Reveal Config buttons

   Nothing is granted silently.
7. The Privacy and Permissions page described above.
8. Settings import and export, "changed from default" markers, and per-page reset.
9. Citation language (locale) and the default bibliography format.
10. Picker size presets (Compact, Standard, Large) and a remembered position per display.
11. Accessibility: honour Reduce Motion and Increase Contrast on all three, with visible focus rings everywhere.

## Engine (shared, done once)
1. PickerScreen tells the shells, per revision, which region shows what:
   - body: sections, or a blocking empty state
   - the Chosen references section when the query is empty
   - preview strip contents and warnings
   - the effective Enter action
   - the single notice and where it goes
   - whether the action row shows

   Shells delete their own logic for choosing which notice or empty state wins.
2. Generated layout tokens. A small table in the engine is emitted by `scripts/gen.mjs` into Swift, C# and Rust constants: widths, height steps, insets, row heights and preview line limit.
3. The Settings declaration gains sidebar groups, the pages above and "More options" groups. It also covers About, Privacy and Permissions, and the new row fields and options. All 21 keys stay, grouped by task. Welcome becomes one step plus the optional list.
4. The palette opens with Cmd/Ctrl+K, and with ">" when that option is on.
5. One review-scenarios list (the same 10 states, fixture and queries) drives the screenshot scripts on all three systems. Each run checks width, height steps, no drift after Start Over, and 4.5:1 contrast on all PNGs.

## Further picker behaviour
- Enter during a draft delivers the added references plus the highlighted one. The Mac shelf shows the formatted output. In a token strip, the highlighted reference shows dimmed until it is added.
- Where the shell shows citation tokens, each pill gives the added reference and its locator.
  - Select pills with the arrow keys or a click.
  - Cmd/Ctrl+L edits page and prefix; Backspace removes.
  - The engine owns the tokens.
- Peek opens on demand. It is beside the picker on Mac and Windows and inside the frame on Linux. Peek keys:
  - Mac: Cmd+Y.
  - Windows and Linux: Alt+P and Ctrl+I.
- Quick pick: Cmd+1–9 on Mac, Alt+1–9 on Windows and Linux.
- Reopen the last citation with Cmd/Ctrl+E. The tray and menu bar list the last 5 citations to re-copy.
- Rows get a context menu (right-click or Shift+F10) with:
  - Copy Key, DOI, BibTeX, Entry and Link
  - Open PDF
  - Reveal in Zotero
- Drag a row or the citation into any app.
- On no match, offer "Cite 10.x/... now" and "Look up online". Adding the result to a .bib file is a separate choice.
- Each opening shows one tip, picked from a feature not yet used, at most three times each.
- A Word section in the palette appears only when Word is in front. The strip says "Editable citation" when live fields are on, and a failed field offers Copy as Text explicitly.
- Keys typed while the picker opens go into search. The selected text in the writing app becomes the query on all three.

## The Ibis window (minutes-long jobs; Diyanko chose this option)
- One small window on all three, for jobs that take minutes. It is not a library browser: browsing stays in Zotero or the picker.
- How to open it: the tray or menu bar, Actions, Cmd/Ctrl+Shift+L, or dropping a document on the Dock or taskbar icon or on the window.
- Size: 900 × 600, resizable to a minimum of 720 × 480. Sidebar plus content, in each system's native style:
  - Mac: NavigationSplitView with a grouped form and a toolbar, like Mail.
  - Windows: NavigationView with Mica.
  - Linux: AdwNavigationSplitView.
  - Cmd/Ctrl+1–4 picks a section.
- Four sections:
  - **This Document:** drop or choose a .docx, .odt, .md, .tex or .qmd file.
    - Check it: broken links, bad DOIs, missing keys, retractions. Each finding has a fix or a Reveal.
    - Export what it cites as .bib or CSL-JSON.
    - Finish Document: a static copy.
    - These use the same engine jobs as `ibis check` and `ibis format`. Progress shows inline and the job can be cancelled.
  - **Cited:** search the library or review recent references by document and app. Copy a citation, open a reference, or export it.
  - **Added by AI:** Settings › AI Apps lists citable additions for optional review, with Keep, Remove and Keep All. The menu bar shows the review count.
  - **Share:** build a pack (reference list, .bib, PDFs) from the current draft, a document or a selection, then save or reveal it. The picker's Actions offers "Share these references".
- Paste to Add and Start a References File arrive here too, as the Library tasks for people without a manager.
- The engine owns each section's model, jobs and words. The shells only draw them.

## Adjustments after the Windows review
- Windows grows the picker from 232 to 432. The preview strip is 36 tall for one line and 52 for two. The action row is 48. These numbers keep four comfortable rows visible.
- The Windows format popover stops above the action row and never covers search. Its rows are 32–36 tall, and a divider separates its live preview.
- Palette mode hides both the preview strip and the action row on every system.
- Palette command rows are 36–40 tall, not result height.
- Windows Settings defaults to 840 wide, so the setting cards fit. Mac and Linux stay at 760.
- Draft count: "3 chosen", as a button.
- Only one accent button shows at a time. Any other action uses the neutral style.
- On open, focus is programmatic, with no keyboard focus ring.
- Text and controls in a row share one vertical centre line. Diyanko saw small vertical offsets on Windows. Every shell checks baseline alignment in its screenshots.
