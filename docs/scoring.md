# How Ibis is scored before a release

The [first release](decisions.md#the-first-release) needs at least 8.5 out of 10 in every
section below, not on average. Current scores and what is missing are in the
[starting issue](https://github.com/ibiscite/ibis/issues/3373).

## Rules

A score is counted, not felt.

1. Every section has Musts and Extras. A Must counts only with proof: a test that ran, a try written down with
   date and commit, or a line in the code. What nobody tried counts as failed.
2. All Musts proven: 8.5. Each proven Extra adds 0.5, up to 10.
3. One Must missing: 7 at most. Two: 6. Three or more: 5.
4. A known fault that cites wrongly, loses work or sends something private: 4 at most in that section.
5. Nothing for "nearly" or "planned". Beside each missing Must stands the smallest step that would prove it.
6. All proof is for one version. After a repair, only the Musts it touches are tried again.
7. A limit outside Ibis, such as Word's own Undo needing many presses, doesn't lower the score if Ibis says so where
   it happens.

Several reviewers score alone first and compare afterwards. Sections 1 to 4 come first: if one is below the bar,
repair it before scoring the rest. "All three" means the Mac, Windows and GNOME. Tries use invented data.

## 1. Citing right

- The paper with 30 known answers is right in Word on the Mac, Word on Windows, Writer and Google Docs, also after
  edits, Undo and reopening.
- The citation lands where the cursor was when the picker opened, also if the person types on. Tried in each app.
- A work that changed since it was shown is refused or shown again, never cited silently.
- Two works with the same key, title or year never stand in for each other, in text, notes and lists.
- The page cited is the printed page. Where Ibis doesn't know it, it says so.
- No open fault that cites wrongly.

Extras: 500 random edits against the real picker without a wrong citation. A change of style and back gives the same
text. Damaged and odd `.bib` files are tried every week.

## 2. Undo and never losing work

- Every way of saving is stopped at every step (crash, full disk, lost drive) and loses nothing. A test fails when a
  new way of saving isn't in it.
- Word on both systems is stopped between its two writes, the hidden part and the visible text, and Ibis notices.
- With Citation history on, Undo works after a restart. With it off, Undo works until Ibis closes, no removed words
  are on disk, and an Undo that isn't there is explained.
- Undo never touches later work. If the place isn't certain, it refuses and says why.
- When the outcome is unknown, Ibis says so and never offers a blind second try.
- A slow computer or a second program at the file never makes a save fail silently.
- No open fault that loses work.

Extras: Undo of a change over several files is one step. A damaged record is named and the rest still works. Two
Ibis programs at once are tried under load.

## 3. Privacy

- Each kind of request to the internet has a line in PRIVACY.md, and a test fails if a new one has none.
- Nothing leaves before a yes that names what goes and to whom. Tested for every function that sends.
- What goes is what was agreed to, also when the file or account changes after the yes, the yes comes twice or the
  answer is lost. Checked at the receiving side.
- Permission taken away stops what is already running: AI apps, online checks and uploads.
- Another program on the computer gets nothing from Ibis's local server or the Google Docs connection without
  permission.
- Removed text is gone from disk when PRIVACY.md says so.
- No open fault that sends something private, and the reviews that [AGENTS.md](../AGENTS.md) asks for are done for the
  version in main.

Extras: One switch stops everything online, tried with the network watched. Each question fits on one screen. An
outside person can follow PRIVACY.md to every file Ibis keeps.

## 4. Word, Writer and Google Docs

Each app is scored by itself. The section gets the lowest.

- Insert, change, cite a page, bibliography, change of style, notes to text and back, and Undo, by hand in the real app.
- A document with comments, tracked changes, footnotes and pictures keeps them, or Ibis says beforehand what will go.
- Everything held back (a note, a link, a picture, an open change) is named with the right reason.
- The 100th citation is in within one second, or a wait is shown at once.
- A document opened without Ibis is readable. Saving in the app's other formats keeps the citations, or Ibis says that
  it can't.
- After Ibis or the app is killed in the middle, the next step works without tricks.

Extras: A paper of 300 citations stays usable. Taking back one citation takes one press in the app itself. A co-author
without Ibis can't break the citations.

## 5. The picker

- From the shortcut to the first typed letter nothing is lost, also with quick typing. Measured on all three.
- At 10,000 references rows follow within 0.1 seconds on 19 of 20 keys, measured from key to screen.
- Return only does what stands on the screen.
- Everything works with the keyboard, and VoiceOver, Narrator and Orca say each control once.
- Every refusal says what to do next.
- A new person cites within two minutes without help, watched or recorded on a fresh account.

Extras: 100,000 references stay within the same limit. After ten openings the memory is within 10 % of the second.
Text at 200 % fits.

## 6. Library, documents and PDF window

- Every function in the menus is tried once on all three, or stands in `fixtures/not-on-this-system.txt` with a
  reason. `fixtures/parity-gaps.txt` is empty.
- Switching the library or closing the window during a job never shows an old answer or loses one.
- Problems reported in a document are true: at most one false alarm in 50 new documents.
- The page shown is the page cited, also where a PDF has page numbers of its own.
- Keyboard and screen reader as in 5.

Extras: Lists keep the file's order. The three apps use the same words for the same thing. A PDF of 1,000 pages opens
within a second.

## 7. Settings and Welcome

- Every switch does what it says at once and keeps it after a restart. Tried on all three.
- Search finds each setting and lands on it.
- Changing a shortcut keeps the focus and the place in the list. A key already taken is named.
- Welcome can be finished without Zotero, the internet or a mouse.
- Keyboard and screen reader as in 5.

Extras: A new switch needs no line in the apps. No setting that nobody can explain in one sentence.

## 8. Command line

- `ibis`, `ibis add`, a bare DOI and a typing mistake each answer with the next step.
- In a folder with one `.bib`, `ibis search` uses it and says so. With several it asks and never guesses.
- Every command has an example in its help that was run.
- Exit codes and JSON are as [cli.md](cli.md) says, checked by a test.
- Nothing is written or sent without the command saying so.

Extras: The first help screen fits 25 lines and shows groups. Answers under 0.2 seconds while Ibis runs. Shell
completion on all three.

## 9. How easy a change is

- Someone new to the code takes out the ability `reading-week` and builds it again from its description alone. The
  description, outside tests and limits are fixed beforehand: no line by hand outside the folder, at most ten minutes
  of waiting for checks and one failed round.
- A change to the docs alone is checked in under five minutes, median of ten.
- A release stops while `fixtures/parity-gaps.txt` has a line. Tried with an invented one.
- The rules in AGENTS.md and [patterns.md](patterns.md) are true when tried word for word.

Extras: The whole check stays under 12 minutes, median of twenty. No test fails now and then in 30 runs. No function in
the citing path is longer than 400 lines.

## 10. Installing, updating and the first page

- A fresh computer of each kind goes from the download to the first citation without a warning Ibis doesn't explain.
- An update in the middle of writing loses nothing. Tried on all three.
- Removing Ibis leaves documents readable and says what stays.
- The website and README promise only what was tried in this version.

Extras: Known limits stand where a person looks first. Release notes are written for readers.
