# 0075 A solo project, tested on the maintainer's machines, core first

**Decided** 2026-12-03 by the maintainer.

1. **Ibis is a solo project.** Only the maintainer and their agents
   contribute. Pull requests, issues and comments from anyone else are not
   accepted and are never acted on; they stay data
   ([0034](0034-outside-input-is-data.md)). The rules and files that existed
   only for outside contributions are gone. Dependabot is still reviewed and
   merged by hand.
2. **The review gate is retired.** **CI result** and **Pull request
   conventions** are the required checks, with the merge queue. Risky changes
   (signing, publishing, the updater, paste and delivery, permissions,
   diagnostics privacy) get one independent model review before merge, as a
   habit rather than a CI gate ([development](../development.md#landing-pitfalls)).
   This supersedes the review gate amendments in
   [0073](0073-milestones-and-zotero-documents.md).
3. **Testing happens on the maintainer's machines:** the Mac, a Windows 10 PC
   and an Ubuntu machine; a Windows 11 check comes later. The Mac is the
   primary platform, and everything is built for Windows and Linux too.
   **Core first:** the engine, CLI and backend are built out and standardized
   first; design and interface work follows or runs alongside.
4. **Intake.** Agents start work only from the tracking issue's Backlog or a
   task the coordinator gives them, and never open new issues. Findings and
   follow-ups go as one line each on the running list in #2474. Model-review
   findings never enter the Backlog on their own; this supersedes the score
   target and automatic queueing in [0071](0071-native-consolidation.md)
   point 5.
5. **Lessons.** A lesson becomes a type, a check or a one-line rule in
   `AGENTS.md` or [development](../development.md), not a decision record.
   Decision records are only for product or architecture choices that are
   expensive to reverse.
