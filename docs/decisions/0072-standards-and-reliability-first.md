# 0072 Standards first, and reliability first

**Decided** 2026-12-01 by the maintainer, setting direction for the next stretch
of work. It builds on [0066](0066-native-shells-use-system-parts.md),
[0067](0067-whatever-people-have.md) and
[0071](0071-native-consolidation.md) and changes none of them.

## The decision

1. **Standards first.** Where an established system exists, Ibis uses it
   rather than a design of its own:
   - CSL styles for formatting and CSL-JSON for reference data;
   - Zotero-compatible citation storage in Word and Google Docs, wherever
     possible ([0067](0067-whatever-people-have.md) point 2);
   - each platform's own interface conventions and controls
     ([0066](0066-native-shells-use-system-parts.md)).

   An Ibis-specific design is used only where no standard exists, and the
   decision that introduces one says why.
2. **Reliability first.** Until the maintainer changes this direction, when
   making existing flows reliable and adding features compete, reliability
   wins. Every existing flow:
   - never fails silently;
   - recovers;
   - is tested on all three systems before new breadth is added.

   [0071](0071-native-consolidation.md)'s working order still decides which
   system gets a new screen first; this decision sets the bar a flow must
   clear before the next one is added.

Clarified by [0073](0073-milestones-and-zotero-documents.md) (2026-12-01):
testing on all three systems applies to existing shared flows (the engine, the
command line and documents), not to screens a shell does not have yet.
