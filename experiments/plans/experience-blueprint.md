# Ibis experience blueprint

Dec 6, 2026

Ibis should have three depths of use, one per length of task: **Summon** (the picker, about 2 seconds), **Look** (Peek and citation details, about 10 seconds) and **Do** (document jobs that take minutes). Today the picker carries almost everything, and the Do depth exists only in the terminal. That is why Ibis still forces the terminal for checking documents, reviewing AI proposals, adding references, sharing packs and granting AI access to file text.

## Summary

- **The picker stays a launcher.** The layout spec on the build branch is right for it. This blueprint adds a searchable palette, key help, citation tokens in the preview strip, scope chips and a few quality-of-life details.
- **Every CLI job gets a GUI door.** The recommended door is one small Ibis window for document jobs: This Document, Cited, Inbox and Share. It is not a library browser; browsing stays in Zotero or the picker. Both critics argued for no new window, so that is option B below.
- **Settings has 8 pages plus About, and grows by drill-down.** Each library and each connected app is a row that opens its own detail page.
- **AI access becomes a visible permission list per app**, with a Pause All switch, an activity log and an Inbox for proposals. File text and proposed changes are each one switch, not a hand-edited setting or flag.
- **Native first, same skeleton.** Each system keeps its own window chrome, menus and controls. The order of parts, the words and the keys are shared.

## Direction choices

These change the product's shape. Each lists the recommended option first. Decided on 6 Dec: one small Ibis window for document jobs. The rest follow option A unless changed.

| Choice | Option A (recommended) | Option B | Why A |
| --- | --- | --- | --- |
| Where minutes-long jobs live | One Ibis window for document jobs (This Document, Cited, Inbox, Share); no library browsing | No new window: each job opens its own sheet or small window from the palette, the tray or a dropped file (Gemini and Sol) | Jobs share one place to find them again; the list of findings needs room. B is fine if you want Ibis even thinner |
| How actions are found | One searchable palette in the picker frame (Cmd/Ctrl+K or ">"), with the native Actions menu kept for the mouse | Native menus only, as the Windows and Linux guide says today | 40+ commands can't be typed into in a menu. Both critics agree |
| Peek | On demand, like Quick Look: beside the picker on Mac and Windows, inside the frame on Linux | A split detail pane inside the picker on all three (Gemini) | Keeps the picker narrow; Wayland can't place a sibling panel, so Linux folds it in |
| First run | One Welcome screen (layout spec) with a live practice field and "Cite by DOI now" | Open straight into the picker with a setup banner (Gemini, from Things and Bear) | A first run from the launcher has no app to paste into; Welcome gives a safe place to try |
| Enter during a multi-reference draft | Delivers the added references plus the highlighted one, shown dimmed in the strip until added (today's behaviour, made visible) | Delivers only references added on purpose (Sol, from Zotero's dialog) | Keeps the fast "type, Shift+Enter, type, Enter" path; the dimmed token removes the surprise |
| AI defaults | Citation data on when connected (your 4 Dec pick); file text and changes asked per app and library | Connecting grants no library at all (Codex) | Your earlier decision; Pause All covers the cautious case |
| Small surprises | Keep, text only, off-able; no motion by default | Cut (both critics) | Playful touches are part of the vision, and no-trimming applies |

## Who uses Ibis

Six kinds of user share one path: summon, find, deliver. They differ in where they start and where they hit a wall today. Each wall below is a real gap in the build branch, checked against the parity table and the code.

