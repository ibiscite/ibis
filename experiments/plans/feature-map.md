# The feature map, 11 December 2026

Every capability in Ibis, where it lives on each system, and how someone who never reads a manual finds it. Read from the code on main, 11 December 2026; updated for PR 2978. The repo now keeps every gap in fixtures/parity-gaps.txt, and a test lets that list only shrink.


## The map

One row per thing a person can do. The CLI column says whether the terminal can do it too, since every app should match it.


| Capability | Mac | Windows | GNOME | CLI | Where, and the gap |
| --- | --- | --- | --- | --- | --- |
| Find and cite in the picker |
| Open the picker from anywhere | Visible | Visible | Visible | n/a | Global key; Windows and GNOME also from the tray. GNOME needs the portal key once. |
| Search every library, one box | Visible | Visible | Visible | Visible | Syntax like a: and y: is optional and the same everywhere. |
| Paste or copy a citation | Visible | Visible | Visible | Visible | Enter. Copy is a second key. |
| Cite several at once | Visible | Visible | Visible | Visible | Shift+Enter adds to the citation. |
| Page or locator | Visible | Visible | Visible | Visible |  |
| Change format | Visible | Visible | Visible | Visible | Inline chooser on all three. |
| Change last citation | Visible | Visible | Visible | n/a | Cmd/Ctrl+E. |
| Bibliography entry | Visible | Hidden | Hidden | Visible | No default key on Windows and GNOME, so only in Commands. |
| Paste reference list | Visible | Visible | Visible | Visible | All three since PR 2978. |
| Peek at a reference | Visible | Visible | Visible | Visible |  |
| Citation details | Visible | Visible | Visible | Visible | All three since PRs 2984 and 2987. |
| Quick Look the PDF | Visible | Missing | Missing | n/a | Mac only; Windows and GNOME use Open Source. |
| Sort results | Visible | Visible | Visible | Visible | Commands on all three since PR 2978. |
| Cited since opening | Visible | Visible | Missing | n/a | Mac and Windows picker; GNOME next. |
| Search from the screen | Visible | Visible | Visible | n/a |  |
| Keyboard shortcuts help | Visible | Visible | Visible | n/a | Windows opens Settings > Shortcuts (PR 2978). |
| Bigger picker, reset position | Visible | Missing | Missing | n/a | Mac only. |
| Try sample references | Visible | Visible | Visible | n/a | Welcome and Commands. |
| References and checks |
| Look up and add a reference | Visible | Hidden | Hidden | Visible | Mac has Add Reference; elsewhere only when a pasted DOI finds nothing. |
| Online checks: retraction, free copy, dead link, Wayback | Visible | Visible | Visible | Visible | Row menu and Commands. |
| Check a document's citations | Visible | Visible | Visible | Visible | Mac: Check Citations command; Windows and GNOME: Ibis window. |
| Fix a missing or mistyped key | Visible | Missing | Visible | Visible | Rename Key and Undo missing on Windows. |
| Library start page | Visible | Missing | Visible | n/a | Windows still opens without it. |
| Check a library | Visible | Visible | Visible | Visible |  |
| Finish a document (formatted copy) | Visible | Missing | Visible | Visible |  |
| Export or share references | Visible | Missing | Visible | Visible | Pack, BibTeX, RIS, reading list. |
| Upload to Zenodo | Visible | Missing | Missing | n/a | Mac only. |
| Table of authorities | Terminal | Terminal | Terminal | Visible | Terminal only. |
| Trial registration numbers | Visible | Visible | Visible | Visible | Document check flags wrong lengths (PR 2978). |
| Keep a folder of PDFs as a library | Terminal | Terminal | Terminal | Visible | Terminal only. |
| Where people write |
| Word pane | Visible | Visible | n/a | Visible | Word has no Linux version. |
| Word commands in the picker | Missing | Visible | n/a | n/a | Insert Bibliography, Update, Restyle: Windows only. |
| LibreOffice live citations | Missing | Terminal | Terminal | Visible | A Node script; Settings says copy and paste. |
| Obsidian plugin setup | Visible | Visible | Visible | Visible | Settings on all three since PR 2985. |
| Editors (LaTeX, Markdown) via key formats | Visible | Visible | Visible | Visible |  |
| AI apps (MCP) | Visible | Visible | Visible | Visible | Settings > AI Apps; review AI additions in the tray on Mac and GNOME only. |
| Keeping Ibis right |
| Welcome, five pages | Visible | Visible | Visible | n/a |  |
| Help, Report a Problem, Suggest an Idea | Visible | Visible | Visible | Visible | One list on all three since PR 2972. |
| Updates, Stable or Nightly | Visible | Visible | Visible | n/a |  |
| Back up and move settings | Visible | Visible | Visible | Visible |  |
| Repair and remove | Visible | Visible | Visible | Visible |  |
| Recent citations from the tray | Visible | Missing | Visible | n/a | Windows tray has none. |
| Pause paste and AI access from the tray | Visible | Hidden | Hidden | Visible | Windows and GNOME: Settings only, or AI pause in the GNOME tray. |


