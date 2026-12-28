# First run and library states

## Welcome window

Welcome opens by itself until a library is chosen or the person presses
**Done**. Help › **Welcome to Ibis** opens it again. Each app draws the places,
moments, words, keys and setup rows from `declaration::onboarding`. The engine's
`welcome/step` follows the person's actions and returns the state the window
keeps across closing and reopening.

**Where do you write?** comes first. The answer is a page the person
recognises. They can choose immediately while a sample citation lands once
in the sentence. This example leaves the clipboard, practice and library
alone. Clicking chooses a place. Hover can bring a page forward, while
Return always opens the keyboard choice.

Help › **Welcome to Ibis** can replay the full story after setup. Papers
from many fields, one key, the paper you meant, then the same paper cited
in a shared draft, a Word chapter, LaTeX, Markdown and a message. **Skip**
goes straight to the writing choices.

The chosen page then grows into the desk, and everything happens on it:

1. **Cite without leaving your sentence.** The caret waits in an unfinished
   sentence. The bar says the next key, following what really happened: open,
   type “Shannon”, press Return. The citation lands as that place holds it, so
   LaTeX gets `\cite{shannon1948}`.
2. **Now cite the exact page.** The same, with “Turing 433”.
3. **From two citations to a bibliography.** The whole page changes style at
   once. A file with keys shows itself and the finished paper instead.
4. **Where are your references?** The engine's sources and up to two found
   libraries, in order. **More Sources** holds the rest. Choosing a row keeps
   it in place with a check and status. Until something is chosen the button
   says **Not Now** and doesn't stand out.
5. **Ready when you are.** The shortcut, paste access, Open at Login and the
   setup of the chosen place only.

Rules:

- One floating bar holds every control and changes to what the moment needs.
  Nothing else floats. The page and the rows are paper, not glass.
- The practice page keeps the type of the place: Word and a finished paper
  serif, Google Docs and mail sans, keys monospaced.
- Return goes on from every moment. Back undoes a skip and keeps practice.
  **Skip** in practice goes to the references. Escape and closing keep the
  moment and what was done. **Done** starts over next time.
- **Done** saves the place's way of citing and whether both practice citations
  landed the first time. Seeing the introduction again changes no setting.
- After a skip, the first three picker openings remind the person that Return
  cites and Shift+Return adds another reference. Typing hides the reminder.
  Completing both citations or turning off tips suppresses it.
- With reduced motion or a screen reader, show the completed example immediately.
  A landed citation is announced once, in its sentence.
- The window opens at 900 × 620. In a smaller one the pages shrink to stay
  whole above the dock, the papers beside the rows leave, and a page that no
  longer fits scrolls under its bar. The bar never moves.

**Found on This Computer** offers recent JabRef libraries and
[JabRef, Mendeley and EndNote files](../compatibility.md#jabref-mendeley-and-endnote-files)
in Welcome and Settings.

On Mac, Ready shows current paste access. With automatic paste on, Ibis
asks for access once after Done saves first-run setup if it still needs
permission. Turn it off to copy instead. If setup was skipped, the first
real paste can make that request. Replaying Welcome never asks.
On GNOME, Ready explains Ctrl+V when automatic paste is off. Wayland uses
the Remote Desktop portal for automatic paste. Windows needs no paste prompt.

The empty picker also offers Open at Login once after the third delivered
citation. It uses the same login item as Settings.

## Practice

Practice runs over a few famous papers for one picker connection. Return sends
the citation to a line inside Ibis. It never touches the clipboard, the saved
library, recent citations or the saved draft. The citation looks like a real one. **Use Your Own Library…** stays available throughout. Practice with
the person's own library is planned
([#2363](https://github.com/ibiscite/ibis/issues/2363)).

## Library states

The engine chooses the state and its words
([`picker/actions.rs`](../../crates/ibis-engine/src/picker/actions.rs)). Each
state is one card in the results area: a title, one line, then its buttons, the
main one first. Label a button by its outcome, and never offer two buttons for
the same place.

| State | Says | Offers |
| --- | --- | --- |
| Nothing chosen | Where your references are is not chosen yet | Choose Library…, Practice |
| Opening | "Opening thesis.bib…"; a large library can take a minute | |
| Opened, nothing typed | Search by anything in your library | |
| Library with no references | "No references in thesis.bib" | Open the source, Choose Library… |
| No matches | "No matches for “lantern”", and where Ibis looked | Look Up Online or Add Reference, Clear Search |
| File missing | "Can't find thesis.bib"; it may have moved or been renamed | Find File…, choose another library |
| Cannot be read | What went wrong | Open Zotero or the file settings, Reload, choose another library |
| Settings cannot be read | What went wrong | Open Settings |

- A file Ibis cannot read is never called empty.
- When a refresh fails but references are kept, they stay searchable and citable under one banner that names the cause and offers **Open Zotero**, **Try Again** or **Find File…**.
- When Zotero closes, the last references stay citable. **Open Zotero** brings it back. The picker checks again while the notice shows and waits for an unfinished citation before replacing the whole library.
- When Zotero is on this computer, Ibis offers it and waits for the person to choose it.
- A newer library choice goes ahead while an old read is still waiting, and the old read says nothing.
- With several Zotero profiles, the person chooses one by name in Settings › Libraries › More Options. A saved profile that is gone asks again; Ibis never reads another one instead.

## Assistant proposals

A connected assistant can propose a citation or a reference pack. The picker
names the assistant and the proposed references. **Review Citation** puts them
in an empty draft, delivered with the usual controls. **Save Export…** asks where
to save the pack. Closing the file chooser keeps the proposal; dismissing the
proposal clears it.
