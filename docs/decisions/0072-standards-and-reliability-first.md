# 0072 Standards first, and reliability first

**Decided** 2026-12-01 by the maintainer, setting direction for the next stretch
of work. It builds on [0066](0066-native-shells-use-system-parts.md),
[0067](0067-whatever-people-have.md) and
[0071](0071-native-consolidation.md) and changes none of them.

## The decision

1. **Standards first.** Where an established system exists, Ibis uses it
   rather than a design of its own:
   - CSL styles for formatting and CSL-JSON for reference data;
   - citations stored in Word and Google Docs in the form Zotero uses, wherever
     that is possible ([0067](0067-whatever-people-have.md) point 2);
   - each platform's own interface conventions and controls
     ([0066](0066-native-shells-use-system-parts.md)).

   An Ibis-specific design is used only where no standard exists. The decision
   or design page that introduces one says which standards were considered and
   why none fits.
2. **Reliability first.** Until the maintainer changes this direction, when
   making existing flows reliable and adding features compete, reliability
   wins. Every existing flow:
   - never fails silently: each failure reaches the person in plain words, or
     the caller as a typed error;
   - recovers: a retry, a fix or the next attempt works without restarting
     Ibis or losing what the person typed;
   - is tested on all three systems where it ships, before new breadth is
     added.

   [0071](0071-native-consolidation.md)'s working order still decides which
   system gets a new screen first; this decision sets the bar a flow must
   clear before the next one is added.

## Why

Standards keep people's data, documents and habits portable, and let Ibis
work alongside the tools they already use rather than replace them. A
reference tool that fails without saying so costs more trust than a missing
feature, so the flows people already depend on come before new ones.
