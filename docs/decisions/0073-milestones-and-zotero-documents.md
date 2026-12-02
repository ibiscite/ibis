# 0073 Milestones, Zotero's document format, a merge queue and duplicate rows

**Decided** 2026-12-01 by the maintainer, after an architecture review and a
gap study against peer tools. It orders the work in [ROADMAP](../../ROADMAP.md),
clarifies [0072](0072-standards-and-reliability-first.md) point 2, and, once the
queue is turned on, replaces [0049](0049-local-gate.md)'s "no merge queue" and
point 1 of the 2026-11-11 pipeline decisions (#1856).

## The decision

1. **Milestones.** The work runs in this order:
   - **M0 Stable main:** the flaky Mac CI jobs fixed, Nightly qualification
     (#1899) and the installed-update test (#2066) green, and the 0.4
     milestone trimmed to what M0 to M2 need.
   - **M1 One contract for all shells:** bindings generate without Tauri
     (#2393); picker, settings and screen wire types live in
     `ibis_core::contract`; picker rows join the one method table with
     dispatch in the engine; C# is generated as Swift is, GTK uses the core
     types, and one reply fixture per method is decoded by every shell (#2374);
     rows are a finished view model; WinUI and GTK reach the engine through
     the warm daemon; shells hold no literal interface text.
   - **M2 The first numbered release is the native Mac app only:** the cite
     path, multi-reference citations, formats per app, Settings, Sparkle
     updates and the editor endpoint. The Library window, Peek extras and the
     reader are out.
   - **M3 Documents by the standard** (point 2).
   - **M4 Windows, then Linux, native.** Tauri is deleted on each system when
     its parity ledger closes.
   - **M5 Depth:** collections and tags, passages, the reader; then 1.0.

   New Mac features wait until M1's gates pass. Passages and the reader move
   after the native shells.
2. **Zotero's document format.** Word and LibreOffice citations use Zotero's
   own field format (fields carrying the CSL citation JSON, and Zotero's
   document preferences) wherever the client can write it. Ibis content
   controls are used only where the Word add-in cannot write fields, which is
   checked first. Ibis opens and refreshes documents Zotero made, and Zotero
   opens and refreshes documents Ibis made (#2213).
3. **A merge queue on main** is approved, to be turned on after the flaky Mac
   CI jobs are fixed: one group at a time, with the checks on pushes to main
   and the scheduled checks kept. Until it is on, 0049 describes landing.
4. **Duplicates across libraries searched together.** Two records share one
   row only when their DOIs match exactly. The row carries a small mark
   listing the libraries, and the person chooses which library to cite from.
   Grouping is display only: records are never merged, and nothing groups on
   titles or fuzzy matches (#2423).
5. **0072 clarified.** The Mac-first order for new screens stays
   ([0071](0071-native-consolidation.md) point 5). "Tested on all three
   systems" applies to existing shared flows (the engine, the command line and
   documents), not to screens a shell does not have yet.
6. **English only until the string freeze** (amended 2026-12-02). Until M2's
   string freeze, Ibis ships in English only: every wording change otherwise
   had to be made three times. The rule against literal interface text, Fluent
   and mixed-direction text in citations stay. German and Arabic return after
   the freeze (#1368): restoring them adds back `locales/de.ftl` and
   `locales/ar.ftl`, their `catalogue::Language` entries, and the Tauri app's
   Language row, preference and translation tests, as removed in one pull
   request.
