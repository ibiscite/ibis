# First run and library states

## Welcome window

Welcome opens by itself while no library is chosen and My Library is empty. Help › **Welcome to Ibis**
opens it again. The engine declares its steps, writing places, examples and
keys (`declaration::onboarding`), so all three apps show the same ones:

1. **Your library is ready on this computer.** Start in My Library, open a file, or try the sample references.
2. **Try your first citation.** The picker opens in practice over the sample references: search for "Shannon", Shift+Enter adds another, Enter cites into a line in Welcome. The clipboard and documents stay untouched. **Skip Practice** moves on.
3. **Where do you write?** LaTeX, Markdown or Pandoc, Word, Google Docs, or anywhere else. Several may be chosen. The first that takes keys sets the key format. **Start Citing** finishes.

Welcome also offers Open at Login, recent citations and Online Actions, the
Word, Writer and other integrations, a few tips, and a line on where Ibis waits:
the menu bar, the notification area or the background.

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
library, recent citations or the saved draft. Sample citations end with
` [Sample]`. **Use Your Own Library…** stays available throughout. Practice with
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
| No library and no Zotero | Try Ibis with sample references | Practice, Use Your Own Library… |
| My Library, still empty | It is ready on this computer | Open Ibis Window |
| Opening | "Opening thesis.bib…"; a large library can take a minute | |
| Opened, nothing typed | Search by anything in your library | |
| Library with no references | "No references in thesis.bib" | Open the source, Choose Library… |
| No matches | "No matches for “lantern”", and where Ibis looked | Look Up Online or Add Reference, Clear Search |
| File missing | "Can't find thesis.bib"; it may have moved or been renamed | Find File…, choose another library |
| Cannot be read | What went wrong | Open Zotero or the file settings, Reload, choose another library |
| Settings cannot be read | What went wrong | Open Settings |

- A file Ibis cannot read is never called empty.
- When a refresh fails but references are kept, they stay searchable and citable under one banner that names the cause and offers **Try Again** or **Find File…**.
- When Zotero closes, Ibis keeps showing the references from when it was open.
- When Zotero is on this computer, Ibis offers it and waits for the person to choose it.
- A newer library choice goes ahead while an old read is still waiting, and the old read says nothing.
- With several Zotero profiles, the person chooses one by name in Settings › Libraries › More Options. A saved profile that is gone asks again; Ibis never reads another one instead.

## Assistant proposals

A connected assistant can propose a citation or a reference pack. The picker
names the assistant and the proposed references. **Review Citation** puts them
in an empty draft, delivered with the usual controls. **Save Export…** asks where
to save the pack. Closing the file chooser keeps the proposal; dismissing the
proposal clears it.
