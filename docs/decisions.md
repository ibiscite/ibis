# What is decided, and why

The product decisions behind Ibis. Where a detail is written elsewhere, this page links it.
A decision can change, but by asking the maintainer, not by building something else.

## What Ibis is

You press a shortcut, type two words, press Return, and the right citation is in your text.
Ibis is a thin layer on Zotero, a `.bib` file or another manager. It has no library of its
own, and for someone without a manager it is the way into a bibliography file.

- **The citation never goes wrong.** That comes before everything else, speed included.
- The Mac, Windows and Linux are equal. When features and three equal systems clash,
  features give way. Behavior is the same everywhere; looks belong to each system.
- For everyone who cites, academic or not, and every user is new to it. Beginners first.
  Power features stay in quieter places and never slow anyone.
- Many people have no Zotero, so everything essential works without it.
- Removing something a person would notice is the maintainer's choice.
- Until 1.0 there are no migrations and no compatibility layers.

## The first release

The first release comes out for the Mac, Windows and Linux together, with every experiment
the maintainer chose. In this order:

1. Finish the features in the [open issues](https://github.com/ibiscite/ibis/issues/3373).
   The list is closed: a new idea is written down for later.
2. Try everything by hand once, on one Nightly, by the
   [release checklist](https://github.com/ibiscite/ibis/issues/3367). It is tried on
   a real Mac, a real Windows computer and a real Ubuntu computer.
3. Review the whole of Ibis section by section, the engine and the apps. Every section
   [scores](scoring.md) at least 8.5 out of 10; one below that is repaired and scored again.
4. The maintainer tries it.
5. Go over the design of each screen with what they said.

Nothing is released before their yes, and not before Ibis has passed on a real Windows
computer.

Features not offered yet are hidden in one place, `crates/ibis-core/src/contract/resting.rs`,
and no app hides anything by itself. All of them join the first release: each leaves that
list when it is finished. New words are written in English only. The languages are
translated once, after the design, and hold up nothing before it.

An idea the maintainer wants to try may start on one system, hidden from everyone else.
If it stays, it comes to the other two before a release. If not, it is taken out.

New features share one standard look: a card or form declared in the engine, so they appear on
all three systems at once. The picker, the PDF window and the Library are made by hand.

The integrations stay. Google Docs comes out as an add-on from Google's store, one press for
every document, and the release waits for Google's review. Libraries kept on zotero.org stay
in too: the maintainer tries them with a test account on all three systems. Where sketches disagree, the latest
[maintainer decisions](https://github.com/ibiscite/ibis/issues/3369) win. The
[archive](https://github.com/ibiscite/ibis/issues/3378) also holds what was never chosen.

## Citing

- Return cites, everywhere. A switch in Settings, off by default, lets it open the paper while
  Zotero is in front; Cmd or Ctrl+Return then copies the citation. Shift+Return adds and keeps going, and never removes.
  Cmd or Ctrl+Return opens the paper. Option or Alt+Return cites differently. Tab only
  moves. Escape never clears the citation or its Undo.
- A key pressed counts for the row that was on the screen when it was pressed. Return never
  cites a match that was not on the screen: Ibis shows it first and waits for a second Return.
- One picker, no modes. When the app in front gives a clue, one row at the top offers it;
  typing hides it, and a late suggestion never takes the highlight.
- A source's own citation key stands. Ibis never hands out a key another reference has or
  had, and of two entries under one key the first is read. When a co-author's file already
  has the paper, its key is used.
- Two different works under one DOI or title wait for a choice.
- The PDF's own page count is never cited as a printed page.
- In doubt, Ibis leaves the document as it is and says so. Text that only looks like a
  citation is never made a live one by itself.

## Changing files

- Every addition, edit or removal shows before and after and has Undo. Undo is better than
  "Are you sure?".
- With Citation history off, an edited or removed reference, and a change in Word, Writer or
  Google Docs, still has Undo until Ibis's background process ends. Once the change has ended,
  its words stay in memory alone, so Ibis no longer offers that Undo afterwards.
- While Citation history is off, Ibis keeps no safety copies of a `.bib`. Saving stays protected
  against a crash.
- Undo never deletes a PDF, and an equal entry that was added later is never taken out.
- A yes is for what was shown. If the file has changed since, Ibis asks again.
- Zotero is read only, apart from adding through its own local interface. Ibis works with
  Zotero 10 or newer and reads a copy of its file, so it never blocks Zotero.
- Ibis changes no other app's settings, apart from its own entry when a person connects
  an AI app.

## Online, privacy and AI apps

- The basic lookups (by DOI, PubMed ID, arXiv ID, ISBN or title) are on from the start, said in
  Welcome with a switch. Everything else online is off until chosen. The exact text that leaves is shown first.
- "Not found" is said only when every identifier was really tried, otherwise "Not checked".
  A name Ibis doesn't know is refused, never searched as words.
- No Ibis server, no automatic crash reports, no AI inside Ibis.
- AI apps get citation data. Text of files, page images and whole files need a yes for each
  library; highlights and comments need one for each app. They never get a path. They can
  add, and ask for a title or year to be corrected; only the person changes or deletes. What
  they add waits for the person's yes, is marked and can be undone.
- An app without permission to read PDFs learns that some weren't searched, never how many.

## Design

The rules are in [design.md](design.md) and [the patterns](patterns.md). Behind them:

- Each system's own newest components, with care for proportion and purpose: every part of
  a screen has a reason or goes. No design is frozen.
- Nothing moves on hover or click. The selection follows the system's accent color; the
  scarlet quotation marks and the bird stay.
- `ibis` alone lists about ten everyday commands. `ibis help` lists them all. The terminal is
  for people who aren't technical too: a wrong word gets a plain sentence and a line to copy.
- A color in the terminal only repeats what the words say: cyan can be typed, red is wrong,
  green is fine, bold is a heading, dim can wait. Pipes, files and JSON have none.
- With no library named or chosen, a folder’s only `.bib` is read, and Ibis says so. Of several,
  the person names one.
- Everyday settings first, rare ones under More Options at the foot of the page, and no
  global "advanced" switch.
- One tip at a time, only in the empty picker, and it stops after three without an answer.
- A question about design is asked with pictures of the real app.

## Plugins

Files first, then a person's own commands, both after the first release. That comes with the
integrations for writing apps, Obsidian, Google Docs and AI apps.

- People share formats, searches and recipes as files. A file holds no code.
- Later, a person's own program can answer in the picker and the command line.
- For now there is no shop, and no code from strangers runs inside Ibis.

## Not wanted

A browser connector, a hosted service, a merge queue on GitHub, services one has to pay for
as a requirement, code under the AGPL beyond what is in Ibis today without asking first, and
the source of Zotero's own add-in as a model for ours.

Looked at and dropped: a database for small files, replacing the `.bib` parser, the
installer on Windows or the protocol layer for AI apps with a package (each did worse in a
trial), and rereading a whole document after each write.

The engine inside each app was looked at twice and dropped. The panes in Word and Google
Docs would still need the [background engine](architecture.md#warm-local-engine), so there
would be two ways instead of one, and each command would read the library afresh. Look
again only if two faults in a row come from starting the engine, handing over to a new one
or a lost answer.
