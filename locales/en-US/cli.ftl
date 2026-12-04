## Command-line requests, diagnostics and reports.

cli-keys-unreadable = the key list could not be read; give UTF-8 text with one key per line.
cli-keys-too-large = the key list is more than 1 MiB; send fewer keys at a time.
cli-keys-not-utf8 = the key list must be UTF-8 text, with one key per line.
cli-keys-empty = the key list is empty; give at least one citation key.
cli-key-file-unavailable = the key file is missing, unreadable or not a regular file; check its path, or use - for stdin.
cli-key-file-unopened = the key file could not be opened; check its path and permissions.
cli-key-file-not-regular = --keys-from needs a regular file, or - for stdin.
cli-key-file-timeout = the key file could not be read in time; try again.
cli-toggle-unprepared = could not prepare the toggle; check that the temporary folder can be written, then try again.
cli-app-libraries-unavailable = --app-libraries is not available here; name the libraries to read.
cli-records-with-libraries = --records cites only the records on stdin; leave out the library options.
cli-search-words-needed = give some words to search for: an author, title words, a year or a key.
cli-search-words-too-long = the search words are too long; use fewer.
cli-id-not-found = no open library holds the reference that --id names.
cli-attachment-not-found = no open library holds that attachment, or its reference changed; run ibis outline again for a new id.
cli-find-in-words = give the words to find, up to 200 characters.
cli-records-too-large = the records on stdin are more than 1 MiB; send fewer at a time.
cli-bibliography-needs-style = --bibliography needs a style: give --style, or a --format that is a style.
cli-project-too-many-keys = at most 1000 keys can be checked at once.
cli-styles-limit = --limit must be between 1 and 20000.
cli-request-help = stdin must hold one CitationRequest JSON object; see: ibis schema cite
cli-request-app-output = Omit output from the JSON request when --for-app chooses the format.
cli-records-help = stdin must hold one JSON array of CSL-JSON records; see: ibis schema records
cli-id-help = --id must be a reference’s id, the JSON that ibis search --json prints.
cli-key-option-owner = --{ $flag } must follow the key it belongs to.
cli-key-option-repeated = --{ $flag } is given twice for '{ $key }'.
cli-locator-unreadable = --locator '{ $locator }' is not a locator Ibis reads; write it like "p. 12", "ch. 3" or "12-14".
cli-method-unknown = there is no method '{ $method }'; choose one of: { $names }
cli-style-unknown = there is no style '{ $style }'; list the styles with: ibis styles
cli-locale-unknown = there is no locale '{ $locale }'; list them with: ibis styles --locales
cli-params-help = --params must be the JSON parameters of { $method }; see: ibis schema { $method }
cli-source-findings = note: a library has warnings or could not refresh; see: ibis libraries{ $libraries }{ $json }
cli-keys-waiting = waiting for keys, one per line; end with Ctrl-D.
cli-search-keyless =
    { $plural ->
        [one] note: { $count } hit has no citation key; see ibis search { $query }{ $libraries } --json
       *[other] note: { $count } hits have no citation key; see ibis search { $query }{ $libraries } --json
    }
cli-search-more =
    { $plural ->
        [one] note: showing the first { $count } match; see more with --limit { $next }
       *[other] note: showing the first { $count } matches; see more with --limit { $next }
    }
cli-search-narrow = note: showing the first { $count } matches; use more distinctive search words
cli-file-name-invalid = cannot open { $path }: its name is not valid text; rename it.
-cli-name-library = name one with --file PATH, --zotero or --zotero-group ID
cli-app-settings-timeout = the Ibis app’s settings could not be read in time; try again, or { -cli-name-library }.
cli-chosen-library-unopened = cannot open the library chosen in { $app }: { $reason } Choose it again there, or { -cli-name-library }.
cli-app-settings-missing = no library is named and the Ibis app has no settings here; { -cli-name-library }.
cli-app-formats-unreadable = cannot read the formats chosen in { $app }: { $reason }. Open { $app } to repair its settings.
cli-app-libraries-unreadable = cannot read the libraries chosen in { $app }: { $reason }. { $fix }, or { -cli-name-library }.
cli-app-library-unchosen = no library is chosen in { $app } yet; choose one there, or { -cli-name-library }.
cli-app-library-relative = the library chosen in { $app } is not a full path; choose it again there, or { -cli-name-library }.
cli-app-settings-changed = its settings changed while saving; try again
cli-app-settings-permission = this program is not allowed to read its settings file; allow it to, or run it outside the sandbox
cli-app-settings-file-missing = its settings file is missing
cli-app-settings-unreadable = its settings file could not be read
cli-app-settings-invalid = its settings file is not valid
cli-app-settings-backup-unused = { $reason }, and Ibis does not use its backup here
cli-app-settings-update = Update this ibis command to match { $app }
cli-app-settings-repair = Open { $app } to repair its settings
cli-app-settings-zotero-invalid = its settings file is not valid (Zotero library entry { $position })
cli-app-settings-newer = its settings were written by a newer version of Ibis (format { $version })
cli-settings-no-folder = this computer has no folder for app settings (HOME or APPDATA is not set).
cli-settings-action-needed = choose export or import; see: ibis settings --help
cli-settings-backup-needed = name the backup file to restore.
cli-settings-folder-timeout = the settings folder did not respond in time; try again.
cli-settings-exported = Backed up { $app }’s settings to { $name }.
    Paste approvals and window places stay on this computer.
