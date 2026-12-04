# Design

Each system gets its own native app built from that system's parts
([decision 0066](decisions/0066-native-shells-use-system-parts.md)). macOS uses
AppKit and SwiftUI ([macOS design guide](design/macos.md)), Windows uses WinUI,
and Linux uses GTK with libadwaita ([Windows and Linux design guide](design/windows-and-linux.md)). The rest of this page also governs the
Tauri app while it remains: there every value lives once in
[`apps/desktop/src/tokens.css`](../apps/desktop/src/tokens.css), in three
layers (primitives → semantic roles → component values), and every part lives
once as a shared component in [`apps/desktop/src/ui/`](../apps/desktop/src/ui/);
screens never restyle a part. Its design canvas is generated from the app
(`apps/desktop/gallery/canvas.mjs`), so this page names a token or component
instead of repeating its pixels. [Decisions](decisions.md) win over this page.
Tags such as [C12] are cited by code and tests; keep each beside its rule.

This page holds the principles, the model and how the design changes. Each part
has its own page; read only the one your change touches:

| Page | What it holds | Tags |
| --- | --- | --- |
| [macOS design guide](design/macos.md) | Platform patterns, reference measurements and review rules for both Mac shells | |
| [Windows and Linux design guide](design/windows-and-linux.md) | How each part of Ibis maps onto WinUI 3 and GTK 4 with libadwaita | |
| [Foundations](design/foundations.md) | Tokens, colour, materials, type, spacing, corners, icons, the bird, key caps, motion, accessibility, per platform | C1 C3 C4 C10 C13 C15 C17, D1 D3–D6 D8–D11 D15 |
| [Components](../apps/desktop/src/ui/README.md) | Each shared part in `ui/`, its states, and menus | C9 C21, D7 |
| [Picker](design/picker.md) | Search bar, results, search rules, the delivery bar and its drawer, keys, window behaviour | C2 C5–C8 C11 |
| [Inspector and Reader](design/inspector-and-reader.md) | Citation details, the side panel and the planned PDF reader | C19 C20 C23 |
| [Copying, pasting and notices](design/delivery.md) | What Enter does, the format rule, projects, notices and their words | |
| [First run and choice screens](design/choice-screens.md) | Welcome, no library, empty and failed libraries | C12 |
| [Settings](design/settings.md) | The Settings window and its pages | C18, D17 |
| [Source checks and sheets](design/sources-and-sheets.md) | The bibliography check, passages (planned), Cited Since Opening | |
| [User research](design/research.md) | Research questions, reference journeys, session scripts and how findings change the design | |

## Principles

