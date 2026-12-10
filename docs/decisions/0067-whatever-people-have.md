# 0067 Ibis uses whatever people have, and needs nothing

**Decided** 2026-11-28 by the maintainer, answering direction questions while
the native apps were planned ([0066](0066-native-shells-use-system-parts.md)).
It builds on [0056](0056-open-layer-for-research-material.md) and changes none of
its limits.

## The decision

1. **Nothing is required; everything present is used fully.** Ibis works on
   its own, with nothing else installed: a `.bib`, CSL JSON, RIS or CSV file
   or a folder of PDFs is a complete setup, and Ibis can add to it. With Zotero,
   Better BibTeX or another manager present, Ibis takes full advantage of it
   (live library, collections, exact selection, its document fields) without
   asking the person to change how they work. Each adapter declares what its
   manager can do, and the app offers only that. Ibis is still not a reference
   manager or a sync service (ROADMAP › Do not build).
2. **Editable Word citations for every library** (the maintainer, 2026-11-29).
   Word 1.0 supports editing citations and refreshing the bibliography with a
   Zotero or BibTeX library. Qualify an Ibis Word client over the shared
   citation engine using Word's supported document controls. Keep each
   citation occurrence, its locator and the reference fields needed by a
   coauthor in the document, and preserve existing Zotero fields. Verify the
   same edit and refresh round trip with Zotero and with only a BibTeX file.
   This replaces the earlier Word delivery limit in the roadmap. The direct
   Google Docs path qualifies independently.
   [Editable Word citations](https://github.com/ibiscite/ibis/issues/2213).
3. **AI is optional, with full freedom for those who want it.** Everything the
   app does is available through the CLI and MCP for agents and power users
   ([0055](0055-agent-layers-full-text-writes-remote.md)). Someone who wants no
   AI sees none of it: no prompts, panels or network use in the default flow.
4. **References live in people's own files**, offline and private. There is
   no Ibis sync service or account; files sync however the person already
   syncs them.
5. **Coauthors get both routes.** A document carries the references it cites
   (a `.bib` beside a LaTeX file, the data inside a Word or ODT file), so
   whoever opens it can keep citing. A team can also point Ibis at one shared
   reference file in a folder it already syncs (Dropbox, iCloud Drive, Git).
   The Word round trip checks that a coauthor can reopen a document, change
   one locator, and update a single bibliography on another machine.
6. **Plugins are small programs over the CLI and MCP**, not an in-app plugin
   API or store ([0039](0039-extending-ibis-from-outside.md)).
7. **Settings are simple by default, with full depth for those who want it.**
   The design is still open: it goes to the maintainer as A/B mock-ups
   rather than a plain "Advanced" section.
8. **Updates are quiet and automatic**, with release notes one click away.
9. **Desktop first; a web version is planned after 1.0** for reading and
   citing, over the same engine. Nothing before 1.0 may block it.
10. **Word and LaTeX excellent first, then every other writing app on the
   same base** (the maintainer, 2026-11-28, choosing it over treating all
   apps equally from the start). Word and the LaTeX editors get every check
   and polish first. Google Docs, Pages, LibreOffice, Obsidian, Markdown and
   Typst editors follow on the same delivery and format paths, each with the
   best citation its document format can hold.
11. **The name is always Ibis**: the app on every system, the CLI and the
   brand. Working names such as "Ibis Native" are not used.

## Consequences

- First-run setup finds what is installed and starts from it; with nothing
  found, choosing or creating one file is the whole setup.
- Features that depend on a manager appear only when that manager is present,
  and say what they need instead of failing.