cli-settings-backup-made = a backup made on { $system } by Ibis { $version }
cli-settings-unchanged = { $app } already has the settings in { $backup }. Nothing changed.
cli-settings-would-restore = Restoring { $backup } would change { $app }’s settings:
cli-settings-restored = Restored { $backup } into { $app }:
cli-settings-library-not-found = Note: the backup’s bibliography file is not on this computer. It is kept, and Ibis finds it once the file is there.
cli-settings-shortcut-kept = Note: the backup has no opening shortcut for this system, so this computer’s is kept.
cli-settings-repairs-settings = Note: the settings file on this computer is damaged or missing. Restoring writes it again, and keeps any damaged file beside it.
cli-settings-dry-run = Nothing changed. Run it again without --dry-run to restore.
cli-settings-restored-next = The replaced settings are kept as settings.json.bak. Paste approvals and window places stay as they were.
    Ibis uses the restored settings the next time it opens; quit and reopen it if it is running.
cli-writing-style-unavailable = That citation style is unavailable. List styles with: ibis styles
cli-writing-output-unavailable = That output is unavailable. List outputs with: ibis outputs
cli-writing-bibliography-needed = Choose a BibTeX or BibLaTeX bibliography with a .bib file name.
cli-writing-folder-unavailable = The current folder is unavailable. Give the bibliography’s full path.
cli-writing-action-needed = Choose list, create, rename, update or remove.
cli-writings-empty = No projects yet. Create one with: ibis projects create NAME --format pandoc
cli-writing-format-needed = Choose --format or --style.
cli-writing-citation-unavailable = The project citation is unavailable.
cli-writing-saved =
    { $action ->
        [create] Created project { $name }.
        [rename] Renamed project { $name }.
        [remove] Removed project { $name }. Its bibliography file was kept.
       *[update] Updated project { $name }.
    }
cli-no-library = No library is open; add --file <library> or --zotero.
cli-search-no-match-terminal = No references matched. Try a shorter query.
cli-search-no-match = No references found.
cli-libraries-empty = No libraries loaded. Open one with --file <library>.
cli-styles-no-match = No style matches those words.
cli-share-written =
    { $count ->
        [one] Wrote 1 file, { $size }, to { $path }.
       *[other] Wrote { $count } files, { $size }, to { $path }.
    }
cli-share-preview =
    { $count ->
        [one] 1 file, { $size }. Add --to PATH to write the pack.
       *[other] { $count } files, { $size }. Add --to PATH to write the pack.
    }
