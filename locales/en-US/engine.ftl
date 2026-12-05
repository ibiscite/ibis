# Ibis’s words, for the command line, agents (MCP) and the app (#1675).
# The engine returns codes; each code has one sentence here, which every front
# end shows. A `.cli`, `.agent` or `.app` attribute says what to do next in that
# front end. Ids come from the codes’ wire names, and a test fails on a code
# without words or words without a code. People’s words, not the engine’s
# (design principle 12), and typographic apostrophes.

-library-formats = BibTeX, BibLaTeX, CSL-JSON, RIS or CSV

## Engine errors: what went wrong, by code.

error-usage = The command is not valid.
    .cli = See: ibis --help
    .agent = The arguments do not fit this tool’s input schema; check the names, types, limits and combinations it allows.
error-bad-input = The input is not valid.
    .cli = See: ibis --help
    .agent = The arguments do not fit this tool’s input schema; check the names, types, limits and combinations it allows.
error-not-found = Nothing matched.
    .agent = Use a ref that search returned.
error-source-unavailable = A library could not be read just now.
    .cli = Try again.
    .agent = Try again shortly.
    .app = Try again.
error-resource-limit = The request or its result is too large.
    .cli = Ask for less.
    .agent = Ask for fewer results.
error-newer-format = A newer version of Ibis wrote this data. Update Ibis.
error-internal = Ibis could not finish this.
    .cli = Please report it at https://github.com/ibiscite/ibis/issues
    .agent = Try again.
    .app = Try again.
error-cancelled = The request was cancelled.

## Why, when the code alone cannot say.

reason-unknown-style = No style has that name.
    .cli = List the styles with: ibis styles
    .agent = The styles tool lists them.
reason-unknown-output = No output has that id.
    .cli = List them with: ibis outputs
    .agent = Use a format from this tool’s input schema.
reason-unknown-locale = That citation language is not available.
    .cli = List them with: ibis styles --locales
    .agent = The styles tool lists the locales.
reason-duplicate-key = The library gives this citation key to more than one entry, so Ibis skips them all. Give each entry its own key.
reason-damaged-entry = The library has an entry with this citation key, but Ibis could not read it, so it skips that entry.
    .cli = Fix the entry; ibis libraries says which line and why.
    .agent = Tell the person the entry with this key is damaged and needs fixing in their library.
    .app = Fix the entry in your library.
reason-ambiguous-key = Several references use this citation key.
    .cli = Give each one its own key in your library.
    .agent = Use the ref that search returned.
    .app = Give each one its own key in your library.
reason-missing-key = This reference has no citation key.
    .cli = Give it one in your library, or use --style.
    .agent = Use a style, or ask the person to give it one.
    .app = Choose a citation style.
reason-missing-file = The library file was moved, renamed or removed.
    .cli = Choose its current location with --file.
    .agent = Ask the user to locate the library file, then start a new session.
    .app = Locate the library file.
reason-file-read-timeout = The library file did not finish reading in time.
reason-online-only-file = The library file is online-only.
    .cli = Download it to this computer, then try again.
    .agent = Ask the person to download the library file to this computer, then try again.
    .app = Download it to this computer, then try again.
reason-file-changing = The library file is still being saved.
    .cli = Try again once it is saved.
    .agent = Try again shortly.
    .app = Try again once it is saved.
reason-file-permission = Ibis is not allowed to open the library file.
    .cli = Check the file’s permissions, then try again.
    .agent = Ask the person to check that Ibis may open the library file.
    .app = Check the file’s permissions, then try again.
reason-app-missing = The Ibis app was not found.
    .cli = Install it, or give its location with --app <path>.
reason-not-ibis = The program given as the Ibis app is not Ibis.
    .cli = Give the Ibis app’s location with --app <path>.
reason-no-answer = The Ibis app started but did not answer.
    .cli = Open Ibis once by hand, then try again.
reason-settings-read-timeout = Reading the Ibis app’s library settings timed out.
reason-no-library-chosen = No library is chosen in Ibis on this computer.
    .cli = Choose one in Ibis, or name one with --file PATH, --zotero or --zotero-group ID.
    .agent = Ask the person to open Ibis and choose their Zotero library or a reference file.
    .app = Choose a library.
reason-zotero-sharing-off = Zotero is open but is not sharing your library with other apps.
    .cli = In Zotero, open Settings, Advanced, and turn on Allow other applications on this computer to communicate with Zotero.
    .agent = Ask the person to turn on Allow other applications in Zotero’s Advanced settings.
reason-zotero-profile-needed = Zotero is closed, and Ibis needs to know which of its profiles to read.
    .cli = Open Zotero, or name one with --zotero-profile NAME.
    .agent = Ask the person to open Zotero, or to choose a profile in Ibis or pass --zotero-profile to ibis mcp.
    .app = Open Zotero, or choose a profile.
