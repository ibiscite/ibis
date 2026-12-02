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

   New Mac features wait for part of M1 (amended 2026-12-02, point 6). Passages and the reader move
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

## Amended 2026-12-02

The maintainer decided:

1. **A review approval lasts while its guarded changes stand.** An
   independent review stays valid while the pull request's own changes to
   guarded paths, measured against the merge base, are unchanged, so merging
   `main` or editing other files needs no new review. `.claude/`, `.agents/`
   and `AGENTS.md` become guarded paths. The carry-over across pushes was
   withdrawn the same day, as amended below.
2. **GitHub milestones are named M0 to M5**, with 1.0 kept for the stable
   release. Version numbers are chosen at release time.
3. **The tracking issue drops its generated In flight section.** The list of
   open pull requests is the live view. `scripts/land.sh` and
   `scripts/inflight.mjs` change in a later pull request.
4. **Force-pushes are blocked on every branch** by the repository ruleset "No
   force-push on shared branches". Release Please and Dependabot branches are
   excluded, because their tools rewrite them.
5. **The beta comes before M2's numbered release.** The native Mac Nightly on
   macOS 26 and 27 goes to a few named testers once the beta gate in
   [#2443](https://github.com/ibiscite/ibis/issues/2443) passes.
6. **The Mac waits for less of M1.** Mac reliability and proof work goes ahead
   now. Mac feature work waits only for steps 1 to 4 of
   [#2427](https://github.com/ibiscite/ibis/issues/2427); the row features
   (#2417, #2423) also wait for its step 9. The WinUI, GTK and relay steps
   (5, 6 and 8) no longer block the Mac.
7. **English only until the string freeze.** Until M2's string freeze, Ibis
   ships in English only: every wording change otherwise had to be made three
   times. The rule against literal interface text, Fluent and mixed-direction
   text in citations stay. German and Arabic return after the freeze (#1368):
   restoring them adds back `locales/de.ftl` and `locales/ar.ftl`, their
   `catalogue::Language` entries, and the Tauri app's Language row, preference
   and translation tests, as removed in #2439.

## Amended 2026-12-02: the review gate runs from main

Approved by the maintainer on 2026-12-02. The required check **Review gate**
(`.github/workflows/review-gate.yml`) enforces the review of guarded paths.
A review covers only the exact head it names: an outside review showed that
comparing guarded changes across commits can approve code nobody reviewed,
because a patch ID ignores where a hunk applies. Any later push, a merge of
`main` included, needs a new review, so authors merge `main` once, right
before review. The gate runs on
`pull_request_target`, so main's copy of the workflow, of
`scripts/review-check.mjs` and of `.github/review-paths` decides, and a pull
request cannot change or drop its own gate. It reads the pull request's
commits only as data and runs nothing from them. A path either main's or the
pull request's list guards needs review. Release pull requests get no
exemption: one that touches guarded files needs a review like any other, as
under `land.sh`, because a later push to the release branch could change them.
In a merge queue the check passes for the group, because every
pull request in it passed the gate at its head before it joined. Once the gate
is on `main`, **Review gate** becomes a required check in the Protect main
ruleset; the pull request that adds it lands with a marker at its exact head.

Known gaps, for later steps:

- A pull request's own workflow could add a job also named "Review gate",
  which the ruleset would accept as the check. The robust fix is the gate
  reporting through its own GitHub App, with the key held in an environment
  only `main` can use.
- Plan the checks loads Vite from `apps/desktop` to find canvas inputs, and so
  runs the desktop's unguarded Vite configuration.
