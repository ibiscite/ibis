# 0071 Native consolidation: updates, Settings, first run and pace

**Decided** 2026-11-30 by the maintainer, after a review of the native apps
against [0070](0070-native-feel-with-power.md). It changes
[0019](0019-updates.md), [0058](0058-interface-language.md) and
[0063](0063-form-follows-function.md) as stated below, and the native first-run
choice recorded in #2137.

## The decision

1. **Mac Nightly updates itself.** The native Mac app's Sparkle updater is
   signed and automatic. This replaces the Nightly switch in
   [0019](0019-updates.md). See [releasing](../../RELEASING.md).
2. **Settings has five panes, added as each has content:** General,
   Citations, Libraries, Appearance, and AI Apps and Command Line. Citations
   holds your usual style for documents and your usual format for plain text,
   and lists the apps and sites Ibis has learned, each of which can be
   changed or forgotten. Libraries lists every library with its status. Per-app
   and per-library details are lists inside a pane, never sidebar entries.
   This amends 0063 point 2: formats are still chosen in the picker, and
   Settings also shows, sets and forgets them.
3. **Practice first, for everyone.** Opening Ibis shows the picker with the
   libraries Ibis found. The first Return goes to a practice line inside Ibis
   using the person's own library, or sample references when there is none,
   and ends by teaching the shortcut. macOS asks for paste permission at the
   first real paste. This replaces the native rule that offered practice only
   with no library.
   2026-12-04: on first run, when no library is saved, every shell opens a
   Welcome window with the engine's four steps (library, paste, shortcut, try
   it), also in the Help menu; practice in the picker stays as the try-it step.
4. **Faster interface work.** Separate risky effects from ordinary UI work
   so review can focus on the security boundary. The review gate is retired
   by [0075](0075-solo-project.md); see
   [0073](0073-milestones-and-zotero-documents.md) for the string freeze.
5. **Working order and checks (2026-12-01).** Engine work stays shared. See
   [installed update checks](../testing.md#native-journeys-and-installed-updates)
   and [the release scope](../../ROADMAP.md#m2-the-native-mac-app-the-first-numbered-release).
   The per-screen score target and the automatic queueing of review findings
   are superseded by [0075](0075-solo-project.md).

Ordered into milestones by [0073](0073-milestones-and-zotero-documents.md)
(2026-12-01): new Mac features wait for M1's contract steps, narrowed on
2026-12-02 to the steps the Mac uses.
