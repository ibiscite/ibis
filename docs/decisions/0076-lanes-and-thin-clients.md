# 0076 Parallel lanes over one engine, thin clients everywhere


The [current lane handoff](../../GUIDE.md#parallel-lanes) uses GitHub pull requests.
**Decided** 2026-12-04 by the maintainer, after a review of the last month's
work. It changes the order in [0073](0073-milestones-and-zotero-documents.md)
and [0072](0072-standards-and-reliability-first.md) point 2 as stated below,
and keeps [0065](0065-one-warm-engine-thin-shells.md),
[0066](0066-native-shells-use-system-parts.md) and
[0075](0075-solo-project.md).

## Why

- Over 21 days, 533 pull requests merged and 26 decision records were written,
  yet no flow was finished on every system. Direction kept moving, and work
  in progress was stranded.
- The engine is strong: its formatting passes 837 of the 845 CSL processor
  tests, and its MCP server speaks the current protocol. The shells are not
  thin. Each has its own picker state machine and its own wording, so a
  feature is written three times and parity is checked by hand.
- Agents collide on shared text (the English catalogue, architecture and
  testing prose), and main breaks after merge because the merge queue runs
  fewer source checks than pushes to main.

## The decision

1. **One engine, thin clients.** As with FFmpeg and Ghostty, every front end
   (the command line, MCP, the editor endpoint, the Mac, Windows and Linux
   apps, and document clients for Word and LibreOffice) is a client of the
   engine. The engine sends finished rows, notices, labels and errors; a shell
   draws them and performs system effects. Primitives extend the owners that
   already exist: the method table, `picker/actions.rs`, the preference table
   and the source and output lists. No new framework is added for its own sake.
2. **Lanes run in parallel now.** Main and CI, the core contract, documents
   and AI surfaces start at once, each with one writing agent at a time. At
   most two agents touch shared picker, clipboard, IPC or settings code at
   once. The [tracking issue](https://github.com/ibiscite/ibis/issues/2014)
   lists each lane's order.
3. **A short gate on shell features.** Until the engine sends finished rows
   and text ([#2427](https://github.com/ibiscite/ibis/issues/2427) steps 3, 4
   and 9, and the duplex picker protocol), the Mac, Windows and Linux apps take
   bug fixes and system reliability only. After that, features reach all three
   through the command table, and each shell's coverage is checked against it.
4. **Editable Word citations now.** The documents lane starts with a test in
   real Word on Mac and Windows, footnotes included, then builds one engine
   document session that Word and LibreOffice clients use. Citations are
   stored in Zotero's own field format so documents round-trip with Zotero.
   Google Docs follows and needs the maintainer's yes for sign-in and network
   use.
5. **Agents test for the maintainer.** Each week an agent drives the installed
   apps through the citing journey, records it and lists every failure; the
   failures lead the apps lane.
6. **Better ideas land as code.** A change of approach lands as code that
   deletes the old path in the same pull request. Docs are generated where
   possible. Only the maintainer opens decision records.
