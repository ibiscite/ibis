# Test fixtures

`formatted/citation-review.bib` is an invented book used by the CLI citation
review regressions: mixed MyST forms, ambiguous Org suffixes, literal styled
dollar sequences and contradictory narrative author suppression.

Synthetic inputs that reproduce real-world problems. Inspired by FFmpeg's FATE suite: every bug fix adds the smallest fixture that reproduces it, so the same problem can never return unnoticed.

Rules:

- **Synthetic only.** Never add records from a real library, real people's private data, or copyrighted abstracts. Invent names, titles and identifiers (use `10.0000/...` DOIs and `example.org` URLs).
- **One quirk per record** where possible, with a comment saying what it exercises.
- **Snapshots are the expected result.** `crates/ibis-sources/tests/fixtures.rs` loads each file and compares against `crates/ibis-sources/tests/snapshots/`. Review snapshot changes like code.

After reviewing an intentional engine contract change, regenerate
`engine-contract.schema.json` with every other derived file.
CI runs `--check`. `ibis schema` prints the command line’s schema.

```sh
node scripts/gen.mjs
```

Review the command, reply and AI tool changes printed by `command_record`.
To accept them on Linux with `pdftoppm`, update only `crates/ibis-cli/tests/commands.json`.

```sh
IBIS_BLESS=1 scripts/dev.sh check tests -E 'test(=proposals::commands::command_record)'
```

| Folder | Contents |
| --- | --- |
| `bibtex/` | `.bib` files: real-world quirks, damaged files, empty file |
| `matrix/` | Invented Word and search fixtures: BibTeX with `@string`, crossref and missing fields, and a BibDesk save |
| `ris/`, `csv/` | RIS exports and the CSV template: a good file, damaged records with known lines, an empty file, a header missing `title` |
| `zotero/quick-copy/` | Zotero's own Quick Copy output for every invented mapping item in each curated style, and each style's listed differences from Ibis; see its README |
| `latex/` | What LaTeX, biblatex and Biber say about Ibis's BibTeX for every invented mapping item, in two styles; see its README |
| `reference-set/` | An invented reference set in the canonical layout, read back by Ibis unchanged; see its README |
| `shared-sources/` | One invented library in every source format, with shared expected results for integration tests |
| `shell-wire/` | Hand-written shell turns, the shell and engine frames in wire order: the refusals and the held delivery (grant, acknowledgement, next turn) the native shells rely on. Engine frames name only the members that matter; a `$name` string is an alias bound where it first appears, within that file only, so a ticket stays the engine's own. `crates/ibis-cli/tests/daemon.rs` replays each on a private engine. The full transcript of every shell method is captured into `target/shell-replies` on each run and never committed |
| `zotero/` | Synthetic Zotero local-API item envelopes (`key`, `links`, `data`, `csljson`); [synthetic Zotero 10 databases](../crates/ibis-sources/fixtures/zotero/closed/) cover closed libraries |

For source integration tests, load the [Clockwork Shore fixtures](shared-sources/README.md)
through the source under test. Compare by the shared IDs in
[expected.json](shared-sources/expected.json), applying the source's field
overrides and checking its skips. Keep parser and transport regressions in
their dedicated fixtures.

`locators.json` is the trailing-locator fixture set for `ibis_core::locator`,
which reads all 29 CSL locator types, non-Latin text and literal ambiguous or
time inputs. The CLI and picker both use this canonical interpretation.

`bibtex/oversized-range-year.bib` preserves the minimized synthetic fuzz input
from #111. The robustness tests also exercise invalid zero months in uncertain
dates: malformed dates produce field warnings without discarding the reference.

`bibtex/malformed-date-parts.bib` contains separate year/month/day inputs
from #113: zero months, an oversized day embedded in a month field, and a
non-Latin numeric month. Unsafe parts produce field warnings and retain
a valid year rather than discarding the whole reference.

`bibtex/deep-commands.bib` has 4,000 nested emphasis commands in one synthetic
title, plus safe sibling fields and a second reference. Source and CLI tests
check that loading on a 2 MiB stack omits the title with a warning and retains
the other data; dedicated tests also cover the 256-level accepted boundary.

`bibtex/unbalanced-values.bib` covers #128 with quoted and braced values in
both entry delimiters, safe sibling fields and neighboring references.
Value-structure tests verify explicit warnings, omission of unsafe fields,
literal escaped braces, and CSL export without invented author/date metadata.

`bibtex/fuzz-signed-year.bib` is the exact 25-byte synthetic reproducer from
#155. Date-guard tests require its reference to survive with field warnings
instead of a caught parser panic, in both debug and release builds.

`zotero/attachments.json` (#573) holds one parent item per attachment case:
a stored PDF, a saved web page (`text/html`), an XHTML page, a linked URL
only (Zotero reports no best attachment), an EPUB, a parent without children,
a PDF with MIME parameters and odd case, and a child attachment item. Each
`_fixture` field says what the item exercises. `zotero/attachments-hostile.json`
has malformed `links` values (numbers, arrays, oversized or empty MIME types,
links as text) and sentinel private values (href, key, title, path, URL,
size) that must never reach public data. `crates/ibis-sources/tests/zotero_rules.rs`
checks parent records, best-attachment classification and withheld attachment
details on the canonical source path, including the 256-byte MIME boundary.
