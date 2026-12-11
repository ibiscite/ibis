# Design

Each system gets its own native app built from that system's parts
. macOS uses
AppKit and SwiftUI ([macOS design guide](design/macos.md)), Windows uses WinUI,
and Linux uses GTK with libadwaita ([Windows and Linux design guide](design/windows-and-linux.md)).

Tags such as [C12] are cited by code and tests; keep each beside its rule.

This page holds the principles, the model and how the design changes. Each part
has its own page; read only the one your change touches:

| Page | What it holds | Tags |
| --- | --- | --- |
| [macOS design guide](design/macos.md) | Platform patterns, reference measurements and review rules for both Mac shells | |
| [Windows and Linux design guide](design/windows-and-linux.md) | How each part of Ibis maps onto WinUI 3 and GTK 4 with libadwaita | |
| [Foundations](design/foundations.md) | Tokens, colour, materials, type, spacing, corners, icons, the bird, key caps, motion, accessibility, per platform | C1 C3 C4 C10 C13 C15 C17, D1 D3–D6 D8–D11 D15 |
| [Layout](design/layout.md) | One layout on all three systems: shared numbers and order, each system's guidelines, the picker frame, Settings pages, Welcome and the Ibis window | |
| [Picker](design/picker.md) | Search bar, results, search rules, the delivery bar and its drawer, keys, window behaviour | C2 C5–C8 C11 |
| [Inspector and Reader](design/inspector-and-reader.md) | Citation details, the side panel and the planned PDF reader | C19 C20 C23 |
| [Copying, pasting and notices](design/delivery.md) | What Enter does, the format rule, projects, notices and their words | |
| [First run and choice screens](design/choice-screens.md) | Welcome, no library, empty and failed libraries | C12 |
| [Settings](design/settings.md) | The Settings window and its pages | C18, D17 |
| [Source checks and sheets](design/sources-and-sheets.md) | The bibliography check, passages (planned), Cited Since Opening | |
| User research | Research questions, reference journeys, session scripts and how findings change the design | |

## Principles

1. **One anatomy everywhere.** Search, the list with its heading line, then the delivery bar (the citation, the one action, More), in that order, at every size; layouts fold, never reorder. Details opened on purpose rise from the bar in a drawer between them.
2. **A familiar Ibis on every system.** The native apps share layout hierarchy, labels and interaction outcomes, with controls and key conventions from each desktop Inside another app, Ibis looks like part of that app: a Word pane uses Word's Fluent 2 controls and Office theme, Obsidian uses Obsidian's own popups, LibreOffice its own fields and dialogs, with Ibis's colours left out. The mark appears only where the host shows whose add-in it is, such as the Word pane's start screen and ribbon button.
3. **Readable first.** Use the system's text styles and semantic colours. Secondary text (helper lines, the bar, a row's byline) passes 4.5:1 on every surface, in light and dark, and with Increase Contrast.
4. **Easy to hit.** Every target is at least 32 px, 44 px under `pointer: coarse`, whatever the drawn size.
5. **Show less, reveal more.** Things appear when useful and fold one key away; no modes, no "advanced" switch. A search jump waits for its control to load and yields when the person moves elsewhere.
6. **Say what happened.** Every action ends in a visible result: copied, pasted, or why not. A refused library file is a failed open with a way to choose another; only a successful read can say the library is empty. Colour is never the only signal. Destructive actions offer an 8 s Undo [D16]. Reset All Settings also asks for confirmation on macOS and GTK because it changes many preferences at once.
7. **Motion explains, never delays**. Movement is only for things that appear or move in space: a menu unfolds from its button, palettes and sheets share the window view's entrance, a citation token settles in or slides when moved, a press gives a little. Selection and focus never move: they change at once, plain and simple, with nothing lingering on the row they left. Motion never makes anyone wait: whatever appears takes keys from its first frame, and whatever leaves goes at once. It is off-able: under Reduce Motion it becomes a short fade or the end state.
8. **No glow, no edge rings.** Selection is a fill, never an outline. Exceptions: picture choices and a dragged library file, which rings the whole content area.
9. **Great defaults, then choice.** Most people never open Settings; no setting exists because a choice was hard.
10. **The bar for anything people see.** A beginner succeeds with no reading, in plain words, without opening Settings; a pro does everything by keyboard, with nothing waiting or confirming.
11. **One next action.** Every screen has one clear next action, and every failure says why and what to do.
12. **People's words, not the engine's**. Name things by what the person already has: "thesis.bib", "your Zotero library", "cited since opening". Engine words (session, project bibliography, context, scope, source health) never reach the interface, and the command line's human output uses the same words. Each fact is said once: the header's pop-up names the format and nothing else; the bar's action names where the citation goes and what Enter does ("Paste into Word", "Copy", "Send to Editor", "Paste Here to Try"), never the format and never a mode word beside it; the library shows in the bar only when it needs the person, its glyph standing for it otherwise; no other strip of selectors.
    Terminal search and library lists align within the available display width;
    secondary text is dim, and warnings name the affected entry, known field
    and what Ibis did. Search notes describe only unreadable or stale libraries.
    Pipes retain their plain output, and JSON retains the engine's findings.
