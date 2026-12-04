# Design

Each system gets its own native app built from that system's parts
([decision 0066](decisions/0066-native-shells-use-system-parts.md)). macOS uses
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
| [Picker](design/picker.md) | Search bar, results, search rules, the delivery bar and its drawer, keys, window behaviour | C2 C5–C8 C11 |
| [Inspector and Reader](design/inspector-and-reader.md) | Citation details, the side panel and the planned PDF reader | C19 C20 C23 |
| [Copying, pasting and notices](design/delivery.md) | What Enter does, the format rule, projects, notices and their words | |
| [First run and choice screens](design/choice-screens.md) | Welcome, no library, empty and failed libraries | C12 |
| [Settings](design/settings.md) | The Settings window and its pages | C18, D17 |
| [Source checks and sheets](design/sources-and-sheets.md) | The bibliography check, passages (planned), Cited Since Opening | |
| [User research](design/research.md) | Research questions, reference journeys, session scripts and how findings change the design | |

## Principles

1. **One anatomy everywhere.** Search, the list with its heading line, then the delivery bar (the citation, the one action, More), in that order, at every size; layouts fold, never reorder. Details opened on purpose rise from the bar in a drawer between them.
2. **A familiar Ibis on every system.** The native apps share layout hierarchy, labels and interaction outcomes, with controls and key conventions from each desktop ([decision 0066](decisions/0066-native-shells-use-system-parts.md), point 7).
3. **Readable first.** Use the system's text styles and semantic colours ([decision 0066](decisions/0066-native-shells-use-system-parts.md#the-mac-apps-parts)). Secondary text (helper lines, the bar, a row's byline) passes 4.5:1 on every surface, in light and dark, and with Increase Contrast.
4. **Easy to hit.** Every target is at least 32 px, 44 px under `pointer: coarse`, whatever the drawn size.
5. **Show less, reveal more.** Things appear when useful and fold one key away; no modes, no "advanced" switch. A search jump waits for its control to load and yields when the person moves elsewhere.
6. **Say what happened.** Every action ends in a visible result: copied, pasted, or why not. A refused library file is a failed open with a way to choose another; only a successful read can say the library is empty. Colour is never the only signal. Nothing asks "are you sure?"; destructive actions apply at once with an 8 s Undo [D16].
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
18. **One owner for what is open.** Use the closing order in [decision 0047](decisions/0047-opening-references-placement-and-back.md). A held key closes only the current surface.

## Where Ibis departs from macOS

Anything not listed follows Apple. A new departure is added here in the same change, or it is a bug.

| Where | Apple | Ibis |
| --- | --- | --- |
| Hit areas | Regular controls are 24 pt | Drawn at Apple's size, hit area at least 32 px (menu rows keep 24) |
| Native Settings › Appearance | macOS draws the selected segment with system accent and ink that can fall below 4.5:1 | The picture check excludes only the selected **System** label when its fill differs from both unselected appearance options |
| Native Settings search | macOS draws the empty search field's placeholder in a distinct ink that can fall below 4.5:1 | The picture check excludes only **Search Settings** in the empty search field |
| Native buttons | macOS draws a button's title in its own ink on the accent, bezel or disabled fill, which can fall below 4.5:1 | The picture check excludes words on a fill that differs from the shot's main surface when that fill ends just above and below the title, as a bezel does, or shares the Actions button's row on a fill other than the footer's glass; the footer's citation text and a selected result row, whose fill spans both its lines, stay checked. It also excludes the paste permission alert's buttons and the footer of states whose controls are disabled |
| Accent | System accent | Follow the Mac by default, or **Ibis scarlet** |
| Citation colour | None | The scarlet beak marks the citation; its text stays in the text colours [C14] |
| Large buttons | Capsules on macOS 26 | Rounded rectangles at every size |
| Search icon | Magnifier | The Ibis bird by default, as Alfred shows its hat; Settings offers the magnifier or none |
| Window size | Content decides | One steady size while open [C10] |
| Focus ring | A translucent keyboard focus colour | Solid accent text, so it keeps 3:1 on every surface |

## The model

[M1] **One window that unfolds** (decision 0038). The picker is a launcher first:
type, see references, press Enter. Everything else unfolds toward the trailing
side of the same window, one region at a time, and folds back with Esc:

| Step | What the person does | What appears |
| --- | --- | --- |
| Search | Types | The list, and the delivery bar: the citation Enter delivers and the one action |
| Several references | ⇧↵, ⌘-click or a row's + | One citation token each, in order; the count names them |
| Details | Clicks a token, or ⌘I | The token's details, in the drawer that rises from the bar ([inspector-and-reader](design/inspector-and-reader.md), decision 0045) |
| Pages | **Show PDF** (⌘D) | The **Reader** opens in its own read-only window with thumbnails and pages (decision 0036) |
| Choose a page | Clicks a thumbnail (⇧-click a range, ⌘-click another), or ⌘↵ on the page in view | The Page field and the citation token show it, "p. 417–419, 423" |
| Deliver | Enter, as the bar's action says | Pasted or copied, then the window hides |

Search gives each DOI a single row. Records without DOIs keep their own rows.
Formatted citations and shared keys use the best-ranked source. When keys
differ, the current project's bibliography can settle the choice by confirming
one key for that DOI. Otherwise the citation offers each library's exact output
with no preselection. A source choice applies to the current citation.

- **Beginners** see every step as a visible, named control with its key beside
  it: the bar's action, the token, Show PDF, Cite This Page. **Experts** never
  leave the keyboard: ⇧↵ adds, ← → move between tokens, ⌘I opens details, ⌘D
  the pages, ⌥↓ ⌥↑ move a page, ⌘↵ cites it, Enter delivers, Esc steps back.
- **Nothing moves under the person.** Unfolding never reorders search, list
  or bar. Reading is the one change of shape, because a portrait page
  needs height: the list folds away while the PDF is open, and typing in Search
  or Esc brings it back with the steady size.

## Brand and website

[C16] Logos and icons come only from `brand/` ([brand/README.md](../brand/README.md)). The website's rules live in [website/README.md](../website/README.md#design); its demo reads its own tokens and shares the picker shortcut labels.

## How the design changes

Compose each shell from system controls and shared views. Fix visual problems
in the shared view that owns the behavior. Review changes in the running app.
On macOS, `scripts/native-macos.sh dev` opens an invented library and
`scripts/native-macos.sh shots` captures the review states.
