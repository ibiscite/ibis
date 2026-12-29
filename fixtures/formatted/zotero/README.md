# Zotero formatting goldens

All data is invented. `expected.json` holds four Zotero items (the
`formatted-*` cases of `fixtures/zotero/mapping/generate.mjs`: the records of
`../source-files` as Zotero stores them) and their expected text, HTML and RTF
for the five bundled styles, citation and bibliography.

The expectations never pass through Ibis's Rust code. `generate.mjs` takes
Zotero's own CSL for each item (pinned `itemToCSLJSON`, from the mapping
corpus) and formats it with the pinned citeproc-js through
`crates/ibis-csl/tests/node-oracle.mjs`, under the same settings as
`../source-files` (locale `en-US`, items in order, no affixes, IEEE as its
reference entry). Regenerate or verify from the repository root:

```sh
node fixtures/zotero/mapping/generate.mjs --check
node fixtures/formatted/zotero/generate.mjs
node fixtures/formatted/zotero/generate.mjs --check
```

Unlike the `.bib` record, Zotero keeps `de Vries` as one family name, so
citeproc reads `de` as a non-dropping particle: `de Vries, A.` in APA.

`crates/ibis-engine/tests/citation_correctness.rs` maps the items with Ibis's
Zotero mapper and formats all ten cases through the engine; the text, HTML and
RTF must equal these bytes. A test in
`crates/ibis-sources/src/zotero_source.rs` writes the items into a synthetic
Zotero 10 database and checks that the closed reader publishes exactly the
records the local API gives; it runs only in disposable macOS CI, like the
other actual closed-reader test.
