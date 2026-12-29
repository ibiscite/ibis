# Reference set, version 1

A reference set is the records a document cites, written as one file that
co-authors, build tools and agents can share. It serves as the document's lock
file, its snapshot of the references, and the manifest of a share pack. This page is its contract:
what the file holds, how Ibis writes and reads it, and how a check compares a
library with it. Any tool may write or read a set by following it.

## The file

A set is a **CSL-JSON file**: a JSON array of CSL 1.0.2 items, UTF-8 without a
byte-order mark. Nothing else is in it: no wrapper object, no header and no
fields of Ibis's own. Pandoc, Quarto, citeproc-js, Zotero and Ibis read it as
it is. The usual name is `references.json`, next to the document.

```json
[
  {
    "id": "particle2026",
    "citation-key": "particle2026",
    "author": [
      {
        "dropping-particle": "de",
        "family": "Vries",
        "given": "Ada"
      }
    ],
    "issued": {
      "date-parts": [
        [
          2026
        ]
      ]
    },
    "publisher": "Synthetic Press",
    "title": "Invented <i>orchid</i> atlas",
    "type": "book"
  }
]
```

- **One record per work**, in the order the document first cites them; a set
  made from a selection keeps the selection's order.
- **`citation-key`** is the record's key: the library's own, or one Ibis
  minted for the project. Every record has one: Ibis refuses to write
  a record without a key (`missing-key`).
- **`id`** equals `citation-key`, because Pandoc and citeproc cite by `id`.
  A library's own ids (Zotero item URIs, a file's `id`) never leave.
- **Fields** are the share-safe fields Ibis exports anywhere, the same as
  `ibis cite KEY --format csl-json`: CSL variables only, with rich text in
  CSL's HTML-like markup. A set never holds notes, annotations, attachments or
  their paths, library or account ids, the `file` field, local or private
  links, or Extra-field text that is not a CSL variable.

## How Ibis writes one

`ibis cite KEY… --format csl-json` writes a set, and so does exporting what a
manuscript cites. Ibis writes the same bytes for the same records, so a set in
a repository changes only when a reference does:

- Two-space indentation, one field per line and `\n` line ends, as
  `serde_json`'s pretty printer writes them.
- In each record `id` first, then `citation-key`, then the other fields in
  code-point order of their names. Nested objects keep the same order; arrays
  keep theirs.
- Text is NFC. JSON escapes only what JSON requires.

## How Ibis reads one

A set is an ordinary CSL-JSON library file (`--file references.json`), read
under the same rules and bounds as any other: unknown fields warn and are
ignored, private and local links are removed, `file` is dropped unread. Two
records with one `citation-key` make that key unavailable: Ibis never guesses
between them.

## Giving a reference a project key

Use `ibis reference-set references.json --mint KEY` to save a library
reference under its existing key. For a reference without a library key,
pass `--id` with the item ID from `search --json`. Ibis mints a key for
this set alone. If the project has a `.bib`, pass it with `--bibliography`
to use its key style and reserve its keys. Ibis writes the key to the set.

Ibis keeps the pin on this computer and checks its record identity against
the library. An identity or key change is a finding. Use
`ibis reference-set references.json --forget OLD_KEY` to remove the old
entry, then save the reference again and update the manuscript. A forgotten
minted key stays reserved for this set.

## Checking against a set

