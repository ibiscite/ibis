# Command line reference

`ibis` searches libraries and prepares citations without the desktop app.

`ibis search` and MCP search wait up to five seconds for PDF text. The daemon
keeps reading after it answers, so a later search can find more. Without the
daemon, reading stops when the process exits. MCP searches PDF text only in
libraries and locations you have allowed. When file reading is off for an
AI app, search explains which PDFs it skips. The `switched-off` entry
in `unread` omits `count`. Other reasons and personal searches keep their
counts. To include those PDFs, choose **Remember** for the app and library
in **Settings › AI Apps › Read files**. In MCP search, `more_matches` tells
you whether more references matched than the answer shows. A search can be
incomplete because a PDF is still being read even if all known matches fit.

When you remember the gist of a passage, try `ibis search` with a sentence.
**Closest passages** shows suggestions from indexed PDFs after the search results.
“Similar, not exact” means you should read the PDF before citing it.
“Near page 12” points to the twelfth page in the file. The printed page may differ.

In JSON and MCP search results, `closest_passages` is separate from `hits`.
Each suggestion has `exact: false` and a `near_page` number, or `null` when
the index has no page breaks. Never use `near_page` as a citation locator.
A suggestion alone establishes neither the source nor the page for a claim.
Closest passages skips scripts that usually have no spaces between words, such as Chinese, Japanese and Thai.

`ibis --help` and `ibis COMMAND --help` describe the installed version.

## Templates, identifiers and saved links

```sh
ibis cite atlas-study --file fixtures/bookmarks/invented-references.json --format markdown-link
ibis cite atlas-study --file fixtures/bookmarks/invented-references.json --format wikipedia
ibis search 'RFC 999999' --file fixtures/bookmarks/invented-references.json
ibis search aurora --source bookmarks=fixtures/bookmarks/invented.html
```

`ibis outputs` also lists `url` and `developer`. For Wikipedia, `wikipedia`
writes a CS1 template (`{{cite journal}}`, `{{cite book}}`, `{{cite news}}` and
the rest) with each author as `|last1=` and `|first1=`; `wikipedia-ref` wraps
it in a named `<ref>` to reuse with `<ref name="…" />`; and `wikipedia-sfn`
writes a short footnote such as `{{sfn|García|2021|p=12}}`, with the cited
page, for articles that keep their full citations in a bibliography.

Choose **Wikipedia Cite Q** in the picker or use `--format wikipedia-cite-q`
to write `{{Cite Q|Q999900001}}` for a reference with a known Wikidata item.
Wikidata lookups keep the resolved item ID even when the work has its own
website. In CSL-JSON, supply it as `"wikidata": "Q999900001"`. Ibis saves it
as `wikidata = {Q999900001}` in BibTeX or BibLaTeX and as a single
`Wikidata: Q999900001` line in Zotero’s Extra field. A chapter needs its own ID.

Cite Q works offline. It never takes an ID from a citation key, URL or note.
If the library already has the work, Ibis uses that record without changing it.
For a missing, malformed or ambiguous ID, use `wikipedia` or correct the ID
in the library.

In search, paste a DOI, PMID,
PMCID, arXiv ID, ISBN, RFC number, US/EP/WO patent number or public URL. Ibis
finds matching records in the library and prints public links for unmatched
identifiers without contacting the resolver. JSON includes these in
`data.list.public_links`. For public HTTP(S) bookmarks, Ibis keeps the date added and the folder
path as a tag, such as `--tag 'Fieldwork / Observatories'`.