13. **One of each, defined once**. Three corners, one space scale, one raised layer for everything that floats, one scroll bar, one picture for every visual choice; a sheet is drawn with Settings' cards and rows. A part reads these and never names a second value for them; a screen that looks different is a missing part or token, not a local fix.
14. **A control lives where its choice lasts**. A choice for this citation lives on the citation and is forgotten after the paste; for this app or document, in the picker's header, remembered for that app and showing where it came from; for this person, in Settings; for this computer, in first run and the system's prompts; for scripts, in the command line. How often and how costly a mistake is decides how visible it is: every time is one key and visible, rare is in the command list (More), rare and consequential is in Settings with Undo. What a context cannot do is hidden, and Ibis says why where people look; the engine decides. A remembered value wins over a default and says so; a choice Ibis can infer has no control. Every action has three doors: a visible control with its key, the key, and the command list. Each control names who needs it; a control nobody needs is removed.
15. **Name controls by their job.** A setting and the action it changes have distinct accessible names. Add a group name when it gives context. A live status names the subject of its updates.
16. **Nothing jumps.** Keep navigation, the first result and delivery in place as content changes. Reserve space for each control's possible states and write short status messages that fit.
17. **One grid, one layer per role.** Align the search, result rows and delivery bar with shared platform views.
18. **One owner for what is open.** Use the closing order in A held key closes only the current surface.

## Where a feature lives

Every feature has one home, in four layers:

1. **The picker surface**: the search box, results, the shelf, Paste and Copy.
2. **Context**: Commands (⌘K), a reference's actions, and smart suggestions that appear when they apply, such as Add for a pasted DOI, or a state card for a retraction or a dead link.
3. **The Ibis window**: library work. This Document, Check Library and batch fixes through Review Changes, source packs, reading lists, and the Added by AI review.
4. **Settings, the command line and MCP**: configuration and power use.

People learn Ibis without a manual: Welcome sets it up in a few short steps, and one "Did you know?" tip appears a day.

Welcome's words, tiles and places to write come from the engine's onboarding declaration, which stays platform-neutral: each tile is an id (such as `shortcut`, `offline`, `peek`), a title and a line, and a line that names one system's apps has its own word there. Each place to write is an id (`latex`, `markdown`, `word`, `google-docs`, `anywhere`) with its words, an example citation from the outputs catalogue and whether it brings the Office step; the engine alone maps the first place that takes keys to the key format (`choose-writing-places`). Each shell maps the id to its own system symbol with an exhaustive switch: SF Symbols on macOS today, and Windows and Linux map the same ids to their own icons when they adopt the page. A new tile does not build on the Mac until it has a symbol.

## Where Ibis departs from macOS

Anything not listed follows Apple. A new departure is added here in the same change, or it is a bug.

| Where | Apple | Ibis |
| --- | --- | --- |
| Hit areas | Regular controls are 24 pt | Drawn at Apple's size, hit area at least 32 px (menu rows keep 24) |
| Native Settings › Appearance and Text Size | macOS draws the selected segment with system accent and ink that can fall below 4.5:1 | The picture check recognizes **System** or the selected text size when its fill differs from both neighbouring options, which share an idle fill |
| Native Settings search | macOS draws the empty search field's placeholder in a distinct ink that can fall below 4.5:1 | The picture check excludes **Search Settings** and its magnifier in the empty search field |
| Native text fields | AppKit draws empty prompts and search magnifiers with system ink | The picture check reads the field bounds and measures typed values as regular text |
| Native sidebars | macOS chooses the text and accent fill of the selected Settings or Ibis window row | The picture check excludes only text inside the selected label's recorded bounds |
| Native window subtitle | macOS draws the subtitle under the window title in secondary ink that can fall below 4.5:1 | The picture check excludes text inside the recorded subtitle bounds |
| Native default button | macOS draws the button with system accent and ink that can fall below 4.5:1 | The picture check excludes text inside the rendered default button bounds |
| Picker controls over dark glass | macOS blends the stock button fill with the material behind it | The picture check records contrast down to 3.8:1 inside the measured button bounds |
| Accent | System accent | Follow the Mac by default, or **Ibis scarlet** |
| Menu bar icon | A template image the system tints | The template by default on the Mac; **Monochrome menu bar icon** off shows the bird in colour (the default on Windows and Linux) |
| Citation colour | None | The scarlet beak marks the citation; its text stays in the text colours [C14] |
| Large buttons | Capsules on macOS 26 | Rounded rectangles at every size |
| Search icon | Magnifier | The Ibis bird by default, as Alfred shows its hat; Settings offers the magnifier or none |
| Window size | Content decides | The Mac picker fits its results up to the height cap and keeps the search field in place [C10]. |
| Focus ring | A translucent keyboard focus colour | Solid accent text, so it keeps 3:1 on every surface |

