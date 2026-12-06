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
| Ibis window | NSSplitView with a toolbar, as Mail | NavigationView with Mica | AdwNavigationSplitView with AdwSidebar |
| Key help | Keys in menus, Cmd+/ overlay | Keys in tooltips and menus, Ctrl+/ overlay | AdwShortcutsDialog on Ctrl+? |
| After a copy | Small HUD | InfoBar, then a toast | AdwToast |
| Text size | System text styles, never a scale effect | Type ramp, follows text scaling | Font scale and libadwaita style classes |
| Motion and contrast | Reduce Motion, Increase Contrast | Animation effects setting, contrast themes | Reduced motion, high contrast |

Rules that keep the details right without hand-tuning:

- Numbers come from one table in the engine, generated into Swift, C# and Rust constants. A shell never hard-codes a width, height or inset.
- Use the platform's own control for each job, at its default metrics: text box, list item, button, popover, switch, navigation view. Restyle only colour, and only through theme resources, so light, dark and high contrast stay correct.
- Everything in a row shares one vertical centre line. Each shell's screenshots check baseline and centre alignment as well as size.
- One accent button at a time. Other actions use the neutral style.
- Focus is set by code on open, with no keyboard focus ring until a key is used.
- Icons and help text meet 4.5:1 contrast in light, dark and high contrast.
- The same ten review states are captured on all three systems from one scenario list and fixture, and checked side by side.

Units below are logical: points on macOS, effective pixels on Windows, pixels on GTK, at Default text size. Larger text scales them.


## Picker

Frame
- Width: Mac 640. Windows and Linux 680. The extra width covers native control padding and fits longer titles.
- Height has two steps. A fresh, empty open is 232. It grows once to 432 when results or a draft appear. It holds 432 through typing, no matches, notices and menus. Start Over returns it to 232. At 432, 4 comfortable or 5 compact rows show before scrolling. The window never re-centres vertically and its height never drifts.
- It fits within the usable display with a 16 margin, shrinking the list first.
- Placement: centred horizontally on the display of the app being written in. The search midpoint sits a quarter of the way down. On Wayland the compositor places it.
- No resize handles. Actions offers Larger Picker (760 × 600).
- Esc and click-away dismiss it on Mac and Windows. Linux keeps the system close control in the header.

Search header (56 tall, 16 side insets)
- Mac keeps its frameless launcher field with 22 pt text. Windows and Linux use a native text box 40 tall with 18 text.
- The leading icon follows Settings (bird, magnifier or none). The placeholder is "Search references" on all three.
- An inset Clear button appears only when there is text. Clear returns focus to search and keeps the draft.
- The camera and gear buttons move into Actions, keeping their keys. Settings stays on Cmd/Ctrl+,, plus the tray or menu bar.
- On Linux, Clear and Close must not look alike. Close is the header's own control.

Rows
- Comfortable rows are 52; Compact rows are 44.
- The title is 14 semibold. Authors and venue are 13 regular, secondary. The year sits in a fixed trailing column with tabular figures.
- A chosen reference shows a check beside the year, never stacked above it. The check has an accessible name.
- The active row uses the native selection fill and must be clearly visible:
  - Windows: Fluent fill plus the 3 px accent pill, at 3:1 or better.
  - Linux: accent-tinted fill.
- The item-type icon becomes a row field: "Show item type" in Settings › Picker, available on all three. It defaults on for Mac, as today, and off for Windows and Linux until their icons land; then one default applies.
- Hover or keyboard focus shows an Add/Remove target (36) at the trailing edge. A single click highlights.
- Show the match reason ("Matched in the DOI") only when the match is outside the title or authors.

Draft and preview
- With an empty query and a draft, the list shows a "Chosen references" section first, in order. Each row can be removed and can have its page edited. The engine builds this section (see Engine).
- With a query, the draft stays reachable through a "3 chosen" button, even when there are no matches.
- The rendered citation moves out of the footer into a full-width preview strip (36 tall for one line, 52 for two) above the action row. It shows the full styled citation, and citation warnings appear beside it.
- With nothing to deliver there is no strip and no primary button. A disabled Copy never shows.

