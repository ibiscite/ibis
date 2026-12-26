# 12: Interaction ideas from keyboard-first tools

Written 2026-10-19. Builds on the accepted [picker design](../design/picker-design.md) (seven rules, anatomy, window behaviour) and the [feature map](00-feature-map.md). It does not repeat what those already settle (format chip, More menu as cheat sheet, filter chips, Escape ladder, kept search, citation tray, footer tips, at-cursor form, page in the search, `?` overlay, transient clipboard markers). File 05 covers launchers *as citation tools*; this file looks at launchers, palettes, pickers, clipboard managers, text expanders and IMEs *as interaction design*, and asks what a citation picker can borrow.

Verdicts: **keep-simple** (small, fits the current rollout, little risk), **later** (good, but needs data, settings or a step not yet built), **experiment** (worth a prototype behind a setting; may be dropped), **reject** (conflicts with the rules or principles, or costs more than it gives). "Unverified" marks claims not confirmed from a primary source during this research.

## Summary: the ideas worth acting on

| # | Idea | Borrowed from | Verdict | Rollout step it fits |
|---|---|---|---|---|
| 1 | Footer names the primary action *and its target*: "↵ Insert into Word", "↵ Copy" on Wayland | Raycast action bar, Alfred modifier subtitles | keep-simple | 2 |
| 2 | Holding a modifier rewrites that label and the tray preview ("⌥↵ Copy as `\cite{}`") | Alfred `mods`, macOS alternate menu items, Maccy ⌥ | keep-simple | 2 / 7 |
| 3 | Format menu shows each format *rendered for the current selection*, not just names | Font pickers, Paste previews | keep-simple | 2 |
| 4 | Every action key works from every region (search, list, tray, preview) | 1Password Quick Access bug (shortcut shown but dead in details pane) | keep-simple | 2 |
| 5 | Search box must ignore Enter, arrows and filters during IME composition | IME candidate windows (Japanese/Chinese input) | keep-simple (correctness) | 2 |
| 6 | Result list as an ARIA combobox: focus stays in the box, list announced; F6 cycles regions; one key jumps to the page field | Zotero 8 screen-reader complaints; WAI-ARIA combobox | keep-simple | 2 / 7 |
| 7 | No-result state offers actionable rows (drop a filter, search abstracts, other library) | Raycast fallback commands | keep-simple | 2 / 5 |
| 8 | More menu (⌘K) searchable with synonyms ("references", "works cited" → session bibliography) | Superhuman, Raycast action search | keep-simple | 2 |
| 9 | Using a button or More item teaches its key once in the footer ("Next time: ⇧↵") | Superhuman "teaches shortcuts", Linear context menus | keep-simple | 5 |
| 10 | Right-click on a row opens the same action menu as ⌘K | Linear context menus | keep-simple | 2 |
| 11 | Undo over confirm: Escape discards the tray without a question; reopening within a minute brings it back | Superhuman Z-undo, Gmail undo | keep-simple (design change to propose) | 3 / 7 |
| 12 | Tray editing keys: Backspace removes a chip, ⌘/Ctrl+Z restores it, ⌥/Alt+↑↓ reorders | Zotero bubbles, Paste stack ordering | keep-simple | 7 |
| 13 | Tab moves from a selected row into its inline page / prefix / suffix fields, Spotlight-style | macOS Tahoe Spotlight actions, Raycast arguments, Zotero 10 locator hint | keep-simple | 7 |
| 14 | Keys typed between the shortcut and the first frame are never lost | Spotlight, Alfred (expected behaviour; unverified as a documented feature) | keep-simple (test) | 3 |
| 15 | "Context" section on an empty search: items selected or open in Zotero | Zotero 7–10 "Selected Items / Open Documents" | experiment (data availability unverified) | 6 |
| 16 | Frecency ranking with a "don't learn this session" switch and a clear button | IME learning + private mode, VS Code "recently used" | later | 6 |
| 17 | Local aliases / favourites ("thesis-main" → a reference) | Spotlight Quick Keys, Raycast aliases, Maccy pins | later | 6+ |
| 18 | Drag a row or tray chip out into any app | Bookends drag, every file manager | later | 7+ |
| 19 | "Search the selection": shortcut opens Ibis pre-filled with selected text; parses "(García & Okafor, 2021)" | Alfred Universal Actions | experiment | after 0.4 |
| 20 | Cite from a screenshot or pasted image via the OS's on-device OCR | PowerToys Text Extractor, macOS Live Text | experiment | after 1.0 |
| 21 | Drop a PDF on Ibis to find its reference | Finder/Explorer drag targets | later (needs attachment data) | 8 |
| 22 | Practice pane in first run: a sample text box and a synthetic library to try the shortcut safely | Raycast/Superhuman onboarding (rethought, no tour) | later | 9 |
| 23 | Templates may declare a fill-in field (choice or short text) shown in the tray | Espanso forms, TextExpander fill-ins, Raycast `{argument}` | later | after 0.4 |
| 24 | Sequential paste mode (each Ctrl+V pastes the next citation) | Paste "Paste Stack" | reject | — |
| 25 | In-app theme or extension store; AI commands in the picker; Ibis-side voice; ghost "suggested cite" at caret | Raycast Store/AI, Copilot-style inline hints | reject | — |

