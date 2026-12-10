# 0073 Milestones, Zotero's document format, a merge queue and duplicate rows

**Decided** 2026-12-01 by the maintainer, after an architecture review and a
gap study against peer tools. It orders the work in [ROADMAP](../roadmap.md),
clarifies [0072](0072-standards-and-reliability-first.md) point 2, and, once the
queue is turned on, replaces [0049](0049-local-gate.md)'s "no merge queue" and
point 1 of the 2026-11-11 pipeline decisions (#1856).

## The decision

1. **Milestones.** A shared contract precedes the first numbered native Mac
   release. Passage work and the reader follow the native shells. See
   [milestones](../roadmap.md#milestones).
2. **Zotero’s document format.** A common citation format lets coauthors
   refresh documents across tools. See [M3](../roadmap.md#m3-documents-by-the-standard).
3. **Merge queue.** Validate the combined candidate against current main.
   See [M0](../roadmap.md#m0-stable-main) and [landing](../../GUIDE.md#develop).
4. **Duplicates across libraries.** DOI equality gives the picker a precise
   way to group rows while retaining each library’s record. See
   [picker design](../design/picker.md).
5. **Reliability scope.** See [0072](0072-standards-and-reliability-first.md).

## Amended 2026-12-02

Milestone naming, the beta and the Mac’s M1 dependencies are in
[the roadmap](../roadmap.md#milestones). Tracking and branch rules are in
[development](../../GUIDE.md#develop).

**English only until the string freeze.** Superseded by
[0080](0080-languages.md). Until M2's string freeze, Ibis
ships in English only: every wording change otherwise had to be made three
times. The rule against literal interface text, Fluent and mixed-direction
text in citations stay. German and Arabic return after the freeze (#1368):
restoring them adds back `locales/de.ftl` and `locales/ar.ftl`, their
`catalogue::Language` entries, and the Tauri app's Language row, preference
and translation tests, as removed in #2439.

## Amended 2026-12-02: the review gate runs from main

Superseded by [0075](0075-solo-project.md), which retires the review gate.

## Amended 2026-12-03

- **Native shells in parallel.** WinUI 3 and GTK 4 work in M4 runs alongside
  the native Mac app in M2. The beta starts on the Mac Nightly. Windows and
  Linux join Nightly as each native app becomes usable. The maintainer and
  agents test on the maintainer's Windows and Linux machines. Tauri takes
  only fixes until each native app closes its parity ledger. WinUI, GTK and
  relay work still leave the Mac free to proceed.
- **Before 1.0, break and rebuild.** See [How we build](../roadmap.md#how-we-build)
  for the rule on old paths, formats and settings.
- **Apple Developer ID is deferred.** The Mac Nightly stays self-signed.
- **Review changes that can harm people or are hard to undo.** Superseded by
  [0075](0075-solo-project.md): the review is a habit, not a CI gate.

The Tauri-specific rules ended with [the removal of the app](https://github.com/ibiscite/ibis/issues/2510).
