# Ibis in other apps: plan

Dec 8, 2026

## Summary

The Obsidian plugin now ships inside Ibis and installs with one command, like the Word add-in. Beyond Obsidian and Office, only a VS Code extension is worth building next; every other writing app is better served by the Ibis picker or a `.bib` export.

| Work | State |
| --- | --- |
| Reference list in the note's style ([PR 2741](https://github.com/ibiscite/ibis/pull/2741)) | Merged |
| `ibis obsidian setup`, `status`, `update`, `remove` ([PR 2745](https://github.com/ibiscite/ibis/pull/2745)) | Checks running, merges itself |
| Engine: a whole note in one style ([PR 2738](https://github.com/ibiscite/ibis/pull/2738)) | Checks running, merges itself |
| Citations shown in the style in Live Preview and reading view | Built and checked in Obsidian 1.15.1; PR opens after 2738 |
| Obsidian row in Welcome and Settings | Asked of the Mac app work |

Three choices are yours: whether to submit to Obsidian's community directory, whether to build the VS Code extension, and which Obsidian improvements come first.

## Which apps get a plugin

A plugin pays off only where the app lets it run a local program and its users cite often. Elsewhere the Ibis picker pastes keys or formatted text, and `ibis bib export` feeds the app's own completion.

| App | Plugin? | Why | What users do instead |
| --- | --- | --- | --- |
| Word, PowerPoint | Yes, shipped | Office add-in with live fields | - |
| Obsidian | Yes, shipped | Desktop plugins can run `ibis`; heavy citation use | - |
| VS Code, Positron, Cursor | Yes, next | Extensions run Node and can start `ibis`; covers Markdown, Quarto, LaTeX and RStudio's successor | Picker pastes keys |
| LibreOffice Writer | Later | Extension API exists, but a small audience | Picker pastes formatted text |
| Emacs, Neovim | Later, thin | Small, loyal users; citar and telescope already read `.bib` | `ibis bib export` |
| Google Docs | No | Add-ons run in Google's cloud and cannot reach a local engine; needs a browser extension | Picker pastes formatted text |
| Logseq | No | Plugins run in a sandbox with no access to local programs | Picker pastes keys |
| Zettlr | No | No plugin interface | Its own `@` reads an `ibis bib export` file |
| Typora, iA Writer, Ulysses, Scrivener, Pages | No | No plugin interface | Picker pastes keys or text |
| Overleaf | No | Runs in the cloud | Upload an `ibis bib export` file |
| Obsidian on phones | No, for now | No local programs on iOS or Android | Keys stay plain text and work later |

## What to use when

In Obsidian, use the plugin; the Ibis picker is for apps without one. Each tool has one job, and the README and onboarding should say it in these words.

| You want to | Use | Why |
| --- | --- | --- |
| Cite a work whose key you half remember, without leaving the line | Type `@` in Obsidian | Fastest; suggestions come from your libraries |
| Search by title or author, add a page, a prefix or several works | **Insert citation** in Obsidian | Full search with chips and a preview |
| Change a citation already in the note | **Edit citation** with the cursor on it | Keeps the keys, edits page and prefix |
| See what a note cites and what is missing | **Show references** panel | Lists works, marks unknown keys |
| Put the reference list in the note | **Insert reference list** | Static text in the note's style |
| Cite in any other app | The Ibis picker hotkey | Works everywhere; pastes keys or text |
| Cite in Word or PowerPoint | The Ibis pane | Live fields the document updates |

## What can confuse users

Most confusion comes from two ways to do one thing, and from text that looks different from what is stored. Each has a small fix.

| Confusion | Fix |
| --- | --- |
| Obsidian plugin or the Ibis picker? | One line in onboarding: in Obsidian use the plugin, elsewhere the picker |
| `@` also opens Natural Language Dates | Configurable trigger; open only on key-shaped text |
| A formatted citation hides `[@key]` | Cursor or selection shows the source; a setting turns rendering off |
| Which style a note uses | Front matter `csl` wins over the setting; show a notice when the `csl` is unknown instead of falling back silently |
| Plugin does nothing after setup | Obsidian's restricted mode; setup says so, the app row should too |
| Plugin older than the app | App runs `ibis obsidian update` at launch |
| Which libraries the plugin searches | The app's libraries unless the plugin lists files; say so in its settings |
| Inserted reference list goes stale | Replace with a live `ibis-bibliography` block |
| Synced settings break on a second Mac | Keep the `ibis` path and recent picks on each machine, out of synced data |
| Nothing on phones | README says desktop only; keys stay plain Pandoc text |

## Performance

A note with 160 citations formats in 0.94 s in APA and 0.44 s in IEEE on a warm engine; checking it without a style takes 0.16 s. That is fine after a pause in typing, but the plugin still does more work than it shows.

- **Fixed today:** a hidden references panel no longer fetches; it catches up when shown. Stale `@` answers no longer close the list.
- **Decorate only what is on screen:** keep one engine pass per note, which numbering and ibid need, but build Live Preview decorations only for visible ranges.
- **One answer per note:** the panel makes two engine calls; one call can return both the cited works and the list. Split panes share it.
- **Re-render only what changed:** a style change marks views dirty instead of redrawing every open note.
- **Engine, later:** keep citeproc's state per note and style, so an edit reformats only from the changed citation onward.

## Next ideas for the Obsidian plugin

The first five close the gaps users ask about most; the rest make Ibis something other plugins build on. Ideas come from reading the source of Dataview, Tasks, Templater, Omnisearch, Various Complements, Linter, Obsidian Git, Readwise and nine citation plugins.

| # | Idea | Learned from | Effort |
| --- | --- | --- | --- |
| 1 | Render only visible citations; one engine call per note | Dataview, Tasks | Small |
| 2 | Configurable `@` trigger; rank by recent and frequent picks | Various Complements, NL Dates clash | Small |
| 3 | Per-machine settings (path, recent picks) out of synced data | Obsidian Git | Small |
| 4 | Live `ibis-bibliography` block, one list across several notes | Pandoc Reference List | Medium |
| 5 | Reference notes that update without losing your edits | Readwise, ZotLit, Zotero Integration | Medium |
| 6 | Public API (`search`, `cite`, `pick`, `check`) and events | Dataview, Tasks, Omnisearch | Medium |
| 7 | Check a note when you leave it: missing keys, retractions, quotes | Linter, Stratum | Medium |
| 8 | Paste a DOI to add and cite | Linter | Small |
| 9 | Picker filters `a:` author, `y:` year, `t:` type | Quick Switcher++ | Small |
| 10 | Hover a citation to preview its reference note | Kanban | Small |
| 11 | `obsidian://ibis` links and a Bases view of reference notes | Advanced URI, Bases | Medium |
| 12 | Theme hooks for chip colour and underline | Style Settings | Small |

Submitting to the community directory needs a release repo, a review by Obsidian's team and a disclosure of the local program it runs. It reaches users who never install the app, but setup inside Ibis already covers everyone who does.
