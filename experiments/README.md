# Every idea for Ibis, with its options

What was drawn and tried from October to 26 December 2026: a picture of each option, what speaks for and against it, what was chosen, and what became of it.

**This branch is an archive. Don't merge it.** It holds pictures and films that would only make `main` bigger, and none of its code is part of Ibis. The papers in the drawings are invented; the uses of open data show real, public ones.

## Look at it

- **Here on GitHub:** open a theme below. Pictures show up in the page, a film opens when you press its picture.
- **On your computer, all on one page, with the working tries:** download this branch ([zip](https://github.com/ibiscite/ibis/archive/refs/heads/claude/experiments.zip)), unpack it and open `experiments/index.html`. It needs no server and no account.

## Themes

- [Chosen, not built yet](themes/chosen.md): 14
- [Chosen for the picker, being joined](themes/picker.md): 15
- [Still to decide](themes/vote.md): 29
- [Layouts of the whole window](themes/layouts.md): 15
- [Other ways to find and act](themes/ways.md): 5
- [Around the source](themes/ideas.md): 9
- [Real tries on Windows and the Mac](themes/built-tries.md): 7
- [Welcome and the introduction](themes/welcome.md): 3
- [Seven screens, two variants each](themes/screens.md): 7
- [The first rounds](themes/rounds.md): 9
- [Keys, website, looks and other apps](themes/others.md): 6
- [Real screens from November and December](themes/screens.md): 4
- [The plans in full](themes/plans.md): 15
- [Older versions of the questions](themes/older.md): 9

## Chosen, not built yet

- [You write fast and don't remember the source. What then?](themes/chosen.md#holes). Chosen on 26 December. Not built, and it has no issue of its own yet.
- [A document comes back and its citations are only text. How should Ibis repair it?](themes/chosen.md#repair). Chosen on 26 December. Ibis cannot turn dead citations back into live ones yet. Nearest open work: [#3362](https://github.com/ibiscite/ibis/issues/3362), one list with the fix beside it.
- [You copy a paragraph into another document. What happens to its sources?](themes/chosen.md#carry). Chosen on 26 December, for after the first release.
- [An exhibit has new page numbers. How do your citations follow?](themes/chosen.md#renumbered). Chosen on 26 December, for after the first release.
- [A data set you cited has changed since. How should Ibis handle it?](themes/chosen.md#changed-since). Chosen on 26 December, for after the first release.
- [You and a colleague use one name for two papers. When do you hear of it?](themes/chosen.md#one-name). Chosen on 26 December. The related fault in joining two lists is [#3329](https://github.com/ibiscite/ibis/issues/3329).
- [How many clues must fit?](themes/chosen.md#clues). Chosen on 26 December. [#3311](https://github.com/ibiscite/ibis/issues/3311) groups papers by word when nothing matches every word; saying which clue fits and which is missing is not built.
- [How should the citation arrive in your text?](themes/chosen.md#land). Chosen on 26 December, only where it works without touching the document. It is on the list in [#3355](https://github.com/ibiscite/ibis/issues/3355).
- [Twelve of sixteen ideas around papers](themes/chosen.md#wider-ideas). Chosen on 26 December, for after the first release. Order: pack a draft’s sources, a link to the exact sentence, check one citation, reply to reviewers. Then a week of reading, the minute of a recording, a page of a printed book, two languages, which version of a method, a table that knows its pages. Papers in code and sources that disagree rest until someone asks.
- [Find the words again](themes/chosen.md#find-the-words). Chosen as part of the twelve ideas. Build this part first, because three of them need it.
- [Three uses of open research data](themes/chosen.md#open-data). All three chosen on 26 December, for after the first release, in this order. The third needs better ranking first.
- [Plug in any source](themes/chosen.md#plug-in). The maintainer, 26 December: “Yes, I like this”, “keep it flexible”. Order: repair the online search (in main, [#3308](https://github.com/ibiscite/ibis/issues/3308)), then a person’s own source at an address, then open standards, libraries first. After the first release.
- [A list at an address, and other ways to teach a source](themes/chosen.md#list-at-an-address). “A list at an address” was chosen on 26 December as the first new kind of source after the first release ([#3370](https://github.com/ibiscite/ibis/issues/3370)). The two repairs it found are separate faults. Source cards were not chosen and not dropped.
- [A source and all its files](themes/chosen.md#reach). Chosen on 26 December. Order: open any attached file, copy a ready question for an AI app, drop a file on a source, then actions of your own when people outside ask. Listed in [#3370](https://github.com/ibiscite/ibis/issues/3370).

Also chosen, without a drawing:

- **Your university’s library.** “Guess, then ask once.” Guessed from Zotero’s settings or the mail address, named, one press to confirm. Order: free copy, library, WorldCat or Open Library. Never a password. After the first release ([#3370](https://github.com/ibiscite/ibis/issues/3370)). A first version lies in [#3375](https://github.com/ibiscite/ibis/issues/3375).
- **The .bib that lies beside the document.** “Suggest, one press to use.” The first row offers it, remembers after one press and never switches by itself. [#3361](https://github.com/ibiscite/ibis/issues/3361)
- **Open any identifier.** A DOI, PMID, arXiv number, ISBN, court case or link opens by the same routes. After the first release ([#3370](https://github.com/ibiscite/ibis/issues/3370))
- **Highlights in each reference’s menu.** And a Zotero collection made from a document, and the page of the PDF or web page in front. Not started
- **Obsidian.** Insert highlights, open the exact reference, release the plugin. [#3364](https://github.com/ibiscite/ibis/issues/3364)
- **A clean reading view.** For web pages, EPUB and office files, with the original one press away. Built in part, switched off ([#3370](https://github.com/ibiscite/ibis/issues/3370))
- **Check a quotation against a free copy.** Fetched when asked, checked, then thrown away. After the first release ([#3370](https://github.com/ibiscite/ibis/issues/3370))
- **Wikipedia’s cite Q.** One of Wikipedia’s own citation forms. After the first release ([#3370](https://github.com/ibiscite/ibis/issues/3370))

## What is in the folder

| Path | What |
| --- | --- |
| `index.html` | Everything on one page |
| `themes/` | The same, for reading on GitHub |
| `pictures/`, `films/` | One picture for each option, and the films |
| `try/` | The working sketches |
| `votes.json` | The maintainer's answers and comments of 26 December |
| `plans/` | The longer plans, whole, and the research of October |
| `prototypes/windows/` | The code of four Windows prototypes, as a git bundle |

A vote says how something should be. It is not a yes to a release or to removing anything.
