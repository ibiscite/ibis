# Command line reference

`ibis` searches libraries and prepares citations without the desktop app.
`ibis --help` and `ibis COMMAND --help` describe the installed version.

## Templates, identifiers and saved links

```sh
ibis cite atlas-study --file fixtures/bookmarks/invented-references.json --format markdown-link
ibis cite atlas-study --file fixtures/bookmarks/invented-references.json --format wikipedia
ibis search 'RFC 999999' --file fixtures/bookmarks/invented-references.json
ibis search aurora --source bookmarks=fixtures/bookmarks/invented.html
```

`ibis outputs` also lists `url` and `developer`. In search, paste a DOI, PMID,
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
the DOI resolver or public URL. Optional `require` lists fields that every
rendered record must have. Choose `plain`, `markdown`, `html`, `wikitext`
or `latex` escaping for inserted fields. Malformed files are skipped.

## Install

The Mac app includes the matching `ibis` command. Install a standalone copy
to use `ibis` from your terminal and run `ibis agents setup` for your AI apps.
See [AI agents](#ai-agents-mcp).

Standalone downloads, Homebrew and winget remain available. Download the CLI
archive for Apple silicon or Intel from a [release](https://github.com/ibiscite/ibis/releases/latest) or
[Nightly](https://github.com/ibiscite/ibis/releases/tag/nightly). The
[0.3.13 release](https://github.com/ibiscite/ibis/releases/tag/v0.3.13) has the Windows and Linux archives. Unpack it onto PATH. From a checkout:
`cargo run -p ibis -- --help`.

With Nix on Linux or macOS (x86_64 and aarch64),
`nix profile add github:ibiscite/ibis` installs the CLI and shell completions.
See [Nix installation](nix.md) for version pins and declarative configuration.

The standalone macOS CLI is unsigned; the bundled command follows the app's
signing. If a trusted standalone download is quarantined,
`xattr -d com.apple.quarantine ibis` removes that attribute.
Bash, zsh, fish and PowerShell completions and an fzf recipe are in the
[terminal kit](../crates/ibis-cli/README.md).

## Libraries

| Option | Reads |
| --- | --- |
| `--file PATH` | A [supported file](compatibility.md#library-files); repeat for several. |
| `--zotero` | Local Zotero personal library, open or closed. |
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
([compatibility](compatibility.md#a-folder-of-pdfs)); it is the only command
that writes a library file without a proposal, and only that one file.

Without explicit libraries, `search`, `show`, `cite`, `libraries` and `call`
of the first three use the app's choice. Stable settings take precedence;
Nightly is used when only it has settings. Missing, damaged, newer or unusable
settings fail without backup or other-channel fallback. `serve` and `mcp`
use app libraries only with `--app-libraries`.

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
`--style` selects any bundled CSL style. Bibliography entries use
`--bibliography` with a style. With no command at a terminal, Ibis prints a
start guide; without a command in a pipe, it reports a usage error.

To cite a moment in a video or audio recording, give its key and a timestamp
such as “12:34” or “1:02:03”. Add the time after the title in
`search --shorthand` to find the recording and pick up its timestamp.
If the selected format cannot include the timestamp, the citation is refused.

```sh
ibis search "Coastal Field Film 12:34" --shorthand --file media.csl.json
ibis cite coastal-video --locator 12:34 --style apa --file media.csl.json
```

The picker, CLI and MCP use the same query. Combine words and quoted phrases
with `a:` (author), `t:` (title), `j:` (journal or container), `k:` (key), or
`#tag`. Use `y:2021`, `y:2019..2021` (inclusive), or `y:>2018` for years.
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
words. A repeated collection name searches every match and shows each
library, parent and key. Use the key to pick a collection. A collection filter
matches references filed directly in that collection. The MCP `search` tool
takes the same filters as `tag` and `collection`.

If two libraries share a collection key, use `LIBRARY/KEY` with the library
ID from the JSON result.

```sh
ibis search --zotero --tag maps --collection Reading
ibis zotero-link --zotero atlas2026
ibis zotero-link --zotero atlas2026 --pdf --page 3
```

`zotero-link` prints a link you can open in Zotero. To choose among several
PDFs, pass `--attachment` with the Zotero attachment key. Count pages from the
start of the PDF when using `--page`.

For a reference without a citation key, pass `--id` with its
`item.object.data.id` from `ibis search --json`. Turn on **Allow other
applications** in Zotero's Advanced settings to search a running Zotero.
Better BibTeX is optional.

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
spaces and ignores blank lines and lines starting with `#`. Order and
duplicates are kept. `--keys-from -` explicitly reads stdin; when stdin is
a terminal, stderr says it is waiting for keys and to end with Ctrl-D.
Positional keys, `--request`, `--records` and per-key options conflict with
`--keys-from`. Input is at most 1 MiB and uses the existing citation item
limit; an unknown key or a refusal still withholds the whole citation.

<!-- Generated by node scripts/gen.mjs from the command line's own options. -->
### Every option

The options each command takes, as `ibis COMMAND --help` lists them.

**Every command** also takes:

| Option | Does |
| --- | --- |
| `--json` | Print the versioned JSON envelope, including errors and findings |
| `--color WHEN` | Colour human output: auto, always or never; auto respects each terminal, NO_COLOR and TERM |
| `--width N` | Use N columns for human terminal output instead of the detected width |
| `--contract VERSION` | The JSON contract version your client expects; one this Ibis does not speak is refused |
| `--zotero` | Read the local Zotero personal library, open or closed |
| `--app-libraries` | Read the libraries chosen in the Ibis app, read-only; search, show, cite, libraries and doctor do this when no library is named |

**`ibis libraries`**: List the libraries and their warnings

**`ibis search`**: Find references

| Option | Does |
| --- | --- |
| `--explain` | Print how the query was parsed to stderr |
| `--keys` | Print only citation keys, one per line in rank order |
| `QUERY` | Words, quoted phrases, or filters such as a:, #tag, in:, y: and sort: |
| `--tag NAME` | Search references with this Zotero tag |
| `--collection NAME_OR_KEY` | Search references in this Zotero collection |
| `--limit N` | Return at most N results, from 1 to 1000 |
| `--shorthand` | Read a signal before the words ("see") and a page after them ("417"), as the picker does |

**`ibis show`**: Show one reference

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |

**`ibis zotero-link`**: Print a link to a reference or PDF in Zotero

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |
| `--pdf` | Link to the reference's PDF |
| `--attachment KEY` | Choose the PDF by its Zotero attachment key |
| `--page N` | Open at the file's own page, counting from 1 |

**`ibis cite`**: Write a citation

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys, in the order they appear in the citation |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments |
| `--request` | Read the whole request from stdin as JSON; see: ibis schema cite |
| `--records` | Cite every CSL-JSON record in the array on stdin, with no library; see: ibis schema records |
| `--format FORMAT` | Output to write: a key syntax, a template or a common style [default: pandoc]; list them with: ibis outputs |
| `--style STYLE_ID` | Format with any CSL style instead; list them with: ibis styles |
| `--project NAME` | Use this project's output and bibliography; list names with: ibis projects list |
| `--nightly` | Read the project or the app's formats from Ibis Nightly's settings |
| `--document PATH` | Use an explicit document's bibliography/csl front matter to select a project |
| `--strict` | Refuse citations with losses, refusals or source problems |
| `--for-app APP_ID` | Use the format Ibis uses for this app from its settings, a macOS bundle ID or Windows executable; --style or --format stands in for your usual format |
| `--bibliography` | Format bibliography entries, in --style or a style --format names |
| `--form FORM` | Citation form [default: normal] |
| `--keep-order` | Keep the keys in the order given where a style would sort them |
| `--locale LOCALE` | Language for --style output, such as de-DE; default the style's own. List them with: ibis styles --locales |
| `--locator LOCATOR` | Pinpoint the key before it, such as "p. 12", "ch. 3" or "12-14" |
| `--prefix TEXT` | Text before the key before it, such as "see" |
| `--suffix TEXT` | Text after the key before it |
| `--omit-author` | Leave out the author of the key before it |

**`ibis lookup`**:  Look up a DOI, PubMed ID or arXiv ID and format its reference. Sends only the identifier.

| Option | Does |
| --- | --- |
| `DOI_OR_PMID` | A DOI, PMID or arXiv ID to look up |
| `--style STYLE` | CSL style ID, default APA |

**`ibis add-lookup`**:  Append a reference to an existing BibTeX file or send it to Zotero on this computer.

| Option | Does |
| --- | --- |
| `--bib FILE` | Add the record to this BibTeX file |
| `--to-zotero` | Add the record to Zotero through its connector |

**`ibis undo-lookup`**:  Remove the unchanged BibTeX entry that a previous add appended.

| Option | Does |
| --- | --- |
| `--bib FILE` | The BibTeX file the lookup was added to |

**`ibis retraction-check`**:  Check a DOI, library or manuscript for updates listed by Crossref.

| Option | Does |
| --- | --- |
| `DOI` | The DOI to check |
| `--library` | Check every open library |
| `--document FILE` | Check a manuscript and the references it cites |

**`ibis dead-link-check`**:  Check links for availability and follow public web redirects.

| Option | Does |
| --- | --- |
| `URL` | The link to check |
| `--library` | Check every open library |
| `--document FILE` | Check a manuscript and the references it cites |

**`ibis archive-link`**:  Find a Wayback snapshot, or explicitly ask Wayback to save the link.

| Option | Does |
| --- | --- |
| `URL` | The link to find or save a snapshot of |
| `--save` | Ask Wayback to make a public snapshot if none exists |

**`ibis project`**: Check citation keys against a project's own .bib, read-only

| Option | Does |
| --- | --- |
| `BIB_FILE` | The .bib the document compiles against; it is never changed |
| `KEY…` | Citation keys, exactly as the document uses them |

**`ibis check`**: Check a manuscript's citations before it builds or is shared

| Option | Does |
| --- | --- |
| `MANUSCRIPT` | The manuscript: Markdown, Quarto, R Markdown, LaTeX, Typst, Word or OpenDocument; it is never changed |
| `--set SET_FILE` | A reference set (CSL-JSON) the cited records must still match |
| `--quotes` | Look for each quotation on the cited page of its reference's PDF text |

**`ibis entry`**: Print a reference's original BibTeX entry, with what it needs to stand alone

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |

**`ibis outline`**: List a reference's attachments and whether Ibis can read their text

| Option | Does |
| --- | --- |
| `KEY` | The citation key of the reference |
| `--id ID_JSON` | The reference's id, as the JSON that ibis search --json prints |

**`ibis read`**: Print up to five pages of an attachment's text

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The attachment's id, as ibis outline prints it |
| `--pages RANGE` | The pages to read, like 3 or 3-5; at most five are read at once |
| `--offset N` | Start N bytes into the first page, or into the text when pages are not known |

**`ibis find-in`**: Find short passages of an attachment that hold some words

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The attachment's id, as ibis outline prints it |
| `WORDS` | The words to find, ignoring case; quote several words |

**`ibis quote`**: Find and quote words from a PDF with their page citation

| Option | Does |
| --- | --- |
| `ATTACHMENT` | The attachment's id, as ibis outline prints it |
| `WORDS` | The exact words to quote |
| `--pdf-page N` | Choose a physical PDF page when the words appear on several pages |
| `--page LABEL` | The printed page to cite when the PDF does not give one |
| `--style STYLE` | The CSL citation style (default: APA) |

**`ibis share`**: Make a pack of references to send: a reading list, BibTeX, RIS and optional PDFs

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references, in order |
| `--keys-from FILE` | Read one citation key per line from FILE, or - for stdin; ignore blanks and # comments |
| `--document MANUSCRIPT` | Share the references cited in this manuscript |
| `--to PATH` | Write the pack here, a new zip file or with --folder a new folder; nothing there is replaced |
| `--pdfs` | Add PDFs from the library folder or Zotero storage. Attached PDFs are copied as they are, including anything inside them. |
| `--folder` | Write a plain folder instead of a zip file |
| `--style STYLE_ID` | The CSL style of the reading list, default apa; list them with: ibis styles |
| `--locale LOCALE` | Language of the reading list, such as de-DE; default the style's own |

**`ibis styles`**: Find bundled CSL styles and citation languages

| Option | Does |
| --- | --- |
| `WORDS…` | Words from a style's title or id; every word must match |
| `--limit N` | Return at most N styles, up to 20000 |
| `--offset N` | Skip the first N styles |
| `--locales` | List citation languages instead of styles |

**`ibis outputs`**: List the outputs cite writes: key syntaxes, templates and common styles

**`ibis schema`**: Print the JSON Schema of each method

| Option | Does |
| --- | --- |
| `METHOD` | Print only this method's schema; leave out for every method |

**`ibis call`**: Call a method with JSON parameters

| Option | Does |
| --- | --- |
| `METHOD` | The method, as ibis schema lists them |
| `--params JSON` | The method's parameters as one JSON object |
| `--stdin` | Read method parameters from stdin |

**`ibis serve`**: Serve JSON-RPC to other programs over stdio

| Option | Does |
| --- | --- |
| `--stdio` | Use stdin and stdout, the only transport |

**`ibis mcp`**: Serve read-only search and citation tools to AI agents (MCP over stdio)

| Option | Does |
| --- | --- |
| `--allow-writes` | Also offer tools that propose library changes; you apply or reject each one in the Ibis app |

**`ibis toggle`**: Show or hide the desktop picker

| Option | Does |
| --- | --- |
| `--app PATH` | The Ibis app to start when it is not running |

**`ibis doctor`**: Check your libraries and settings offline, without writing or sending anything

| Option | Does |
| --- | --- |
| `--config PATH` | Check a chosen Ibis settings file without repairing it or loading its libraries |
| `--report` | Print the offline diagnostics report the Mac app copies, with no titles, keys or paths |

**`ibis agents`**: Connect Ibis to the AI apps on this computer, show them, or disconnect them

**`ibis agents setup`**: Add Ibis's MCP server to each AI app found here, after showing what it writes where

| Option | Does |
| --- | --- |
| `--client APP` | Only this app; repeat for several |
| `--dry-run` | Show what would change and change nothing |
| `--yes` | Do it without asking; needed when no one can answer, such as in a script |
| `--allow-writes` | Allow the assistant to propose library changes for your approval |
| `--replace` | Replace a different ibis entry without asking |

**`ibis agents status`**: Show which AI apps have Ibis connected

| Option | Does |
| --- | --- |
| `--client APP` | Only this app; repeat for several |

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
| `KEY` |  |
| `--nightly` | Use Ibis Nightly's settings instead of the stable app's |

**`ibis settings set`**: Set a preference by its settings-file key

| Option | Does |
| --- | --- |
| `KEY` |  |
| `VALUE` | A value such as true, compact or null |
| `--nightly` | Use Ibis Nightly's settings instead of the stable app's |

**`ibis settings export`**: Write a backup of the app's settings, without paste approvals or window places

| Option | Does |
| --- | --- |
| `FILE` | The backup file to write; without one, or with -, the backup goes to stdout |
| `--force` | Replace FILE if it exists |
| `--nightly` | Use Ibis Nightly's settings instead of the stable app's |

**`ibis settings import`**: Restore a backup into the app's settings, keeping the replaced settings as settings.json.bak

| Option | Does |
| --- | --- |
| `FILE` | The backup file to restore |
| `--dry-run` | Show what would change and change nothing |
| `--nightly` | Use Ibis Nightly's settings instead of the stable app's |

**`ibis projects`**: Remember a project's citation output and optional bibliography

**`ibis projects list`**: List project names, formats and bibliography file names

**`ibis projects schema`**: The JSON Schema of cite --project's result

**`ibis projects create`**: Create a project

| Option | Does |
| --- | --- |
| `NAME` | A unique name for this project |
| `--format FORMAT` | Output ID from ibis outputs: a key syntax or a common style |
| `--style STYLE_ID` | Any bundled CSL style ID; list them with: ibis styles |
| `--bibliography FILE` | The read-only project bibliography to check, as a .bib file |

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
| `--bibliography FILE` | The read-only project bibliography to check, as a .bib file |
| `--no-bibliography` | Stop checking a bibliography in this project |

**`ibis proposals`**: List, show or reject library changes AI apps proposed; apply them in the Ibis app

**`ibis proposals list`**: List proposals, newest first

**`ibis proposals show`**: Show what a proposal would change, with the entry before and after

| Option | Does |
| --- | --- |
| `ID` | The proposal id printed by ibis proposals list |

**`ibis proposals reject`**: Reject a pending proposal; no library changes

| Option | Does |
| --- | --- |
| `ID` | The proposal id printed by ibis proposals list |

**`ibis sources`**: Check that a library's source keeps Ibis's promises, or keep a folder's PDFs as references

| Option | Does |
| --- | --- |
| `ACTION` | check: read the libraries named here again and check what every source promises; keep: read each new PDF in the folders named with --file and keep what it says in the folder's ibis-references.bib |
| `--expect FILE` | CSL-JSON records the library should hold exactly, without their ids, in any order |
| `--changed-from REVISION` | A revision an earlier check printed: check that the library changed since |

**`ibis word`**: Cite in desktop Word with the Ibis pane

**`ibis word setup`**: Set up the Ibis pane in Word: a localhost certificate this account trusts, and the add-in

**`ibis word status`**: Show whether the Ibis pane is set up in Word and running

**`ibis word remove`**: Remove the Ibis pane from Word, with its certificate

**`ibis word insert`**: Insert a live citation at the cursor in the front Word document

| Option | Does |
| --- | --- |
| `KEY…` | Citation keys of the references to cite |
| `--style STYLE` | CSL style ID or Ibis format for a document that has none yet, default APA |

**`ibis word bibliography`**: Insert the bibliography at the cursor in the front Word document

| Option | Does |
| --- | --- |
| `--style STYLE` | CSL style ID or Ibis format for a document that has none yet, default APA |

**`ibis word refresh`**: Update every citation and the bibliography in the front Word document

| Option | Does |
| --- | --- |
| `--style STYLE` | Change the document's style to this CSL style ID or Ibis format |

**`ibis word serve`**: Serve the Ibis pane on 127.0.0.1:37477; the Ibis app runs this for you

**`ibis completions`**: Print shell completions

| Option | Does |
| --- | --- |
| `SHELL` | The shell to generate completions for |

**`ibis help`**: Print this message or the help of the given command

| Option | Does |
| --- | --- |
| `COMMAND` | The command to explain, such as cite |
<!-- End of generated options. -->

## Output for scripts and agents

What other programs may rely on, and what may change:

| Stable within a contract version | Free to change |
| --- | --- |
| `--json` envelopes and their `data`, as `ibis schema` describes them | Terminal output, its layout and wording |
| `call`, `serve` (JSON-RPC) and `mcp` requests and results | Message text; use `message.id` and its arguments |
| Error codes, reasons, recoveries and exit codes | Option help text and the order of options |
| Library ids, record ids and `revision` values, as opaque strings | How ids and revisions are computed |

Build on the left column. Terminal output is for people
([decision 0056](decisions/0056-open-layer-for-research-material.md)).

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
differences ([decision 0028](decisions/0028-engine-first.md)).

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
losses, source warnings or `source_health` problems in libraries read.
Closing the output pipe early preserves the command's exit status. Other
output-write failures and unexpected panics exit 70 (`internal`). With `--json`,
a panic produces an internal error envelope if stdout is still empty.

<!-- gen:errors -->

| Exit | Error code |
| --- | --- |
| 2 | `usage` |
| 3 | `bad-input` |
| 4 | `not-found` |
| 5 | `source-unavailable` |
| 5 | `resource-limit` |
| 6 | `newer-format` |
| 70 | `internal` |
| 130 | `cancelled` |

<!-- /gen:errors -->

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
[supported editing](parity.md#shaping-one-citation).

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

### Citations in Word and LibreOffice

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

The [Word runners and Office add-in](../plugins/word/README.md) drive Word through
Apple Events, COM or Office.js. The [LibreOffice Writer runner](../plugins/libreoffice/README.md)
opens and saves an `.odt` in headless Writer through UNO using a temporary profile.

The add-in uses `ibis word setup` to make its local certificate and manifest
and `ibis word serve` to run the pane on desktop Word for Mac and Windows.
An existing field can send `set: "fix"` to restore formatted text from its
embedded records or `set: {"revise":{"index":0,"item":null,"locator":{"term":"page","value":"42"}}}`
to change one reference's locator. The zero-based index names the reference
within the field. Give an item selector to swap the reference, or null to
keep it. A null locator clears it.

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
`ibis schema clues` lists both shapes.

### Online actions

Turn on **Online actions** in **Settings → Permissions**. The CLI and MCP read
the same app setting. For a headless profile, set `"online_actions": true`
in its `settings.json`. Ibis makes these requests when you run the action.

```sh
ibis lookup DOI --style apa --json
ibis lookup pmid:1234567
ibis retraction-check DOI
ibis retraction-check --library --file references.bib
ibis dead-link-check https://example.com/
ibis dead-link-check --document manuscript.md --file references.bib
ibis archive-link https://example.com/
ibis archive-link https://example.com/ --save
```

Use `--library` with `--file`, `--zotero`, or `--app-libraries` to check every
open library. A manuscript check includes identifiers and links written in
the manuscript and in the references it cites from the open libraries.
Crossref can list retractions, corrections, expressions of concern, and
notices about other works. An empty Crossref update list means only that
Crossref listed no updates. A link check reports whether a public link is
alive, redirected, dead, or could not be checked. With `--json`, a Wayback
result provides `data.snapshot_url` when it has a snapshot URL. Save asks
Wayback to make a public snapshot only if the check finds none.

Pipe a lookup's `data.record` to add it to an existing BibTeX file, or use
`--to-zotero` to send it to a running Zotero. Save the addition's JSON output
if you want to undo it. The undo receipt removes the bytes appended by that
addition as long as they still match.

```sh
ibis lookup DOI --json | jq '.data.record' |
  ibis add-lookup --bib references.bib --json > addition.json
jq '.data.undo' addition.json | ibis undo-lookup --bib references.bib
ibis lookup DOI --json | jq '.data.record' | ibis add-lookup --to-zotero
```

See [Privacy](../PRIVACY.md#network-and-diagnostics) for the destinations and
data each action sends.

### Checking a manuscript

```sh
ibis check thesis.md --file library.bib
ibis check thesis.tex --set references.json --quotes
```

`check` reads a Markdown, Quarto, R Markdown, LaTeX or Typst manuscript, or
a Word or OpenDocument file with Pandoc markers such as `[@key, p. 4]` in its
body, and never changes it. It prints one line per problem, at its line and
column (a Word file's line is the body paragraph), followed by the counts
and the kind of citation markers it read. Problems are keys no open library holds
or holds twice, damaged citations, old keys a library has renamed, and
quotations cited with no page or other locator. With `--set`, it also names keys the [reference set](reference-set.md)
lacks or holds twice, and records that changed since the set was written. With
`--quotes`, it looks for each quotation just before a citation in the cited
reference's PDF text, on the cited page. Exit 0 means no problems in the markers
read. Exit 1 means findings. A manuscript read only in part never
passes. `--json` gives each finding's `problem`, `place` and `key`. The report
holds keys and page numbers, never the manuscript's or the source's text.

### A reference set

A [reference set](reference-set.md) is a document's records as one CSL-JSON
file that co-authors and build tools share. `ibis cite KEY… --format csl-json`
writes its records, `--file references.json` reads it back as a library, and
`ibis check MANUSCRIPT --set references.json` checks a manuscript against it.

### A project's own bibliography

```sh
ibis project thesis.bib vale2024lanterns fen2023clouds --file library.bib
ibis entry vale2024lanterns --file library.bib
```

`project` checks exact keys without adding the bibliography to searched
libraries or changing it. It reports in-file, missing, repeated, doubtful or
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

### Attachment text

```sh
ibis outline vale2024lanterns --zotero
ibis read ATTACHMENT --pages 3-5 --zotero
ibis find-in ATTACHMENT "brass lantern" --zotero
ibis quote ATTACHMENT "brass lantern" --zotero
```

`outline` lists a reference's attachments: an id for each, its title and
type, and whether Ibis can read its text. `read` prints at most five pages or
32 KiB, each page marked; `next` in `--json` (or the last line) says how to
go on. `find-in` prints at most ten passages of about 400 characters that
hold the words, ignoring case and line breaks, with their pages.

`quote` finds the exact words together on one PDF page and prints them in
quotation marks followed by the citation. It keeps the PDF's wording and
case, joins wrapped lines and words split by line-end hyphens, and expands
ligatures. APA is the default. Use `--style` to choose another CSL style.
If the words occur on several pages, pass `--pdf-page` to pick one. From a
`find-in --json` match, use its `quote` and `pdf_page`.

The page notice goes to stderr. If the printed page is unknown, stdout
contains the quotation alone. Check the printed page and pass it with
`--page LABEL` to add the citation. In `--json`, `text` holds the combined
quote and citation when ready, and `cite_page` reports the PDF's own
verified printed label, if it gave one.

CLI and MCP attachment text tools read files inside the `.bib` library’s
folder or Zotero’s storage folder by default. To allow outside files on this
device, set `"attachment_text_outside_library": true` in the Ibis settings file.

Text comes from two places. For a Zotero attachment Zotero indexed, it is the
text Zotero keeps: while Zotero runs, Ibis asks Zotero for it; while Zotero is
closed, it reads Zotero's text cache from the attachment's storage folder,
with the page counts from its private copy of the database. Zotero's pages
count only when the text's page breaks match the number of pages Zotero
recorded; both indexed and total counts must be present and equal. A PDF
with no such index, or with only part of the file indexed, and a `.bib`
file's `file` attachments that are PDFs, are read by Ibis itself:
`ibis` starts a short-lived copy of itself that gets the opened file and
nothing else, no environment and no path, parses it in at most ten seconds
and gives each page's text. It may use at most 2 GiB of memory, and on Linux
3 GiB of address space; a PDF that needs more is `too-large`. The desktop app never
parses a PDF. Nothing is written, and the text stays in memory for the one
command.

Ibis reads only a regular file on this computer of at most 256 MiB and 10,000
pages that starts as a PDF: never a link, a file on a network or FUSE mount,
or an online-only file not yet downloaded. A Zotero file is looked for in its
storage folder, or at a linked file's full path; while Zotero runs, only in
the data directory Ibis finds on this computer. A linked file relative to
Zotero's base folder is not read. `outline` says why a file's text is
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
attachment, its indexed text or its PDF file retires the id; run `outline`
again after a replacement or reindex. A file that cannot be read at the moment
is reported as such, not as a retired id. It holds no path
or file location. Links have no text, and EPUB and web snapshots have text only from Zotero's index. Zotero shows
Reindex Item for a file with no text.

AI apps need a separate choice for each library, off by default. In the Ibis
settings file (**Settings › Advanced › Open Settings File**), set
`"attachment_text": ["lib_example_library"]` names complete opaque library
ids from `ibis libraries --json`, including the Zotero profile's identity.
Choosing one profile's personal library or group never opens another profile's.
This choice stays on this computer and out of settings backups. The direct
commands and `ibis call outline|read|find-in|quote` use the app's libraries when none
is named and do not need this choice.

### A pack of references

```sh
ibis share vale2024lanterns fen2023clouds --pdfs
ibis share vale2024lanterns fen2023clouds --pdfs --to "Reading pack.zip"
ibis share --keys-from keys.txt --style ieee --folder --to pack
ibis check paper.qmd --file library.bib
ibis share --document paper.qmd --file library.bib --folder --to pack
```

`share` makes one pack to send someone ([#1953](https://github.com/ibiscite/ibis/issues/1953)).
Use `Reading list.txt` to paste plain text, `Reading list.md` for Markdown
with links, or `Reading list.html` for a browser. The lists use APA unless you
choose another `--style`. Entries in plain text and Markdown end with the
DOI link or, when there is no DOI, the public URL if available.

Give `share` keys, `--keys-from`, or `--document`. With `--document`, Ibis
uses the same citation markers as `check` and packs each cited reference once.
If Ibis cannot read or resolve the keys, run `check` and fix the findings before
sharing. For LaTeX's `\nocite{*}`, give the keys you want to share.

Give coauthors `References.bib` with the manuscript. Set
`bibliography: pack/References.bib` in Quarto or run
`pandoc --citeproc --bibliography=pack/References.bib paper.md -o paper.html`.
Coauthors only need Quarto or Pandoc to build. To import into a reference
manager, use `References.bib` or `References.ris`. RIS includes supported
references without citation keys. HTML and Markdown flag entries omitted
from RIS. Ibis omits an entry when RIS would change its
reference type or split a contributor’s name. Add `--pdfs` to include a
folder of PDFs with names like `Aster 2026 - Title.pdf`. Names suit macOS, Windows and Linux; two
names one of them would take for the same get ` (2)`, ` (3)` in order. A
reference picked twice is packed once.

A pack accepts up to 1,000 references. Large lists can reach the formatter’s
time limit.

Without `--to`, nothing is written: it lists the files and their sizes, as
the app shows them before saving. `--to` names a new zip file, or with
`--folder` a new folder; a file or folder already there is refused
(`destination-exists`) and never replaced. The zip stores its files as they
are, since PDFs are already compressed, and a pack holds at most 2 GiB.

The reading lists, BibTeX and RIS metadata, and filenames omit library notes, annotations,
private links and file locations, including paths into named home directories.
BibTeX preserves valid citation keys exactly as stored. Attached PDFs are copied
as they are, including anything inside them. PDFs come only from inside the
`.bib` library's folder or Zotero's storage, opened as `read`
opens them (a regular local file, never a link) and at most 256 MiB each,
whatever **Allow attachment text outside the library’s folder** says. A
reference the style cannot write, one without a usable citation key for
BibTeX, one that could not be safely exported to RIS, or one whose PDFs cannot be added
is named on stderr with exit status 1. The `--json` result gives their
zero-based positions in the selection in `not_in_list`, `not_in_bibtex`,
`not_in_ris` and `without_pdf`. When sharing a manuscript, these positions
refer to `document_keys`. The result lists files inside the pack.
`ibis call share` and JSON-RPC take the same request, with an absolute
`destination` and, if used, `document`. MCP has no share tool.

### Projects

A project saves a name, format and optional read-only `.bib` in `settings.json` (under `writings`)
([decision 0042](decisions/0042-formats-apps-and-writings.md)). CLI citations use
only an explicitly named project or supplied document context; `--for-app ID`
explicitly uses that app's project and bibliography.

```sh
ibis projects create "Field Guide" --format autocite --bibliography refs.bib
ibis projects list --json
ibis cite vale2024lanterns --file library.bib --project "Field Guide"
ibis cite vale2024lanterns --file library.bib --document chapter.qmd
ibis projects rename "Field Guide" "Revised Field Guide"
ibis projects update "Revised Field Guide" --style apa --no-bibliography
ibis projects remove "Revised Field Guide"
```

Create requires `--format` or `--style`; update retains omitted fields.
Rename updates app selections; remove leaves files intact. Definitions and
selections stay on this computer, outside backups. `--nightly` selects Nightly's
settings. Busy or failed saves preserve the old file. Handwritten definitions
need no ID or revision:

```json
{"name":"Thesis","format":"apa","bibliography":"/invented/work/refs.bib"}
```

`--project` conflicts with `--format`, `--style`, `--for-app` and `--request`.
`--document PATH` reads only the supplied Markdown/Quarto document's `bibliography`
and `csl` front matter, using plain or quoted scalars. It selects a unique matching
project; ambiguity refuses. Nearby files, names, titles and URLs never select one.

Only key outputs check the bibliography. Missing, uncertain or unreadable entries
keep citation text with exit 1; a known conflicting DOI withholds it. `--strict`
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
your usual format of that kind; `--nightly` selects Nightly settings.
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
`entry`, `outline`, `read`, `find-in`, `quote`, `share`, `styles`, `outputs`, `schema`
and `call` use a shared background engine. `ibis mcp`, `sources keep`,
project edits and settings imports use it too. Each invocation applies its
own library flags. Ibis starts the engine when needed and stops it 60
seconds after the last client disconnects.

`ibis daemon` is the internal entry point. A same-user local socket or named
pipe connects the clients. Commands run in their own process if the engine
is busy, its connection deadline expires, or it cannot start. This also
covers Linux sessions without `XDG_RUNTIME_DIR`. Stable and Nightly share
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

**Settings › AI & Integrations** and `ibis agents` manage the same connections.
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
Cursor, VS Code, Gemini CLI, Windsurf and LM Studio, using
`ibis mcp --app-libraries`, and lists what it would write where before it asks.
Claude Code uses its own `mcp add` command. Codex, its IDE extension and the
ChatGPT desktop app share `~/.codex/config.toml` (or `$CODEX_HOME`), which gets
one `[mcp_servers.ibis]` table, keeping its comments and other servers. VS Code
gets Copilot's `~/.copilot/mcp-config.json` (or `$COPILOT_HOME`) with every
tool on. Other apps get a JSON merge that preserves other servers and settings.
Ibis keeps a private `<file>.ibis-backup-N` for each direct edit to an
existing file. A `<file>.ibis-lock` serializes Ibis writes to that file. Ibis
refuses links, unreadable files and changes based on an outdated connection.
Claude Desktop and LM Studio need a durable full CLI path. The Ibis plugin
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

`ibis mcp --file refs.bib`, or `ibis mcp --app-libraries`, serves these
read-only tools over stdio:

| Tool | Input and result |
| --- | --- |
| `search` | `query`, optional `limit` (1–25, default 10), `shorthand` for a signal and locator; short hits with checked `ref` values, `complete` and `source_health`; shorthand adds `cited_with` and `searched_for`. |
| `show` | `ref`; bibliographic fields and `source_health`. |
| `cite` | Items with `ref` and optional locator/affixes/author omission and `quotation` (which needs a locator), or caller [records](#records-you-send); a key or template `format` or any CSL `style`, locale, form, order, optional `for_app` and `strict`; citation text, notices, losses, warnings, `source_health` and the receipt. |
| `check` | A manuscript's `text` and its `kind` (`markdown`, `latex` or `typst`), or the absolute `path` of a saved `.md`, `.qmd`, `.Rmd`, `.tex`, `.typ`, `.docx` or `.odt` file; optional `set` (a [reference set](reference-set.md)'s records); `settled`, citations and keys read, and each finding with its `place`, `key` and `problem`, at most 200. A path is read under the local-file rules and its text never comes back; words in a broken citation that no key could be are left out, leaving their place. Quotations cited without a locator are named; looking quotations up in PDFs is `ibis check --quotes`. |
| `styles` | Optional `query`, `limit` and `offset`; matching styles, total and locales. |
| `outline` | `ref`; the reference's attachments, each with an `id` for `read`, `find_in` and `quote` and whether its text can be read. |
| `read` | `attachment`, optional `first_page`, `last_page` and `offset`; at most 5 pages or 32 KiB, each with `pdf_page` and `cite_page`, and `next`. |
| `find_in` | `attachment` and `query`; up to 10 passages, each with `pdf_page`, `cite_page` and the matched words in `quote`. `complete` says whether there are more. |
| `quote` | `attachment` and `quote`, with optional `pdf_page`, `page` and `style`. Returns the quote, its pages, a notice and paste-ready `text` when the printed page is known or the person supplied it in `page`. |

`outline`, `read`, `find_in` and `quote` are listed only when the person lets AI apps
read attachment text from an open library, and they answer only for such a
library. The choice is per library, off by default, and kept in the app's
settings as `"attachment_text": ["lib_example_library"]`, using complete
library ids from `ibis libraries --json`, including the Zotero profile;
it stays on this computer and is not part of a settings backup. The modern
`tools/list` result is private and expires immediately so a fresh listing
reflects the current choice. A call to a disabled attachment tool points to
the permission in Ibis settings. The `ibis outline`,
`ibis read`, `ibis find-in` and `ibis quote` commands do not need this choice.

Two prompts start the common jobs from a client's prompt list or slash menu:
`cite` (a `reference`, by key or words, and an optional `style`) and
`check-manuscript` (the manuscript's `kind`). `completion/complete` offers
style ids from every official CSL style and the three kinds; it reads no
library, so the prompt sends the agent to `search` for the reference.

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
an available legacy revision. Claude Code 2.1 speaks the newest and Codex 0.172
opens with `2025-06-18`; both were checked searching and citing.

Run [`scripts/mcp-smoke.py`](../scripts/mcp-smoke.py) against a local build on
macOS or Linux for a pass/fail table using an invented library and PDF.
The optional `--clients` runs use temporary profiles and API keys from the
environment for installed Claude Code and Codex CLIs.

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

MCP excludes notes, annotations, source paths, local links and credentialed
addresses. Bibliographic field overrides in Extra still count as fields.
Search/show remove markup and unsafe invisible characters; cite returns the
printed citation. Values and answers are bounded (256 KiB per answer). Raw
CLI search/show JSON is not this privacy projection. MCP opens no external
connection; an AI client can send received data to its own service.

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

With **Online actions** enabled, MCP offers `lookup`, `retraction_check`,
`dead_link_check`, and `archive_link`. Use them when the person requests
the action. `archive_link` looks for an existing snapshot. To create one,
run `ibis archive-link URL --save` in the terminal. With `--allow-writes`, use
`propose_add` to send a looked-up record for confirmation in Ibis. See
[Privacy](../PRIVACY.md#network-and-diagnostics) for what leaves the computer.

### MCP Bundle and Registry listing

Every Nightly and release attaches `ibis-mcp-macOS.mcpb`, an
[MCP Bundle](https://github.com/modelcontextprotocol/mcpb): the release's
`ibis` command (one universal binary from the two macOS archives), its licence
and notices, the icon and [the manifest](../plugins/ibis/mcpb/manifest.json)
with the release version. Opening it in Claude Desktop installs
`ibis mcp --app-libraries` without editing any configuration or putting `ibis`
on PATH. It is checksummed and attested like every other release file, with
the Apple silicon command line's SBOM.

After a release is published, `preview.yml` lists it in the official MCP
Registry as `io.github.ibiscite/ibis`: `node scripts/mcpb.mjs server VERSION DIR`
writes `server.json` for the published bundles, with each one's SHA-256, which
clients check before installing, and a pinned `mcp-publisher` logs in with the
workflow's GitHub OIDC identity, so no token is stored. Only that job, in the
`registry` environment, can ask for the identity; jobs that build or test
never can. Nightlies are not listed. To build a bundle by hand from release archives:

```sh
node scripts/mcpb.mjs bundle ibis-mcp-macOS.mcpb VERSION ibis-macOS-*.tar.gz
```

Settings backup/restore instructions live in
[moving to a new computer](moving-to-a-new-computer.md).

### Proposed changes

`ibis mcp --allow-writes`, with the usual library options, adds tools that
let an AI app propose small library changes
([decision 0055](decisions/0055-agent-layers-full-text-writes-remote.md)). They
save proposals for a person to review. An AI client's approval of a tool call
only submits the proposal. Without the flag these tools are not listed and a call is an unknown
tool. `ibis agents setup` writes the read-only server; add `--allow-writes` to
the `ibis mcp` arguments in an app's settings by hand to offer them.

| Tool | Input and result |
| --- | --- |
| `propose_add` | `fields` as CSL-JSON (`type` and `title` required) and `library` when several are open; the proposal id, a summary and the BibTeX entry Ibis would add. |
| `propose_change` | `ref` and CSL-JSON `fields` with new values; the proposal id and a summary. |
| `propose_tags` | `ref`, `add` and `remove` (BibTeX `keywords`, at most 20 tags of 64 characters); the proposal id and a summary. |
| `proposals` | Nothing; this app's proposals with their status, and the open libraries `propose_add` can name. |

Fields go through the same filter as every shared record: a field it would
drop, such as `note`, `file`, `id` or a private link, refuses the proposal by
name. A new reference whose DOI the library already holds is refused. Each
proposal is a private file beside the app's settings, at most 64 KiB and at
most 100 waiting ([privacy](../PRIVACY.md)).

```sh
ibis proposals list
ibis proposals show 3f9c2a7d41b8e605
ibis proposals reject 3f9c2a7d41b8e605
```

With `--json`, a refused proposal operation returns a Problem in `error`.
A successful `show` includes `data.refusal` when the proposal cannot be applied.
MCP proposal refusals carry the same Problem in `structuredContent.error`.
Each Problem carries its code, catalogue message with arguments, recovery and focus.

`show` prints the change and, for a `.bib` file, the entry as it is and as it
would be written. `reject` dismisses the proposal while preserving the library.
A new entry gets a citation key such as `taylor2026signals`: the first
author's family name, the year and the first title word that is not a short
word like "the", in lowercase ASCII, with `a`, `b`, … added when the file or a
waiting proposal already uses it in any letter case.

Only `.bib` libraries take proposals for now. Zotero libraries wait for
Zotero's official local write API, and Ibis never writes `zotero.sqlite`.
Applies run one at a time, and a library file reached through a link that
was not there when it was opened is left alone.
