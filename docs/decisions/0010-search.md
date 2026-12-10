# 0010 Search

The engine ranks references once for the picker, the Ibis window, Word, the
command line and connected clients. It prepares searchable text with the
library snapshot and reuses the previous query's candidate records and term
matches as the query extends. Typing can use any combination of names, titles,
venues, dates, identifiers, collections, tags and reference types. Quoted
phrases and field filters are available for exact choices.

A complete citation key or recognized identifier comes first, then a complete
title. A year can match a title's number or favor a publication date. A closed
year range or decade restricts the publication years. All query words can match
in any order. Creator initials, journal abbreviations, acronyms, accent folding
and native script readings all count as text evidence.

For other queries, the scorer uses the strongest field for each word. Creator
surnames have weight 15, dates 13, titles 12, other creator words 10, identifiers
9, tags, collections and reference types 6, containers 5 and publishers 4.
A whole word, word start and inside-word match multiply that weight by 4, 3 and
2 respectively. A damped inverse document frequency multiplies by up to 3
using the number of records with each term. Groups of nearby words, especially
a phrase in one field, earn a bonus. A spelling correction allows one edit
from five letters and two from nine. Exact metadata ranks above spelling
corrections, then notes and abstracts, then indexed attachment text. The
closest words are offered when a complete match is unavailable. Rows carry
their matched fields.

Equal text scores are ordered using confirmed citations, then newest source
Date Added, publication year and a stable reference identity. The local
history keeps up to 192 deliveries as item IDs, timestamps and opaque app and
document scopes. Each delivery contributes a count with a recency weight
that decreases every two weeks. The target app receives extra weight, as
do the current document's references and references cited with the current
selection. Preference affects rank while the text scores still govern
automatic delivery. Settings has **Learn from what I cite** and **Clear search
history**.

Attachment text is acquired in the background and kept in memory. Agent
searches use the attachment grant for each library. Performance limits are in
[0032](0032-release-gates.md).
