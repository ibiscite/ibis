The writer is checking a sentence before using it, so they need to see **the words in their page first, the source and the citation they will get second, and the way back to their writing third.**

# 1 · The PDF window

I inspected both pictures. `reader-text.png` shows the reader at 1000 × 760 pt in dark mode. `matches.png` shows the picker. Its formatted citation beside a prominent Copy Citation is the precedent I would follow.

## What earns its place

| Today's visible part | Reason and decision |
|---|---|
| Window corners, traffic lights, title bar | Manage the window. **Keep.** |
| Sidebar icon, vertical divider | Show and separate navigation. **Keep.** |
| Back and forward chevrons, shared surround | Retrace jumps. **Keep**, including disabled states. |
| Invented tide tables | Identify the reference. **Keep.** |
| Sam Okoro · 2030 | Verify authorship. **Keep**, subordinate to title. |
| Magnifier | Find another passage. **Keep.** |
| Zoom magnifier, disclosure chevron | Adjust reading size. **Keep.** |
| Ellipsis, disclosure chevron | Reach occasional commands. **Keep.** |
| Contents, Pages, Matches, selected segment, surround | Choose a list. **Change** width and visibility. |
| Inferred | Explain where headings came from. **Move** below the list. |
| The Tidal Notebook ×3 | Repeated running title. **Keep once** when confidently detected. |
| Measuring the shoreline, The edge of the harbour, The last marker | Jump to sections. **Keep.** |
| Sidebar background, row selection, empty space | Distinguish navigation. **Change** contrast and spacing. |
| Thumbnails, placeholders, page labels, match snippets | Recognise destinations. **Keep**, add page labels to matches. |
| Paper, title, byline, rule, heading, sentences, margins | The evidence itself. **Keep exactly**, including differences from the reference. |
| Black surround, sheet edge | Separate sheets. **Change** surround. |
| Scroll track and thumb | Show progress. **Keep** system behaviour. |
| Separate passage above paper, search marks, selection, Zotero marks | Locate words. **Keep** separate passage only when marking fails. |
| Find field, spinner, count, previous, next, close | Search on demand. **Keep** together. |
| Bottom material strip | Finish citing. **Change** its hierarchy. |
| `p. 41 · PDF page 1 of 3` | **Replace** printed number with formatted citation. **Move** physical position upstairs. |
| `41` field and border | Correct the page quickly. **Keep**, label it Page. |
| Copy Citation / Add to Citation | Finish the task. **Enlarge** and emphasise. |
| Through-pages link, Link to Reference, status | **Keep** when applicable. |
| Go to Page field, button, explanation, choices | Resolve ambiguous destinations. **Keep** popover. |
| Loading, opening failure, recovery, failed sheet | Explain delay or failure. **Keep** locally. |

## Normal · 1000 × 760

```text
┌─────────────────────┬─────────────────────────────────────────────────────┐
│ ● ● ●           ◫   │ ‹ ›  Invented tide tables      1 of 3   ⌕  ⊕⌄  •••⌄ │
│                     │      Sam Okoro · 2030                            │
│  [Contents│Pages]   │  ┌─────────────────────────────────────────────┐  │
│                     │  │                                             │  │
│  The Tidal Notebook │  │    The Tidal Notebook                       │  │
│  Measuring the      │  │    Ada Lee – Invented Estuary Press          │  │
│  shoreline          │  │    ───────────────────────────────────      │  │
│  The edge of the    │  │    Measuring the shoreline                  │  │
│  harbour            │  │                                             │  │
│  The last marker    │  │    This invented notebook records …         │  │
│                     │  │    [The first walk started beside …]        │  │
│                     │  │    Five markers stood at intervals …        │  │
│                     │  │                                             │  │
│                     │  │                                             │  │
│  Contents found     │  │                                             │  │
│  from headings      │  │                                             │  │
│                     ├─────────────────────────────────────────────────────┤
│                     │  (Okoro, 2030, p. 41)    Page [41  ] [Copy Citation] │
└─────────────────────┴─────────────────────────────────────────────────────┘
```