The short version: Ibis's design already has the right skeleton (one action menu, tray, filters, Escape ladder). What the best tools add is **precision about the next keystroke**: the footer always says what Enter will do and to which app, modifiers preview their variant, every key works from every pane, and IME and screen readers are first-class. Those are cheap and belong in steps 2–7.

---

## 1. Showing what will happen

**1. Name the action and the target.** Raycast's action panel runs "the first action in the list" on ↵ and shows it in the bottom bar; ⌘K shows the rest, each with its shortcut ([Raycast manual](https://manual.raycast.com/action-panel)). Alfred script filters give each result different subtitles for each held modifier (from Alfred's Script Filter JSON docs; not re-checked for this file). *Why it works:* the user never guesses what Enter does, which matters most for an app that types into another app.
*Ibis:* the footer's right side always reads `↵ Insert into Word` (target from the window Ibis remembers), `↵ Copy` when insertion is not possible (Wayland, elevated window, secure input), `⇧↵ Add to citation`. Words, not just icons (rule 6). If the target cannot be known, say `↵ Copy`, never a guess. **keep-simple.**

**2. Modifiers preview their variant.** macOS menus swap items while ⌥ is held; Maccy turns ↵ (copy) into ⌥↵ (paste) and ⌥⇧↵ (paste plain) ([Maccy README](https://github.com/weisJ/Maccy)); 1Password uses ⌥↵ for "open and fill" ([1Password shortcuts](https://support.1password.com/keyboard-shortcuts/)).
*Ibis:* while ⌥/Alt is held, the footer label and the scarlet preview text change to the alternate output (feature map: "switch output format for one copy with a modifier"), for example `[@garcia2021]` → `\cite{garcia2021}` or formatted → plain. Release restores it. No layout change, only text (rules 5, 7). **keep-simple.**

**3. Format menu renders each option.** Font menus and clipboard managers preview the actual content rather than a name.
*Ibis:* the Format ▾ menu lists `Pandoc  [@garcia2021, p. 4]`, `Typst  @garcia2021[p. 4]` … computed from the current selection, so the user picks by result. Falls back to names when nothing is selected. **keep-simple.**

**4. One key, one meaning, everywhere.** 1Password Quick Access displays "⇧↵ Fill in focused app", but the key does nothing when focus is in the details pane; reported 2022 and still open in Oct 2025: "highly incongruous with the shortcut displayed" ([1Password Community](https://www.1password.community/1password-at-home-31/shift-return-autofill-shortcut-doesn-t-work-in-quick-access-15069)).
*Ibis:* ↵, ⇧↵, ⌘K, ⌘1–5, ⌥↵ and Escape act identically whether focus is in the search box, list, tray or preview; a shared key table in the front end with a test per region. **keep-simple.**

**Rejected here:** Space to Quick Look (Finder, Alfred's ⇧). Space is a search character; → already opens the preview in the design.

## 2. Collecting several references

**Zotero 7's "Return, then Space to add another"** and its later promise of ⇧↑/↓ multi-select and drag reordering ([Zotero forums, 2024](https://forums.zotero.org/discussion/111073/available-for-beta-testin)); Zotero 10 made "+" add all selected items at once ([10.0 changelog](https://www.zotero.org/support/10.0_changelog)). Ditto can select several clips and paste them concatenated ([Ditto features](https://deepwiki.com/sabrogden/Ditto/1.2-features)). Paste's Paste Stack collects items in order and pastes them one per ⌘V, with a button to reverse order ([Paste help](https://pasteapp.io/help/using-paste-stack)).

**12. Tray editing keys.** *Ibis:* in the tray, ← → move between chips, Backspace removes one, ⌘/Ctrl+Z restores the last removal, ⌥/Alt+↑↓ (or ← →) reorders; order of addition is kept by default. ⇧↑/↓ in the list extends a selection and ⇧↵ adds all of it. **keep-simple** (with step 7).

**24. Sequential paste.** Paste Stack is clever but needs Ibis to intercept Ctrl+V in other apps and watch the clipboard. That takes a key people type with and makes Ibis act while hidden, both against the design's "Never" list. **reject.** The session bibliography (#356) covers the "collect then emit" need.

**Number-key picking** (IME candidates, Maccy ⌘1–9, Ditto). Ibis already uses ⌘/Ctrl+1–5 for formats. Showing row numbers only while a modifier is held would keep the list calm, but it adds a second meaning to number keys. **experiment**, only if users ask; not before formats settle.

## 3. Inline parameters

**13. Tab into fields, don't open a dialog.** macOS Tahoe Spotlight runs actions with parameters: type the content, Tab, fill the next field, Return ([AppleInsider](https://appleinsider.com/inside/macos-tahoe/tips/spotlight-got-a-huge-upgrade-in-macos-tahoe-heres-how-to-use-it)). Raycast puts up to three `{argument}` fields in the search bar, with defaults and option lists ([Raycast placeholders](https://manual.raycast.com/dynamic-placeholders)). Zotero 8 moved the page field into bubbles and screen-reader users found it "less direct and harder to access" ([Zotero forums](https://forums.zotero.org/discussion/comment/511930)); Zotero 10 added "guidance on how to type locators" in the input ([10.0 changelog](https://www.zotero.org/support/10.0_changelog)).
*Ibis:* Tab on a tray chip moves page → prefix → suffix as small inline fields labelled in words; ⇧Tab goes back; Enter finishes. When a row is selected and the search is empty, the placeholder reads "Add a page: p 45" (teaches #354 without a tour). Design conflict to note: Tab currently cycles the browse tabs on an empty search; inside the tray it should mean "next field", which is the platform convention. **keep-simple.**

**23. Template fill-ins.** Espanso forms declare text, choice and multi-select list fields, submitted with Ctrl+Enter ([Espanso forms](https://espanso.org/docs/matches/forms)); TextExpander fill-ins do the same; Raycast placeholders accept a fixed set of modifiers (`trim`, `uppercase`, `json-stringify`).
*Ibis:* a template (data, never code) may declare one or two named fields, `choice` or short `text`, shown as extra inline fields on the tray chip, for example a timestamp for media or "see also" as a choice. Modifiers, if any, come from a fixed allowlist and escaping stays automatic per target. **later.**

## 4. Undo

**11. Undo instead of "are you sure".** Superhuman: press Z within 10 seconds to undo the last action ([Superhuman help](https://help.superhuman.com/hc/en-us/articles/47278253460499-Undo)). The pattern trades a blocking question for a quiet recovery.
*Ibis:* the design asks once before Escape discards a non-empty tray. Proposed instead: Escape hides Ibis and keeps the tray in memory for the same minute as the kept search; the hide notice says "Citation kept for a minute: press ⌥Space to return" (actual shortcut). Fewer modal moments, nothing lost, still in memory only. This changes an accepted decision, so it is a proposal for the tracking issue, not a silent change. **keep-simple.**

**Undo inside the target app.** Ibis cannot undo text it typed into Word. *Ibis:* say how: the "Inserted" notice adds "Undo with ⌘Z in Word" for apps where a paste is one undo step. Cross-app undo by Ibis is **reject** (would need to drive the other app).

## 5. Discoverability

**8. Searchable actions with synonyms.** Superhuman's command palette guide: forgiving matching ("lnik" finds link), synonyms with the matched alias shown, ranking by use, and context ([Superhuman blog](https://blog.superhuman.com/how-to-build-a-remarkable-command-palette/)). Raycast filters actions with fuzzy matching in "Search for actions…" ([Raycast manual](https://manual.raycast.com/action-panel)).
*Ibis:* the More menu gets a filter field; each action has a few synonyms in its own wording file ("reference list", "works cited", "bibliography"), and the row shows "matched: works cited" so the user learns Ibis's word. Translators supply synonyms per language. **keep-simple.**

**9. Teach the key at the moment of use.** Superhuman's palette "teaches shortcuts" by showing them when commands run; Linear's context menus are "a great tool for onboarding and teaching" keys ([Linear](https://linear.app/now/invisible-details)).
*Ibis:* when an action is reached by mouse or through More, the footer tip slot shows "Next time: ⇧↵" once, then retires (uses the existing seen-flag mechanism). **keep-simple.**

**10. Right-click = ⌘K.** Linear exposes the same actions on right-click. *Ibis:* right-click (or the Menu key, ⇧F10) on a row opens the More menu scoped to that row, one menu everywhere (rule 1). **keep-simple.**

**Prefix modes.** GitHub's palette uses `>` for commands, `#` issues, `@` users, `?` help, and shows the current scope at top left ([GitHub docs](https://github.com/github/docs/blob/main/content/get-started/accessibility/github-command-palette.md)). Ibis already has `#`, `a:`, `y:` and plans `?`. *Ibis:* add `>` in an empty box as a typed door to the More menu; keep the list short so prefixes stay memorable. **keep-simple.**

**7. Useful empty results.** Raycast shows "fallback commands" when nothing matches, configurable from that section ([Raycast manual](https://manual.raycast.com/fallback-commands)).
*Ibis:* when nothing matches, show rows that act: "Remove filter y:2019–2022 (12 results)", "Search abstracts and notes", "Search all libraries", "Open this search in Zotero" (local `zotero://` link). Each row shows the count it would give when cheap to compute. A "Search the web" fallback would send the query outside the device via the browser; that is a privacy decision for the maintainer, so **later / ask**. Rest **keep-simple.**

## 6. Feedback

The design already says "copied, inserted, or why not". Two refinements:

- **Exact result in the notice:** "Inserted `[@garcia2021, p. 4]` into Word · clipboard restored" or "Copied. Word runs as administrator, so Ibis could not type into it. Press Ctrl+V." Screen readers get the same sentence politely. **keep-simple.**
- **Don't pollute clipboard history:** Maccy by default ignores copies marked transient or concealed ([Maccy README](https://github.com/weisJ/Maccy)), confirming that the markers in the feature map's 0.4 plan are honoured by real clipboard managers. macOS Tahoe Spotlight now keeps its own clipboard history (8 h by default) ([AppleInsider](https://appleinsider.com/inside/macos-tahoe/tips/spotlight-got-a-huge-upgrade-in-macos-tahoe-heres-how-to-use-it)); whether it honours the same markers is **unverified** and worth a manual test.

## 7. Speed

**14. Type-ahead.** In Spotlight and Alfred the first letters typed right after the shortcut land in the box. *Ibis:* the window is created at start and only shown; a test presses the shortcut and types within 50 ms and expects the full query. **keep-simple.** (Documented behaviour of those apps is unverified; this is an expectation, not a quote.)

**15. Context first.** Zotero's quick-format dialog offers "Selected Items" and "Open Documents": with a PDF open, Return picks it, Return inserts; users called it "a clever feature" and asked for the list to stay open after a pick ([Zotero forums](https://forums.zotero.org/discussion/111073/available-for-beta-testin)).
*Ibis:* on an empty search, a "In Zotero now" section shows items selected or open in Zotero, above Recently cited. Whether Zotero's local API exposes the selection or open reader tabs is **unverified**; if not, this needs a Zotero-side component, which the feature map rejects. **experiment.**

**16. Frecency, with a private mode.** IMEs learn from what you pick, and the Microsoft Japanese IME has a private mode that stops learning ([Microsoft Learn](https://learn.microsoft.com/en-us/globalization/input/japanese-ime)); VS Code puts "recently used" commands first. *Ibis:* rank by recent and frequent citing (identity only, on device, per #45), plus a More action "Don't remember this session" and a clear button. **later.**

**17. Aliases and favourites.** Spotlight Quick Keys assign a short trigger to an action; Maccy pins an item with its own shortcut. *Ibis:* pin a reference to a short local alias ("tm" → thesis main source) stored in Ibis settings, never in the library; typed aliases rank first. Needs the settings ADR. **later.**

## 8. Accessibility

**6. Screen readers and keyboards.** The clearest evidence in this area is negative: Zotero 8's new dialog made the page field hard to reach, focus order "can change depending on the dialog state", and moving between areas with Tab is "cumbersome" ([Zotero forums](https://forums.zotero.org/discussion/comment/511930)). The Windows emoji panel is mainly mouse-driven and kaomoji/symbols have no search ([Office Watch](https://office-watch.com/2023/windows-11-emoji-panel/)).
*Ibis:*
- The search box is an ARIA combobox: DOM focus never leaves it while ↑↓ move `aria-activedescendant` through the list, so typing and announcing coexist (WAI-ARIA combobox pattern).
- Fixed region order, independent of state: search → list → tray → footer; F6 / ⇧F6 cycle them; ⌘/Ctrl+L focuses the search, ⌘/Ctrl+P (or a key chosen after a conflict check) jumps to the page field of the selected tray chip.
- Each tray chip is a labelled group ("García 2021, page 4, remove button").
**keep-simple.**

**5. IME composition.** Japanese and Chinese input use Space to convert, number keys and arrows to choose a candidate, and Enter to confirm ([Microsoft Learn](https://learn.microsoft.com/en-us/globalization/input/japanese-ime)). If the picker treats that Enter as "insert", the user inserts the wrong reference or a half-typed query.
*Ibis:* while `isComposing` is true, ignore Enter, ↑↓, Tab and chip conversion; search runs on committed text only. Add a fixture-driven front-end test with simulated composition events, and manual tests with the Japanese, Chinese (Pinyin) and Korean IMEs on each platform. This is a correctness item (P2 class), not an enhancement. **keep-simple.**

**Voice.** Dictation (macOS Dictation, Windows Win+H) types into any focused text box, so Ibis gets voice input for free if its search box behaves like a normal text field. *Ibis:* test dictation into the box. An Ibis speech engine is **reject** (size, and most engines need the network).

## 9. Theming and looks

Raycast's custom themes and Theme Studio need a Pro subscription ([Raycast manual](https://manual.raycast.com/custom-themes)). The design already chose native material plus system accent and leaves "alternative looks" for later.
*Ibis:* no theme store. If looks come, they are a handful of token sets (data) chosen in settings, all passing the 4.5:1 rule. **later**; a downloadable theme gallery is **reject** (network, and a review burden for little gain).

## 10. First run

**22. Succeed before you leave the window.** Superhuman is known for guided onboarding and Raycast for a short first-launch setup (both well documented in reviews; details unverified). The design forbids a pop-up tour. *Ibis:* the settings window's first page shows the shortcut recorder (warning about Ctrl+Shift+Space, Ctrl+Space, AltGr combinations), the detected sources, and a practice text box. With no library connected, a built-in synthetic sample library lets the user press the shortcut, pick, and see the citation appear in that box. The sample is clearly labelled and never mixed into real results. **later** (step 9).

## 11. Delight that stays calm

- **The citation travels.** On insert, the scarlet tray text shrinks toward the "Inserted" pill (200 ms, fade only with reduced motion). It explains where the citation went (rule 7). **later.**
- **Quiet count.** The footer's library-status area can say "4 cited today · Session bibliography" once the session bibliography exists; a link, not a badge. **later.**
- **Double-tap trigger** (Bookends double-tap Shift/⌘, called "Lovely … inter-app polish" by a Tinderbox user, [Eastgate forum](https://forum.eastgate.com/t/bookends-floating-citations/1539)): already an after-1.0 experiment in the feature map; not repeated.
- **Confetti, sounds, streaks:** **reject**; they fight rule 7 and the calm tone of writing work.

## 12. Experimental: citing from what is on screen

**19. Search the selection.** Alfred's Universal Actions: select text, a file or a URL anywhere, press ⌘/, and get actions for it ([Alfred help](https://www.alfredapp.com/help/features/universal-actions/)).
*Ibis:* an optional second shortcut opens Ibis with the selected text as the query. If the selection looks like a DOI, ISBN or "(García & Okafor, 2021)", Ibis turns it into identifier search or author + year filters and shows the match as the first row. Converting author-year text from a draft into Pandoc keys becomes "select, shortcut, Enter". Reading the selection without touching the clipboard needs accessibility APIs (macOS AX, Windows UI Automation); simulating a copy would overwrite the clipboard and is not acceptable. Not possible on Wayland. **experiment** (after insertion in 0.4, which builds the same platform plumbing).

**20. Cite from a screenshot.** PowerToys Text Extractor: Win+Shift+T, drag a region, recognised text goes to the clipboard; languages depend on installed OCR packs ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/powertoys/text-extractor)). macOS Live Text does the same on device.
*Ibis:* the low-cost version needs no screen capture: paste an image (⌘/Ctrl+V with an image on the clipboard) or drop one into the search box; Ibis runs the OS's on-device OCR (Windows.Media.Ocr, Apple Vision) and uses the text as the query, with "From image: …" shown so nothing is hidden. Screen-region capture would need screen-recording permission on macOS and is skipped. Linux has no built-in OCR, so the feature is absent there and says so. Whether every OS engine runs fully offline must be confirmed before shipping (**unverified** for Windows). **experiment**, after 1.0.

**Cite the PDF you are reading.** The writing app is the window Ibis came from, so Ibis does not know which PDF is open elsewhere; reading other windows' titles needs extra permissions (on macOS, screen recording for window names) and would expose window titles. *Ibis:* prefer explicit routes: **21.** drop a PDF on Ibis to find the reference whose attachment path or DOI matches (**later**, needs attachment data from step 8), and idea 15 (open in Zotero). Window-title sniffing is **reject**.

**Cite bubble near the caret.** The at-cursor form is already planned. A Copilot-style ghost suggestion of a citation inside the document would require reading the document text through accessibility APIs and guessing; that conflicts with privacy and "never guess". **reject.**

**18. Drag out.** Bookends lets users drag a reference into Tinderbox with ⌥⌘ to make a link ([Eastgate forum](https://forum.eastgate.com/t/bookends-floating-citations/1539)). *Ibis:* dragging a row or tray chip drops the citation text (and HTML for formatted styles) into the drop target. On Wayland, where pasting into other apps is blocked, drag-and-drop between apps is part of the protocol, so this could be the one way to "insert" there; Tauri support for drag-out is **unverified** and needs a spike. **later.**

## 13. What to skip

| Idea | Source | Why not |
|---|---|---|
| Extension store inside Ibis | Raycast Store, PowerToys Command Palette Extension Gallery ([devblogs, June 2026](https://devblogs.microsoft.com/commandline/powertoys-0-100-is-here-new-shortcut-guide-command-palette-improvements-and-much-more/)) | Network, code execution, review load. Ibis offers `--json`, CAYW and MCP instead; templates and styles stay files the user adds |
| AI commands in the picker | Raycast AI | AI writing is out of scope; MCP serves AI assistants from outside |
| Sequential paste | Paste | Intercepts Ctrl+V; acts while hidden |
| Global clipboard capture or history | Maccy, Ditto, Win+V | Not Ibis's job; privacy |
| Paywalled or downloadable themes | Raycast Pro | See §9 |
| Emoji-panel style tabbed mega-picker | Windows Win+. | Mouse-first, search missing in some tabs; Ibis's anatomy is one list |

## Per-source notes

Short notes on each tool studied, for later lookup.

- **Raycast** (macOS; Windows beta 2025–26; free core, Pro paid). ↵ runs the primary action; ⌘K/Ctrl K action panel lists every action with its key, grouped, fuzzy-searchable; destructive actions in red; inline sub-forms (hotkey recorder, alias field) inside the panel. Snippets and quicklinks support `{argument}`, `{cursor}`, `{clipboard}`, `{selection}`, date placeholders and chainable modifiers. Fallback commands fill the no-result state. Custom themes are Pro-only. Sources: [action panel](https://manual.raycast.com/action-panel), [placeholders](https://manual.raycast.com/dynamic-placeholders), [fallbacks](https://manual.raycast.com/fallback-commands), [themes](https://manual.raycast.com/custom-themes).
- **Alfred** (macOS, Powerpack paid). Universal Actions on any selection (⌘/), → shows actions, File Buffer collects files for one action. [Universal Actions](https://www.alfredapp.com/help/features/universal-actions/).
- **Spotlight, macOS Tahoe (26)**. Actions with Tab-separated parameters, Quick Keys, ⌘1–4 categories, clipboard history kept 8 h by default. [AppleInsider](https://appleinsider.com/inside/macos-tahoe/tips/spotlight-got-a-huge-upgrade-in-macos-tahoe-heres-how-to-use-it), [TechCrunch](https://techcrunch.com/2025/06/09/apple-updates-spotlight-to-take-actions-on-your-mac/).
- **PowerToys Command Palette** (Windows, MIT). 0.100 (June 2026) added an Extension Gallery and per-monitor Dock. [devblogs](https://devblogs.microsoft.com/commandline/powertoys-0-100-is-here-new-shortcut-guide-command-palette-improvements-and-much-more/). Kept-search setting already cited in the design.
- **Superhuman**. Palette principles: one shortcut, every action, teaches keys, fuzzy + synonyms, ranking, context; Z undoes within 10 s. [blog](https://blog.superhuman.com/how-to-build-a-remarkable-command-palette/), [undo](https://help.superhuman.com/hc/en-us/articles/47278253460499-Undo).
- **Linear**. Context menus with shortcuts as teaching tools; triangle "safe area" so diagonal mouse moves don't close submenus (relevant if the More menu ever has submenus: avoid them, or use the safe area). [Linear](https://linear.app/now/invisible-details).
- **GitHub / VS Code palettes**. Prefix modes `>` `#` `@` `/` `!` `?`; scope shown at top left; VS Code lists recently used commands first. [GitHub docs](https://github.com/github/docs/blob/main/content/get-started/accessibility/github-command-palette.md).
- **Notion / Slack inline menus**. Trigger character opens a filtered list at the caret; Escape keeps the typed text. The lesson for an at-cursor form: dismissing must leave the user's text untouched. (General knowledge; not re-checked.)
- **Emoji pickers**. Windows Win+. offers MRU, emoji, GIF, kaomoji, symbols, clipboard tabs; mostly mouse-driven ([Office Watch](https://office-watch.com/2023/windows-11-emoji-panel/)). macOS ⌃⌘Space opens at the caret with search focused (general knowledge).
- **1Password Quick Access**. ⌥⌘\ (macOS 26+) or Ctrl+Shift+Space; → shows all actions; ⌘C / ⇧⌘C / ⌥⌘C copy different fields; ⌘1–9 switch collections; the ⇧↵ fill bug above. [shortcuts](https://support.1password.com/keyboard-shortcuts/). Note: Ctrl+Shift+Space is also 1Password's Windows/Linux default, one more reason (with #133) for Ibis not to use it.
- **Maccy** (macOS, MIT). ↵ copy, ⌥↵ paste, ⌥⇧↵ paste plain, ⌘1–9 quick picks, pins with shortcuts, ignores transient/concealed types. [README](https://github.com/weisJ/Maccy).
- **Paste** (macOS/iOS, subscription). Paste Stack: ordered collection pasted one per ⌘V, reversible. [help](https://pasteapp.io/help/using-paste-stack).
- **Ditto** (Windows, GPL). Quick Paste window at caret, cursor or last position; multi-select paste; regex search; groups. [features](https://deepwiki.com/sabrogden/Ditto/1.2-features).
- **Espanso** (cross-platform, GPL) and **TextExpander** (paid). Forms with text, choice and list fields; Ctrl+Enter submits. [Espanso forms](https://espanso.org/docs/matches/forms).
- **IME candidate windows** (Microsoft Japanese IME). Space converts, number keys pick, Tab expands to a grid, private mode stops learning. [Microsoft Learn](https://learn.microsoft.com/en-us/globalization/input/japanese-ime).
- **Overleaf**. `\cite{` autocompletes keys; free tier matches keys only, premium searches author, title, journal, year and linked managers. [Overleaf docs](https://docs.overleaf.com/citing-and-references/adding-citations-and-references/searching-for-references).
- **Typst web app**. Label autocompletion since 0.9 ([changelog](https://www.typst.app/docs/changelog/0.9.0)); whether completions show reference titles is unverified.
- **Zotero 8–10 citation dialog**. List and Library modes keep added items and query when switching; bubbles hold locator, prefix, suffix; locators typed in the search ("l. 10"); "Selected Items" and "Open Documents" suggestions; 10.0 (Aug 2026) restored a preview pane and added locator guidance. Screen-reader users report harder access than the classic dialog. [Zotero 8 blog](https://www.zotero.org/blog/zotero-8/), [10.0 changelog](https://www.zotero.org/support/10.0_changelog), [forum](https://forums.zotero.org/discussion/comment/511930).
- **Bookends floating citations** (macOS, paid). Double-tap a modifier (Shift by default; Control, Command, Option or Caps Lock selectable) to open; shows the invoking app's icon and name. [Eastgate forum](https://forum.eastgate.com/t/bookends-floating-citations/1539), [Zotero forum thread asking for the same](https://forums.zotero.org/discussion/106475/floating-citation-window). Showing the target app's name in the window is the same idea as idea 1.

## Lessons for Ibis

| Lesson | Action | Why (1–2 lines) |
|---|---|---|
| Say what Enter will do, to which app | adopt-rethought (ideas 1, 2) | The biggest trust gap for an app that types elsewhere; Bookends and Raycast both show it |
| One key, one meaning in every pane | adopt (4) | 1Password shows a key that silently fails; Ibis's "never fail silently" covers keys too |
| IME-safe search box | adopt (5) | Ibis searches "in any language"; Enter during composition must not insert |
| Combobox semantics, fixed region order, direct page key | adopt (6) | Zotero 8's regression is the live counterexample |
| Actionable empty states, searchable More with synonyms, teach-on-use | adopt (7–10) | Cheap, reuse existing footer tips and menu, no tour |
| Undo over confirmation for the tray | adopt-rethought (11), propose in tracking issue | Fewer modal stops; memory only |
| Inline Tab fields for page / prefix / suffix | adopt (13) | Spotlight Tahoe and Zotero 10 converge on in-line parameters |
| Context and frecency | complement (15, 16) | Valuable, but depends on Zotero data and the local history (#45) |
| Selection, image and drop as queries | experiment (19–21) | Novel among citation tools; each needs platform plumbing and a privacy check |
| Stores, AI commands, sequential paste, theming marketplace | skip | Conflict with no-network, data-not-code or "never take keys" |

## Sources

- Raycast manual: [Action panel](https://manual.raycast.com/action-panel), [Dynamic placeholders](https://manual.raycast.com/dynamic-placeholders), [Fallback commands](https://manual.raycast.com/fallback-commands), [Custom themes](https://manual.raycast.com/custom-themes)
- Alfred: [Universal Actions](https://www.alfredapp.com/help/features/universal-actions/)
- Apple Spotlight (macOS Tahoe): [AppleInsider](https://appleinsider.com/inside/macos-tahoe/tips/spotlight-got-a-huge-upgrade-in-macos-tahoe-heres-how-to-use-it), [TechCrunch](https://techcrunch.com/2025/06/09/apple-updates-spotlight-to-take-actions-on-your-mac/)
- PowerToys: [0.100 release post](https://devblogs.microsoft.com/commandline/powertoys-0-100-is-here-new-shortcut-guide-command-palette-improvements-and-much-more/), [Text Extractor](https://learn.microsoft.com/en-us/windows/powertoys/text-extractor)
- Superhuman: [How to build a remarkable command palette](https://blog.superhuman.com/how-to-build-a-remarkable-command-palette/), [Undo](https://help.superhuman.com/hc/en-us/articles/47278253460499-Undo)
- Linear: [Invisible details](https://linear.app/now/invisible-details)
- GitHub: [Command palette docs](https://github.com/github/docs/blob/main/content/get-started/accessibility/github-command-palette.md)
- 1Password: [Keyboard shortcuts](https://support.1password.com/keyboard-shortcuts/), [⇧↵ fill bug thread](https://www.1password.community/1password-at-home-31/shift-return-autofill-shortcut-doesn-t-work-in-quick-access-15069)
- Maccy: [README](https://github.com/weisJ/Maccy); Paste: [Paste Stack](https://pasteapp.io/help/using-paste-stack); Ditto: [features overview](https://deepwiki.com/sabrogden/Ditto/1.2-features)
- Espanso: [Forms](https://espanso.org/docs/matches/forms)
- Microsoft: [Japanese IME](https://learn.microsoft.com/en-us/globalization/input/japanese-ime); [Windows 11 emoji panel (Office Watch)](https://office-watch.com/2023/windows-11-emoji-panel/)
- Overleaf: [Searching for references](https://docs.overleaf.com/citing-and-references/adding-citations-and-references/searching-for-references); Typst: [0.9.0 changelog](https://www.typst.app/docs/changelog/0.9.0)
- Zotero: [Zotero 8 blog](https://www.zotero.org/blog/zotero-8/), [10.0 changelog](https://www.zotero.org/support/10.0_changelog), [Faster citing of selected and open items](https://forums.zotero.org/discussion/111073/available-for-beta-testin), [Screen reader and classic mode](https://forums.zotero.org/discussion/comment/511930), [Floating citation window request](https://forums.zotero.org/discussion/106475/floating-citation-window)
- Bookends: [Eastgate forum, floating citations](https://forum.eastgate.com/t/bookends-floating-citations/1539), [Sonny Software forum, disabling floating citations](https://www.sonnysoftware.com/phpBB3/viewtopic.php?p=24275)
