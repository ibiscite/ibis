A writer is trying to recognise a paper they half remember, so show **the title and authors first, the evidence that it is the right paper second, and what they can do with it third.**

# 1 / 2 — Library

I inspected all six pictures. At 900 × 600 pt, the first title starts approximately 121 pt down in search, 197 pt after attaching a PDF and 250 pt after a failed Undo. **Give the list everything below the toolbar.** A message should never move a paper.

### Every part of today's window

| Visible today | Why it belongs, or where it goes |
|---|---|
| Window buttons, frame, glass, toolbar spacing, split lines, inset rules, scrollbars, selection fills, focus rings, caret, sheet dimming | Keep system behaviour for orientation, editing and navigation. |
| Sidebar toggle, books, Library, Documents heading, document icons and names, + Choose Document… | Keep together. This is where the writer switches between collection and manuscript. Preserve drop. |
| Library title, One reference / 325 references | Name the actual collection. Keep match count in the subtitle, followed by active constraints and explicit sort. |
| Magnifier, Search references, query, clear × | Keep. Recognition starts here. |
| Show, All, arrows, filter lines, Filter / Author, chevron | One **Filter and Sort** menu beside search. Remove the entire second row. |
| + and chevron | Keep manual entry, Paste to Add, Import Files and Start a References File. |
| Refresh arrow, overlapping pages, style chooser and arrows | Move to Actions. These are occasional operations on a known selection. |
| Share arrow, circled i, ellipsis and chevron, » | Keep Details and Actions. Move Share into Actions. Let AppKit overflow only when necessary. |
| Bold title, author, year, dots, bare key, source, PDF symbol | Keep identity and PDF. Show source across libraries only. Move key to labelled Details. Omit empty separators. |
| Grey message background, internal rule, checkmark, saved count, attachment location, applied count, error, path, Undo, × | Remove box and rule. One contextual result below. Put full paths in selectable result details. |
| Add Reference heading, summary, ticks, titles, New reference, filename, disclosure triangles, Review References, Cancel, Save to… | Keep heading, nonzero counts, choices and buttons. Group by decision, name common input once, replace repeated disclosures with one inspector. |

### The layout

```text
900 × 600                                      Details open
●●●        ◫ │ Thesis      [⌕ Search references    ] [≡] [+⌄] [ⓘ] [•••]
             │ 325 references · By author
▥ Library    ├───────────────────────────────┬───────────────────────
             │ Paper boats and DNA       PDF │ Paper boats and DNA
Documents    │ Iris Vale · 2024              │ Iris Vale · 2024
  Draft.tex  │───────────────────────────────│ [Open PDF] [•••]
+ Choose…    │ Invented tide tables          │
             │ Sam Okoro · 2030              │ Journal       Estuary
             │                               │ DOI           10.…
             │                               │ Citation key  boats
             │                               │ Library       Thesis
             ├───────────────────────────────┴───────────────────────
             │ 1 selected                              [Copy Citation]

720 × 480                                  Sidebar folded
●●● ◫  Thesis       [⌕ DNA             ×] [≡] [+⌄] [ⓘ] [•••]
       1 match
─────────────────────────────────┬─────────────────────────────
 Paper boats and DNA         PDF │ Paper boats and DNA
 Iris Vale · 2024                │ Iris Vale · 2024
                                 │ [Open PDF] [•••]
                                 │ Citation key  boats
─────────────────────────────────┴─────────────────────────────
 1 selected                                    [Copy Citation]
```

**Toolbar.** Search and its constraints together, then Add, inspection and occasional commands. Stable toolbar identities on every page. Search 250 pt ideal, shrink to 110 first. Sidebar 196, list minimum 340, inspector 280–330. Fold sidebar below 816 with Details open, restore when space returns. Keep the user's frame.

**List.** Inset 16, related gaps 8, title–metadata gap 2. Rows minimum 48, two title lines, shorten authors before year. A lone paper stays at the top. Empty space beneath keeps its position predictable.

AI review alone adds a third line and trailing decisions.

```text
 Paper boats and DNA                          [Keep] [Remove…]
 Iris Vale · 2024
 Added by AI · Found in Draft.tex
```

Use the engine's actual explanation. Confirm removal. Put Keep All at the top of Actions only in the eligible Added by AI list.

