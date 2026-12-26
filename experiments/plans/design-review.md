# The design review, 11 December 2026

Real screenshots of the same screen and state on the Mac, Windows and Ubuntu, side by side. Under each: what a Sonnet reviewer found against the project's design rules, ideas worth an A/B, and what happens next. Mac: main 022657d6, Retina, blue accent. Windows: main f50d0cbf on the Windows test machine at about 150%, grey accent. Ubuntu: main f50d0cbf in a GNOME 50 build, so fonts and accent are close to but not exactly a real Ubuntu desktop. Notes are per system where they differ.


## Status of every ask

Every comment on this page, the design brief, the onboarding plan and the review notes below, checked against main on 11 December, 23:00 UTC. 26 done, 3 in progress, 30 not started. The not-started items go in batches, fastest impact first, each with same-state shots from all three machines.


| Status | Ask | Systems | Where | From |
| --- | --- | --- | --- | --- |
| Not started | Commands: groups by job, a symbol per command, recent first, keys at the right | All | Batch 1 | Comment |
| Not started | Citation being built: count badge contrast, alignment of the citation line | All | Batch 1 | Comment |
| Not started | Plus, Peek and attachment buttons: same reserved slots on every system, icons by meaning | All | Batch 1 | Brief |
| Not started | Windows search-field icons drawn at text size with 32 epx targets | Windows | Batch 1 | Brief |
| Not started | Settings, Libraries: two rows say the same line | All | Batch 1 | Review |
| Not started | Chosen band: padding, chip order, normal-weight preview | Ubuntu | Batch 1 | Review |
| Not started | Chosen rows: minus, check and year crowd the row | Windows | Batch 1 | Review |
| Not started | Commands band says “Select a reference first.” twice | Ubuntu | Batch 1 | Review |
| Not started | Check Library: DOI changes show BibTeX braces | All | Batch 1 | Review |
| Not started | Peek and the Mac PDF preview: how adjustable, layout | All | Batch 10 | Brief |
| Not started | Peek: byline wraps the year; bottom lines up with the picker | Mac | Batch 10 | Review |
| Not started | Empty picker: recents first, tip as one quiet line, about 20 tips retired once used | All | Batch 2 | Comment |
| Not started | Small touches from Raycast, Alfred and PowerToys (the next four in docs/patterns.md) | All | Batch 2 | Brief |
| Not started | Key chips on an offer's buttons look like extra buttons | Mac | Batch 2 | Review |
| Not started | Glass-on-glass cards (tip, error, empty) | Mac | Batch 2 | Review |
| Not started | Tip row gets its dim bulb and row padding | Ubuntu | Batch 2 | Review |
| Not started | Results: rows shaped by kind of item (web page, video, case, book, software) | All | Batch 3 | Comment |
| Not started | Library missing: keep searching the other libraries, status band, Find File | All | Batch 4 | Comment |
| Not started | Format chooser: Use Once / Remember as one split button, clear way back, preview of the current pick | All | Batch 5 | Comment |
| Not started | Long style names stay on one line; section headers in the system style | Mac | Batch 5 | Review |
| Not started | Format popover cut off at the bottom and right | Ubuntu | Batch 5 | Review |
| Not started | Copy receipt: real Liquid Glass, light/dark, quote-mark shade per mode, citation without extra quotes | Mac | Batch 6 | Comment |
| Not started | Windows Settings title bar carries Mica | Windows | Batch 7 | Brief |
| Not started | Window sizing, moving and menu bar or tray behaviour checked against the rules | All | Batch 7 | Brief |
| Not started | Settings, Picker: focus rectangle only on keyboard focus | Windows | Batch 7 | Review |
| Not started | Ibis window on Windows: Library page and finding actions | Windows | Batch 8 | Comment |
| Not started | Ibis window: “Suggested format” reads as a command; two header sizes | Mac | Batch 8 | Review |
| Not started | Review Changes: neutral “Changed” pills; sheet edge in dark | Mac | Batch 8 | Review |
| Not started | Settings: density and text-size previews; accent only on a page's main action | All | Batch 9 | Comment |
| Not started | Settings “Set up more” list of what is not set up yet | All | Batch 9 | Plan |
| In progress | Onboarding: real captures of the new pages on all three machines | All | Asked from the device lanes | Comment |
| In progress | Ibis window model: findings carry their fix | Mac, Ubuntu | PR 2951 (exploration) | Comment |
| In progress | Ibis window: Library start page with no document | Mac, Ubuntu | PR 2959 | Comment |
| Done | Welcome can be reopened from Help on every system | All | Before today | Plan |
| Done | Library missing says “Can’t find the library “name”” | All | Before today | Review |
| Done | Holding Command no longer grows the first row | Mac | Number sits in the icon column | Review |
| Done | Ibis Scarlet as an accent option | All | PR 2931 | Brief |
| Done | Selection follows the system accent | All | PR 2931 | Brief |
| Done | Hold Alt or Command to see row numbers | All | PR 2936 | Brief |
| Done | Design rules: scale, icons, targets, spacing, materials per system | All | PR 2942 | Brief |
| Done | Mac search-bar icons sized to the field | Mac | PR 2942 | Brief |
| Done | Copy receipt: padding on the picker grid | Mac | PR 2946 | Comment |
| Done | Onboarding from scratch: one pathway for newcomers (five pages, Try it with a real citation) | All | PR 2946 | Comment |
| Done | Messages system: errors, confirmations, offers, tips, receipts | All | PR 2946 | Brief |
| Done | Offers never steal Return; only in the empty picker | All | PR 2946 | Brief |
| Done | Engine declares the Welcome pages; each system draws them | All | PR 2946 | Plan |
| Done | Paste access asked at the first paste, not in Welcome | Mac | PR 2946 | Plan |
| Done | No matches: one accent way forward (Look Up Online) | All | PR 2946 | Review |
| Done | Long style names stay on one line | Ubuntu | PR 2946 | Review |
| Done | Windows Alt+number keycap no longer clipped | Windows | PR 2946 | Review |
| Done | The typed query no longer shows selected | Ubuntu | PR 2946 | Review |
| Done | Missing library: Find File is the one suggested button | Ubuntu | PR 2946 | Review |
| Done | Settings, Privacy: rows show their state and open their page | Windows, Ubuntu | PR 2950 | Review |
| Done | Settings: the Open Ibis shortcut button looked disabled | Windows | PR 2956 | Review |
| Done | Settings: visual pickers (accent swatches, appearance thumbnails) and dependent rows dimmed under their switch | All | PR 2960 | Comment |
| Done | Japanese and other input methods: search only on committed text | All | PR 2962 | Brief |
| Done | Ibis window: Review Changes sized to its batch | Mac | PR 2963 | Comment |
| Done | Shortcuts: any command can take a key; recorders and Escape | All | PRs 2928, 2956, 2957 | Brief |
| Done | Settings: one control per kind of choice, across every page | All | PRs 2950, 2960 | Comment |