1. **One anatomy everywhere.** Search, the list with its heading line, then the delivery bar (the citation, the one action, More), in that order, at every size; layouts fold, never reorder. Details opened on purpose rise from the bar in a drawer between them.
2. **A familiar Ibis on every system.** The native apps share layout hierarchy, labels and interaction outcomes, with controls and key conventions from each desktop ([decision 0066](decisions/0066-native-shells-use-system-parts.md), point 7). The Tauri app keeps one macOS-first design until each system's native app replaces it (see [Per platform](design/foundations.md#per-platform)).
3. **Readable first.** In the Tauri app nothing is smaller than 12 px; the native apps use the system's text styles and semantic colours ([decision 0066](decisions/0066-native-shells-use-system-parts.md#the-mac-apps-parts)). Secondary text (helper lines, the bar, a row's byline) passes 4.5:1 on every surface, in light and dark, and with Increase Contrast.
4. **Easy to hit.** Every target is at least 32 px, 44 px under `pointer: coarse`, whatever the drawn size.
5. **Show less, reveal more.** Things appear when useful and fold one key away; no modes, no "advanced" switch. A search jump waits for its control to load and yields when the person moves elsewhere.
6. **Say what happened.** Every action ends in a visible result: copied, pasted, or why not. A refused library file is a failed open with a way to choose another; only a successful read can say the library is empty. Colour is never the only signal. Nothing asks "are you sure?"; destructive actions apply at once with an 8 s Undo [D16].
7. **Motion explains, never delays**. Movement is only for things that appear or move in space: a menu unfolds from its button, palettes and sheets share the window view's entrance, a citation token settles in or slides when moved, a press gives a little. Selection and focus never move: they change at once, plain and simple, with nothing lingering on the row they left. Motion never makes anyone wait: whatever appears takes keys from its first frame, and whatever leaves goes at once. It is off-able: under Reduce Motion it becomes a short fade or the end state.
8. **No glow, no edge rings.** Selection is a fill, never an outline. Exceptions: picture choices (see **Selection is a fill** in [components](../apps/desktop/src/ui/README.md)) and a dragged library file, which rings the whole content area.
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
16. **Nothing jumps**. A region that changes keeps its size; content changes in place, with short motion only on what changed, never moving neighbours. This holds in the app and on the website. [C24] By construction: the picker is a **frame of fixed slots** (`ui/Frame`: search, the list's heading line, content, the drawer, the delivery bar), and feedback renders only into room that is already there: a notice stands in for the list's heading line, or, with no list, takes the room above the empty state. Nothing is reserved empty either. Two things take room on purpose, always from the list's end, so the search, the first row and the bar's line stay put: details opened from a token or with ⌘Y (the drawer), and a refusal's reason (a line of the bar above its citation). Hover, press, focus, selection and an open menu change paint, never size: a control reserves the room for every state it can take (a chip's ×, a ring drawn inside). Words are written for their slot: a one-line slot's messages fit it at the narrowest window.
17. **One grid, one layer per role** [C3] [C24]. Bands (`ui/Band`) carry the window's columns (inset, icon, label, trailing) so a glyph and the words after it line up with the rows by construction; a new part takes a band rather than computing a column with `calc()`. Every surface is one of three layer roles (`--layer-base`, `--layer-overlay`, `--layer-view`), each with one fill, edge and material that follow the theme Ibis shows, not the system's when they differ.
18. **One owner for what is open** (decision 0047). Everything that opens (a menu, a palette, a sheet, the Inspector, the library chooser, a search, the window itself) registers on one view stack (`ui/layers`) with what closing it means, and one listener walks back through it: decision 0047's table (Esc, Back, an empty Backspace) and what opening each kind is (floating, a view, beside the list) are one entry per kind there (`KINDS`), the nearest layer alone answers, and a held key never walks. No screen or control handles a going-back key itself; a palette or sheet on the stack is what hides the picker under it. One surface floats at a time: a menu floats through `ui/Layer`'s `Floating` (a submenu is part of its menu), the drawer (`ui/Drawer`: a token's details as a popover, Peek as a menu) opens in the frame's flow over nothing, and a palette or sheet through `ViewFrame`, and opening one closes every open menu or popover it is not inside, and a view any other view; openers never clear the way themselves, anything opening over the window ends a pending copy there once, a command or a hide clears everything floating (a popover too), and the canvas fails when two surfaces show at once.

## Where Ibis departs from macOS

Anything not listed follows Apple. A new departure is added here in the same change, or it is a bug.

| Where | Apple | Ibis |
| --- | --- | --- |
| Hit areas | Regular controls are 24 pt | Drawn at Apple's size, hit area at least 32 px (menu rows keep 24) |
| Smallest text | 10 and 11 pt captions | Tauri app only: nothing under 12 px |
| Secondary text | Semantic secondary label ink | Tauri app only: 60% black in light appearance on glass without vibrancy. The native app uses the system's semantic colours. |
| Native Settings › Appearance | macOS draws the selected segment with system accent and ink that can fall below 4.5:1 | The picture check excludes only the selected **System** label when its fill differs from both unselected appearance options |
| Native Settings search | macOS draws the empty search field's placeholder in a distinct ink that can fall below 4.5:1 | The picture check excludes only **Search Settings** in the empty search field |
| Native buttons | macOS draws a button's title in its own ink on the accent, bezel or disabled fill, which can fall below 4.5:1 | The picture check excludes words on a fill that differs from the shot's main surface when that fill ends just above and below the title, as a bezel does, or shares the Actions button's row; a selected result row's fill spans both its lines and stays checked. It also excludes the paste permission alert's buttons and the footer of states whose controls are disabled |
| Accent | System accent | Follow the Mac by default, or **Ibis scarlet** |
| Citation colour | None | The scarlet beak marks the citation; its text stays in the text colours [C14] |
| Large buttons | Capsules on macOS 26 | Rounded rectangles at every size |
| Search icon | Magnifier | The Ibis bird by default, as Alfred shows its hat; Settings offers the magnifier or none |
| In-window menus | `NSMenu` | Tauri app only: Ibis's own, matching native metrics; the format and More are a searchable palette. The native app uses system pop-ups and menus |
| Window size | Content decides | One steady size while open [C10] |
| Key caps | Shortcuts only in menus | Tauri app only: caps in the delivery bar and key lists. The native app shows keys in menus and help tags |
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

## Small delights

The Tauri app's approved list; the native Mac app's are the small surprises in [Native app direction](design/macos.md#native-app-direction). Each lives only in About, the welcome, the notice slot or existing feedback; never changes results, output or focus; happens once within the motion cap; never loops or plays a sound. Warm, never childish: at most one short sentence, no slang, exclamation marks, emoji or jokes about the person's work. A delight is a person's action answered, or a real moment marked; nothing appears at random. The fun items sit behind Settings › General › **Small surprises** (on by default).

- **Feel:** a pressed shortcut briefly presses its cap in the bar; holding ⌘ shows each of the first nine rows' digit in its lead column (`ui/HeldKeys`' `KeyMark`), so nothing floats, moves or covers anything; every other control's key is already printed beside it; Enter with nothing to paste shakes the action once and says why; ⌘+/⌘− change the text size for the session and show it briefly (the same type scale as Settings' Larger, `--text-zoom`; the window and its frame keep their size and the list absorbs the change); the menu bar ibis dips its beak after a copy.
- **Saves time:** Services › Search with Ibis; a `.bib` dropped on the menu bar ibis becomes a library; every Undo names its action ("Undo Remove Vale 2021"); ⌥ on About shows the full build; once, after the first paste, a tip that ⇧⌘P keeps Ibis open between citations.
- **Fun:** About's line on the name ("Named for the bird ancient Egyptians linked with Thoth, god of writing and keeper of records."); clicking the About icon dips the bird's beak, the menu bar's gesture, and the line says the next bird fact, one click, one fact, carrying on next time, until you leave the page; the first open greets with the mark; the first, 100th and 1,000th paste say so on the receipt; a library's size is marked once, with the highest milestone reached only ("A good start.", "A solid library.", "A remarkable library."), so a large import is one moment; the day a year after first use, the line reads "One year with Ibis today."
- **Left out:** confetti, sounds, seasonal themes, joke results, a "what's new" screen, alternative app icons.

