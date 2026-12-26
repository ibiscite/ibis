# First run and library states

## Welcome window

Welcome opens by itself while no library is chosen. Help › **Welcome to Ibis**
opens it again. The engine declares the pages, actions, practice events and
keys in `declaration::onboarding`. The Mac uses the two pages below. Windows
and GNOME still use the four steps.

1. **Welcome to Ibis.** Under **Where are your references?**, show the
   engine's sources and up to two discovered libraries in order. **More
   Sources** holds other discoveries, previous Zotero and zotero.org.
   Choosing a row keeps it in place and adds a check and status. A library
   outside the list gets the first row. **Continue** works without a choice.
   **Not Now** closes the window.
2. **Make your first citation.** Open the sample picker with the live shortcut
   or **Open Ibis**, type “Shannon” and press Return. Tick only the events
   that happened. The citation completes the sentence on the paper. Announce
   it once. **That's all it takes** explains how to open Ibis in a document.
   The three lines now show the keys for citing several papers, looking at a
   paper and finding a command. **Try Again** opens a fresh practice session.
   **Skip** and **Done** finish.

**Before you write** stays below the paper. Offer the shortcut recorder,
Open at Login and setup for installed editors that need it. When installation
is unknown, one row opens Settings › Editors. Welcome leaves writing formats,
online actions, history and learning alone.

Center one column up to 560 wide in a resizable 760 × 540 window. Keep the
footer fixed. Only the middle scrolls when larger text or a smaller window
requires it. Back preserves practice. Escape and closing keep the page and
progress. Finishing resets the tour and keeps saved settings.

**Found on This Computer** offers recent JabRef libraries and
[JabRef, Mendeley and EndNote files](../compatibility.md#jabref-mendeley-and-endnote-files)
in Welcome and Settings.

Ibis asks for nothing else up front. Paste permission is asked at the first
real paste: Accessibility on the Mac, the Remote Desktop portal on Wayland,
nothing on Windows. The empty picker also offers Open at Login once after the third delivered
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