## Batches

- Quick shared fixes: Commands with groups and symbols, count badge and chosen band, same row slots on all three, Windows field icons, Settings and Check Library wording.
- Empty picker: recents first, one quiet tip line with more tips, offer keys, glass-on-glass, small touches.
- Result rows by kind of item.
- Library missing keeps searching the other libraries.
- Format chooser: split button, way back, one-line names, Ubuntu popover fit.
- Copy receipt in Liquid Glass with per-mode quote marks.
- Windows chrome and window behaviour: Mica title bar, focus rectangle, sizing and tray.
- Ibis window: Windows Library page and finding actions; Mac labels and Review Changes colours.
- Settings: density and text-size previews, Set up more.
- Peek and the PDF preview.

## What repeats across screens

- FixingHolding Command grows the first row and the whole panel on the Mac, because the key chips push the title onto two lines. Keys must sit in reserved space.
- FixingThe "Open Ibis at login?" offer shows in results, chosen, Peek and even no-matches, at the weight of the task, and twice stole the first Return. Offers move into one message system: only after a success, never over an empty or error state.
- FixingPanels not sized to content: the Review Changes sheet is about half empty; Peek's bottom doesn't line up with the picker.
- FixingSmall targets: Peek's copy buttons are about 15 pt; they get the 28 pt target.
- WeighingCards on the glass panel (tip, error, empty, citation) read as glass on glass. The glass shelf was a deliberate pick, so this gets an A/B: flat inset fill versus today's card.
- FixingRow buttons differ across systems: on Windows the year, Alt+1 badge and plus button sit in one tight cluster, and Ubuntu shows no Add or Remove on the highlighted row. Give every system the same reserved slots.
- FixingThe empty picker's "Search by anything in your library." line is bold and centred like a heading but is only a hint; make it secondary text so the tip is the only message.
- WeighingNo matches has no primary action on either system; A/B Look Up Online as the one accent button with Clear Search as a flat button.
- KeepingThe row grid holds in light and dark on both: bold title over a lighter byline, year right-aligned, selection as a rounded tint.
- KeepingScarlet quote marks next to a blue accent: kept. The quote mark is part of the Ibis identity like the bird; the rules now say so.