## The model

[M1] **One window that unfolds**. The picker is a launcher first:
type, see references, press Enter. Everything else unfolds toward the trailing
side of the same window, one region at a time, and folds back with Esc:

| Step | What the person does | What appears |
| --- | --- | --- |
| Search | Types | The list, and the delivery bar: the citation Enter delivers and the one action |
| Several references | ⇧↵, ⌘-click or a row's + | One citation token each, in order; the count names them |
| Details | Clicks a token or presses the details shortcut | The Mac shows a popover anchored to the token. The shared design uses a drawer ([inspector-and-reader](design/inspector-and-reader.md) |
| Pages | **Show PDF** (⌘D) | The **Reader** opens in its own read-only window with thumbnails and pages |
| Choose a page | Clicks a thumbnail (⇧-click a range, ⌘-click another), or ⌘↵ on the page in view | The Page field and the citation token show it, "p. 417–419, 423" |
| Deliver | Enter, as the bar's action says | Pasted or copied, then the window hides |

- **Beginners** see every step as a visible, named control with its key beside
  it: the bar's action, the token, Show PDF, Cite This Page. **Experts** never
  leave the keyboard: ⇧↵ adds, ← → move between tokens, ⌘I opens details, ⌘D
  the pages, ⌥↓ ⌥↑ move a page, ⌘↵ cites it, Enter delivers, Esc steps back.
- **Nothing moves under the person.** Unfolding never reorders search, list
  or bar. Reading is the one change of shape, because a portrait page
  needs height: the list folds away while the PDF is open, and typing in Search
  or Esc brings it back with the steady size.

## The Ibis window

The Ibis window holds jobs that need time and a visible result. On macOS,
open it from the menu bar item, the picker’s Commands (⌘K) or the Dock. Drop a
document onto the window or the Dock icon to inspect it. The native window
opens at 900 × 600 and resizes down to 720 × 480.

It is a document inspector, built from stock parts: a navigation split view,
a grouped form whose sections draw every separator, and an empty state
wherever there is nothing to show. The sidebar lists open and recent
documents with **Choose Document…**, then the Library: **Cited** and
**Added by AI**. The window title names the document once; its subtitle says
how it stands ("3 citations · 1 needs attention"). **Needs Attention** shows
only when something does: one row per finding with a warning symbol, a short
title, its place ("Paragraph 5") and one action. **Citations** follow in
document order, each with the work it names and its place, then the
selectable **Bibliography**. The toolbar holds the style menu, Refresh, Share
and Copy Bibliography, then a menu with the document's export, Finish
Document, Open and Reveal.

| Section | What it does |
| --- | --- |
| **A document** | Check citation keys and DOI syntax, with live link and Crossref checks when Online actions is enabled. Each finding names its place. Export the cited references, or finish a Word or OpenDocument manuscript with a static copy in the saved CSL style. |
| **Cited** | Search the library with the picker’s ranking, or review recent references by app and document, with their bibliography inline. A `.bib` library offers **Tidy References File…**. |
| **Added by AI** | Each reference an assistant added, to keep or remove. |
| **Share** | A sheet that previews a pack made from the picker draft, a document or chosen references, and saves a ZIP with the reading list, references and optional local PDFs. |

**Review Changes** is the one sheet for every add, edit or delete to a
library: a summary line, each entry with an added, removed or changed badge
and its fields before and after, a **Show Diff** switch for the unified diff,
and a button that names the change, such as **Apply 3 Changes**. After it
applies, the window offers Undo.

A finding carries its own fix when there is one clear change, such as **Add
to refs.bib** for a missing key the library clearly has. The button shows
that one entry in Review Changes; after Apply or Undo the document is checked
again. In a `.tex`, Markdown, Quarto, R Markdown or Typst manuscript, a likely
typo or a key the library renamed offers **Use** the right key, with the line
before and after under the finding; the window then offers Undo. A finding
with no clear fix offers **Open Document**.

**Add Reference** sends the input to the picker, which shows the reference
and its destination before saving. A running job shows its phase and a
Cancel button. A saved file result names what was written and offers Reveal
File.

## Brand and website

[C16] Logos and icons come only from `brand/` ([brand/README.md](../brand/README.md)). The website's rules live in [website/README.md](../website/README.md#design); its demo reads its own tokens and shares the picker shortcut labels.

## How the design changes

Compose each shell from system controls and shared views. Fix visual problems
in the shared view that owns the behavior. Review changes in the running app.
On macOS, `scripts/native-macos.sh dev` opens an invented library and
`scripts/native-macos.sh shots` captures the review states.