Action row (48 tall, always at the bottom; native 32-tall buttons)
- Leading: the Format button, then Actions. Trailing: the accented primary button, "Paste into Word" or "Copy Citation", at the bottom right on all three in left-to-right layouts.
- Mac uses the default button style, WinUI an AccentButton, GTK suggested-action.
- The disabled state is neutral grey, never tinted orange.
- A tooltip, or the Option/Alt hint, shows "Copy instead".
- Format opens an anchored, searchable popover, about 320 × 320, opening upward. It lists the suggested format, then recent formats (from the engine's ranked choices), then the full grouped catalogue.
  - A single explicit "Remember for this app" choice replaces the scope rows at the top.
  - A pick otherwise applies to this citation.
  - Its height is capped at the space above the action row (320 at 432), so it never covers the search field.

Notices (one at a time, never duplicated)
- A blocked library (missing, unreadable or unchosen) owns the body and gets one fix. Hide the search field, preview and action row, and show no notice bar.
- A failed refresh that still has usable references gets one banner, 36–48 tall, under search.
- A citation refusal or an unexpected copy fallback gets one line beside the preview.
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
- Cmd/Ctrl+K opens "Search actions" in the same frame, and typing ">" in search does the same (an option in Settings › Picker). The action row hides and Enter runs the command. The "Type > for actions" hint shows only in the empty state.
- Cmd/Ctrl+Shift+F opens Format. Everything else is listed in Actions with its key.

## Settings (keeps every option; grows by drill-down)
- Nothing is removed. Every option, toggle and all 21 picker keys stay, each in the place people look for it.
- Window: 760 × 540, resizable to a minimum of 560 × 400. The sidebar is 200 wide, page insets 24, rows at least 48 tall. Below 680 wide the sidebar collapses.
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

## Welcome (one screen, nothing lost)
- One window, 520 × 400, with 24 insets.
- A one-sentence job line, then the library choices:
  - Use Zotero (when found)
  - Choose Library File (also a folder of PDFs, or an EndNote export)
  - Start a References File
  - Try Sample References
- A live practice field shows the citation in place, safely inside Welcome. Beside it, "Cite by DOI now" offers a path for people without a library.
- Below that, the working shortcut with Change, and Open Ibis.
- A "More setup (optional)" list keeps every current step as one row each: paste access, start at login, Word, AI apps, practice, and show the shortcut card. Each row has its own button and a done mark.
- Choosing a library enables Open Ibis. A Continue button is never enabled before there is a choice.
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
- Enter during a draft delivers the added references plus the highlighted one. The highlighted reference shows dimmed in the preview strip until it is added, so Enter never surprises.
- Citation tokens in the strip: each added reference is a pill with its locator.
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
  - Mac: NSSplitView with a toolbar, like Mail.
  - Windows: NavigationView with Mica.
  - Linux: AdwNavigationSplitView.
  - Cmd/Ctrl+1–4 picks a section.
- Four sections:
  - **This Document:** drop or choose a .docx, .odt, .md, .tex or .qmd file.
    - Check it: broken links, bad DOIs, missing keys, retractions. Each finding has a fix or a Reveal.
    - Export what it cites as .bib or CSL-JSON.
    - Finish Document: a static copy.
    - These use the same engine jobs as `ibis check` and `ibis format`. Progress shows inline and the job can be cancelled.
  - **Cited:** references cited recently, by document and app. Re-copy, open, or export.
  - **Inbox:** AI proposals, each showing a diff of the .bib entry with Approve, Edit and Reject. The tray icon shows the pending count. Zotero writes stay refused.
  - **Share:** build a pack (reference list, .bib, PDFs) from the current draft, a document or a selection, then save or reveal it. The picker's Actions offers "Share these references".
- Paste to Add and Start a References File arrive here too, as the Library tasks for people without a manager.
- The engine owns each section's model, jobs and words. The shells only draw them.

## Adjustments after the Windows review
- The picker grows from 232 to 432 (it was 400). The preview strip is 36 tall for one line and 52 for two. The action row is 48. These numbers keep four comfortable rows visible.
- The format popover stops above the action row and never covers search. Its rows are 32–36 tall, and a divider separates its live preview.
- Palette mode hides both the preview strip and the action row on every system.
- Palette command rows are 36–40 tall, not result height.
- Windows Settings defaults to 840 wide, so the setting cards fit. Mac and Linux stay at 760.
- Draft count: "3 chosen", as a button.
- Only one accent button shows at a time. Any other action uses the neutral style.
- On open, focus is programmatic, with no keyboard focus ring.
- Text and controls in a row share one vertical centre line. Diyanko saw small vertical offsets on Windows. Every shell checks baseline alignment in its screenshots.