**Details.** Double-click or ⌘I. Full selectable identity, Open PDF, then publication, identifiers, attachments, notes and origin. Render each field once. The local menu retains Open Reference, Attach PDF, Export and Reveal File / Show in Zotero where available. Preserve row menus. Multiple selection closes single-paper Details.

**Menus.** Filter and Sort → All, counted Cited lists, Added by AI, Last Import, Source, Year, PDF, Sort, Clear Filters. Actions → Check Library, Copy Bibliography (APA), Citation Style…, Share…, Export, Select All, Undo, Refresh, Library Tools. Citation Style opens the existing searchable `CitationFormatChoice` popover anchored to Actions. Share names selection or all matches, including unloaded rows. Preserve Select All's 1,000 limit.

**Bottom edge.** A 36 pt native bottom inset appears for selection or a result only. Anchor the list at its top, keep the last row scrollable above it. Count left, one message centrally, Copy Citation right only with selection.

```text
3 selected    ✓ Saved 4 to Thesis [Show] [×]    [Copy Citation]
              Attached tide.pdf · Original stays in place
              Couldn't undo. File changed. [Refresh]
```

Save confirmation lasts until dismissal or another operation. Show filters to successful additions. Last Import remains available for this session until replaced or undone. Copy fades after 3 seconds. Undo follows the existing six-second rule and remains in Actions while valid. Failed Undo immediately replaces success. Saved files offer one filename menu with Open and Show in Finder. Persistent source problems occupy the subtitle, with recovery in Actions.

---

# 2 / 2 — Add, maintain and check

### Add Reference

The writer needs **the destination, exceptions requiring judgement, then the actual number to save**.

```text
 Add Reference                                To  Thesis
 Invented ledgers.bib
 12 need review · 2,540 new · 45 existing · 3 unreadable
 ────────────────────────────────┬──────────────────────────
 NEED REVIEW                     │ Invented tide tables
 ☐ Invented tide tables          │ Possible duplicate
   Possible duplicate            │
 ☐ 10.… · Title needed           │ In Thesis
 NEW                             │ Sam Okoro · 2030
 ☑ Invented ledger 1000          │
 ☑ Invented ledger 1001          │ Incoming
 …                               │ Sam Okoro · 2031
 ☑ 1,597 more                    │ Citation key  tide
   Save 1,552 · Leave out 45     │
 UNREADABLE                      │
   damaged.pdf · Cannot read     │
 ────────────────────────────────┴──────────────────────────
 2,540 selected                       [Cancel] [Save 2,540]
```

One bounded sheet, 712 × 480 pt target, capped to parent content minus 32 pt. Insets 16, group gaps 12. Destination stays visible because it determines duplicate matching and where changes land.

**Input.** Focus three-line DOI, title or citation field. Import Files accepts reference files, folders and PDFs. Preserve paste, drop and manual entry. Review References is default.

**Review.** One work gets the full form. Many get a lazy list, 36 pt rows or 52 with explanation, and a 280 pt inspector. Highlight inspects, Space toggles. Compare existing and incoming records **inside the sheet**. Never abandon ticks, typed titles or scroll position to inspect a duplicate.

The example shows 12 decisions and 988 ordinary works individually. The remaining checkbox represents 1,552 eligible works. Preserve engine defaults, automatic key replacement and blocked reasons. Never save unseen decisions. Re-review changed inputs, destination or supplied titles. Disable Save at zero, unresolved selected titles or above Zotero's 100-work limit.

**Before transmission.** Directly above Look Up Online, for example:

> Send DOI 10.5555/boats to doi.org to find publication details. Crossref, DataCite or OpenAlex may answer.

Generate recipients from enabled routes. PDF-derived identifiers and prose searches already wait for a press. Named identifiers can currently leave during initial reading. Make that read local on every route. Equally disclose online checks and sharing, including recipient, material and access, before proceeding.

### Maintenance and documents

**Maintenance.** Show the fault, evidence and available correction together in the existing Check Library inspector. Start with last check time and Check / Recheck. Separate unread-source warnings from completed findings.

