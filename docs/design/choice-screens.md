# First run and choice screens

## Welcome window

When no library is saved, Ibis opens Welcome. Help › **Welcome to Ibis** opens it again. A library given at launch counts as a library.

Welcome is a single window. On the Mac it opens on the bird, the job line and why Ibis is different, then asks where you write (several places may be chosen; the first that takes keys sets the key format and Word adds the Office step), then grouped rows for **Use Zotero** when found (recommended, first), **Open a Library File** for an existing source or a folder of PDFs, **Start Fresh** to make a new BibTeX file, and **Try Sample References**, each with one line saying what it is. **Continue** is enabled after a library or the sample is chosen. The next step holds the opening shortcut and Open at Login; where Word was chosen and Office is installed, a step offers its add-in. A page of feature tiles says what else Ibis can do. The last step, **You’re ready**, shows three tips, and **Try It Now** opens the picker. Escape closes the window from the library choices.

The practice field renders a sample citation using the same engine exercise as the picker. **Cite by DOI…** opens an explicit lookup using the Online permission. When Online is off, the lookup links to the setting that grants it.

**Optional Setup** opens a grouped page for paste access, open at login, Word, AI apps, sample practice, DOI lookup and **Show the Keys**. Done or Escape returns to the library choices. The floating shortcut card follows the writing app's display and offers to change the key if it is taken. The optional actions use the same permission and registration flow as Settings.

## Assistant output

A connected assistant can propose a citation or a reference pack from selected references. The picker names the assistant and the proposed references. **Review Citation** stages the references in an empty draft. Use the picker's usual preview and delivery controls to insert or copy it. **Save Export** asks for a destination and writes a reference pack. Closing the file chooser keeps the proposal. Dismissing the proposal clears it.

## The picker's first opening

With no library chosen, the picker itself still starts with the library
choices below. Return starts **Try Sample References**. Type `lantern`, use the
arrow keys to select a result, and press Return to confirm the citation in
Ibis. **Use Your Own Library** or ⇧⌘O opens the library chooser from any step.
Cancel returns to the library choices. Escape closes the picker and ends the
exercise. A later paste into a writing app follows that app's permission flow.
[Native onboarding](https://github.com/ibiscite/ibis/issues/2136).

Beyond the Welcome window, each step comes when it is needed: paste permission
at the first real paste (the helper card on the Mac, the RemoteDesktop prompt
on GNOME and Plasma, nothing on Windows); Open at Login offered once after the
third citation ([#2285](https://github.com/ibiscite/ibis/issues/2285)). Windows
and Linux follow the same order.

After the third successful real paste or intentional copy, the Mac picker
shows **Open Ibis at login?** when the engine's notice line is available.
**Turn On** uses the same login item as Settings. Either answer retires the
offer on this Mac. The search field keeps focus and Return keeps its delivery
action. The offer follows the engine's one-opening cooldown and waits while
Open at login is enabled or pending approval.

## Library choices

[C12] First run, no library, an empty library and a library that could not be opened share one pattern: one calm group centred in the steady frame, a title and one line, then result-style rows (tile, title, one line of help) in a column, and any note below.

- One row per goal: label the outcome, start with a verb, never two rows to the same place. At most one suggested row gets an accent tile.
- Rows are a list box: ↓ from search enters, arrows move, Enter or a click chooses. Choice screens hide the result heading, the bar's citation and its action.
- A superseded source search or file request reports nothing.
- A newer library choice proceeds while an obsolete read is still waiting. Retained Zotero reloads change neither searchable references nor source health until the current request accepts them. A current read that detects Zotero has changed retires old citations immediately, until the new read is accepted.
- **Welcome** uses the separate window described above.
- **Opening a library**: nothing for 400 ms, then the mark, "Opening example.bib…", "Reading your library. Zotero can stay closed." and a thin progress bar. Rows kept from before stay instead.
- **No library**: "Where do your references live?" with the welcome grid; nothing is searched until Find is chosen.
- **Found on This Computer** offers recent JabRef libraries and [JabRef, Mendeley and EndNote files](../compatibility.md#jabref-mendeley-and-endnote-files) in Welcome and Settings. Each manager can have up to five rows. **Use** selects a file and removes it from the list.
- **Zotero found**: Ibis still asks. When Zotero is running or its library is on this computer, the welcome screen keeps every start and highlights Zotero, so Enter takes it. Only that look happens first; no library is read until it is chosen.
- **Empty library** (a successful load with zero references): "No references in thesis.bib", "Add references to it, or choose another library.", then the one primary card, the one that fills the library, first (**Open <file>** or **Open Zotero**, with ⌘O after its title), and the quiet routes **Use Zotero** and **Choose a Library File…**; below, "Or drag a BibTeX, BibLaTeX, CSL-JSON, RIS or CSV file into this window." A file Ibis cannot read is never called empty: it is a failed open (below).
- **Could not open, nothing kept**: the title names the library and the fix, and the line under it says why in the backend’s words, never the title again; **Use Another Library** shows the no-library screen. Every row has a help line, the source row too ("Ibis carries on by itself once it’s open", "See the file in its own app"). A failure with references kept stays a notice above them.

| Problem | Title | Rows |
| --- | --- | --- |
| `missing` | Can’t find thesis.bib | Find thesis.bib, Use Another Library |
| `unreadable`, `other` | thesis.bib could not be opened / Can’t open thesis.bib | Try Again, Use Another Library |
| `zotero_closed` | Open Zotero to read your library ("Ibis usually reads it with Zotero closed, but not this time.") | Open Zotero (accented), Use Another Library |
| `zotero_missing` | Ibis can’t find Zotero’s library | Use Another Library, Try Again |
| `zotero_access_off` | Zotero isn’t sharing your library | Open Zotero, Use Another Library |
| `zotero_profiles` | Which Zotero profile? | One row per profile, Open Zotero, Use Another Library |

- Setup finishes itself: Ibis never asks "What do you write in?"; with Zotero closed Ibis reads the library anyway. A screen waiting on Zotero says where the fix is and asks Zotero every two seconds while it is shown, never while the picker is hidden, so it carries on by itself as soon as Zotero answers. This also recovers a requested Zotero library while earlier file references remain searchable; success saves the Zotero choice. With several profiles the closed path asks once, by the profile's name, and only a closed read that used it remembers the answer; a saved profile that is gone or unreadable asks again and never reads another. With references on screen the choice stays out of the way: the bar's library status offers **Choose Zotero Profile…**, and the library menu lists the profiles whenever there are several and Zotero is not running, so a mistaken choice can be changed. A running Zotero answers for the profile it opened, so it offers no choice.
- **Try Sample References** loads eight famous papers (Shannon, Watson and Crick, Turing, Einstein, Darwin, Hodgkin and Huxley, Kahneman and Tversky, Vaswani and others) for this run only, marked by the bar's library status "Sample references"; every desktop sample citation ends with ` [Sample]`. The website demo keeps its three invented references. The practice task is identical on every desktop: Search for “shannon”, choose Shannon's paper, then press Enter. **Use Your Own Library** ends a sample session: alone, it is a choice screen under the samples' title; with results listed it steps aside to one row after them, on the list's columns (`ChoiceList`'s `compact`), so the results keep the room at every size.
- Native practice opens the same invented records for one picker connection. Return sends the marked citation to the practice line inside Ibis. The engine issues no delivery ticket and leaves the clipboard, saved library, recent citations, and saved draft alone. **Use Your Own Library** stays available throughout. When Ibis detects Zotero, it offers the library and waits for the person to choose it.