## How loud each message may be

The message system in docs/patterns.md, from first principles: the louder it is, the more the person must lose by missing it. Offers and tips only speak in the empty picker before typing.


## Empty search

Picker just opened, nothing typed.


## Mac

- FixingThe scan and library tools at the end of the field are drawn smaller than the field's own glyph. Now sized to the field (PR 2942).
- WeighingThe tip card is heavier than the search field and pushes out recents. Try: one quiet line above the footer, or a TipKit-style popover on Commands.
- FixingTip close button glyph looks smaller than the bulb; give it the same optical size.

## Windows 11

- FixingThe two trailing search-field icons are thin 16 epx glyphs, lighter and smaller than the placeholder; draw them at the field's text size with 32 epx targets.
- FixingThe tip card sits below the footer, so the footer ends up between two messages; keep the footer as the bottom edge.
- KeepingThe tip is a quiet card with a dim bulb and a close button and never takes focus.

## Ubuntu, GNOME 50

- FixingThe tip row has no dim bulb, so it reads as a plain label; add the bulb and the list rows' left padding.
- WeighingOnly the screen-reading tool sits in the search entry, no library tool as on Windows; decide where GNOME keeps it.
- KeepingCompact panel in the libadwaita rhythm; entry fill has enough contrast.

## Ideas to try

- Tip as a popover anchored to Commands, so the empty panel shows recent citations.
- Tip as one flat secondary line, no card.

## Results

Typed "invented", first row highlighted.


## Mac

- FixingThe login offer stacks a fourth band (list, citation, offer, footer). It should wait until after a citation lands, and never take Return.
- WeighingRow titles look bold rather than semibold; checking the font weight in code.
- WeighingRow 2 uses a different item-type icon with no explanation; checking which type it marks and adding a tooltip.

## Windows 11

- FixingPlus button and year are a few pixels apart; keep a fixed 32 epx plus slot and a fixed year column so nothing shifts when the badge shows.
- Keeping"Best matches" caption, bold titles and the accent bar on the highlighted row follow Fluent list selection.
- WeighingThe citation preview line reads like another result row; A/B a smaller secondary style.

## Ubuntu, GNOME 50

- FixingThe typed query is drawn with an accent background as if selected; show it as normal entry text.
- WeighingThe Actions button next to the style is a bare icon; check its tooltip and 34 px target.
- KeepingInset rows with a 12 px highlight, title and byline follow libadwaita lists well.

## Ideas to try

- Citation line as the last list row in an accent tint, removing one band.

## Citation being built

Three references in the citation, nothing typed.


## Mac

- FixingThe count badge is low contrast in dark.
- WeighingThe citation text (about 17 pt) competes with the search field.

## Windows 11

- FixingMinus, check and year crowd the highlighted row and the checks are thin; one column each, same glyph weight.
- Keeping"3 chosen" over the built citation is a clear receipt of what will be copied.
- WeighingAccent checks on every row plus selection plus Copy; A/B neutral checks so the accent stays on selection and the primary button.