| Problem | Shortest honest route |
|---|---|
| Wrong year | Details → Reveal File / Show in Zotero → correct → Refresh |
| Missing DOI | Check → proposed value → Review Changes → Apply |
| Missing PDF | Without PDF → Attach PDF, or Get Free PDFs |
| Duplicate | Compare title and keys → resolve in source |

Keep Show Diff, batch review, Tidy References File and Rename Attached Files. Offer writes only where supported.

**Document.** Show what may be wrong, the manuscript's words, then the work they name. Needs Attention first, followed by citations in document order and bibliography. Location occupies 80 pt, exact wording wraps centrally, action trails. Retain before/after differences, Previous/Next, batch fixes, multiple-reference menus, exports, Share and Finish Document. Primary action progresses from Review Next to correction or Recheck to Copy Bibliography. Distinguish unchecked from missing. A citation without a page is complete, including quotations.

### States and accessibility

| State | Library | Add Reference | Document |
|---|---|---|---|
| Nothing | Choose Library / Add Reference | Focus input | Choose Document |
| Loading | Opening Thesis… | Reading… · Cancel if possible | Checking citations… |
| One / many | Top row / paged list | Form / grouped list | One citation / ordered list |
| No result | No matches · Clear Filters or Search | Nothing readable · Choose Files | No citations found |
| Error | Retain usable rows · Refresh | Keep draft · Retry | Keep evidence · Recheck |

Partial saves report actual successes and failures. Block stale writes. At large text or insufficient width, stack field labels and actions, then replace the inspector with a Back-linked detail view. Scroll interiors independently. Never resize to content.

System headline 13, body 13, callout 12, title3 15, scaled through `TextSize.swift`. Use `labelColor`, `secondaryLabelColor`, `separatorColor`, `textBackgroundColor`, native selection and `controlAccentColor`. Glass stays in system chrome. Respect dark appearance, contrast, Reduce Motion and Reduce Transparency. No hover-dependent controls.

⌘F, arrows, Shift/⌘ selection, ⌘A, ⌘I, ⌘R, ⌘Z and Escape. Editing takes precedence. VoiceOver follows scope → rows → details → actions, announcing availability, counts and failures once. Save focuses the result list, Cancel returns to the opener, errors focus recovery.

### Build and verify

Each numbered change is a small PR, shared behaviour in Rust and drawing in all three shells.

| Order | Files | Visible acceptance |
|---|---|---|
| 1 | `HomeViews.swift`, `HomeLibraryBrowser.swift` | Messages never shift first row |
| 2 | `HomeLibraryBrowser.swift`, `library/fields.rs` | Count correct, key labelled once |
| 3 | `HomeWindow.swift`, `Shared/MacLayout.swift` | No normal-size overflow, style searchable |
| 4 | `library/intake.rs`, `contract/home.rs` | Typed groups and weighted counts |
| 5 | `IntakeReview.swift`, `RecordFields.swift` | Comparison preserves decisions |
| 6 | `write/batch.rs`, `library/adding.rs`, `HomeStore.swift` | Show finds every successful addition |
| 7 | `library.rs`, `HomeFindingRow.swift` | Findings distinguish warnings and corrections |
| 8 | `HomeViews.swift`, `service/document.rs` | Missing page produces no finding |
| 9 | `library/adding.rs`, `HomeShareSheet.swift` | No undisclosed transmission |

Pair with `IbisWindow.{Browse,IntakeReview,Library,Findings}.cs` and `ibis_window/{library,intake_review,findings,document_tools}.rs`. Localise, regenerate changed contracts, obtain Claude and Astra reviews where required. Run `scripts/dev.sh verify` and device checks. Repeat all six journeys, clean and mixed 2,600-work imports, partial save, stale Undo, offline lookup, restored minimum size, enlarged text and VoiceOver.

**Precedents.** Borrow Finder's selection feedback, Mail's search/filter pairing, Notes' navigation, Preview's optional inspector, Zotero's labelled fields, Papers' attachment access, Things' restraint and Craft's contextual actions. Leave out permanent extra panes, decorative cards and commands hidden behind hover.

**Limits.** I inspected the supplied pictures, project sources and installed application resources where available. Papers and Things are comparisons from familiarity. I couldn't verify live interfaces. Prototype the conditional bottom inset at the last visible row. Last Import requires retaining successful identities because today's batch result exposes only the last one. No files changed or external actions taken.