## Brand and website

[C16] Logos and icons come only from `brand/` ([brand/README.md](../brand/README.md)). The website's rules live in [website/README.md](../website/README.md#design); its demo uses the app's tokens and key-cap labels at every width.

## How the design changes

In the native Mac app a change goes through the system's own controls and the shared views in `native/macos/Sources/IbisNative/Shared/`, and is reviewed in the running app (`scripts/native-macos.sh dev` and `shots`). The rules below are the Tauri app's.

- Change `tokens.css` or the shared component in `src/ui/`, never one screen; fix a visual bug in the rule or component that allowed it, with a regression test.
- **Layout is decided once**: tokens cover values, and where things sit is a token too. `tokens.css` names the layout once: one window inset (`--inset`) on both sides of every band and body, one gutter (`--gutter`), the header and footer heights, the icon slot (`--tile`), the compact and comfortable row heights, the section heading's offset (`--heading-offset`) and one content width for sheets (`--content-max`). The layout parts in `src/ui/` own all spacing: `ViewFrame` (header, body, footer), `Section` (heading and content), `Group` (the card) and `Row` (label, description, accessory and an inline Use Default action), with the picker's rows, headings and bands on `ui/Band` and its shell in `ui/Window.css`. Palettes and sheets share `ViewFrame`; screens supply content and actions. Left edges line up by construction: a card sits on the inset; headings, descriptions and a row's words start on the heading offset; in the picker every word starts on the title column.
- **Screens compose parts; parts own the look**: a screen has no stylesheet of its own. It composes parts from `src/ui/` and never sets a margin, padding, gap, inset or width, in CSS or a style prop, nor a colour, border or corner. A screen that needs a different look gets a variant of the part. `ui/ownership.test.ts` fails any of these outside `tokens.css` and `src/ui/`, with no list of exceptions.
- **One contact sheet per design pull request**: `pnpm -C apps/desktop contact` renders every surface at Medium in light mode (picker, palettes, each sheet, every Settings page, first run and the library screens) side by side in one picture, so an edge that doesn't line up shows at a glance. Attach it to every design pull request.
- The five parameters at the top of `tokens.css` (spacing unit, control radius, body text size, Ibis red light and dark) are the knobs. The canvas's Parameters board turns them live; `node apps/desktop/canvas/apply-params.mjs --radius=10px …` writes chosen values back (then `python3 brand/build.py` for the reds).
- The canvas boards run the real app live (`pnpm -C apps/desktop build:canvas`, then upload `ibis-canvas.js` and `.css` and point the two constants in `Screen.dc.html` at them; boards link neither, so a refresh changes one file); a missing state gets a scenario in `apps/desktop/canvas/main.tsx`, never a hand-drawn copy. A hand-drawn sketch is only for a direction not yet built; once it is built, the live board replaces the sketch, so each screen has one picture.
- **One stylesheet check**: `apps/desktop/src/design.test.ts` parses every stylesheet into the CSS object model and holds each rule of these pages as one table entry (corners from the three steps, spacing from the scale, colours and type from tokens, the overlay layer and the scroll bar each set in one place, no one-sided state edges, a Reduce Motion answer for every movement), each with a planted stylesheet it must catch; contrast is computed from the token values. A new rule is one entry there, never a test that reads a stylesheet's text.
- **Playground**: `pnpm -C apps/desktop playground` opens the canvas boards on a local dev server, from the same `canvas/main.tsx` with the app’s code live: pick a scenario, theme, platform and text size, and tick variants to see them side by side. A variant is any CSS file in `apps/desktop/canvas/variants/`, loaded after the app’s styles, usually a few parameters. Turn on Comment and click an element to leave a note; it is saved as one line in [docs/design/comments.md](design/comments.md) with its scenario and a selector. An agent applies a comment by editing the part or token that owns it (the boards update as it saves) and marking the line `[x]`. Design is reviewed here, not on pull requests.
- **Rules that can be measured are measured** [C22]: `apps/desktop/canvas/geometry.ts` holds the layout rules as data (the two columns [C3], pop-ups under their button [C21], form rows sharing edges, equal choice cards [C12]) and, across states [C24], the frame's anchors (search field, first row, the bar's action, its citation) between idle, loading, failures, a refusal, notices, details and menus; the frame ending on the window's edge at every text size (80 %, 100 %, 120 %); paint-only states on every control; nothing covering a live control; each slot's messages at the narrowest window; every floating surface's layer against the theme, in each Mac and Ibis appearance; every open menu showing its least of whole rows a person can see (the drawer's menus at the default and a short window, with Larger text); and a Settings search jump leaving the focused control in its page's visible box while late content lands above it (`canvas/audit.ts`). An exception is one line in its table with a reason. These checks run on every canvas screen in the Mac's WebKit (`gallery/webkit.swift`, run by daily/manual CI) and in Chromium or pinned Linux WebKit (`gallery/canvas.mjs`; see the [picture gate](testing.md)). A new part joins a rule by adding its selector to the table; a new rule is a few lines there, never a test per screen. A visual bug a rule could have caught gets a rule.
- **Judged from pictures**: every visible change renders its canvas scenarios (light and dark, plus larger text, right-to-left, Windows key labels and the forced-colours and Increase Contrast captures where it matters) and is judged by a reviewer who did not make it. A small change needs one judge; a batch gets the panel of independent views (macOS, visual design, first-time user, keyboard only, accessibility, Windows and Linux). A change is ready when no view scores any screen lower than before. A defect is fixed in the rule that allowed it, so it cannot come back.
- Record maintainer decisions in [decisions](decisions.md) and update the rule on its page in place, deleting the text it replaces. A rule lives on one page; anywhere else links to it.
- Review these pages against Apple's guidelines on each new macOS release.
