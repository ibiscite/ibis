# Citation features and editor protocol

The [native cutover ledger](native-parity.md) tracks which outcomes each
native app provides. This page explains the citation syntax and editor protocol.
See the [compatibility guide](compatibility.md) for writing-app limits.

## Finding references

The picker, CLI and MCP accept unhyphenated, syllable-by-syllable readings of
Hangul author names, such as `namu hana` for 나무 하나, and the usual Latin
spelling of Greek author names, such as `papadopoulos` for Παπαδόπουλος. The
reading is used for search. Chinese names have no Pinyin reading yet.
For a personal spelling, search the author name as it appears in the
reference. [Unicode Hangul syllables](https://www.unicode.org/versions/Unicode16.0.0/core-spec/chapter-3/)
and [Korean romanisation](https://www.korean.go.kr/front_eng/roman/roman_01.do)
describe the syllable structure and spellings.

The picker, CLI `search --shorthand` and MCP read a leading signal (`see`,
`cf.`) and trailing locators: `p. 34`, `pp. 45-48`, `ch. 3`, or
`note "the epigraph"`. All 29 CSL locator terms are recognised. Short labels
need a separator (`p 15` or `p.15`); `p15` remains search text.
Audio and video searches can end with a timestamp such as `12:34` or
`1:02:03`. A title that matches the whole search keeps its numbers.

## Shaping one citation

Type a locator label in Page to choose another locator type. Empty or incomplete
locators are refused. Engine requests also support styled affixes.

Each output lists its supported forms through `ibis outputs`; unsupported
combinations are refused or report field losses. For example, Pandoc narrative
requires one reference. CSL narrative has style and creator-list restrictions.
Mixed forms are supported only where the output can represent them.
A timestamp must appear in the citation. Ibis asks for a different format if
the selected one would drop it.

Cited Since Opening builds a bibliography from the references you delivered.
For document-wide numbering, disambiguation and live citation fields, see
[writing-app limits](compatibility.md#writing-apps).

Contract evidence lives in `citation.rs`, `syntax_rules.rs`, `key_syntaxes.rs`
and the formatted fixtures. Picker/engine agreement is checked in desktop
`ibis-engine/tests/citations.rs`; CLI flags in `cite_options.rs`; MCP in its
citation tool tests.

## Better BibTeX Cite as You Write

The optional endpoint listens on `127.0.0.1:23124`. Settings shows an address
with a token. Missing/wrong tokens, browser headers and other host names are
refused. It is off by default. See [editor setup](compatibility.md#editors-cite-as-you-write).

| Request | Behaviour |
| --- | --- |
| `probe` | `ready` when an Ibis library is selected, otherwise `No`. The picker stays closed. |
| Citation request | Opens the picker in the requested output; returns the chosen citation. Hiding/cancelling or a disconnected editor ends the request. |
| `biblatex` | `command`: `autocite` (default), `parencite`, `textcite`, `cite`. |
| `natbib`, `latex`, `cite`, `citep`, `citet` | Natbib/LaTeX command handling. |
| `pandoc` | `brackets` controls brackets where fields do not require them. |
| `typst`, `mmd`, `asciidoctor-bibtex`, `jupyter`, `scannable-cite` | Corresponding engine syntax; AsciiDoc locators are pages only; scan markers require Zotero items. |
| `formatted-citation`, `formatted-bibliography` | Uses the style chosen in Ibis Settings or a supported style named by `csl`. |
| `json` | CAYW pick shape without Zotero item IDs. |
| `clipboard` | Also copies the result. |

The picker offers locators, prefixes and suffixes. The request fixes the
format and form. Ibis searches its configured library and refuses
`document` and `bibliography` paths. Unknown or unsupported options,
including `selected`, `translate`, `eta` and label overrides, are refused.
`minimize`, `select`, `texstudio` and `application` are accepted without effect.

`cayw.rs` checks request parsing and syntax, and `cayw_clients.rs` replays
recorded client requests. The daemon tests drive the loopback listener and
picker turns for delivery, cancellation and an occupied port. Interactive
editor coverage remains narrower than the protocol.
