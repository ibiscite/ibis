# Foundations

The apps use each system's own colours, type, materials and control sizes. The
measured values per system are in [the scale](../patterns.md#the-scale), and the
shared roles for spacing and corners are generated from the engine
(`picker/design.rs`). This page holds the rules behind them.

## Tokens

The website has its own values in [tokens.css](../../website/shared/tokens.css),
in three layers: raw values, what a value is for, and what a part derives from
it. A part reads the last two. The apps do not read that file.

### Exact macOS values

Colours, type styles, control heights and menu metrics on the website are
AppKit's own, measured by [`macos-metrics.swift`](../macos-metrics.swift). The
[Mac page](macos.md#macos-reference-measurements) lists them. Rerun the script on
each new macOS.

## Colour

- Use semantic system colours. Never type a grey for secondary text.
- **Accent.** Ibis follows the system accent. Settings › Accent can choose Ibis scarlet instead. The selection and the one main action carry the accent; everything else is neutral.
- **Scarlet belongs to the bird**, the citation's beak and that one chosen accent, nowhere else. The flat bird is never recoloured for a material.
- **Status colours mean status**: done, needs a look, failed. The words beside a mark say the same thing, and status words stay in a label colour.
- **Contrast.** Text and placeholders reach 4.5:1 on every material; focus rings, meaningful icons and marks that carry meaning alone reach 3:1. Where the system's own values fall short they stay as they are, and Increase Contrast supplies the stronger set. In high contrast the system's colours replace all of Ibis's.
- One edge per shape: a border or a shadow, never both. Groups separate by fill and space first.

## Type

- The system font everywhere, in the system's text styles. A monospaced font only for citation keys and key formats.
- No all-capitals. Italics only for why a result matched and for what a citation style asks for.
- Text Size scales type, rows, icons and panels together, on top of the system's own setting.

## Icons

- The apps use the system's icon set: SF Symbols, Segoe Fluent Icons, the Adwaita symbolic set. [Icons by meaning](../patterns.md#icons-by-meaning) lists the pairs.
- One meaning, one icon. An icon is never borrowed for a second meaning.
- Seven type icons (article, book, chapter, thesis, web page, report, other) stay distinct. The Mac adds a few for legal, sound, film, data and software.
- An app's own icon comes from the system, such as the installed Zotero. Ibis never ships another app's artwork.
- The website uses Phosphor icons from `brand/icons/` ([brand/README.md](../../brand/README.md#interface-icons)).

## The bird

The bird appears only where Ibis itself is the subject, and a view holds at most
one beyond the search bar's. It never labels a control, a page, a row or a
setting, and never mirrors.

| Where | How |
| --- | --- |
| Ibis as an app: About, the Dock, the file manager | The real app icon, never redrawn |
| Welcome | The bird without a tile |
| The search bar | The flat bird in scarlet. Settings › Citing offers the magnifying glass or none |
| The menu bar or tray | The one-colour bird the system tints, or the colour bird |

## Motion

- 120 to 240 ms, with the system's easing: a menu unfolds from its button, a panel rises, a copied check draws. Whatever leaves goes at once.
- Selection, focus and hover change at once. Never animate list content while typing, row height, the citation text or a focus ring. Nothing loops except a busy indicator.
- No motion delays a key, a copy or a paste.
- Reduce Motion shows a short fade or the end state.

## Accessibility

- Every action has a key or a place in Commands, and a visible, named control where it is common. Hover is never the only way to see something. Visible labels match accessible names.
- Nothing takes the keyboard except Search on open. Tab reaches the controls in reading order. The list is not a Tab stop: arrows move it from Search.
- Screen readers hear a row as title, any mark, authors, venue, date, why it matched, whether it is cited, kind and key. Results, notices and changes to the citation are announced once, politely.
- An input method's confirming Return never copies or pastes. Every release passes the whole citation with VoiceOver, Narrator or NVDA, Orca, and Chinese, Japanese and Korean input.
- Reduce Transparency makes every material opaque.

## Writing

[Words](../patterns.md#words) holds the wording rules.

- **Capitalisation.** Buttons, menu items, commands and window titles use title case ("Keep Window Open"). Row labels and sentences use sentence case ("Open at login"). A sentence that names a command writes it as the command does.
- **Descriptions** in Settings are one or two sentences, each ending in a full stop.
- **Punctuation.** Typographic quotes and apostrophes (’ “ ”) and one ellipsis character (…), never typewriter ones.
- **Keys** are written as the system writes them: ⇧⌘F on the Mac, Ctrl+Shift+F elsewhere.
- **Long text** wraps, and its container grows. Allow a third more for German and Greek. A long title may be cut in a list only if its full text is in the tooltip; a file name is shortened in the middle.
- **Right to left.** The layout mirrors. Names, titles, keys and numbers keep their own direction.
