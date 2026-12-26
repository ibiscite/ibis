# Easier ways to add references

Dec 4, 2026

## Short version

Make Ibis the easiest way to put a reference *into* whatever a person already uses, and stop there. Paste a DOI or a BibTeX entry into the picker, and Ibis cites it and adds it to the person's `.bib`, to Zotero, or to a starter `.bib` it creates for people with nothing. Ibis stays an assistant at the edges (adding, checking keys, handing entries to Overleaf), never a library with its own editing screens.

- **Recommended first step:** "Paste to add" for a `.bib` library, plus a "Start a references file" tile on the Welcome window. Most of the parts already exist.
- **Do not** silently install or run Zotero. Offer a clear "Get Zotero" link that finishes setup by itself once Zotero is there.
- **Later, bold:** a one-click move from the starter `.bib` into Zotero when a person outgrows it.
- **Wider, bold:** let people pick where a list lives (`.bib`, CSV, Markdown, later Notion through a plugin), so Ibis also serves people who just keep and share papers and links.

## Where Ibis stands today

Ibis already works with nothing but files, and most of the "add" pieces are decided but not joined up.

| Piece | State | Where |
| --- | --- | --- |
| A `.bib`, CSL-JSON, RIS or CSV file, or a folder of PDFs, is a full setup | Built | [0067](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0067-whatever-people-have.md), [0061](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0061-a-folder-of-pdfs-and-one-resolve.md) |
| Welcome window: Zotero, a `.bib` file, Find on this computer, Try sample references | Built on Mac (#2636) | [choice-screens.md](https://github.com/ibiscite/ibis/blob/main/docs/design/choice-screens.md) |
| Paste a DOI into the picker; if missing, look it up at doi.org after one yes, and add it "to Ibis's own file or the manager" | Decided, not built | [0069](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0069-doi-lookup.md) |
| Append a cited entry to a project's own `.bib`, with Undo; generate keys like `vale2024lanterns` | Decided, partly built | [0051](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0051-references-in-and-out.md), [0059](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0059-works-with-nothing-better-with-more.md) |
| Overleaf: Ibis follows a downloaded `.bib`; free plans have no API | Decided | ROADMAP, M1 |
| Add to Zotero through Zotero's local write API | Waiting for Zotero 10 | ROADMAP "Later, on request" |

**What changed outside:** Zotero 10 is out and its local API now accepts writes (items, collections, files), per the [Zotero 10 developer notes](https://www.zotero.org/support/dev/zotero_10_for_developers) and a [Zotero developer's forum answer](https://forums.zotero.org/discussion/132977/) in August 2026. So "add to Zotero" is no longer blocked.

**Two current rules this touches:** ROADMAP's "Do not build: reference storage, import or sync", and "Ibis never asks which tools a person has". Every direction below keeps the first. Direction C bends the second a little.

## Who adds references, and how

Five kinds of people, from most served today to least. The hand-editor of a `.bib` is the biggest gap and the cheapest to close.

| Person | Today | What hurts | What Ibis should do |
| --- | --- | --- | --- |
| **Zotero user** | Saves from the browser with the Zotero Connector | Adding a DOI they meet mid-writing means leaving the document | Paste a DOI in Ibis, it lands in Zotero (Zotero 10 write API) |
| **`.bib` hand-editor** (LaTeX, Overleaf, Quarto, Typst) | Copies BibTeX from Google Scholar, a publisher or doi2bib into `refs.bib` by hand | Messy entries, duplicate and clashing keys, a missing entry breaks the build | Paste DOI or BibTeX, Ibis tidies the key, appends, checks the project |
| **Overleaf-only writer** (free plan) | Edits `refs.bib` inside Overleaf | No API, no sync on free plans | Keep a local `.bib`; when a cited key is missing in Overleaf, offer "Copy entry" to paste there |
| **Folder of PDFs** | Downloads papers into a folder | No metadata, nothing to cite from | Already planned: folder library and Look Up Details ([0061](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0061-a-folder-of-pdfs-and-one-resolve.md)) |
| **Nothing yet** (student, journalist, Word or Google Docs writer) | Types references by hand or uses a web generator | Has no file and no idea what a library is | Start a references file in one click, paste a DOI or link to add, nudge to Zotero once they have many |

## How others handle people with no backend

The pattern that works: start with zero setup and a plain file or local store, and point to the full tool only once the person needs it.

- **ZoteroBib**, from the Zotero team, is the closest model. No account, no install. Paste a URL, DOI, ISBN, PubMed or arXiv ID, or search by title. Entries live in the browser. It recommends Zotero for longer projects and hands the list over with one button. ([FAQ](https://zbib.org/faq))
- **Developer tools that need another program** (VS Code with Git is the common case) detect it, say it is missing, and ask the person to install it and restart. They do not install it themselves. ([VS Code docs](https://code.visualstudio.com/docs/sourcecontrol/troubleshooting.md))
- **Package managers already carry official Zotero:** Homebrew's `zotero` cask (10.0.9, downloads from download.zotero.org, updates itself) and winget's `DigitalScholar.Zotero`. The winget listing is community-kept and Zotero's team says they only distribute from their own site. ([Homebrew](https://formulae.brew.sh/cask/zotero), [forum](https://forums.zotero.org/discussion/comment/507577))
- **Zotero's terms** let anyone redistribute verbatim copies, but its name may not be used in a way that suggests the product is affiliated with Zotero. ([trademark policy](https://www.zotero.org/support/terms/trademark))
- **Overleaf free plans** have no Git, Dropbox or API route; a person downloads or pastes. Third-party sync tools ride the session cookie, which breaks Overleaf's terms. (Earlier Ibis research, 2026-10-30.)

## Five directions

A and B are one system: A is how references come in, B is what Ibis does with a plain `.bib`. C and D are where Zotero comes in. E widens all of it beyond writing papers.

| Direction | Serves | Effort | Rule change |
| --- | --- | --- | --- |
| **A. Paste to add** | Everyone | Small, parts exist | None |
| **B. `.bib` assistant** | Hand-editors, Overleaf, nothing yet | Medium | None |
| **C. Guided Zotero** | Nothing yet, people who want a full manager | Small to medium | Ibis may suggest a tool once |
| **D. Grow into Zotero** (bold) | Starter `.bib` users who outgrow it | Large | Ibis moves data between sources |
| **E. Any list, any destination** (bold) | People keeping or sharing papers and links, not writing | Medium, grows with each destination | New network use per online destination |

### A. Paste to add

One input, the picker you already open. Paste or type a DOI, a doi.org link, a BibTeX entry, an arXiv or ISBN id. Ibis checks every library first. If the reference is missing, one row says **Add to refs.bib** (or **Add to Zotero**). BibTeX is read offline by the existing reader. A DOI goes to doi.org only after the one-time yes from [0069](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0069-doi-lookup.md). Ibis writes a clean entry with a generated key, appends it with Undo, and cites it in the same keystroke.

The command line gets the same verb, so `pbpaste | ibis add --to refs.bib` works in scripts and for agents (as a proposal).

### B. A `.bib` assistant

For people who keep their own `.bib`, Ibis does the boring parts and leaves the file theirs.

- **Start a references file:** a fifth Welcome tile creates an empty `references.bib` in a folder the person picks. It is a real file that works in LaTeX, Overleaf, Zotero and JabRef.
- **Keys:** new entries get `authoryearword` keys. Ibis warns on a repeated key or a DOI already in the file, and offers a fix as a proposal with Undo. It never renames a key that a document already cites.
- **Out to the writing app:** `ibis project` already lists keys a document cites that its `.bib` lacks. For Overleaf, Ibis offers **Copy 3 missing entries** to paste into the project's `refs.bib`, and keeps following the downloaded `.bib` coming back. Paid Overleaf users with Git or Dropbox just point Ibis at the synced file.
- **Not built:** no screens to edit, merge or browse entries. Editing stays in the person's editor.

### C. Guided Zotero

For someone with nothing who wants a real manager. The Welcome window offers **Get Zotero (free)** beside Start a references file. It opens zotero.org's download page, or, where Homebrew or winget is present and the person says yes, runs that install. Ibis then notices Zotero and finishes setup by itself, as it already does when Zotero appears.

Ibis does not run Zotero in the background. Reads already work with Zotero closed. Only adding needs Zotero open, and then Ibis says so with an **Open Zotero** button, as it does today for a library that needs it.

### D. Grow into Zotero (bold)

Adapt now, nudge later. A person starts with A and B on a plain `.bib`. When the file passes a size (say 100 entries) or they reach for something a file cannot do (PDFs, sync, sharing with a group), Ibis offers once: **Move these references into Zotero**. It installs Zotero through C, imports every entry through Zotero 10's write API with its citation key kept in Zotero's own key field, checks the count, and switches the library. The `.bib` stays where it was as a backup.

This is ZoteroBib's "start simple, graduate to Zotero" path, run from the desktop and without re-typing anything.

### E. Any list, any destination (bold)

Not everyone is writing a paper. Someone may just want to keep track of papers and links, or share a bunch with a group. Here Ibis is the interface and the person picks where the list lives: a `.bib`, a CSV they open in Excel, a Markdown reading list, or a Notion database.

- **It fits what Ibis already is.** The roadmap calls Ibis a companion for "papers, manuals, PDFs, saved links". CSV, RIS, CSL-JSON and `.bib` are already sources, and the pack already writes a readable list.
- **One idea, not five features.** A destination is a source that also declares "can append". Paste to add (A) writes to whichever list is chosen, and the engine never branches on a product name, as [0059](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0059-works-with-nothing-better-with-more.md) asks.
- **Files first.** `.bib`, the CSV template and a Markdown list are local and offline. Excel opens the CSV; a real `.xlsx` writer waits until someone asks.
- **Online destinations as plugins.** Notion means the person's own Notion token and a new network host. That fits as an outside plugin over the CLI ([0039](https://github.com/ibiscite/ibis/blob/main/docs/decisions/0039-extending-ibis-from-outside.md), 0067 point 6), not in the core app.

**My view:** right as the shape of the engine, too wide as the first product. Build A on a "destination" from day one so E comes almost free later, but ship only `.bib` and CSV at first. The risk is Ibis turning into a bookmark manager; keeping it add, find, cite and share, with no browsing or editing screens, holds the line.

## Risks

The real danger is not licensing. It is Ibis slowly turning into a second reference manager, and owning problems that belong to Zotero.

| Risk | Where | How to keep it small |
| --- | --- | --- |
| Drifting into a reference manager (edit, merge, browse screens) | B, D | Add-only and check-only. Editing stays in the person's editor or Zotero. Keep "Do not build: reference storage" |
| Silent install of another app: admin prompts, failed installs, Ibis blamed for Zotero bugs | C, D | Link out, or run brew or winget only after a yes. Never bundle the installer. Zotero updates itself |
| Running Zotero in the background: memory, a surprise window, its sync running unseen | C | Do not. Reads work with Zotero closed; ask to open it only to add |
| Trademark: looking like an official Zotero product | C, D | Say "Get Zotero, free from zotero.org"; no Zotero logo as Ibis's own |
| Network use | A | DOI lookup only after the existing one-time yes; BibTeX paste is fully offline |
| Bad pasted data (Google Scholar BibTeX is often thin) | A | Show the entry before it is added; prefer a DOI lookup when the paste has a DOI |
| Writing to someone's file | A, B | Existing writer: preview, refuse if the file changed, atomic write, backup, Undo |
| Moving a whole library | D | Count before and after, keep the `.bib` untouched, needs its own review |
| Too many choices on first run | B, C | Welcome keeps one grid; the new tiles replace nothing and say one line each |

## A small first step

Ship "Paste to add" into one chosen list, with a starter file for people who have none. It is about a week of work, because the reader, key generator, append writer and DOI consent already exist or are decided.

1. **Engine:** an `add` method that takes pasted text (BibTeX entry, DOI, doi.org link), checks every open library first, and returns a preview entry with a generated key. A DOI uses the 0069 lookup after its one-time yes.
2. **Destination:** a source capability "can append", true for a `.bib` and the CSV template. The write goes through the existing proposal writer with Undo.
3. **Picker:** a pasted reference that is not in the library shows one row, **Add to refs.bib**; Return adds and cites it.
4. **Welcome:** a **Start a references file** tile that creates `references.bib` in a folder the person picks.
5. **CLI:** `ibis add --to FILE`, reading the paste from standard input.

Left for later: Zotero as a destination (Zotero 10 writes, its own review), Get Zotero, the Overleaf missing-entries copy, Markdown lists, Notion as a plugin, and the move into Zotero.

## Sources

- [Zotero 10 for developers](https://www.zotero.org/support/dev/zotero_10_for_developers) and [forum: write support in the local API](https://forums.zotero.org/discussion/132977/)
- [ZoteroBib FAQ](https://zbib.org/faq)
- [Zotero trademark policy](https://www.zotero.org/support/terms/trademark)
- [Homebrew zotero cask](https://formulae.brew.sh/cask/zotero) and [forum: winget package](https://forums.zotero.org/discussion/comment/507577)
- [VS Code source control troubleshooting](https://code.visualstudio.com/docs/sourcecontrol/troubleshooting.md)
- Ibis decisions 0006, 0039, 0051, 0059, 0061, 0067, 0069 and ROADMAP.md in the repository
