# 0079 Work with established tools, and never change them

**Decided** 2026-12-08 by the maintainer, after asking whether Ibis should
install Better BibTeX and set up its automatic export. It builds on
[0059](0059-works-with-nothing-better-with-more.md),
[0067](0067-whatever-people-have.md),
[0070](0070-native-feel-with-power.md) and
[0072](0072-standards-and-reliability-first.md) and changes none of them.

## The decision

1. **Ibis guides, and does not install or configure other apps.** Ibis does
   not install plugins into Zotero or any other app, and does not change
   their settings, even with the person's confirmation. It detects what is
   present, explains the next step in the other app, links to that app's own
   instructions, and checks the result. Better BibTeX's automatic export is
   the first case: when a Zotero user wants a `.bib` that stays current,
   Ibis says whether Better BibTeX is installed, shows how to turn on
   **Keep updated**, and reads the file once it exists.
2. **One writer for each file.** A `.bib` is written either by Ibis or by
   another tool, never both. Ibis does not append to, fix or export over a
   file that Better BibTeX or another manager keeps, and says which tool
   owns it.
3. **Compatible only where tested.** Ibis serves another tool's protocol,
   such as Better BibTeX's Cite as You Write, as far as real clients use it.
   It adds a method only when a named client needs it and a test of that
   client passes. The compatibility guide lists what was tested, not what
   should work.
4. **Established, not obscure.** A tool, plugin or format earns direct
   support when many people use it, it is maintained, and it has a
   documented interface or file format. Others come in through exports Ibis
   already reads or through a [source adapter](../source-adapters.md).
5. **Everyone, LaTeX first.** Ibis serves anyone who cites, with no workflow
   held back. Testing goes deepest first for LaTeX writers, with or without
   Zotero, then for Word. Markdown, Quarto, Typst, medicine and biology,
   journalism and other non-academic writing follow, and keep being tested.
6. **Notion takes formatted paste.** Citing from inside Notion may be
   explored later.

## Testing an integration

Each integration is tested with invented data in the real app on the
maintainer's machines, and on Windows and Linux when they are available
([0075](0075-solo-project.md)). It covers the other tool present, missing,
outdated, closed and refusing access; a wrong address or token; a large
library; names in other scripts; clashing keys; and a file changed by
another program while Ibis reads it.

## Why

Installing or configuring another app makes Ibis responsible for that app's
updates and failures. Better BibTeX has no call to remove an automatic export
it was asked to create, so a change made for the person could not be undone
from Ibis. Two tools writing one `.bib` lose each other's entries.

[Better BibTeX installation](https://retorque.re/zotero-better-bibtex/installation/) ·
[Better BibTeX JSON-RPC](https://retorque.re/zotero-better-bibtex/exporting/json-rpc/)