cli-share-not-in-list = the reading list leaves out what its style cannot write: { $keys }
cli-share-not-in-bibtex = References.bib leaves out what has no usable citation key: { $keys }
cli-share-not-in-ris = RIS could not safely export these entries: { $keys }
cli-share-without-pdf = no PDF inside its library could be added for: { $keys }
cli-outline-none = This reference has no attachments.
cli-outline-pages = text, { $count } pages
cli-outline-printed-pages = text, { $count } pages with printed page numbers
cli-outline-text = text, pages not known
cli-outline-not-indexed = no text: Zotero has not indexed it
cli-outline-no-file = no text: a link, with no file
cli-outline-too-large = no text: larger than Ibis reads
cli-outline-not-yet = no text: Ibis cannot read this file yet
cli-outline-missing = no text: no file where the library says
cli-outline-not-local = no text: not a plain file on this computer, such as a link or an online-only file
cli-outline-not-pdf = no text: the file is not a PDF
cli-outline-damaged = no text: the PDF is damaged
cli-outline-timed-out = no text: reading the PDF took longer than ten seconds
cli-read-page = [file page { $page }]
cli-read-printed-page = [file page { $page }, printed page { $label }]
cli-read-more = More text: { $command }
cli-find-in-none = No passage holds those words.
cli-find-in-more = The first { $count } passages; add words to narrow it.
cli-entry-no-original = This reference has no original BibTeX entry here: only a .bib library keeps one, and Zotero, CSL-JSON, RIS and CSV libraries don’t. To write an entry from its fields, run ibis cite KEY --format bibtex, or export it from your reference manager in your project’s dialect, keeping its key.
cli-entry-changed = The library file changed or could not be read. Reload it and try again.
cli-entry-repeated = The library file repeats this key, so Ibis cannot tell which entry to give.
cli-entry-dependency = This entry relies on a crossref, xdata or @string that cannot come with it. Export it from your reference manager, keeping its key.
cli-library-refresh-failed = note: this library could not be refreshed; showing the last successful read
cli-library-not-watched = note: changes are not picked up automatically
cli-warning-unknown-field = an unrecognised field was skipped; Ibis kept the reference
cli-warning-unknown-type = the entry’s type is not supported; Ibis skips this entry
cli-warning-duplicate-key = more than one entry uses this key or id; Ibis skips them all
cli-warning-syntax-entry = this entry could not be read; Ibis skips it
cli-warning-entry-too-large = the entry is too large to read; Ibis skips it
cli-warning-library-incomplete = Ibis could not read the library in full; some references may be missing
cli-warning-attachment-skipped = an attachment link is not valid; Ibis leaves it out
cli-warning-syntax = an entry could not be read, so Ibis skips it
cli-warning-field = a field could not be fully converted; check this entry
cli-warning-work-limit = the library is too large to read in full
cli-warning-invalid-attachment = an attachment link is not valid
cli-warning-pdfs-not-kept = the folder has PDFs Ibis has not kept yet; run ibis sources keep --file FOLDER
cli-warning-cloud-directory = the library is in a cloud-synced folder, so changes can be late
cli-warning-keys-unavailable = Better BibTeX keys could not be read, so some items have none
cli-warning-unknown = something in the library needs checking
cli-output-disk-full = the output could not be written because the disk is full; free some space and try again.
cli-output-unwritten = the output could not be written; check where it is sent and try again.
cli-file-busy = it is being written or cannot be read right now; try again in a moment.
cli-file-too-large = it is larger than Ibis reads, or too many files are open at once; split the library or open fewer files.
cli-file-missing = there is no file at that path; check the spelling or give the full path.
cli-file-is-folder = it is a folder; give the library file inside it.
cli-file-permission = this program is not allowed to read it; check its permissions, or run it outside the sandbox.
cli-zotero-unavailable = no local Zotero library was found or it could not be read; check that Zotero is installed and has been opened once, or use --file.
cli-zotero-damaged = its data could not be understood; open Zotero once so it can repair its database.
cli-zotero-newer = a newer version of Zotero wrote it; update Ibis.
cli-zotero-too-large = it is larger than Ibis reads at once.
cli-key-empty = a citation key cannot be empty.
cli-search-partial = No reference matches every word. Closest matches:
    { $rows }
