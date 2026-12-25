# First run and library states

## Welcome window

Welcome opens by itself while no library is chosen. Help › **Welcome to Ibis**
opens it again. The engine declares its steps, writing places, examples and
keys (`declaration::onboarding`), so all three apps show the same ones:

1. **Welcome to Ibis.** Where are your references? The rows are the libraries found on this computer, Zotero, a library file, **Start a References File** and zotero.org, each with what happens to the references in it. Nothing is chosen for the person, and every later step works without a choice. One quiet line names a reference manager for someone who wants to collect and organize papers.
2. **Try a citation.** The picker opens in practice over the sample references. Opening it, searching for "Shannon" and pressing Enter tick off as they happen, and the citation finishes a sentence in Welcome. The clipboard, documents and library stay untouched. **What else can I do?** then lists the next keys. **Skip Practice** moves on.
3. **Where do you write?** LaTeX, Markdown, Word or LibreOffice, Google Docs, or anywhere else. Several may be chosen. The latest shows how its citation looks, whether it updates later, and its setup. The first that takes keys sets the key format.
4. **Your settings.** One Recommended switch over the rows below it. It names what it would turn on, and turning it off puts back what was there. Beside it are the shortcut, how to make the first real citation and where Ibis waits. With nothing chosen, **Choose Your References** goes back to the first step.

One side explains and the other holds the controls. Each step fits without
scrolling at the usual text size, with at most two found libraries, and the window grows with larger text. When
the screen has no room left, the middle scrolls and the buttons stay in view.
Closing keeps the step and what was chosen; finishing starts over next time.

**Found on This Computer** offers recent JabRef libraries and
[JabRef, Mendeley and EndNote files](../compatibility.md#jabref-mendeley-and-endnote-files)
in Welcome and Settings.

Ibis asks for nothing else up front. Paste permission is asked at the first
real paste: Accessibility on the Mac, the Remote Desktop portal on Wayland,
nothing on Windows. Open at Login is offered once after the third delivered
citation, in the empty picker. It uses the same login item as Settings.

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