## How a newcomer finds things: six layers

Raycast, Alfred, Things and Linear all work the same way: the first screen shows a few things, one searchable list holds everything, and keys are shown beside the names so people learn them by using the list. Ibis already has these layers. The rule for every feature is that it sits on at least one visible layer on every system, never only behind a key.


## What is wrong


## Unreachable without the terminal

- Table of authorities for legal briefs (ibis authorities)
- Keeping a folder of PDFs as a library (ibis sources keep)
- LibreOffice live citations: a Node script, and the Settings page only says to copy and paste

## Missing on Windows and GNOME

- Picker commands still Mac-only: Add Reference, Quick Look PDF, Check Citations, Reset Picker Position; Larger Picker on GNOME (sorts, Reference List, Open Ibis Window, Share and Cited Since Opening came over in PR 2978, Larger Picker on Windows in PR 2987; a test now fails if an app offers a command it cannot run)
- Windows Ibis window lacks the Library start page, Finish Document, Export, Share, Rename Key and Undo Rename
- Windows has no system search and no review of AI additions from the tray

## Same thing, different shape

- Tray menus: one declared order on all three since PR 2978
- Mac Settings has 8 pages and puts 27 rows in General; Windows and GNOME have 10 pages with a Picker page and a Connections page
- Word commands (Insert Bibliography, Update Citations, Restyle) are picker commands on Windows only
- "Actions" and "Commands" named the same list (fixed, PR 2975)

## Overloaded

Mac Settings > General mixes appearance, updates, privacy, backup and removal in 27 rows. The Shortcuts page lists 48 rows on the Mac. Both need the same page split Windows and GNOME already use, which the work on Settings owns.


## Fitting into each system


| System feature | Mac | Windows | GNOME |
| --- | --- | --- | --- |
| Find references from system search | Spotlight | Missing | Search provider |
| Automation | Shortcuts and App Intents | Missing | Missing |
| Act on selected text in any app | Services: Cite, Look Up DOI | Missing | Missing |
| Quick control outside the app | Control Center control | Missing | Missing |
| Share a link or DOI into Ibis | Missing | Missing | Missing |
| Start at sign-in | Login item | Startup task | Autostart |
| Global key | Own key | Own key | Portal key |
| Notifications | System | Tray balloon | System |
| Command from a terminal | ibis | ibis alias | ibis |

The Mac is deep in its system. Windows is the thinnest: it starts at sign-in and has a command alias, and nothing else. Windows Search, a Share target, jump list items and app notifications would bring it level, and all four are standard in recent Fluent apps such as Notepad, Snipping Tool and Dev Home.


## Fixes, in order

- Tray and menu bar menu declared once in the engine, so all three show the same items in the same order, with Ibis Window, recent citations and AI review everywhere.
- Picker commands on every system. The engine already declares all 54; bring the 13 Mac-only ones to Windows and GNOME where the action exists there (sorts, Cited Since Opening, Check Citations, Open Ibis Window, Citation Details first), and Keyboard Shortcuts to Windows.
- Terminal-only tools get a door in the Ibis window: table of authorities and trial numbers as findings on a document report; keeping a PDF folder under Choose Library.
- Windows Ibis window catches up (handed to the work on design, which owns Windows visuals): Library start page, Finish, Export, Share, Rename Key.
- Windows system fit: Windows Search for references, a Share target for DOIs and links, jump list items, app notifications.
- A test that keeps it true (done in PR 2978): every gap between systems is listed in one file the test keeps exact, so it can only shrink. A second list does the same for English an app writes itself instead of reading it from the catalogue.
Obsidian and LibreOffice setup go to the work on Obsidian. Settings page structure goes to the work on Settings.