reason-zotero-needs-opening = Your Zotero library cannot be read while Zotero is closed.
    .cli = Open Zotero, then try again.
    .agent = Ask the person to open Zotero.
reason-zotero-not-found = No Zotero library was found on this computer.
    .cli = Check that Zotero is installed and has been opened once, or use --file.
reason-zotero-no-space = There is not enough free space to read Zotero while it is closed.
    .cli = Free some space, or open Zotero.
    .app = Free some space, or open Zotero.
reason-csv-template = The first row of this CSV file does not match Ibis’s template: it must name a type and a title column, and only columns the template lists.
    .cli = Rename the columns in its first row; the CSV template in Ibis’s compatibility guide lists them.
    .agent = Ask the person to rename the columns in the file’s first row to the template’s.
    .app = Rename the columns in its first row; the CSV template in Ibis’s compatibility guide lists them.
reason-library-cut-short = No reference has this key in what Ibis read, but the library is too large to read in full (Ibis stops at 200,000 entries), so the key may be in the part it did not read.
    .cli = Split the library into smaller files and give each with --file.
    .agent = Ask the person to split the source library into smaller files so Ibis can read the missing references.
    .app = Split the library into smaller files.
reason-unknown-format = This file is not in a format Ibis reads: { -library-formats }.
    .cli = Choose another file with --file.
    .agent = Ask the person to choose another file.
    .app = Choose another file.
reason-duplicate-record = Two records sent with the request have the same id, counting 1 and "1" as one, so Ibis cannot tell which is meant.
    .cli = Give each record its own id.
    .agent = Give each record its own id.
reason-rejected-record = A record sent with the request is not valid CSL-JSON, so Ibis cites none rather than leave it out.
    .cli = Each record needs an id and a CSL type; fix or remove it.
    .agent = Each record needs an id and a CSL type such as book or article-journal; fix or remove the invalid one.
reason-no-attachment-text = Ibis cannot read this attachment’s text: Zotero has not indexed it, it is a link, or its file is missing, damaged or one Ibis cannot read.
    .cli = Run ibis outline on its reference to see which; in Zotero, Reindex Item adds the text.
    .agent = Tell the user; they can add the text in Zotero with Reindex Item. Do not guess what it says.
reason-attachment-outside-library = This attachment file is outside the library’s folder. You can allow it in Settings › AI Apps › Attachment text.
reason-no-such-pages = This attachment has no text for those pages, or where its pages begin is not known.
    .cli = Run ibis outline on its reference to see which pages have text, or read without --pages.
    .agent = Use the pages outline gives, or read with offset instead when its pages are not known.
reason-destination-exists = Something is already there with that name. Choose another name or place; Ibis never replaces it.
reason-destination-unwritable = Ibis could not write there. Choose a folder that exists and that you can write to, with room left on its disk.
reason-source-not-found = Ibis could not start a source adapter by this name.
    .cli = Check the name after --source and the absolute executable path in source-adapters.json. Run ibis doctor to see the configured adapters.
    .agent = Ask the person to check the source name and its configuration in ibis doctor.
reason-source-manager-closed = The reference manager is not open, and this source reads it only while it is.
    .cli = Open the reference manager and its library, then try again.
    .agent = Ask the person to open the reference manager and its library.
reason-source-library-needed = Several of the reference manager’s libraries are open, so Ibis needs to know which to read.
    .cli = Name one after the source, as in --source endnote=NAME.
    .agent = Ask the person which library to read.
reason-source-library-not-found = None of the reference manager’s open libraries has that name.
    .cli = Open the library in the reference manager, or check its name after --source.
    .agent = Ask the person to open the library in the reference manager.
reason-source-permission = The operating system did not let Ibis ask the reference manager for its library.
    .cli = On macOS, allow it in System Settings, Privacy & Security, Automation, then try again.
    .agent = Ask the person to allow Ibis to control the reference manager in their system’s privacy settings.
reason-source-failed = The source adapter did not read the library: it could not, it stopped, it took too long, or it answered in a way Ibis does not accept.
    .cli = Try again; ibis sources check shows what the adapter answers.
    .agent = Ask the person to run ibis sources check for this source.

## The reading list page in a pack of references (#1953).
app-share-page-title = Reading list
app-share-page-import = References.bib loads these references into Zotero, EndNote or any other reference manager.
app-share-page-pdfs = The PDFs folder holds the PDFs that came with them.

## What a citation could not say in full.