| User | First minute | Daily loop | Wall today | Fix |
| --- | --- | --- | --- | --- |
| Beginner, no setup | Welcome, Try Sample References, a practice paste | Shortcut, type a surname, Enter | Doesn't know the keys beyond Enter; on Linux a standing notice says shortcuts are unavailable | Cmd/Ctrl+/ key help; one tip per opening, chosen from what they haven't used yet; shortcut problems move to Welcome and Settings |
| Academic with Zotero | Use Zotero is found and chosen in one click | Cite into Word or LaTeX, several references, pages | Collections, tags and group libraries can't be browsed in the picker; no Library window on Windows or Linux; Word gaps (unlink, uncited entries) | Scope chips (in:, #tag, lib:) with autocomplete; open at the page in their own viewer; Word gaps closed in the picker's Word section |
| No reference manager | Choose a .bib, or nothing to choose | Paste a DOI, cite it, keep a list | Paste to add was decided but not built; a folder of PDFs and EndNote work only in the CLI | No-match row "Add 10.1234/... to thesis.bib"; Welcome tile "Start a references file"; folder and EndNote as library choices |
| Power and keyboard user | Rebinds the summon key, sets density and row fields | Typed filters, Shift+Enter, Cmd+1 to 9, formats per app | Actions is a menu, not searchable on Windows and Linux; no settings keys shown; no CLI install from the app | Searchable palette; each setting shows its file key; Install Command Line Tool in Advanced |
| Law, medicine, journalism, policy, patents, Wikipedia | Picks a style (OSCOLA, Bluebook-like, AMA, Vancouver, wiki templates) | Pinpoint locators (paragraph, section, time), web pages with read dates | Style choice is buried in a long catalogue; no pinned favourites; locator types not obvious | Format popover with search, pinned styles and a Recommended for your field group; locator field that offers the type's own units |
| AI-app user | Connects Claude, Cursor or Codex in Settings | Asks the assistant to find and cite; proposes adds | File text needs a hand-edited setting; writes need a hand-added flag; no proposal review screen; no log of what the assistant asked | AI page with per-app switches, an Inbox for proposals, and an activity log |

## Moving around

The picker is the hub: every way in lands there, and every other surface is one key or one click from it. Highlighted boxes are new.

*Diagram: Every surface is one key from the picker (surface map · ways in, the picker, what unfolds, the windows behind it)*

Ways in\
Summon\
Look and adjust\
Summon shortcut · Cmd/Ctrl+Shift+Y\
Selected text · becomes the query\
Reopen last citation · Cmd/Ctrl+E (new)\
Tray or menu bar · Open, recent citations\
Picker · Search and scope chips · Results · title, byline, year · a check when chosen · Preview strip · Format, Actions, Paste\
Peek · Cmd+Y, Alt+P or Ctrl+I\
Page and prefix · Cmd/Ctrl+L\
Format · Cmd/Ctrl+Shift+F\
Key help · Cmd/Ctrl+/ (new)\
Searchable palette · Cmd/Ctrl+K or >\
Your document · Paste, or copy with a reason\
Enter\
Tray, menu bar and\
palette open these\
Ibis window (new) · This Document, Cited, Inbox, Share · Cmd/Ctrl+Shift+L\
Settings · Grouped sidebar, a page per library and app · Cmd/Ctrl+,

Keyboard rules that hold everywhere:

- **Focus starts in search** and returns there after any popover closes.
- **Arrows move, Enter delivers, Shift+Enter adds, Tab reaches controls.** Esc steps back one layer.
- **Every action has three doors:** a visible control, its key, and the palette. The palette shows each command's key, so using it teaches the shortcut.
- **Mouse parity:** click highlights, double-click delivers, the row's trailing Add adds, right-click opens the row menu, and the citation can be dragged into any app.
- **The Ibis window and Settings** keep their own native navigation: sidebar, then content, with Cmd/Ctrl+1 to 9 selecting sidebar items on Windows and Linux, as Mail does on the Mac.

## Previews and visual weight

The person is choosing a source, so results carry the most weight. The preview is the second voice: quiet, but exactly what Enter will deliver. Gemini and Codex agreed on this order.

*Diagram: Results lead; the preview is quiet but exact (picker anatomy · five levels of visual weight)*

vale 417\
Best matches · Lantern Signals Across the Tidal Flats · Avery Vale, Noa Finch · Coastal Studies · 2021 · Lantern Maps of the Upper Estuary · Yui Sato · Estuary Review · 2023 · Lantern Keepers and Their Weather Logs · Quinn Reed · Harbour Press · 2016\
Vale and Finch 2021, p. 417 · + Sato 2023 (highlighted)\
APA · Actions · Paste into Word\
1 Query · Largest type: 22 pt Mac, 18 Windows, Linux · 2 Highlighted row · System selection fill, title semibold 14 · 3 Other rows · Bylines and years in secondary ink · 4 Preview strip · Quiet tint, 13 regular, styled as delivered · Added references are pills; the highlighted · one trails dimmed until added · 5 Action row · One accent button names the destination

How each preview behaves:

- **Preview strip.** One steady line, two only for long notes or legal citations. Rendered italics, small caps and superscripts in reading type; key syntaxes (`\cite{}`, `[@key]`) in monospace. A format-loss warning is a small inline badge beside it, never a banner that moves the layout.
- **Citation tokens.** Each added reference is a pill with its locator ("p. 417"). Arrow keys or a click select a pill; Cmd/Ctrl+L edits its page and prefix; Backspace removes it. The highlighted, not-yet-added reference trails dimmed, so what Enter does is never a surprise.
- **Format popover.** Highlighting a style re-renders the strip in that style, plus the bibliography entry, before anything is chosen.
- **Peek.** On demand (Cmd+Y on Mac, Alt+P or Ctrl+I elsewhere): full record, citation and bibliography entry. Beside the picker on Mac and Windows; inside the frame on Linux, where Wayland can't place a sibling panel. It never takes focus, so typing goes on.
- **Word.** When Word is in front and live fields are on, the strip says "Editable citation" in its leading label, and the number a numbered style will get is explained there, not guessed.

## Add, move, drop

Most of the change is adding a GUI door to work the engine and CLI already do. Nothing a power user relies on is removed. The two drops are standing notices and duplicate controls.

| Change | What | Where it goes | Why |
| --- | --- | --- | --- |
| Add | Ibis window for document jobs: This Document, Cited, Inbox, Share | Its own window on all three; tray, Actions, Cmd/Ctrl+Shift+L | Minutes-long jobs need a place that isn't a 640-wide launcher. Browsing stays in Zotero or the picker, so this is not a reference manager |
| Add | Check a document (links, DOIs, missing keys) | Ibis window › This Document; drop a .docx, .odt, .md, .tex or .qmd on it | Roadmap priority 3; `ibis check` is CLI only |
| Add | Export what a document cites (.bib, CSL-JSON) and Finish document (static copy) | Ibis window › This Document | Same jobs as `ibis check` and `ibis format`, CLI only today |
| Add | Cite by identifier (DOI, PMID, arXiv, ISBN, URL, BibTeX), then optionally add it to a .bib or CSV | Picker no-match row: cite now, save as a separate choice | Decided 2026-12-04, not built |
| Add | Start a references file | Welcome tile and Library | No-manager users have nothing to choose on day one |
| Add | Folder of PDFs and EndNote export as library kinds | Welcome, Settings › Libraries | CLI only today |
| Add | Inbox for AI proposals (approve, edit, reject) | Ibis window › Inbox, with a count on the tray icon | Decision 0055 needs an in-app confirm; only `ibis proposals` exists |
| Add | Share pack (list, .bib, PDFs) | Ibis window › Share, and picker Actions "Share these references" | CLI only today |
| Add | Scope chips: in:collection, #tag, lib:, y:, type: with autocomplete | Picker, under search | Engine syntax exists; chips (F9) and browsing are missing |
| Add | Keyboard help (Cmd/Ctrl+/) | Picker overlay; GNOME uses its shortcuts dialog | Built from the engine's key table, so never stale |
| Add | Searchable command palette in the picker frame | Cmd/Ctrl+K and ">" | Actions has 40+ commands; a menu can't be typed into on Windows or Linux |
| Add | Reopen last citation (Cmd/Ctrl+E) | Picker key, tray, Actions | Decided 2026-12-04, open on all three |
| Add | Recent citations in the tray menu (last 5, re-copy) | Tray and menu bar | Clipboard-manager habit (Maccy, Windows Win+V); zero cost |
| Add | Row context menu: Copy Key, DOI, BibTeX, Entry, Link; Open PDF; Reveal in Zotero | Right-click or Shift+F10 on a row | Mouse users have no path to these today |
| Add | Word: Unlink citations, Add uncited works to the bibliography | Picker Word section and the pane | Known Word gaps (2026-12-05) |
| Add | LibreOffice live citing in an open document | Picker delivery when Writer is in front | Roadmap priority 2; today a headless runner on closed files only |
| Add | Selection as the query, and Search from Screen | Windows and Linux (Mac has both) | Parity |
| Add | Install Command Line Tool, settings backup and restore, full About | Settings › Advanced and About | Open on all three |
| Move | "Pasting is off", "Shortcuts unavailable", "Where you left off" | Out of the picker into Settings, Welcome and the draft section | Standing state is not news (layout spec) |
| Move | Camera and gear buttons | Into Actions, keys kept | One quiet header (layout spec) |
| Move | Online lookups (DOI lookup, retraction, dead links, archive) | A "Look up online" row on no-match and in the row menu, not only buried in Actions | They answer "not in my library", so show them at that moment |
| Move | Word commands | A Word section in the palette that shows only when Word is in front | Keeps the palette short in other apps |
| Move | AI apps and writing apps | Separate sidebar pages under Connections, one page per app | One combined page can't grow |
| Drop | Standing notices in the picker | Replaced by the button label and Settings | Noise that teaches people to ignore notices |
| Drop | Disabled Copy button, and Clear and Close looking alike on Linux | n/a | A control that can't act shouldn't show; two look-alike buttons cause misclicks |
| Defer | Reader, Google Docs, Notion destination | Later phases | Roadmap order |