cli-styles-showing = Showing { $shown } of { $total } styles; narrow it with: ibis styles WORDS
cli-project-unreadable = Couldn’t read { $name }: { $reason }.
cli-project-damaged = Couldn’t read all of { $name }: check line { $lines }.
cli-warning-text-kept = { $subject } could not be fully converted; Ibis uses the text as written
cli-warning-date = { $subject } could not be fully converted; Ibis kept the reference; check the date before citing
cli-warning-link = { $subject } is private or is not a web address; Ibis leaves it out
cli-warning-names = { $subject } could not be fully read; Ibis uses the names it could read
cli-warning-fields-kept = { $subject } could not be fully converted; Ibis kept the reference with the fields it could read
cli-warning-syntax-field = { $subject } could not be read; Ibis skips this entry
cli-warning-duplicate-key-named = more than one entry uses '{ $key }' as its key or id, so Ibis skips them all
cli-search-stale-at = note: { $name } could not be refreshed; showing results from { $time }
cli-search-stale = note: { $name } could not be refreshed; showing the last successful read
cli-file-unopened = cannot open { $path }: { $reason }
cli-zotero-unreadable-profiles = cannot read the Zotero library: { $reason } Profiles: { $profiles }.
cli-zotero-unreadable = cannot read the Zotero library: { $reason }
cli-key-duplicate = the citation key '{ $key }' is used by more than one entry{ $at }, so Ibis skips them all; give each entry its own key.
cli-key-damaged = the entry '{ $key }'{ $at } could not be read, so Ibis skips it{ $reason }; fix it in your library.
cli-key-library-incomplete = cannot find '{ $key }': { $reason }
cli-key-ambiguous = several references use the citation key '{ $key }'; give each one its own key in your library.
cli-key-ambiguous-libraries = different references use the citation key '{ $key }' in these libraries: { $libraries }. Open only the one to cite from.
cli-key-without-library = cannot look up '{ $key }': no library is open; add --file <library> or --zotero.
cli-key-not-found-search = no reference has the citation key '{ $key }'; find the right key with: ibis search <words>
cli-key-too-long = the citation key '{ $key }…' is too long.
cli-project-unavailable = the file is not there or is not on this computer yet
cli-project-not-file = it is not a file
cli-project-too-large = the file is larger than 64 MiB
cli-project-not-utf8 = the file is not UTF-8 text
cli-project-changing = the file is still changing
cli-project-not-bibtex = a bibliography must be a BibTeX or BibLaTeX file
cli-project-fields-differ = this entry and the library differ
cli-project-case-differs = a key differs only by letter case
cli-project-alias = it is another entry’s alias
cli-project-helper = it belongs to an @xdata entry, which cannot be cited
cli-project-commented = it is inside @comment, which some tools still read
cli-project-key-doubt = Key may name another reference (line { $line }): { $reason }
cli-destination-paste = note: Ibis pastes into { $name }.
cli-destination-unknown = note: Ibis does not know this app, so it asks before pasting.
cli-destination-unsupported = note: Ibis copies here, because it cannot paste on this system yet.
cli-destination-terminal = note: Ibis copies for { $name }, because a paste runs there as typed input.
cli-destination-remote = note: Ibis copies for { $name }, because keystrokes reach another system there.
cli-destination-shortcut = note: Ibis copies for { $name }, because its paste key does something else.
cli-destination-copy = note: Ibis copies for { $name }.
cli-doctor-all-good = All good.
cli-doctor-one-finding = 1 thing to look at.
cli-doctor-findings = { $count } things to look at.
cli-doctor-last-read = Last good read: { $age }.
cli-doctor-check-failed = Check failed.
cli-search-shorthand = Cited with: { $cited }; searched for: { $words }
cli-project-key-in = In { $name } (line { $line })
cli-project-key-missing = Missing from { $name }
cli-project-key-unchecked = Couldn’t check { $name }
cli-project-key-repeated = Key appears more than once (lines { $lines })
cli-check-summary = Citations read: { $citations }. Keys: { $keys }. Problems: { $problems }.
cli-check-incomplete = Part of the manuscript was not read, so this check does not pass.
cli-check-document-unreadable = Couldn’t read the manuscript: { $reason }.
cli-check-set-unreadable = Couldn’t read the reference set: { $reason }.
cli-check-file-missing = nothing is at that path
cli-check-file-not-local = it is not a plain file on this computer
cli-check-file-timed-out = reading it took too long
cli-check-file-unsupported = Ibis reads Markdown, Quarto, R Markdown, LaTeX, Typst, Word and OpenDocument manuscripts, and CSL-JSON reference sets
cli-check-file-too-large = the file is too large to read
cli-check-file-not-text = the file is not UTF-8 text
cli-check-file-damaged = the file is not valid of its kind
cli-check-file-unavailable = the document reader could not start
cli-check-unclosed = A citation opens here and never closes; the rest of its paragraph was not read
cli-check-without-key = A citation part has no key
cli-check-two-keys = Two keys with no ; between them
cli-check-locator = The braces hold something that is not a locator
cli-check-too-long = Reading stopped here: the text is too large or too tangled to read whole
cli-check-missing = No open library has this key
cli-check-ambiguous = Several references answer to this key
cli-check-duplicate = Its library holds this key twice, so Ibis uses neither
cli-check-damaged = Its library entry could not be read
cli-check-cut-short = A library was too large to read whole, so the key may be there
cli-check-invalid = Not a key Ibis can look up
cli-check-not-in-set = The reference set has no record for this key
cli-check-changed = The record changed since the reference set was written
cli-check-twice-in-set = The reference set holds this key twice
cli-check-uncompared = The record could not be compared with the reference set
cli-check-renamed = An old key: the library now calls this reference { $current }
cli-check-cites-everything = \nocite{"{"}*{"}"} cites the whole bibliography; only the keys cited by name were checked.
cli-check-quote-not-found = The quotation is not in the cited reference’s text
cli-check-quote-on-other-page = The quotation is not on the cited page; it is on { $pages }
cli-check-quote-page-unknown = The quotation is in the reference, but its printed pages are unknown, so the cited page was not checked
cli-check-quote-unchecked = The cited reference has no attachment whose text could be read
cli-check-quote-without-locator = The quotation is cited without a page or other locator
cli-citation-language = note: written in { $language }.
cli-library-stale-note = (last successful read; refresh failed)
cli-library-watch-note = (changes are not picked up automatically)
cli-greeting = Ibis { $version } finds references and cites them anywhere.

    Try it:
      ibis search lantern --file refs.bib       find a reference
      ibis cite vale2024lanterns --file refs.bib --style apa
                                                make a citation
      ibis doctor --file refs.bib               check a library

    With the Ibis app installed you can leave out --file.
    Add --json to any command for scripts and agents. All commands: ibis --help
