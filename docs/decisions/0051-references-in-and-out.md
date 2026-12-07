# 0051 References in and out

Decided by the maintainer on 2026-11-13, after a design study of Zotero, JabRef,
BibDesk, Paperpile, Bookends, citation.js and the doi.org, Crossref and OpenAlex
services. It is the first step of the wider aim in [the roadmap](../../ROADMAP.md).

## Lasting concepts, each with one owner

- **Identity across sources** (`ibis-core::contract`): every record says where
  it came from (a library, a lookup, or supplied by the caller). An identifier
  an open library already holds is never looked up.
- **Identifiers** (`ibis-core::identifier`): DOI, ISBN, arXiv, PMID and PMCID,
  read locally from pasted text. A URL is only a form an identifier arrives in.
- **Lookup** (`ibis-engine::lookup`): the only network client, under decision 0008.
- **Selection → format → destination**: the engine's output catalogue builds what
  is shared, always through the share-safe filter, so notes, private links and
  files never leave by accident; the front ends own the system's destinations.
- **Writes** (`ibis-engine::write`): agent proposals the person confirms in
  Ibis, applied to `.bib` files ([0055](0055-agent-layers-full-text-writes-remote.md)).
- **Workflows**: command-line pipes and saved recipes later reuse the same path.

## Order

1. **Share a selection** first, fully offline: copy DOI links or BibTeX, or save a
   `.bib` or CSL-JSON file. It brings a BibTeX writer built from CSL-JSON with
   Ibis's own escaping.
2. **Paste a DOI to cite** next, the first network feature, with an independent
   review before it merges.
3. **Add by identifier** last, through Zotero.

## Offline sharing

The first engine slice adds `bibtex` and `doi-links` to the output catalogue,
through the existing `cite --format`. All record exports, including CSL-JSON,
require `citable::CitableFields`: bibliographic note overrides survive as fields;
notes, attachments, device paths and private links do not. BibTeX is generated
from these fields with literal escaping, never reused from an imported file.
Missing or unsafe citation keys refuse that record. DOI links need no citation
key, preserve identifier spelling and URL-encode reserved characters; a missing
or unusable DOI is a named per-record refusal. The CLI prints usable records
with a findings exit status and names refusals on stderr. Repeated selections
export each record once. MCP continues to exclude record-sharing formats.
The shared public-URL constructor parses hosts before checking them, so numeric,
encoded and internationalized spellings cannot bypass local-address checks.
CSL-JSON preserves only plain source-id tokens (letters, digits, `_`, `-`);
other source ids use the citation key. Device paths after value delimiters stay
private too, as do paths of two or more segments after any other mark that opens a word or is a dash. BibTeX identifier fields are verbatim, with URL braces percent-encoded.
For articles, issue takes precedence over number; malformed structured dates
are omitted rather than exported as empty or partial dates.
Core decodes entities and normalizes inline text before privacy checks, keeping
literal text separate from supported rich-text tags. Writers and the formatter
consume that checked projection. CSL-JSON text is what CSL processors print:
only literal tags and ampersands that start a character reference are escaped.
Span attributes are checked and discarded. Approximate structured dates keep
their BibLaTeX EDTF `~` marker; the date model has no uncertainty flag.

## Writes

AI additions use Zotero 10's official local API for the library the person
chose, or append to a BibTeX library or an enabled project bibliography.
Ibis generates BibTeX citation keys, preserves existing entries, writes
atomically and keeps a backup. The engine confirms unverified additions and
offers Undo for new entries ([0055, amended 2026-12-06](0055-agent-layers-full-text-writes-remote.md)).

## Attachments

Sharing may include attached files only when the person ticks "Include
attachments" for that share; the default is metadata only. Attachments are
private files, so this option gets its own design and an independent review
before it ships.

The first design, from the pack of references the maintainer shaped in
[#1953](https://github.com/ibiscite/ibis/issues/1953) (2026-11-16): PDFs only,
off until asked; each one inside its library's folder or Zotero's storage,
never outside it whatever the attachment-text setting allows; opened by the
PDF reader's opener (a regular, resident local file, never a link, at most
256 MiB). Files refused during planning are left out and their references are
listed. If a planned PDF changes while the pack is being written, the write
fails before publication. Attached PDFs are copied as they are, including
anything inside them. The pack filters named home-directory paths from the
metadata used by both reading lists, BibTeX and filenames. The HTML and
Markdown lists use the selected citation style and the same public links.
BibTeX preserves valid citation keys exactly as stored. The answer reports
paths inside the pack.
Nothing that exists is replaced. The independent review still comes
before it ships.

The RIS file keeps references with reliable type mappings. Every citable
reference stays in the reading lists. The preview, result and reading lists
identify which references were omitted from RIS ([#2145](https://github.com/ibiscite/ibis/issues/2145),
2026-11-28).

## Agents and the command line

MCP exposes lookup while Online actions are enabled, and add-only library
tools while the requesting app may add. `ibis proposals` lists, shows and
declines AI addition requests. The desktop shell owns confirmation and
review actions. [Decision 0055](0055-agent-layers-full-text-writes-remote.md)
describes the policy.