Added after the critic round:

- **Add a .csl file and pin styles** from the format popover, plus field templates (Wikipedia's cite templates, legal pinpoint styles). Gemini: specialist writers have no GUI path today.
- **Open at the cited page in the person's own viewer** (Preview, SumatraPDF, Okular, Zotero), then return to the intact draft. Codex: checking the evidence comes before citing it.
- **Say "Insert Editable Citation" in Word before delivery**, and offer Copy as Text explicitly if the field fails. Codex: a silent downgrade surfaces at submission.
- **Pause All AI Access** in Privacy and in the tray menu. Gemini: one obvious kill switch.
- **Engine-owned citation tokens** in the preview strip, editable in place (page, prefix, order). Gemini, from Zotero's Quick Format and Linear's pills.

## Settings and configuration

Settings keeps 8 pages plus About, and grows by drill-down: a new library, app or remembered site adds a row that opens its own detail page. Both critics pushed the layout spec's 10 fixed pages down, because several would hold one or two rows. The engine already declares every pane, row and search word once, so this is a change to the declaration, not to three shells.

| Page | Holds | Drills down into |
| --- | --- | --- |
| General | Summon shortcut, open at login, updates and channel, interface language | n/a |
| Picker | Theme, accent, text size, density, row fields, search icon, size preset, double-click sends, ">" commands, Peek, remember last search, small surprises | n/a |
| Citing | Paste or copy, clipboard restore, default style, citation language, bibliography format, pinned and custom styles, one list of per-app and per-site rules with Forget | One page per remembered app or site |
| Libraries | Every library, its status and whether search includes it | One page per library: path, Find, Replace, Reload; Zotero profile, groups, Better BibTeX keys |
| Connections | Writing apps, AI apps and online services, each with its status | One page per app or service: Word, LibreOffice, editors, Obsidian, Pandoc, each assistant (capabilities, activity), each lookup service |
| Shortcuts | Summon key, then every picker key by task, with conflicts and resets | n/a |
| Privacy and Permissions | One overview of every grant: paste access, shortcut portal, screen reading, AI apps, online, editor listening, citation history, Pause All AI Access | Each row jumps to the page that owns it |
| Advanced | Settings file, Install Command Line Tool, backup and restore, diagnostics, reset, experimental | n/a |
| About (sidebar foot) | Logo, version and channel, creator, licence, open source licences, links, Copy Diagnostics | n/a |

Rules that keep it learnable as it grows:

- **Common first, rare visible.** Each page opens with its two or three most-used rows. The rest sit in a "More options" group below, never behind a switch.
- **Every row has a key.** The tooltip or help line ends with its settings-file key, for example `picker.rows.year`, and a context menu offers Copy Setting Key. `ibis settings get` and `ibis settings set` take the same key. This is VS Code's model, and it lets power users script Ibis.
- **Changed rows show a dot.** A page shows Reset This Page when any row differs from the default.
- **Search finds everything.** Labels, help, synonyms and keys; Enter jumps to the row and focuses it.
- **Settings file.** The 2026-12-04 pick was TOML with comments; the code still writes `settings.json`. Switch once, before 1.0, with no migration (repo rule).
- **Per-context values say where they come from.** A per-app format reads "APA, remembered for Word", with Forget beside it, wherever it shows.

## AI-app permissions

Each connected assistant gets a page with one switch per capability, set from defaults the person chooses once. Ibis already detects Claude Code, Claude Desktop, Codex (and ChatGPT desktop), Cursor, VS Code, Gemini, Windsurf and LM Studio, and connects them from Settings on all three systems. What is missing is everything after "connected".

| Capability | MCP tools | Default | Granted where | Today |
| --- | --- | --- | --- | --- |
| Search and cite | search, show, cite, styles, check | On when connected | Connecting the app | Works |
| Read file text | outline, read, find\_in, quote | Off; asks per library | AI app page, per library | Only by editing `attachment_text` in the settings file |
| Propose changes | propose\_add, propose\_change, propose\_tags | Off | AI app page | Only by adding `--allow-writes` to the app's config by hand |
| Propose inserts and exports | (new) a proposal the person confirms in the picker | On; nothing happens until confirmed | AI app page | Decided 2026-12-04, not built |
| Look up online | lookup, retraction\_check, dead\_link\_check, archive\_link | Follows Settings › Online | Online page | Works through the global switch |

How it behaves:

- **Nothing silent.** A capability turned on shows who turned it on and when. Turning on file text names the libraries it covers.
- **Proposals land in the Inbox.** The tray icon shows a count. Each proposal shows a diff of the .bib entry with Approve, Edit and Reject. Zotero writes stay refused until Zotero's write API is reviewed.
- **Activity log, local only.** The last 100 requests per app, with time, tool and library, but no query text unless the person turns that on. Clear with one button. This answers "what did the assistant just read?", which no assistant shows today.
- **Per-app overrides.** Defaults live on the AI apps page; each app's page can be stricter. This mirrors macOS Privacy and Security, where each app is listed under each permission.
- **The CLI and the GUI write the same grant.** `ibis agents setup --allow-writes` turns the same switch on, so neither is the only door.

From the critic round: **Pause All AI Access** sits in Privacy and the tray (Gemini). File text offers **Allow Once** or **Remember** (Codex). Text handed to an assistant leaves out local file paths unless the person allows them (Gemini).

## Native patterns on each system

The skeleton, words and keys are shared; the parts are each system's own. Where a system has a well-known app that does this job well, Ibis copies its pattern rather than inventing one.

| Part | macOS | Windows 10 and 11 | Linux (GTK and libadwaita) |
| --- | --- | --- | --- |
| Picker window | Frameless glass panel, like Spotlight and Raycast | Borderless Acrylic popup with 8 px corners, like PowerToys Run and the Windows 11 Start search | Header-bar search entry as the title, solid background, like GNOME's app grid search |
| Selection | System selection fill | Fluent fill plus the 3 px accent pill | Accent-tinted fill |
| Actions | NSMenu for the button; palette for typing | MenuFlyout for the button; palette for typing | PopoverMenu for the button; palette for typing |
| Key help | Keys shown in every menu; Cmd+/ overlay | Accelerators in tooltips and menus; Ctrl+/ overlay | AdwShortcutsDialog on Ctrl+? (GNOME's own) |
| Settings window | Split view, sidebar search, like System Settings | NavigationView with settings cards, like Windows Settings | AdwNavigationSplitView with AdwPreferencesPage, like GNOME Settings |
| Home window | NSSplitView with a toolbar, like Mail | NavigationView with Mica, like Windows Settings or Outlook | AdwNavigationSplitView, like Files or Fragments |
| Background presence | Menu bar item | Notification-area icon | Background portal on GNOME; StatusNotifierItem on Plasma |
| After a copy | Small HUD near the top, "Copied. Press Cmd+V" | InfoBar in the picker, then a short toast | AdwToast |
| Paste permission | Accessibility prompt, then a guide window beside System Settings | Works without a prompt | Remote Desktop portal on Wayland; focus check on X11 |
| Files | NSOpenPanel as a sheet | FileOpenPicker | File chooser portal |
| Materials | Glass, following Reduce Transparency | Acrylic popup, Mica windows | Solid, following the dark style |
| Updates | Sparkle, automatic | Store or winget | Flathub or the system |
| Screen reader | VoiceOver | Narrator and NVDA | Orca |

Three places where the systems should differ on purpose:

- **Esc and click-away.** They dismiss the picker on Mac and Windows. On Linux, a click-away is unreliable on Wayland, so the header keeps the close control.
- **Peek key.** Cmd+Y on the Mac matches Quick Look. Ctrl+Y is Redo on Windows, so Windows and Linux keep Alt+P. Add Ctrl+I ("Info") on both, which most Windows and GTK apps leave free in a search field.
- **Quick pick by number.** The Mac has Cmd+1 to 9. Windows and Linux use Alt+1 to 9, because Ctrl+number switches tabs in browsers and people expect it there.

Native mistakes the critics found, checked in the code:

- **Mac:** Larger text in Settings is a `scaleEffect` on the whole view (`SettingsView.swift:100`), which blurs controls. Use the system's text styles instead.
- **Windows:** the picker sits in a scaling `Canvas` (`PickerWindow.xaml:8`). Check that it stays sharp at mixed DPI and that Narrator still reads each part. Ctrl+Shift+Y opens Collections in Edge, so offer a free alternative during setup (Codex). Gemini's claim that Settings ignores enabled-when was checked and is wrong.
- **Linux:** Settings and Welcome open as modal windows (`settings.rs:91`, `welcome.rs:38`), which block the picker. Make them ordinary windows.

## Small quality-of-life details

Each of these is small, and together they decide whether Ibis feels finished.

**Speed and flow**

- Keys typed while the picker is still opening go into search, never lost.
- Selected text in the writing app becomes the query on all three systems, not only the Mac.
- The picker opens on the display of the app being written in, and remembers a dragged position per display.
- Esc steps back one surface at a time: popover, then query, then picker.
- After a paste, Cmd/Ctrl+E brings back the last citation for a page fix.

**Clarity**

- The primary button names the destination: "Paste into Word", "Copy Citation". Never a mode word.
- After a copy, a 3-second receipt names the paste key. Undo lasts 8 seconds.
- A full title shows in a tooltip when a row cuts it.
- A no-match screen always has a next step: clear, open the library, add by DOI, or look up online.
- "Why this format?" answers in one line: "Remembered for Word on 3 Dec".

**Mouse users**

- Right-click a row for Copy Key, DOI, BibTeX, Entry and Link, Open PDF, and Reveal in Zotero.
- Drag a row or the citation into any app to drop what Enter would paste.
- Hover shows Add at the row's end, in space the title always leaves.

**Learning and delight**

- One tip per opening, picked from a feature the person hasn't used yet (Shift+Enter, page typing, the palette), at most three times each.
- The menu bar bird nods after a delivery; under Reduce Motion it doesn't.
- Milestones (the 100th citation) get one quiet line, controlled by Small surprises.
- The empty picker shows Cited here recently and Recently added, so the first useful row is often there before typing.

**Care**

- The clipboard is restored after a paste, and pastes stay out of clipboard history.
- Recent-citation history has a Clear button and an off switch in Privacy.
- Copy Diagnostics holds no titles, keys or paths, and says so.
- Every icon and help line meets 4.5:1 contrast in light, dark and high contrast.

## Done and not done against the roadmap

The engine and CLI cover nearly every priority; the gaps are GUI doors and Windows and Linux depth. Status comes from the parity table of 5 Dec and the build branch's commits since, so a few Windows and Linux rows may have closed since.

| Priority | macOS | Windows | Linux | Biggest gap |
| --- | --- | --- | --- | --- |
| 1. Native Windows and Linux | Reference shell | Picker, tray, Settings, Welcome, Peek, rich copy work | Picker, tray, Settings, Welcome, Peek, rich copy work | Settings search, shortcut change, multi-reference on Windows, layout pass on both |
| 2. Word and LibreOffice | Live fields from the picker; pane | Live fields from the picker; pane | No Word; LibreOffice CLI only | Unlink, uncited entries, live LibreOffice in an open document, Mac note restyle |
| 3. Document tools (check, share) | CLI only | CLI only | CLI only | A GUI for check, export and packs |
| 4. Beside Zotero; is Better BibTeX needed? | Zotero read open or closed, no BBT needed | Zotero read is open in parity | Zotero read works | A written answer: what still needs BBT (pinned keys, exact selection) |
| 5. Passages and quotes | CLI and MCP (outline, read, quote) | Same | Same | A GUI; only built where text extraction is reliable |
| 6. Tags and collections | Typed syntax in the picker | Typed syntax | Typed syntax | Chips, autocomplete and browsing |
| 7. AI apps | Connect, repair, remove in Settings | Same | Same | Permission switches, Inbox, activity log |
| 8. PDF reader | Library window exists, no reader | None | None | Waits for passages |
| 9. Google Docs | Deferred | Deferred | Deferred | n/a |

## Phased build order

Each phase ends with a gate checked on all three machines. Engine work comes first in each phase, so the three shells only draw what it returns.

1. **Phase 0, in flight: the layout spec.** Picker frame, preview strip, action row, notices, grouped Settings, About, one-screen Welcome. Gate: the 10 review states match on all three, with no height drift.
2. **Phase 1: close the terminal gaps.** AI page with capability switches and the activity log; file-text and proposal switches; Install Command Line Tool; settings backup and restore; folder of PDFs and EndNote as library kinds; setting keys shown on every row. Gate: every row in the parity table's "Use Ibis with other tools" section can be done without a terminal.
3. **Phase 2: keyboard and palette.** Searchable palette, Cmd/Ctrl+/ key help, Cmd/Ctrl+E reopen, Alt+1 to 9 on Windows and Linux, row context menu, scope chips with autocomplete. Gate: a full cite with three references, pages and a format change by keyboard alone, and by mouse alone, on each system.
4. **Phase 3: the** Ibis window. This Document (check and export), Cited, Inbox, Share. Paste to add and Start a references file arrive here. Gate: a no-Zotero user adds 5 DOIs, cites them in Word and exports the .bib with no terminal.
5. **Phase 4: documents.** Word unlink and uncited entries, LibreOffice live citing, Mac note restyle, Finish document. Gate: co-authors on Mac and Windows reopen, edit and refresh the same document.
6. **Phase 5: scope and Zotero depth.** Collections, tags, group libraries, Zotero's selection, the Better BibTeX answer. Gate: a lab-group library is narrowed and cited in under 5 seconds.
7. **Phase 6: passages, then the reader.** Passage search in the home window, Copy Quote with Reference, then the read-only reader. Gate: only formats with reliable text extraction are offered.

## What the critics said

Gemini and Codex each reviewed the build branch once on the Mac, without seeing this draft. They agreed on most points; where they pushed back on this draft, the doc changed or the disagreement is now a direction choice.

| Point | From | Outcome |
| --- | --- | --- |
| A searchable action panel instead of native menus | Both | Adopted |
| GUI doors for folder of PDFs, check, format and packs | Both | Adopted |
| Cite by identifier without a manager; saving is a separate step | Both | Adopted, widened to PMID, arXiv and ISBN |
| Fewer Settings pages, growing by drill-down | Both | Adopted: 8 pages plus About, down from 10 |
| AI grants per app and library, Review Queue, activity log, Pause All | Both | Adopted |
| Preview strip quiet, tokens as pills, warnings as badges | Both | Adopted |
| Change Last Citation on all three | Codex | Adopted (Cmd/Ctrl+E) |
| Say "Insert Editable Citation" in Word, no silent downgrade | Codex | Adopted |
| Open at the page in the person's own viewer before the reader | Both | Adopted; reader stays last |
| Custom .csl files, field templates, pinned styles | Gemini | Adopted |
| Defer any standalone library window | Both | In part: the window holds document jobs only, and "no window" is option B |
| Fold Peek into the picker frame | Gemini | In part: inside the frame on Linux only; Quick Look style elsewhere |
| Drop Welcome; open straight into the picker | Gemini | Option B; Welcome stays recommended |
| Enter delivers only references added on purpose | Codex | Option B; today's behaviour plus a dimmed token recommended |
| Connecting an AI app grants no library | Codex | Option B; your 4 Dec pick stands as A |
| Cut Small Surprises and the paste flourish | Both | Pushed back: playful touches are in the vision; kept, text only, off-able |
| Cut clipboard restore | Gemini | Pushed back: your 4 Dec pick |
| Windows Settings ignores enabled-when | Gemini | Checked and wrong: `SettingsRows.cs` reads it |
| Mac Settings scaleEffect, Windows scaling Canvas, Linux modal Settings | Gemini | Confirmed in code; listed under native patterns |
| Edge takes Ctrl+Shift+Y; Windows popup at mixed DPI | Codex | Listed under native patterns |