A check reads a manuscript, looks up each key it cites in the person's
libraries, and compares those records with the set by key:
`ibis check MANUSCRIPT --set references.json`, or the `check` method with
`set` ([CLI](cli.md#checking-a-manuscript)).

| Finding | When |
| --- | --- |
| `not-in-set` | The manuscript cites a key the set does not hold. |
| `changed` | The library's record for the key differs from the set's. |
| `twice-in-set` | The set holds the key twice, as a merge can leave it. |
| `uncompared` | Ibis could not write the set's record to compare it. |
| `project-key-changed` | A minted key's pinned library record changed identity or acquired another key. |

Each is named once, at the key's first citation, beside what the manuscript
itself has wrong (a key no library holds, a damaged citation). A key the
library has renamed is compared under its current name. Any finding means the
check does not pass. The report offers `mint` for resolved keys missing from
the set and `forget` for old keys held by the set. The check leaves the set
as it was.

A record is **changed** when it differs after both sides pass through the
same writer of the running Ibis: the set's record is read and written again,
the library's record is written, and the two are compared without `id`. So a
newer Ibis that writes a field differently does not report every record as
changed, and the comparison needs no stored fingerprint.

### Datasets, protocols and other revised works

With Citation history on, the picker remembers the version, publication date
and DOI of a dataset, software, protocol or other versioned record when
you cite it in a known app. This needs a library key, a version or date,
a title and creators or a DOI. **Check Library** compares the most recent such citation
on this computer with the same library item. The comparison covers recent
citations across apps. Corrections and filling placeholders do not add to
history. It cannot tell which version a manuscript contains.

If the revision differs, leave it alone or choose **Save library version
as new set…**. Pick a new file. It contains just that one current reference.
Your document, earlier sets and citation history stay unchanged. A changed
key, title or creator list prevents the update. Clear Citation history to
remove the local record. Keep a reference set for a lasting record.

From the CLI, run `ibis reference-set revised.json --cited tides` with the
same library open. Review both versions, then repeat with `--confirm TOKEN`
using the token shown. The file must be new and the review still current.

A set keeps the version, date and DOI each record had when you saved it.
When the title and first author still match, Ibis can show those details
side by side if any of them change. A reused key or a value that contains
hidden characters or exceeds 200 characters can leave you with just the
change warning. In `--json`, look for `revision` on a `changed` or
`project-key-changed` finding. The `saved` and `current` records include
`version`, `issued` and `doi` when present. Ibis compares the two records. It doesn't look online for
other revisions or say which one is newer.

The check changes nothing. To keep the cited revision, leave the set as it is
and correct the library. To accept the library's record, run
`ibis reference-set references.json --forget KEY`, then `--mint KEY`. For a key
Ibis minted, follow [the steps above](#giving-a-reference-a-project-key).

In the Ibis window, Check Document offers **Compare with** a set saved in the
document's folder. It must have the document's name, as an export
does (`thesis.json` for `thesis.docx`), or be named `references.json`. Ibis
compares only when you choose it.

### Which protocol did a lab note cite?

For a note like `Washed twice [@wash].`, choose **Compare with lab.json**
in Check Document if that’s the set you saved for `lab.md`. Under Citations,
each mention shows what that file recorded for `wash`, even if the library
lost the entry or reused the key. In a group, each key has its own line.
From the command line, run `ibis check lab.md --set lab.json --citation wash`.

Choose the set that belongs to the note. Ibis can’t establish the history
of a file that was replaced. The key written in the note must match both
`citation-key` and `id` in exactly one saved record. A renamed key, a similar
title or a live Office field’s generated label cannot supply that match.
Missing details stay missing. A date or DOI alone may cover several versions.

## Checking quotations

A check can also look up each quotation that ends just before a citation,
such as `"the lanterns guide every ship" [@vale2024, p. 11]` or
``` ``…''~\cite[p.~11]{vale2024} ```, in the text of the cited reference's
attachments. The comparison is exact and repeatable: case,
line breaks, typographic quotes, apostrophes and dashes, and a word
hyphenated at a line break do not count, and an ellipsis stands for words
left out. If that comparison fails, Ibis can point to similar wording for
review. The quotation still fails the check. To compare the original with
a new edition, put it in double quotation marks in Reader’s Find.

| Finding | When |
| --- | --- |
| `quote-similar` | Only approximate wording was found. Check the passage before changing the citation. |
| `quote-not-found` | Ibis checked every attachment and found no match. |
| `quote-on-other-page` | The words are there, but not on the cited page; the finding lists the pages they are on. |
| `quote-page-differs` | Attached editions disagree about the cited page or the range to cite. The finding lists each file’s pages. |
| `quote-page-range` | The single page cited holds one end of the quotation. Ibis suggests the full printed range. This alone leaves the check passing. |
| `quote-beginning` | Ibis found the opening words near a page break but could not confirm the whole passage. |
| `quote-unclear` | A citation in a note could be for the quotation before the note’s number or for another one in the note, so its page wasn’t checked. |
| `quote-page-unknown` | The words are there, but one or both printed page labels are unknown. Ibis lists any label it could verify. |
| `quote-unchecked` | Ibis could not confirm the quotation because a file or page was unread, or there was no text to check. Known gaps are given as PDF page numbers. |

Every check, with or without the lookup, also names a quotation cited with
no page or other locator as `quote-without-locator`, because the common
styles ask for one.

A citation of several references passes when one of them holds the words on
its cited pages, from the first word through the last. Each attached edition
with known labels must agree. A range such as `A-3–A-4` uses the PDF's
printed labels. Only unread pages are counted from the start of the file.
A cited `12f` holds pages 12 and 13, `12ff` page 12
on, `12a` page 12, and `i-iii` the Roman pages between; Roman and Arabic
pages are never mixed. In Typst, the page is the supplement of a one-key
citation, `@key[p. 12]` or `#cite(<key>, supplement: [p. 12])`.

## Co-authors on different managers

The set is committed with the document. Each co-author checks the document
against it from their own library (Zotero, a `.bib`, EndNote, CSL-JSON):

- A co-author whose library lacks a work can open the set itself as a library
  and cite from it, so nobody needs the same manager.
- Keys are the shared names. A key minted by one co-author's project travels
  in the set; Ibis never renames a key and never infers a rename from matching
  titles or identifiers.
- Two co-authors who changed the same record produce a JSON merge conflict
  inside one record, or, if both versions survive a merge, `twice-in-set`.

## What a set does not lock

Formatting inputs. A Markdown, LaTeX or Typst build names its own style file,
so the set locks records only.

## Versions

This is version 1. A set carries no version number while it has no fields of
Ibis's own. A later version that needs one adds it under CSL's `custom`
object of each record, which other CSL-JSON readers ignore, so a version-1
reader still reads it as plain CSL-JSON.

[`fixtures/reference-set/`](../fixtures/reference-set/README.md) holds a set
written by these rules, and a test that Ibis writes it byte for byte.