warning-source-field = A field of { $reference } could not be fully converted. Check it in your library.
warning-sentence-case-expected = APA expects sentence case for the title of { $reference }. Its capitalisation was kept as stored, so check it in your document.
loss-locator = the page or location
loss-prefix = the text before
loss-suffix = the text after
loss-author-suppression = the omitted author
loss-rich-text = text formatting
loss-order = the order of the references
notice-needs-document-context = This style numbers citations or places notes across the whole document, which Ibis does not see. Check the result in your document.
notice-reference-entry = This is the full reference entry.
notice-full-first-note = This is the full form a first note uses; later notes to the same work are usually shorter.
notice-year-suffix-withheld = Two of these works share author and year. Add the year letters (such as 2026a and 2026b) in your document, because they depend on its whole reference list.
notice-input-language-unsupported = Ibis does not recognise locator words in this language. Give the page or location in English, such as “p. 12”.

## Citation forms, by their one name.

form-normal = Name in brackets
form-narrative = Name in the sentence
form-author-only = Name only
form-year-only = Year only
form-full = Full reference
form-bibliography-only = Reference list

## Why a library skipped a record or asks for a field to be checked. `.field`
## is used when the source names the field.

cause-not-closed = it never closes
cause-no-key = it has no citation key
cause-missing-value = a field has no value
    .field = { $field } has no value
cause-unbalanced = a field’s braces or quotes do not pair up
    .field = the braces or quotes in { $field } do not pair up
cause-unexpected-text = it has text where a field should be
    .field = { $field } has text Ibis cannot read
cause-unknown-type = its type is not one Ibis knows
cause-conflicting = it has repeated or conflicting field values
    .field = { $field } is given more than once
cause-wrong-cells = it has more or fewer cells than the first row
cause-missing-field = a required field is empty
    .field = { $field } is empty
cause-no-start = its fields come before any TY line
cause-string-definition = an @string definition cannot be read
cause-unreadable = it cannot be read
cause-abbreviation = a field uses an abbreviation that is not defined or cannot be expanded
    .field = { $field } uses an abbreviation that is not defined or cannot be expanded
cause-date = a date cannot be read in full
    .field = { $field } cannot be read in full as a date
cause-names = a list of names cannot be read
    .field = the names in { $field } cannot be read
cause-role = a role has no CSL equivalent, so those names count as contributors
    .field = { $field } has no CSL equivalent, so those names count as contributors
cause-link = a link is private or not a web address, so it is left out
    .field = { $field } is private or not a web address, so it is left out
cause-inheritance = a cross-reference is missing or loops back
    .field = { $field } names an entry that is missing or loops back
cause-inheritance-limit = Ibis reached its limit for reading linked entries
    .field = { $field } reaches Ibis’s limit for reading linked entries
cause-too-large = a field is too large to read
    .field = { $field } is too large to read
cause-identifier = an identifier is not valid
    .field = { $field } is not a valid identifier
cause-language = its language is not one Ibis recognises
    .field = { $field } names a language Ibis does not recognise
cause-tex-command = it uses a TeX command Ibis does not understand, kept as written
cause-unknown-field = a field is not one the format has, so it is left out
    .field = { $field } is not a field the format has, so it is left out
cause-value = a value cannot be read as written
    .field = { $field } cannot be read as written
cause-keys-not-moved = Better BibTeX has not yet moved its keys into Zotero; open Zotero once so it can finish

## The command line’s own sentences about a refusal.

cli-together-refused = { $output } cannot write these references together as asked. Cite them one at a time to see which one fails.
cli-loss-left-out = { $output } cannot show { $what }{ $target }, so it was left out.
cli-loss-flattened = { $output } wrote { $what }{ $target } as plain text.
cli-writing-without-bibliography = no .bib file
cli-loss-unknown = { $output } changed { $what }{ $target } in a way this version of Ibis can’t name. Check the citation.
cli-loss-something = part of the citation
cli-doctor-about = Check your libraries and settings offline, without writing or sending anything
cli-doctor-summary = Ibis { $version } · contract { $contract } · { $methods } engine methods, { $outputs } key outputs, { $styles } citation styles
cli-spelling-match = (spelling match)
cli-no-references = No open library holds any references. Add references to it, or open another library with --file or --zotero. A file must be { -library-formats }. For CSV, use Ibis’s template.
cli-file-help = Open a { -library-formats } file, or a folder of PDFs Ibis has kept; repeat for several libraries
cli-folder-kept = { $folder }: kept { $kept ->
        [one] 1 PDF
       *[other] { $kept } PDFs
    } in ibis-references.bib ({ $unread } with no details Ibis could read); { $retry } to try again later
cli-folder-not-kept = Ibis has not kept this folder’s PDFs yet; run ibis sources keep --file FOLDER first.
cli-file-unreadable = It cannot be read, or it is not a { -library-formats } library; check its permissions and contents.
app-file-dialog-title = Choose a library
app-file-dialog-formats = { -library-formats }