## Ubuntu, GNOME 50

- FixingThe chip row is tiny and squeezed above a bold preview that touches the footer; give the band 12 px padding and caption size at least.
- FixingChips are in a different order from the list and the preview is bold; keep one order, normal weight.
- KeepingAccent checks, selected tint and Copy Citation tell selection and done apart.

## Ideas to try

- Citation as chips, one per reference, each with its own remove control.

## Format chooser

Choosing a citation style.


## Mac

- FixingLong style names wrap to two lines and make rows uneven; truncate in the middle with the full name in the tooltip.
- FixingGroup headers "Citation styles" and "More" are the same weight as rows; use the system's section header style.
- WeighingFour footer buttons; "Use Once" and "Remember for this app" could become one split button.

## Ubuntu, GNOME 50

- FixingThe list cuts off mid-row at the bottom and the preview is clipped at the right edge; fit whole rows, fade the scroll, wrap the preview to two lines.
- WeighingThe popover covers most of the results and the field; A/B a narrower one or one that opens above the footer.
- KeepingSearch entry, headings and radio rows follow the libadwaita popover pattern; focus ring visible in both modes.

## Ideas to try

- Split button: Use Once, with Remember for this app in its menu.
- Preview full width with a fade instead of a card.

## Commands

Typed > to run a command.


## Mac

- FixingSome commands are dimmed and read as disabled. Use groups with headers instead of a dim tier.
- FixingCommand rows have an empty icon gutter; give each command its symbol, as Actions menus do.

## Ubuntu, GNOME 50

- Fixing"Select a reference first." appears twice, on the row and in the bottom band; show the band only when it adds something.
- FixingThe bottom band has almost no padding and the footer is gone; add 12 px.
- KeepingCommands use the result row layout, so the palette feels like the same list.

## Ideas to try

- Group under Window, Reference, Settings with a symbol per command.

## Library missing

The chosen library file has moved.


## Mac

- Fixing"Can't find Missing." reads like a bug. Say "Can't find the library “Missing”."
- WeighingA card inside the glass panel; same A/B as the tip card.

## Ubuntu, GNOME 50

- FixingFind File is a neutral pill; a Problem has one primary button, so make it suggested-action.
- Keeping"Can't find" with one short explanation follows the Words rule.
- WeighingThe search entry stays empty with a cursor while nothing can be searched; A/B a placeholder or disabling it.

## Ideas to try

- Centred unavailable view with one primary button, as GNOME and Windows already do.

## No matches

Search found nothing.


## Mac

- FixingThe login offer appears under an empty result, the worst moment for an unrelated ask. Offers never show on empty or error states.
- Fixing"Nothing in Review matches": name the scope as the person sees it.

## Windows 11

- WeighingLook Up Online is a standard button level with Clear Search; make the one way forward the accent button.
- KeepingBold title, secondary explanation and centred actions follow the Windows empty-state panel.

## Ubuntu, GNOME 50

- FixingTwo equal grey pills leave no primary; make Look up online the one suggested-action pill and Clear Search flat.
- KeepingThe status-page look with pill buttons is the libadwaita pattern.

## Ideas to try

- Look Up Online as the footer's primary button instead of inside the card.

## Keys held

Command held for half a second.


## Mac

- FixingEleven key chips; the first row's title wraps and the panel grows about 40 pt. Keys must cover reserved space, as on Windows and GNOME.
- FixingChips on the offer's buttons look like extra buttons. Show only row numbers and the primary key.

## Windows 11

- FixingThe Alt+1 badge is clipped at the row end and its dark pill nearly matches the highlighted row; lift its fill and keep 8 epx from the edge.
- WeighingThe badge replaces the year while keys are held; A/B it left of the year so the year stays.

## Ideas to try

- Number chip replaces the leading icon only; row-end buttons keep their own tooltips.

## Copied receipt

After copying a citation.


## Mac

- FixingQuotes wrap the citation's own parentheses: show the citation as is.
- WeighingThe pill looks flat on a light desktop; try the system glass with its own shadow.

