# One answer to "is this the same paper?"

Design for after the tester version. Astra and Opus each answered alone, then read each other, and agree on everything below except where it says so. Written against c4e5e12f, 24 December 2026.

## What is wrong today

At least five places decide it, each by its own rule, and the rules contradict each other.

| Place | Its rule today | What goes wrong |
|---|---|---|
| Add and import | Same identifier, or same title with no known difference in first author or year. The first hit wins | A PDF was matched by its file name, and an article hid its preprint (both being fixed now) |
| The project's .bib | Compares DOI and title in its own way | Can leave out an entry that belongs to another paper |
| The Reader's remembered answer | Same DOI, or same title with the author or the year changed | An answer can carry over to another paper |
| Cleaning up a .bib | Same title and year is enough to leave an entry out | A paper can be missing without a word |
| Owner of a PDF | Careful: one owner, after a complete search | Nothing; it stays |

"Several fit" can't be said anywhere except for PDFs, so the first in the list wins.

## Three questions, kept apart

1. **Which saved reference is this row?** Answered by links and permanent ids only. A corrected DOI in a file is still the same reference. This works and stays.
2. **Which reference does this file belong to?** Answered by what the library lists, the file's contents, or a person. This works and stays.
3. **Do these two descriptions name the same paper?** This gets one rule in the core, and every other rule is deleted.

## The rule

`compare(a, b)` gives a verdict with its evidence, for and against. `find` runs it over saved and incoming references and gives one of four answers, plus "not everything could be read", which never counts as "new".

| Answer | When | What Ibis does |
|---|---|---|
| **Sure** | Same DOI, PMID, arXiv id or legal citation, stated by the record itself; nothing contradicts it. ISBN only for whole books | Acts by itself: "you have this" |
| **Possible** | Same title, author and year without an identifier; same DOI but clearly different titles; an identifier only printed in a PDF | Shows both and the reason. Nothing is filled in, left out or joined by itself |
| **Unclear** | Several fit | Shows them; never picks the first |
| **New** | Nothing fits, and everything was read | Adds |

Two different DOIs are two papers. A file name, folder, citation key, position in a list or missing field is never evidence.

## What a person sees

- **Adding:** "You may already have this", with *Use Existing* and *Add Anyway*. An ordinary new paper asks nothing.
- **Importing:** the row says "Possible match" and starts unticked, with both descriptions. One review for the whole batch, no extra window.
- **Asked once:** "not the same" is remembered with the library, beside merges, and synced. It is asked again only when the facts change. Saving a second copy on purpose is not the same as saying "different papers".

## Permanent identity

Nothing to build first. Every saved reference already has a permanent random id that survives edits, new keys, merging and sync. A DOI or a key never becomes the identity.

## Order of work

Each step leaves Ibis working and deletes the rule it replaces.

1. A table of invented pairs, and `compare`.
2. The project's .bib, then .bib cleaning.
3. `find`; adding and importing, with the new wording on all three systems.
4. The Reader's remembered answers and the hints read from a PDF.
5. Which paper a citation key means, last, because every read of the library depends on it. (Astra would do this in step 2, because so few places use it.)

## Five tests that would catch a wrong design

1. Article and preprint with two DOIs: never the same, both can be kept.
2. Two saved copies fit one new paper: both are shown, in whatever order the library lists them.
3. A PDF that prints a cited paper's DOI on its first page is never tied to that paper without a question.
4. A DOI corrected in the file or in Ibis: still the same reference, no duplicate.
5. One table of pairs through every entrance gives the same verdict, in both directions.

## What would change this

A count on a real library, done locally, showing that title, author and year without an identifier are nearly always right and that people are asked often. Then adding could treat it as sure. Joining two saved references by itself never could.