**Above the page**, keep the unified 52 pt toolbar. Title `.headline`, byline `.subheadline` in `secondaryLabelColor`. The quiet, monospaced-digit **1 of 3** opens Go to Page. Its accessible name is “PDF page 1 of 3”. Physical position belongs with navigation.

**Beside the page**, replace the full-width tabs with an intrinsic-width native segmented control, leading aligned, 16 pt inset, 12 pt above and below. Offer Matches during a search. Use a native menu when the segments exceed available width.

Keep the split view and sidebar material. Change the list to plain rows with a transparent scroll background, explicit `labelColor`, `.body`, 32 pt minimum height, 16 pt leading inset, 9 pt per hierarchy level and native selection. Reserve `secondaryLabelColor` for supporting text. Put “Contents found from headings” in `.footnote` at the foot of inferred contents only.

**Around the page**, the existing `.underPageBackgroundColor` produces the nearly black gutter in the picture. Use opaque `windowBackgroundColor` instead. Aim for a light neutral surround in light mode and charcoal continuous with the window in dark mode. Retain the `separatorColor` sheet edge and original paper colours. Centre at `min(850, viewport − 32)` pt with 16 pt gaps.

**Below the page**, use one 52 pt row, regular material, top separator, 16 pt insets from the detail column regardless of sheet width. Scaled 15 pt citation, flexible space, Page label, 76–110 pt field, 8 pt gaps. Large native prominent action, minimum 32 pt high, system accent. Glass stays on controls and navigation. No decorative bird or quotation icon.

# 2 · Reading, citing and building

## Small · 580 × 400, text selected

```text
┌─────────────────────────────────────────────────────────┐
│ ● ● ●  ◫  ‹ ›  Invented tide tables   1 of 3   ⌕  •••⌄ │
│                Sam Okoro · 2030                         │
│  ┌───────────────────────────────────────────────────┐  │
│  │    Measuring the shoreline                        │  │
│  │                                                   │  │
│  │    This invented notebook records …               │  │
│  │    [The first walk started beside …]              │  │
│  │    Five markers stood at intervals …              │  │
│  └───────────────────────────────────────────────────┘  │
├─────────────────────────────────────────────────────────┤
│  (Okoro, 2030, p. 41)                                   │
│  Copy with Citation       Page [41  ] [Add to Citation] │
└─────────────────────────────────────────────────────────┘
```

### Three journeys

**Check and return.** Peek checks the highlighted result. The independent window lets the writer read on. Both show the same proposed citation and use the same engine-supplied action wording.

Keep Search focused in Peek. Replace its short page footer with the formatted result, Open PDF and Add to Citation when connected. Opening passes the exact passage anchor, uses `open(beside:)` beside the writing with sidebar closed, and reuses an existing PDF window at its retained size. Subsequent picker highlights leave that window alone. Add returns to picker Search. Standalone Copy leaves the reader available, with ⌘W returning to writing.

**Read and quote.** Selection determines the citation until cleared. Show **Copy with Citation** as a secondary borderless action whenever selected text exists. It copies the quotation with its own source citation, even when the primary action adds to a multi-source citation. Preserve ⌘C, word, line, area and cross-page selection, contextual commands and Actions.

**Leaf through.** ⌘F opens Find beneath the toolbar. Empty query waits. One match opens in context. Many give numbered snippets in Matches and ⌘G/⇧⌘G navigation. Distinguish zero, incomplete search, failure and image-only pages. One contents entry remains useful. Empty Contents falls back to Pages. A single-sheet PDF omits the position button. Go to Page remains under Actions and ⌥⌘G.

### Citation states

```text
Ordinary   (Okoro, 2030, p. 41)                         Page [41]    [Copy Citation]
No page    (Okoro, 2030)                                Page [  ]    [Copy Citation]
Selection  (Okoro, 2030, pp. 41–43)  Copy with Citation Page [41–43] [Copy Citation]
Range      (Okoro, 2030, p. 43)      Cite pp. 41–43     Page [43]    [Copy Citation]
Unlinked   Choose the reference for this PDF.                     [Link to Reference]
```

The field is the input and the citation is the result. Keep direct typing and Return. Clearing the field gives a complete citation without prompting. Never substitute a PDF index. Retain local numbering correction, Roman numerals, ranges and the existing quotation-specific page requirement.

