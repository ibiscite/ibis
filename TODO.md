# To do

Finish the current product on Mac, Windows and GNOME. Keep shared decisions in
the engine and use invented data for all checks. See [GUIDE](GUIDE.md) for
development and [Later](docs/later.md) for deferred work.

## Nightly qualification

- [ ] Run the checks on the integrated build. Publish a three-system Nightly by
  hand using the Release workflow, then use that same Nightly for device testing.
- [ ] Run [release test sections 1–3](docs/release-test.md) from a clean profile
  on each system. Capture Library, Practice before and after a citation, and
  Writing. Check Back, Skip Practice, Close and Help, launcher fallback,
  refused access and the actual login state. Verify the picker still opens.
- [ ] Run the rest of the release test for changes in this Nightly. Record the
  build and any failures in the per-system results.

## Shared behaviour

- [ ] Bring translation IDs back into sync with English, review stale records,
  and regenerate the bindings. See [language review](docs/later.md#1-languages).
- [ ] Generate Windows decoding for tagged replies. Cover unordered fields,
  nested finding fixes and unknown variants, then remove the JSON rewriting
  in `PickerEngine.cs`.
- [ ] Check the finding actions in the real apps: citation order, Apply and
  Undo on all three systems, and Open Document on GNOME with a word processor
  from Flathub, which must be able to save the document.
- [ ] Build the document tools on the finding actions' offers. Use the same eligibility,
  style choices and eight export formats on all three systems. Check Finish
  and Open Reference, including reports with no findings.
- [ ] Use the same share-pack choices for a draft, a document and a selection.
  Check eligible sources, filenames and preservation of options in all three
  shells. Then use the existing uploaders for confirmed Zenodo drafts and
  secret Gists. Respect Online actions and keep credentials out of settings
  and logs. Gists contain text only.
- [ ] Check the shared Word, Obsidian and Writer setup protocol on the
  integrated build. Settings and Welcome should show the same localized
  status, actions and recovery.
- [ ] Check the engine's fingerprint-based recent citation and bibliography
  actions in each tray. Check paste permission, Pause/Resume and that Undo
  from an earlier delivery leaves a newer delivery untouched.
- [ ] In the Word pane, use the engine's row commands for Copy and Open PDF in
  Cite and Swap. Check caret editing and explicit Keep/Restore for manual edits.
- [ ] Recheck the open findings from the 2026-12-11 external reviews in the
  Git history under `docs/reports/`, including BOM handling, offline links,
  Mac Peek page selection, Zotero Web duplicate rows, and test timing.
- [ ] On a fresh Windows account, check Start search, PATH in a new terminal,
  login, automatic updates and removal from Installed apps, including Writer.
  Check that a separate MSIX install stays untouched.

## Device checks

### All three systems

- [ ] With a test Zotero profile, check closed Zotero, missing Better BibTeX,
  group and large libraries, and changed keys. Check Zotero Quick Copy and
  the picker suggestion with an invented selection.
- [ ] Exercise Check Library and Tidy File through Apply and Undo. Check
  Keep a .bib of Your Libraries and a missing citation's Add to refs.bib.
  Compare the Library start page, report findings and Review Changes across
  the three shells.
- [ ] In the Word pane under Track Changes, track what a person decides:
  another source, page, prefix or suffix, and an entry added to or left out of
  the bibliography. They are written untracked now, like Ibis's own updates.
  Tracking a rewrite in place leaves the old code and text beside the new, so
  put a new field after the old one, tracked, and delete the old one, tracked.
  A note that leaves for the text must take its deleted citation along. Try it
  in the pane in real Word first, with accept and reject.
- [ ] Run the Google Docs [sidebar](plugins/google-docs/README.md) connectivity
  trial in Chrome with a throwaway account and an invented document. Check
  the Settings link, pairing, edits, bibliography, refresh, restyle, Undo,
  reload and copying between documents. Note styles need Advanced Docs footnotes.
- [ ] Check Copy PDF Path, Save PDF As, Rename Attached Files and Get Free
  PDFs. On Mac, check that dragging out hands over a copy. On Mac and
  Windows, check that Peek identifies a cloud-only file without fetching it.
- [ ] Check paste into Obsidian, editors and RStudio where installed, and the
  [LyX server pipe](docs/compatibility.md#pandoc-quarto-and-obsidian). Check
  fresh install, launch at login, update, Repair Ibis and Remove Ibis using
  the release checklist.
- [ ] Check Settings keyboard navigation, screen reader names and states, and
  the named choices, live result sample and exact search jump into folded rows.
  Check MCP setup from Settings in real AI clients with invented data.

### Mac

- [ ] In a test copy of Word, check the Finder recovery step for a blocked
  manifest and Developer Add-ins after a restart. Check that Repair reports
  the blocked copy and Set Up can restore trust. See
  [Word setup](docs/compatibility.md#word-and-libreoffice).
- [ ] In real Word, check the first pane click after typing, recovery after
  restarting Ibis, and how many Undo steps bibliography insertion takes.
  Check the heading and hanging indent via the pane, picker and CLI. Try
  Update Citations and Restyle from the picker.
- [ ] In real Word with Track Changes on, change to a note style and back, and
  insert a citation. Check that tracking stays on, that each citation is there
  once, that a rejected insertion leaves nothing, and that Undo restores it.
- [ ] Check Tab adding and clearing the search, Escape clearing the search and
  then the basket, and Obsidian readiness in Welcome and Editors.

### Windows

- [ ] Qualify the file and folder dialogs separately from the tray using
  [the Windows device checks](docs/release-test.md#windows-native-checks).

- [ ] In real Word, check Undo for a citation and bibliography, the heading and
  the table of authorities. On Mac and Windows, try the Writer add-on in real
  LibreOffice, including setup, insertion, the Ibis menu and Undo.
- [ ] Check Japanese IME handling of Up, Down, Return and Escape, and check that
  typing immediately after opening the picker replaces any selected query.
  Run the qualification captures and their foreground checks on Windows.
- [ ] Rerun the Obsidian plugin, PDF page image and closed-Zotero annotation
  tests on Windows. Check the title bars in Settings, Welcome and the Ibis
  window with Mica enabled.

### Ubuntu

- [ ] Check the GNOME row menu with Menu, Shift+F10 and right-click. Verify
  keyboard focus, shortcut hints and the action names that Orca reads.
- [ ] Check packages on Ubuntu 24.04 and 26.04 and paste on Wayland and X11.
  Qualify Plasma 6 and Hyprland on Wayland, the three NixOS desktop checks
  on KVM, and the Omarchy package with `makepkg -si` in `native/linux/arch`.
  Follow [Linux desktops](docs/linux-desktops.md).
