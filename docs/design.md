# Design

Ibis is a native app on each system: SwiftUI and AppKit on the Mac, WinUI 3 on
Windows, GTK 4 with libadwaita on GNOME. The engine decides what to show and
what each action does. Each app draws it with that system's own parts.

This page holds the principles, the model and how the design changes. Each part
has its own page; read only the one your change touches:

| Page | What it holds |
| --- | --- |
| [Standard patterns](patterns.md) | Messages, words, settings parts, sizes, icons, control tables and the review checklist |
| [macOS design guide](design/macos.md) | Mac platform patterns, reference measurements and review rules |
| [Windows and Linux design guide](design/windows-and-linux.md) | How each part of Ibis maps onto WinUI 3 and GTK 4 with libadwaita |
| [Foundations](design/foundations.md) | Colour, type, the bird, icons, motion, accessibility and writing rules |
| [Layout](design/layout.md) | Regions, collapse order, opening sizes and device checks |
| [Picker](design/picker.md) | Search, results, the citation, keys and window behaviour |
| [Citation details, Peek and Preview](design/inspector-and-reader.md) | Editing one citation, and looking at a source and its PDF |
| [Copying, pasting and notices](design/delivery.md) | What Return does, the format rule, projects and why Ibis copies |
| [First run and library states](design/choice-screens.md) | Welcome, practice, and empty or failed libraries |
| [Settings](design/settings.md) | The Settings window and its pages |
| [Source checks and cited references](design/sources-and-sheets.md) | Project bibliography checks, Check Citations, Cited |

Use the [native control tables](patterns.md#native-control-tables) and
[review checklist](patterns.md#design-review-checklist) for every change. A
custom part needs [a written reason](patterns.md#native-or-standard-first-custom-only-with-a-written-reason).

## Principles

1. **One anatomy everywhere.** Search, the results, the citation, then the row with the one main action, in that order, at every size. Layouts fold; they never reorder.
2. **A familiar Ibis on every system.** The apps share hierarchy, words and outcomes, with controls and key conventions from each desktop. Inside another app, Ibis looks like part of that app: a Word pane uses Word's controls and theme, Obsidian its own popups, LibreOffice its own dialogs, with Ibis's colours left out. The mark appears there only where the host shows whose add-in it is.
3. **Readable first.** Use the system's text styles and semantic colours. Secondary text stays readable on every surface, in light and dark, and with Increase Contrast.
4. **Easy to hit.** Every target meets the [smallest target](patterns.md#the-scale) for its system, whatever its drawn size.
5. **Show less, reveal more.** Things appear when useful and fold one key away. No modes, no "advanced" switch.
6. **Say what happened.** Every action ends in a visible result: copied, pasted, or why not. A library that could not be read is never called empty. Colour is never the only signal. Prefer Undo to a confirmation.
7. **Motion explains, never delays.** Movement is only for things that appear or move in space. Selection and focus change at once. Whatever appears takes keys from its first frame. Reduce Motion shows a short fade or the end state.
8. **No glow, no edge rings.** Selection is a fill, never an outline.
9. **Great defaults, then choice.** Most people never open Settings. No setting exists because a choice was hard.
10. **The bar for anything people see.** A beginner succeeds in plain words, without reading help or opening Settings. A pro does everything by keyboard, with nothing waiting or confirming.
11. **One next action.** Every screen has one clear next action, and every failure says why and what to do.
12. **People's words, not the engine's.** Name things by what the person already has: "thesis.bib", "your Zotero library", "cited since opening". Engine words (session, context, scope, source health) never reach the interface or the command line's human output. Say each fact once: the format button names the format, and the main button says what Return does and where it goes.
    In a terminal, lists fit the display width, secondary text is dim, and warnings name the entry, the field and what Ibis did. Pipes get plain output, and JSON keeps the engine's findings.
13. **One of each, defined once.** A screen that looks different is a missing shared part, not a local fix.
14. **A control lives where its choice lasts.** A choice for this citation lives on the citation and is forgotten after delivery. For this app or site, it lives in the picker's format list, is remembered, and says where it came from. For this person, in Settings. For this computer, in Welcome and the system's prompts. For scripts, in the command line. How often it is needed decides how visible it is: every time, one visible key; rarely, in Commands; rarely and with consequences, in Settings with Undo. What a context cannot do is hidden, and Ibis says why where people look. A choice Ibis can infer has no control, and a control nobody needs is removed. Every action has its key, its place in Commands and, when it is common, a visible control.
15. **Name controls by their job.** A setting and the action it changes have distinct accessible names. A live status names its subject.
16. **Nothing jumps.** Keep navigation, the first result and the main action in place as content changes. Reserve space for a control's possible states and write short messages that fit.
17. **One grid, one layer per role.** Align search, result rows, cards and the action row on shared columns.
18. **One owner for what is open.** Escape closes one surface at a time, in the [shared order](patterns.md#rules), and a held Escape takes one step.

## Where a feature lives

Every feature has one home, in four layers:

1. **The picker surface**: the search box, results, the citation, Paste and Copy.
2. **Context**: Commands (⌘K), a reference's actions, and suggestions that appear when they apply, such as Look Up for a pasted DOI, or a mark for a retraction or a dead link.
3. **The Ibis window**: browsing and adding to the library in use. Documents, Check Library and batch fixes through Review Changes, sharing, and the AI Requests review.
4. **Settings, the command line and MCP**: configuration and power use.

A new person chooses where their references are, or practises first. Ibis keeps
no references of its own: does a feature help someone find, cite, check or save
a reference in the place that already holds it? If it only looks after a
collection inside Ibis, it belongs in a reference manager.

## The model

**Cite over the editor.** Search, choose one or more references, check the
citation and where it goes, then deliver. Citation details open in place, one
reference at a time. The draft survives a trip to Commands, Format, Peek or
Preview, and clicking away.

## The Ibis window

One resizable window holds the library and documents. The library side has
Cited, AI Requests and Needs Attention. The documents side keeps open and recent
manuscripts with their findings, citations and bibliography. Edits and Undo
survive a switch between them. Share previews the selected set before saving it
or handing it to the system. The picker and each PDF Preview have their own
windows.

A single change is reviewed under its finding, with **Apply** and **Cancel**.
**Review Changes** is the one sheet for every larger add, edit or delete to a
library: a summary line, each entry with an added, removed or changed badge
and its fields before and after, a **Show File Changes** switch for the unified diff,
and a button that names the change, such as **Apply 3 Changes**. After it
applies, the window offers Undo.

A finding carries its own fix when there is one clear change, such as **Add
to refs.bib** for a missing key the library clearly has. The button shows
that one entry under the finding; after Apply or Undo the document is checked
again. In a `.tex`, Markdown, Quarto, R Markdown or Typst manuscript, a likely
typo or a key the library renamed offers **Use** the right key, with the line
before and after under the finding; the window then offers Undo. A finding
with no clear fix offers **Open Document**.

**Add Reference** sends the input to the picker, which shows the reference
and its destination before saving. A running job shows its phase and a
Cancel button. A saved file result names what was written and offers Reveal
File.

## Brand and website

Logos and icons come only from `brand/` ([brand/README.md](../brand/README.md)).
The website's rules live in [website/README.md](../website/README.md#design); its
tokens and demo are its own.

## How the design changes

Compose each app from system controls and shared views. Fix a visual problem in
the shared view that owns the behaviour. Change the page that states a rule in
the same PR as the rule. Review changes in the running app: on the Mac,
`scripts/native-macos.sh dev` opens an invented library and
`scripts/native-macos.sh shots` captures the review states.
