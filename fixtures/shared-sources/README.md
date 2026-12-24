# Clockwork Shore source fixtures

Twelve invented references for the source integration tests. The inputs use the
same order, from `SFIX222A` through `SFIX222L`. The last record shares the
first record's title and DOI, with the issue omitted and no attachment. Both
have distinct source identities. The trial is an invented registry report
with an `example.org` URL.

| Source | Input |
| --- | --- |
| Zotero, closed | [zotero.sqlite](zotero.sqlite), a minimal Zotero 10 reader database, with the PDF under `storage/SFIXPDF2/` |
| Zotero Web API | [Items](zotero-web.json), [collections](zotero-collections.json) and the [child response](zotero-children.json) for `SFIX222A` |
| JabRef / BibTeX | [jabref.bib](jabref.bib), including one static group |
| BibLaTeX | [biblatex.bib](biblatex.bib), using native BibLaTeX entry types |
| Mendeley | [mendeley.bib](mendeley.bib), a BibTeX export with a Mendeley-style file field |
| EndNote | [endnote.xml](endnote.xml), with record numbers 1–12 and the shared IDs in Label |
| RIS | [library.ris](library.ris), with the shared IDs in `ID` |
| CSV | [library.csv](library.csv), with the shared IDs assigned by row order because the Ibis CSV template has no ID column |
| CSL JSON | [references.json](references.json), using the reference-set layout |

[messy.bib](messy.bib) is the same library after a year of co-authors: repeated
keys, two entries with one DOI, half-written entries, a preprint and its article,
odd names, hand edits and missing PDFs. Add a new kind of mess there, with
"Clockwork" in the title and "messy" in the key. `scripts/dev.sh library COUNT`
repeats it, with new words, in every large library it writes.

The SQLite file uses the existing [closed-reader schema](../../crates/ibis-sources/fixtures/zotero/closed/schema.sql).
To reproduce it in a fresh test directory, execute the `CREATE TABLE` portion
of that schema (everything before the first `INSERT`), then
[zotero.sql](zotero.sql), using Python's `sqlite3.executescript` or the SQLite
CLI. Copy the `storage` directory alongside the database when testing attachment
access. Use an isolated test profile and cache. For Web API tests, derive the
`items/top?format=versions` reply from the items' `key` and `version` fields and
give the item and collection responses to a fake transport.

## Expected results

[expected.json](expected.json) lists the shared IDs in input order. For each
item, start with `csl` and apply the source's `overrides`. A null CSL override
removes the field. A `skip` replaces the record with the specified diagnostic.
Compare bibliographic fields apart from CSL `id` and `citation-key`, then
check those fields and the item's key against the source rules. In those
rules, `{id}` is the shared ID, `{32 hex}` and `{64 hex}` describe generated
digests, and null means absent. Match the RIS, CSV and EndNote records by
their projected fields. For the shared-DOI pair, the issue distinguishes the
two rows. The EndNote expectations apply to the file reader and the adapter's
XML export route.

Check collections and attachments separately from bibliographic records. The
Zotero web child payload can be used in an endpoint stub. The web library
read exposes the PDF's parent record and offers no local PDF access.

## Migration report

**I1, file and manager sources.** Use the shared JabRef and Mendeley inputs
for discovery, reads and PDF links in the engine's `settings/native.rs`,
`service/share.rs` and `tests/file_sources.rs` tests. Use the shared EndNote XML
for the common chooser and adapter reads, shared RIS and CSV in the source and
CLI file tests, and `references.json` for the file module's CSL JSON read test.

- Retire `bibtex/mendeley.bib` once the settings and PDF tests use the shared
  copy. Keep `bibtex/jabref.bib` until the nested-group assertion has a
  dedicated fixture, and `endnote/library.xml` until the styled-title assertion
  has one.
- Keep `endnote/{invented.xml,expected.json,readings.xml}` for the live trial,
  rereads, name roles and transliteration. Keep `ris/library.ris` for article
  numbers and date ranges and `csv/library.csv` for quoted and multiline
  cells. Keep `reference-set/references.json` for byte-for-byte CLI re-export.

**I2, Zotero.** Use the shared items and collections for the common loading
assertions in the source crate's `zotero_source.rs` and `zotero_web.rs`, and the
engine's `tests/zotero_sources.rs`. Reuse the API data in the local stub and
load the shared SQLite file on the closed path. Keep the old closed seeds for
personal/group keys, trash, notes, schema and storage behavior. Keep
`zotero/attachments*.json` for MIME and privacy cases, and the mapping,
Word and Quick Copy fixtures for their mapping and formatting assertions.

**I3, catalogues.** Build successful lookup replies in
`ibis-engine/src/online/tests.rs` and its provider-specific tests from
applicable rows here. Use the article and dataset for DOI lookups, the article
for PubMed and OpenAlex, the book for Open Library and Wikidata, the preprint
for arXiv, the web page for website metadata and the case for legal parsing.
Keep provider-specific identifiers in those stubs. Retain policy, fallback,
malformed-response and service-specific metadata cases.

No fixture was safe to retire in SFIX. The only byte-identical pair in the survey
was `bibtex/empty.bib` and `ris/empty.ris`. Each exercises its own reader. The
old RIS and CSV libraries repeat the same journal article, and the EndNote
chooser book repeats the title of a fuller adapter record. Existing tests still
read those files. The `cases/` JSON files are discovered by directory and
exercise citation contracts. Their repeated library seeds and companion Natbib
examples serve those cases. The checked-in BibTeX reproducers
`deep-commands.bib`, `fuzz-signed-year.bib`, `malformed-date-parts.bib` and
`oversized-range-year.bib` had no checked-in file reader in the survey. They
remain documented regression inputs outside the scope of the shared library.
