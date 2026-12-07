# 0078 Reference additions use open metadata providers

**Decided** 2026-12-06 by the maintainer.

## The decision

**Online actions** gates adding references. Each provider also has its own switch, off
until switched on ([0008](0008-offline-by-default.md)). DOI resolution uses Crossref or
DataCite through doi.org. PubMed uses NCBI, arXiv uses its Atom API or
DataCite, and ISBN lookup uses Open Library with a Crossref fallback. A
publisher link is reduced to its DOI on the device. The existing link
checks and Wayback actions keep their scope.

For a web lookup, fetch the submitted public URL and, for a supported media
provider, its fixed oEmbed endpoint. Read Highwire, Dublin Core, OpenGraph and
schema.org metadata on the device. Ignore redirects, asset links, embedded HTML
and any endpoint advertised by the page. Parse printed legal citations locally.

Send only the text submitted for title or free-text lookup to OpenAlex. Use
its anonymous API without an account or an email address. The former
polite pool has been retired. A free PDF link comes from OpenAlex's open
access location and opens only when selected. Imports and PDF extraction
run locally. A PDF lookup sends only its recognized identifier.

Review the destination and fields before saving. Ibis appends to the selected
BibTeX file or uses Zotero's local Connector to save the item and attach a
dropped PDF. Zotero 10's Local API can move the unchanged addition to Trash
after Zotero authorizes Undo. Ibis does not edit Zotero's database.

[OpenAlex authentication](https://help.openalex.org/api/authentication/) ·
[OpenAlex deprecations](https://help.openalex.org/api/deprecations/) ·
[Zotero Local API](https://www.zotero.org/support/dev/web_api/v3/local_api)
