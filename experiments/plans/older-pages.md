# What is left of the October and November pages

Several web pages from October and November 2026 no longer exist in the account. Each link was tried once on 26 December 2026. This page says what became of each, and keeps the ideas that were found in older notes and research.

## Page by page

| Page | What was found |
| --- | --- |
| How Ibis should work; Native choices; the later rounds; the search bar; the small things; sharing and sources | Kept from copies: see the theme "The first rounds" |
| Design system | Its page is gone. The design reference of 29 November and the experience blueprint came after it, and both are kept |
| Long-term direction | Its page is gone. An older review with the same subject was found; its ideas are below |
| Path to a stable release | Its page is gone. Only the rules that came out of it were found; they are below |
| Every reference manager, writing app and system | Its page is gone. The research on the same subject is kept whole, in [research](research/) |
| Overleaf bibliographies | Its page is gone. The decisions and the research were found; they are below |
| An open engine for agents and tools (the older one) | Its page is gone. The December page with the same subject is kept, and the older engine ideas are below |
| Advisor review of 16 November | Its page is gone, and no text of it was found |

What can't be found: the exact words, drawings and layout of the seven pages marked as gone.

## Overleaf

- A row that copies the BibTeX of what you cited there. Built in December.
- Later: copy only the entries that are new since last time.
- Later, only if you turn it on: Ibis keeps references.bib in your own Dropbox, Drive or OneDrive folder. Overleaf reads it "From external URL", and you press Refresh. Never a secret Gist.
- Why it helps: Overleaf's free plan searches citation keys only, and has no link to Zotero, Mendeley, Git or Dropbox.
- Fix a missing citation: a key is cited but has no entry. Ibis says whether it is a typo or missing, looks it up, and adds it under exactly that key. Built for the command line in December.
- When a co-author's project already has a key for the same DOI, paste that key and say so.

## Every reference manager

- Read what people can export, never a program's closed database: BibTeX, RIS and CSL-JSON reach EndNote, Mendeley, RefWorks, Citavi, Paperpile, Citationsy and MyBib.
- Most lock-in is in the documents, not the libraries. Flag citation fields of Mendeley, EndNote, Citavi and Papers and leave them as they are.
- Say which app Return will paste into, as Bookends does.
- Take a page number while you search. Every other tool needs a second window for it.
- Never use a double-tap as the shortcut; it fires by accident.
- When an add-in breaks after an update of Word, copying must still work and say why.
- Keep the picker fast with 50,000 references, and publish the measured time.

## Writing apps

- LyX through its own pipe, TeXstudio through its own insert command, and editors through the interface that Better BibTeX already offers.
- Pulled back: Scrivener, exporting from Ulysses, live citations in Google Docs.

## Long-term direction

- Ibis wins by being the fastest way to put a citation into anything, not by copying each program's live citations.
- New formats are text files, not plugins that run code. The command line, with steady output, is the way to extend Ibis.
- Help people move to open, local tools, and to work with others who use different ones. People outside universities too.
- A security repair should reach people within a day.
- Fund the Apple certificate openly, for example through sponsors.

## Path to a stable release

- One app named Ibis, with a stable and a nightly version. Exactly one nightly beside the numbered releases.
- No stable release without the maintainer's yes. 1.0 waits until all three systems are native.

## Experiments from October

Each was meant to be designed before any code. Some exist today; look in the app first.

| Idea | What it gives |
| --- | --- |
| Ibis Doctor | One button says why something doesn't work: Zotero, the shortcut, starting at login, an old library |
| Practice in the first run | Try the shortcut and a paste on an invented library before touching your own text |
| What is this citation? | Copy "(García & Okafor, 2021)" or a key from a draft and get the paper |
| Change the citation syntax of a passage | A chapter moves between LaTeX, Markdown and Typst |
| A format hint from the file | A .tex file suggests LaTeX, a .md file Markdown |
| The system's own search | Cite from GNOME search, KRunner, Command Palette or Spotlight |
| Drop a PDF | Ibis finds which reference it belongs to |
| Cite what I'm reading | The paper open in Zotero comes first, with its page |
| What changed in the library | "3 added, 1 key changed", so that a new key never breaks a manuscript without a word |
| Try Zotero's beta every week | Ibis hears about a change before people do |
| Often used first | Repeated citations come first, with a switch to stop learning |
| Drag a row out | The citation lands where you drop it |
| Search the selected text | Select it, press a second shortcut, and Ibis opens with it |
| Paste a picture | The system reads the words in it, and Ibis searches for them |
| Fill-in fields in a format | A format may ask for one short text |
| Undo instead of asking | Escape lets go of what you gathered; opening again within a minute brings it back |

Turned down then: a store for extensions, AI commands in the picker, pasting one citation after another with each Ctrl+V, and a citation suggested at the cursor.