## Ideas to try

- Add an Undo button in the receipt for its 3 seconds.

## Peek

Details beside the picker.


## Mac

- FixingCopy buttons are about 15 pt; give them the 28 pt target.
- FixingThe byline wraps "· 2019" onto its own line.
- FixingPeek's bottom does not line up with the picker's.

## Ideas to try

- PDF page first, key and citation as chips below.

## One-time offer

"Open Ibis at login?" in the picker.


## Mac

- FixingThree grey capsules on two rows compete. The offer becomes one line with an accent text button and a close button, shown after a success.

## Ideas to try

- Offer as a popover anchored to the menu bar icon or the settings gear.

## Settings, General

Settings window, first page.


## Mac

- FixingAn unassigned shortcut shows the conflict warning "Another app may be using that shortcut". Show it only when there is a conflict.
- FixingRow descriptions sit at body size; use the small secondary style.
- WeighingThree control styles in one card (popup, filled button, segmented). Passed to the Settings.

## Windows 11

- FixingThe shortcut button has grey text on grey fill and looks disabled; use a normal-contrast button.
- FixingThe title bar colour differs from the content in both modes; let Mica carry through it.
- KeepingSetting cards, right-aligned controls and the nav pane's accent mark are standard Fluent settings.

## Ubuntu, GNOME 50

- FixingThe Open Ibis row shows no shortcut at its end; show the key as Windows does.
- WeighingSidebar icons mix styles; A/B one set matched to meaning.
- KeepingSidebar with a boxed list and end-aligned controls follows libadwaita preferences.

## Ideas to try

- Accent as colour swatches (System, Ibis Scarlet), like System Settings.

## Settings, Libraries

Choosing libraries and online lookups.


## Mac

- FixingTwo rows both say "Choose the library Ibis searches."
- WeighingOnline actions and its three services sit in separate cards; children should look dependent. Passed to the Settings.

## Ideas to try

- One card: master switch first, services indented and dimmed while off.

## Settings, Picker

Row density, text size and picker size.


## Windows 11

- FixingIn dark the Picker nav item shows a thick focus rectangle over the accent mark; make sure it shows only on keyboard focus.
- WeighingRow density, text size and picker size are three equal combos; A/B grouping them with a preview.
- KeepingPage title, section header and cards on the 4 epx grid are consistent in both modes.

## Ideas to try

- Group density, text size and picker size with one live preview.

## Welcome

First run. These shots show the old seven-page Welcome; the new five pages for newcomers (Hello, Library, Try it, Where you write, Keys worth knowing) are built on all three and come next.


## Mac

- FixingReplaced: seven pages became five, with a practice citation on sample papers instead of feature lists.
- KeepingBlue Get Started next to the scarlet bird: the button follows the system accent by rule.

## Ideas to try

- Real captures of the new five pages on all three systems.

## Ibis window

This Document for Field Notes.md.


## Mac

- Fixing"Suggested format" reads as a command; show the current value.
- FixingSection headers at two sizes in one window.
- WeighingToolbar has four icons in one capsule plus a separate circle; group by job.

## Ideas to try

- Status banner at top ("3 citations, 1 needs attention") with Tidy, Copy, Share.

## Review changes

Tidy File, before Apply.


## Mac

- FixingThe sheet is about half empty; size it to content with a sensible minimum.
- Fixing"Changed" pills use the accent; status uses neutral or status colours.
- FixingIn dark, the sheet edge nearly disappears.

## Ideas to try

- Open the diff by default when there is one change.

## Check library

Library check result.


## Mac

- WeighingThe capture shows the Review sheet instead of the check result; asked for a retake.
- FixingDOI change shows BibTeX braces; show the plain values.

## Ideas to try

- Result banner in the sheet header: "Checked 24 entries, 1 fix".
Labels: Fixing is queued or in a PR (offers and tips moved to the empty picker in PR 2946). Weighing needs an A/B with real shots first. Keeping is a deliberate choice, with the reason given. Reviewer: Claude Sonnet, reading both light and dark shots. Click a shot to enlarge.