The middle space holds the quotation action, otherwise the range link or a short notice. Keep ⌥↩ and the range command in Actions. Show success briefly in the existing button footprint. Put duplicate labels, provenance and longer explanations in Go to Page, with a short actionable summary where needed. Invalid input or an unresolved passage replaces the preview with the specific correction and focuses Page.

### Boundaries

| Situation | Rule |
|---|---|
| Nothing, loading, error | No empty reader at launch. Centre progress. Opening failure gives one explanation and applicable recovery. Failed sheets stay local. Preserve the linking sheet and pending action. |
| Narrow, enlarged text | Fold sidebar below 650 pt. Overflow Zoom, then subtitle, then position into Actions. Below 650 pt **detail width**, or when measured controls require it, use the 68 pt two-row footer drawn above. Measure against the longest action state so selection never shifts controls. Scale at larger text sizes. |
| Very long text | Truncate title and authors independently, preserve year. Wrap list rows. Middle-truncate citation preserving locator, expose the complete selectable text on activation and to VoiceOver. |
| Keyboard, VoiceOver | Page initially focused. Return cites once, ⌘↩ does nothing, fields own their keys. Escape closes innermost surface. Tab reaches actions. Announce settled page, result, selection, citation and outcome once. Preserve accessible PDF lines. |
| Appearance, privacy | Respect Reduce Motion, Reduce Transparency and Increase Contrast. No hover or feedback reflow. Keep Page Text, zoom, Print, Save As, Share, Open in… and Zotero. Identify content and destination before transfer. Never share the whole PDF after selection failure. |

Other sizing, zoom, recovery and placement rules remain as documented in [inspector-and-reader.md](https://github.com/ibiscite/ibis/blob/main/docs/design/inspector-and-reader.md).

### Mac precedents

Take Preview's optional contents and thumbnails, leave out its markup tools. Take Finder's preview-to-window handoff, leave out its inspection controls. Take Mail and Notes' focused document views, leave out their organisational columns. Take Zotero's passage navigation, leave annotation management there. Take Craft's direct opening from search, leave document creation elsewhere.

I checked installed interface resources for these six apps. I couldn't verify current Papers or Things interfaces, or visually inspect the running comparison apps.

### Build order and acceptance

1. **Navigation and paper.** `PreviewWindow.swift`, `PreviewCanvas.swift`, engine `preview/mod.rs`. Suppress subsequent identical inferred first headings at the same top position on three consecutive pages with distinct following headings. Preserve authored bookmarks. Check the supplied Tidal Notebook fixture produces four destinations.
2. **Citation accuracy.** Add `preview/citation` in engine `method.rs`, `preview/{contract,shell}.rs` and core `contract/preview.rs`. Request document, page, selection ID, page field and action. Return formatted text, action label, revision and any problem. Reuse delivery formatting and a nonmutating projection of `picker/session.rs` staging. Regenerate bindings and catalogue words.
3. **Footer and Peek.** `PreviewClient.swift`, `PreviewWindow.swift`, `Picker/PeekPanel.swift`. Invalidate on page, selection, field, format, reference or picker changes. Discard late replies. Disable stale delivery, show progress after 250 ms, revalidate revision on execution. Check displayed text against actual copied and staged results.
4. **Parity.** Apply shared behaviour through Windows `PreviewWindow.xaml`, `.Cite.cs`, `PickerWindow.Peek.cs` and GNOME `preview_window.rs`, `preview_window/cite.rs`, `picker/peek.rs`. Use each system's own controls.
5. **Verify.** Extend `PreviewReaderTests.swift` and engine tests. Run `scripts/dev.sh verify` and its device checks. Exercise both sizes, both appearances, active and inactive windows, enlarged text, VoiceOver, a long scan, duplicate labels, cross-page quotations and a changing picker.

**Two decisions worth calling out.** I would keep the visible Page field. The earlier popover adds a step to a frequent correction. I would also use a dedicated citation request because the current page request serves thumbnails as well as the visible sheet.

The heading heuristic and final colour contrast need live validation. Swift already requests prominent button styling, so check key-window state, accent and `canCite` before changing its drawing. I inspected the supplied screenshots and source, but did not run the app, edit files or execute tests.