To add a format, place a UTF-8 file such as `short-reference.txt` in the
`templates/` subfolder of the [Ibis config folder](source-adapters.md#finding-an-adapter)
and restart Ibis. The filename stem is the format id. Use a lowercase letter
followed by lowercase letters, digits or hyphens, up to 32 characters.
Built-in format ids are reserved.

```text
name: Short reference
escape: plain
require: title

${title}${?year} (${year})${/}${?link} <${link}>${/}
```

After the blank line, `${field}` inserts a CSL field, `${?field}…${/}`
includes text when the field has a value, and `${?type=book}…${:}…${/}`
chooses between two branches. `year` comes from `issued`, and `link` picks
the DOI resolver or public URL. `${#author}…${/}` repeats for each name of
a name list (`${#author:4}` for the first four), with `${n}` counting from 1,
`${family}`, `${given}`, `${literal}` for an organization and `${name}` for the
whole name. `${locator-p}`, `${locator-pp}` and `${locator-loc}` give the cited
page, page range or other place. Optional `require` lists fields that every
rendered record must have. Choose `plain`, `markdown`, `html`, `wikitext`
or `latex` escaping for inserted fields. Malformed files are skipped.

### Copy the highlighted reference

Save the example above as `templates/selection.txt` in the
[Ibis config folder](source-adapters.md#finding-an-adapter) and restart Ibis.
Highlight a paper in the picker and open its menu. Choose **Copy › Copy as
Short reference**. Change the `name` line to name your action and the text
after the blank line to choose what it copies.

Ibis copies plain text from that paper alone, even with several papers in
the citation. It leaves out citation details such as page numbers and keeps
your draft and format unchanged. The template runs locally, executes no
commands and never pastes. If a required field is missing or the result
is blank, the clipboard stays as it was. Remove the file and restart Ibis
to remove the action. A malformed file adds no action.

Try the same template from the command line with the sample library.

```sh
ibis cite atlas-study --file fixtures/bookmarks/invented-references.json --format selection
```

## Preview a PDF

```sh
ibis preview fixture.pdf --page 17
ibis preview fixture.pdf --find "fig 1"
ibis preview atlas-study
```

The desktop app opens or focuses Preview. `--page` takes the printed label,
such as `17` or `iv`. A citation key or DOI uses the app’s selected library.

```sh
ibis preview --evidence rows.json --row 2
ibis preview --evidence rows.json --row 2 --file trials.bib
```

`--evidence` opens the passage behind a row of a saved
[evidence table](#ai-agents-mcp). The AI app that made the table need not be
running and gets nothing. Ibis reads the library and the PDF again and marks
the words on the row's `pdf_page`, the file's own page. It never uses
`cite_page`, the printed one, to find them. It refuses a row whose words occur
more than once on that page, and one whose PDF or library entry changed, even
if the words are still there. Give the `.bib` file with `--file` unless the
app has that library selected. The CLI reports `opened` once the desktop app
accepts the request. The Reader shows the match or explains why it refused the row.

## Install

The app includes the matching `ibis` command. Install a standalone copy
to use `ibis` from your terminal and run `ibis agents setup` for your AI apps.
See [AI agents](#ai-agents-mcp).

With Homebrew on Mac or Linux, `brew install ibiscite/tap/ibis` installs
0.3.13 until the next numbered release updates it. For the newest, download the CLI archive for your system from the
newest [Nightly](https://github.com/ibiscite/ibis/releases?q=nightly-&expanded=true)
and unpack it onto PATH. The [0.3.13 release](https://github.com/ibiscite/ibis/releases/tag/v0.3.13)
is the last with an archive for Intel Macs. From a checkout:
`cargo run -p ibis -- --help`.

With Nix, `nix profile add github:ibiscite/ibis#ibis` installs the CLI and
shell completions on Linux and Apple silicon Macs. See [Nix and NixOS](nix.md).

The standalone macOS CLI is unsigned; the bundled command follows the app's
signing. If a trusted standalone download is quarantined,
`xattr -d com.apple.quarantine ibis` removes that attribute.
Bash, zsh, fish and PowerShell completions and an fzf recipe are in the
[terminal kit](../crates/ibis-cli/README.md).

## Libraries

| Option | Reads |
| --- | --- |
| `--file PATH` | A [supported file](compatibility.md#library-files); repeat for several. |
| `--zotero` | Local personal library of Zotero 10 or newer, open or closed. |
| `--zotero-group ID` | A group library; repeat for several. |
| `--zotero-profile NAME` | A named closed profile when there are several. |
| `--source NAME[=LIBRARY]` | A library read by a [source adapter](source-adapters.md), such as `endnote=Invented.enl`; repeat for several. |
| `--app-libraries` | Libraries chosen in the desktop app. |

Library options before or after the command combine in order; duplicates are ignored. One-shot reads install no watches
and never change library files. Library IDs are opaque and repeatable on one
computer; [architecture](architecture.md#data-and-identity) explains identity.
Library commands save only the private identity key; explicit `settings` and
`projects` commands also write the settings you choose.

In `libraries --json`, each library lists the `capabilities` its reader
declares (`bibliographic-records`, key kinds, `attachment-text`, `proposals`, `original-entries`)
and a `revision` that changes whenever its published content may have changed.
A tool that mirrors a library compares `revision` and rereads only when it
differs. RIS and CSV files declare records only: they have no citation keys,
and neither do EndNote libraries. `ibis sources check` rereads the libraries
named with it and checks what every source promises; see
[source adapters](source-adapters.md#the-conformance-check). `ibis sources keep
--file FOLDER` keeps a folder of PDFs as a library in its `ibis-references.bib`
([compatibility](compatibility.md#a-folder-of-pdfs)). Open an EndNote XML export
with `--file` or choose it as a library in Ibis.

Without explicit libraries, `search`, `show`, `cite`, `libraries` and `call`
of the first three use the library chosen in the app. Without a choice they
read the one `.bib` in the current folder and say so. With several there, or
none, they exit with code 2 and say what to name. Commands leave the source
unchanged. Explicit libraries and a manuscript's own bibliography are read on
their own.

Missing, damaged, newer or unusable settings fail without backup fallback.
`serve` and `mcp` use app libraries only with `--app-libraries`.

## Commands

```sh
ibis search lantern --file refs.bib --limit 5
ibis cite vale2024lanterns --file refs.bib --style apa
ibis cite vale2024lanterns --locator "p. 12" fen2023clouds --omit-author --file refs.bib
ibis cite --request --file refs.bib < request.json
ibis outputs
ibis schema cite
```

Options after a key apply to that key. `--format` uses an ID from `outputs`;
`--style` selects any bundled CSL style. With neither, `cite` writes APA text, as the MCP
`cite` tool and the picker's first run do; ask for a key syntax with `--format pandoc`. Bibliography entries use
`--bibliography` with a style. With no command at a terminal, Ibis prints a
start guide; without a command in a pipe, it reports a usage error.

Styles that print abbreviated journal titles (Vancouver, AMA, NLM and many
others) use the journal's MEDLINE abbreviation when a reference has none of its
own, as Zotero does: "N Engl J Med" for The New England Journal of Medicine.
The list ships with Ibis (from the NLM Catalog), is found by ISSN or title, and
leaves out titles that name more than one journal. A reference's own
abbreviation always wins.

To cite a moment in a video or audio recording, give its key and a timestamp
such as “12:34” or “1:02:03”. Add the time after the title in
`search --shorthand` to find the recording and pick up its timestamp.
If the selected format cannot include the timestamp, the citation is refused.

For a recording with an HTTPS YouTube watch, youtu.be, YouTube embed or
Vimeo video link with a numeric ID, choose **Open at 12:34** in the
picker’s row menu. The time shown matches the citation. Vimeo links with
an extra path segment, such as an unlisted video hash, are unsupported.
Choose **Copy Link at 12:34** in the Copy submenu or use `show --at` to
share that moment. Ibis leaves out playlists, tracking parameters and private anchors.
**Copy Link** still copies the original link. Lists and ranges can still be cited.

```sh
ibis search "Coastal Field Film 12:34" --shorthand --file media.csl.json
ibis cite coastal-video --locator 12:34 --style apa --file media.csl.json
ibis show coastal-video --at 12:34 --file media.csl.json
```

For a public web page, give `show --text` a short, distinctive passage copied
from the page. The words are visible to anyone with the link. For a direct
PDF address ending in `.pdf`, give `show --page` the file page, counting the
first page as 1 even if it has no printed number.

```sh
ibis show lanterns --text "The keeper lit a brass lantern" --file sources.csl.json
ibis show tides --page 45 --file sources.csl.json
```

These commands use the reference’s HTTPS address without a query. Ibis
doesn’t fetch the page or check the match. Repeated words can lead to the
first match. A browser or viewer without support for the location may open
the source at the start.

The picker, CLI and MCP use the same query. Combine words and quoted phrases
with `a:` (author), `t:` (title), `j:` (journal or container), `k:` (key), or
`#tag`. Use `y:2021`, `y:2019..2021` (inclusive), or `y:>2018` for years,
or say them: `since 2015`, `last 5 years`.
`type:book|article` accepts either type. `in:"Field Work"` matches the name
or key of a collection. `lib:` searches library names or IDs. `has:pdf`,
`has:doi`, and `has:notes` check for those holdings. Put `-` before a filter
to exclude what it matches.

`sort:year` puts oldest first, `sort:-year` puts newest first, and
`sort:author` and `sort:title` sort alphabetically. `sort:added` puts most
recently added first. The default is relevance. Paste a DOI, URL, ISBN or
citation key to jump to its record. `--explain` prints the parsed query.
Unknown prefixes are reported and searched as words.

```sh
ibis search 'a:garcia t:"Amber Lantern" y:2019..2021 sort:-year' --file refs.bib --explain
ibis search '-a:smith type:article has:doi' --file refs.bib
```

Search Zotero by tag with `--tag` or by collection name or key with
`--collection`. Use either filter on its own or combine them with search
words. A key takes priority over a name. If more than one collection
matches, Ibis searches them all and shows each library and parent. Use
the `LIBRARY/KEY` in parentheses to pick one, even if two libraries share a key.
In JSON, use the `library` and `key` fields. A collection filter matches
references filed directly in that collection. The MCP `search` tool takes
the same filters as `tag` and `collection`.

```sh
ibis search --zotero --tag maps --collection Reading
ibis zotero-link --zotero atlas2026
ibis zotero-link --zotero atlas2026 --pdf --page 3
```

`zotero-link` prints a link you can open in Zotero. To choose among several
PDFs, pass `--attachment` with the Zotero attachment key. Count pages from the
start of the PDF when using `--page`.

For a reference without a citation key, pass `--id` with its
`item.object.data.id` from `ibis search --json`.

Local Zotero libraries require Zotero 10 or newer. After updating, open your library in
Zotero once. To search while Zotero is running, turn on **Allow other
applications** in Zotero’s Advanced settings. Better BibTeX is optional.

At a terminal, search aligns the **key**, dim author/year and title. Titles
end with `…` at the terminal width (80 columns if unavailable). Keys wider
than a third of the screen get their own line, with the details indented;
keys wider than the screen stay intact. This leaves useful title space
at both 80 and 120 columns. Lists of three or more authors use the first
author followed by “et al.”. An empty search suggests a shorter query.
`--width 60` overrides detected width for human terminal rows. Citation keys
and citation text are never shortened; only titles and author lists shrink.
`--color auto` (the default) styles only a terminal stream, when `NO_COLOR`
(including an empty value) is unset and `TERM` is not `dumb`. stdout and
stderr are detected separately. `--color never` disables colour;
`--color always` explicitly requests coloured human rows even through a pipe.
For example: `ibis search lantern --file refs.bib --width 60 --color never`.

By default, redirected or piped stdout keeps the original uncoloured, untruncated TSV
and plain summaries; `--json` keeps the engine's full results and
`source_health`. Source notes on search stderr report only failed refreshes, naming the
library and the local time of the retained read, for example:
`ibis: note: Zotero could not be refreshed; showing results from 2:14 PM`.
Entry warnings stay in `libraries` and the diagnostic counts in `doctor`.
`ibis doctor --report` prints the offline diagnostics report the Mac app copies
with Help › Copy Diagnostics, for the libraries and checks plain `doctor` reports:
the build, the same checks with the same codes and exit status, and each library by
kind with its status and counts, or the code for why it could not be read. It holds no titles, keys,
paths or document text, so it can be pasted into a bug report as it is;
`--json` gives the same report typed.
Terminal `libraries` groups actionable warnings under aligned library names,
shows the entry key (or title) and any known field, and lists the first 10
per library followed by `and N more; see --json`. Warning JSON adds an
optional `entry` display label and supplies known `field` names; existing
fields keep their meanings.

### Keys and more matches

`ibis search lantern --file refs.bib --keys` prints only citation keys, one
per line in rank order, including at a terminal. Keyless hits are skipped
and counted in one stderr note pointing to the same search with `--json`.
Keys that do not identify exactly one record across all open libraries are
also omitted, with an ambiguity count and the `--json`/`--id` route. A duplicate
beyond the requested search page still makes a bare key ambiguous.
An empty selection prints no bytes. `--keys` conflicts with `--json`;
both machine forms always omit decoration.
With `--shorthand`, a page or a signal typed around the words follows each key
after a tab, so it reaches `cite --keys-from`. Every hit gets it, so choose
the line you mean:

```sh
ibis search "see lantern 417" --shorthand --keys --file refs.bib | head -1 | ibis cite --keys-from - --file refs.bib
```

Search probes one extra candidate. When more matches exist, terminal stderr
says `note: showing the first 10 matches; see more with --limit 20` for the default limit of 10.
At the maximum of 1,000 it asks for more distinctive words instead.
`ibis search lantern --file refs.bib --limit 1 --json` includes
`"complete": false` if a second match exists, and true otherwise. This is
separate from `source_health`, has the same meaning in MCP, and changes no
exit code. Exact pasted key lists still return the whole selection.

Unknown keys give up to three close spelling suggestions from the same open
libraries, with bounded work. `ibis show vale2024lantern --file refs.bib`
might say `Did you mean 'vale2024lanterns'?` and
`Try: ibis show vale2024lanterns --file refs.bib`. Without a close key the
next command searches that library. JSON errors retain `code` and `reason`
and add `suggestions` (keys) and `next` (an argument array beginning with
`"ibis"`). `show`, `cite` and `entry` never substitute a suggested key.
The suggested `show KEY` must select one record in the whole open scope.
Otherwise `next` searches that key with `--json`; choose a result and use
`show --id ID_JSON` with the same library arguments.

### Citation keys from a list

```sh
ibis cite --keys-from keys.txt --file refs.bib --style apa
printf 'vale2024lanterns\n# another mention\nvale2024lanterns\n' | ibis cite --keys-from - --file refs.bib
```

`--keys-from FILE` reads UTF-8 keys, one per line. It trims surrounding
spaces and ignores blank lines and lines starting with `#`. After a key and a
tab a line can give the place to cite, as `--locator` takes it, and after
another tab the words before the citation: `vale2024lanterns`, tab, `p. 417`,
tab, `see`. Ibis refuses a missing key, an unreadable place or extra columns.
A shorthand such as `ch3` becomes `ch. 3` so the list can be read back.
If a key would become a comment, split into columns or lines, or a printed
page would change, `--keys` prints no list. Use `--json` to see the original.
`bib export` and `pack` read the same lines and use only the keys. Order and
duplicates are kept. `--keys-from -` explicitly reads stdin; when stdin is
a terminal, stderr says it is waiting for keys and to end with Ctrl-D.
Positional keys, `--request`, `--records` and per-key options conflict with
`--keys-from`. Input is at most 1 MiB and uses the existing citation item
limit; an unknown key or a refusal still withholds the whole citation.

<!-- Generated by node scripts/gen.mjs from the command line's own options. -->
### Every option

The options each command takes, as `ibis COMMAND --help` lists them.

Use `ibis call ACTION` with JSON arguments and `ibis schema ACTION` to inspect them. The MCP column shows the restricted tool for each action. `tools/list` gives the tools and inputs permitted in the current session.

| Action | MCP tool |
| --- | --- |
| `libraries` | `libraries` |
| `search` | `search` |
| `show` | `show` |
| `zotero-link` | — |
| `cite` | `cite` |
| `lookup` | `lookup` |
| `add` | — |
| `undo` | — |
| `retraction-check` | `retraction_check` |
| `dead-link-check` | `dead_link_check` |
| `carry` | — |
| `open-access` | `open_access` |
| `check-identifiers` | `check_identifiers` |
| `suggest-names` | `suggest_names` |
| `records` | `cite` |
| `project` | — |
| `bib` | `bib_check` |
| `authorities` | — |
| `trials` | — |
| `check` | `check` |
| `verify` | `verify` |
| `import-preview` | — |
| `format` | — |
| `correct-pages` | — |
| `reference-set` | — |
| `entry` | — |
| `attachments` | `attachments` |
| `read` | `read` |
| `find` | `find` |
| `index` | `index_pdfs` |
| `index-status` | — |
| `quote` | `quote` |
| `highlights` | `highlights` |
| `ability` | — |
| `page-image` | `page_image` |
| `pack` | — |
| `export-bib` | — |
| `fields` | — |
| `placement` | — |
| `clues` | — |
| `typed-citations` | — |
| `styles` | `styles` |
| `outputs` | — |

**Every command** also takes:

| Option | Does |
| --- | --- |
| `--json` | Print the versioned JSON envelope, including errors and findings |
| `--color WHEN` | Colour human output: auto, always or never; auto respects each terminal, NO_COLOR and TERM |
| `--width N` | Use N columns for human terminal output instead of the detected width |
| `--contract VERSION` | The JSON contract version your client expects; one this Ibis doesn’t speak is refused |
| `--zotero` | Read the personal library of Zotero 10 or newer on this computer, open or closed |
| `--app-libraries` | Use the libraries chosen in the Ibis app. Search, show, cite, libraries and doctor use them when no library is named. |
| `--file PATH` | Open a BibTeX, BibLaTeX, CSL-JSON, RIS, CSV or EndNote XML file, or a folder of PDFs Ibis has kept; repeat for several libraries |
| `--zotero-group GROUP_ID` | Read a local Zotero group library by its group ID; repeat for several |
| `--source NAME[=LIBRARY]` | Read a library through a source adapter, such as endnote=Invented.enl or endnote=export.xml; repeat for several |
| `--zotero-profile NAME` | Which Zotero profile to read while Zotero is closed, when there are several |
| `--zotero-web LIBRARY` | Read a zotero.org library, user/ID or group/ID, with the key `ibis zotero-web key` saved; repeat for several |
| `--shared-bib URL` | Read the copy of a shared .bib that `ibis shared-bib URL` fetched; never goes online |

**`ibis search`**: Find references

| Option | Does |
| --- | --- |
| `--explain` | Print how the query was parsed to stderr |
| `--keys` | Print only citation keys, one per line in rank order, with the page --shorthand read |
| `QUERY` | Words, quoted phrases, or filters such as a:, #tag, in:, y: and sort: |
| `--tag NAME` | Match a Zotero tag by name. |
| `--collection NAME_OR_KEY` | Match a Zotero collection by name, key, or library ID and key separated by a slash. |
| `--limit N` | Return at most N results, from 1 to 1000 |
| `--shorthand` | Read a signal before the words ("see") and a page after them ("417"), as the picker does |

**`ibis show`**: Show one reference

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |
| `--at TIME` | Print the recording link at one timestamp (12:34 or 1:02:03) |
| `--text WORDS` | Print a web page link containing these exact words from the page |
| `--page N` | Print a direct PDF link at the file’s own page, counting from 1 |
| `--question` | Print a question with shareable citation details for this work |

**`ibis cite`**: Write a citation

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys, in the order they appear in the citation |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin, each with the page after a tab if there is one; ignore blanks and # comments |
| `--request` | Read the whole request from stdin as JSON; see: ibis schema cite |
| `--records` | Cite every CSL-JSON record in the array on stdin, with no library; see: ibis schema records |
| `--format FORMAT` | Output to write: a key syntax, a template or a common style [default: apa]; list them with: ibis outputs |
| `--bibtex` | Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses |
| `--biblatex` | Write biblatex fields and Unicode for Biber, whatever the project uses |
| `--style STYLE_ID` | Format with any CSL style instead; list them with: ibis styles |
| `--project NAME` | Use this project's output and bibliography; list names with: ibis projects list |
| `--document PATH` | Use an explicit document's bibliography/csl front matter to select a project |
| `--strict` | Refuse citations with losses, refusals or source problems |
| `--for-app APP_ID` | Use the format Ibis uses for this app from its settings, a macOS bundle ID or Windows executable; --style or --format stands in for your usual format |
| `--bibliography` | Format bibliography entries, in --style or a style --format names |
| `--form FORM` | Citation form [default: normal] |
| `--keep-order` | Keep the keys in the order given where a style would sort them |
| `--locale LOCALE` | Language for --style output, such as de-DE; default the style's own. List them with: ibis styles --locales |
| `--locator LOCATOR` | Pinpoint the key before it, such as "p. 12", "12-14" or "section 7.1.5" |
| `--prefix TEXT` | Text before the key before it, such as "see" |
| `--suffix TEXT` | Text after the key before it |
| `--omit-author` | Leave out the author of the key before it |

**`ibis add`**: Preview a reference for BibTeX or Zotero, and save it after confirmation

| Option | Does |
| --- | --- |
| `REFERENCE` | What to look up and add: a DOI or another reference `ibis lookup` takes |
| `--choice ID` | Choose a record by its exact ID from an ibis lookup --json result on stdin |
| `--bib FILE` | Add the record to this BibTeX file |
| `--to-zotero` | Add the record to Zotero, My Library unless --library names another |
| `--library ID` | The Zotero library to add to, by its id in `ibis libraries` |
| `--pdf FILE` | Attach this local PDF to the new reference; a BibTeX file gets a copy beside it |
| `--confirm TOKEN` | Save the exact addition from an earlier preview |
| `--yes` | Save the addition without asking |

**`ibis carry`**: Bring along the papers a paragraph copied from another text cites, and settle keys that mean two papers

| Option | Does |
| --- | --- |
| `DOCUMENT` | The LaTeX, Markdown or Typst text the paragraph was pasted into |
| `--from FILE` | The text it was copied from |
| `--confirm TOKEN` | Write exactly what the preview with this token showed. |

**`ibis project`**: Check keys against one project's own `.bib`

| Option | Does |
| --- | --- |
| `BIB_FILE` | The project's own .bib file |
| `KEY…` | Citation keys, exactly as the document uses them |

**`ibis authorities`**: A brief's table of authorities: its cases, statutes, rules and other authorities, with the lines that cite them

| Option | Does |
| --- | --- |
| `BRIEF` | A brief in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed |
| `--to NEW_DOCX` | Write a copy of a Word brief with Word's table of authorities fields |

**`ibis trials`**: The clinical trial registration numbers a manuscript gives, each checked against its registry's number format

| Option | Does |
| --- | --- |
| `MANUSCRIPT` | A manuscript in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed |

**`ibis check`**: Check a manuscript's citations before it builds or is shared, or a library online

| Option | Does |
| --- | --- |
| `MANUSCRIPT` | A Markdown, Quarto, R Markdown, LaTeX, Typst, Word, OpenDocument, Python or Rust file, or plain text with --reply. Ibis never changes it. |
| `--reply REPLY` | Compare double-quoted sentences and line references in a reviewer reply with the manuscript. Both must be local UTF-8 text or Markdown files. Skips citation checks. |
| `--set SET_FILE` | A reference set (a CSL-JSON file `export` wrote) the cited records must still match: a lock file for co-authors and builds. |
| `--citation KEY` | With --set, show the saved revision for this exact key as written in the manuscript. |
| `--quotes` | Check each quotation just before a citation against the text of the cited reference's attachments, and on the cited page. |
| `--free-copy DOI` | Preview checking one quotation from stdin (up to 1,024 characters) against a free PDF |
| `--confirm-free-copy TOKEN` | Send the previewed DOI and email to Unpaywall, then check the same quotation locally |
| `--online CHECK` | Ask an online service: identifiers, retractions, links, open-access or names |
| `--library` | With --online: check every open library |
| `--item DOI_OR_URL` | With --online: check this one DOI, or link for links |

**`ibis entry`**: Print a reference's original BibTeX entry, with what it needs to stand alone

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |

**`ibis attachments`**: A reference's attachments: what each is and whether its text can be read

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |

**`ibis read`**: Print up to five pages of an attachment's text

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The reference's citation key, or an attachment's id from ibis attachments when it has several |
| `--pages RANGE` | The pages to read, like 3 or 3-5; at most five are read at once |
| `--offset N` | Where to start within the first page, or within the text when pages are not known: a byte offset a `next` gave. |

**`ibis find`**: Find short passages of an attachment that hold some words

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The reference's citation key, or an attachment's id from ibis attachments when it has several |
| `WORDS` | The words to find, ignoring case; quote several words |
| `--quotation` | Compare a quotation with this edition and show exact and approximate passages for review |
| `--keys` | Print only the citation key and the page to cite, one line per page |

**`ibis quote`**: Find and quote words from a PDF with their page citation

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The reference's citation key, or an attachment's id from ibis attachments when it has several |
| `WORDS` | The exact words to quote |
| `--pdf-page N` | The physical PDF page, from 1, to choose a match when it occurs more than once. |
| `--page LABEL` | A printed page supplied by the reader when the PDF's label is unknown. |
| `--style STYLE` | The CSL style for the citation. Omitted uses APA. |

**`ibis highlights`**: Print the highlights and notes made on a reference in Zotero

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |
| `--style STYLE` | The CSL style for each highlight's citation. Omitted uses APA. |
| `--from N` | Where to start, as `next` in an earlier answer gave it. Omitted, the first. |

**`ibis page-image`**: One page of a PDF attachment `attachments` listed, drawn as a PNG in base64

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The reference's citation key, or an attachment's id from ibis attachments when it has several |
| `PAGE` | The file's own page number, from 1 |
| `--width PIXELS` | The image's width in pixels, brought within 200 to 1600. Omitted, 800. |

**`ibis pack`**: Make a pack of references to send: a reading list, BibTeX, RIS, CSV and optional attached files

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references, in order |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments |
| `--document MANUSCRIPT` | Share the references cited in this manuscript |
| `--to PATH` | Write the pack here, a new zip file or with --folder a new folder; nothing there is replaced |
| `--folder` | Write a plain folder instead of a zip file |
| `--pdfs` | Add attached files, PDFs and any other type, from the library folder or Zotero's folders. They are copied as they are, including anything inside them. |
| `--numbered` | Number the reading list and start each attached file's name with its number |
| `--sources` | Make a source pack: add Sources.csv with the last online checks, Wayback snapshots and access dates kept on this computer |
| `--style STYLE_ID` | The CSL style of the reading list, default apa; list them with: ibis styles |
| `--locale LOCALE` | Language of the reading list, such as de-DE; default the style's own |
| `--bibtex` | Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses |
| `--biblatex` | Write biblatex fields and Unicode for Biber, whatever the project uses |

**`ibis styles`**: Find bundled CSL styles and citation languages

| Option | Does |
| --- | --- |
| `WORDS…` | Words from a style's title or id; every word must match |
| `--limit N` | Return at most N styles, up to 20000 |
| `--offset N` | Skip the first N styles |
| `--locales` | List citation languages instead of styles |

**`ibis call`**: Call a method with JSON parameters

| Option | Does |
| --- | --- |
| `METHOD` | The public action to run, as listed by ibis doctor --json |
| `--params JSON` | The method's parameters as one JSON object |
| `--stdin` | Read method parameters from stdin |

**`ibis add-to-project`**: Add references from the open libraries to a project's .bib file, each under its own citation key. Shows the entries first; one Undo takes them out

| Option | Does |
| --- | --- |
| `PROJECT` | A project saved in Ibis, or its .bib file |
| `KEY…` | Citation keys from the open libraries |
| `--yes` | Make the change without asking |

**`ibis archive-link`**: Find a Wayback snapshot, or explicitly ask Wayback to save the link

| Option | Does |
| --- | --- |
| `URL` | The link to find or save a snapshot of |
| `--save` | Explicitly allow Wayback to take a public snapshot if none exists. |

**`ibis grant-report`**: Papers that name a grant and are missing from a report on it

| Option | Does |
| --- | --- |
| `DOCUMENT` | A document in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed |
| `--grant NUMBER` | The award number, with ` funder:10.13039/ID` after it to require that funder |

**`ibis new-works`**: Works published since a date that share references with a draft, the largest overlap first

| Option | Does |
| --- | --- |
| `DOCUMENT` | A document in Word, OpenDocument, Markdown, LaTeX, Typst or plain text; it is never changed |
| `--label NAME` | Your name for this draft in the result. The file's name without one. Never sent. |
| `--since DATE` | The first day of publication to include, as YYYY-MM-DD. |

**`ibis reading-week`**: Show up to 100 PDF highlights and underlines added in the last seven days across local Zotero libraries, with comments and links back to each mark

**`ibis upload`**: Upload a pack of references to Zenodo, as a draft only you can publish, or to a secret GitHub Gist

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references, in order |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments |
| `--document MANUSCRIPT` | Share the references cited in this manuscript |
| `--to SERVICE` | Where the pack goes |
| `--pdfs` | Add attached files, PDFs and any other type, from the library folder or Zotero's folders. They are copied as they are, including anything inside them. |
| `--numbered` | Number the reading list and start each attached file's name with its number |
| `--sources` | Make a source pack: add Sources.csv with the last online checks, Wayback snapshots and access dates kept on this computer |
| `--style STYLE_ID` | The CSL style of the reading list, default apa; list them with: ibis styles |
| `--locale LOCALE` | Language of the reading list, such as de-DE; default the style's own |
| `--bibtex` | Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses |
| `--biblatex` | Write biblatex fields and Unicode for Biber, whatever the project uses |

**`ibis sources`**: Check that a library's source keeps Ibis's promises, or keep a folder's PDFs as references

| Option | Does |
| --- | --- |
| `ACTION` | check: read the libraries named here again and check what every source promises; keep: read each new PDF in the folders named with --file and keep what it says in the folder's ibis-references.bib |
| `--expect FILE` | CSL-JSON records the library should hold exactly, without their ids, in any order |
| `--changed-from REVISION` | A revision an earlier check printed: check that the library changed since |

**`ibis zotero-web`**: Use zotero.org libraries without the Zotero app: save your API key, list, sync or forget them

| Option | Does |
| --- | --- |
| `ACTION` | key: check the API key read from stdin with zotero.org and save it in this computer's password store; list: the libraries the key reads; sync: bring the kept copies of the libraries named up to date now; forget: remove the kept copies of the libraries named, and the key with --key |
| `LIBRARY` | A zotero.org library, user/ID or group/ID, as list shows it |
| `--key` | With forget: remove the saved API key too |

**`ibis shared-bib`**: Fetch a group's .bib from its https address, to search and cite from it, read only

| Option | Does |
| --- | --- |
| `URL` | The public https address of the .bib file |

**`ibis accounts`**: Save, list or forget the tokens of the online services that need one

| Option | Does |
| --- | --- |
| `ACTION` | list: which tokens are saved; save: keep the token you type, which stays hidden, or the one on stdin; forget: remove one |
| `ACCOUNT` | The service the token is for |

**`ibis help`**: Print this message or the help of the given command

| Option | Does |
| --- | --- |
| `COMMAND` | The command to explain, such as cite |

**`ibis libraries`**: List the libraries and their warnings

**`ibis zotero-link`**: Print a link to a reference or PDF in Zotero

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |
| `--pdf` | Link to the reference's PDF |
| `--attachment KEY` | Choose the PDF by its Zotero attachment key |
| `--page N` | Open at the file's own page, counting from 1 |

**`ibis lookup`**: Look up or import one reference from an identifier, software package, web URL, legal citation, text, or a local PDF

| Option | Does |
| --- | --- |
| `REFERENCE` | An identifier, grant:NUMBER (optionally followed by funder:10.13039/ID), software (pypi:NAME, cran:NAME, npm:NAME, github:OWNER/REPO, a Zenodo record or a CITATION.cff path), public URL, legal citation, BibTeX, RIS or CSL JSON, a reference copied from a reference list, title, search phrase or catalogue search (dnb:, bnf:, swisscovery:, canada:, lab:) |
| `--pdf FILE` | Read this local PDF before looking up an identifier. |
| `--style STYLE` | CSL style ID. Defaults to APA. |

**`ibis undo`**: Undo an unchanged addition to BibTeX or Zotero

| Option | Does |
| --- | --- |
| `ADDITION` | The change to undo, as Ibis printed it. Without it, Ibis shows the last change and asks |
| `--yes` | Undo the change without asking |

**`ibis verify`**: Verify citations or a reference list, against the library and, when asked, online services

| Option | Does |
| --- | --- |
| `TEXT` | Citations or a reference list, or a text file that holds one. Omit to read stdin. |
| `--online` | Look up identifiers and cases the library lacks online, and check every matched DOI for retractions, if Online actions are enabled. |
| `--search` | With `online`: also search Crossref, then OpenAlex, by title for references that have no identifier or one no service knows. |
| `--related DIRECTION` | With --online and one DOI, ask OpenAlex for up to 25 references or citing works |

**`ibis import-preview`**: Preview which entries a BibTeX, RIS or EndNote XML file can supply

| Option | Does |
| --- | --- |
| `FILE` | The BibTeX, RIS or EndNote XML file to check |

**`ibis format`**: Write a static Word or OpenDocument copy with its citations and bibliography formatted in a CSL style

| Option | Does |
| --- | --- |
| `DOCX_OR_ODT` | The original document with citation markers |
| `--to NEW_FILE` | A new file of the same document type |
| `--style STYLE` | The CSL style to apply |
| `--locale LOCALE` | Override the style's output locale |

**`ibis correct-pages`**: Find the new pages of quotations whose source was replaced, and write the ones you choose in a copy of the manuscript

| Option | Does |
| --- | --- |
| `DOCUMENT` | The manuscript that cites the replaced source; it is never changed |
| `--apply ID` | Make this correction from the review; repeat it for each one you checked |
| `--to NEW_FILE` | A new file of the same kind for the corrected copy |

**`ibis reference-set`**: Edit a project's CSL-JSON reference set or review and create a Zotero collection from a manuscript

| Option | Does |
| --- | --- |
| `FILE` | The project’s CSL-JSON set, or a manuscript with --collection |
| `--collection LIBRARY_ID` | Preview a collection named after the manuscript in the library from ibis libraries |
| `--cited KEY` | Compare KEY with recent citations on this computer. Use a new CSL-JSON file for the library version |
| `--confirm TOKEN` | Use the preview token to create the collection or save the reviewed reference |
| `--mint KEY` | Save a reference by its current library key |
| `--id ID_JSON` | Save a reference by the item id from search --json and mint a key if needed |
| `--forget KEY` | Remove an old key from the set |
| `--bibliography BIB_FILE` | Use this project's bibliography to avoid keys in use |
| `--undo TOKEN` | Move the collection that --confirm created to Zotero’s trash. Its items stay |

**`ibis index`**: Queue the local PDFs of a reference for background text indexing

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |

**`ibis index-status`**: Get progress of the PDF text index on this computer

**`ibis outputs`**: List the outputs cite writes: key syntaxes, templates and common styles

**`ibis schema`**: Print the JSON Schema of each method

| Option | Does |
| --- | --- |
| `METHOD` | Print only this method's schema; leave out for every method |

**`ibis serve`**: Serve JSON-RPC to other programs over stdio

| Option | Does |
| --- | --- |
| `--stdio` | Use stdin and stdout, the only transport |

**`ibis mcp`**: Serve Ibis to AI agents: search, cite, check, read attachments, look up and add references, over MCP on stdio

**`ibis preview`**: Open a PDF or library reference in the desktop Preview window

| Option | Does |
| --- | --- |
| `TARGET` | PDF path, citation key, or DOI |
| `--key KEY` | Look up a citation key or DOI even when it looks like a file |
| `--page LABEL` | Go to a printed page |
| `--find QUERY` | Find text or a caption in the PDF |
| `--evidence FILE` | Check a row of a saved evidence table again and open its passage; FILE holds its JSON, or - for stdin |
| `--row N` | The row to open, by its number in the table |
| `--app PATH` | Use a specific Ibis app |

**`ibis toggle`**: Show or hide the desktop picker

| Option | Does |
| --- | --- |
| `--app PATH` | The Ibis app to start when it isn’t running |

**`ibis doctor`**: Check your libraries and settings offline, without writing or sending anything

| Option | Does |
| --- | --- |
| `--config PATH` | Check a chosen Ibis settings file without repairing it or loading its libraries |
| `--report` | Print the offline diagnostics report the Mac app copies, with no titles, keys or paths |

**`ibis feedback`**: Report a problem or suggest an idea on the public issue page

| Option | Does |
| --- | --- |
| `--idea` | Suggest an idea instead of reporting a problem |

**`ibis uninstall`**: Take out what Ibis added to Word, LibreOffice Writer, Obsidian and AI apps, and clear its caches

| Option | Does |
| --- | --- |
| `--dry-run` | Show the plan and change nothing |
| `--yes` | Do it without asking; needed when no one can answer, such as in a script |
| `--plan FINGERPRINT` | Go ahead only if the plan is still the one --dry-run showed with this fingerprint |

**`ibis repair`**: Put right what Ibis set up: the Word pane, the Obsidian plugin, AI app entries, and its caches

| Option | Does |
| --- | --- |
| `--dry-run` | Show the plan and change nothing |
| `--yes` | Do it without asking; needed when no one can answer, such as in a script |
| `--plan FINGERPRINT` | Go ahead only if the plan is still the one --dry-run showed with this fingerprint |

**`ibis completions`**: Print shell completions

| Option | Does |
| --- | --- |
| `SHELL` | The shell to generate completions for |

**`ibis bib`**: Check or change a .bib file, with every change shown first and one exact undo

**`ibis bib add`**: Add library references under the keys a manuscript already cites

| Option | Does |
| --- | --- |
| `BIB_FILE` | The .bib file to add to |
| `CITED=SOURCE…` | The key the manuscript cites, = and the library reference's citation key |
| `--yes` | Write the change without asking |

**`ibis bib export`**: Write a .bib of chosen references, for Overleaf's Git or Dropbox sync

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments |
| `--all` | Every reference in the open libraries, as Settings › Libraries › Keep a .bib does |
| `--document MANUSCRIPT` | Use the references this manuscript cites |
| `--from BIB_FILE` | Take the references from this .bib file instead of the open libraries |
| `--to PATH` | Keep this .bib file, such as one in an Overleaf Git or Dropbox folder |
| `--bibtex` | Write classic BibTeX for natbib and pdfLaTeX, whatever the project uses |
| `--biblatex` | Write biblatex fields and Unicode for Biber, whatever the project uses |
| `--ibis-entries` | Write Ibis's own entries even when Better BibTeX could write them |
| `--yes` | Write the change without asking |

**`ibis bib check`**: Check a .bib file without changing it

| Option | Does |
| --- | --- |
| `BIB_FILE` | The .bib file to check |

**`ibis bib fix`**: Tidy a .bib file: capitals, journal spellings, key style and order

| Option | Does |
| --- | --- |
| `BIB_FILE` | The .bib file to change |
| `--key-style PATTERN` | Rename keys that don’t follow PATTERN, such as author-year-word (vale2024paper) |
| `--document MANUSCRIPT` | With --key-style, report which renamed keys this manuscript cites |
| `--journals` | Give each journal the spelling the file uses most |
| `--protect-capitals` | Put capitals a style would lowercase in braces, such as {DNA} |
| `--sort` | Sort entries by key |
| `--rename-files` | Rename attached files in the .bib file's folder after their references, such as Author 2026 - Title.pdf |
| `--free-pdfs` | Save free PDFs Unpaywall finds for entries without a file beside the .bib, and attach them (online) |
| `--missing-keys` | Give entries without a citation key one in the file's own pattern; until then no library has them |
| `--dois` | Tidy DOIs, and add ones Crossref finds by exact title and year (online) |
| `--names` | Write authors' full given names where ORCID has them (online) |
| `--yes` | Write the change without asking |

**`ibis bib replace`**: Find and replace text in chosen fields

| Option | Does |
| --- | --- |
| `BIB_FILE` | The .bib file to change |
| `--find REGEX` | The regular expression to find |
| `--replace TEXT` | The replacement; $1 names a group |
| `--field FIELD` | A field to change, such as journal; repeat for more |
| `--yes` | Write the change without asking |

**`ibis bib merge`**: Choose which references and fields to take from another .bib file

| Option | Does |
| --- | --- |
| `BIB_FILE` | Your .bib file |
| `OTHER_BIB` | Their .bib file |
| `--take LINE` | Take KEY or KEY:FIELD from their file. Repeat for more lines |
| `--leave LINE` | Leave out KEY or KEY:FIELD. Repeat for more lines |
| `--revision TOKEN` | Stop if any file changed since this preview |
| `--document TEXT` | Check their text for citations to change. Repeat for more texts |
| `--change-text` | Also change the citations shown in their text when you say yes |
| `--yes` | Write the selected changes without asking |

**`ibis bib undo`**: Undo a write if the file is unchanged since

| Option | Does |
| --- | --- |
| `FILE` | The bibliography or text file the write changed |
| `TOKEN` | The token the write printed |
| `--keep-files` | End a merge that stopped halfway, and leave every file as it is |

**`ibis agents`**: Connect Ibis to the AI apps on this computer, show them, or disconnect them

**`ibis agents status`**: Show which AI apps have Ibis connected

| Option | Does |
| --- | --- |
| `--client APP` | Only this app; repeat for several |

**`ibis agents setup`**: Add Ibis's MCP server to each AI app found here, after showing what it writes where

| Option | Does |
| --- | --- |
| `--client APP` | Only this app; repeat for several |
| `--dry-run` | Show what would change and change nothing |
| `--yes` | Do it without asking; needed when no one can answer, such as in a script |
| `--replace` | Replace a different ibis entry without asking |

**`ibis agents remove`**: Take Ibis's server out of each AI app; other servers are kept

| Option | Does |
| --- | --- |
| `--client APP` | Only this app; repeat for several |
| `--dry-run` | Show what would change and change nothing |
| `--yes` | Do it without asking; needed when no one can answer, such as in a script |

**`ibis settings`**: Back up the Ibis app's settings, or restore them on this or another computer

**`ibis settings get`**: Read a setting by its settings-file key

| Option | Does |
| --- | --- |
| `KEY` | The key shown in the setting's help, such as row_year |

**`ibis settings set`**: Set a preference by its settings-file key

| Option | Does |
| --- | --- |
| `KEY` | The key shown in the setting's help, such as row_year |
| `VALUE` | A value such as true, compact, null or a JSON list |

**`ibis settings export`**: Write a backup of the app's settings, without paste approvals or window places

| Option | Does |
| --- | --- |
| `FILE` | The backup file to write; without one, or with -, the backup goes to stdout |
| `--force` | Replace FILE if it exists |

**`ibis settings import`**: Restore a backup into the app's settings, keeping the replaced settings as settings.json.bak

| Option | Does |
| --- | --- |
| `FILE` | The backup file to restore |
| `--dry-run` | Show what would change and change nothing |

**`ibis projects`**: Remember a project's citation output and optional bibliography

**`ibis projects list`**: List project names, formats and bibliography file names

**`ibis projects schema`**: The JSON Schema of cite --project's result

**`ibis projects create`**: Create a project

| Option | Does |
| --- | --- |
| `NAME` | A unique name for this project |
| `--format FORMAT` | Output ID from ibis outputs: a key syntax or a common style |
| `--style STYLE_ID` | Any bundled CSL style ID; list them with: ibis styles |
| `--bibliography FILE` | The project's own bibliography, as a .bib file |

**`ibis projects rename`**: Rename a project

| Option | Does |
| --- | --- |
| `NAME` | The project name printed by ibis projects list |
| `NAME` | A unique name for this project |

**`ibis projects remove`**: Remove a project and its app selections; keep its bibliography file

| Option | Does |
| --- | --- |
| `NAME` | The project name printed by ibis projects list |

**`ibis projects update`**: Change a project's output or bibliography

| Option | Does |
| --- | --- |
| `NAME` | The project name printed by ibis projects list |
| `--format FORMAT` | Output ID from ibis outputs: a key syntax or a common style |
| `--style STYLE_ID` | Any bundled CSL style ID; list them with: ibis styles |
| `--bibliography FILE` | The project's own bibliography, as a .bib file |
| `--no-bibliography` | Stop using a bibliography in this project |
| `--append-bibliography APPEND-BIBLIOGRAPHY` | Add cited references to the project bibliography (default: true when set) |

**`ibis proposals`**: Inspect AI reference requests or decline a pending request

**`ibis proposals list`**: List reference requests, newest first

**`ibis proposals show`**: Show a reference request or receipt

| Option | Does |
| --- | --- |
| `ID` | The request's id, as ibis proposals list prints it |

**`ibis proposals reject`**: Decline a pending request

| Option | Does |
| --- | --- |
| `ID` | The request's id, as ibis proposals list prints it |

**`ibis gdocs`**: Serve the Google Docs sidebar on this computer

**`ibis gdocs files`**: Write the files of the Google Docs sidebar into a folder

| Option | Does |
| --- | --- |
| `FOLDER` | Folder for Code.gs, sidebar.html and appsscript.json |
| `--language LANGUAGE` | Interface language tag for the sidebar |

**`ibis gdocs serve`**: Serve the Google Docs sidebar on this computer

**`ibis word`**: Cite in desktop Word with the Ibis pane

**`ibis word status`**: Show whether the Ibis pane is set up in Word and running

**`ibis word setup`**: Set up the Ibis pane in Word: a localhost certificate this account trusts, and the add-in

**`ibis word remove`**: Remove the Ibis pane from Word, with its certificate

**`ibis word insert`**: Insert a live citation at the cursor in the front Word document

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references to cite |
| `--page PAGE` | Page locator for the cited references |
| `--style STYLE` | CSL style ID or Ibis format for a document that has none yet, default APA |

**`ibis word bibliography`**: Insert the bibliography at the cursor in the front Word document

| Option | Does |
| --- | --- |
| `--style STYLE` | CSL style ID or Ibis format for a document that has none yet, default APA |

**`ibis word refresh`**: Update every citation and the bibliography in the front Word document

| Option | Does |
| --- | --- |
| `--style STYLE` | Change the document's style to this CSL style ID or Ibis format |

**`ibis word undo`**: Undo the last Ibis change in the front Word document

**`ibis word serve`**: Serve the Ibis pane on 127.0.0.1:37477; the Ibis app runs this for you

**`ibis obsidian`**: Cite in Obsidian with the Ibis plugin, installed from this Ibis

**`ibis obsidian status`**: List Obsidian's vaults, and for those set up from Ibis whether the plugin is up to date and on

**`ibis obsidian setup`**: Install the Ibis plugin in a vault and turn it on, or bring it up to date

| Option | Does |
| --- | --- |
| `--vault FOLDER` | An Obsidian vault's folder; repeat for several |

**`ibis obsidian remove`**: Take the Ibis plugin out of a vault, keeping its settings

| Option | Does |
| --- | --- |
| `--vault FOLDER` | An Obsidian vault's folder; repeat for several |

**`ibis obsidian update`**: Bring the Ibis plugin up to date in the vaults set up from Ibis

**`ibis libreoffice`**: Cite in LibreOffice Writer with the Ibis add-on

**`ibis libreoffice status`**: Say whether LibreOffice and the Ibis add-on are installed

**`ibis libreoffice setup`**: Open the Ibis add-on in LibreOffice, which asks before installing it

#### About `ibis add`

Add a typed or looked-up reference to the chosen library. In the window you can also review records from files, folders or pasted text.

#### About `ibis add-to-project`

Add references to a project's own `.bib` file. Name a project you saved in Ibis, or the
file itself, and the citation keys:

```sh
ibis add-to-project thesis.bib vale2024lanterns fen2023clouds
```

Ibis shows the new entries first and asks. `--yes` adds them without asking. A reference that
is already there, also with the same DOI under another key, stays as it is. Nothing else in the
file changes.
`ibis undo` with the token it prints takes the new entries out again, as long as nobody
changed or cited them.

#### About `ibis archive-link`

```sh
ibis archive-link https://example.com/
ibis archive-link https://example.com/ --save
```

Wayback gets the public URL. With `--json`, the result provides `data.snapshot_url`
and `data.snapshot_date` when it has a snapshot. Only `--save` asks Wayback to
make a public snapshot if the check finds none. The `archive_link` AI tool can
only look up an existing snapshot.

#### About `ibis add --pdf`

Use `add --pdf` to include a PDF with a new reference. To attach a PDF to an existing entry, select the reference in the window. Undo removes the link and leaves the file in place.

#### About `ibis bib fix --key-style`

Choose a key pattern. Supply each manuscript with `--document` to see which renamed keys it cites. This command leaves the manuscripts unchanged. It writes nothing while a manuscript beside the list still cites a key it would rename: change the citation there first.

#### About `ibis check`

Opening a manuscript checks its citations locally. When you choose an online check, Ibis asks only the services enabled in Settings.

In the window, review the cited items in a Zotero library before creating a collection.

In the window, choose references for a citation mark and review the line that will replace it.

In the window, review a single unambiguous key correction on its manuscript line before applying it.

#### About `ibis check --online identifiers --library`

Check Library compares recent citations with the versions in the open library. It
finds duplicate references, broken PDF links and damaged entries. Review any
proposed corrections before changing a bibliography file.

With online actions enabled, Ibis checks identifiers and searches for missing
DOIs by title. It can ask ORCID for fuller names and Unpaywall for free copies.
Each service follows its switch in Settings. Recently cited versions stay on
this computer.

To check identifiers from the command line, use `ibis check --online identifiers --library`.

#### About `ibis check --set`

```sh
ibis check draft.md --set references.json
```

Compare the cited works with saved references without going online.
Use `--citation KEY` to see the saved revision of one reference.

#### About `ibis bib fix --dois --names`

Use `--dois` to tidy DOIs and look up missing ones by exact title and year with Crossref. Use `--names` to look up full given names with ORCID. Review the changes before writing.

#### About `ibis bib export --from`

Give a source bibliography with `--from`, the manuscript with `--document` and the destination with `--to`. Review the selected entries before saving.

#### About `ibis check --free-copy`

With online actions and Unpaywall enabled and your email set, read a quotation
of up to 1,024 characters from standard input. The first command shows what
would be sent. Replace TOKEN with the value from that preview to proceed.

```sh
ibis check --free-copy 10.5555/invented.1 < quotation.txt
ibis check --free-copy 10.5555/invented.1 --confirm-free-copy TOKEN < quotation.txt
```

The preview is specific to the DOI, email address and quotation. Only the DOI
and email go to Unpaywall. Ibis fetches an available PDF from its host,
checks the quotation locally and discards the file. Compare page numbers
with your edition. A partial match is inconclusive. The preview and a match
exit with 0. A missing, ambiguous or unchecked quotation exits with 1.

#### About `ibis bib fix --free-pdfs`

With online actions enabled, Unpaywall can find free copies for entries without a file. Review the proposed links before saving. Undo leaves downloaded files in place.

#### About `ibis bib fix --missing-keys`

Give each entry without a citation key a key in the file’s own pattern. Review the proposed keys before writing.

#### About `ibis grant-report`

`ibis grant-report report.docx --grant AB-42` lists the papers that name a grant
in Crossref and are missing from a report on it. Papers are matched by DOI, then
by title and first author, in the text and in its citations. Crossref gets the
award number, and the funder’s DOI if you add it; the report and its name stay on this computer. Crossref knows only
the awards publishers sent it, so its list can lack papers, and different
funders can use one number: add the funder’s DOI after it to tell them apart, as
in `"AB-42 funder:10.13039/501100001659"`. With `--json`, `complete` is false
when Crossref had more papers than Ibis read, `unmatched` counts papers whose
number or funder is written differently, and `references_read` is false when
Ibis couldn’t read all of the report’s references. In Word and OpenDocument
files, footnotes, endnotes and text boxes are read too, but not headers and
comments. In the window, choose **Compare
with a Grant…** after checking a document.

#### About `ibis sources keep`

Read new PDFs from each folder named with `--file` and keep their references in the folder’s `ibis-references.bib`.

#### About `ibis bib merge`

Review the other file against the open bibliography and choose which entries and fields to keep.

#### About `ibis new-works`

`ibis new-works chapter.docx --since 2026-01-31 --label "Chapter 2"` lists works
published since that day that cite at least one reference of the draft. The most
shared references come first, then the newest, and each work names the
references it shares. OpenAlex gets the DOIs of up to 100 references, its own
numbers for those works and the dates; the draft, its path and the label stay on this computer. The date is the
day of publication OpenAlex lists, so a work it added late can be missed. With
`--json`, `complete` is false when OpenAlex had more works than Ibis read or
stopped answering, `not_checked` counts the DOIs left out and `unknown` names
those OpenAlex doesn't have. In the window, choose **Find New Related Works…**
after checking a document. It lists the DOIs and asks for a label and a date
before anything is sent. If the list changes, Ibis shows it again for you to
review. The date can’t be later than today, and works dated later than today
are never listed.

#### About `ibis reading-week`

`ibis reading-week --zotero` lists PDF highlights and underlines created in
the past seven days across the selected local Zotero libraries. Leave out
`--zotero` to use the app's library selection. Each line gives the paper with
its printed page, library and UTC time, then the marked words, the comment and a
link to that annotation in Zotero. Group libraries can include other readers' marks.

The same list opens from the Library menu. It uses the local highlight
inventory, skips missing or invalid creation times and ignores later edits
when dating a mark. It shows the newest 100 entries, and the window's filter for
marks with comments looks only among these. In `--json`,
`notice` says that marks were left out, `item` identifies the library and paper,
and `facts` holds the kind, page and UTC time.

#### About `ibis bib fix --rename-files`

Rename attached files in the bibliography’s folder after their references. Review the file names and links before writing.

#### About `ibis bib replace`

Choose each field with `--field`. Review the matches before writing. A replacement can use a captured group such as `$1`.

#### About `ibis check --reply`

Run `ibis check paper.md --reply response.txt` or open the manuscript in
Ibis and choose **Check Reviewer Reply**. Both files must be local UTF-8
text or Markdown, including Quarto and R Markdown. The comparison skips
library and online checks and leaves both files unchanged.

Put a sentence in double quotation marks with its source line numbers
next to it, for example `Lines 8–9: “We counted six lanterns.”` Count from
the first line of the file, including blank lines. Ibis flags a moved passage
or a possible one-word change and lets you copy a unique replacement.
Check the wording before pasting it. Repeated passages and unverified line
references need your judgment. An empty reply never counts as a match.

#### About `ibis correct-pages`

In the window, check a manuscript and choose **Review Moved Pages…**.
Check each quotation against the PDF before choosing the pages to correct.
`ibis correct-pages MANUSCRIPT` shows the proposed corrections without saving a copy.

#### About `ibis bib fix --sort`

Review the order by citation key before saving. Use the returned token with `ibis bib undo`.

#### About `ibis authorities`

List the authorities in a brief, grouped by kind. The document window can copy the table or save it in a new text file.

#### About `ibis bib fix --journals --protect-capitals`

Use `--journals` for consistent journal names and `--protect-capitals` to preserve capitals such as {DNA}. Either option works alone.

#### About `ibis upload`

In the app, **Share as Link** offers these beside your synced folders. Add a
token for Zenodo or GitHub in Settings › Libraries › Online services, or with
`ibis accounts save`. Ibis first lists who receives which files, with the names
they have on your computer, and which links could give others access. It sends
nothing until you say yes to that list, and each yes counts once. If a file or
the account changes after that, it asks again.

```sh
ibis accounts save zenodo
ibis upload vale2024lanterns fen2023clouds --to gist
ibis upload --document paper.qmd --file library.bib --to zenodo --pdfs
```

Only a person at a terminal can say yes. Without one, or with `--json`,
`ibis upload` shows the list and sends nothing. AI apps have no upload.
Exit code 7 means that something may be online that Ibis couldn't confirm:
open the printed page before you try again. `--to zenodo-sandbox` tries an
upload on Zenodo's test site, which has accounts of its own.

**Create draft on Zenodo** makes a Zenodo draft from the pack with your own
personal access token, which needs only the `deposit:write` scope. Ibis keeps
the token in the system's secret store and reads it for one upload. Ibis uploads
the files one by one (at most 100), puts the reading list in the description,
and opens the draft: only you see it until you add the authors and press
Publish on Zenodo, which gives it a DOI. It needs Online actions on. Leave
PDFs out unless you may publish them.

**Create secret Gist** posts the pack's text files (the reading lists and
reference files, never attached files) as a secret GitHub Gist with your own
token, which needs only the `gist` scope. A secret Gist is unlisted, not private:
anyone with its link can read it. It also needs Online actions on.
<!-- End of generated options. -->

## Output for scripts and agents

What other programs may rely on, and what may change:

| Stable within a contract version | Free to change |
| --- | --- |
| `--json` envelopes and their `data`, as `ibis schema` describes them | Terminal output, its layout and wording |
| `call`, `serve` (JSON-RPC) and `mcp` requests and results | Message text; use `message.id` and its arguments |
| Error codes, reasons, recoveries and exit codes | Option help text and the order of options |
| Library ids, record ids and `revision` values, as opaque strings | How ids and revisions are computed |

Build on the left column. Terminal output is for people.

`--json` writes one envelope and newline to stdout, including help and
argument errors. Human explanations and warnings go to stderr. `serve` and
`mcp` stream their own protocols instead. Plain terminal output escapes
control characters; JSON preserves source strings.

```json
{"ibis":1,"ok":true,"data":{}}
{"ibis":1,"ok":false,"error":{"code":"not-found"}}
```

`ibis` is the contract version, now 1. `--contract 1` selects it; unsupported
versions are refused with the supported versions. Results may gain fields and
codes: ignore unknown fields and review unknown codes. Unknown request fields
are `bad-input`.

Until 1.0 the CLI, MCP tools and engine contract are unstable: any release may
change or remove any part of them, and each release lists its contract
differences.

`ibis schema METHOD` describes `data`; `cite --project` uses
`ibis projects schema`. Branch on `error.code` and optional
`reason`, not wording. Exit 1 has `ok: true` with findings; inspect outcomes
before using citation text. Empty search is success.

Errors also require `message: {id, args}`, one `recovery: {action, ...}` and
`focus`. Citation refusal outcomes and failed-refresh findings carry the same
presentation fields. Message ids resolve through `locales/en-US.ftl`; arguments
are data, never pre-rendered explanations. A recovery of `none` must give its
reason (`cancelled` or `in-progress`). Missing citation keys request
`choose-style` / `format-picker`; a moved or removed library requests
`locate-file` / `library-picker`. MCP tool errors expose these facts under
`structuredContent.error` in addition to their text explanation.

Library results (`libraries`, `search`, `show`, `cite`, `entry`, `project`)
carry `source_health` in JSON, RPC and MCP: `{"status":"ok","findings":[]}`
or status `findings` with one entry per problem. It describes the same
published state and only the libraries read: search's selected libraries,
every library for a key, or the item's own library.

`refresh-failed` means the result used the last good read; it gives `error`
and `last_successful_read_ms`. `source-warnings` gives the `count` of entries
skipped or read with problems. Later refreshes cannot change a result's health.

Exit 0 means success, including empty results. Exit 1 means findings: refusals,
losses, or a library that couldn’t be read again. Damaged entries that the
answer doesn’t use leave exit 0, except in `libraries` and the checks.
Closing the output pipe early preserves the command's exit status. Other
output-write failures and unexpected panics exit 70 (`internal`). With `--json`,
a panic produces an internal error envelope if stdout is still empty.

<!-- gen:errors -->

| Exit | Meaning | Error codes |
| --- | --- | --- |
| 0 | ok |  |
| 1 | findings |  |
| 2 | usage | `usage` |
| 3 | bad input | `bad-input` |
| 4 | not found | `not-found` |
| 5 | source unavailable, resource limit or timed out | `source-unavailable`, `resource-limit`, `timed-out` |
| 6 | newer format | `newer-format` |
| 7 | sent, but not confirmed |  |
| 70 | internal | `internal` |
| 130 | cancelled or already delivered | `cancelled`, `already-delivered` |

<!-- /gen:errors -->

Exit 0 is success and exit 1 is findings: the command ran and found something to
act on, or a library could not be read again, so the answer may be out of date.
`source_health` counts damaged entries even when the exit code is 0.
Findings come from `check`, `check --online`, `bib check`, `project`, `libraries`,
`agents status` when an app is stale, and a write that left some references out.
Exit 7 means that something was sent and Ibis couldn’t confirm all of it: look
before you try again. Every other code is a failure.

[Release notes](https://github.com/ibiscite/ibis/releases) call out contract changes;
`ibis schema` describes the version you have.

Input JSON is at most 1 MiB; duplicate members are refused. Responses are
bounded to 16 MiB. Ask for fewer results on `resource-limit`.

### Canonical citation requests

`cite --request` reads a `CitationRequest` from stdin; `call cite` takes it
as parameters. Items carry `ItemRef` and cite fingerprints from search/show,
with typed locators, affixes, form and output. Order and duplicates are kept.
See `ibis schema cite` for fields.

Outputs are key syntax, CSL style or preset (an `outputs` ID). Results include
text, supported HTML/RTF, display markup, outcomes, losses, notices and content
hash. Changed/deleted/ambiguous items are refused. JSON retains partial results;
plain output prints text only for a complete citation. See
[citation limits](compatibility.md#writing-apps) and
supported editing.

### Records you send

`ibis cite --records` cites the CSL-JSON array on stdin without opening a
library, changing or remembering data, or needing a temporary file.

```sh
ibis cite --records --format apa < refs.json
ibis cite --records --style apa --bibliography < refs.json
```

It cites every record in order, with `cite`'s format, style, form, bibliography
and locale options; `--keep-order` is refused. The `records` method (`ibis call
records` or RPC) also takes `items`: record IDs with locators, prefixes and
suffixes. `ibis schema records` lists the fields. MCP's `cite` with `records`
cites every supplied record and refuses `items`, `for_app` and `keep_order`.

- Each record needs its own `id` and a CSL `type`; numeric IDs are preserved.
  Only `citation-key` is a key: without one, style formatting works but key
  output refuses the record with `missing-key`.
- A record that isn't valid CSL-JSON refuses the whole request (`bad-input`,
  `rejected-record`), and stderr names it, so no record is left out unseen. Two
  records with one `id`, `1` and `"1"` included, give `duplicate-record`.
- A `file` field is dropped unread: a path or `file:` URL is never looked at. Links
  with a login and local links are removed, as they are from library files. Fields
  outside CSL are dropped.
- At most 1,000 records, 512 KiB of them, nested at most 16 deep; beyond that is
  `resource-limit`, as is input over 1 MiB. JSON nested more than 128 levels can't be
  read at all and is `bad-input`.
- A field that can't be read as sent, a field outside CSL or a removed link is
  dropped with a warning, and the citation exits 1, as it does for a library file.

Input is one UTF-8 JSON value, read to EOF with a 1 MiB limit. stdout holds
the citation or `--json` envelope; reasons go to stderr. RPC cancellation
answers `cancelled` without affecting the next request.

### Citations in Word, LibreOffice and Google Docs

Word and LibreOffice documents keep citations in Zotero's own format. Each
citation is a Word field or a LibreOffice reference mark holding the CSL citation
JSON and its reference data. The bibliography is a Word field or LibreOffice
text section, and the style is stored in the document's `ZOTERO_PREF_` properties.
A document Zotero made refreshes in Ibis, and one Ibis made refreshes in Zotero.

The `fields` method (`ibis call fields --stdin` or RPC) is what a client calls.
It takes the document's preferences and its Zotero fields in document order,
each with its code, visible text and note number (`0` in the text), and a field
may name references to cite (`set`). It answers the preferences to store and an
edit for each field that changed, with the code, the text and its styling, and
the code it was read with. A client writes an edit only into a field that still
has that code. A citation whose text was changed by hand, or that Zotero marked
not to update, is kept as it is and named. `notes` says that the style writes
footnotes, where a client puts a new citation. `ibis schema fields` lists the
fields.

`move_fields` names the citations a change between note and in-text styles
moves. Before it writes anything, the client measures the text and footnotes
before each one and what else its note says, and calls `fields` again with
those `places`. That answer is the whole change: `steps` to carry out in order,
and then edits for the document as the steps leave it. A note that says
anything else keeps its citations.

The [Word runners and Office add-in](../plugins/word/README.md) drive Word through
Apple Events, COM or Office.js. The [LibreOffice Writer runner](../plugins/libreoffice/README.md)
opens and saves an `.odt` in headless Writer through UNO using a temporary profile.

The add-in uses `ibis word setup` to make its local certificate and manifest
and `ibis word serve` to run the pane on desktop Word for Mac and Windows.
An existing field can send `set: "restore"` to restore formatted text from its
embedded records, or `set: {"correct":{"cites":[…]}}` with the references it
is to have. Each one is `kept`, `new` or `cite`. `{"kept":{"index":0,"was":{},"now":{"locator":{"term":"page","value":"42"}}}}`
keeps the first reference and gives it a page: only what differs between `was`
and `now` changes. `{"cite":{"item":{"by":"id","value":"id:…"}}}` cites a work
from the library.

The [Google Docs sidebar](../plugins/google-docs/README.md) uses the same
`fields` method with `"app":"google-docs"`. Named ranges mark the text and
hold each citation's code and the preferences, in the text and in footnotes.
This format uses `fieldType="NamedRange"`. A field with `"held": true` holds
something the editor can't replace: it counts, and stays as it is.

`ibis gdocs files FOLDER` writes the sidebar's three files, which Settings
offers on a page of its own. `ibis gdocs serve` answers the sidebar on
`http://127.0.0.1:37478` while Google Docs is on in Settings, and ends at once
where it is off. The app answers pairing notices on its standard input, and
closing the pipe ends it. The connection stays until it is disconnected in the
sidebar or in Settings.

### Finding citations that are only text

Run `ibis call typed-citations --stdin` or use RPC with a document's
paragraphs, its reference list included. Pass Word's `prefs` to compare entries
in the document's style and language. Without preferences, `style` defaults to APA.

```json
{"paragraphs":["Marshes move (Rivera, 2021, p. 4).","Rivera, A. (2021). Marsh maps. Journal of Invented Places."]}
```

The reply's `citations` follow the document's order. Each has `paragraph`
(counted from 0), `text`, `cite` (the part a citation takes the place of, only
the brackets in `Rivera (2021)`), `nth` (how many times the paragraph has
`cite` before it) and `references`. Each year has its own reference, even when
several share the same authors. Each reference has `candidates` like a clue's,
and `prefix`, `locator` and `suppress_author` where the text gives them.
When the works must differ, the citation's `distinct` array suggests a candidate
index for each reference, counted from zero. A null entry leaves the choice open.

Only the document's own reference list can settle a match, including a letter
after the year. Ibis checks the names and initials in order, or the whole
title for an anonymous work. A reference that needs review has a `doubt` of
`unread`, `several`, `no-list`, `not-listed`, `spelling`, `letter`, `page-or-year`,
`differs`, `ambiguous`, `quoted` or `not-in-library`.

With `"marks": true` the reply also has each `[cite: words]` mark left for a
citation, with `"mark": true`. Its words are a search in the library, so the
document's reference list plays no part.

### Resolving typed citation clues

Run `ibis call clues --stdin` or use RPC with these parameters.

```json
{"clues":["Rivera, marsh maps, p. 42","10.1234/abcd; Vale lanterns, pp. 7-9"]}
```

Send the text after `cite:` and inside the brackets. A request takes up to
100 clue strings. The reply data is an object with a `clues` array in input
order. Each entry is `{"outcome":"matched","references":[...]}`, with each
semicolon-separated reference in order, or `{"outcome":"invalid","error":"empty-reference"}`.
The other error codes are `too-long` (over 64 KiB for one clue) and
`too-many-references`. An invalid clue leaves the other clues' results in place.

Each reference has `query` (string), `locator` (a `{term,value}` pair or
null), `prefix` (a typed citation signal or null), `candidates` (an array of
up to five, best first), and `decided` (boolean). Each candidate has `item`
(an item ref with `library` and `key`), `title` and `year` (strings or null),
and `authors` (an array of strings). Matching uses the open local library,
including exact DOI matches, and the picker's rules for locators such as
`p. 42`, `p42` and `pp. 7-9`. A candidate is decided when the best match
has every word, has no typo, and ranks above any other match. A reference
with no match has empty candidates and `decided: false`.
A year letter, as in `Moss, 2020a`, never decides: it is the document's, and
both papers of that year are candidates.
`ibis schema clues` lists both shapes.

`ibis check` lists each `[cite: …]` mark a Markdown, LaTeX or Typst file still
has. In the window, Check Document offers its matches and writes the chosen
citation in place of the mark, with Undo.

### Online actions

Turn on **Online actions** in **Settings › Libraries**, then each service
an action needs under **Online services** there. A new profile starts with
the basic lookups on. The CLI and MCP read the same app settings. For a
headless profile, set `"online_actions": true` and, for example,
`"online_services": ["crossref", "websites", "wayback"]` in its
`settings.json`; Unpaywall also needs `"unpaywall_email"`. An action whose
service is off is refused before anything is sent. Ibis makes these requests
when you run the action.

```sh
ibis lookup DOI --style apa --json
ibis lookup pmid:1234567
ibis lookup https://press.example/news --style chicago-author-date
ibis lookup 'Vale v. Northwind, 123 F.3d 456 (9th Cir. 1999)' --style bluebook-law-review
ibis check --online retractions --item DOI
ibis check --online retractions --library --file references.bib
ibis check --online links --item https://example.com/
ibis check manuscript.md --online links --file references.bib
ibis check --online open-access --item DOI
ibis check --online identifiers --library --file references.bib
ibis check --online names --library --file references.bib --json
```

Use `--library` with `--file`, `--zotero`, or `--app-libraries` to check every
open library. A manuscript check includes identifiers and links written in
the manuscript and in the references it cites from the open libraries.
Crossref can list retractions, corrections, expressions of concern, and
notices about other works. An empty Crossref update list means only that
Crossref listed no updates.

The same check names a paper published after a work in its own reference list
was withdrawn. In the window, Check Document shows it at the paper's first
citation when it checks online with Crossref on. The result says whether the
manuscript also cites the withdrawn work itself or only reaches it through
that paper. It leaves this out when the manuscript cites a work whose DOI Ibis
doesn't know, or has a DOI typed in its text that no cited record has.
`--json` has both dates in `later_citations`. A paper can cite a
withdrawn work on purpose, so read how it does.

Ibis reads this from the Crossref answers the check already gets and sends
nothing more. It names a paper only when all of this is known:

- Crossref has the paper's reference list, and the publisher gave the withdrawn
  work's DOI there. A DOI Crossref matched itself is left out.
- Crossref passes on a Retraction Watch date for a retraction or withdrawal of
  that work. Corrections, concerns, partial retractions, reinstated works and
  dates only a publisher gave are left out.
- Ibis asked Crossref about that work in this check or in the last 30 days. To
  include works you have but the manuscript doesn't cite, first run
  `ibis check --online retractions --library --file references.bib`. An AI app
  gets only what its own request finds, never what you checked earlier.
- The cited work came out before its withdrawal and the citing paper came
  out afterward. If either date says only 2020 and the withdrawal was in
  2020, or a date is unreadable, Ibis leaves out the finding.
- Neither record at Crossref says the paper is a notice about that work.

The date is when the paper came out, not when it was written. Ibis looks one
step, at the works a checked paper cites, not at what those cite. No finding
doesn't mean there is no such citation. Zotero's own retraction marks aren't
used here, and `ibis check` without `--online` doesn't look for this.

A link check reports whether a public link is alive, redirected, dead, or
could not be checked. With Wayback on, a link check also looks up a snapshot for each
dead link.

What these checks find is kept for a while beside the settings: search
results then carry `updates` for a work Crossref lists as retracted or
corrected and `dead_link` for a link found dead, and adding a reference with
a DOI checks it with Crossref when Crossref is on. `ibis pack --sources`
makes a source pack: `Sources.csv` lists each reference's Crossref result,
link status, Wayback snapshot and their dates, and a missing access date is
filled from the last check that found the link working.

Zotero runs its own retraction check. Items it marks as retracted carry a
`retracted` update in search results and a Retracted flag in the picker, with
no online check, once Ibis has read Zotero while it was closed; a recent
Crossref answer, which names the notice, takes its place.

`check --online open-access` asks Unpaywall where a free copy is and says which version it
is. Check that its full text is the version you cite. If a single DOI check
finds no copy, Ibis offers links for the DOI at your confirmed university library and then WorldCat.
Open a link yourself to send the DOI. With Unpaywall off, a single DOI still
gets these links while Online actions is on.

Run `ibis settings get university_library` to review the name and host from
Zotero’s local OpenURL preferences. Alternatively, set `ibis settings set
university_domain DOMAIN` using only the part after the @ sign, then review
the suggestion. Ibis recognizes a limited set of domains locally. Use the
printed confirmation command to agree, or `ibis settings set university_library off`
to decline. Set `university_library` to `null` to ask again or `university_domain`
to `null` to return to Zotero.

`check --online identifiers`
checks DOI format and ISBN check digits on this computer, and with Crossref
on, that each DOI resolves at doi.org and which works without a DOI have one
with exactly the same title and year. `check --online names` asks ORCID which people
list each DOI and suggests their fuller given names where the reference has
only initials. Both return `changes` (each a proposal-shaped change, its
`item`, and the changed fields `before` and `after`), a unified `diff`, and
`not_checked`, the works not checked online; they write nothing. Use
`--library` for the open libraries or `--bib FILE` for a file.

`verify --online` reads the text on this computer and sends only what it finds
there of references your library lacks, each to a service you have on:

| In the text | Sent to |
| --- | --- |
| A DOI | doi.org, then the registry it names: Crossref or DataCite. OpenAlex for a DOI of another registry. |
| An arXiv number, as `arXiv:2601.00001v2` or `abs/2601.00001` | arXiv. Without an answer for that version, arXiv is asked about the paper; without a version, doi.org is next. |
| A PubMed ID, as `PMID: 1234567` | NCBI |
| An ISBN | Open Library, then Crossref |
| A reported case, by volume, reporter and page | CourtListener |

CourtListener needs your own free token, saved in Settings › Libraries › Online
services or with `ibis accounts save courtlistener`. Only a computer without a
password store uses `COURTLISTENER_API_TOKEN` instead, and `ibis accounts list`
says so. With CourtListener on, checking
a document in the app also looks up the cases it cites from your library. It
says when there is no case at that page, when the case there has other parties or
when it was decided in another year. CourtListener lacks some cases, so look a
missing one up before you take it out.

A marked number counts wherever it stands in the text, also outside a reference
list. The DOI of every work found, in the library too, goes to Crossref to ask
about retractions. Titles, authors and years go to Crossref, then OpenAlex, only
with `--search`. One identifier of each kind on a line means one work. When one
belongs to another work, or a service gives no answer, the next is asked, and
the result says so.

Lookup accepts DOI, arXiv, PMID and ISBN, public web URLs, legal citations,
pasted BibTeX, RIS or CSL-JSON, and search text. Use `--pdf FILE` to read a
local PDF's identifier or its own metadata. Ibis reads citation metadata from
web pages, news, blogs, forums, video and podcasts. Supported oEmbed providers
are YouTube, Vimeo, Spotify and Apple Podcasts. Paste a redirected page's final
URL to look it up.

Search text can fit several works, so it answers with up to five, the best fit
first, each with the identifier that names it; with `--json` they are in
`choices`, and there is no `record`: none is the answer until you choose. Each word may stand in the
title or be an author's name, a misspelt word is forgiven, and a year may be one
off. OpenAlex gets the words that name a work, at most six, and a year only
beside one or two words. Ibis puts its answers in order on this computer.
`add` never saves a work found this way: add the one you mean by its identifier.

Ibis parses printed case citations with a reporter and year, U.S. federal code
sections and public laws, and federal bills with a Congress and year on this
device. For example, `Invented Water Act, 12 U.S.C. § 345 (2019)` or
`Invented Harbors Bill, H.R. 42, 118th Cong. (2023)`. APA, Chicago and OSCOLA
include the bill number.

`add` takes what `lookup` takes, shows what would be saved and asks. `--yes`
saves without asking. A script can also send a CSL-JSON record on stdin, such as
a lookup's `data.record`, and repeat the request with the preview's
confirmation token to save exactly that.
If the destination already contains the reference, Ibis returns the
existing record. Use `--to-zotero --pdf FILE` to include a dropped PDF, and
`--library ID` to choose a Zotero group: without it, only My Library is used. Open Zotero and use
**Ask Zotero** in **Settings › Libraries** to allow writes. `add` prints
the command that undoes it while the addition is unchanged. `undo` alone takes
the last change. It says what it removes and asks first; a script names the
change and adds `--yes`. It moves a Zotero item and its
PDF to Trash.

No `.bib` file yet? Name the one you want: `add` creates it, and says so before
it asks.

A BibTeX file with damaged entries or repeated keys takes additions too, at its
end, and every byte before them stays. Ibis refuses, and names the line, when
something in the file is never closed, or when an entry it can't use looks like
the same work.

```sh
ibis add 10.1234/lanterns --bib references.bib
ibis undo ADDITION

# in a script
ibis lookup DOI --json | jq '.data.record' > reference.json
ibis add --bib references.bib < reference.json
ibis add --bib references.bib --confirm TOKEN --json < reference.json > addition.json
ibis undo --yes "$(jq -r '.data.undo' addition.json)"
```

### Library catalogues and Canadian datasets

In **Settings › Libraries**, turn on **Online actions** and enable the
service you want under **Online services**. Use `dnb:` for the German
National Library, `bnf:` for the French National Library, `swisscovery:`
for Swiss libraries or `canada:` for Canada's Open Government Portal.
The search goes only to the service you name. If that service is off,
Ibis stops before sending your words.

```sh
ibis lookup 'dnb: Atlas der Nebelinseln'
ibis lookup 'bnf: Les lanternes du marais'
ibis lookup 'swisscovery: Nebel über dem See'
ibis lookup 'canada: Lantern Bay tide gauges' --json > results.json
jq '.data.choices[].record | {id, title, source, accessed}' results.json
```

Review up to five matches with their source and retrieval date. To preview
an addition, replace `canada:example-id` with the exact `id` you chose.
Use the same file and the token from the preview to save it. Neither step
repeats the search. If Crossref is enabled, Ibis checks a new DOI for
retractions after saving. Use lowercase `canada:` for data. A title like
`Canada: The Lantern Coast` follows the ordinary title search.

```sh
ibis add --choice canada:example-id --bib references.bib --json < results.json
ibis add --choice canada:example-id --bib references.bib --confirm TOKEN < results.json
```

### A lab catalogue or another BnF address

Set one lab catalogue on this computer. Replace the example with your
catalogue’s public HTTPS search endpoint. Use one of these commands.

```sh
ibis settings set lab_catalogue '{"name":"Lantern Lab","standard":"sru","address":"https://library.example.org/sru"}'
ibis settings set lab_catalogue '{"name":"Tide Survey","standard":"ckan","address":"https://data.example.org/api/3/action/package_search"}'
```

SRU needs version 1.2, the `cql.serverChoice` index and Dublin Core
records in XML (`dc`). CKAN needs the full `/api/3/action/package_search`
endpoint. Ibis reads CKAN’s author and uses an explicit `date_published`
or `issued` date, including `issued` in extras. It leaves the publication
date blank when only the catalogue entry’s creation or edit date is known.

To change the BnF destination, replace the default address in
`ibis settings set bnf_endpoint https://catalogue.bnf.fr/api/SRU`.
The host must be `bnf.fr` or a subdomain and support BnF’s `bib.anywhere`
index and `dublincore` schema. Use a public HTTPS address without
credentials, query parameters or a fragment.

With a system proxy, Ibis must also be able to resolve the configured
host locally to public addresses. If only the proxy can resolve the host,
Ibis reports that it is offline and sends no search.

After changing a destination, enable **Online actions** and the corresponding
**Lab catalogue** or **National Library of France (BnF)** switch under
**Settings › Libraries › Online services**. In the picker, type
`lab: Copper tides` or `bnf: Les lanternes`. Use a lowercase `lab:` prefix so
`Lab: A Memoir` remains a title search. Check the destination and choose
**Look Up Online**. Choose one of the returned records. The CLI uses the
same prefixes and saved result selection as above.

```sh
ibis lookup 'lab: Copper tides' --json > results.json
ibis settings get lab_catalogue
ibis settings set lab_catalogue null
ibis settings set bnf_endpoint null
```

The last two commands remove the lab catalogue and restore the default
BnF address. Each change switches that service off.

### Software

`lookup` also cites software as a CSL `software` item, with its version, its
DOI when the source has one, its authors, year, URL and registry as publisher:

```sh
ibis lookup pypi:requests          # or pypi:requests==2.31.0
ibis lookup cran:ggplot2          # DOI 10.32614/CRAN.package.ggplot2
ibis lookup npm:react
ibis lookup github:owner/repo     # the repository's CITATION.cff if it has one
ibis lookup 10.5281/zenodo.1234567   # or zenodo:1234567, or a zenodo.org/records link
ibis lookup path/to/CITATION.cff     # read locally; no request is made
```

Each online source sends only the name to its own registry: pypi.org, crandb
(CRAN), registry.npmjs.org, raw.githubusercontent.com and api.github.com,
zenodo.org. They need only **Online actions**, which is on in a new profile,
because you name the package or record yourself. A CITATION.cff file's own top-level reference is the
software; its `preferred-citation` is not used.

See [Privacy](../PRIVACY.md#network-and-diagnostics) for the destinations and
data each action sends.

### Finishing a document

```sh
ibis format draft.docx --to finished.docx --style apa --file library.bib
ibis format draft.odt --to finished.odt --style ieee --zotero
```

`format` replaces body citation markers and writes the bibliography in a
new file of the same kind. Put `[bibliography]` on its own line to place the
list. Otherwise it appears at the end. Ibis accepts Pandoc citations and
the five-field Zotero Scan markers produced by `cite --format scannable-cite`.
Open the Zotero libraries named by those markers to resolve them by item ID.
Markers in headers and notes are reported for review. Run `format` again
on the original to change the style. **Finish Document…** in the Ibis window
uses the same formatter.

### Checking a manuscript

```sh
ibis check thesis.md --file library.bib
ibis check thesis.tex --set references.json --quotes
ibis check lab.md --set lab.json --citation wash
```

For a note that cites `[@wash]`, use `--citation wash` with the set saved for
that note. The first line lists where the key occurs and the saved version,
date and DOI when available. In `--json`, see `revisions.wash.places`,
`revisions.wash.saved` and, for a changed revision of the same work,
`revisions.wash.current`. The full document check still runs. An uncited key
or a key without a unique readable match also gives exit code 1.

You may name a document or `.bib` file through a link, or in a linked folder.
Ibis follows the link once, to the real file, and a change goes there, so the
link stays a link. A link that leads off this computer's disks, or to another
kind of file, is refused. A project keeps the real place of its `.bib`, so
choose the file again after pointing its link elsewhere. When an AI app checks a
file by its path, a link is refused unless it leads into the folder of an open
library or a project's `.bib`. A link to an attachment in a library is never
followed.

`check` reads a Markdown, Quarto, R Markdown, LaTeX or Typst manuscript, or
a Word or OpenDocument file with Pandoc or Zotero Scan markers in its body.
It prints one line per problem, at its line and
column (a Word file's line is the body paragraph), followed by the counts
and the kind of citation markers it read. Problems are keys no open library holds
or holds twice, damaged citations, old keys a library has renamed, and
quotations cited with no page or other locator. A key no library holds comes
with help when Ibis finds it: keys a letter or two away ("Did you mean
okafor2019tidal?") and references the key's own words name, such as the
author and year in `smith2020deep` (`help` in `--json`). When the key is not
a typo, the report names the `ibis bib add` command that adds the suggested
reference under the cited key. Nothing is changed. With `--set`, it also names keys the [reference set](reference-set.md)
lacks or holds twice, and records that changed since the set was written. If a
record's version, date or DOI differs, the report can show the saved and current
values (`revision` in `--json`). The
report offers to save missing references or forget changed keys. With
`--quotes`, it looks for each quotation just before a citation in the cited
reference's PDF text, from the first word to the last. If you cite just one
end of a quotation that spans two pages, Ibis suggests the full range.
That suggestion alone leaves the exit code at 0. A range or list that leaves
out one end is wrong. If Ibis can’t find the whole quotation and couldn’t
read a page or file, it reports the check as incomplete and names the unread
PDF pages when known. These findings give exit 1. A manuscript read only in part never
passes. `--json` gives each finding's `problem`, `place` and `key`. The report
holds keys, page numbers and record details, never the manuscript's or the source's text.

### Correcting pages after a source is replaced

```sh
ibis correct-pages brief.md --file library.bib
ibis correct-pages brief.md --file library.bib --apply 3f9c0a7be21d4486 --to brief-pages.md
```

Use this when an exhibit or another source comes back with pages inserted.
First attach the replacement as the reference's only version. The first
command looks up each quotation just before a citation in the attached file
and prints a correction, with its ID, for every page that moved. It writes
nothing. The second command makes the corrections you name with `--apply`, and
only those, in a new file. Repeat `--apply` for each one you checked. There is
no way to apply them all at once.

Ibis offers a correction only when the whole quotation is in one place, on a
page whose printed number no other page of that file has. It lists every other
page citation it couldn't confirm, with the reason: no quotation beside it,
several references in one citation, words found twice, an unread page, attached
versions that disagree, or a page written as a list or an open range (`12ff`).
A quotation needs at least four words, and one with an ellipsis or brackets is
only listed.

Before it writes, Ibis reads the manuscript, library and attachments again. If
one of them changed so that a chosen correction no longer holds, it writes
nothing and you review again. The original is never changed and an existing
file is never replaced. Copies are written for Markdown, Quarto, R Markdown,
LaTeX, Typst, Word and OpenDocument. In Word and OpenDocument files the page
changes in typed markers and in the live citations of Zotero and Ibis, in the
text and in notes. A citation in a text box, one whose words were changed by
hand, and one whose style doesn't print the page last are only listed. Files the
manuscript includes are not reviewed. Keep the copy beside the original, as its
links to other files stay as they are. In the Ibis window, check the document
and choose **Review Moved Pages…**.

### Checking papers cited in code

Write a bracketed Pandoc citation in a Python `#` comment or a Rust `//` or
`/* … */` comment, for example `score = 2  # See [@fen2023, p. 4]`.
Keep each marker on one line when using `#` or `//` comments.
Run `ibis check model.py --file library.bib`, or choose the `.py` or `.rs`
file in **Check Document**. Ibis reads the saved UTF-8 file locally and
leaves it unchanged. It skips code, strings (including docstrings), and
bare tags such as `@param`. It checks each citation against your library
and reports `page-out-of-range` when the recorded numeric range rules out
the cited page. A missing page range leaves the page unverified.

### A reference set

A [reference set](reference-set.md) is a document's records as one CSL-JSON
file that co-authors and build tools share. `ibis cite KEY… --format csl-json`
writes its records, `--file references.json` reads it back as a library, and
`ibis check MANUSCRIPT --set references.json` checks a manuscript against it.
`ibis reference-set references.json --mint KEY` saves a reference under its
existing key. Use `--id` with the item ID from `search --json` to give a
keyless reference a project key. Use `--forget OLD_KEY` to remove an old key
after reviewing a check finding.

`ibis reference-set thesis.docx --collection LIBRARY_ID` shows the Zotero
collection it would make from the references a manuscript cites, and which of
them are not in Zotero. Add the printed `--confirm TOKEN` to make it. The
`--undo TOKEN` printed then moves the collection to Zotero’s trash; its items
stay. A collection someone has renamed or added to since is left alone.

### Entries without a citation key

An entry such as `@article{, title={…}}` is left out of a library, because
nothing can cite it. `ibis bib check refs.bib` names its line, and
`ibis bib fix refs.bib --missing-keys` shows a key for each in the file's own
pattern, never one another reference has, and writes them once you agree. In
the window, **Check Library** names each such entry with **Give It a Key…**.

### A copied paragraph

`ibis carry chapter2.md --from chapter1.md` looks for lines with citations that
stand in both texts, in LaTeX, Markdown or Typst. A paper those lines cite that
the second text's own `.bib` lacks is added to it, with the entry as the first
`.bib` writes it. A key that names another paper there gets a new one, changed
in the copied lines alone; a paper that is there under another key is cited by
that key. Nothing is written until you add the printed `--confirm TOKEN`, and
`ibis bib undo FILE.bib TOKEN` takes both files back at once. In the
window, choose **Bring Citations from Another Text…** after checking the text.
The second text has to name exactly one `.bib`.

### A project's own bibliography

```sh
ibis project thesis.bib vale2024lanterns fen2023clouds --file library.bib
ibis entry vale2024lanterns --file library.bib
```

`project` checks exact keys in the project's bibliography. It
reports in-file, missing, repeated, doubtful or
uncheckable keys. Exit 0 means every key is present; 1 means findings. JSON
includes status and lines. In-file is not proof of matching fields or a
compiling document. A changing/damaged file cannot establish missing keys;
case variants, aliases and data-only entries are not exact matches. A named
source library also enables metadata comparison.

`entry` prints the original BibTeX entry and required strings/dependencies.
It refuses unavailable originals, changed files, repeated keys and missing or
redefined dependencies. A refusal is a finding, as a refused citation is: exit
1, with `ok: true`, `data.outcome: "refused"` and a `reason` in `--json`.
`no-original` means the library keeps no BibTeX source (Zotero, CSL-JSON, RIS
and CSV); `ibis cite KEY --format bibtex` writes an entry from the record's
fields instead, in biblatex's fields for Biber (years before the common era as
ISO years, so 44 BC is `-0043`); [every invented test record](../fixtures/latex/README.md)
compiles that way. Original entries may include private `file`/`note` fields;
inspect them before sharing.

To use the same `.bib` elsewhere, upload it beside an Overleaf document, name it
under Quarto's `bibliography:` or use Typst's `#bibliography("thesis.bib")`.
The check covers only the file you name.

### A `.bib` for Overleaf

```sh
ibis bib export --document paper.tex --file library.bib --to ~/Overleaf/paper/refs.bib
ibis bib export vale2024lanterns fen2023clouds | pbcopy
```

`bib export` writes one `.bib` from the references you name or a manuscript
cites. Entries are sorted by citation key and keep the key their library gives
them, so the same references always give the same bytes. Run it again after
any change: a file that is already current is left untouched, so Overleaf's
Git or Dropbox sync sees no edit, and a changed file is replaced all at once.
Ibis replaces only a file it wrote and nobody changed since: a line at the top
holds a check of the rest. It refuses a `.bib` you wrote or edited by hand. References without a usable key are left out and
reported. Without `--to`, the BibTeX is printed for pasting into Overleaf.

The file follows the project. It is biblatex, with `journaltitle` and `date`
fields and Unicode for Biber, when the manuscript loads biblatex, the kept
file is already biblatex, or a `.bib` library the references come from uses
biblatex fields or entry types. Otherwise it is classic BibTeX: `journal` and
`year` fields, with accents, Greek letters and maths written as TeX commands,
so natbib, BibTeX styles and pdfLaTeX (Overleaf’s default) read them. Text in
scripts TeX has no command for, such as Chinese, stays as written and needs
XeLaTeX or LuaLaTeX. `--bibtex` or `--biblatex` chooses. `ibis pack` writes
its `References.bib` by the same rule and takes the same two options. One export takes up to 100,000 references, within the 16 MiB
bound on one result; past it, export a document’s keys or a smaller list.

If you use Better BibTeX, entries of Zotero references come from Better
BibTeX itself while Zotero runs, so they follow your Better BibTeX settings
(fields to skip, journal abbreviations, postscripts and the rest), and the
file's second line says so. Ibis asks Better BibTeX once per library and
still sorts, keeps and writes the file. Without Better BibTeX, or if its
answer lacks any key asked for, Ibis writes those entries itself. A kept
file Better BibTeX wrote is not rewritten in Ibis's style while Zotero is
closed: open Zotero, or pass `--ibis-entries` to write Ibis's own
entries instead.

### A brief's table of authorities

```sh
ibis authorities brief.md
ibis authorities brief.tex --json
ibis authorities brief.docx --to brief-marked.docx
```

US court rules (FRAP 28(a)(3) and most state rules) ask each brief for a table
of authorities: cases in alphabetical order, statutes and other authorities,
with the pages that cite them. `authorities` reads the brief's own words, since
briefs are typed rather than cited from a library: full case citations, `Id.`,
short forms such as `Vale, 512 U.S. at 106`, `supra`, U.S.C. and C.F.R.
sections, federal rules and the Constitution. It lists each authority with the
lines that cite it, and "passim" for five lines or more. A short form that names
no single earlier citation is listed apart and exits 1; Ibis never guesses it.
Markdown, LaTeX, Typst, plain text, Word and OpenDocument briefs are read; in
Word and OpenDocument the places are body paragraphs.

Only Word knows the pages, so for a Word brief `--to` writes a copy with Word's
own table of authorities fields, the ones its Mark Citation command writes: a
hidden entry field after each citation Ibis traced, and, where a paragraph reads
`[table of authorities]`, a table field per category (cases first, then
constitutional provisions, statutes, regulations, rules and other authorities)
with "passim" at five pages or more. In Word, select all and press F9 to fill in
the pages; without the paragraph, use References > Insert Table of Authorities.
The brief itself is never changed, nothing already at the new path is replaced,
untraced short forms stay unmarked, and a brief that already has these fields
is refused rather than marked twice.

### Trial registration numbers

```sh
ibis trials manuscript.docx
```

ICMJE asks a clinical trial report for the trial's registration number in the
abstract and at the trial's first mention, and journals look it up. `trials`
lists every number with a registry's own prefix (ClinicalTrials.gov `NCT`,
ISRCTN, ANZCTR `ACTRN`, DRKS, UMIN, jRCT, PACTR, CTRI, ChiCTR, KCT, EU CT
numbers, and EudraCT numbers where the text names EudraCT) with the lines or
Word paragraphs that give it. A number whose registry has a fixed length and
that has another, such as `NCT0123456`, is named and exits 1. Nothing is looked
up online.

### Tidying a .bib file

```sh
ibis bib check refs.bib
ibis bib fix refs.bib --key-style author-year-word --document thesis.tex
ibis bib fix refs.bib --journals --protect-capitals --sort
ibis bib replace refs.bib --find 'https?://dx\.doi\.org/' --replace 'https://doi.org/' --field url
ibis bib merge refs.bib other.bib --document draft.md --document paper.tex
ibis bib merge refs.bib other.bib --take vale2024:pages --leave vale2024:note --yes
ibis bib merge refs.bib other.bib --document draft.md --document paper.tex --change-text --revision TOKEN --yes
ibis bib add refs.bib lin2021lantern=lin-lanterns
ibis bib export --from library.bib --document main.tex --to references.bib
ibis bib undo refs.bib TOKEN
```

`check` reads a `.bib` without changing it and reports lines that are not
UTF-8, malformed entries, repeated keys, DOIs and titles, missing required
fields, capitals that BibTeX styles would lower-case, and keys that break the
file's usual key pattern. Exit 1 means findings.

The other actions show what they would write as a unified diff (`--- a/refs.bib`,
`+++ b/refs.bib`, `@@` hunks, coloured on a terminal) with one summary line,
then ask before writing; `--yes` writes without asking. `--json` returns the
same change set: each entry added, removed, changed or moved, field-level
before and after, the diff and a `confirm` fingerprint to send back as `apply`.
A file that changed after the preview is refused. Each write returns an Undo
token that restores the exact bytes while the file still matches that write.

`add CITED=SOURCE` writes a reference from the open libraries (SOURCE, its
citation key) as a new entry under CITED, the key a manuscript already cites,
so a citation typed by hand or pasted from a co-author resolves without
touching the manuscript. It never changes an existing entry and refuses a key
the file already has.

`fix --key-style` renames keys to a pattern and names the documents (`--document`)
that cite each renamed key; keys named in BibDesk or JabRef groups are kept.
`--journals` gives a journal written several ways the file's most common
spelling, `--protect-capitals` braces words in titles with inner capitals,
such as `{DNA}`, and `--sort`
orders entries by key, keeping cross-referenced parents last. `replace` applies
a regular expression to the chosen fields only.

`merge` compares your list with the one you got back. Each line starts with
a key for a new reference or your key and a field name for an existing one.

```text
[x] okafor       Okafor 2019 / New: Salt roads of the north
[x] fen:volume   Fen 2023 / Volume 12 added
[ ] fen:pages    Fen 2023 / Pages 401-420, theirs 401-422
Wren 2016 is only in yours. It stays.
```

New references and values for empty fields start ticked. When both copies
have a value, yours stays unless you choose theirs. For example,
`--take fen:pages --leave okafor` takes the longer page range and the volume
and leaves out the new reference. Repeat either option for more lines.
`[-]` marks a value Ibis can’t safely take, such as two different offers for
one field. If your entry gives a field twice, Ibis shows both values and
leaves them alone. A bad choice stops the whole write. Ibis never drops a reference
or a field just because it’s missing from their copy. It counts references
that differ only in how the same content is written.

When choosing from a previous run, pass the `--revision TOKEN` it showed
with the same files in the same order. If any file changed, Ibis refuses
the write and shows a fresh preview when it can. Without this option the
command starts a new review of the files as they are now.

In `--json`, `data.review` holds `revision`, `lines`, `only_yours`,
`formatting_only`, notes and the optional text change. Each line carries
a numeric `id`, a readable `choice`, its `label`, `kind`, values, `available`,
`default_taken` and `taken`. Repeated values appear in `occurrences` and
changes to inherited values appear in `effects`. In engine requests, send the numbers in
`take` and `leave` with the preview’s `revision`. This distinguishes a
reference named `x:note` from the note on `x`. To write, send the same choices
and the resulting `changes.confirm` as `apply`. A stale review returns
`refreshed` with the new defaults.

Taking a `date` replaces the separate year, month and day fields. Taking one
of those parts splits your date and keeps the parts you did not choose. If
the result would be February 31, Ibis refuses the change and tells you to
take the day too (`--take KEY:day`, also shown in JSON as `also_take`). Ibis
writes out abbreviations from the other file. A month such as `mar` stays a
word unless your file redefines it at that entry, in which case Ibis writes
the month number.

If an addition changes a value that one of your references inherits,
Ibis shows both values and leaves the line unticked. This includes adding
a field to a parent. If a chapter needs
a parent you left out, Ibis names the missing choice in `also_take`.
It looks up the exact spelling first and ignores case only for a unique match.

When one key names two works, your work keeps the key. The other work gets
a free key. Ibis also keeps a key free if an entry already points to a
missing parent under that key. Aliases in `ids` count as keys in both files.
Ibis leaves a conflicting alias off an added entry and names the key to use
instead. It refuses to take `ids` if that would give a key two owners or drop one of yours. A
repeated key in your file stops the merge only when a link, a duplicate or
a chosen field needs that key. The refusal names the key (`key` in JSON).

If both files have the same work under different keys, Ibis keeps yours.
When an incomplete entry could describe two different works, such as two
volumes of the same title, Ibis keeps all three entries and lists their keys
in `separate`. This also applies to works added in the same merge.

For a shared key, Ibis shows both works and their file and line. Their
text still uses the old key. Give `--document TEXT` for each of their
texts to see where it occurs. The preview lists the citation count and
locations in `renamed` and shows each changed line once in
`review.text.lines`. Keys in their text match exactly, including case.
If Ibis can read a citation but can’t safely edit it, it names the place
and refuses the whole text change.

Even with `--yes`, the texts stay untouched unless you also choose
`--change-text`. It updates the citations shown in their Markdown, LaTeX
or Typst files after you confirm. Ibis checks the files before writing,
then saves the bibliography first so the new keys exist before any text
uses them. One `ibis bib undo FILE TOKEN` command, with the bibliography as
`FILE`, takes the bibliography and the texts back together while all of them
are as the merge left them. Ibis keeps the Undo of the 20 most recent changes.

The files change together. If one can’t be written, Ibis puts the others
back and changes nothing. If Ibis or the computer stops halfway, it does so
the next time Ibis starts or `ibis bib` runs. Until then it saves nothing over
those files. If a file can’t come back, for example because its drive is lost,
`ibis bib undo FILE --keep-files` ends the merge and leaves every file as it is.
In the Library, choose **Keep Files as They Are**.

Undoing just the .bib can leave a missing key in their text. Use `ibis check` to find it.

`export --from FILE --document D` writes only the entries a document cites, with their
strings and cross-referenced parents, sorted by key, so the same document
always gives the same `references.bib` to upload beside an Overleaf project.
BibDesk groups, `@comment` blocks and JabRef group metadata are kept byte for
byte.

### Attachment text

```sh
ibis attachments vale2024lanterns --zotero
ibis read vale2024lanterns --pages 3-5 --zotero
ibis find vale2024lanterns "brass lantern" --zotero
ibis quote vale2024lanterns "brass lantern" --zotero
```

`attachments` lists a reference's attachments: an id for each, its title and
type, and whether Ibis can read its text. `read` prints at most five pages or
32 KiB, each page marked; `next` in `--json` (or the last line) says how to
go on. `find` prints at most ten passages of about 400 characters that
hold the words, ignoring case and line breaks, with their pages. With
`--keys` it prints the citation key and the printed page to cite, one line
per page, for `cite --keys-from`; a note says when the PDF doesn't give one.

If Ibis could not search some pages, it says how many. It lists up to five
runs of missing PDF pages, such as 2–7 and 10. For more runs it gives the
count alone. The warning goes to standard error with `--keys` and appears in
`notice` with `--json`.

To locate a quotation in a replacement edition, run
`ibis find vale2024lanterns "The lanterns guide every ship" --quotation`.
Use the citation key or a current attachment ID. The old ID stays retired.
The results put exact wording first and show each occurrence in context.
A quotation can span two consecutive readable pages. In `--json`,
`pdf_page` names the first and `last_pdf_page` the second. Ibis reports
`cite_page` and `last_cite_page` only for verified printed labels.
For four or more words, Ibis also looks for one word added, omitted or
changed. Differences in case or punctuation can also give an approximate
match. In `--json`, each passage has an `exact` flag. Compare the passages
before choosing one. This search leaves your original citation alone and
cannot be combined with `--keys`.

`quote` finds the exact words together on one PDF page and prints them in
quotation marks followed by the citation. It keeps the PDF's wording and
case, joins wrapped lines and words split by line-end hyphens, and expands
ligatures. APA is the default. Use `--style` to choose another CSL style.
If the words occur on several pages, pass `--pdf-page` to pick one. From a
`find --json` match, use its `quote` and `pdf_page`.

The page notice goes to stderr. If the printed page is unknown, stdout
contains the quotation alone. Check the printed page and pass it with
`--page LABEL` to add the citation. In `--json`, `text` holds the combined
quote and citation when ready, and `cite_page` reports the PDF's own
verified printed label, if it gave one.

Ibis reads and packs attachment files inside the `.bib` library’s folder,
Zotero’s storage folder or Zotero’s base folder by default. To allow files
anywhere on this computer, turn on **Read attachment files outside library
folders** in Settings › Libraries (`attachment_text_outside_library` in the
settings file). The app, the CLI and AI apps follow it at once. Opening or
revealing a file yourself from the picker works wherever the file is, when it
is a document (not an app or script).

Text comes from two places. For a Zotero attachment Zotero indexed, it is the
text Zotero keeps: while Zotero runs, Ibis asks Zotero for it; while Zotero is
closed, it reads Zotero's text cache from the attachment's storage folder,
with the page counts from its private copy of the database. Zotero's pages
count only when the text's page breaks match the number of pages Zotero
recorded; both indexed and total counts must be present and equal. A PDF
with no such index, or with only part of the file indexed, and a `.bib`
file's `file` attachments that are PDFs, are read by Ibis itself:
`ibis` starts a short-lived copy of itself that gets the opened file and
nothing else, neither its path nor your environment, reads it with PDFium in at
most ten seconds and gives each page's text. It may use at most 2 GiB of memory, and on Linux
3 GiB of address space; a PDF that needs more is `too-large`. The desktop app never
parses a PDF. Nothing is written, and the text stays in memory for the one
command.

Ibis reads only a regular file on this computer of at most 256 MiB and 10,000
pages that starts as a PDF: never a link, a file on a network or FUSE mount,
or an online-only file not yet downloaded. A Zotero file is looked for in its
storage folder, or at a linked file's full path; while Zotero runs, only in
the data directory Ibis finds on this computer. A file linked relative to
Zotero's base folder (as ZotFile, Attanger and ZotMoov keep them) is read
from the folder Zotero reports while it runs, or from the folder its profile's
settings name while it is closed, and counts as inside the library. A
`.bib` file's full path into a Zotero data directory's storage on this
computer, as Better BibTeX exports write, counts as inside the library too. `attachments` says why a file's text is
not read: `missing`, `not-local`, `not-pdf`, `damaged`, `too-large` or
`timed-out`. `no-text` means the PDF has no searchable text and may be a scan
that needs OCR. Text without known pages is read by `--offset` and has no page
numbers.

`pdf_page` is the file's own page, from 1; use it only to find a passage.
`cite_page`, the printed page to cite, comes only from the PDF's page labels
(`/PageLabels`), such as `xii` or `A-3`: at most 16 letters, digits, `-` or
`.`, and never a label two pages share. With Zotero's text, labels count only
when the PDF has exactly as many pages as Zotero recorded. Otherwise
`cite_page` is null and the printed page is not known; it is never taken from
the file's page number.

An attachment id names one attachment while its library's content stays the
same: reloading an unchanged library keeps it. Changing the library, the
attachment, its indexed text or its PDF file retires the id; run `attachments`
again after a replacement or reindex. A file that cannot be read at the moment
is reported as such, not as a retired id. It holds no path
or file location. Links have no text. In Zotero, EPUB and web snapshots have text only from Zotero's index; Zotero shows
Reindex Item for a file with no text. In `.bib` libraries, plain text, Markdown, Word, OpenDocument,
web pages and EPUB books are read by the document reader, without pages.

AI apps need a separate choice for each library, off by default. In the Ibis
settings file (**Settings › General › More options › Settings file**),
`"attachment_text": ["lib_example_library"]` names complete opaque library
ids from `ibis libraries --json`, including the Zotero profile's identity.
Choosing one profile's personal library or group never opens another profile's.
This choice stays on this computer and out of settings backups. The direct
commands and `ibis call attachments|read|find|quote` use the app's libraries when none
is named and do not need this choice.

### Zotero highlights

```sh
ibis highlights vale2024lanterns --zotero
ibis highlights vale2024lanterns --style chicago-author-date --from 100 --zotero
```

`highlights` prints the highlights, underlines, sticky notes and typed text
you made on a Zotero reference's attachments in Zotero's reader, in reading
order, 100 at a time. Each line has the page Zotero shows, the marked words
with a citation at that page ready to paste (APA unless `--style` names
another), and your comment. Images and drawings are left out. While Zotero
runs, Ibis asks Zotero; while it is closed, it reads its private copy of
Zotero's database. This per-reference list loads only when asked.
In `--json`, `zotero_uri` opens the attachment in Zotero at the highlight, and
`next` gives `--from` for the rest. AI apps get the same list from the
`highlights` tool, only once "Read your highlights and comments" is on for the
app in Settings. It is off by default and needed as well as the library's
Read files permission.

### A pack of references

```sh
ibis pack vale2024lanterns fen2023clouds --pdfs
ibis pack vale2024lanterns fen2023clouds --pdfs --numbered --to "Reading pack.zip"
ibis pack --keys-from keys.txt --style ieee --folder --to pack
ibis check paper.qmd --file library.bib
ibis pack --document paper.qmd --file library.bib --folder --to pack
```

`pack` makes one pack to send someone ([#1953](https://github.com/ibiscite/ibis/issues/1953)).
Use `Reading list.txt` to paste plain text, `Reading list.md` for Markdown
with links, or `Reading list.html` for a browser. The lists use APA unless you
choose another `--style`. Entries in plain text and Markdown end with the
DOI link or, when there is no DOI, the public URL if available.

Give `pack` keys, `--keys-from`, or `--document`. With `--document`, Ibis
uses the same citation markers as `check` and packs each cited reference once.
If Ibis cannot read or resolve the keys, run `check` and fix the findings before
sharing. For LaTeX's `\nocite{*}`, give the keys you want to share.

Give coauthors `References.bib` with the manuscript. Set
`bibliography: pack/References.bib` in Quarto or run
`pandoc --citeproc --bibliography=pack/References.bib paper.md -o paper.html`.
Coauthors only need Quarto or Pandoc to build. To import into a reference
manager, use `References.bib` or `References.ris`. `References.json` is the
pack's [reference set](reference-set.md). For a course reading list
or library reserves system, upload `References.ris`, or `References.csv` in
[Ibis's CSV template](compatibility.md#csv-template). RIS includes supported
references without citation keys and uses the generic `GEN` type for preprints.
HTML and Markdown flag entries omitted from RIS. Ibis omits unsupported
reference types and entries whose contributor names RIS would split. Add `--pdfs` (or `--attachments`)
to include an `Attachments` folder with each reference's files, PDFs and any
other type (EPUB, Word, images, web snapshots), named like
`Aster 2026 - Title.pdf` with the file's own extension. Names suit macOS,
Windows and Linux; two names one of them would take for the same get ` (2)`,
` (3)` in order. A reference picked twice is packed once. Add `--numbered` to
number the reading lists and start each file's name with its reference's
number there, such as `03 Aster 2026 - Title.pdf`, for a course or a reading
order.

A pack accepts up to 1,000 references. Large lists can reach the formatter’s
time limit.

Without `--to`, nothing is written: it lists the files and their sizes, as
the app shows them before saving. `--to` names a new zip file, or with
`--folder` a new folder; a file or folder already there is refused
(`destination-exists`) and never replaced. The zip stores its files as they
are, since PDFs are already compressed, and a pack holds at most 2 GiB.

The reading lists, BibTeX and RIS metadata, and filenames omit library notes, annotations,
links to files on this computer and file locations, including paths into named home
directories. Web links go along as they are, also one whose address gives access to a page
that isn't public; before Ibis sends a pack for you, it names every link with such extra parts.
BibTeX preserves valid citation keys exactly as stored. Attached files are copied
as they are, including anything inside them. They come only from inside the
`.bib` library's folder, Zotero's storage or Zotero's base folder, or from
anywhere while **Read attachment files outside library folders** is on in
Settings › Libraries. They are opened as `read` opens them (a regular local
file, never a link) and at most 256 MiB each. A
reference the style cannot write, one without a usable citation key for
BibTeX, one that could not be safely exported to RIS, or one whose PDFs cannot be added
is named on stderr with exit status 1. The `--json` result gives their
zero-based positions in the selection in `not_in_list`, `not_in_bibtex`,
`not_in_ris`, `not_in_csv` and `without_pdf`. When sharing a manuscript, these positions
refer to `document_keys`. The result lists files inside the pack.
`ibis call pack` and JSON-RPC take the same request, with an absolute
`destination` and, if used, `document`. MCP has no pack tool: `propose_export`
sends chosen references to the picker, where the person confirms the file.
`propose_insert` likewise sends a citation to the picker to insert.

#### Sharing a pack as a link

Ibis runs no sharing service of its own. In the app, **Share as Link** lists
the synced folders on this computer (iCloud Drive, Dropbox, Google Drive,
OneDrive, Box and other File Provider folders), saves the pack there and opens
the system share menu, where that service makes the link. Anyone with such a
link can open the pack, PDFs included.

### Projects

A project saves a name, format and optional `.bib` in `settings.json` (under `writings`). CLI citations use
only an explicitly named project or supplied document context; `--for-app ID`
explicitly uses that app's project and bibliography.

```sh
ibis projects create "Field Guide" --format autocite --bibliography refs.bib
ibis projects list --json
ibis cite vale2024lanterns --file library.bib --project "Field Guide"
ibis cite vale2024lanterns --file library.bib --document chapter.qmd
ibis projects rename "Field Guide" "Revised Field Guide"
ibis projects update "Revised Field Guide" --append-bibliography false
ibis projects update "Revised Field Guide" --style apa --no-bibliography
ibis projects remove "Revised Field Guide"
```

Create requires `--format` or `--style`; update retains omitted fields.
Rename updates app selections; remove leaves files intact. Definitions and
selections stay on this computer, outside backups. Busy or failed saves preserve the old file. Handwritten definitions
need no ID or revision:

```json
{"name":"Thesis","format":"apa","bibliography":"/invented/work/refs.bib"}
```

`--project` conflicts with `--format`, `--style`, `--for-app` and `--request`.
`--document PATH` reads only the supplied Markdown/Quarto document's `bibliography`
and `csl` front matter, using plain or quoted scalars. It selects a unique matching
project; ambiguity refuses. Nearby files, names, titles and URLs never select one.

Only key outputs check the bibliography. When a project has a `.bib`, Ibis
appends missing entries when you cite unless you turn off appending. Undo
the latest append from Ibis's menu in the menu bar or tray. Missing, uncertain or unreadable entries keep citation
text with exit 1. A known conflicting DOI withholds it. `--strict`
returns an error unless a complete current read finds every emitted key
unambiguously. It changes no setting and grants no paste permission.

Project JSON wraps `citation` with `name`, `assessment` (`ready` or `conflict`),
`bibliography` (the check or null) and `source_health`. Conflicts have typed refusals
and no copyable text; strict failures return an error envelope.
`ibis projects schema --json` describes it. Only bibliography file names are shown.
Plain `cite` has no wrapper.

### Receipts and strict citations

Complete citations in JSON, RPC and MCP's `cite` carry `receipt`: ordered opaque record
identities, cite fingerprints, resolved options, source read times/findings,
content hash and formatting versions. Caller snapshots have no source read time;
caller-record receipts list no library reads and have clean `source_health`.
CSL adds the actual language and processor/style/locale bundle digests. Writings
add an opaque definition hash, bibliography fingerprint and successful check time.
Record and annotation identities contain no native keys or paths and cannot
select records later. Receipts describe evidence; they do not archive records
or promise historical recreation.

`ibis cite --strict` returns an error without text for any loss, refusal,
source warning or failed refresh. `--request` accepts the flag or `"strict": true`,
as do RPC requests; MCP's `cite` accepts `strict`. Caller records apply it to
supplied data, including unreadable-field warnings. Writing key outputs also
require a complete current bibliography check finding every emitted key
unambiguously. Strict mode changes no saved setting. Failures have reason
`strict-citation` and exit 3 (`bad-input`), or 5 (`source-unavailable`) for a
failed refresh.

### Output for an app

`ibis cite KEY --for-app ID` reads the app's settings: its selected writing,
then its remembered format, your format for its kind, then a suggestion.
Documents use styles; Markdown, LaTeX, Typst and code editors use key syntaxes.
IDs are macOS bundle IDs or Windows executable names, with or without folders,
on any OS (for example `com.microsoft.Word` or `WINWORD.EXE` suggests APA,
`md.obsidian` Pandoc, `TeXShop` BibLaTeX). `--format`/`--style` stands in for
your usual format of that kind.
Unreadable settings stop the command. MCP's `for_app` follows the same rule.

Clients that show search results can pass the selected item's ID and full
`expected_cite` fingerprint to `ibis cite --request --for-app ID`. Leave
`output` out of the JSON so Ibis supplies the app's format. The command
checks the selection against the same library snapshot it uses to cite.

JSON adds `destination`: app, known `name`, `output`, `from` (`writing`, `app`,
`yours` or `suggestion`), selected `writing`, and `delivery` (`paste` or `copy`
with its reason, with pasting on and permitted). Writing citations put this
under `citation.destination`. This describes policy, not a paste action.
Plain output remains the citation with a stderr note.

## Shared local engine

`search`, `show`, `cite` (including `--records`), `libraries`, `project`,
`entry`, `attachments`, `read`, `find`, `quote`, `pack`, `styles`, `outputs`, `schema`
and `call` use a shared background engine. `ibis mcp`, `sources keep`,
project edits and settings imports use it too. Each invocation applies its
own library flags. Ibis starts the engine when needed and stops it 60
seconds after the last client disconnects.

`ibis daemon` is the internal entry point. A same-user local socket or named
pipe connects the clients. Commands run in their own process if the engine
is busy, its connection deadline expires, or it cannot start. This also
covers Linux sessions without `XDG_RUNTIME_DIR`. If the engine stops during a
command that only reads (or `bib export`, which writes the same bytes again),
the command runs again on a new engine or in its own process. A command that
changes something says the engine stopped, since it may or may not have
finished. Every channel shares
the endpoint. A newer build can replace the daemon, and an older CLI or MCP
client uses its own engine when it meets an incompatible newer daemon. An
MCP client keeps its session and handles requests it has yet to send.
[Architecture](architecture.md#warm-local-engine)

`ibis serve --stdio` runs its own engine for programs that use the stdio
contract. `ibis toggle` continues to talk to the desktop app. `ibis doctor`
and `ibis sources check` independently inspect the sources they report.

## JSON-RPC server

`ibis serve --stdio --file refs.bib` uses JSON-RPC 2.0 with LSP
`Content-Length` framing. It sends library-change notifications and handles
`$/cancelRequest`, including queued work. Requests execute in order behind
an eight-request queue. Arrays receive Invalid Request, not batch execution.
Errors put Ibis codes in `error.data`; stdout contains only protocol frames.
If libraries fail at startup, it writes a framed error and exits.

Every method in `ibis schema` is served. Replies are written whole or not at
all. Frames over 1 MiB get a parse error and stop the server; invalid JSON
in a complete frame gets a parse error and reading continues. At EOF, read
requests finish before exit. Process exit codes do not apply per request.

## AI agents (MCP)

**Settings › AI Apps** and `ibis agents` manage the same connections.
The pane shows the current status for each app Ibis finds. Select its button
to connect or remove Ibis, or review and replace a stale or different
file-backed entry. Claude Code uses its own command to repair or replace an
existing connection. For an unlisted MCP app, use **Copy Manual Setup**.

```sh
ibis agents setup            # asks first
ibis agents status           # which apps have Ibis
ibis agents remove           # undo; other servers stay
```

Setup finds Claude Code, Claude Desktop, Codex and the ChatGPT desktop app,
Cursor, VS Code, Google Antigravity, Gemini CLI, Devin Desktop (Windsurf until
2026), LM Studio, Zed and Cline, using `ibis mcp --app-libraries`, and lists what it would write where before it asks.
Claude Code uses its own `mcp add` command. Codex, its IDE extension and the
ChatGPT desktop app share `~/.codex/config.toml` (or `$CODEX_HOME`), which gets
one `[mcp_servers.ibis]` table, keeping its comments and other servers. VS Code
gets Copilot's `~/.copilot/mcp-config.json` (or `$COPILOT_HOME`) with every
tool on. Other apps get a JSON merge that preserves other servers and settings.
Ibis keeps a private `<file>.ibis-backup-N` for each direct edit to an
existing file. A `<file>.ibis-lock` serializes Ibis writes to that file. Ibis
refuses links, unreadable files and changes based on an outdated connection.
Claude Desktop, Antigravity, Devin Desktop, LM Studio, Zed and Cline need a
durable full CLI path. The Ibis plugin
already connects Claude Code, so setup adds nothing there.

Status reports `connected`, `not-connected`, `stale`, `different` or
`blocked`; `stale`, `different` and `blocked` exit 1. Setup repairs its own
stale path without a replacement question, reporting `replaced` and the diff.
Different entries require agreement or `--replace`; removal takes out only
setup’s own entry, including a stale path. Scripts use `--yes`; `--dry-run`
changes nothing and shows each file and entry.

For any other app, follow the [assistant setup guide](https://ibiscite.org/setup),
or paste this prompt into your assistant:

```text
Set up Ibis for me: https://ibiscite.org/setup
```

`ibis mcp --file refs.bib`, or `ibis mcp --app-libraries`, serves these tools
over stdio. Reading tools change nothing; the tools that add or propose are
listed under [Adding references](#adding-references) and below. A tool is named
as its command is: `bib_check` is `ibis bib check`, `attachments` is
`ibis attachments`. The personal `ibis index-status` command reports progress
across all libraries. AI apps cannot see this queue.

| Tool | Input and result |
| --- | --- |
| `libraries` | No input; each open library's `id`, `name`, `kind`, `references`, whether references can be added (`can_add`) and its `problems` in words with their lines, at most 25 of `problems_total`; and the `projects` that take additions. Never a path. |
| `search` | `query`, optional `limit` (1–25, default 10), `shorthand` for a signal and locator; short hits with checked `ref` values, `complete` and `source_health`; shorthand adds `cited_with` and `searched_for`. Read `closest_passages` as suggestions only. Never send `near_page` to `cite`. |
| `show` | `ref`; bibliographic fields and `source_health`. |
| `cite` | Items with `ref` and optional locator/affixes/author omission and `quotation` (which needs a locator), or caller [records](#records-you-send); a key or template `format` or any CSL `style`, locale, form, order, optional `for_app` and `strict`; citation text, notices, losses, warnings, `source_health` and the receipt. |
| `check` | A manuscript's `text` and its `kind` (`markdown`, `quarto`, `latex` or `typst`), or the absolute `path` of a saved `.md`, `.qmd`, `.Rmd`, `.tex`, `.typ`, `.docx` or `.odt` file; optional `set` (a [reference set](reference-set.md)'s records); `settled`, citations and keys read, and each finding with its `place`, `key` and `problem`, at most 200, and, when available for a changed record, the saved and current version, date and DOI in `revision`. A path is read under the local-file rules and its text never comes back; words in a broken citation that no key could be are left out, leaving their place. Quotations cited without a locator are named; looking quotations up in PDFs is `ibis check --quotes`. |
| `bib_check` | The absolute `path` of a saved `.bib` file; at most 200 findings, each with its `code`, `line`, `key` and `field`, and `more`. The file is never changed. |
| `styles` | Optional `query`, `limit` and `offset`; matching styles and total; without a `query` also the locales. |
| `verify` | Citations or a reference list as `text`, optionally `online` to look up its DOI, arXiv number, PubMed ID or ISBN; each checked against the library, with a `message` and never an added reference. |
| `attachments` | `ref`; the reference's attachments, each with an `id` for `read`, `find` and `quote` and whether its text can be read. |
| `read` | `attachment`, optional `first_page`, `last_page` and `offset`; at most 5 pages or 32 KiB, each with `pdf_page` and `cite_page`, and `next`. |
| `find` | `attachment` and `query`; up to 10 passages, each with `pdf_page`, `cite_page` and the matched words in `quote`. `complete` says whether there are more matches. `notice` names pages left out of the search. |
| `index_pdfs` | Takes a `ref` and queues its local PDFs for text indexing. Reports `queued`, `already_queued_or_indexed` and `unavailable` for that reference alone. Use `attachments` later to check each file’s text availability. |
| `quote` | `attachment` and `quote`, with optional `pdf_page`, `page` and `style`. Returns the quote, its pages, a notice and paste-ready `text` when the printed page is known or the person supplied it in `page`. |
| `page_image` | `attachment`, `pdf_page` and optional `width` (200 to 1600 pixels, 800 by default); the page as a PNG image, for figures, tables, equations and scans. Listed only where Ibis can draw pages; on Linux that takes Poppler. |
| `attachment_file` | `attachment`; the attachment's whole file, of any type and at most 16 MiB, as an embedded resource with its media type and a name made from its title. |

`attachments`, `read`, `find`, `index_pdfs`, `quote`, `page_image` and `attachment_file` are listed only when the person lets AI apps
read attachments from an open library, and they answer only for such a
library. The same choice covers text, page images and whole files, and no
answer holds a path or file location. The choice is per library, off by default, and kept in the app's
settings as `"attachment_text": ["lib_example_library"]`, using complete
library ids from `ibis libraries --json`, including the Zotero profile;
it stays on this computer and is not part of a settings backup. The modern
`tools/list` result is private and expires immediately so a fresh listing
reflects the current choice. A call to a disabled attachment tool points to
the permission in Ibis settings. When files are attached, `show` reports
`files_readable` and includes the `files` count only with permission.
While the person has paused Ibis for AI apps, the tools stay listed and
each one answers that it is paused, as do the start instructions, so an app
never takes Ibis for gone and cites from memory.
The `ibis attachments`,
`ibis read`, `ibis find` and `ibis quote` commands do not need this choice.

Search is the door to the library. With it off, an app keeps only the tools
that work on what it sends itself, such as `lookup`. It
can't add, propose, or read a PDF or highlights either, because those answers would tell which
references exist.

`highlights` is listed only when the person has also turned on "Read your
highlights and comments" for the app that is asking, or for manually
configured apps. That choice is per app, off by default, stays on this
computer and ends when the app is disconnected. The `ibis highlights` command
does not need it.

From a client's prompt list or slash menu, choose `cite` (a `reference`, by key
or words, and an optional `style`), `check-manuscript` (the manuscript's `kind`)
or `check-claim` (a `claim` and an optional `reference`). The last asks the app
to compare a statement with the exact words on a source page. Ibis checks
the wording. The app interprets the passage and should tell you what it
couldn't check. Choosing the prompt grants no access to files.

Choose `evidence-table` with a `question` and optional `sources` to compare
observations. For example, ask “How much water did each trial save, and over
what period?” The app should keep the value, unit and conditions together.
Save the numbered source entries as JSON beside the table. Each keeps the value,
unit, conditions, exact words, `pdf_page` and printed `cite_page` of one row:

```json
[{"row": 1, "source": "Invented tides", "citekey": "lee2026", "conditions": "at dawn",
  "value": "30", "unit": "litres", "attachment": "att:…", "pdf_page": 2,
  "cite_page": "417", "quote": "The tank held 30 litres at dawn."}]
```

Later, `ibis preview --evidence rows.json --row 1` opens that passage in Ibis
without the AI app. It needs no AI access, since nothing is sent; the setting
for files outside library folders still applies. To revisit a row in the AI app, in the
same library, pass its `attachment`, `pdf_page` and `quote` back to `quote`,
then use `read` with that page as both `first_page` and `last_page`. A changed
library or file can invalidate an attachment ID. Check the source again
before using the row. The table is produced by the client and can contain
mistakes even if the wording matches.

`completion/complete` offers
style ids from every official CSL style and the supported manuscript kinds.
It reads no library, so the prompt sends the agent to `search` for the reference.

Each answer's `structuredContent` holds the full result. Its text is a short
summary for the model instead of the same JSON again: one `ref · authors ·
year · title` line per hit, each notice, loss and warning in words, and any
library notes. For `cite`, the first line is `Citation:` and the citation as
one JSON string, so a title cannot start a line and imitate a warning.
Receipt, bibliography and delivery advice are named in that summary too.
The common styles are accepted as
`format` too, but the schema lists only key syntaxes; `styles` finds the rest.

Refs contain identity and a short content check; changed records are refused.
When a key is missing or shared, the ref uses an opaque digest. It contains no
native record key and remains usable with `show` and `cite` in the open snapshot.
Unknown arguments fail. Failed library startup leaves MCP running with an
explanation on each library-dependent tool. Library text carries provenance
marking it as data, and source-health notes report incomplete/stale results.

Supported protocol revisions are `2026-07-28`, `2025-11-25` and `2025-06-18`.
The newest uses per-request metadata and `server/discover`; older clients use
`initialize`. Unsupported explicit revisions are refused; initialize negotiates
an available legacy revision. Each input line can hold up to 1 MiB of JSON.
A malformed or oversized line gets one error and the next line can proceed.
Give each outstanding request a distinct ID, including pings. Tool calls run
in order. A `notifications/cancelled` notification with `params.requestId`
withdraws that request. Check `additions` before retrying an addition, since
cancellation can arrive after Ibis has recorded it.

A `cite` item marked `quotation` with no locator is refused, telling the agent
to ask the person for the page, and so is a quotation whose format or style
cannot print its locator. A `2026-07-28` client that offers form elicitation
is asked instead, once the rest of the request has been checked: the answer is
`input_required` with one form per such item, naming the work from the
library, and its retry cites with those pages. An unanswered form is asked
again; a declined one leaves the refusal. The request state holds a digest of
the original arguments, which every retry repeats, and the answers so far; an
answer never replaces a locator the agent sent. Prefixes and suffixes are at
most 1,000 characters, since every answer's receipt repeats them.

Every tool sets `_meta["anthropic/maxResultSizeChars"]` to the answer bound, so
Claude Code keeps a whole answer in the conversation instead of saving answers
over 50,000 characters to a file. The first answer, to `server/discover` or
`initialize`, names the server with its icons inline as `data:` URIs, so no
client fetches them from the network.

MCP excludes notes, source paths, local links and credentialed addresses, and
gives highlights and comments only through the `highlights` tool. A dead link check
of a manuscript or library leaves out addresses that aren't public and says how many.
The online tools check a file only when the person chose it as a library or
project file, or when it is in or below the folder of one they chose. Bibliographic field overrides in Extra still count as fields.
Search/show remove markup and unsafe invisible characters; cite returns the
printed citation. Values and answers are bounded (256 KiB per answer). Raw
CLI search/show JSON uses a different projection. With Online actions enabled, identifier lookup can contact the catalogue. An AI client can send received data to its own service.

The repository's [plugin](../plugins/ibis/skills/ibis-cite/SKILL.md) supplies
MCP configuration and a citation skill for Claude Code/Codex. Its server entry
is the one `ibis agents setup` writes. It requires `ibis` on PATH and does not
install the executable. It reads app libraries,
stops if MCP is unavailable and requires confirmation of partial/typo matches.
The skill directory can also be copied to a client's skill folder. The server
serves the same `SKILL.md` itself with the MCP Skills extension
(`skills/list`, `skills/get` and `resources/read` of
`skill://ibis-cite/SKILL.md`), so a client that supports it, such as Claude
Code in a terminal, offers `/ibis:ibis-cite` without the plugin. Marketplace
or directory approval is not established by the repository configuration.

Hosts with MCP Apps show `search` and `cite` answers in a card
(`ui://ibis/card.html`): pick a hit to cite it, switch the style or between an
in-text citation and a reference entry, and copy the result. The card asks for
no network and only for clipboard writing; it shows library text as text, never
as markup. Every other client gets the same answers as text and
`structuredContent`.

### Online tools

With **Online actions** on, MCP offers `lookup` and `check_identifiers`, and
`retraction_check` (Crossref), `open_access` (Unpaywall, with its email) and
`suggest_names` (ORCID) while that service is on. Use them when the person
requests the action. `check_identifiers` and `suggest_names` suggest changes and
write none.

A check takes one argument: `identifier` for a DOI, `path` for a saved
manuscript or `.bib` file, or `library` for an id from `libraries`. With none it
checks every open library. The two that suggest changes take no `identifier`,
and only a `.bib` file as `path`. An app that may not search the library is
offered `identifier` alone.

Use `add_reference` with a catalogue identifier to propose a reference for
review. See [Privacy](../PRIVACY.md#network-and-diagnostics) for what leaves the
computer.

### MCP Bundle and Registry listing

Numbered releases include an [MCP Bundle](https://github.com/modelcontextprotocol/mcpb)
for each packaged platform. The Apple silicon bundle is `ibis-mcp-macOS.mcpb`.
It includes the release’s `ibis` command, licence and notices, icon, and
[manifest](../plugins/ibis/mcpb/manifest.json). Opening it in Claude Desktop
sets up `ibis mcp --app-libraries` without a manual configuration edit.

The [Release workflow](../.github/workflows/release.yml) verifies the published
bundles and registers them as `io.github.ibiscite/ibis` using GitHub OIDC.
Its generated `server.json` lists the SHA-256 of each bundle so clients can
check their downloads. Nightly publishes the app and CLI.

To build the Mac bundle from a numbered release’s CLI archive:

```sh
node scripts/mcpb.mjs bundle ibis-mcp-macOS.mcpb VERSION ibis-macOS-Apple-silicon.tar.gz
```

Settings backup/restore instructions live in
[moving to a new computer](moving-to-a-new-computer.md).

### Adding references and proposing edits

Apps can propose references by default. Turn this off per app in
**Settings › AI Apps**. Every new reference and every change to a project waits for
you to choose **Add** in Ibis, even when Online actions finds a catalogue
match. Open **Settings › AI Apps › Review** to compare waiting requests and
their destinations. Decide in any order. **Don’t Add** declines just that
request. Closing the list leaves unanswered requests pending. MCP cannot approve a request,
edit an item or remove one. Ibis checks permission and duplicates again
when you confirm. If the library can’t be written then, the request stays
for you to try again.

| Tool | Input and result |
| --- | --- |
| `add_reference` | `identifier` (DOI, arXiv, ISBN or PubMed), optional CSL-JSON `fields` and the `library` id from `libraries` when several can be added to. Returns an addition ID and status. |
| `additions` | No input; what became of the connected app’s recent additions. |
| `propose_edit` | The complete `ref` from search, a `field` of `title` or `year`, and the new plain-text `value`. Returns a request ID. |

An ability that is open to apps has a tool of its own too, named after it.
It takes one of the `projects` from `libraries`, or existing `refs`, as it needs.

For a connected app, turn on **Propose edits to this library** in its
**AI Apps** settings. The permission applies to the selected BibTeX library.
Send one request per change to an existing literal title or four-digit year.
In **AI Requests**, compare the field as written with its proposed replacement.
Choose **Apply Edit** or **Decline** for each request. Ibis refuses a changed
entry. After applying, choose **Undo** while the file is unchanged, or **Keep**
to finish. Undo multiple edits in reverse order. Only the last 20 changes can
be undone.

If a proposal includes a `wikidata` field, a catalogue match on another
identifier alone leaves the supplied record unverified for review. Zotero
additions with a Wikidata ID require an item type that supports Extra.

MCP and the desktop app use one journal. `ibis proposals list` lists requests,
`ibis proposals show ID` displays a request or receipt, and `ibis proposals
reject ID` declines a pending request. JSON errors include the reason and
recovery action. After approval, **AI Requests** in the Ibis window lets
you keep an addition or remove it if it’s still unchanged.

BibTeX additions are appended atomically, tagged in `keywords` and backed up.
Zotero uses the local API after you choose **Ask Zotero** in **Settings › Libraries**.
Zotero adds both a tag and collection named Added by AI. Authorize that
connection separately from confirming each addition. The system password
store keeps reusable credentials on the device. MCP needs only the target
library ID. Keep keys out of tool arguments and client configuration.
