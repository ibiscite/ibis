# Ibis’s words, for the command line, agents (MCP) and the app (#1675).
# The engine returns codes; each code has one sentence here, which every front
# end shows. A `.cli`, `.agent` or `.app` attribute says what to do next in that
# front end. Ids come from the codes’ wire names, and a test fails on a code
# without words or words without a code. People’s words, not the engine’s
# (design principle 12), and typographic apostrophes.

-library-formats = BibTeX, BibLaTeX, CSL-JSON, RIS, CSV or EndNote XML
# The list of every command (Cmd+K or Ctrl+K, and >): one name wherever it is mentioned.
-commands-name = Commands

## Engine errors: what went wrong, by code.

error-usage = The command isn’t valid.
    .cli = See: ibis --help
    .agent = The arguments don’t fit this tool’s input schema; check the names, types, limits and combinations it allows.
error-bad-input = The input isn’t valid.
    .cli = See: ibis --help
    .agent = The arguments don’t fit this tool’s input schema; check the names, types, limits and combinations it allows.
error-not-found = Nothing matched.
    .agent = Use a ref that search returned.
error-source-unavailable = A library couldn’t be read just now.
    .cli = Try again.
    .agent = Try again shortly.
    .app = Try again.
error-resource-limit = The request or its result is too large.
    .cli = Ask for less.
    .agent = Ask for fewer results.
error-newer-format = A newer version of Ibis wrote this data. Update Ibis.
error-internal = Ibis couldn’t finish this.
    .cli = Please report it at https://github.com/ibiscite/ibis/issues
    .agent = Try again.
    .app = Try again.
error-timed-out = Ibis didn’t answer in time.
error-already-delivered = Ibis already sent this citation for writing. Check the document before sending it again.
error-cancelled = The request was canceled.

## Why, when the code alone cannot say.

reason-unknown-style = No style has that name.
    .cli = List the styles with: ibis styles
    .agent = The styles tool lists them.
reason-unknown-output = No output has that id.
    .cli = List them with: ibis outputs
    .agent = Use a format from this tool’s input schema.
reason-unknown-locale = That citation language isn’t available.
    .cli = List them with: ibis styles --locales
    .agent = The styles tool lists the locales.
reason-duplicate-key = The library gives this citation key to more than one entry, so Ibis skips them all. Give each entry its own key.
reason-damaged-entry = The library has an entry with this citation key, but Ibis couldn’t read it, so it skips that entry.
    .cli = Fix the entry; ibis libraries says which line and why.
    .agent = Tell the person the entry with this key is damaged and needs fixing in their library.
    .app = Fix the entry in your library.
reason-ambiguous-key = Several references use this citation key.
    .cli = Give each one its own key in your library.
    .agent = Use the ref that search returned.
    .app = Give each one its own key in your library.
reason-missing-key = This reference has no citation key.
    .cli = Give it one in your library (in Zotero, its Citation Key field or Better BibTeX), or use --style.
    .agent = Use a style, or ask the person to give it one.
    .app = Choose a citation style.
reason-missing-file = The library file was moved, renamed or removed.
    .cli = Choose its current location with --file.
    .agent = Ask the user to locate the library file, then start a new session.
    .app = Locate the library file.
reason-file-read-timeout = The library file didn’t finish reading in time.
reason-online-only-file = The file is kept online only.
    .cli = Download it to this computer, then try again.
    .agent = Ask the person to download the library file to this computer, then try again.
    .app = Download it to this computer, then try again.
reason-file-changing = The library file is still being saved.
    .cli = Try again once it is saved.
    .agent = Try again shortly.
    .app = Try again once it is saved.
reason-file-permission = Ibis isn’t allowed to open the library file.
    .cli = Check the file’s permissions, then try again.
    .agent = Ask the person to check that Ibis may open the library file.
    .app = Check the file’s permissions, then try again.
reason-app-missing = The Ibis app wasn’t found.
    .cli = Install it, or give its location with --app <path>.
reason-not-ibis = The program given as the Ibis app isn’t Ibis.
    .cli = Give the Ibis app’s location with --app <path>.
reason-no-answer = The Ibis app started but didn’t answer.
    .cli = Open Ibis once by hand, then try again.
reason-online-actions-off = Online actions are off. Turn on { settings-online-actions } in Settings → { settings-libraries }.
    .cli = Or run: ibis settings set online_actions true
reason-online-service-off = The online service this needs is off. Turn it on in Settings → { settings-libraries } → { settings-online-services }.
reason-unpaywall-email-missing = Unpaywall needs your email address. Add it in Settings → { settings-libraries } → { settings-online-services }.
    .cli = Set it with: ibis settings set unpaywall_email you@example.org
reason-online-service = The online service couldn’t answer. Try again later.
reason-online-offline = Ibis couldn’t reach the internet. Check your connection, then try again.
reason-online-limited = The online service asked Ibis to slow down. Wait a minute, then try again.
reason-online-not-found = Ibis couldn’t find a reference for that lookup.
reason-online-input = Enter a public URL, supported identifier or legal citation, title, search phrase, or one BibTeX, RIS, or CSL-JSON reference.
reason-online-pdf = Ibis couldn’t read this local PDF. Check that it is downloaded and can be opened.
reason-online-zotero = Zotero couldn’t save the reference. Open Zotero and try again.
reason-ai-adding-disabled = Adding references is off for this AI app in Ibis Settings.
reason-addition-duplicate = A matching reference is already in the library or awaiting confirmation.
reason-addition-changed = The reference or library changed before Ibis could finish.
reason-upload-sign-in = The service refused the sign-in token. Make a new token with the scope Ibis names, then add it again.
reason-zotero-add-authorization = Open Zotero 10 and authorize Ibis in Settings › AI Apps. Choose Always Allow in Zotero to enable additions.
reason-online-bib = Ibis couldn’t change that BibTeX file. Choose a writable .bib file and check that the entry hasn’t changed.
reason-settings-read-timeout = Reading the Ibis app’s library settings timed out.
reason-no-library-chosen = No library is chosen in Ibis on this computer.
    .cli = Choose one in Ibis, or name one with --file PATH, --zotero or --zotero-group ID.
    .agent = Ask the person to open Ibis and choose their Zotero library or a reference file.
    .app = Choose a library.
reason-zotero-update-needed = Update to Zotero 10 to use your library in Ibis.
reason-zotero-sharing-off = Zotero is open but isn’t sharing your library with other apps.
    .cli = In Zotero, open Settings, Advanced, and turn on Allow other applications on this computer to communicate with Zotero.
    .agent = Ask the person to turn on Allow other applications in Zotero’s Advanced settings.
reason-zotero-profile-needed = Zotero is closed, and Ibis needs to know which of its profiles to read.
    .cli = Open Zotero, or name one with --zotero-profile NAME.
    .agent = Ask the person to open Zotero, or to choose a profile in Ibis or pass --zotero-profile to ibis mcp.
    .app = Open Zotero, or choose a profile.
reason-zotero-needs-opening = Your Zotero library can’t be read while Zotero is closed.
    .cli = Open Zotero, then try again.
    .agent = Ask the person to open Zotero.
reason-zotero-not-found = No Zotero library was found on this computer.
    .cli = Check that Zotero is installed and has been opened once, or use --file.
reason-zotero-no-space = There isn’t enough free space to read Zotero while it is closed.
    .cli = Free some space, or open Zotero.
    .app = Free some space, or open Zotero.
reason-zotero-reference-needed = Choose a reference from a Zotero library.
reason-zotero-pdf-missing = Ibis couldn’t find the PDF for this reference.
reason-zotero-pdf-choice-needed = This reference has several PDFs. Choose one by its attachment key.
    .cli = Use --attachment KEY to choose the PDF.
reason-csv-template = The first row of this CSV file doesn’t match Ibis’s template: it must name a type and a title column, and only columns the template lists.
    .cli = Rename the columns in its first row; the CSV template in Ibis’s compatibility guide lists them.
    .agent = Ask the person to rename the columns in the file’s first row to the template’s.
    .app = Rename the columns in its first row; the CSV template in Ibis’s compatibility guide lists them.
reason-library-cut-short = No reference has this key in what Ibis read, but the library is too large to read in full (Ibis stops at 200,000 entries), so the key may be in the part it didn’t read.
    .cli = Split the library into smaller files and give each with --file.
    .agent = Ask the person to split the source library into smaller files so Ibis can read the missing references.
    .app = Split the library into smaller files.
reason-unknown-format = This file isn’t in a format Ibis reads: { -library-formats }.
    .cli = Choose another file with --file.
    .agent = Ask the person to choose another file.
    .app = Choose another file.
reason-duplicate-record = Two records sent with the request have the same id, counting 1 and "1" as one, so Ibis can’t tell which is meant.
    .cli = Give each record its own id.
    .agent = Give each record its own id.
reason-rejected-record = A record sent with the request isn’t valid CSL-JSON, so Ibis cites none rather than leave it out.
    .cli = Each record needs an id and a CSL type; fix or remove it.
    .agent = Each record needs an id and a CSL type such as book or article-journal; fix or remove the invalid one.
reason-no-attachment-text = Ibis can’t read this attachment’s text: Zotero hasn’t indexed it, it is a link, or its file is missing, damaged or one Ibis can’t read.
    .cli = Run ibis attachments on its reference to see which; in Zotero, Reindex Item adds the text.
    .agent = Tell the user; they can add the text in Zotero with Reindex Item. Don’t guess what it says.
reason-no-pdf-text = This PDF has no text to search; it may be a scan that needs OCR.
reason-pdf-indexing = Ibis is preparing this PDF’s text. Check PDF indexing status, then open the attachment again.
reason-import-format = Choose a BibTeX, RIS or EndNote XML file.
reason-attachment-outside-library = This attachment file is outside the library’s folder and Zotero’s folders. To read or pack it, turn on Read attachment files outside library folders in Ibis Settings › Libraries. You can still open it yourself.
reason-no-such-pages = This attachment has no text for those pages, or where its pages begin isn’t known.
    .cli = Run ibis attachments on its reference to see which pages have text, or read without --pages.
    .agent = Use the pages outline gives, or read with offset instead when its pages aren’t known.
reason-quote-not-found = Those words weren’t found together on a PDF page. Check the wording or search the PDF for a shorter phrase.
reason-quote-needs-pdf = Choose a PDF attachment to quote from.
reason-quote-multiple-pages = These words appear on more than one PDF page. Choose a PDF page or give more of the quotation.
reason-page-images-unavailable = Page images are unavailable here. Ibis draws PDF pages only on a Mac with the Ibis app installed.
reason-destination-exists = Something is already there with that name. Choose another name or place; Ibis never replaces it.
reason-destination-unwritable = Ibis couldn’t write there. Choose a folder that exists and that you can write to, with room left on its disk.
reason-document-citations = Ibis couldn’t read and resolve all the citation keys. Run ibis check on the manuscript for details.
reason-no-document-citations = Ibis found no citation markers with keys. Add a citation such as [@key, p. 12] in Markdown or Quarto, or list the keys to share.
reason-source-not-found = Ibis couldn’t start a source adapter by this name.
    .cli = Check the name after --source and the absolute executable path in source-adapters.json. Run ibis doctor to see the configured adapters.
    .agent = Ask the person to check the source name and its configuration in ibis doctor.
reason-source-manager-closed = The reference manager isn’t open, and this source reads it only while it is.
    .cli = Open the reference manager and its library, then try again.
    .agent = Ask the person to open the reference manager and its library.
reason-source-library-needed = Several of the reference manager’s libraries are open, so Ibis needs to know which to read.
    .cli = Name one after the source, as in --source endnote=NAME.
    .agent = Ask the person which library to read.
reason-source-library-not-found = None of the reference manager’s open libraries has that name.
    .cli = Open the library in the reference manager, or check its name after --source.
    .agent = Ask the person to open the library in the reference manager.
reason-source-permission = The operating system didn’t let Ibis ask the reference manager for its library.
    .cli = On macOS, allow it in System Settings, Privacy & Security, Automation, then try again.
    .agent = Ask the person to allow Ibis to control the reference manager in their system’s privacy settings.
reason-zotero-web-key-needed = Add your zotero.org API key in Settings › Libraries.
reason-zotero-web-key-refused = zotero.org didn’t accept your API key. It may be mistyped, deleted, or no longer allowed to read this library. Add a new key in Settings › Libraries.
reason-store-locked = The password store is locked. Unlock it or replace the saved key.
reason-store-denied = Access to the password store was denied. Check the app’s permissions.
reason-store-unavailable = The system password store is unavailable. Check that it is running.
reason-store-ambiguous = Several keys match this account. Remove them and add one key.
reason-store-failed = The password store couldn’t complete the request. Check the account before trying again.
reason-zotero-web-unfinished = The zotero.org sync is incomplete. Ibis will resume it on the next sync.
reason-settings-invalid = Ibis couldn’t read its settings file. Open Settings to see what’s wrong or reset them. Your library is unchanged.
reason-source-failed = The source adapter didn’t read the library: it couldn’t, it stopped, it took too long, or it answered in a way Ibis doesn’t accept.
    .cli = Try again; ibis sources check shows what the adapter answers.
    .agent = Ask the person to run ibis sources check for this source.

## The reading list page in a pack of references (#1953).
app-share-page-title = Reading list
app-share-page-import = References.bib loads these references into Zotero, EndNote or any other reference manager.
app-share-page-ris = References.ris loads them into a reference manager that reads RIS.
app-share-page-pdfs = The Attachments folder holds the files that came with them.

## What a citation could not say in full.

warning-source-field = A field of { $reference } couldn’t be fully converted. Check it in your library.
warning-sentence-case-expected = APA expects sentence case for the title of { $reference }. Its capitalization was kept as stored, so check it in your document.
loss-locator = the page or location
loss-prefix = the text before
loss-suffix = the text after
loss-author-suppression = the omitted author
loss-rich-text = text formatting
loss-order = the order of the references
notice-needs-document-context = This style numbers citations or places notes across the whole document, which Ibis doesn’t see. Check the result in your document.
notice-reference-entry = This is the full reference entry.
notice-full-first-note = This is the full form a first note uses; later notes to the same work are usually shorter.
notice-year-suffix-withheld = Two of these works share author and year. Add the year letters (such as 2026a and 2026b) in your document, because they depend on its whole reference list.
notice-input-language-unsupported = Ibis doesn’t recognize locator words in this language. Give the page or location in English, such as “p. 12”.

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
cause-unbalanced = a field’s braces or quotes don’t pair up
    .field = the braces or quotes in { $field } don’t pair up
cause-unexpected-text = it has text where a field should be
    .field = { $field } has text Ibis can’t read
cause-unknown-type = its type isn’t one Ibis knows
cause-conflicting = it has repeated or conflicting field values
    .field = { $field } is given more than once
cause-wrong-cells = it has more or fewer cells than the first row
cause-missing-field = a required field is empty
    .field = { $field } is empty
cause-no-start = its fields come before any TY line
cause-string-definition = an @string definition can’t be read
cause-unreadable = it can’t be read
cause-abbreviation = a field uses an abbreviation that isn’t defined or can’t be expanded
    .field = { $field } uses an abbreviation that isn’t defined or can’t be expanded
cause-date = a date can’t be read in full
    .field = { $field } can’t be read in full as a date
cause-names = a list of names can’t be read
    .field = the names in { $field } can’t be read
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
cause-identifier = an identifier isn’t valid
    .field = { $field } isn’t a valid identifier
cause-language = its language isn’t one Ibis recognizes
    .field = { $field } names a language Ibis doesn’t recognize
cause-tex-command = it uses a TeX command Ibis doesn’t understand, kept as written
cause-unknown-field = a field isn’t one the format has, so it is left out
    .field = { $field } isn’t a field the format has, so it is left out
cause-value = a value can’t be read as written
    .field = { $field } can’t be read as written

## The command line’s own sentences about a refusal.

cli-together-refused = { $output } can’t write these references together as asked. Cite them one at a time to see which one fails.
cli-loss-left-out = { $output } can’t show { $what }{ $target }, so it was left out.
cli-loss-flattened = { $output } wrote { $what }{ $target } as plain text.
cli-writing-without-bibliography = no .bib file
cli-loss-unknown = { $output } changed { $what }{ $target } in a way this version of Ibis can’t name. Check the citation.
cli-loss-something = part of the citation
cli-doctor-about = Check your libraries and settings offline, without writing or sending anything
cli-feedback-about = Report a problem or suggest an idea on the public issue page
cli-feedback-idea = Suggest an idea instead of reporting a problem
cli-feedback-link = Open this page to write it. It fills in only the Ibis version and your system, and nothing is sent until you submit it.
    { $url }
cli-doctor-summary = Ibis { $version } · contract { $contract } · { $methods } engine methods, { $outputs } key outputs, { $styles } citation styles
cli-spelling-match = (spelling match)
cli-no-references = No open library holds any references. Add references to it, or open another library with --file, --zotero or --zotero-web. A file must be { -library-formats }. For CSV, use Ibis’s template.
cli-related-help = With --online and one DOI, ask OpenAlex for up to 25 references or citing works
cli-file-help = Open a { -library-formats } file, or a folder of PDFs Ibis has kept; repeat for several libraries
cli-folder-kept = { $folder }: kept { $kept ->
        [one] 1 PDF
       *[other] { $kept } PDFs
    } in ibis-references.bib ({ $unread } with no details Ibis could read); { $retry } to try again later
cli-folder-not-kept = Ibis hasn’t kept this folder’s PDFs yet; run ibis sources keep --file FOLDER first.
cli-file-unreadable = It can’t be read, or it isn’t a { -library-formats } library; check its permissions and contents.
app-file-dialog-title = Choose a library
app-file-dialog-formats = { -library-formats }

## The app’s native windows and dialogs, and its words about other apps.

app-window-picker = Ibis Picker
app-window-settings = Ibis Settings
picker-native-settings-libraries = Libraries
picker-native-settings-paste-access = Paste access
picker-native-settings-give-back = Restore the clipboard after pasting
picker-native-settings-give-back-description = A second after a paste, Ibis puts back what you had copied, when macOS lets Ibis read the clipboard without asking. Passwords, copies an app marks as private and text copied in Ibis aren’t put back. An app that is slow to read a paste could get your earlier copy instead.
picker-native-settings-give-back-words = clipboard restore earlier history manager
picker-native-settings-library-description = Choose the library Ibis searches.
settings-library-details-description = What each library holds, and how to fix one Ibis can’t read.
picker-native-settings-picker = Picker
picker-native-edit-menu = Edit
picker-native-redo = Redo
picker-native-cut = Cut
picker-native-copy = Copy
picker-native-paste = Paste
picker-native-select-all = Select All
picker-native-login-item-remove = Remove Login Item
picker-native-window-menu = Window
picker-native-close-window = Close Window
picker-native-help-menu = Help
picker-native-paste-step-return = Return to your document and open Ibis again. Press Return to try again.
picker-native-shortcut-needs-modifier =
    { $platform ->
        [windows] Include Ctrl or Alt. Shift alone isn’t enough.
       *[other] Include Control, Option or Command. Shift alone isn’t enough.
    }
picker-native-copy-diagnostics = Copy Diagnostics
picker-native-diagnostics-copied = Diagnostics copied. They hold no titles, keys or file paths.
# Read by screen readers; never the citation.
app-window-notice = Ibis notice
app-open-link-title = Open Link
app-open-link-copied = Ibis couldn’t open your browser. The link was copied: paste it into your browser.
# The link follows on its own line.
app-open-link-failed = Ibis couldn’t open your browser. Open this link in your browser:
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
app-paste-list-before-27 = Accessibility
app-paste-list-since-27 = Device Control and Data Access
# A change an AI app proposes for the library. $title and $label name the reference.
# Why an addition was refused. $field names a field. $count and $kib are numbers.
-proposal-ask-again = Ask the app that made it to propose the change again.
-proposal-choose-library = Use `additions` to see open writable libraries, or ask the user to open one.
-proposal-edit-input = Revise the proposal and try again.
refusal-unknown-proposal = No proposal has this id.
    .cli = Run `ibis proposals list` with the same options to find the id.
    .app = Open Added by AI in Settings to refresh the list.
refusal-proposal-unreadable = This proposal’s file can’t be read.
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
    .agent = Propose the change again.
refusal-store-unreadable = Ibis couldn’t read the proposals folder. Check that Ibis can read it, then try again.
refusal-not-saved = The proposal couldn’t be saved beside Ibis’s settings. Check that Ibis can write there, then try again.
refusal-too-many = { $count } proposals are waiting already.
    .cli = Use `ibis proposals list` to find proposals you can reject.
    .app = Confirm or decline a waiting addition to make room.
    .agent = Use `additions` to list yours and ask the user to confirm them in Ibis.
refusal-too-large = A proposal holds at most { $kib } KiB.
    .agent = Shorten the proposed change or split it into smaller proposals.
refusal-decided = This proposal was applied or rejected already.
refusal-cancelled = { home-cancelled }
refusal-invalid = A field in this proposal can’t be used.
    .agent = { -proposal-edit-input }
refusal-invalid-field = `{ $field }` can’t be used in a proposal.
    .agent = { -proposal-edit-input }
refusal-no-target = Choose a library to add to.
    .agent = { -proposal-choose-library }
refusal-unknown-library = The named library isn’t open.
    .agent = { -proposal-choose-library }
refusal-unknown-reference = The reference isn’t in an open library; search again.
refusal-library-kind = Choose a BibTeX or Zotero library to add references.
    .app = Choose a BibTeX or Zotero library for the new reference.
    .agent = { -proposal-choose-library }
refusal-already-in-library = { reason-addition-duplicate }
    .agent = Search the library for the existing reference.
refusal-not-open = The library isn’t open in Ibis.
    .app = Open the proposal’s library in Ibis, then try again.
refusal-changed = { reason-addition-changed }
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
    .agent = Search for the current reference and propose the change again.
refusal-folder-changed = The PDF folder or its bibliography changed while Ibis was keeping PDFs. Run the command again.
refusal-key-taken = Another entry now uses this citation key; nothing was written.
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
refusal-no-free-key = All the candidate citation keys are in use in this library.
    .agent = { -proposal-choose-library }
refusal-damaged = Some entry in the file can’t be read, so Ibis leaves the file alone.
    .cli = Check the library for malformed entries.
    .app = Check the library for malformed entries.
    .agent = Ask the user to check the library for malformed entries.
refusal-string-conflict = Both files define the same @string differently, so Ibis doesn’t merge them.
    .cli = Make the two definitions agree, then merge again.
    .app = Make the two definitions agree, then merge again.
    .agent = Ask the user to make the two @string definitions agree, then merge again.
refusal-repeated = Two entries in the file have this citation key.
    .cli = Give each entry a unique key in the library file.
    .app = Give each entry a unique key in the library file.
    .agent = Ask the user to give each entry a unique key in the library file.
refusal-unreadable = The library file can’t be read as text.
    .cli = Check that the library file is still in place and readable.
    .app = Check that the library file is still in place and readable.
    .agent = Ask the user to check that the library file is still in place and readable.
refusal-backup-failed = A backup of the file couldn’t be written; nothing was changed.
    .app = Check that Ibis can write to its settings folder and that there is free disk space, then try again.
refusal-not-written = The file couldn’t be written; nothing was changed.
    .app = Check that the library file is writable and that there is free disk space, then try again.
refusal-not-downloaded = None of the free PDFs could be downloaded; nothing was changed.
    .cli = The sites may show the PDF only on their web page. Open the reference's link to save it yourself.
    .app = The sites may show the PDF only on their web page. Open the reference's link to save it yourself.
refusal-adding-disabled = { reason-ai-adding-disabled }
refusal-zotero-authorization = { reason-zotero-add-authorization }
refusal-zotero-write = { reason-online-zotero }
refusal-lookup-off = Online actions are off, so Ibis can’t look up this identifier.
    .cli = Turn on { settings-online-actions } in Settings → { settings-libraries }, or give a title.
    .app = Turn on { settings-online-actions } in Settings → { settings-libraries }, or give a title.
    .agent = Ask the user to turn on { settings-online-actions } in Ibis Settings → { settings-libraries }, or send `fields` with a title.
refusal-lookup-not-found = No catalog record matches this identifier.
    .agent = Check the identifier, or send `fields` with a title.
refusal-lookup-unavailable = { reason-online-service }
    .agent = Try again later, or send `fields` with a title.
refusal-zotero-read-only = This Zotero group is read-only for you. Choose My Library or a group you can edit.
refusal-kept-by-better-bibtex = Better BibTeX rewrites this file from Zotero, so Ibis doesn’t change it.
    .cli = Make the change in Zotero, or choose a .bib that only Ibis writes.
    .app = Make the change in Zotero, or choose a .bib that only Ibis writes.
    .agent = Propose the reference for the user's Zotero library instead, or ask the user for a .bib that only Ibis writes.

# The updater's dialogs. $version and $current are version numbers.
app-update-question-title = Check for updates automatically?
app-update-question = Ibis can check GitHub for a newer version a few times a day. It asks GitHub for one small file; GitHub sees your IP address and the Ibis version. Nothing from your library is sent, and updates install only when you agree.
app-update-check-automatically = Check Automatically
app-update-not-now = Not Now
app-update-offer-title = An update is available
app-update-offer = Ibis { $version } is available; you have { $current }.
app-update-offer-steps = Ibis will download it, check its signature, install it and restart.
app-update-offer-question = Install this update and restart Ibis?
app-update-later = Later
app-update-install = Install and Restart
app-update-cancel = Cancel
app-update-install-failed = The update couldn’t be installed. Try again later. If Ibis no longer opens, download and reinstall the newest version from GitHub.
app-updates-title = Updates

## The app’s own sentence about a citation.

app-loss = This output can’t fully show { $what }.
    .named = This output can’t fully show { $what } for { $reference }.
app-project-warning =
    { $state ->
        [missing] { $key } is missing from { $name }.
        [repeated] { $key } appears more than once in { $name }.
        [may-name-another] { $key } may name another reference in { $name }.
       *[could-not-check] Couldn’t check { $key } against { $name }.
    }
app-tray-open = Open Ibis
app-tray-open-shortcut = Open Ibis ({ $shortcut })
# The Mac's modifier keys by name, where a menu cannot draw its symbols.
app-key-control = Control
app-key-option = Option
app-key-shift = Shift
app-key-command = Command
app-tray-choose = Choose File…
app-tray-zotero = Zotero
app-tray-retry = Try Again
app-tray-settings = Settings…
app-tray-update = Check for Updates…
app-tray-update-ready = Update to Ibis { $value }…
app-tray-help = Help
app-tray-quit = Quit { $name }
app-tray-shortcuts = Keyboard Shortcuts
app-tray-whats-new = What’s New
app-tray-problem = Report a Problem…
app-tray-idea = Suggest an Idea…
app-tray-reset = Reset Window Position
app-tray-fix-library = Fix in Ibis…
app-tray-open-file = Open { $name }
app-service-needs-passage = Select a short passage to search for references.
app-service-needs-doi = Select one DOI to look up.
app-tray-library = Library
app-tray-no-library = No library yet
app-tray-opening = Opening { $name }…
app-tray-reading = Reading { $name }…
app-tray-count = { $name } · { $count } references
app-tray-count-one = { $name } · 1 reference
app-tray-zotero-newer = Zotero needs a newer Ibis
app-tray-file-missing = { $name } was moved or is unavailable
app-tray-file-unreadable = { $name } couldn’t be read
app-tray-file-format = { $name } isn’t a supported library file
app-tray-file-csv = { $name } needs the Ibis CSV template
app-tray-file-too-large = { $name } is larger than 64 MiB
app-tray-file-invalid = { $name } doesn’t contain valid references
app-tray-zotero-sharing = Zotero isn’t sharing your library
app-tray-zotero-profile = Choose which Zotero profile to read
app-tray-zotero-missing = No Zotero library was found
app-tray-zotero-closed = Open Zotero to read your library
app-tray-zotero-no-space = Free some space or open Zotero to read your library
app-tray-zotero-group-missing = A chosen Zotero group library couldn’t be found
app-tray-zotero-work-limit = Zotero took too long to read
app-tray-not-updated = { $name } couldn’t be updated
app-tray-not-opened = { $name } couldn’t be opened
app-tray-version-copy-failed = The version couldn’t be copied. Try again.
app-tray-fix-problem = Fix 1 Problem…
app-tray-fix-problems = Fix { $count } Problems…
app-tray-fix-failed = The library couldn’t be opened for editing. Open it from the picker to try again.
app-tray-spoken-reading = Ibis, reading { $name }
app-tray-spoken-problem = Ibis, { $problem }
app-tray-spoken-empty = Ibis, no library yet
app-tray-spoken-ready = Ibis, ready
app-saved-title = Save References Cited Since Opening
app-saved-file = Cited since opening
app-saved-page = References cited since opening

## What macOS shows from the app's Info.plist in each language: why Ibis asks
## for a permission, and its items in the Services menu. Keep each English
## text the same as native/macos/Info.plist.
macos-usage-apple-events = Ibis puts citations into your Word document as fields that update, as Zotero does.
macos-usage-screen-capture = Ibis reads text in the area you draw to search your library on this device.
macos-service-cite = Cite with Ibis
macos-service-doi = Look Up DOI with Ibis

## What macOS shows for Ibis outside its windows: Shortcuts, Spotlight, Siri
## and the Control Center control. macOS reads these from the app's strings
## files, which `node scripts/gen.mjs` writes. A message with variables is
## keyed by its English text, as macOS keys phrases and summaries; keep each
## variable, and `{ $applicationName }` in every phrase.
intent-open-ibis = Open Ibis
intent-open-picker = Open Ibis Picker
intent-open-picker-summary = Open Ibis searching for { $query }
intent-control-about = Search your library and cite a reference.
intent-search-references = Search References
intent-search-references-summary = Search references for { $query }
intent-cite = Cite References
intent-cite-summary = Cite { $references } in { $format }
intent-cite-rich-text = Cite References as Rich Text
intent-cite-rich-text-short = Cite as Rich Text
intent-cite-rich-text-summary = Cite { $references } as rich text in { $format }
intent-bibliography = Bibliography of References
intent-bibliography-summary = Make a bibliography of { $references } in { $style }
intent-document-bibliography = Bibliography of a Document
intent-document-bibliography-summary = Make a bibliography of { $document } in { $style }
intent-look-up = Look Up a DOI, arXiv ID, or ISBN
intent-look-up-short = Look Up Identifier
intent-look-up-summary = Look up { $identifier }
intent-add-to-library = Add to Library
intent-add-to-library-about = Review one BibTeX entry or identifier in Ibis before adding it.
intent-add-to-library-summary = Add { $reference } to the library
intent-check-document = Check Document
intent-check-document-summary = Check citations in { $document }
intent-check-citations = Check Citations
intent-check-citations-summary = Check citations in { $text }
intent-copy-mcp-setup = Copy MCP Setup
intent-copy-mcp-setup-summary = Copy MCP setup for { $app }
intent-search = Search
intent-references = References
intent-format = Format
intent-style = Style
intent-document = Document
intent-identifier = Identifier
intent-entry-or-identifier = BibTeX Entry or Identifier
intent-text = Text
intent-ai-app = AI App
intent-reference = Reference
intent-title = Title
intent-authors = Authors
intent-year = Year
intent-citation-format = Citation Format
intent-bibliography-style = Bibliography Style
intent-phrase-open = Open the { $applicationName } picker
intent-phrase-search = Search { $applicationName } references
intent-phrase-cite = Cite references with { $applicationName }
intent-phrase-cite-rich-text = Cite as rich text with { $applicationName }
intent-phrase-bibliography = Make a bibliography with { $applicationName }
intent-phrase-document-bibliography = Make a document bibliography with { $applicationName }
intent-phrase-look-up = Look up an identifier with { $applicationName }
intent-phrase-add = Add a reference to { $applicationName }
intent-phrase-check = Check a document with { $applicationName }
intent-phrase-mcp = Copy { $applicationName } MCP setup

## The app’s own words when a library cannot be read or a command fails.
# Most are joined into a longer line, so they start in lower case.

app-library-file-unavailable = the library file couldn’t be read
app-library-file-online-only = the library file is online-only; download it to this computer first
app-library-file-changing = the library file is still being saved; try again once it is saved
app-library-file-permission = Ibis isn’t allowed to open the library file; check its permissions
app-library-file-moved = the library file was moved, renamed or removed
app-library-file-timed-out = the library file didn’t finish reading in time
app-library-file-invalid = the library file doesn’t contain valid reference data
app-library-file-too-large = the library file is larger than 64 MiB; split it into smaller files, or keep the library in Zotero
app-library-file-unfinished = the library file contains an unfinished entry
app-library-work-limit = the library exceeded the load work limit; split it into smaller files, or keep the library in Zotero
app-library-file-not-utf8 = the library file isn’t UTF-8 text; save it as UTF-8
app-library-zotero-sharing-off = Zotero is open but isn’t sharing your library with other applications
app-library-zotero-profile-needed = choose which Zotero profile to read
app-library-zotero-closed = Zotero’s library can’t be read while it is closed
app-library-zotero-not-found = no Zotero library was found on this computer
app-library-zotero-no-space = there isn’t enough free space to read Zotero while it is closed; free some space or open Zotero
app-library-zotero-cancelled = reading Zotero was canceled
app-library-zotero-work-limit = reading Zotero exceeded its work limit
app-library-zotero-newer = this Zotero database is newer than Ibis can read
app-library-zotero-group-not-found = a chosen Zotero group library wasn’t found; check that you are still a member
app-library-zotero-try-again = Zotero couldn’t be read just now; try again
app-library-zotero-web-key-needed = Add your zotero.org API key in Settings › Libraries
app-library-zotero-web-key-refused = zotero.org didn’t accept your API key; it may be mistyped, deleted, or no longer allowed to read this library
app-library-zotero-web-unfinished = The zotero.org sync is incomplete. Ibis will resume it on the next sync
app-library-zotero-web-offline = zotero.org couldn’t be reached; check your connection
app-library-zotero-web-busy = zotero.org asked Ibis to wait before syncing again
app-library-zotero-web-not-found = zotero.org has no such library, or your key can’t see it
app-library-zotero-web-try-again = zotero.org couldn’t be read just now; try again
app-library-not-local = the chosen file isn’t on this computer
app-library-stopped = loading the library stopped unexpectedly
# $error is one of the sentences above.
app-library-kept = { $error }; keeping the last loaded references
# $name is the library’s name; $error is one of the sentences above.
app-library-retained-not-updated = the retained library { $name } couldn’t be updated: { $error }
app-library-not-refreshed = The library couldn’t be refreshed; keeping the last loaded references.
app-library-retained-not-refreshed = The retained library couldn’t be refreshed; keeping the last loaded references.
app-library-not-saved = the library opened but couldn’t be saved for next time: { $error }
app-command-snapshot-changed = The library changed. Search again.
app-command-library-loading = library is loading
app-command-cancelled = canceled
app-command-shared-citation-key = the citation key `{ $key }` belongs to more than one reference
app-command-citation-too-large = This citation has too much text. Shorten its fields or remove references.
app-command-not-prepared = The citation couldn’t be prepared. Try again.
app-command-source-not-opened = The source couldn’t be opened. Try again.

## The app’s interface.

# Citation language and text direction have separate owners.
# Settings interface copy; native guidance and key notation keep their owners.
settings-pages = Settings pages
settings-general = General
settings-shortcuts = Shortcuts
settings-shortcuts-line = Change keys for commands in the picker.
settings-startup = Startup
settings-shortcut-line = Opens Ibis from any app.
settings-picker-keys = In the picker
settings-key-line = Works while the picker is open.
settings-key-help = Press a new key combination to change it, or reset it to the default. Ibis refuses a combination the system or another Ibis key already uses.
settings-key-words = shortcut key keyboard hotkey accelerator binding
settings-key-notice-action = Notice Action
settings-key-deliver = Paste or Copy Citation
settings-key-unreadable = Ibis can’t use that key. Try a letter, number or function key with a modifier.
settings-key-needs-modifier =
    { $platform ->
        [macos] Add Control, Option or Command, so typing in the search field still works.
       *[other] Add Control or Alt, so typing in the search field still works.
    }
settings-key-system = The system or text editing already uses that combination.
settings-key-taken-open = The shortcut that opens Ibis already uses that combination.
settings-key-taken = { $command } already uses that combination.
settings-shortcut-edge-line = Ctrl+Shift+Y also opens Edge Collections; change it here if you use them.
settings-shortcut-edge = Ctrl+Shift+Y also opens Collections in Microsoft Edge; Ibis takes it while running. Change it here if you use Collections.
settings-library-ready =
    { $count ->
        [one] Ready · { $count } reference
       *[other] Ready · { $count } references
    }
settings-library-missing = Can’t find this file
settings-library-unreadable = Can’t read this library
settings-library-sharing-off = Zotero isn’t sharing it
settings-library-not-opened = Opens with the picker
settings-online-actions = Online actions
settings-projects = Projects
settings-projects-line = Choose a citation format and an optional bibliography for each project.
settings-project-add = Create Project
settings-project-name = Project Name
settings-project-format = Citation Format
settings-project-bibliography = Bibliography
settings-project-append-bibliography = Add cited references to the bibliography
settings-project-choose-bibliography = Choose BibTeX File…
settings-project-clear-bibliography = Clear Bibliography
settings-project-remove = Remove Project
settings-project-save = Save Project
settings-project-none = No Project
settings-online-actions-help = Only selected services receive an identifier, link, or search phrase when you ask.
settings-online-actions-words = privacy internet network PubMed Crossref OpenAlex Wayback retraction lookup check links archive
settings-online-services = Online services
settings-online-services-line = Nothing is sent to a service until you switch it on.
settings-online-services-help = Nothing is sent to a service until you switch it on. With Online actions on, a link to software or media is looked up where it lives: PyPI, npm, CRAN, GitHub, Zenodo, YouTube, Vimeo, Spotify or Apple Podcasts.
settings-online-services-words = privacy internet network services Crossref DataCite PubMed arXiv Open Library OpenAlex Wayback archive Unpaywall ORCID email open access software PyPI npm CRAN GitHub Zenodo YouTube Vimeo Spotify podcast
settings-online-service-crossref = Crossref and DataCite
settings-online-service-crossref-line = Sends a DOI or a title and year to doi.org, Crossref and DataCite to look up, check, or check for retractions.
settings-online-service-pubmed = PubMed
settings-online-service-pubmed-line = Sends a PMID or PMCID to NCBI to look up an article.
settings-online-service-arxiv = arXiv
settings-online-service-arxiv-line = Sends an arXiv ID to arXiv to look it up.
settings-online-service-open-library = Open Library
settings-online-service-open-library-line = Sends an ISBN to Open Library to look it up.
settings-online-service-openalex = OpenAlex
settings-online-service-openalex-line = Sends your search terms to OpenAlex. A related-work lookup sends the DOI you specify.
settings-online-service-wikidata = Wikidata
settings-online-service-wikidata-line = Sends a QID to Wikidata to look up that item and any linked author or publication names.
settings-online-service-clinical-trials = ClinicalTrials.gov
settings-online-service-clinical-trials-line = Sends an NCT number to ClinicalTrials.gov to look up the trial.
settings-online-service-federal-register = Federal Register
settings-online-service-federal-register-line = Sends a document number to the Federal Register to look up the document.
settings-online-service-court-listener = CourtListener
settings-online-service-court-listener-line = Checks volume, reporter and page online. Requires COURTLISTENER_API_TOKEN in the engine environment.
settings-online-service-wayback = Internet Archive
settings-online-service-wayback-line = Sends a link to the Wayback Machine to find a snapshot. It saves a public snapshot only when you ask.
settings-online-service-websites = Linked websites
settings-online-service-websites-line = Asks the website a reference links to whether the link still works.
settings-online-service-unpaywall = Unpaywall
settings-online-service-unpaywall-line = Sends a DOI and your email to Unpaywall to find a free copy.
settings-online-service-orcid = ORCID
settings-online-service-orcid-line = Sends a DOI to ORCID to find the names its authors registered.
settings-online-service-needs-email = Needs your email
settings-unpaywall-email = Email for Unpaywall
settings-unpaywall-email-line = Unpaywall needs an email address, sent only to Unpaywall with each check.
settings-unpaywall-email-placeholder = you@example.org
settings-permissions = Privacy and Permissions
settings-permissions-access = Access
settings-permissions-history = History
settings-permission-words = permission accessibility privacy security allow access
settings-ai = AI & Integrations
settings-word-title = Microsoft Word
settings-word-fields = Editable citations in Word
settings-word-fields-line = Enter puts in citations that update, as Zotero’s do; off pastes plain text.
settings-word-fields-words = word microsoft office fields live update editable plain text zotero docx
settings-word = Ibis pane in Word
settings-word-line = Optional: a panel beside your document that lists its citations.
settings-word-help = Ibis makes a certificate that only this computer uses, asks you to trust it, and adds the Ibis pane to Word. Citations are kept in Zotero’s own format, so Zotero can update them too.
settings-word-words = word microsoft office add-in addin pane plugin bibliography fields zotero docx
settings-word-ready = Ready · In Word, click Ibis on the Home tab. If Word starts without it, open Ibis once from Add-ins › Developer Add-ins.
settings-word-needed = Not set up
settings-word-working = Setting up · Confirm the security prompt, which may be behind this window
settings-word-removing = Removing · Confirm the security prompt, which may be behind this window
settings-word-missing = Word isn’t on this computer
settings-word-set-up = Set Up Word…
settings-word-remove = Remove
settings-word-stopped = Stopped · The Ibis pane in Word can’t reach Ibis
settings-word-restart = Restart
settings-word-port-busy = Another program is using port 37477, which the Ibis pane needs · Quit it, then try again
settings-word-try-again = Try Again
settings-word-expired = The pane’s certificate is ending · Renew it and confirm the security prompt
settings-word-renew = Renew…
settings-word-outdated = Word has an older Ibis pane
settings-word-update = Update
settings-word-refresh-blocked = Word needs the add-in refreshed · macOS keeps Ibis out of Word’s folder. Show Files opens both folders: drag the new ibis-word.xml onto the old one, choose Replace, then restart Word.
settings-word-show-files = Show Files
settings-updates = Updates
settings-updates-words = update upgrade version new release nightly
settings-updates-check = Check for updates
settings-updates-check-description = Ibis looks for a newer version on GitHub a few times a day.
# $value is a time the app shows, such as 10:14.
settings-updates-checked = Last checked { $value }
settings-updates-never = Not checked yet
settings-updates-checking = Checking…
# $value is the new version, such as 0.5.
settings-updates-available = Ibis { $value } is available
# $value is the new version, such as 0.5.
settings-updates-downloading = Downloading Ibis { $value }…
settings-updates-failed = Couldn’t check. Ibis tries again later.
# $value is the package manager that installed Ibis, such as Nix.
settings-updates-managed = { $value } keeps Ibis up to date. Update Ibis the way you update your other { $value } packages.
# $value is the new version, such as 0.5.
settings-updates-ready = Ibis { $value } is ready
settings-updates-check-now = Check Now
settings-updates-restart = Restart to Update
settings-updates-install = Install and Relaunch
settings-updates-automatic = Keep Ibis up to date
settings-updates-automatic-line = Installs a new version while you aren’t using Ibis.
settings-updates-automatic-description = Installs a new version while you aren’t using Ibis. When this is off, a new version waits until you choose Restart to Update.
settings-updates-damaged = The download didn’t match what the release lists, so Ibis removed it. Try again later.
settings-updates-folder-locked = Ibis can’t write to its own folder. Get the new version from its release page.
settings-updates-io = Couldn’t save the update. Check there is free space, then try again.
settings-updates-whats-new = What’s New
# A desktop notification. $value is the new version, such as 0.5.
updates-available-title = Ibis { $value } is available
updates-available-body = Open Settings to install it.
settings-updates-channel = Updates from
settings-updates-channel-line = Stable gets tested releases; Nightly gets the newest changes.
settings-updates-channel-description = Stable gets tested releases; Nightly gets the newest changes. Switching to Stable keeps your version until a newer Stable release comes out.
settings-updates-channel-stable = Stable
settings-updates-channel-nightly = Nightly
settings-paste-access-line =
    { $platform ->
        [macos] Lets Ibis press ⌘V in the app you came from.
       *[other] Lets Ibis press Ctrl+V in the app you came from.
    }
picker-native-settings-give-back-line = Puts back what you had copied, a second after a paste.
look-text-size-line = The size of words in the picker and in Settings.
settings-text-size-words = text size font bigger smaller larger zoom
settings-row-authors = Show authors
settings-row-authors-line = Each result names who wrote it under its title.
settings-row-year = Show year
settings-row-year-line = Each result shows its date at the end of its row.
settings-row-venue = Show journal or site
settings-row-venue-line = Each result names where it appeared, such as its journal or website.
settings-doi-words = digital object identifier DOI
settings-tags-words = keywords tags row details
settings-row-details-words = row details byline authors year date journal venue website site show hide
settings-preview-panel = Open Peek alongside the picker
settings-preview-panel-line = Shows the highlighted reference’s citation and bibliography entry as you search.
settings-preview-panel-words = preview panel citation bibliography peek quick look
settings-file = Settings file
settings-file-line = Every setting lives in one text file you can edit.
settings-file-open = Open Settings File
settings-file-unreadable = Ibis can’t use this file until it’s mended: { $reason }
settings-file-unknown = Ibis doesn’t use these settings, so it leaves them as they are: { $names }.
settings-file-sync-copies = A sync service made a copy of this file: { $names }. Ibis uses only settings.json. Check the copy for changes you want, then delete it.
settings-file-words = settings file json text edit editor config configuration advanced
settings-reset-all = Reset all settings
settings-reset-all-line = Puts every setting back as Ibis came, apart from your library.
settings-reset-all-button = Reset All Settings
settings-reset-all-confirm = Reset all settings?
settings-reset-all-confirm-line = Your preferences will return to their defaults. You can undo the reset for eight seconds.
settings-reset-all-confirm-button = Reset
settings-reset-all-done = All settings reset.
settings-reset-all-words = reset defaults restore clear start over
settings-repair-ibis = Repair Ibis
settings-repair-ibis-line = Sets up again what Ibis added to Word, Obsidian and AI apps, if anything stopped working.
settings-repair-ibis-button = Repair…
settings-repair-ibis-words = repair fix broken reinstall word obsidian add-in plugin
settings-remove-ibis = Remove Ibis
settings-remove-ibis-line = Removes Ibis from Word, Writer, Obsidian and AI apps and keeps libraries and settings.
settings-remove-ibis-button = Remove…
settings-remove-ibis-words = remove uninstall delete clean up
maintenance-repair-title = Repair Ibis?
maintenance-repair-line = Ibis will do this:
maintenance-repair-button = Repair
maintenance-repair-nothing = Nothing needs repair
maintenance-repair-nothing-line = Everything Ibis added to other apps is set up and current.
maintenance-repair-done = Ibis is repaired
maintenance-remove-title = Remove Ibis?
maintenance-remove-line = Ibis will make the changes below and quit. Your libraries, documents and settings stay.
maintenance-remove-button = Remove
maintenance-remove-done = Ibis is out of your other apps
maintenance-remove-done-line-macos = Ibis will quit and show itself in Finder. Move it to the Bin to finish.
maintenance-remove-done-line-windows = Ibis will quit and open Installed apps. Choose Ibis there, then Uninstall.
maintenance-remove-done-line-linux = Ibis will quit. Remove the Ibis app in your software app to finish.
maintenance-ok = OK
maintenance-failed = Some steps didn’t finish
maintenance-step-installation-remove = Remove the per-user app, launcher and command
maintenance-step-installation-repair = Restore the per-user launcher and command
maintenance-remove-done-line-user = Ibis will quit. The per-user installation has been removed.
maintenance-step-word-remove = Take the Ibis add-in and its certificate out of Word
maintenance-step-word-repair = Set up the Ibis pane in Word again
maintenance-step-libreoffice-remove = Remove the Ibis add-on from LibreOffice Writer
maintenance-step-obsidian-remove = Take the Ibis plugin out of the { $target } vault
maintenance-step-obsidian-repair = Update the Ibis plugin in the { $target } vault
maintenance-step-ai-remove = Take Ibis out of { $target }
maintenance-step-ai-repair = Update Ibis in { $target }
maintenance-step-cache-remove = Delete downloaded data Ibis can fetch again
maintenance-step-failed = { $step }: didn’t finish. { $detail }
settings-density-words = rows spacing compact comfortable list size
settings-about = About Ibis
settings-about-description = The version, updates and where Ibis comes from.

settings-sidebar-using = Using Ibis
settings-sidebar-connections = Connections
settings-sidebar-control = Control
settings-citing = Citing
settings-integrations = Integrations
settings-online = Online
settings-more = More options
settings-library-source = Source
settings-library-reload = Reload Library
settings-reload = Reload
settings-library-reload-line = Read the latest references from your library.
settings-zotero-profile = Zotero profile
settings-zotero-profile-line = Choose the library Ibis reads when Zotero is closed.
settings-zotero-profile-default = Ask when needed
settings-zotero-groups = Zotero libraries and groups
settings-zotero-groups-line = Choose which Zotero libraries to search.
settings-zotero-personal = My Library
settings-zotero-group = Group
settings-zotero-groups-unavailable = Open Zotero to see the available groups.
settings-zotero-better-bibtex = Use Better BibTeX keys
settings-zotero-better-bibtex-line = Use keys from Better BibTeX when Zotero has no key of its own. Reload the library after changing this choice.
settings-zotero-auto-export = Keep a .bib current
settings-zotero-auto-export-how = How
settings-zotero-auto-export-missing = Better BibTeX isn’t installed
settings-zotero-auto-export-missing-line = For LaTeX, Pandoc or Overleaf, the Zotero plugin Better BibTeX can keep a .bib current. Install it in Zotero from Tools › Plugins.
settings-zotero-auto-export-none = No automatic export yet
settings-zotero-auto-export-none-line = In Zotero, export your library or a collection as Better BibLaTeX or Better BibTeX and tick Keep updated.
settings-zotero-auto-export-on = Better BibTeX keeps it current
settings-zotero-auto-export-on-line = Better BibTeX updates { $files } from Zotero. Ibis reads them and never changes them.
settings-library-kept = Kept by Better BibTeX
settings-library-kept-line = Better BibTeX rewrites this file from Zotero, so Ibis reads it and never changes it. Add references in Zotero.
settings-citing-formats = Formats
settings-default-format = Default citation and bibliography format
settings-default-format-line = Set the usual style for citations and bibliographies in documents.
settings-default-key-format = Default citation key format
settings-default-key-format-line = Set the usual way to insert citation keys in LaTeX, Markdown, and other text editors.
settings-format-default = Suggested format
settings-app-formats = App formats
settings-app-formats-line = Manage formats you remembered for individual apps and sites.
settings-edit-app-formats = Manage Formats
settings-app-formats-empty = No app or site formats remembered yet.
settings-citation-locale = Citation language
settings-citation-locale-line = Use this language for terms, dates and punctuation in formatted citations.
settings-citation-style-default = Use the style’s language
settings-picker-appearance = Appearance
settings-picker-row-fields = Result details
settings-picker-behaviour = Behavior
settings-double-click = Send on double-click
settings-double-click-line = Double-click a selected reference to perform the same action as Return.
settings-double-click-words = mouse click paste copy citation
settings-commands-in-search = Open commands with >
settings-commands-in-search-line = Start a search with > to find picker commands.
settings-commands-in-search-words = greater-than command palette actions
settings-item-type = Show item type
settings-item-type-line = Show an icon for each reference’s type beside its title.
settings-item-type-words = icon book article kind type row fields
settings-picker-size = Picker size
settings-picker-size-line = Choose how much space the picker takes on screen.
settings-picker-size-words = window width height compact large
settings-picker-compact = Compact
settings-picker-standard = Standard
settings-picker-large = Large
settings-search-icon = Search icon
settings-search-icon-line = Choose the symbol beside the picker search field.
settings-search-icon-words = bird magnifier logo none header
settings-search-icon-bird = Ibis bird
settings-search-icon-magnifier = Magnifier
settings-search-icon-none = None
settings-remember-search = Remember last search
settings-remember-search-line = Reuse the last search while Ibis is running.
settings-remember-search-words = reopen previous query history
settings-editor-title = Editors
settings-keys-opening = Opening Ibis
settings-keys-citing = Citing
settings-keys-navigation = Navigation
settings-keys-library = Library
settings-keys-view = View
settings-keys-help = Help and commands
settings-keys-word = Word
settings-keys-more-footer = Commands without a key are always in { -commands-name }. Give one a key if you use it often.
settings-reset-picker-keys = Reset all picker keys
settings-reset-picker-keys-line = Restore the default keys for all picker commands on this computer.
settings-reset-keys-button = Reset Picker Keys
settings-permission-portal = Global shortcut
settings-permission-portal-line = Lets the desktop open Ibis from any app.
settings-permission-portal-ready = Shortcut registered
settings-permission-portal-needed = Desktop approval needed
settings-permission-shortcuts = Review Shortcut
settings-permission-ai-line = Lets connected AI apps make requests to Ibis on this computer.
settings-permission-ai-ready = An AI app is connected
settings-permission-ai-needed = No AI apps connected
settings-permission-connections = Manage Connections
settings-permission-online-line = Allows selected lookups to send an identifier or your search phrase.
settings-permission-online = Review Online Settings
settings-permission-editor-line = Lets local editors request a citation through Ibis.
settings-permission-editor-ready = Listening for local requests
settings-permission-editor-unavailable = Enabled · listener unavailable
settings-permission-citing = Review Pasting
settings-permission-on = Allowed
settings-permission-off = Off
# Short state words beside a row that opens a page of its own.
settings-state-on = On
settings-state-off = Off
settings-state-paused = Paused
settings-state-customised = Customized
recommended-title = Recommended settings
recommended-line = What most people want. Change any of them now or later in Settings.
recommended-extras = Not needed for most people
recommended-why-online = Looks up only the identifier or title you add, and checks a new DOI for retractions.
recommended-why-recent = Puts what you cite often first. Kept on this computer.
recommended-why-learn = Learns from your searches to rank results. Nothing is sent.
recommended-why-login = Your shortcut works as soon as you sign in.
recommended-why-services = Unpaywall needs your email, link checks contact every linked site, and Wayback publishes the link.
recommended-why-rows = Shows more on each result, so rows get busier.
recommended-why-remember = Opens with your last search instead of an empty box.
recommended-why-preview = A wider picker that shows each reference beside the list.
settings-reset-page = Reset This Page
settings-reset-page-line = Restore the defaults for the settings on this page.
settings-page-reset-done = Page reset.
settings-reset-row = Reset to Default
settings-library-switched = Library switched.
settings-changed = Changed from default
settings-settings-files = Settings files
settings-troubleshooting = Troubleshooting
settings-backup = Settings backups
settings-source-status = Status of the source Ibis searches.
settings-library-sync = Library sync
settings-library-sync-line = Check a private folder and review what other devices could read.
sync-alert-title = Library sync needs attention
sync-alert-body = Open Ibis to review the next step.
sync-pending = Pending changes
sync-uploads = Files waiting to upload
sync-zotero = Waiting for Zotero
sync-conflicts = Review conflicts
sync-authors = Authors of { $item }
sync-local-version = This computer
sync-use-authors = Use this author list
sync-download = Download
sync-unknown = Local copy unverified. Download to verify the file before opening it.
sync-retention = Deleting here moves the item to Trash. Other devices can keep their copies until they apply the change. Earlier versions and PDFs may remain in shared history and backups.
sync-unsent = Unsent changes
sync-working = Waiting for the result…
sync-choose-local = Choose a local copy…
sync-review-folder = Review Folder…
sync-history = Use one private folder shared by a single provider or Syncthing. Anyone with access can read or change library history, including earlier edits, deleted items and shared PDFs. Older copies can remain on other devices and in backups.
sync-offline = Folder review only. This version can’t pair devices. No files will be shared.
sync-separate = Choose a separate folder for library sync. Keep settings backups and private app data outside it.
sync-local-copy = Ibis can’t check this folder. Make a local copy available and try again.
sync-folder-available = The folder is available. Make sure its files are kept offline.
sync-local = Local commit
sync-written = Last folder write
sync-confirmed = Peer confirmation
sync-no-commit = No verified commit
sync-no-write = No verified write
sync-no-confirmation = No verified receipt
sync-confirmation-from = Confirmation from { $device }
sync-unconfirmed-since = No confirmation from { $device } since
sync-stalled-since = Not syncing since
sync-rejoin = Rejoin this library
sync-rejoin-review = This device is missing history after compaction. Review unsent changes before joining the current library again.
settings-backup-folder = Backup folder
settings-backup-folder-line = Keeps a copy of your settings in a folder you choose, such as one in iCloud Drive, Dropbox or OneDrive. Your other computers offer it to you; nothing changes until you say so.
settings-backup-folder-short = Keep your settings in a synced folder your other computers can use.
settings-backup-folder-none = Not set
settings-backup-folder-waiting = Newer settings waiting
settings-backup-folder-choose = Choose Folder…
settings-backup-folder-change = Change Folder…
settings-backup-folder-stop = Stop
settings-backup-folder-button = Set Up…
settings-backup-folder-slow = The backup folder isn’t answering. Ibis tries again later.
settings-backup-folder-words = sync cloud icloud dropbox onedrive another computer copy
settings-backup-from-macos = Newer settings from your Mac
settings-backup-from-windows = Newer settings from your Windows PC
settings-backup-from-linux = Newer settings from your Linux computer
settings-backup-from-other = Newer settings from another computer
settings-backup-change = { $from } → { $to }
settings-backup-default = Default
settings-backup-on = On
settings-backup-off = Off
# A setting the copy keeps for another system, such as that system's opening shortcut.
settings-backup-on-system = { $setting } on { $system ->
        [macos] the Mac
        [windows] Windows
       *[linux] Linux
    }
settings-backup-review = Use these settings here?
settings-backup-review-line = You can undo right after. Keep Mine leaves this computer as it is.
settings-backup-review-body = Open Settings to review them. Nothing changes until you choose.
settings-backup-apply = Apply
settings-backup-keep-mine = Keep Mine
settings-import = Import settings
settings-import-line = Apply portable choices from an Ibis settings backup.
settings-import-button = Import…
settings-import-confirm = Import Settings?
settings-import-confirm-line = This applies the choices in the selected backup to Ibis.
settings-import-done = Settings imported.
settings-export = Export settings
settings-export-line = Save a backup of your portable settings.
settings-export-button = Export…
settings-export-done = Settings exported.
settings-diagnostics = Diagnostics
settings-diagnostics-line = Copy an offline report for a problem you want to share.
settings-choose = Choose…
settings-about-title = About
settings-about-app-name = Ibis
settings-about-creator = Created by Diyanko Bhowmik
settings-about-licence = Ibis license
settings-about-licence-line = Read the GNU Affero General Public License, version 3 or later.
settings-view-licence = View License
settings-about-open-source = Open Source Licenses
settings-about-open-source-line = Browse the packages included in this build and their licenses.
settings-view-licences = View Open Source Licenses
settings-licences-search = Search Licenses
settings-licences-empty = No matching licenses.
settings-about-links-line = Find project information and report a problem.
settings-about-links-button = View Links
settings-about-changelog = Changelog
settings-about-privacy = Privacy
settings-about-trademarks = Trademarks
settings-about-stable = Stable
settings-about-nightly = Nightly
settings-about-development = Development
settings-about-version-line = Version { $version } · { $channel }
settings-about-build = Build { $build }
settings-about-commit = Commit { $commit }
settings-welcome-file = Open a Library File…
settings-welcome-change = Change…
settings-welcome-done = Done
settings-welcome-setup = Your library is ready on this computer
settings-welcome-try-citation = Try a Citation
settings-welcome-connect = Connect Source…
settings-welcome-library-button = Go to Library
settings-sync = Sync
settings-matching = Settings matching ‘{ $value }’
settings-clear-query = Clear Search
settings-welcome-start = Your shortcut
settings-welcome-shortcut-card-done = Shortcut card shown
settings-practice-done = Practice completed

general-login-label =
    { $platform ->
        [macos] Open at login
        [windows] Start Ibis when you sign in
       *[linux] Start on login
    }
general-login-description = Keeps the shortcut ready after a restart.
general-login-place =
    { $platform ->
        [macos] System Settings > General > Login Items
        [windows] Settings > Apps > Startup
       *[linux] your desktop’s startup applications settings
    }
general-login-when =
    { $platform ->
        [windows] sign in
       *[other] log in
    }
general-login-unsupported = This system can’t start { $name } when you { general-login-when }. You can add it in { general-login-place }.
general-login-needs-approval = macOS is waiting for your approval. Turn on { $name } in { general-login-place }.
general-login-refused = The system didn’t let { $name } change this. You can change it in { general-login-place }.
general-login-unreadable = { $name } couldn’t check whether it starts when you { general-login-when }. Look in { general-login-place }.

general-menu-bar-label = Show in menu bar
general-placement = Where Ibis opens
general-placement-description = On the display you’re working on, unless you’ve moved Ibis there.
general-placement-words = position screen display corner centre center opens
general-placement-centre = Center
general-placement-top-left = Top Left
general-placement-top-right = Top Right
general-placement-bottom-left = Bottom Left
general-placement-bottom-right = Bottom Right
general-menu-bar-description = If hidden, open Ibis from Applications to come back here.
general-paste-title = Pasting
general-behavior-title = Behavior
general-paste-label = Paste into the app you came from
general-paste-key =
    { $platform ->
        [macos] ⌘V
       *[other] Ctrl+V
    }
general-paste-description = Otherwise Ibis copies and you press { general-paste-key }.
# $list is the system’s permission-list name, not an interface message code.
general-paste-allowed = Allowed in Privacy & Security › { $list }
general-paste-allowed-note = Ibis presses ⌘V once, only in the app you opened it from.
general-paste-guide-title = Allow Ibis to paste for you
general-paste-guide-why =
    { $platform ->
        [macos] To paste safely, Ibis needs Accessibility access to check which window has the keyboard, as well as permission to press ⌘V. It never reads what you type.
       *[other] To paste directly, Ibis checks which window has the keyboard and presses Ctrl+V. It never reads what you type.
    }
general-paste-step-open = Click Open System Settings.
general-paste-step-allow = In Privacy & Security › { $list }, turn on { $name }.
general-paste-step-return = Return to your document and open Ibis again. Press Enter to try again.
general-paste-pane = Privacy & Security › { $list }
general-paste-open = Open System Settings
general-paste-drag = Drag { $name } to { $list }
general-paste-drag-keyboard = Press to open System Settings.
general-paste-drag-fallback = If Ibis isn’t in the list, drag it there.
general-paste-drag-failed = Couldn’t drag this copy of Ibis. Use the + button in System Settings to add it.
general-paste-waiting = Waiting for your OK…
general-paste-unreadable = Ibis couldn’t read this permission, so pasting stays off until it can.
general-paste-granted = Pasting is on.
general-paste-return-failed = Couldn’t return to your citation. Open Ibis with your shortcut to continue.
general-paste-stale = Already on, but still waiting? In System Settings, remove { $name } from the list, add this copy again, then turn it on.

general-rows = Rows
general-rows-description = Comfortable rows show two lines for each reference; compact rows show one, so more fit.
general-density-compact = Compact
general-density-comfortable = Comfortable

shortcuts-open = Open Ibis
shortcuts-description = Click the shortcut, then type a new one. Esc cancels.
shortcuts-record = Type a shortcut…
shortcuts-use-default = Use Default
shortcuts-change = Change…
shortcuts-not-assigned = Not assigned
# $binding is one complete Lua line, also copied by the Copy button.
shortcuts-hyprland = Paste this line in your Hyprland Lua settings to open Ibis with Super+I.
    { $binding }
shortcuts-hyprland-copy = Copy the Hyprland shortcut
shortcuts-hyprland-manual = Set in Hyprland
shortcuts-awaiting-approval = The shortcut is waiting for approval in your desktop’s window.
shortcuts-open-from-launcher = Open Ibis from your application launcher to set up the shortcut.
shortcuts-parent-unavailable = Ibis couldn’t open the desktop’s shortcut window.
shortcuts-configure = Configure Shortcut…
shortcuts-configure-failed = The desktop couldn’t open its shortcut settings. Try again.
shortcuts-failed = Ibis couldn’t change the shortcut. Try again.
shortcuts-read-failed = Ibis couldn’t check the shortcut. Try reopening Settings.
shortcuts-refusal-invalid = Ibis can’t use that key combination. Try another shortcut.
shortcuts-refusal-needs-modifier = Include Control, Alt or Command. Shift alone isn’t enough.
shortcuts-refusal-app-shortcut = That shortcut is used for app commands. Add another modifier.
shortcuts-refusal-alt-gr = Ctrl+Alt with a typing key is used for AltGr on Windows. Try another shortcut.
shortcuts-refusal-in-use = Another app or the system may be using that shortcut. Try another.
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] Another app may be using this shortcut. Open Ibis from the Start menu.
       *[linux] Global shortcuts are unavailable on this desktop. Open Ibis from your application launcher.
    }
shortcuts-refusal-not-saved = The shortcut works now, but Ibis couldn’t save it for next time. Try again.
shortcuts-command-format = Change Format
shortcuts-command-pin = Keep Window Open
shortcuts-command-keys = Keyboard Shortcuts
shortcuts-command-more = More
shortcuts-command-change-last = Change Last Citation
shortcuts-command-source = Open the Source
shortcuts-command-settings = Settings
shortcuts-command-quit = Quit Ibis
shortcuts-picker-conflict = That shortcut is used for { $command }. Try another shortcut.
shortcuts-region-search = While searching
shortcuts-region-library = Your library
shortcuts-region-picker = Anywhere in Ibis
shortcuts-region-menu = In a menu
shortcuts-region-system = Open Ibis
shortcuts-region-citation = In the citation
shortcuts-action-change-last = Edit the citation you just pasted
shortcuts-action-source = Open the source
shortcuts-action-choose-source = Choose a library
shortcuts-action-reveal-source = Show the source in its folder
shortcuts-action-open = From any app
shortcuts-action-copy = Paste or copy the citation
shortcuts-action-paste = Paste the citation
shortcuts-action-copy-only = Copy the citation
shortcuts-action-add = Add another reference
shortcuts-action-move = Move through results
shortcuts-action-pick = Paste or copy a result by its number
shortcuts-action-peek = Peek at the highlighted reference
shortcuts-action-escape = Step back or hide
shortcuts-action-format = Change the format
shortcuts-action-more = More actions
shortcuts-action-pin = Keep the window open
shortcuts-action-keys = Show keyboard shortcuts
shortcuts-action-settings = Open Settings
shortcuts-action-quit = Quit Ibis
shortcuts-action-undo = Undo
shortcuts-action-text-size = Make text larger or smaller
shortcuts-action-citation-move = Move between references
shortcuts-action-citation-remove = Remove the reference
shortcuts-action-citation-reorder = Move the reference
shortcuts-action-citation-open = Show its details
shortcuts-action-citation-focus = Go to the citation
shortcuts-action-inspector = Show citation details
shortcuts-action-send = Send to your editor
shortcuts-action-menu-move = Move through the menu
shortcuts-action-menu-ends = Go to the first or last item
shortcuts-action-menu-choose = Choose the item
shortcuts-action-menu-leave = Leave the menu and return to the search
shortcuts-or = or
# Keys named by a word, as the system's own menus and keyboards write them.
key-enter = Enter
key-escape = Esc
key-home = Home
key-end = End
key-tab = Tab
key-space = Space
key-backspace = Backspace
key-delete = Delete
key-plus = Plus
key-minus = Minus
key-ctrl = Ctrl
key-alt = Alt
key-shift = Shift
key-super = Super
key-click = Click
# After the keys held while clicking: ⌘-click, Ctrl+click.
key-click-held = click

about-automatic = Check for updates automatically
about-automatic-description = Reads a small update file from GitHub a few times a day.
about-check = Check for Updates
about-check-label = Check for updates
about-check-description = See whether a newer Ibis is ready to install.
settings-advanced-title = Advanced
settings-reset-words = reset default restore use default
about-checking = Checking…
about-check-failed = Ibis couldn’t check for updates. Try again.
about-check-newest = You have the newest version.
about-check-busy = Ibis is already checking, or an update is waiting for your answer.
about-copied = Copied
about-copy-version = Copy Version
about-version-copied = Version copied.
about-copy-failed = The version couldn’t be copied.
about-version = Version { $version }
about-mission = One shortcut to cite from your library in any app.
about-fact-thoth = In ancient Egypt the ibis stood for Thoth, the god of writing.
about-fact-scarlet = A scarlet ibis gets its color from the shrimp and crabs it eats.
about-fact-bill = An ibis finds food by touch, probing mud with its long curved bill.
about-fact-flight = Ibises fly in a V, taking turns at the front.
about-fact-label = Ibis fact
about-updates = Updates
about-links = Links
about-website = Website
about-source = Source Code
about-problem = Report a Problem
about-idea = Suggest an Idea
about-licences = Licenses
about-free = Free software under the AGPL 3.0
about-unavailable = This copy doesn’t update itself. Updates come from where you installed it, such as the Microsoft Store.


# Settings window pages and visual choices.
settings-look = Appearance
settings-citations = Citations
attachment-text-title = Attachment text
attachment-text-label = Let AI apps read attachment text
attachment-text-words = attachment full text PDF
attachment-text-empty = No library is open.
attachment-text-loading = Reading library choices…
attachment-text-outside-label = Read attachment files outside library folders
attachment-text-outside-description = Read and pack attachment files a library names anywhere on this computer, not only in its own folder or Zotero’s folders. AI apps you allow can then read them too. Opening and revealing a file yourself works wherever it is. Leave this off when you use .bib files from other people.
settings-list-search = Search
settings-search = Search Settings
settings-no-results = No settings match ‘{ $query }’
settings-results = Search results
settings-results-count = { $count ->
    [one] 1 result
   *[other] { $count } results
    }
settings-read-failed = Ibis couldn’t read your settings; reopen Settings to try again.
settings-forget-failed = Ibis couldn’t forget the app’s format; the saved choice is shown.
settings-open-failed = Ibis couldn’t open the settings file.
settings-choice-failed = Ibis couldn’t save this choice; the saved value is shown.
settings-startup-words = startup launch restart login
settings-windows-startup-disabled-by-user = Ibis is turned off in Windows. Turn it on in Settings > Apps > Startup.
settings-windows-startup-disabled-by-policy = Windows policy prevents Ibis from starting when you sign in.
settings-windows-startup-enabled-by-policy = Windows policy keeps Ibis on at sign-in.
settings-windows-startup-read-failed = Ibis couldn’t read the Windows startup setting.
settings-windows-startup-change-failed = Windows didn’t change whether Ibis starts when you sign in.
settings-paste-words = paste copy clipboard Enter
settings-app-delivery = App delivery
settings-app-delivery-line = Choose what Enter does in each app.
settings-app-delivery-help = Choose what Enter does in each app. Forget removes the app’s saved choice.
settings-app-delivery-copy-only = Copy Only
settings-app-delivery-forget = Forget
settings-app-delivery-empty = Apps appear here after you deliver a citation.
settings-app-delivery-unknown = Unknown app
settings-appearance-words = dark mode light theme system
look-appearance = Appearance
look-appearance-description = Follow the system, or choose Light or Dark for Ibis.
look-system = System
look-light = Light
look-dark = Dark
look-accent = Accent
look-accent-description = The color of selection and buttons: the Mac’s accent, or Ibis scarlet.
look-accent-system =
    { $platform ->
        [macos] Follow the Mac
       *[other] Follow the system
    }
look-accent-ibis = Ibis scarlet
look-accent-words = colour color scarlet red
look-window-size = Window size
look-window-size-description = How large the picker opens.
look-window-small = Small
look-window-medium = Medium
look-window-large = Large
look-window-custom = Custom
look-window-custom-note = Drag an edge of the picker to set your own size. Ibis remembers it on each display.
look-text-size = Text size
look-text-size-description =
    { $platform ->
        [macos] The size of the words in Ibis and in Settings, apart from the Mac’s own text size.
       *[other] The size of the words in Ibis and in Settings, apart from the system’s own text size.
    }
look-text-smaller = Smaller
look-default-text = Default
look-larger-text = Larger
citations-default = Default format

citations-default-description = Used in word processors, mail and browsers when the app has no remembered format.
citations-recent = Recent citations
citations-recent-description = Shows what you cited recently in each app. Turning this off forgets them.
citations-recent-words = history recents cited here forget privacy
citations-editor = Cite from your editor
citations-editor-line = Lets a configured editor open Ibis and receive the citation you choose.
citations-editor-description = Lets an editor on this computer open the picker and receive the citation you choose, through Better BibTeX’s Cite as You Write. Web pages can’t use it, and nothing leaves this computer.
citations-editor-words = cayw cite as you write vs code vscode better bibtex zotero endpoint port url editor
citations-editor-address = Address for your editor
citations-editor-address-description = Paste this into the editor’s Cite as You Write URL setting. Anyone with it can open the picker on this computer; switching off and on makes a new one.
citations-editor-copy = Copy Address
citations-editor-copied = Copied
citations-editor-port-in-use = Ibis couldn’t open the editor port, so the switch is off.
citations-editor-bad-setting = The saved endpoint can’t be used. Switch it off and on to make a new address.
citations-editor-unavailable = The editor address is unavailable. Try opening Ibis again.
citations-editor-not-saved = The endpoint couldn’t be changed. Try again.

settings-shortcut-restored = Default shortcut restored


settings-newer-title = From a newer Ibis
settings-newer-description = This setting is read-only in this version of Ibis.
settings-read-only = The settings file is read-only; the saved value is shown.

citations-key-formats = Citation keys
citations-style-formats = Citation styles
# Output names and descriptions that are words, not proper names; English repeats the engine's own.
output-name-pandoc-bare = Pandoc without brackets
output-name-keys = Keys only
output-name-doi-links = DOI links
output-name-scannable-cite = Zotero RTF/ODF Scan
output-name-chicago-author-date = Chicago (author-date)
output-name-chicago-notes-bibliography = Chicago (notes)
output-name-gb-numeric = GB/T 7714 (numeric)
output-name-gb-author-date = GB/T 7714 (author-date)
output-name-gb-note = GB/T 7714 (notes)
output-description-apa = APA (7th edition)
output-description-chicago-notes-bibliography = Chicago (notes and bibliography)
output-description-mla = MLA (9th edition)
output-description-gb-numeric = GB/T 7714-2025 (numeric)
output-description-gb-author-date = GB/T 7714-2025 (author-date)
output-description-gb-note = GB/T 7714-2025 (notes)
citations-filter-formats = Filter formats

# Quiet feedback, counted on this device only.
delight-ibis = Ibis
delight-tip = { $keys } keeps Ibis open between citations.
delight-library100 = 100 references. A good start.
delight-library1000 = 1,000 references. A solid library.
delight-library10000 = 10,000 references. A remarkable library.
delight-empty = Choose a reference to paste.
delight-loading = Your library is still opening.
delight-no-library = Open a library to paste a reference.
delight-zoom = { $percent }%
delight-citation = { $count ->
    [1] First citation
   *[other] Citation { $count }
    }
delight-anniversary = One year with Ibis today.
delight-about-words = ibis version about thoth
canvas-hovered = Hovered
canvas-pressed = Pressed
canvas-focused = Keyboard focus

general-small-surprises-label = Small surprises
general-small-surprises-description = Show a short note when you reach a milestone.
settings-surprises-words = delight easter egg fun
general-show-tips-label = Show tips
general-show-tips-description = One “Did you know?” tip a day in the picker.
settings-tips-words = did you know hint help learn
general-show-copy-receipt-label = Show copy confirmation
general-show-copy-receipt-description = A short receipt confirms each citation Ibis copies.
general-show-copied-text-label = Show copied text
general-show-copied-text-description = The copy receipt shows the citation it copied.
settings-copied-text-words = receipt copied clipboard confirmation
delight-name = Named for the bird ancient Egyptians linked with Thoth, god of writing and keeper of records.
delight-fact-touch = White ibises find food by touch as they probe the mud.
delight-fact-scarlet = Scarlet ibises get their color from pigments in the shellfish they eat.
delight-fact-mummies = Ancient Egyptians mummified ibises as offerings to Thoth.
delight-fact-national = The scarlet ibis is a national bird of Trinidad and Tobago.
delight-fact-flight = Northern bald ibises take turns leading their V formation.
undo-action = Undo { $action }
undo-remove = Remove { $reference }
undo-reset-window = Reset Window Position
undo-shortcut = Restore Default Shortcut

undo-removed = Removed { $reference }

choice-use-zotero = Use Zotero
choice-zotero-help = Your Zotero library, open or closed
choice-library-file = Choose a Library File…
choice-library-file-help = { -library-formats }
choice-drop-file = Or drag a { -library-formats } file into this window.
keys-title = Keyboard Shortcuts
keys-close = Back
keys-action = Action
keys-shortcut = Shortcut
shortcuts-filter = Filter shortcuts
shortcuts-empty = No matching actions

choice-use-file = Use { $name }
choice-back = Choose Another Source

backup-words = backup restore export import move migrate new computer sync iCloud OneDrive
backup-label = Back up settings
backup-description =
    { $platform ->
        [linux] A file to restore on another computer. Window places stay on this one.
       *[other] A file to restore on another computer. The apps you let Ibis paste into, and window places, stay on this one.
    }
backup-button = Back Up…
backup-saved = Saved to { $file }.
restore-label = Restore settings
restore-description = Use a backup’s settings here. Ibis shows what changes first and keeps the current settings as settings.json.bak.
restore-button = Restore…
restore-from = Backup from { $system }, made by Ibis { $version }
restore-same = This computer already has these settings.
restore-confirm = Restore and Restart
restore-cancel = Cancel
restore-restarting = Restarting Ibis with the restored settings…
backup-change = { $setting }: { $from } → { $to }
backup-note-library = The backup’s bibliography isn’t on this computer. It is kept, and Ibis finds it once the file is there.
backup-note-shortcut = The backup has no opening shortcut for this system, so this computer’s stays.
backup-note-repairs = The settings file on this computer is damaged or missing. Restoring writes it again, and keeps any damaged file beside it.
backup-setting-library = Library
backup-setting-shortcut = Opening shortcut on { $system }
backup-value-default = Default
backup-value-on = On
backup-value-off = Off
backup-value-zotero = Zotero, My Library
backup-value-zotero-many = { $count } Zotero libraries
backup-value-zotero-group = Zotero group { $id }
backup-problem-not-downloaded = The backup isn’t downloaded to this computer yet. Let your cloud folder download it, then try again.
backup-problem-unreadable = Ibis couldn’t read that file. Nothing changed.
backup-problem-not-a-backup = That file isn’t an Ibis settings backup. Nothing changed.
backup-problem-settings-file = That’s Ibis’s own settings file, not a backup. Choose a backup file instead.
backup-problem-newer = That backup is from a newer version of Ibis. Update Ibis, then try again.
backup-problem-invalid = That backup is damaged. Nothing changed.
backup-problem-settings-unusable = Ibis can’t use its settings file as it is. Nothing changed.
backup-problem-busy = Settings are being saved by another Ibis. Wait for it to finish, then try again. Nothing changed.
backup-problem-changed = Settings changed after the backup was shown. Choose it again.
backup-problem-not-saved = Ibis couldn’t save. Nothing changed.

## The picker, setup, menus, notices and receipts.

reader-show = Show PDF
reader-hide = Hide PDF
reader-cite = Cite This Page
reader-page-in-view = Page in view
reader-thumbnails = Pages
reader-pages = Pages of the PDF
reader-region = Pages of { $title }
reader-unknown = PDF page { $index } of { $count } · no printed page
reader-ask = What number is printed on PDF page { $index }?
reader-use-nearby = Use for Nearby Pages
# The PDF reader beside the picker. $index and $count are numbers.
reader-page-of = PDF page { $index } of { $count }
reader-page-unavailable = PDF page { $index } is unavailable.
reader-find = Find in PDF
reader-find-tip = Find in PDF (⌘F)
reader-quick-look = Quick Look
reader-printed-page = Printed page
reader-printed = Printed
reader-printed-tip = Enter the number printed on the page
reader-quote = Quote with Citation
reader-quote-tip = Copy the selection with its citation
reader-quote-needs = Select text on a page with a printed number
reader-quote-copied = Quote with citation copied.
reader-quote-failed = Couldn’t copy the quotation.
reader-no-matches = No matches
reader-match = { $index } of { $count }
reader-previous-match = Previous Match
reader-next-match = Next Match
reader-close-find = Close Find
reader-close-find-tip = Close Find (Esc)
reader-page-thumbnails = Page thumbnails
reader-recently-cited = Recently cited in
reader-open-in-zotero = Open in Zotero
reader-open-in-zotero-tip = Open this page in Zotero
peek-label = Details of { $title }
peek-container = Published in
peek-year = Year
peek-type = Type
peek-key = Citation key
key-source-bibtex = BibTeX file
key-source-csl-json = CSL-JSON file
key-source-zotero = Zotero citation key field
key-source-zotero-extra = Zotero Extra field
key-source-better-bibtex = Better BibTeX
picker-key-origin = { $key } · { $sources }
picker-checked-documents = Cited in checked documents
locator-act = Act
locator-appendix = Appendix
locator-article-locator = Article
locator-book = Book
locator-canon = Canon
locator-chapter = Chapter
locator-column = Column
locator-elocation = Location
locator-equation = Equation
locator-figure = Figure
locator-folio = Folio
locator-issue = Issue
locator-line = Line
locator-note = Note
locator-opus = Opus
locator-page = Page
locator-paragraph = Paragraph
locator-part = Part
locator-rule = Rule
locator-scene = Scene
locator-section = Section
locator-sub-verbo = Sub verbo
locator-supplement = Supplement
locator-table = Table
locator-timestamp = Time
locator-title-locator = Title
locator-verse = Verse
locator-version = Version
locator-volume = Volume
citation-details-locator-type = Locator type
locator-short-page = p.
locator-short-chapter = ch.
locator-short-section = §
locator-short-paragraph = ¶
locator-short-line = l.
locator-short-verse = v.
locator-short-volume = vol.
locator-short-book = bk.
locator-short-part = pt.
locator-short-figure = fig.
locator-short-table = tbl.
locator-short-note = n.
locator-short-appendix = app.
locator-short-article-locator = art.
locator-short-canon = can.
locator-short-column = col.
locator-short-elocation = loc.
locator-short-equation = eq.
locator-short-folio = fol.
locator-short-issue = no.
locator-short-opus = op.
locator-short-rule = r.
locator-short-scene = sc.
locator-short-sub-verbo = s.v.
locator-short-supplement = supp.
locator-short-timestamp = at
locator-short-title-locator = tit.
locator-short-version = ver.
locator-short-act = act
citation-details-add-prefix = Text before
citation-details-add-suffix = Text after
citation-token-remove = Remove { $reference }
citation-details-locator-filter = Find a type
citation-details-locator-placeholder = Add a value
key-move-left = Move Left
key-move-right = Move Right
key-edit-citation = Show Citation Details
key-go-to-citation = Go to Citation
picker-order-style = Sorted by style
picker-order-kept = Keeping your order
picker-your-order = your order
citation-details-prefix = Text before
citation-details-suffix = Text after
citation-details-none = None
citation-details-page-placeholder = Add page
citation-details-page-hint = A page, a range or several, as printed
citation-details-form = Show as
citation-details-examples-unavailable = Examples are unavailable
# Why a citation form is left out of the Show as menu.
citation-details-unavailable-entries = Reference entries have no name forms. Choose another style.
citation-details-unavailable-keys-only = Keys only has no name forms. Choose another output.
citation-details-unavailable-textcite = Not with \textcite
citation-details-unavailable-cited-alone = Only when cited alone
citation-details-unavailable-output = Not in this output
citation-details-edit = Edit { $reference }
citation-details-details = Citation details for { $reference }
operation-failures-recent-history = Recent citations couldn’t be forgotten. Try again.
operation-failures-project = The .bib file to check against couldn’t be changed. Try again.
operation-failures-row-context = The row menu couldn’t open. Enter copies, Shift+Enter adds.
operation-failures-status = Ibis couldn’t check your library. Choose the file again.
operation-failures-shortcut = Couldn’t check the shortcut. Open Ibis from the menu bar or tray.
operation-failures-choose = The file chooser didn’t open. Try again.
operation-failures-drop-refused = Drop one { -library-formats } file at a time.
operation-failures-zotero = Ibis couldn’t start reading Zotero. Try again.
operation-failures-samples = Ibis couldn’t change the sample library. Try again.
operation-failures-zotero-groups = Ibis couldn’t list your Zotero groups. Check that Zotero is open, then try again.
operation-failures-reload = Ibis couldn’t reload your library. Choose the file again.
operation-failures-hide = Ibis couldn’t hide this window. Try again.
operation-failures-pin = Ibis couldn’t change the pin. Try again.
operation-failures-preferences = Your picker choices couldn’t be saved. They apply until restart.
operation-failures-window-size = Ibis couldn’t save the window size. It will be kept until you quit.
operation-failures-quit = Ibis couldn’t quit. Try again.
operation-failures-update-events = Update progress is unavailable.
operation-failures-picker-events = Ibis couldn’t focus the search box. Restart Ibis to try again.
operation-failures-library-events = Your library may not update automatically. Use Reload, or restart Ibis.
operation-failures-find-sources = Ibis couldn’t look for libraries here. Choose a file instead.
operation-failures-open-found = That file couldn’t be opened. Pick it again from the new list.
operation-failures-settings = Settings couldn’t open. Try again.
operation-failures-app-choices = App choices were damaged. Choose Paste or Copy Only again.
operation-failures-app-read = Ibis couldn’t tell which app this is. Your default applies.
operation-failures-app-choice = Ibis couldn’t save the choice for this app. Try again.
operation-failures-app-delivery = Ibis saved the format but not Paste or Copy Only. Choose it again.
setup-sources-title = Where do your references live?
setup-sources-line =
    { $platform ->
        [linux] Ibis finds a reference and copies its citation for you to paste where you’re typing. It only reads your library, never changes it.
       *[other] Ibis finds a reference and pastes its citation where you’re typing. It only reads your library, never changes it.
    }
setup-return-hint = After this, open Ibis from any app with { $shortcut }.
setup-shortcut-unavailable = The shortcut is unavailable. Open Ibis from the menu bar or tray.
setup-no-shortcut = No shortcut is set.
setup-open-without-shortcut = Open Ibis from the menu bar or tray.
setup-opening-line = Reading your library. Zotero can stay closed.
setup-samples = Try Sample References
setup-sample-label = Sample
setup-sample-title = Sample references
# The Welcome window on first run and in the Help menu. $value is the step's number and $count how many there are.
onboarding-title = Welcome to Ibis
onboarding-progress = Step { $value } of { $count }
onboarding-back = Back
onboarding-next = Continue
onboarding-done = Done
onboarding-paste-title =
    { $platform ->
        [macos] Let Ibis paste for you
        [windows] Ibis pastes for you
        [linux] Let Ibis paste for you
       *[other] You paste with Ctrl+V
    }
onboarding-paste-line =
    { $platform ->
        [macos] macOS asks you to allow it once. Until then, or with pasting off, Ibis copies the citation and you press ⌘V.
        [windows] Enter pastes the citation into the app you came from. Alt+Enter copies it instead.
        [linux] On Wayland, your desktop asks you to allow it once. Until then, or with pasting off, Ibis copies the citation and you press Ctrl+V.
       *[other] Ibis copies the citation, and you press Ctrl+V where you’re typing.
    }
onboarding-shortcut-title = Open Ibis from any app
onboarding-shortcut-line =
    { $platform ->
        [linux] Press the shortcut wherever you write. Your system’s settings can change it.
       *[other] Press the shortcut wherever you write. Choose another if an app already uses it.
    }
onboarding-try-title =
    { $platform ->
        [macos] Try where you write
       *[other] Try it
    }
onboarding-try-shortcut = Press { $value } in any app.
onboarding-try-line =
    { $platform ->
        [macos] Switch to the app you write in. A floating card shows you which keys open Ibis there.
       *[other] Type a few words of a title or an author, then press Enter.
    }
onboarding-try-label = Search your library
onboarding-try-help = Opens the picker so you can try a search.
onboarding-card-title = Press { $value } to open Ibis
onboarding-card-line = This card closes when Ibis opens.
onboarding-card-taken = Another app is using { $value }.
onboarding-card-change = Change Shortcut
onboarding-card-close = Close
# The Demo window: the real picker over sample references, pasting into a pretend document.
# Nothing in it changes the person's own library, settings or apps.
demo-title = Ibis Demo
demo-line = Try Ibis on sample references. Nothing here changes your own library or settings.
demo-cite = Cite…
demo-end = End Demo
demo-present = Present
demo-end-presentation = End Presentation
demo-presenter-notes = Presenter Notes
demo-replay-scene = Replay Scene
demo-scene = Scene
demo-previous-scene = Previous Scene
demo-next-scene = Next Scene
demo-library-copy = Demo Library Copy
demo-choose-library-copy = Import a Library Copy…
demo-library-import-failed = Ibis couldn’t make a demo copy of that library. Choose a BibTeX or CSL-JSON export with references in it.
demo-word-unavailable = Install Microsoft Word to open the editable demo document.
demo-markdown-unavailable = Install Pandoc to preview the demo Markdown.
demo-latex-unavailable = Install latexmk and pdfLaTeX to compile the demo chapter.
demo-external-failed = Ibis couldn’t open the demo output. Check the selected tool and try again.
demo-open-word = Open in Word…
demo-render-markdown = Preview Markdown
demo-compile-latex = Compile PDF
demo-tab-latex = chapter.tex
demo-tab-markdown = notes.md
demo-tab-word = Essay
demo-tab-check = Check Draft
demo-tab-share = Reading Pack
demo-tab-ai = AI App
demo-cue-latex = Cite two references together. Add a page number to show how Ibis writes LaTeX citation commands.
demo-cue-markdown = Insert a Markdown citation, then choose another format to show the same reference in a different style.
demo-cue-word = Open the essay in Word, put the cursor after the last word, then use the Ibis shortcut to insert an editable citation.
demo-cue-check = Check a draft with one working citation and one missing reference. Show how Ibis finds the problem before the draft goes out.
demo-cue-share = Prepare a pack a collaborator can open in their own tools. Show the reading list and the library files that go with it.
demo-check-action = Check Citations
demo-share-action = Preview Reading Pack
demo-example-continue = Run Next Step
demo-check-manuscript =
    Start with this reference [@{ $known }].
    Another claim still needs its source [@{ $missing }].
demo-share-manuscript = Reading to share [{ $citations }].
# Present mode's slides: each scene opens on one, before the live window.
demo-intro-title = Your next citation, a shortcut away
demo-intro-line = Ibis searches your reference library and puts the citation where you are writing. It is free, works offline and needs no account.
demo-outro-title = Try Ibis
demo-outro-line = Free, with Zotero or a BibTeX library. Get it at ibiscite.org.
demo-slide-latex = The same reference in LaTeX
demo-slide-latex-line = Ibis remembers each app’s format: here, LaTeX’s own citation command.
demo-slide-markdown = Cite without leaving the sentence
demo-slide-markdown-line = Press the shortcut, type an author and a page, and the citation lands where you were typing. Pandoc renders it with the bibliography.
demo-slide-word = Editable citations in Word
demo-slide-word-line = Ibis inserts a citation field Word can update, and the bibliography entry to go with it.
demo-slide-check = Catch a missing source before you send
demo-slide-check-line = Ibis checks every citation in a draft against your library, on your Mac.
demo-slide-share = Share what you cite
demo-slide-share-line = A reading list and the library files a collaborator can open in their own tools.
demo-slide-ai = Your AI app asks your library
demo-slide-ai-line = Through Ibis’s MCP tools an AI app searches, cites and verifies, so the reference is a real one.
# Present mode's drawn slides: three boxes joined by arrows.
demo-explain-how = How Ibis works
demo-explain-how-line = Ibis reads your library where it already lives and writes each citation the way your editor expects.
demo-explain-library = Your library
demo-explain-library-line = Zotero, a BibTeX file or CSL JSON
demo-explain-ibis = Ibis
demo-explain-ibis-line = Searches and formats, on your Mac
demo-explain-editors = Where you write
demo-explain-editors-line = LaTeX, Markdown, Word and more
demo-explain-ai = How an AI app asks your library
demo-explain-ai-line = The AI app asks Ibis, and Ibis answers from your library, so every citation is one you really have.
demo-explain-ai-app = Your AI app
demo-explain-ai-app-line = Any app that connects to MCP tools
demo-explain-ibis-tools = Ibis
demo-explain-ibis-tools-line = Searches, cites and verifies
demo-explain-library-local = Your library
demo-explain-library-local-line = Read on your Mac; the app gets only the answers
demo-explain-word = Two ways to cite in Word
demo-explain-word-line = A quick citation from the shortcut, or editable ones from the pane.
demo-explain-word-shortcut = The shortcut
demo-explain-word-shortcut-line = Choose a reference in Word to insert an editable citation. On Mac, open the Ibis pane first.
demo-explain-word-pane = The Ibis pane
demo-explain-word-pane-line = On Word’s Home tab, open Ibis to edit citations and insert a bibliography.
demo-explain-fit = What Ibis is, and isn’t
demo-explain-fit-line = Ibis cites from the library you already keep. It isn’t a new place to store references.
demo-explain-fit-library = Your library stays yours
demo-explain-fit-library-line = Ibis reads Zotero, BibTeX or CSL JSON where it already lives
demo-explain-fit-offline = Offline, on your Mac
demo-explain-fit-offline-line = Search and formatting work offline, with no account or telemetry
demo-explain-fit-online = Online only when you ask
demo-explain-fit-online-line = A lookup, check or archive sends only the identifier or link you ask about
demo-cue-ai = Walk through how an AI app can find, cite, and verify a reference through Ibis.
# Each tab's starting text; the citation goes in where the cursor is.
demo-text-latex =
    \section{"{"}Where computing began{"}"}
    Whether a machine can think was first put as a game of questions and answers~
demo-text-markdown =
    # Notes on information
    Information can be counted in bits, an idea every network since has built on
demo-text-word = Decisions under risk don’t follow expected value alone: people weigh a loss more heavily than a gain of the same size
demo-tour-title = Tour
# $value is how many steps are done and $count how many there are.
demo-tour-progress = { $value } of { $count } done
demo-tour-done = You’ve tried the essentials. Keep exploring, or start over.
demo-reset = Start Over
demo-reset-line = Clears the document and the tour.
demo-step-cite = Cite a reference
demo-step-cite-hint = Open Ibis in the document, type turing, then press Return.
demo-step-add = Cite two at once
demo-step-add-hint = Add one with this key, then choose another and press Return.
demo-step-locator = Cite a page
demo-step-locator-hint = Type a page after a comma, as in turing, 433.
demo-step-format = Change the format
demo-step-format-hint = Choose another; Ibis remembers it for this tab.
demo-step-peek = Peek at a reference
demo-step-peek-hint = See the whole reference before you cite it.
demo-step-bibliography = Paste a bibliography entry
demo-step-bibliography-hint = Press this key instead of Return.
demo-step-commands = Open Commands
demo-step-commands-hint = Every action in one list you can search.
demo-example = Example
demo-example-line = An invented conversation: an AI app asks Ibis for references through its MCP tools.
demo-ai-ask = Which paper introduced the Transformer? Cite it in APA for my notes.
demo-ai-search = query “transformer attention” → 1 reference: Attention Is All You Need (2017)
demo-ai-cite = style APA → (Vaswani et al., 2017)
demo-ai-answer = The Transformer comes from “Attention Is All You Need” (Vaswani et al., 2017). The citation comes from your library, so it matches your records.
demo-ai-check = Is the Turing citation in my draft right?
demo-ai-verify = text “(Turing, 1950)” → matches Computing Machinery and Intelligence, Mind 59
demo-ai-verified = Yes: (Turing, 1950) matches “Computing Machinery and Intelligence” in your library.
setup-own-library = Use Your Own Library
setup-own-library-help = Choose Zotero or a library file instead of samples
setup-empty-line = Add references to it, or choose another library.
setup-zotero = Zotero
setup-find-libraries = Find Them on This Computer
setup-found-in = Found in { $folder }
setup-choose-found = Choose a Found Library
setup-found-title = Libraries found on this computer
setup-find-help = Zotero and .bib files nearby
setup-look-again = Look Again
setup-looking = Looking for Zotero and .bib files…
setup-cut-short = Some folders were too large to search fully. Choose the file yourself if it isn’t listed.
setup-nothing-found = No Zotero or .bib files found nearby. Choose the file yourself.
setup-missing-title = Can’t find { $name }
setup-missing-line = It may have moved, or its drive is disconnected.
setup-find = Find { $name }
setup-find-file-help = Choose where it is now
setup-unreadable-title = Can’t read { $name }
setup-zotero-closed-title = Open Zotero to read your library
setup-zotero-closed-line = Ibis usually reads it with Zotero closed, but not this time.
setup-zotero-missing-title = Ibis can’t find Zotero’s library
setup-zotero-missing-line = If Zotero isn’t installed, install it and open it once. Ibis will carry on by itself.
setup-zotero-access-off-title = Zotero isn’t sharing your library
setup-zotero-access-off-waiting = Ibis will carry on by itself once it’s on.
setup-open-zotero-help = Ibis carries on by itself once it’s open
setup-open-file-help = See the file in its own app
setup-add-references-help = Add references there
setup-zotero-profiles-title = Which Zotero profile?
setup-zotero-profiles-line = Zotero is closed. Choose the profile to read.
setup-zotero-profiles-failed = Ibis couldn’t list your Zotero profiles. Open Zotero and Ibis will carry on by itself.
setup-zotero-saved-copy = Choose a profile to search its saved personal library.
setup-other-title = Can’t open { $name }
setup-the-library = the library
setup-try-again = Try Again
setup-try-again-help = Read the library again
setup-another = Use Another Library
setup-another-help = Zotero or another library file
session-menu = Cited Since Opening…
session-title = Cited Since Opening
session-about = What you copied with Ibis since it opened, or since you reset this list, in every app. Ibis can’t see your document, so check this against it.
session-empty = Nothing yet. References you copy appear here.
session-close = Back
session-remove = Remove
session-reset = Reset List
session-undo-reset = Undo Reset List
session-full = This list is full, so later references weren’t added.
session-copy = Copy Bibliography
session-save = Save…
session-copied = Copied the bibliography.
session-changed = The list changed. Check it, then try again.
session-not-read = The references couldn’t be read. Try again.
session-not-formatted = These references couldn’t be written as a bibliography. Try another style.
session-not-copied = The bibliography couldn’t be copied. Try again.
session-not-saved = The bibliography couldn’t be saved. Try again.
writing-title = Projects
writing-loading = Loading projects…
writing-saving = Saving project…
writing-menu = New project…
writing-about = A project keeps its citation format and optional bibliography together. Your choice is remembered for this app; changes apply wherever you use this project. Ibis doesn’t identify the document.
writing-session-only = Ibis can’t identify the app, so this project applies only until Ibis quits.
writing-close = Close
writing-none = No Project
writing-empty = No projects yet. Your app’s format applies until you choose one.
writing-use = Use { $name }
writing-selected = Selected project
writing-selected-label = Selected
writing-format = Format: { $name }
writing-bibliography = Bibliography: { $name }
writing-no-bibliography = No bibliography selected.
writing-choose-bibliography = Choose Bibliography…
writing-remove-bibliography = Remove Bibliography
writing-create = New Project…
writing-confirm-create = Create Project
writing-starts-with = Starts with { $format }. Change it in the format menu after creating the project.
writing-name = Project name
writing-rename = Rename Project…
writing-save-name = Save Name
writing-remove = Remove Project…
writing-confirm-remove = Remove Project
writing-cancel = Cancel
writing-unsupported = This app version can’t use this project’s format.
writing-not-read = The projects couldn’t be read. Close this sheet, then try again.
writing-not-saved = The project couldn’t be saved. Your previous choice still applies. Try again.
writing-bibliography-not-saved = The bibliography choice couldn’t be saved. Try again.
writing-pick = Your pick changes this project’s format.
project-check-retry = Retry
project-check-locate = Locate Bibliography…
picker-choose-project = Check Against a .bib File…
picker-choose-other-project = Check Against Another Bibliography…
picker-open-zotero = Open Zotero
picker-show-in-zotero = Show in Zotero
picker-source-changed = The library changed; select the reference again.
picker-search-label = Search references
picker-search-placeholder = Search references…
picker-drag-search-bar = Drag the search bar edge to move the picker
picker-search-error = Ibis couldn’t search your library. Use Reload, then try again.
picker-copy-error = Nothing was copied. Try again, or use Reload.
picker-snapshot-changed = The library changed. Search again and reselect the references before copying.
picker-shared-key = More than one reference has the key { $key }, so it can’t be cited by key. Give one of them a different key in Zotero or your .bib file.
picker-using-shorthand = Using { $value }
picker-apply = Apply
# $word: a word that finds the person’s own cited reference, never a sample one.
picker-shorthand-hint = “{ $word } 417” for a page, “see { $word }” for “see”.
picker-tip-page = Next time, press { $key } to edit the page.
picker-tip-add = Next time, press { $key } to add a reference.
picker-tip-actions = Next time, press { $key } to open { -commands-name }.
picker-tip-commands = Type > to find a command.
picker-tip-card-title = Did you know?
picker-tip-card-commands = Type > in the search to run any command.
picker-tip-card-peek = Peek shows a reference’s details and PDF beside the picker.
picker-tip-card-details = Click the citation to add a page or words around it.
picker-tip-card-lookup = Paste a DOI or a link to add a reference you don’t have.
picker-tip-card-drag = Drag the beak beside the citation into your document.
picker-tip-card-bibliography = Copy Bibliography in Commands copies the reference list.
picker-tip-card-verify = { verify-command } checks copied citations against your library.
picker-tip-card-fields = Type a:Vale or y:2021 to search one author or one year.
picker-kept-words = Kept as words. For a page, add a comma: “room, 22”.
picker-practice-offer = Try a paste here first: press Enter.
# $citation: exactly what Enter would paste.
picker-practice-pasted = { $citation } pasted here. Next, Enter pastes in your app.
picker-search-as-typed = Search as typed
picker-apply-locator = Apply locator to { $key }
picker-copied = Copied
picker-key-formats = Key formats
picker-formatted-styles = Citation styles
picker-format-active-project = Project · { $name }
picker-share-formats = Share references
picker-formats-more = More
picker-filter-formats = Filter formats
picker-format-for-app = { $format } · { $app }
picker-format-this-paste = { $format } · This paste
picker-format-remembered = Remembered for { $app }.
picker-format-suggested = Suggested for { $app }.
picker-format-app-default = { $app } has no remembered format, so your default applies.
picker-format-no-app = Ibis can’t tell which app this is for, so your default applies.
picker-format-held = { $format } applies to this paste only.
picker-pick-replaces = Your pick replaces it.
picker-pick-remembered = Your pick is remembered for this app.
picker-pick-default = Your pick becomes your default.
picker-pick-this-paste = Your pick applies to this paste only.
picker-pick-to-remember = Pick a format to remember it for this app.
picker-pick-to-set-default = Pick a format to make it your default.
picker-for-app = For { $app }
picker-pick-heading-default = Default format
picker-pick-heading-this-paste = This paste only
picker-paste-from-now-on = Paste into { $app } from Now On
picker-copy-only = Copy Only
picker-preview = Preview
picker-citation-details = Citation Details
picker-details = Details
picker-citation-warnings = Citation warnings
picker-window-reset = Window position reset.
picker-undo = Undo
picker-notices = Notices
picker-undo-failed = Couldn’t undo. Try again.
picker-preview-pending = Formatting…
picker-preview-error = This citation couldn’t be formatted. Choose another style, or copy citation keys.
picker-preview-refused = This citation couldn’t be prepared. Close and reopen Ibis to try again.
picker-preview-style-error = Couldn’t format in { $style }. Choose another style, or copy keys.
picker-entry-only = { $style } numbers depend on your whole document, so Ibis copies the reference entry instead.
picker-entry-only-short = Reference entry
picker-first-note = Later notes to the same work are shortened, and which note comes first depends on your whole document, so Ibis copies the full first note.
picker-first-note-short = Full first note
picker-shelf-stale = The library changed. Reading it again…
picker-dismiss = Dismiss
picker-dismiss-warnings = Dismiss copy warnings
picker-copy-warnings = Copy warnings
picker-citation-selection = Citation selection
picker-selected-references = Selected references
picker-references = References
# In citation details: back to the search to add another reference to this citation.
picker-details-add = Add Reference
picker-search-results = Search results
picker-results = Results
picker-no-date = No date
picker-native-read-date = read { $date }
picker-added-to-citation = Added to citation
picker-add-named = Add { $name } to citation
picker-remove-named = Remove { $name } from citation
picker-best-matches = Best matches
picker-pasted-list = Pasted list
picker-paste-into = Paste into { $app } · { $output }
# The delivery bar's one action: what Enter does, naming where the citation goes and never its format.
picker-bar-paste = Paste into { $app }
picker-bar-paste-entries =
    { $count ->
        [one] Paste Entry into { $app }
       *[other] Paste { $count } Entries into { $app }
    }
picker-bar-copy =
    { $count ->
        [one] Copy
       *[other] Copy { $count } Citations
    }
picker-bar-copy-entries =
    { $count ->
        [one] Copy Entry
       *[other] Copy { $count } Entries
    }
picker-bar-send = Send to Editor
picker-bar-change = Change Citation
# The first screen's practice: Enter pastes into Ibis itself, to try it.
picker-bar-practice = Paste Here to Try
# Said to a screen reader when Enter is pressed on a refused citation. $reason: why, in the engine's words.
picker-bar-refused = Not pasted or copied. { $reason }
picker-last-outcome = Last outcome. { $outcome }
picker-closest-matches = Closest matches
picker-closest-match = Closest match
picker-spelling-match = Spelling match
picker-closest-match-warning = “{ $title }” is a closest match: only some search words matched.
picker-no-matches = No matching references
picker-no-matches-for = No matches for “{ $query }”
picker-no-matches-in-library = Nothing in “{ $name }” matches. Look it up, or try fewer words.
picker-filter-obstacle = No matches with this filter
picker-filter-obstacle-hint = A tag, year or field in your search leaves nothing.
picker-scope-obstacle-hint = Some of your Zotero libraries are left out of this search.
picker-not-in-libraries = Not in your libraries
picker-not-in-libraries-hint = Add it to your library, then search again.
picker-clear-search = Clear Search
picker-search-all-libraries = Search All Zotero Libraries
picker-more = More
picker-keep-my-order = Keep My Order
picker-change-last-citation = Change Last Citation
picker-paste-reference-list = Paste Reference List
picker-copy-reference-list = Copy Reference List
picker-reference-list-title = Reference list
# $app: the app's own name. The list holds this app's citations from this run of Ibis.
picker-reference-list-help =
    { $count ->
        [one] The reference you cited in { $app } since Ibis opened
       *[other] The { $count } references you cited in { $app } since Ibis opened
    }
picker-forget-recent = Forget Recent Citations
picker-change-citation = Change Citation · { $format }
picker-keep-open = Keep Window Open
picker-keep-open-menu = Keep Window Open
picker-change-format = Change Format…
picker-drag-citation = Drag the citation into any app
picker-more-title = More actions ({ $keys })
picker-use-zotero = Use Zotero
picker-library-region = Library
picker-picker-actions = Picker actions
picker-library-status = Library status
picker-reload-library = Reload Library
picker-try-again = Try Again
picker-choose-zotero-profile = Choose Zotero Profile…
picker-zotero-profile = Zotero Profile
picker-choose-library-menu = Choose Library…
picker-format-label = Citation format
picker-quit-label = Quit Ibis
picker-settings = Settings…
picker-zotero-libraries = Zotero libraries
picker-search-in = Search in
picker-all-libraries = All Libraries
picker-my-library = My Library
picker-group-library = Group { $id }
picker-keep-one-library = Keep at least one Zotero library on.
key-title = Keyboard Shortcuts
key-close = Close
key-footer = Keys
key-copy = Copy
key-copy-as = Copy as { $format }
key-copy-several-as = Copy { $count } as { $format }
key-add-to-citation = Add to Citation
key-remove-from-citation = Remove from Citation
key-close-menu = Close Menu
key-clear-search = Clear Search
key-hide = Hide Ibis
library-live-updates-off = Live updates are unavailable. Reload the library after editing it.
row-et-al = et al.
copied-notice-title = Copied
copied-notice-plugin-note = If this document uses a reference manager’s plugin (Zotero, Mendeley, EndNote, Citavi, Paperpile and others), insert with the plugin.
copied-notice-source = Ibis
copied-notice-notice-failed = The Copied notice couldn’t be shown.
# Names inside these sentences arrive isolated (⁨…⁩), so a right-to-left name keeps its place.
reader-indicator = p. { $printed } · PDF page { $index } of { $count }
reader-pdf-page = PDF { $index }
setup-found-on =
    { $platform ->
        [macos] Found on this Mac
        [windows] Found on this PC
       *[other] Found on this computer
    }
setup-zotero-access-off = To read your references, in Zotero › Settings › Advanced turn on “Allow other applications on this computer to communicate with Zotero”.
setup-zotero-open = Zotero is open.
setup-zotero-installed = Zotero is on this computer.
setup-bib-found =
    { $count ->
        [one] 1 .bib file found.
       *[other] { $count } .bib files found.
    }
session-remove-named = Remove { $name }
session-undo-remove = Undo Remove
session-undo-remove-named = Undo Remove { $name }
session-absent =
    { $count ->
        [one] 1 reference isn’t in the open library, so it is left out.
       *[other] { $count } references aren’t in the open library, so they are left out.
    }
session-left-out = Left out because this style can’t write them: { $names }.
session-bibliography-in = Bibliography in { $style }
session-saved = Saved { $name }.
writing-remove-question = Remove { $name } from Ibis? Its bibliography file stays where it is.
writing-remembered = Saved for { $name }.
picker-project-state =
    { $state ->
        [in] In { $name }
        [missing] Missing from { $name }
        [could-not-check] Couldn’t check { $name }
        [repeated] Key appears more than once
       *[may-name-another] Key may name another reference
    }
picker-project-lines =
    { $count ->
        [one] line { $lines }
       *[other] lines { $lines }
    }
picker-project-reading = Reading { $name }
picker-project-undo = Undo Bibliography Append for { $project }
picker-project-undone = Restored the bibliography for { $project }.
picker-project-damaged = Couldn’t read all of { $name }, so nothing is called missing.
picker-project-failed = Couldn’t read { $name }.
# Why a project bibliography could not be read, after picker-project-failed.
picker-project-problem-unavailable = It isn’t there, or not on this computer yet.
picker-project-problem-not-a-file = It isn’t a file.
picker-project-problem-too-large = It is larger than 64 MiB.
picker-project-problem-not-utf8 = It isn’t UTF-8 text.
picker-project-problem-changing = It is still changing.
picker-project-problem-not-bibtex = It must be a BibTeX or BibLaTeX file.
picker-project-checking = Checking against { $name }
picker-project-check-lines =
    { $count ->
        [one] Check line { $lines }.
       *[other] Check lines { $lines }.
    }
picker-stop-project = Stop Checking { $name }
picker-copy-project-entry = Copy Entry for { $name }
picker-project-entry =
    { $outcome ->
        [copied] Copied the entry for { $key } as your file has it, including any file or note field. Check it, then add it to { $name }.
        [no-original] This reference has no original BibTeX entry here. Export it from your reference manager in your project’s dialect, keeping its key.
        [changed] The library or the bibliography changed. Search again, then try again.
        [repeated] The library file repeats this key, so Ibis can’t tell which entry to copy.
       *[dependency] This entry relies on a crossref, xdata or @string that can’t come with it. Export it from your reference manager, keeping its key.
    }
picker-editor-waiting = Citing for your editor in { $format }. Esc cancels.
# The header names the format an editor asked for; this line says only who asked.
picker-editor-asking = Citing for your editor. Esc cancels.
picker-send = Send · { $format }
picker-delivery-editor = Editor
picker-delivery-clipboard = Clipboard
picker-delivery-paste = Automatic paste
picker-find-source = Find { $name }…
picker-find-source-unnamed = Find…
picker-show-source-folder =
    { $platform ->
        [macos] Show in Finder
       *[other] Show in Folder
    }
picker-open-source = Open { $name }
picker-open-library = Open library
picker-source-open-failed =
    { $source ->
        [zotero] Zotero couldn’t open. Try again.
       *[file] The source file couldn’t open. Try again.
    }
picker-warning-count =
    { $count ->
        [one] 1 warning
       *[other] { $count } warnings
    }
picker-copy-citations =
    { $count ->
        [one] Copy 1 citation
       *[other] Copy { $count } citations
    }
picker-entry-output =
    { $count ->
        [one] { $style } entry
       *[other] { $count } { $style } entries
    }
picker-missing-citations = Not in your library: { $keys }
picker-matched-in =
    { $field ->
        [doi] Matched in the DOI
        [keyword] Matched in the keywords
        [container] Matched in the journal or book
        [abstract] Matched in the abstract
        [identifier] Matched in an identifier or URL
        [publisher] Matched in the publisher
        [collection] Matched in a collection
        [type] Matched in the reference type
        [note] Matched in a note
        [attachment] Matched in an attachment
        [citekey] Matched in the citation key
        [year] Matched in the year
       *[other] Matched in { $field }
    }
# The list's heading when it shows recent references; $state is cited or added.
picker-recent-heading =
    { $state ->
        [cited] Cited here recently
       *[added] Recently added
    }
# After a copied citation's excerpt: how many more references it holds.
picker-more-references = +{ $count } more
picker-result-count =
    { $count ->
        [one] 1 result
       *[other] { $count } results
    }
picker-selection-count =
    { $count ->
        [one] 1 reference selected for citation
       *[other] { $count } references selected for citation
    }
picker-shortcut-not-used = Your shortcut setting wasn’t used: { $reason }
picker-shortcut-unavailable = The shortcut { $shortcut } isn’t available: { $reason }
key-copy-entries =
    { $count ->
        [one] Copy { $style } entry
       *[other] Copy { $count } { $style } entries
    }
library-opening = Opening { $name }…
library-opening-unnamed = Opening library…
library-reloading = Reloading { $name }…
library-reloading-unnamed = Reloading library…
library-reloaded = Reloaded { $name }
library-zotero-not-read = { $name } couldn’t be read. { $reason }
library-open-zotero-then-reload = Open Zotero, then reload.
library-file-not-opened = The library couldn’t be opened: { $name }. { $reason } Choose it again or reconnect the drive.
library-the-chosen-file = the chosen file
library-empty-title = No references in { $name }
library-empty-title-unnamed = No references in this library
library-checking = Checking library…
library-details-unavailable = Library details unavailable
library-none-chosen = Ibis Library
library-not-opened = not opened
library-moved = moved
library-not-updated = not updated
library-no-references = no references
library-references =
    { $count ->
        [one] { $count } reference
       *[other] { $count } references
    }
library-skipped =
    { $count ->
        [one] { $count } entry skipped
       *[other] { $count } entries skipped
    }
library-to-check = { $count } to check
library-age-opening = opening…
library-age-reloading = reloading…
library-updated = updated { $ago }
library-checked-at = checked { $ago }, { $time }
library-last-read-at = last read { $ago }, { $time }
library-zotero-unreachable = Zotero couldn’t be reached
library-file-unreadable = the file couldn’t be read
library-where = ({ $lines })
library-key-users = { $count } use the key { $key }
library-others-share =
    { $count ->
        [one] 1 other shares a key
       *[other] { $count } others share a key
    }
library-could-not-read =
    { $skipped ->
        [one] it couldn’t be read
       *[other] { $count } couldn’t be read
    }
library-skipped-because =
    { $skipped ->
        [one] { $skipped } entry skipped: { $reasons }.
       *[other] { $skipped } entries skipped: { $reasons }.
    }
library-check = Check { $lines }.
library-check-library = Check the library.
library-line = line { $line }
library-line-why = line { $line }: { $why }
library-and-more = and { $count } more
library-lines = lines { $lines } and { $last }
library-lines-and-others = lines { $lines } and { $last }, and others
library-work-limit = The library is too large to read in full.
library-cloud-synced = It is in a cloud-synced folder, so changes can arrive late.
library-zotero-newer = Zotero is newer than this version of Ibis was tested with. Results look right, but update Ibis when you can.
library-keys-unavailable = Better BibTeX keys couldn’t be read, so items without a Citation Key field in Zotero have none.
time-just-now = just now
time-on = on { $date }
time-short =
    { $unit ->
        [now] now
        [minute] { $n } min
        [hour] { $n } h
       *[day] { $n } d
    }
# Short word for a CSL item type, read by screen readers; other types say none.
row-item-type =
    { $type ->
        [article] Article
        [article-journal] Article
        [article-magazine] Article
        [article-newspaper] Article
        [book] Book
        [chapter] Chapter
        [dataset] Dataset
        [entry-dictionary] Entry
        [entry-encyclopedia] Entry
        [manuscript] Manuscript
        [paper-conference] Paper
        [patent] Patent
        [post] Post
        [post-weblog] Post
        [report] Report
        [review] Review
        [review-book] Review
        [software] Software
        [speech] Talk
        [standard] Standard
        [thesis] Thesis
        [webpage] Web page
       *[other] {""}
    }
picker-paste-refusal =
    { $reason ->
        [paste-off] Pasting is off in Settings.
        [unsupported-system] Automatic paste is unavailable here.
        [no-target] There’s no app to paste into.
        [copy-only] Copy Only is set for this app.
        [nonstandard-shortcut] Use this app’s own paste command.
        [target-changed] The target app or window changed.
        [clipboard-changed] { picker-delivery-clipboard-changed }
        [paste-expired] The paste expired.
        [no-permission] Ibis needs your OK to paste.
        [accessibility-required] Ibis needs Accessibility access to paste safely.
        [terminal] Ibis leaves pasting into a terminal to you.
        [remote-desktop] Ibis leaves pasting into a remote desktop to you.
        [virtual-machine] Ibis leaves pasting into a virtual machine to you.
        [secure-field] Ibis doesn’t paste into password fields.
        [secure-input] Secure Keyboard Entry is on.
        [elevated-app] { $named ->
            [yes] { $app } runs as administrator.
           *[no] The app runs as administrator.
        }
        [selection-not-shown] Ibis replaces only text it showed you.
        [citation-not-selected] Ibis replaces a citation only when it is selected.
        [prior-paste] { picker-delivery-prior-paste }
       *[paste-unavailable] Ibis couldn’t confirm where the text would go.
    }
picker-delivery-copied =
    { $reason ->
        [explicit-copy] Copied. Press { $key } to paste.
        [clipboard-changed] { picker-paste-refusal }
        [nonstandard-shortcut] Copied. { picker-paste-refusal }
        [terminal] Copied. Use the terminal’s paste command.
        [citation-not-selected] Copied. Select the old citation, then press { $key }.
        [elevated-app] { $named ->
            [yes] Copied. { $app } runs as administrator. Press { $key } there.
           *[no] Copied. The app runs as administrator. Press { $key } to paste.
        }
        [prior-paste] Copied. { picker-paste-refusal } { picker-delivery-check }
       *[refused] Copied. { picker-paste-refusal } Press { $key } to paste.
    }
picker-delivery-paste-sent =
    { $named ->
        [yes] Paste sent to { $app }.
       *[no] { picker-delivery-paste-sent-generic }
    }
picker-delivery-paste-sent-generic = Paste sent.
picker-delivery-clipboard-changed = The clipboard changed. Copy the citation again.
picker-delivery-prior-paste = A paste may already have been sent.
picker-delivery-sent-to-app =
    { $named ->
        [yes] Cited in { $app }.
       *[no] Cited in the app.
    }
picker-delivery-sent-copy-failed = Cited in the app. Ibis couldn’t copy the citation.
picker-delivery-app-unconfirmed = Citation sent. { picker-delivery-check }
picker-delivery-app-unconfirmed-copy-failed = Citation sent. Check your document. Ibis couldn’t copy the citation.
picker-delivery-app-unconfirmed-generic = Citation sent. Check your document before trying again.
picker-delivery-app-confirmed-generic = Cited in the app.
picker-delivery-check =
    { $named ->
        [yes] Check { $app } and press { $key } there only if the citation is missing.
       *[no] Check your document and press { $key } only if the citation is missing.
    }
picker-delivery-uncertain =
    { $reason ->
        [ctrl-held] { picker-delivery-ctrl-held }
        [v-held] { picker-delivery-v-held }
        [ctrl-and-v-held] { picker-delivery-ctrl-and-v-held }
        [word-field] { picker-word-field-unconfirmed }
       *[partial-input] Ibis couldn’t finish sending paste. { picker-delivery-check }
    }
picker-delivery-ctrl-held = Ibis sent paste. Press and release Ctrl before typing.
picker-delivery-v-held = Ibis sent paste. Press and release V, then delete the v it types.
picker-delivery-ctrl-and-v-held = Ibis sent paste. Press and release Ctrl, then V, and delete the v it types.
picker-delivery-partial-input = Ibis couldn’t finish sending paste. Check your document before retrying.
picker-delivery-write-failed = The clipboard didn’t accept the citation. Try again.
picker-word-insert-editable = Insert Editable Citation
picker-word-inserted = Inserted an editable citation in Word.
picker-word-pasted-text = Word couldn’t insert an editable citation. Check Word for the pasted text. It won’t update.
picker-word-copied-text = Copied as fixed text because Word couldn’t insert an editable citation. Paste it or reopen the picker to retry.
picker-word-paste-uncertain = Word couldn’t insert an editable citation. Check the document for a fixed citation before retrying.
picker-word-insert-failed = Word couldn’t insert the editable citation. Reopen the picker and choose Copy to use fixed text.
picker-word-field-unconfirmed = Word didn’t confirm the insert. Check whether the citation is in the document before retrying.
update-title = Updating Ibis
app-newer-installed = A newer Ibis is installed. Quit and reopen to use it.
update-downloading = Downloading
update-installing = Checking and installing
update-failed = Update not installed. Use Check for Updates in Settings › About.
library-entries-to-check =
    { $count ->
        [one] 1 entry to check
       *[other] { $count } entries to check
    }
library-more-not-listed =
    { $count ->
        [one] 1 more isn’t listed.
       *[other] { $count } more aren’t listed.
    }

citations-documents = In Word, LibreOffice and other documents
citations-keys = In LaTeX, Markdown and Obsidian
citations-keys-description = Used where you write citation keys, and in apps Ibis doesn’t know.
citations-apps = Formats remembered for apps
citations-forget = Forget
citations-writings = Projects
settings-open-file = Open settings file
settings-open = Open
settings-file-description = Edits to settings.json apply while Ibis is running.
picker-use-usual = Use { $format } in { $app } again
picker-stop-writing = Stop using { $name } in { $app }

copied-notice-suggested = Pasted in { $format }
copied-notice-suggestion = Suggested { $format }
copied-notice-change = Change

picker-find-open = Open PDF, or show item in Zotero
shortcuts-action-find-open = Open PDF, or show item

citations-unlisted = Custom format

picker-format-suggestion = Suggested until you choose a format.
## The Ibis window

home-open = Open Ibis Window
verify-command = Check Citations
verify-unsupported-file = Choose a supported manuscript file.
verify-in-library = Found in the library
verify-online = Found online, outside the library
verify-not-found = Not found
verify-not-checked = Not checked
verify-mismatch = Mismatch
verify-fix = Fix
verify-fixed = Fixed
verify-add = Add
verify-added = Added
verify-copy-original = Copy Original Text
verify-copy-corrected = Copy Corrected Text ({ $count })
verify-copied = Copied
verify-ambiguous = Several references match
verify-year = Year differs
verify-doi = DOI differs
verify-title = Title differs
verify-author = First author differs
verify-page = Page is outside the reference’s range
verify-number = No unique reference has this number
verify-online-unavailable = Couldn’t check this online
verify-limit = Not checked: this request’s online limit was reached
verify-retracted = Retracted
verify-concern = Has an expression of concern
verify-references = References listed by OpenAlex
verify-cited-by = Citing works listed by OpenAlex
verify-empty = No citations found
verify-empty-clipboard = The clipboard has no text to check
verify-incomplete = Some citations couldn’t be read or checked
pdf-index-queued = PDFs · { $queued } queued, { $known } already queued or indexed, { $unavailable } unavailable.
pdf-index-status = PDF indexing · { $waiting } waiting, { $ready } ready, { $failed } failed.
pdf-index-ocr = Recognized { $page } of { $total } pages in the current PDF.
settings-kept-bib = Keep a .bib of Your Libraries
settings-kept-bib-line = One .bib that Zettlr, Typst and LaTeX editors read, rewritten as your libraries change.
settings-kept-bib-help = Ibis writes every reference that has a citation key, sorted by key, and rewrites the file when your libraries change. Apps that read a .bib, such as Zettlr, Typst, VS Code and Neovim, then see the same references as the picker.
settings-kept-bib-none = No file chosen
settings-kept-bib-choose = Choose File…
settings-kept-bib-change = Change…
settings-kept-bib-waiting = Ibis writes it the next time the picker opens.
settings-kept-bib-written = { $references ->
    [one] 1 reference
   *[other] { $references } references
}{ $left ->
    [0] {""}
    [one] {" "}· 1 without a citation key left out
   *[other] {" "}· { $left } without a citation key left out
}
settings-kept-bib-not-ours = Not written: this .bib wasn’t made by Ibis. Choose a new file.
settings-kept-bib-open-zotero = Waiting for Zotero: Better BibTeX wrote this file, so open Zotero to update it.
settings-kept-bib-unwritable = Not written: Ibis can’t write to this folder.
settings-kept-bib-failed = Not written. Ibis tries again when your libraries change.
settings-kept-bib-stop = Stop Keeping
settings-kept-bib-stop-line = The file stays where it is; Ibis stops rewriting it.
import-preflight-title = Check Import File
import-preflight-help = See which entries Ibis can import from a BibTeX, RIS or EndNote XML file.
import-preflight-choose = Choose Import File
import-preflight-count = { $accepted } accepted · { $rejected } rejected
import-preflight-more = { $count } more rejected entries
import-preflight-incomplete = The reader reached its limit. Some entries still need checking.
import-preflight-line = Line { $line }
import-preflight-entry = Unnamed entry
import-preflight-duplicate = This citation key or record identity is repeated
import-preflight-placeholder = This citation key is a placeholder
import-preflight-too-large = This entry is too large to read
home-share-references = Share These References
home-document = This Document
home-cited = Cited
home-choose-document = Choose Document…
home-drop-document = Drop a Word, OpenDocument, Markdown, LaTeX or Quarto file here.
home-report-changed = This report is out of date. Check the document again.
home-check-document-help = Check citations and look for problems in this document.
home-reveal-file-help = Select the document in its folder.
home-open-link-help = Open the link in your browser.
home-fix-rename-help = Replace { $from } with { $to } on the line shown.
home-check-library-help = Check identifiers, names and free copies in this library.
home-review-help = Review the changes before writing to the file.
home-check-document = Check Document
home-review-next = Review Next
home-previous-evidence = Previous Evidence
home-next-evidence = Next Evidence
home-recheck = Recheck
home-cited-all = All cited references
home-check-library = Check Library
home-finish-document = Finish Document…
home-export-references = Export References
home-export-bibtex = Export BibTeX…
home-export-ris = Export RIS…
home-export-csl-json = Export CSL-JSON…
home-export-csv = Export CSV…
home-export-cff = Export CITATION.cff…
home-export-html = HTML…
home-export-markdown = Markdown…
home-export-text = Plain Text…
home-export-rich-text = Rich Text…
home-save-bibliography = Save Bibliography
home-history = History
home-history-all = All History
home-history-since-opening = Since Opening
home-citation-style = Citation Style
home-review-pack = Review Pack
home-change-selection = Change Selection
home-open-with = Open With…
home-continue-without-files = Continue Without Files
home-pack-total = { $summary } · { $files } files · { $bytes } bytes
home-pack-unresolved = Unresolved citation left out — { $key }
home-pack-excluded = Left out of { $file } — { $title }
home-pack-no-files = No available attachments — { $title }
home-pack-some-files = Some attachments unavailable — { $title }
home-pack-format = Pack Format
home-pack-folder = Folder
home-pack-zip = ZIP
home-pack-numbered = Numbered
home-edit-pack = Edit Pack
home-share-pack = Share Pack
home-archive-snapshot = Find Archived Snapshot
home-finding-snapshot = Looking for an archived snapshot…
home-no-snapshot = Wayback has no snapshot for this link.
online-archive-requested = Wayback accepted the request. A snapshot URL isn’t available yet.
home-open-document = Open Document
home-reveal-file = Reveal File
home-copy-file = Copy File
home-file-copied = Pack copied. Paste it into Mail, Messages or a Finder folder.
home-copy-pack = Copy
home-share-link = Share as Link
home-share-link-help = Ibis saves the pack in this cloud folder and opens the share menu. The cloud service makes the link, and anyone with the link can open the pack, PDFs included.
home-list-copied = Reading list copied. Paste it into any chat or email.
home-include-reference-files = Reference files (.bib, RIS, CSL-JSON, CSV)
home-copy-hint-text = Return copies the reading list as text, for any chat or email.
home-copy-hint-files = Return copies the pack as one file. Paste it into Mail, Messages or a Finder folder.
home-recopy = Copy Citation
home-open-reference = Open Reference
home-refresh = Refresh
home-pack-summary = { $references ->
    [one] 1 reference
   *[other] { $references } references
    } · { $attachments ->
    [one] 1 attachment
   *[other] { $attachments } attachments
    }
home-current-draft = Current Draft
home-chosen-references = Chosen References
home-choose-references = Choose in Picker
home-include-pdfs = Include attached files
home-save-pack = Save Pack…
home-start-references = Start a References File…
home-paste-to-add = Paste to Add…
home-reference-input = Enter an identifier, reference, or title.
home-add-reference = Add Reference
home-references-filename = References
home-finished-suffix = finished
home-cancel = Cancel
home-opening = Opening…
home-loading-library = Reading the library…
home-reading-history = Reading recent citations…
home-checking = Checking citations…
home-checking-online = Checking links and DOIs online…
home-checking-identifiers = Checking DOIs and ISBNs…
home-checking-names = Asking ORCID for fuller names…
home-checking-free-copies = Looking for free copies…
home-free-copy = A free copy of “{ $title }”
home-library-checked = { $changes ->
    [0] No changes to suggest
    [one] 1 change to review
   *[other] { $changes } changes to review
}, { $findings ->
    [0] nothing else found.
    [one] 1 other finding.
   *[other] { $findings } other findings.
}
home-exporting = Exporting references…
home-finishing = Making a static copy…
home-copying = Preparing the citation…
home-packing = Building the share pack…
home-uploading = Uploading the pack…
home-uploaded-gist = Made a secret Gist with { $files } files. It is unlisted, but anyone with its link can read it.
home-upload-draft = Create draft on { $account }
home-upload-gist = Create secret Gist
home-review-gist = { $account } will receive the text files below. Gists can’t include PDFs. Anyone with the link can read this unlisted Gist.
home-review-draft = { $account } will receive an unpublished draft. Only you can see it until you publish. Include only files you have permission to share.
home-upload-setup = Add a token in Settings → Libraries → Online services.
home-upload-open = Open on service
home-upload-unknown = Ibis couldn’t confirm the upload. Check your drafts or Gists before starting another upload. Ibis won’t retry.
home-upload-partial = Zenodo created the draft, but Ibis couldn’t confirm every file. Open the draft and check its contents before continuing.
home-upload-changed = The account or pack changed. Review the pack again before uploading.
home-upload-limit = This pack exceeds the service’s limits. Review a smaller pack.
home-zenodo-token-help = Create a Zenodo token with only the deposit:write scope
home-uploaded-zenodo = Made a Zenodo draft with { $files } files. Only you can see it. Open it, add the authors, and press Publish on Zenodo when it is ready.
home-saving = Saving…
home-cancelling = Canceling…
home-cancelled = Canceled.
home-done = Done.
home-unsupported-document = Choose a Word, OpenDocument, Markdown, Quarto, R Markdown, LaTeX, or Typst document.
home-unreadable-document = Ibis couldn’t read this document.
# The Ibis window's subtitle for a checked document.
home-checked =
    { $citations ->
        [one] 1 citation
       *[other] { $citations } citations
    }{ $findings ->
        [0] {""}
        [one] {" · "}1 needs attention
       *[other] {" · "}{ $findings } need attention
    }
home-local-check = Checked offline. Turn on Online actions to check links and DOIs too.
home-incomplete-check = Part of the document couldn’t be checked.
home-check-marker = Unreadable citation marker
home-check-missing = { $key } isn’t in your library
home-check-near = Did you mean { $keys }?
home-check-candidate = Perhaps { $work }.
home-fix-add = Add to { $file }
home-fix-rename = Use { $key }
home-fix-renamed = { $document } now cites { $key }.
home-check-ambiguous = { $key } matches more than one reference
home-check-damaged = The entry for { $key } can’t be read
home-check-renamed = { $key } is now { $current }
home-check-everything = Cites the whole bibliography
home-check-quote-page = Quotation without a page number
home-check-review = Check the citation for { $key }
home-check-doi = Invalid DOI for { $key }
home-check-trial = Trial number { $number } may be missing a digit: this registry’s numbers have { $digits }
home-check-doi-not-found = Crossref has no record of { $doi }
home-check-doi-unavailable = Couldn’t check { $doi } with Crossref
home-check-doi-update = Crossref lists an update for { $doi }: { $update }
home-update-retracted = retraction
home-update-partial = partial retraction
home-update-withdrawn = withdrawal
home-update-corrected = correction
home-update-concern = expression of concern
home-update-reinstated = reinstatement
## The Ibis window as a document inspector, and Review Changes.
home-added-by-ai = Added by AI
home-documents = Documents
home-needs-attention = Needs Attention
home-citations = Citations
home-document-no-citations = This document has no citations yet.
home-share-action = Share…
# Where a citation is. Word and OpenDocument count paragraphs; text files count lines.
home-place-paragraph = Paragraph { $line }
home-place-line = Line { $line }
home-review-changes = Review Changes
home-tidy-file = Tidy References File…
home-rename-files = Rename Attached Files…
home-free-pdfs = Get Free PDFs…
home-show-diff = Show Diff
home-change-added = Added
home-change-removed = Removed
home-change-changed = Changed
home-change-moved = Moved
home-applied = Changes applied.
bib-change-apply = { $count ->
        [one] Apply 1 Change
       *[other] Apply { $count } Changes
    }
## The Ibis plugin in each Obsidian vault, in Settings and Welcome.
settings-obsidian = Obsidian
settings-obsidian-footer = Ibis puts its plugin in the vaults you turn on and keeps it up to date.
settings-obsidian-help = Turn on a vault to put the Ibis plugin in it and switch it on, then reopen the vault in Obsidian. Turning it off takes the plugin out and keeps its settings. Ibis looks only at the vaults Obsidian lists.
settings-obsidian-words = obsidian vault plugin markdown notes community plugins
settings-obsidian-vault-off = Not installed
settings-obsidian-vault-on = Installed and on
settings-obsidian-vault-outdated = Installed · An update is pending
settings-obsidian-vault-disabled = Installed · Turned off in Obsidian’s community plugins
settings-obsidian-reopen = Reopen the vault in Obsidian. If Obsidian asks, turn on community plugins.
settings-obsidian-failed = Ibis couldn’t change its plugin in this vault. Check that you can save files in the vault’s folder, then try again.
settings-obsidian-update = Update
settings-obsidian-none = Ibis found no vaults it can open. Open or create a vault in Obsidian, then come back here and turn on Ibis for it.
settings-welcome-obsidian-more = More vaults are in Settings › { settings-editor-title }.
## Welcome: the menu bar and the Office step.
picker-native-cite = Cite…
picker-native-review-additions = Review…
settings-welcome-office-button = Add to Office
settings-welcome-recommended = Recommended
settings-welcome-get-started = Get Started
settings-welcome-zotero-found = Found on this Mac
settings-welcome-zotero-found-here = Found on this computer
settings-welcome-zotero-opening = Opening your Zotero library…
# Under a library file another reference manager has open; $app is its name, such as JabRef.
settings-found-in = Open in { $app }
settings-manager-endnote = EndNote
settings-manager-jabref = JabRef
settings-manager-mendeley = Mendeley
# The button that makes a found library Ibis's library.
settings-use-found = Use
# Heading over the libraries other reference managers have open.
settings-found-title = Found on This Computer
settings-welcome-file-line = A .bib, RIS or EndNote file from your reference manager
settings-welcome-create-line = Make a new, empty file and add papers by DOI or title
settings-welcome-sample-line = Explore Ibis with famous papers from Shannon to Darwin
settings-welcome-shortcut-change = Change it here now, or in Settings at any time.
settings-welcome-library-line = Start in My Library, open a file or try the sample references. You can reopen this guide from Help.
settings-welcome-library-footer = You can change this later in Settings.
settings-welcome-office-footer = Your Mac asks for your password once. Then reopen Word, PowerPoint or Excel and choose Ibis on the Home tab.
settings-welcome-paste-sentence = The study changed how we measure information
settings-welcome-writing-title = Where do you write?
settings-welcome-writing-line = Choose any that apply. The first key format you choose becomes your default.
settings-welcome-writing-footer = Everything else stays one switch away in Settings, so nothing is locked in.
settings-welcome-writing-latex = LaTeX
settings-welcome-writing-markdown = Markdown or Pandoc
settings-welcome-writing-word = Word
settings-welcome-writing-word-line = With the Ibis add-in
settings-welcome-writing-google-docs = Google Docs
settings-welcome-writing-anywhere = Anywhere else
settings-welcome-writing-anywhere-line = Ibis matches each app
settings-welcome-hello-found = Ibis found your Zotero library.
settings-welcome-try-title = Try your first citation
settings-welcome-try-line = Search for “Shannon”. Use Tab to add another paper, then press Enter to cite here. Practice leaves your clipboard and documents untouched.
settings-welcome-try-again = Try Again
settings-welcome-tip-several = Cite several
settings-welcome-tip-several-line = Type, then Tab adds the highlighted paper. Keep typing for the next.
settings-welcome-tip-peek = Peek
settings-welcome-tip-peek-line = See the whole reference and open its PDF.
settings-welcome-tip-format = Change the format
settings-welcome-tip-format-line = APA, Chicago, LaTeX keys and many more, with a live sample.
settings-welcome-tip-again = Cite again
settings-welcome-tip-again-line = Bring back your last citation to change it.
settings-welcome-tip-commands = Commands
settings-welcome-tip-commands-line = Find anything else Ibis can do by name.
settings-welcome-home-mac = Ibis waits in the menu bar. Press your shortcut in any app, or click the bird.
settings-welcome-home-windows = Ibis waits in the notification area. Press your shortcut in any app, or click the bird.
settings-welcome-home-linux = Ibis waits in the background. Press your shortcut in any app, or open Ibis from Activities.
settings-welcome-finish = Start Citing
onboarding-part-set-up = Set up
onboarding-part-practice = Practice
onboarding-part-yours = Make it yours
settings-welcome-fact-library = Your library, as it is
settings-welcome-fact-library-line = Add references in Ibis and cite offline. You can also connect Zotero or a library file.
settings-welcome-fact-anywhere = One key, any app
settings-welcome-fact-anywhere-line = Word, LaTeX, Markdown, a browser or any text field.
settings-welcome-fact-local = Stays on your computer
settings-welcome-fact-local-line = Your library never leaves it. Online lookups send only what you look up.
settings-welcome-try-step-open = Press { $value }
settings-welcome-try-open = Paste Here to Try
settings-welcome-try-step-button = Click Try It
settings-welcome-try-step-type = Type “shannon”
settings-welcome-try-step-return = Press Return to cite
settings-welcome-skip-practice = Skip Practice
settings-welcome-moves-title = A few more moves
settings-welcome-moves-line = Try them in the practice picker. Each one works the same in your own library.
settings-welcome-settings-title = Your settings
settings-welcome-settings-line = One switch sets what most people want, and each setting says why it helps. Everything else waits in Settings.
settings-welcome-ready-title = You’re ready
settings-welcome-ready-line = Three keys are all you need to remember.
settings-welcome-ready-help = Welcome stays in Help if you want to see it again.
settings-privacy = Privacy
settings-monochrome-menu-bar = Monochrome menu bar icon
settings-monochrome-menu-bar-line = Shows the Ibis icon in one color, like the system’s own icons.
settings-monochrome-menu-bar-words = menu bar tray icon colour color monochrome black white template
# Lines of `ibis retraction-check`, after adding a reference and on flagged search results. $updates lists the updates.
online-doi-no-updates = { $doi } — Crossref lists no retraction or correction.
online-doi-not-found = { $doi } — Crossref has no record of this DOI.
online-doi-unavailable = { $doi } — Ibis couldn’t check this DOI with Crossref.
online-doi-invalid = { $doi } — This isn’t a valid DOI.
online-doi-updates = { $doi } — Crossref lists: { $updates }. Check the publisher’s notice before citing it.
online-update-notice = notice of { $update }
online-update-related = { $update } ({ $doi })
# Lines of `ibis open-access`. $version is Unpaywall's word for the copy, such as acceptedVersion.
online-oa-free = { $doi } — A free copy ({ $version }): { $url } Check that the full text is the version you cite.
online-oa-closed = { $doi } — Unpaywall knows this work but found no free copy.
online-oa-not-found = { $doi } — Unpaywall has no record of this DOI.
online-oa-unavailable = { $doi } — Ibis couldn’t check this DOI with Unpaywall.
# Lines of `ibis check-identifiers` and `ibis suggest-names`. $key is a citation key; $value a DOI, ISBN or names.
review-invalid-doi = { $key } — The DOI { $value } isn’t valid.
review-invalid-isbn = { $key } — The ISBN { $value } fails its check digit.
review-doi-not-found = { $key } — doi.org doesn’t know the DOI { $value }.
review-doi-tidied = { $key } — Write the DOI as { $value }.
review-doi-found = { $key } — Crossref has a work with this exact title and year: DOI { $value }.
review-names = { $key } — ORCID gives fuller names: { $value }.
review-nothing = Nothing to change.
review-offline = Checked here only. Switch on Online actions and Crossref to check with doi.org and Crossref.
review-not-checked = { $count ->
    [one] One work wasn’t checked online. Run the check again later.
   *[other] { $count } works weren’t checked online. Run the check again later.
}
home-check-link-dead = Broken link: { $url }
home-check-link-unavailable = Couldn’t check this link: { $url }
home-check-link-refused = This link isn’t allowed by the online link rules
home-exported = Saved the cited references.
home-export-partial = Saved the references Ibis could export. Some citations need attention.
home-export-empty = There are no resolved references to export.
home-finished =
    Saved a static copy with { $citations ->
        [one] one citation
       *[other] { $citations } citations
    } and { $references ->
        [one] one reference.
       *[other] { $references } references.
    }
home-finish-left = Review the markers left outside the document body.
home-finish-markers = Review the marked citations before making a static copy.
home-finish-no-markers = This document has no citation markers to finish.
home-finish-style = This style couldn’t write a static copy of these citations.
home-finish-destination = Choose a new file of the same kind as the original document.
home-no-citations = Recent citations will appear here after you cite.
home-history-off = Recent citation history is off.
home-cited-group = { $document } · { $app }
home-no-reference-link = Ibis couldn’t find a file or link to open for this reference.
home-copied = Citation copied.
home-no-draft = Start a citation in the picker, then choose Share these references.
home-pack-omissions = Some attached files were left out, or some references couldn’t be written in every format.
home-library-created = Created a references file.
home-reference-library = Choose a .bib filename for your references.

## The palette: the format chooser and More (ui/Palette).
palette-back = Back
palette-run = Run
palette-recent = Recent
palette-citation = This citation
palette-reference = This reference
palette-library = This library
palette-ibis = Ibis
palette-word = This Word document
picker-online-lookup = Look Up Online
picker-online-enable-lookup = Turn On and Look Up
picker-online-lookup-named = Look Up “{ $query }” Online
picker-online-lookup-title = Look Up Online
picker-online-confirm-lookup = Turn on Online actions to add references? Online lookup sends the submitted identifier, URL, or search text. Ibis reads pasted legal citations on this device.
picker-online-confirm-pdf = Look online for { $id }? Ibis sends the identifier from the PDF.
picker-online-save-to-stage = Save this reference to add it to a draft.
# A search result's flag from the last online check, shown as a card while the row is selected.
picker-flag-retracted = Retracted
picker-flag-withdrawn = Withdrawn
picker-flag-partial = Partly retracted
picker-flag-concern = Expression of concern
picker-flag-corrected = Corrected
picker-flag-update-line = Crossref lists a notice about this work. Read it before citing.
picker-flag-zotero-line = Zotero marks this work as retracted. Read the notice before citing.
picker-flag-dead-link = Broken link
picker-flag-dead-link-line = This link was broken at the last check.
picker-flag-archived-line = This link was broken at the last check. An archived copy is available.
picker-flag-open-notice = Open Notice
picker-flag-open-doi = Open DOI
picker-flag-open-archive = Open Archived Copy
picker-online-retraction = Check for Retraction or Correction
picker-online-free-copy = Find Free Copy
picker-online-dead-link = Check Link
picker-online-archive = Find Wayback Snapshot
picker-online-save = Request a Public Wayback Snapshot
picker-online-bibtex = Save to BibTeX
picker-online-zotero = Save to Zotero
picker-online-undo = Undo Addition
picker-online-copy = Copy Online Result
picker-online-open-pdf = Open Free PDF
picker-online-choose-bibtex = Choose a .bib File…
picker-online-attachment = PDF
picker-online-confirm-save = Save Reference
picker-online-cancel-save = Cancel
picker-online-cite-existing = Cite Existing
picker-online-held = Already in { $library }
picker-online-held-unnamed = Already in your library
picker-online-not-held = Not in your libraries yet
picker-online-saved-bibtex = Reference saved to BibTeX.
picker-online-saved-zotero = Reference saved to Zotero.
picker-online-saved-pdf = Reference and PDF saved to Zotero.
picker-online-pdf-failed = Reference saved to Zotero. Zotero didn’t attach the PDF.
picker-online-undone = Addition undone.
palette-peek = Peek at Reference
picker-word-bibliography = Insert Bibliography
picker-word-refresh = Update Citations
picker-word-restyle = Restyle Document
picker-word-done = Done in Word.
picker-word-not-done = Word didn’t do it.
picker-word-restyle-named = Restyle Document as { $format }
palette-actions-title = { -commands-name }
palette-search-actions = Search commands
picker-add-reference = Add Reference…
picker-cited-since-opening = Cited Since Opening
picker-switch-library = Switch Library…
picker-open-named-source = Open { $name }
picker-commands = Commands
picker-keys-navigation = Navigation
picker-keys-search = Search
picker-keys-deliver = Deliver
palette-no-actions = No matching actions
palette-running = { $action }…
palette-added = Reference added.
palette-removed = Reference removed.
palette-style-order = Using the format’s reference order.
palette-your-order = Keeping your reference order.
palette-undone = Citation edit undone.
palette-redone = Citation edit redone.
palette-started-over = Citation cleared.
palette-cleared = Search cleared.
palette-dismissed = Notice dismissed.
palette-open-reference = Open Reference
palette-open-at-page = Open at Page
palette-reveal-in-zotero = Reveal in Zotero
palette-page-example = Select a PDF reference, then type >open at page 42.
picker-format-title = Format
palette-search-formats = Search formats
palette-no-formats = No matching formats
picker-format-pin = Pin Format
picker-format-unpin = Unpin Format
picker-format-remember-app = Remember for this app
picker-format-menu-remembered = Remembered for this app: { $format }
picker-format-options = Format Options
picker-format-back-to-references = Back to References
palette-choose = Choose
palette-no-matches = No matches
palette-use-again = Use { $format } in { $app } Again
palette-use-for-app = Use for { $app }
palette-use-default = Use Everywhere
palette-use-this-paste = Use for This Paste
palette-style-unavailable = Not available just now
palette-preview-example = For example
palette-preview-key = What Ibis pastes
palette-preview-more = and { $count } more
palette-preview-unavailable = No preview for this format.
palette-words-source = open file folder zotero show library
palette-words-reveal-source = finder explorer folder file location
palette-words-choose-source = library file bib zotero open switch change
palette-words-project-entry = bibliography bib entry missing copy
palette-words-project-choose = bibliography bib check project
palette-words-project-stop = bibliography bib check stop
palette-words-format = style output apa pandoc latex syntax share export bibtex doi json
palette-words-share = share export send copy references
palette-words-peek = details preview quick look info
palette-words-change-last = edit replace previous citation again
palette-words-reference-list = bibliography references works cited list entries paste copy
palette-words-citation-focus = focus token reference citation
palette-words-citation-edit = edit page locator details citation
palette-words-citation-move-left = move reorder previous token reference citation
palette-words-citation-move-right = move reorder next token reference citation
palette-words-citation-remove = remove delete token reference citation
palette-words-keep-order = order sort sequence
palette-words-session-references = bibliography history cited list references
palette-words-forget-recent = clear history privacy recents
palette-words-pin = pin float stay keep open
palette-words-keys = keyboard shortcuts keys help hotkeys
palette-words-settings = preferences options configure
palette-words-quit = exit close stop
reason-strict-citation = Strict mode requires a complete citation without losses or source problems.
    .cli = Check the reported source or citation options, or retry without --strict to review the findings.
    .agent = Fix the source or citation options, or ask the user to review an ordinary citation’s findings.
    .app = Check the source and citation options before trying again.

cli-strict-help = Refuse citations with losses, refusals or source problems
mcp-strict-help = Refuse losses, refusals or source problems.
mcp-citation-hidden = This citation contains hidden characters and can’t be returned unchanged. Ask the user to fix the source or choose another output.
mcp-citation-source-failed = A source couldn’t be refreshed; this citation uses its last good copy. The receipt records its last successful read.
mcp-citation-source-warnings = A cited source has warnings; its receipt records the warning count.
mcp-add-instructions = Use add_reference to propose a new reference. Every addition needs the user's confirmation in Ibis.
mcp-add-description = Propose a new reference by DOI, arXiv ID, ISBN, PubMed ID or CSL-JSON fields. Even a catalog match waits for confirmation in Ibis. Existing references never change.
mcp-append-description = Propose a reference for a saved project's append-enabled .bib file. Use the exact project name and a ref from search. The user confirms in Ibis.
mcp-duplicate-id = Duplicate request id
mcp-cite-description = Cite refs from search, in order, with optional locators. Use the returned text unchanged and tell the user about notices, losses and warnings.

# The desktop's bundled command. Never execute another program to check its version.
command-install = Install the ibis command
command-install-button = Install
command-install-description = Search and cite from a terminal with the same library and settings.
command-remove = Remove Command
command-checking = Checking the ibis command…
command-missing = Not installed
command-matching = ibis { $version } — matches this app
command-different = ibis { $version } — a different version from this app
command-foreign = Another ibis is used: { $path }. Version unavailable.
command-profile = Add this line to your shell profile, then reopen your terminal. Ibis checks the PATH available to the app.
command-copy = Copy
command-copied = Copied
command-failed = Couldn’t change the ibis command. Check the folder permissions and try again.

# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = Zotero is newer than this version of Ibis was tested with. Results look right, but update Ibis when you can.
source-warning-cloud-synced-directory = The library is in a cloud-synced folder, so changes can be late.
source-warning-citation-keys-unavailable = Better BibTeX keys couldn’t be read, so items without a Citation Key field in Zotero have none.
source-warning-syntax = An entry couldn’t be read, so Ibis skips it.
source-warning-duplicate-key = More than one entry uses the same key or id, so Ibis skips them all.
source-warning-field = A field couldn’t be fully converted; check this entry.
source-warning-work-limit = The library is too large to read in full.
source-warning-invalid-attachment = An attachment link isn’t valid.
source-warning-pdfs-not-kept = This folder has PDFs Ibis hasn’t kept yet.

# Per-setting reset actions name their setting for assistive technology.
settings-use-default = Use Default for { $setting }
settings-default-restored = Default restored for { $setting }
settings-undo-default = Restore Default for { $setting }
settings-details = Details…
settings-shortcut-words = keyboard hotkey keybinding

## Citation diagnostics carried to clients before rendering.
cli-ambiguous-suggestion = This key is ambiguous. Choose a result’s id from this search, then use ibis show --id ID_JSON with the same libraries.
cli-ambiguous-search-keys = note: { $count } hits have ambiguous citation keys and were omitted; search with --json and use the result’s id.
problem-empty-selection = There is nothing to cite.
problem-too-many-items = A citation can hold at most { $count } references.
problem-invalid-locator = Correct the page or location for this reference.
    .named = The page or location for { $reference } is empty or has control characters.
problem-invalid-rich-text = Correct the text before or after this reference.
    .named = The text before or after { $reference } has characters Ibis can’t write.
problem-output-too-large = The citation is too large to write.
problem-unsupported-form = This output can’t write the chosen citation form.
    .app-named = { $reference }: { $form } can’t be expressed in this output or group.
    .cli-form = Can’t cite { $reference } in { $output } with --form { $form }. Try --form normal.
    .cli-options = Can’t cite { $reference } with { $options } in { $output }. Try without them.
    .named = { $output } can’t write { $reference } in this form or with these options.
    .cli = Cite it on its own, or choose another output.
    .agent = Try form normal, or another format or style.
    .app = Choose Name in brackets, cite it alone, or choose another output.
    .bibliography = Remove the references this style can’t write from this list.
problem-missing-item = This reference was removed while citing.
    .named = { $reference } changed or was removed while citing.
    .cli = Try again.
    .agent = Search again.
    .app = Search again.
problem-changed-item = This reference changed while citing.
    .named = { $reference } changed while citing.
    .cli = Try again.
    .agent = Search again.
    .app = Search again.
problem-missing-key = This reference has no citation key.
    .named = { $reference } has no citation key.
    .cli = Cite it with --style instead.
    .agent = A key syntax can’t name it; use a style.
    .app = Give it one in your library (in Zotero, its Citation Key field or Better BibTeX), or choose a style.
problem-missing-details = This reference has no details to cite yet. Add them in its library.
    .named = { $reference } has no details to cite yet.
    .cli = Add a title or author to its entry, then cite it again.
    .agent = A formatted citation needs bibliographic details from its library.
    .app = Add a title or author to it in its library.

problem-ambiguous-key = Several references share this citation key.
    .named = Several references share the citation key of { $reference }.
    .cli = Give each one its own key in your library.
    .agent = Use a style, or ask the person to give each its own key.
    .app = Give each one its own key in your library.
problem-conflicting-key = This reference has conflicting citation keys.
    .named = { $reference } has more than one citation key in its library.
    .cli = Keep one.
    .agent = Use a style, or ask the person to keep one key.
    .app = Keep one in your library, or choose a style.
problem-invalid-key = This output can’t write the reference’s citation key.
    .named = The citation key of { $reference } has characters { $output } can’t write.
    .agent = Use a style, or ask the person to change the key.
problem-unsupported-output = This citation output is unavailable.
    .named = There is no style { $output }.
    .cli = List the styles with: ibis styles
    .agent = The styles tool lists them.
problem-unsupported-timestamp = This citation format can’t include a timestamp. Choose a different format.
problem-invalid-locale = This citation language is unavailable.
    .named = That citation language isn’t available.
    .cli = List them with: ibis styles --locales
    .agent = The styles tool lists the locales.
problem-cancelled = The citation was canceled.
problem-formatter-unavailable = The citation couldn’t be written just now.
    .named = The citation couldn’t be written just now. Try again.
problem-annotation-mismatch = This annotation belongs to another reference.
    .named = The annotation given for { $reference } belongs to another reference.
problem-not-citable = This item can’t be cited as a reference.
    .named = { $reference } isn’t a reference, such as a note, so it can’t be cited.
problem-not-from-zotero = This reference wasn’t read from Zotero.
    .named = { $reference } wasn’t read from a Zotero library, so Zotero can’t find it.
    .cli = Read your Zotero library with --zotero, or choose another output.
    .agent = Use another format, or ask the person to cite it from their Zotero library.
    .app = Cite it from your Zotero library, or choose another output.
problem-missing-doi = A selected reference has no usable DOI.
    .named = { $reference } has no usable DOI.
    .cli = Share it with --format bibtex instead.
    .agent = Use format bibtex instead.
    .app = Choose BibTeX in the citation format menu.

## Native command failures.
app-failure-cli-status = The command line setup couldn’t be read.
app-failure-set-cli-installed = The command line setup couldn’t be changed.
app-failure-copy-cli-profile = The shell setup couldn’t be copied.
app-failure-hide-picker = The picker couldn’t be closed.
app-failure-copy-editor-endpoint = The editor address couldn’t be copied.
app-failure-copy-version = The version couldn’t be copied.
app-failure-set-window-size = The window size couldn’t be saved.
app-failure-undo-window-position = The window position couldn’t be restored.
app-failure-copy-project-entry = The reference entry couldn’t be copied.
app-failure-finish-paste-guide = Paste setup couldn’t be finished.
app-failure-row-context = The reference details couldn’t be read.
app-failure-find-zotero = Zotero couldn’t be checked.
app-failure-find-sources = Libraries couldn’t be found.
app-failure-open-found-library = This library couldn’t be opened.
app-failure-configure-shortcuts = Keyboard shortcut setup couldn’t be opened.
app-failure-use-sample-library = The sample references couldn’t be opened.
app-failure-use-zotero-libraries = Choose at least one Zotero library, without repeats.
app-failure-recent-references = Recent references couldn’t be read.
app-failure-search = The search couldn’t be completed.
app-failure-drag-paste-app = The Ibis app couldn’t be dragged.

app-command-no-library = Choose a library to search.
app-project-error-invalid-name = Give the project a name of 1 to 80 characters, without control characters.
app-project-error-duplicate-name = A project already has that name. Choose another name.
app-project-error-not-found = That project is no longer available. Choose a project again.
app-project-error-too-many = Ibis can remember at most 64 projects. Remove one before adding another.
app-project-error-invalid = The project definitions aren’t valid. Check Settings.
app-project-error-changed = The project or destination changed. Open the format menu again.
app-project-error-editor = This editor request chooses its own output. Finish it before changing projects.
app-project-error-output = This project’s format isn’t available in the picker. Choose another format.
app-settings-error-unreadable = The settings file couldn’t be read or saved.
app-settings-error-invalid = The settings file isn’t valid. Open Settings to review it.
    .settings = settings.json isn’t valid, so Ibis is using your last good settings.
app-settings-error-newer = Settings were written by a newer version of Ibis. Update Ibis before changing them.
app-settings-error-read-only = Settings are read-only. Make the settings file writable before trying again.
app-command-output-not-saved = The format choice couldn’t be saved.
app-command-delivery-not-saved = The format was saved, but the paste choice couldn’t be saved.

app-command-page-missing = Reference { $number }: { $label } needs a page or range. Enter one after the label, or clear { $label }.
app-command-page-invalid = Reference { $number }: { $label } needs a valid page or range after its label. Correct it, or clear { $label }.
app-command-locator-missing = Reference { $number }: { $label } needs a value. Enter one after the label, or clear the locator.
app-command-locator-invalid = Reference { $number }: { $label } needs a valid value. Correct it, or clear the locator.
app-reference-number = Reference { $number }
app-command-locator-conflict = Reference { $number }: a typed locator and a captured locator can’t be combined.
app-command-bibliography-unsupported = This style can’t write these references: { $references }. Remove them from this list to continue.

## MCP validation facts.
mcp-error-arguments = arguments must be an object.
mcp-error-query = query must be a few words: an author surname, title words, a year or a key.
mcp-error-search-filter = give a name or key for { $name }.
mcp-error-shorthand = shorthand must be true or false.
mcp-error-reference = ref must be a ref from search, as text.
mcp-error-items = items must be a list of objects, each with a ref from search.
mcp-error-app = for_app must be a macOS bundle ID or Windows executable name.
mcp-error-keep-order = keep_order must be true or false.
mcp-error-output-choice = Give either format or style, not both.
mcp-error-style = style must be a style id, as text.
mcp-error-locale = locale must be a language tag, as text, such as de-DE.
mcp-error-key-locale = locale applies only to a style; a key syntax leaves language to the document’s processor.
mcp-error-form = form must be one of the values in this tool’s input schema.
mcp-error-records-or-items = Give records or items, not both; for_app needs items.
mcp-error-records-order = keep_order needs items; it isn’t supported with records.
mcp-error-records = records must be a list of CSL-JSON objects, each with an id and a type.
mcp-error-manuscript-kind = kind must be markdown, quarto, latex or typst, and goes only with text.
mcp-error-quotation = quotation must be true or false.
mcp-error-quotation-locator = a quotation needs its page or other locator; ask the person where in the source it is, then send it as locator.
mcp-error-manuscript-path = Send the manuscript as text with its kind, or as the absolute path of a saved file.
mcp-error-bib-path = Send the absolute path of a saved .bib file.
mcp-error-set = set must be a list of CSL-JSON objects, the records of a reference set.
mcp-error-item = each item must be an object with a ref from search.
mcp-error-locator = the locator isn’t readable; write it like "p. 12", "ch. 3" or "12-14".
mcp-error-omit-author = omit_author must be true or false.
mcp-error-empty-output = This output produced no text for these items; try another form, format or style.
mcp-error-limit = limit must be a whole number, 1 or more; at most { $limit } results are returned.
mcp-error-unknown-argument = { $tool } has no argument '{ $name }'; it takes: { $names }.
mcp-error-format = format must be one of: { $formats }.
mcp-error-text = { $name } must be text.
mcp-error-affix = { $name } is longer than 1,000 characters; keep it to a few words.
mcp-error-quotation-lost = item { $number } is a quotation, and this format or style can’t show its locator; choose one that prints pages.
mcp-error-number-minimum = { $name } must be a whole number, 0 or more.
mcp-error-stale-reference = This reference changed since search returned it; search again and check it is the one you meant.
mcp-error-attachment-text = Read files is off for this library. Check Settings → AI Apps → Read files for this app and library.
mcp-error-no-library = No library is open. Ask the user to choose a library in Ibis, or to start `ibis mcp` with --file or --zotero, and then start a new session.
mcp-error-writes = { reason-ai-adding-disabled }
mcp-error-strict = { mcp-strict-help }
mcp-error-hidden-citation = { mcp-citation-hidden }
mcp-item-error = Item { $number }: { $reason }
mcp-item-name = Item { $number }
mcp-output-name = This output
mcp-tool-error = error: { $code }. { $reason }
mcp-error-busy = Ibis is busy. Retry this tool call in a moment.

cli-key-suggestions = Did you mean { $keys }?
cli-key-not-found = no reference has the key '{ $key }'{ $choices }
    Try: { $command }{ $route }

mcp-startup-failed = The library couldn’t be opened when this session started. { $error } Resolve the problem, then start a new MCP session.

app-bibliography-unavailable = The bibliography couldn’t be prepared. Try again.
app-bibliography-not-saved = The bibliography couldn’t be saved. Try again.
app-bibliography-name-taken = A file with that name is already there. Choose another name.
app-bibliography-format = Save it as .rtf, .html or .txt.
app-clipboard-unavailable = The clipboard couldn’t be written. Try again.

app-recent-history-not-saved = Recent citations couldn’t be forgotten. Try again.
app-project-citation-conflict = Citation keys { $keys } identify different works in the bibliography. Check the bibliography before copying.

app-settings-error-changed = Settings changed while saving. Try again.
app-settings-error-busy = Settings are being saved by another Ibis. Wait for it to finish, then try again.
app-settings-error-still-saving = Settings are still being saved. Check again in a moment.
app-settings-error-document-format = Choose a style for documents.
app-settings-error-key-format = Choose a key format for LaTeX, Markdown and Obsidian.
app-project-error-context-unavailable = The document’s bibliography and citation style couldn’t be read. Try again.
app-project-error-invalid-context = Name one bibliography and CSL style as plain values in the document.
app-project-error-ambiguous-context = More than one project matches this bibliography and citation style. Choose a project by name.
mcp-error-citation-format = This format exports records or Zotero markers. Choose a citation format.

app-failure-open-settings-file = The settings file couldn’t be opened. Try again.

## Command-line requests, diagnostics and reports.

cli-keys-unreadable = the key list couldn’t be read; give UTF-8 text with one key per line.
cli-keys-too-large = the key list is more than 1 MiB; send fewer keys at a time.
cli-keys-not-utf8 = the key list must be UTF-8 text, with one key per line.
cli-keys-empty = the key list is empty; give at least one citation key.
cli-key-file-unavailable = the key file is missing, unreadable or not a regular file; check its path, or use - for stdin.
cli-key-file-unopened = the key file couldn’t be opened; check its path and permissions.
cli-key-file-not-regular = --keys-from needs a regular file, or - for stdin.
cli-key-file-timeout = the key file couldn’t be read in time; try again.
cli-toggle-unprepared = couldn’t prepare the toggle; check that the temporary folder can be written, then try again.
cli-app-libraries-unavailable = --app-libraries isn’t available here; name the libraries to read.
cli-records-with-libraries = --records cites only the records on stdin; leave out the library options.
cli-search-words-needed = give some words to search for: an author, title words, a year or a key.
cli-search-words-too-long = the search words are too long; use fewer.
cli-id-not-found = no open library holds the reference that --id names.
cli-attachment-not-found = no open library holds that attachment, or its reference changed; run ibis attachments again for a new id.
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
cli-locator-unreadable = --locator '{ $locator }' isn’t a locator Ibis reads; write it like "p. 12", "ch. 3" or "12-14".
cli-method-unknown = there is no method '{ $method }'; choose one of: { $names }
cli-style-unknown = there is no style '{ $style }'; list the styles with: ibis styles
cli-verify-not-text = '{ $path }' isn’t a text file; to check a Word or OpenDocument manuscript, use: ibis check { $path }
cli-style-unknown-close = there is no style '{ $style }'; did you mean { $choices }? See more with: ibis styles { $style }
cli-locale-unknown = there is no locale '{ $locale }'; list them with: ibis styles --locales
cli-params-help = --params must be the JSON parameters of { $method }; see: ibis schema { $method }
cli-source-findings = note: a library has warnings or couldn’t refresh; see: ibis libraries{ $libraries }{ $json }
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
cli-file-name-invalid = can’t open { $path }: its name isn’t valid text; rename it.
-cli-name-library = name one with --file PATH, --zotero or --zotero-group ID
cli-app-settings-timeout = the Ibis app’s settings couldn’t be read in time; try again, or { -cli-name-library }.
cli-chosen-library-unopened = can’t open the library chosen in { $app }: { $reason } Choose it again there, or { -cli-name-library }.
cli-chosen-library-saved = the library chosen in { $app } needs attention, so this answer may be out of date. { $reason }
cli-app-settings-missing = no library is named and the Ibis app has no settings here; { -cli-name-library }.
cli-app-formats-unreadable = can’t read the formats chosen in { $app }: { $reason }. Open { $app } to repair its settings.
cli-app-libraries-unreadable = can’t read the libraries chosen in { $app }: { $reason }. { $fix }, or { -cli-name-library }.
cli-app-library-unchosen = no library is chosen in { $app } yet; choose one there, or { -cli-name-library }.
cli-app-library-relative = the library chosen in { $app } isn’t a full path; choose it again there, or { -cli-name-library }.
cli-app-settings-changed = its settings changed while saving; try again
cli-app-settings-permission = this program isn’t allowed to read its settings file; allow it to, or run it outside the sandbox
cli-app-settings-file-missing = its settings file is missing
cli-app-settings-unreadable = its settings file couldn’t be read
cli-app-settings-invalid = its settings file isn’t valid
cli-app-settings-backup-unused = { $reason }, and Ibis doesn’t use its backup here
cli-app-settings-update = Update this ibis command to match { $app }
cli-app-settings-repair = Open { $app } to repair its settings
cli-app-settings-zotero-invalid = its settings file isn’t valid (Zotero library entry { $position })
cli-app-settings-newer = its settings were written by a newer version of Ibis (format { $version })
cli-settings-no-folder = this computer has no folder for app settings (HOME or APPDATA isn’t set).
cli-settings-action-needed = choose export or import; see: ibis settings --help
cli-settings-backup-needed = name the backup file to restore.
cli-settings-folder-timeout = the settings folder didn’t respond in time; try again.
cli-settings-exported = Backed up { $app }’s settings to { $name }.
    Paste approvals and window places stay on this computer.
settings-backup-no-settings = there are no settings on this computer yet; open Ibis and choose some first.
settings-backup-current-newer = { $reason }; update Ibis before trying again.
settings-backup-current-repair = { $reason }; Open Ibis to repair them.
settings-backup-exists = that file exists already; choose another name, or add --force to replace it.
settings-backup-not-saved = the backup couldn’t be written there.
settings-backup-not-downloaded = the backup isn’t downloaded to this computer yet; open it in { $platform ->
        [macos] Finder
        [windows] File Explorer
       *[other] Files
    } so it downloads, then try again.
settings-backup-no-file = there is no backup file at that path.
settings-backup-unreadable = the backup file couldn’t be read.
settings-backup-not-a-backup = that file isn’t an Ibis settings backup.
settings-backup-settings-file = that is an Ibis settings file, not a backup; make a backup with: ibis settings export FILE
settings-backup-invalid = the backup isn’t valid: { $reason }.
settings-backup-changed = the settings changed while restoring; nothing was restored. Try again.
settings-backup-newer = the backup was made by a newer version of Ibis; update Ibis to restore it.
settings-backup-zotero-entry = the backup isn’t valid: its Zotero library entry { $position } is wrong.
settings-backup-settings-invalid = the settings in the backup aren’t valid.
settings-backup-unchanged = Nothing was changed.
settings-error-changed = settings.json changed while saving; try again
settings-error-busy = settings are being saved by another Ibis
settings-error-busy-retry = settings are being saved by another Ibis; wait for it to finish, then try again
settings-error-unreadable = settings.json couldn’t be read
settings-error-invalid = settings.json isn’t valid
settings-error-zotero-entry = settings.json has an invalid Zotero library entry
settings-error-zotero-entry-at = settings.json isn’t valid: Zotero library entry { $position } must be "user" or { "{" }"group": <non-negative integer ID>{ "}" }
settings-error-newer = settings.json was written by a newer version of Ibis
settings-error-backup-newer = settings.json.bak was written by a newer version of Ibis
settings-error-backup-invalid = settings.json.bak isn’t valid
settings-error-backup-unreadable = settings.json.bak couldn’t be read
cli-settings-backup-made = a backup made on { $system } by Ibis { $version }
cli-settings-unchanged = { $app } already has the settings in { $backup }. Nothing changed.
cli-settings-would-restore = Restoring { $backup } would change { $app }’s settings:
cli-settings-restored = Restored { $backup } into { $app }:
cli-settings-library-not-found = Note: the backup’s bibliography file isn’t on this computer. It is kept, and Ibis finds it once the file is there.
cli-settings-shortcut-kept = Note: the backup has no opening shortcut for this system, so this computer’s is kept.
cli-settings-repairs-settings = Note: the settings file on this computer is damaged or missing. Restoring writes it again, and keeps any damaged file beside it.
cli-settings-dry-run = Nothing changed. Run it again without --dry-run to restore.
cli-settings-replaced-backup = The replaced settings are kept as settings.json.bak.
cli-settings-restored-next = Paste approvals and window places stay as they were.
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
cli-share-not-in-list = the reading list leaves out what its style can’t write: { $keys }
cli-share-not-in-bibtex = References.bib leaves out what has no usable citation key: { $keys }
cli-share-not-in-ris = RIS couldn’t safely export these entries: { $keys }
cli-share-not-in-set = The reference set omits these entries: { $keys }
cli-share-not-in-csv = The CSV leaves out these entries, which need a type and a title: { $keys }
cli-share-without-pdf = no attached file inside its library could be added for: { $keys }
cli-share-files-left-out = some attached files were left out (missing, outside the library’s folders, or not on this computer) for: { $keys }
cli-export-bib-written =
    { $count ->
        [one] Wrote 1 entry to { $path }.
       *[other] Wrote { $count } entries to { $path }.
    }
cli-export-bib-unchanged = { $path } is already up to date.
cli-export-bib-left-out = left out, with no usable citation key or a key another reference has: { $keys }
cli-outline-none = This reference has no attachments.
cli-highlights-none = This reference has no highlights or notes.
cli-highlights-more = Showing { $shown } of { $total }. Run again with --from { $next } for more.
cli-outline-pages = text, { $count } pages
cli-outline-printed-pages = text, { $count } pages with printed page numbers
cli-outline-text = text, pages not known
cli-outline-not-indexed = no text: Zotero hasn’t indexed it
cli-outline-no-file = no text: a link, with no file
cli-outline-too-large = no text: larger than Ibis reads
cli-outline-not-yet = no text: Ibis can’t read this file yet
cli-outline-missing = no text: no file where the library says
cli-outline-not-local = no text: not a plain file on this computer, such as a link or an online-only file
cli-outline-cloud-only = no text: the file is kept online only; download it to this computer, then try again
cli-outline-not-downloaded = no text: Zotero hasn’t downloaded this file; open it in Zotero once, then try again
cli-outline-not-pdf = no text: the file isn’t a PDF
cli-outline-damaged = no text: the PDF is damaged
cli-outline-locked = no text: the PDF needs a password to open
cli-outline-timed-out = no text: reading the PDF reached its time limit
cli-outline-outside-library = no text: the file is outside the library’s folders; Settings › Libraries can allow it
cli-read-page = [file page { $page }]
cli-read-printed-page = [file page { $page }, printed page { $label }]
cli-read-more = More text: { $command }
cli-find-in-none = No passage holds those words.
cli-find-in-more = The first { $count } passages; add words to narrow it.
quote-found-printed-page = Found on PDF page { $page }, printed page { $label }.
quote-found-unknown-page = Found on PDF page { $page }. Check the printed page before citing.
quote-found-supplied-page = Found on PDF page { $page }. Printed page unknown. Citing page { $label } as supplied.
quote-found-across-pages = Found across PDF pages { $page } and { $next }, printed pages { $label }.
cli-entry-no-original = This reference has no original BibTeX entry here: only a .bib library keeps one, and Zotero, CSL-JSON, RIS and CSV libraries don’t. To write an entry from its fields, run ibis cite KEY --format bibtex, or export it from your reference manager in your project’s dialect, keeping its key.
cli-entry-changed = The library file changed or couldn’t be read. Reload it and try again.
cli-entry-repeated = The library file repeats this key, so Ibis can’t tell which entry to give.
cli-entry-dependency = This entry relies on a crossref, xdata or @string that can’t come with it. Export it from your reference manager, keeping its key.
cli-library-refresh-failed = note: this library couldn’t be refreshed; showing the last successful read
cli-library-not-watched = note: changes aren’t picked up automatically
cli-warning-unknown-field = an unrecognized field was skipped; Ibis kept the reference
cli-warning-unknown-type = the entry’s type isn’t supported; Ibis skips this entry
cli-warning-duplicate-key = more than one entry uses this key or id; Ibis skips them all
cli-warning-syntax-entry = this entry couldn’t be read; Ibis skips it
cli-warning-entry-too-large = the entry is too large to read; Ibis skips it
cli-warning-library-incomplete = Ibis couldn’t read the library in full; some references may be missing
cli-warning-attachment-skipped = an attachment link isn’t valid; Ibis leaves it out
cli-warning-syntax = an entry couldn’t be read, so Ibis skips it
cli-warning-field = a field couldn’t be fully converted; check this entry
cli-warning-work-limit = the library is too large to read in full
cli-warning-invalid-attachment = an attachment link isn’t valid
cli-warning-pdfs-not-kept = the folder has PDFs Ibis hasn’t kept yet; run ibis sources keep --file FOLDER
cli-warning-cloud-directory = the library is in a cloud-synced folder, so changes can be late
cli-warning-keys-unavailable = Better BibTeX keys couldn’t be read, so items without a Citation Key field in Zotero have none
cli-warning-unknown = something in the library needs checking
cli-output-disk-full = the output couldn’t be written because the disk is full; free some space and try again.
cli-output-unwritten = the output couldn’t be written; check where it is sent and try again.
cli-file-busy = it is being written or can’t be read right now; try again in a moment.
cli-file-too-large = it is larger than Ibis reads, or too many files are open at once; split the library or open fewer files.
cli-file-missing = there is no file at that path; check the spelling or give the full path.
cli-file-is-folder = it is a folder; give the library file inside it.
cli-file-permission = this program isn’t allowed to read it; check its permissions, or run it outside the sandbox.
cli-zotero-unavailable = no local Zotero library was found or it couldn’t be read; check that Zotero is installed and has been opened once, or use --file.
cli-zotero-damaged = its data couldn’t be understood; open Zotero once so it can repair its database.
cli-zotero-newer = a newer version of Zotero wrote it; update Ibis.
cli-zotero-too-large = it is larger than Ibis reads at once.
cli-key-empty = a citation key can’t be empty.
cli-search-partial = No reference matches every word. Closest matches:
    { $rows }
cli-styles-showing = Showing { $shown } of { $total } styles; narrow it with: ibis styles WORDS
cli-project-unreadable = Couldn’t read { $name }: { $reason }.
cli-project-appended = Added { $count } entries to { $name }. Undo token: { $undo }
cli-project-undone = Restored { $name } to its state before the append.
cli-project-damaged = Couldn’t read all of { $name }: check line { $lines }.
cli-warning-text-kept = { $subject } couldn’t be fully converted; Ibis uses the text as written
cli-warning-date = { $subject } couldn’t be fully converted; Ibis kept the reference; check the date before citing
cli-warning-link = { $subject } is private or isn’t a web address; Ibis leaves it out
cli-warning-names = { $subject } couldn’t be fully read; Ibis uses the names it could read
cli-warning-fields-kept = { $subject } couldn’t be fully converted; Ibis kept the reference with the fields it could read
cli-warning-syntax-field = { $subject } couldn’t be read; Ibis skips this entry
cli-warning-duplicate-key-named = more than one entry uses '{ $key }' as its key or id, so Ibis skips them all
cli-search-stale-at = note: { $name } couldn’t be refreshed; showing results from { $time }
cli-search-stale = note: { $name } couldn’t be refreshed; showing the last successful read
cli-file-unopened = can’t open { $path }: { $reason }
cli-zotero-unreadable-profiles = can’t read the Zotero library: { $reason } Profiles: { $profiles }.
cli-zotero-unreadable = can’t read the Zotero library: { $reason }
cli-key-duplicate = the citation key '{ $key }' is used by more than one entry{ $at }, so Ibis skips them all; give each entry its own key.
cli-key-damaged = the entry '{ $key }'{ $at } couldn’t be read, so Ibis skips it{ $reason }; fix it in your library.
cli-key-library-incomplete = can’t find '{ $key }': { $reason }
cli-key-ambiguous = several references use the citation key '{ $key }'; give each one its own key in your library.
cli-key-ambiguous-libraries = different references use the citation key '{ $key }' in these libraries: { $libraries }. Open only the one to cite from.
cli-key-without-library = can’t look up '{ $key }': no library is open; add --file <library> or --zotero.
cli-key-not-found-search = no reference has the citation key '{ $key }'; find the right key with: ibis search <words>
cli-key-too-long = the citation key '{ $key }…' is too long.
cli-project-unavailable = the file isn’t there or isn’t on this computer yet
cli-project-not-file = it isn’t a file
cli-project-too-large = the file is larger than 64 MiB
cli-project-not-utf8 = the file isn’t UTF-8 text
cli-project-changing = the file is still changing
cli-project-not-bibtex = a bibliography must be a BibTeX or BibLaTeX file
cli-project-fields-differ = this entry and the library differ
cli-project-case-differs = a key differs only by letter case
cli-project-alias = it is another entry’s alias
cli-project-helper = it belongs to an @xdata entry, which can’t be cited
cli-project-commented = it is inside @comment, which some tools still read
cli-project-key-doubt = Key may name another reference (line { $line }): { $reason }
cli-destination-paste = note: Ibis pastes into { $name }.
cli-destination-unsupported = note: Ibis copies here, because it can’t paste on this system yet.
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
cli-check-markers-pandoc = Read Pandoc citation markers such as [@key, p. 12].
cli-check-markers-latex = Read LaTeX citation commands such as \cite.
cli-check-markers-typst = Read Typst citation markers such as @key.
cli-check-incomplete = Part of the manuscript wasn’t read, so this check doesn’t pass.
cli-check-document-unreadable = Couldn’t read the manuscript: { $reason }.
cli-check-set-unreadable = Couldn’t read the reference set: { $reason }.
cli-check-file-missing = nothing is at that path
cli-check-file-not-local = it isn’t a plain file on this computer
cli-check-file-timed-out = reading it took too long
cli-check-file-unsupported = Ibis reads Markdown, Quarto, R Markdown, LaTeX, Typst, Word and OpenDocument manuscripts, and CSL-JSON reference sets
cli-check-file-too-large = the file is too large to read
cli-check-file-not-text = the file isn’t UTF-8 text
cli-check-file-damaged = the file isn’t valid of its kind
cli-check-file-unavailable = the document reader couldn’t start
cli-check-unclosed = A citation opens here and never closes; the rest of its paragraph wasn’t read
cli-check-without-key = A citation part has no key
cli-check-two-keys = Two keys with no ; between them
cli-check-locator = The braces hold something that isn’t a locator
cli-check-scan = The Zotero Scan marker has an invalid item identifier or affix
cli-check-too-long = Reading stopped here: the text is too large or too tangled to read whole
cli-check-missing = No open library has this key
cli-authorities-cases = Cases
cli-authorities-statutes = Statutes
cli-authorities-other = Other Authorities
cli-authorities-rules = Rules
cli-authorities-treatises = Treatises
cli-authorities-regulations = Regulations
cli-authorities-constitution = Constitutional Provisions
cli-authorities-passim = passim
cli-authorities-none = No authorities found.
cli-authorities-untraced = Line { $line }: { $text } names no single earlier authority; add it to the table by hand.
cli-authorities-untraced-paragraph = Paragraph { $line }: { $text } names no single earlier authority; it is left unmarked, so add it to the table by hand.
cli-authorities-marked = Wrote the copy with { $marks } table of authorities entries, as Word's Mark Citation writes them.
cli-authorities-marked-table = The table is where the brief reads [table of authorities]. In Word, select all and press F9 for page numbers.
cli-authorities-marked-insert = In Word, put the cursor where the table goes and choose References > Insert Table of Authorities.
cli-authorities-not-word = No copy written: table of authorities fields are Word's, so the brief and the copy must be .docx files.
cli-authorities-already-marked = No copy written: this brief already has table of authorities entries. Update its table in Word instead.
cli-authorities-nothing-to-mark = No copy written: no authority was found to mark.
cli-authorities-unreadable = No copy written: the brief couldn’t be read again as Word wrote it.
cli-authorities-same-file = No copy written: the copy must be a new file, not the brief itself.
cli-authorities-output-exists = No copy written: a file is already there. Choose a new name.
cli-authorities-output-unwritable = No copy written: that folder can’t be written.
cli-trials-none = No trial registration numbers found.
cli-trials-line = line { $places }
cli-trials-lines = lines { $places }
cli-trials-paragraph = paragraph { $places }
cli-trials-paragraphs = paragraphs { $places }
cli-trials-wrong-length = this registry's numbers have { $digits } digits; check it against the registry
cli-check-near = Did you mean { $keys }?
cli-check-candidate = Perhaps: { $work }
cli-check-add = To add { $source } under the cited key: ibis bib add REFS.bib { $key }={ $source }
cli-check-ambiguous = Several references answer to this key
cli-check-duplicate = Its library holds this key twice, so Ibis uses neither
cli-check-damaged = Its library entry couldn’t be read
cli-check-cut-short = A library was too large to read whole, so the key may be there
cli-check-invalid = Not a key Ibis can look up
cli-check-not-in-set = The reference set has no record for this key
cli-check-changed = The record changed since the reference set was written
cli-check-twice-in-set = The reference set holds this key twice
cli-check-uncompared = The record couldn’t be compared with the reference set
cli-check-renamed = An old key: the library now calls this reference { $current }
cli-set-saved = Saved to the reference set: { $key }.
cli-set-forgotten = Removed { $key } from the reference set.
cli-set-key-changed = The set’s key { $key } needs review. Forget it before saving the reference again.
cli-set-offer-mint = Add { $key } to this set with ibis reference-set SET_FILE --mint { $key }.
cli-set-offer-mint-item = A cited reference needs a project key. Its reference is { $item }. Pass the item ID from search --json to ibis reference-set SET_FILE --id ID_JSON.
cli-set-offer-forget = Forget { $key } with ibis reference-set SET_FILE --forget { $key }.
cli-check-cites-everything = \nocite{"{"}*{"}"} cites the whole bibliography; only the keys cited by name were checked.
cli-check-quote-not-found = The quotation isn’t in the cited reference’s text
cli-check-quote-on-other-page = The quotation isn’t on the cited page; it is on { $pages }
cli-check-quote-page-unknown = The quotation is in the reference, but its printed pages are unknown, so the cited page wasn’t checked
cli-check-quote-unchecked = The cited reference has no attachment whose text could be read
cli-check-quote-without-locator = The quotation is cited without a page or other locator
cli-citation-language = note: written in { $language }.
cli-library-stale-note = (last successful read; refresh failed)
cli-library-watch-note = (changes aren’t picked up automatically)
cli-greeting = Ibis { $version } finds references and cites them anywhere.

    Try it:
      ibis search lantern --file refs.bib       find a reference
      ibis cite vale2024lanterns --file refs.bib --style apa
                                                make a citation
      ibis doctor --file refs.bib               check a library

    With the Ibis app installed you can leave out --file.
    Add --json to any command for scripts and agents. All commands: ibis --help

# Settings and ibis agents share these app connections.
settings-ai-apps = AI Apps
ai-apps-group = Apps on this computer
ai-apps-command-line = Command line
ai-apps-description = Connect Ibis to the AI apps on this computer.
ai-apps-words = agents MCP Claude Codex Cursor VS Code Copilot Gemini Windsurf LM Studio ChatGPT AI apps connect disconnect remove manual setup
command-words = command line terminal shell PATH agents MCP
ai-apps-checking = Checking AI apps…
ai-apps-empty = No supported AI apps found on this computer.
ai-apps-refresh = Refresh
ai-apps-not-connected = Not connected
ai-apps-connected = Connected. Start a new session in the app to use Ibis.
ai-apps-stale = The ibis command has moved or is missing.
ai-apps-different = This app has a different Ibis connection. Review the replacement below. Ibis saves a backup when you replace it.
ai-apps-plugin = Connected through the Ibis plugin.
ai-apps-connect = Connect
ai-apps-disconnect = Disconnect
ai-apps-repair = Repair
ai-apps-replace = Replace Connection
ai-apps-command-needed = Install Ibis in a permanent location and reopen it to connect this app.
ai-apps-claude-connected = Connected. Ibis couldn’t find the Claude Code executable to remove this connection.
ai-apps-claude-command-missing = Ibis couldn’t find the Claude Code executable. Install Claude Code and refresh to manage this connection.
ai-apps-claude-replace = Claude Code has a different Ibis connection. Review the replacement below.
ai-apps-changed = The app’s settings changed. Review the updated connection and try again.
ai-apps-action-unavailable = This action is no longer available for the connection.
ai-apps-connected-outcome = Ibis is connected to { $app }.
ai-apps-connected-unrecorded = Ibis is connected to { $app }, but couldn’t record this in its own settings, so it can’t show who allowed the connection. Disconnect and connect again to record it.
ai-apps-permissions-off = { $app } is still connected, but Ibis couldn’t restore its permissions here, so they are off. Turn them on again below.
ai-apps-unrecorded =Ibis couldn’t update its own settings, so { $app } was left connected. Check that Ibis’s settings folder can be written, then try again.
ai-apps-removed-outcome = Removed the Ibis connection from { $app }.
ai-apps-copy = Copy Manual Setup
ai-apps-manual-setup = Manual setup
ai-apps-setup-description = Paste the Ibis server entry into another MCP app’s settings.
ai-apps-setup-unavailable = Install Ibis in a permanent location and reopen it to copy setup.
ai-apps-copied = Setup copied.
ai-apps-copy-failed = Couldn’t copy setup. Try again.
ai-apps-read-failed = Couldn’t check AI app connections. Refresh to try again.
ai-apps-change-failed = Couldn’t confirm the connection change.
ai-apps-failed = Couldn’t change the AI app connection. Check the app’s settings and folder permissions, then try again.
ai-apps-failed-detail = Couldn’t change the AI app connection. { $detail }
ai-apps-previous-restored = Couldn’t replace the Ibis connection in { $app }, so Ibis put the previous one back. { $detail }
ai-apps-previous-lost = Couldn’t replace the Ibis connection in { $app }, and Ibis couldn’t put the previous one back. A copy is saved in { $copy }. To add it back, run { $command } in a terminal. { $detail }
# Short reasons inside a connection failure. They never quote a file.
ai-apps-cause-permission = permission denied
ai-apps-cause-read-only = the file is read-only
ai-apps-cause-read-only-disk = the disk is read-only
ai-apps-cause-in-use = another program is using it
ai-apps-cause-full = the disk is full
ai-apps-cause-unsafe-disk = this disk can’t save it safely
ai-apps-cause-system = system error { $code }
ai-apps-kept = Other servers and settings are kept. A backup is kept beside each changed file, the same as ibis agents in a terminal.
app-failure-agent-apps = { ai-apps-failed }
app-failure-connect-agent-app = { ai-apps-failed }
app-failure-disconnect-agent-app = { ai-apps-failed }

# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-panel = Ibis, citation picker
picker-native-open = Open Ibis
picker-native-reset-position = Reset Picker Position
picker-native-quit = Quit Ibis
picker-native-allow-paste = Allow Paste…
picker-native-use-references = Use References
picker-native-check-document = Check { $name }…
picker-native-bibliography-copied = Bibliography copied.
picker-native-bibliography-saved = Bibliography saved.
picker-native-paste-copy-mode = Ibis copies citations. Press ⌘V to paste.
picker-native-open-library = Open Library
picker-native-shortcut-unavailable = The Ibis shortcut is unavailable.
picker-native-shortcut-not-saved = Ibis couldn’t confirm that the shortcut was saved.
picker-native-start-over = Start Over
picker-native-resumed-now = Where you left off, just now
picker-native-resumed-minutes =
    { $count ->
        [one] Where you left off, 1 minute ago
       *[other] Where you left off, { $count } minutes ago
    }
picker-native-format = Format
picker-native-cite-highlight = Cite This Page
# The suggestion row's action when references are selected in Zotero.
picker-native-cite-selection = Cite Selection
# The suggestion row's title when several references are selected in Zotero.
picker-suggestion-zotero-selection =
    { $count ->
        [one] 1 reference selected in Zotero
       *[other] { $count } references selected in Zotero
    }
picker-native-format-value = Format, { $format }
picker-native-search-hint = Search by anything in your library.
picker-type-for-actions = Type > for actions
picker-native-resumed-other-app = Your draft is open in a different app.
picker-chosen-references = Chosen references
picker-chosen-count = { $count } chosen
picker-keyboard-help = Keyboard Shortcuts
picker-key-move = Move Highlight
picker-key-run-action = Run Action
picker-key-next-control = Add pending references, otherwise move to the next control
picker-key-previous-control = Previous Control
picker-key-close = Close or Clear
picker-key-remove-last = Remove Last Reference
picker-key-deliver-by-number = Deliver by Number
picker-key-move-token = Move Between Tokens
picker-reopen-last = Change Last Citation
picker-row-menu = Reference Actions
picker-row-files = Files
picker-peek-named = Peek at { $name }
picker-format-current = Current format
picker-row-copy-doi = Copy DOI
picker-row-drag-file = Drag File
picker-row-copy-bibtex = Copy BibTeX
picker-row-copy-link = Copy Link
picker-row-copy-ris = Copy RIS
picker-row-copy-csl-json = Copy CSL-JSON
picker-row-open-link = Open Link
picker-row-open-pdf = Open PDF
picker-row-open-pdf-in-zotero = Open PDF in Zotero
picker-row-reveal-pdf = Show PDF in Finder
picker-row-reveal-pdf-windows = Show PDF in File Explorer
picker-row-reveal-pdf-linux = Show PDF in Folder
picker-row-copy-pdf-path = Copy PDF Path
picker-row-save-pdf-copy = Save PDF As…
picker-row-pdf-copy-saved = Saved a copy of the PDF.
picker-row-show-in-bibdesk = Show in BibDesk
picker-row-quick-look-pdf = Quick Look PDF
picker-row-no-local-pdf = This reference has no local PDF to preview.
picker-row-no-local-pdf-open = This reference has no local PDF to open.
picker-deliver-entry = Deliver Bibliography Entry
picker-tray-recent-citations = Recent Citations
picker-tray-recent-bibliography = Copy Bibliography Entry · { $citation }
picker-tray-last-ai-request = Last AI request { $time }
picker-command-palette = PowerToys Command Palette
picker-command-palette-help = Choose which libraries Command Palette can search on this PC. Results show titles, authors and years.
picker-desktop-search-library = Show references from { $name } in desktop search
picker-spotlight-library = Show references in Spotlight
picker-spotlight-named-library = Show { $name } in Spotlight
picker-spotlight-explanation = Spotlight can find these titles outside Ibis on this Mac.
picker-larger-picker = Larger Picker
picker-sort = Sort Results
# Each sort as a command, in Commands, menus and Settings > Shortcuts alike.
picker-sort-by-relevance = Sort by Relevance
picker-sort-by-year = Sort by Year
picker-sort-by-date-added = Sort by Date Added
# The heading over a result list sorted another way than by relevance.
picker-sorted-by = Sorted by { $order }
picker-sort-relevance = Relevance
picker-sort-year = Year
picker-sort-date-added = Date Added
picker-remove-filter = Remove { $filter }
picker-copy-instead = Copy instead
picker-copy-entry = Copy Bibliography Entry
picker-preview-note = Note
picker-native-choose-title = Choose a library
picker-native-sample-intro = Try one citation here before choosing a library.
picker-sample-card-title = Try Ibis with sample references
picker-sample-card-line = Type shannon, then press Enter.
picker-sample-card-line-mac = Type shannon, then press Return.
picker-use-own-library = Use Your Own Library…
picker-native-practice-confirm = Practice Citation
picker-native-practice-result = Your practice citation
picker-native-login-offer = Open Ibis at login?
picker-native-login-offer-turn-on = Turn On
picker-native-login-offer-not-now = Not Now
picker-native-notice-restart = An Ibis update is ready.
picker-native-notice-restart-action = Restart to Update
picker-native-notice-crash = Ibis quit unexpectedly last time.
picker-native-notice-crash-action = Copy Report
picker-native-notice-dismiss = Dismiss Notice
picker-native-focus-footer = Focus Picker Footer
local-library = Ibis Library
local-start = Open Ibis to add your first reference.
local-key = Citation key
local-venue = Publication
local-merge = Merge References
local-keep = Keep this reference and redirect citations to it
local-preview = Preview Changes
local-origin = Source
local-disconnected = Source disconnected. Reconnect it to refresh these references.
picker-native-choose-hint = Add references in Ibis or connect a source.
picker-native-choose-to-search = Choose a library to search
picker-native-use-previous-zotero = Use Zotero from Previous Nightly
picker-native-previous-zotero-unreadable = Ibis couldn’t read the library settings from the previous Nightly. Choose a library to search.
picker-native-settings-read-failed = Ibis couldn’t read your settings.
picker-native-settings-replace-library = Replace Library…
picker-native-settings-paste-ready = Allowed
picker-native-settings-paste-access-needed = Not allowed · Ibis copies instead
picker-native-library-loading = Opening { $name }…
picker-native-library-loading-hint = A large library can take a minute to open the first time.
picker-native-library-missing = Can’t find { $name }
picker-native-library-missing-hint = It may have moved or been renamed.
picker-library-gone = The library file moved or was deleted. You can still cite its references.
picker-zotero-closed = Zotero closed, so Ibis shows your references from when it was open.
picker-native-library-unreadable = Can’t read { $name }
picker-native-locate-file = Find File…
# $reason is a complete explanation without its final period.
picker-native-library-unreadable-detail = { $reason }.
picker-native-library-unreadable-hint = Choose another library file or connect Zotero.
picker-native-zotero-sharing-off = In Zotero, open Settings › Advanced and turn on “Allow other applications on this computer to communicate with Zotero”. Ibis tries again each time it opens.
picker-native-select-reference = Select a reference first.
picker-native-no-citation = Select a reference to cite.
picker-native-order-unavailable = Keeping your order requires two added references and a citation style.
picker-native-nothing-to-undo = There’s nothing to undo.
picker-native-nothing-to-redo = There’s nothing to redo.
picker-native-no-draft = There’s no resumed citation.
picker-native-no-missing-file = There’s no missing library file to find.
picker-native-text-limit = The picker is at its text size limit.
picker-native-no-notice = There’s no notice to act on.
picker-native-no-search = The search is already clear.
picker-native-citation-unavailable = Ibis couldn’t prepare this citation. Check the selected references and format.
picker-native-find-library = Find { $name }…
picker-native-zotero = Zotero
picker-native-zotero-web = zotero.org
settings-zotero-web-my-library = My Library
settings-zotero-web = zotero.org
settings-zotero-web-line = Use your zotero.org libraries without the Zotero app. Ibis reads them with your key and keeps a copy on this computer for offline use. Read-only.
settings-zotero-web-key = API key
settings-zotero-web-key-line = Ibis keeps the key in this computer's password store, never in its settings file. A read-only key is enough.
settings-zotero-web-key-saved = Saved on this computer
settings-zotero-web-key-none = Not added
account-identity = { $name } · Key ID { $id }
account-uploads = Upload accounts
account-zenodo = Zenodo (Production)
account-zenodo-sandbox = Zenodo Sandbox
account-gist = GitHub Gist
account-manage = Manage tokens
account-sandbox-help = Use a sandbox token with only the deposit:write scope. Production tokens stay separate.
account-gist-help = Use a GitHub token with only the gist scope. Anyone with a secret Gist’s link can read it.
settings-zotero-web-key-placeholder = Paste your key
settings-zotero-web-key-add = Add key
settings-zotero-web-key-replace = Replace key
settings-zotero-web-get-key = Make a key at zotero.org
settings-zotero-web-get-key-button = Open zotero.org
settings-zotero-web-forget = Remove key
settings-zotero-web-forget-line = Removes the key from this computer. Your libraries on zotero.org stay as they are.
settings-zotero-web-forget-button = Remove
settings-zotero-web-libraries = Libraries
settings-zotero-web-libraries-line = Turn on the libraries to search and cite. The first one replaces the library you use now, with Undo.
settings-zotero-web-unreachable = Couldn’t list your libraries
settings-zotero-web-sync = Last sync
settings-zotero-web-sync-line = Ibis asks zotero.org for changes every few minutes and fetches only what changed. Edit your references in Zotero or on zotero.org.
settings-zotero-web-sync-button = Sync now
settings-zotero-web-syncing = Syncing with zotero.org…
settings-zotero-web-never = Not synced yet
settings-zotero-web-row-line = Use your library on zotero.org, without the Zotero app.
settings-zotero-web-set-up = Set Up…
settings-zotero-web-welcome = Use zotero.org…
settings-zotero-web-welcome-line = Your Zotero library online, without the Zotero app
choice-use-zotero-web = Use zotero.org…
picker-native-untitled = Untitled
picker-native-cited = In citation
picker-native-journal-article = Journal article
picker-native-other-reference = Reference
picker-native-author-others = { $author } { row-et-al }
picker-token-two-authors = { $first } & { $last }
picker-native-unmatched-segment = Choose a reference for “{ $query }”.
picker-native-token = Citation: { $citation }
picker-native-locator-type = Locator type
picker-native-edit-page = Edit Page or Locator
picker-native-return = Return
picker-native-open-source = Open Source
picker-native-text-larger = Larger Text
picker-native-text-smaller = Smaller Text
picker-native-text-reset = Default Text Size
picker-native-density = Row density
# macOS and Windows: search the library for text recognized on screen.
picker-native-search-from-screen = Search from Screen
picker-native-snip-no-text = No text found in that area.
# Linux: GNOME's screenshot tool is not offered to Ibis.
picker-native-screen-capture-unavailable = This desktop didn’t let Ibis take a screenshot. Copy the text instead and paste it into Search.
# Linux: Ibis reads screen text with Tesseract, an open-source text reader.
picker-native-screen-reader-missing = To read text on the screen, install Tesseract (the tesseract-ocr package), then try again.
# Shown over the screenshot while the person picks the text to read.
picker-native-screen-area = Drag over the text to read. Press Escape to cancel.
# Windows: the snipping overlay would not open.
picker-native-ocr-identity = Windows needs the packaged version of Ibis to read images. Type your search instead.
picker-native-ocr-language = Install text recognition for your language in Windows Settings, or type your search.
picker-native-ocr-unavailable = Windows couldn’t read this image. Type your search instead.
picker-native-suggest-clipboard = Find a reference from the clipboard
picker-native-snip-unavailable = Windows couldn’t open its snipping tool. Copy a screenshot with Print Screen, then choose Use Copied Screenshot.
picker-native-screen-recording-required = To draw a box, allow Screen Recording for Ibis in System Settings. You can also copy a screenshot with Control-Shift-Command-4, then choose Search from Screen again and select Use Copied Screenshot.
picker-allow-screen-recording = Open Screen Recording Settings
picker-use-copied-screenshot = Use Copied Screenshot
# macOS: Screen Recording was just allowed; the system applies it only after Ibis restarts.
picker-native-screen-recording-restart = Once Ibis is on in Screen Recording, restart Ibis so macOS lets it see the screen.
picker-native-restart-ibis = Restart Ibis
# macOS: open Privacy & Security → Automation so Ibis may control Word.
picker-allow-automation = Open Automation Settings
# macOS: open Privacy & Security → Files and Folders so Ibis may read the library.
picker-allow-file-access = Open Files and Folders Settings
picker-word-automation-denied = In Privacy & Security → Automation, turn on Microsoft Word under Ibis. You can also reopen the picker and choose Copy for fixed text.
picker-settings-unreadable = Ibis couldn’t read its settings file
picker-settings-unreadable-hint = Open Settings to see what’s wrong or reset them. Your library is unchanged.
picker-native-copied-screenshot = From your copied screenshot.
picker-native-reading-screen-text = Reading…
picker-allow-paste = Turn On Pasting…
picker-native-secure-input-shortcut = Secure Keyboard Entry is on. The shortcut may be unavailable.
picker-native-access-title = Allow { $app } to paste
picker-native-access-why = { $app } needs Accessibility access to press ⌘V in the app you came from. It never reads what you type.
picker-native-access-turn-on = Turn on { $app } in the list
picker-native-access-drag = Not there? Drag this icon in.
picker-native-move-earlier = Move Earlier
picker-native-repeat-reference = Cite This Reference Again
picker-reference-already-added = This work is already in the citation. Choose { picker-native-repeat-reference } to add it again.
picker-native-move-later = Move Later
picker-native-reference-count = { $count } chosen
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = “{ $text }” before
picker-native-read-more =
    { $count ->
        [one] then 1 more reference
       *[other] then { $count } more references
    }
picker-native-engine-disconnected = The Ibis engine stopped. Try again.
picker-native-engine-invalid = The Ibis engine sent an invalid response.
picker-native-editor-delivery-unconfirmed = Ibis couldn’t confirm that the editor received the citation.
picker-native-engine-peer = Ibis couldn’t verify its local engine.
picker-native-engine-newer = A newer Ibis is running. Quit this Ibis and open the newer one.
picker-native-engine-launch = Ibis couldn’t start its local engine.
picker-native-engine-busy = Another Ibis delivery is in progress.
picker-native-engine-changed = The citation changed. Review it before trying again.
picker-native-request-failed = Ibis couldn’t finish this request. Try again.
picker-native-before-example = see
picker-native-after-example = emphasis added
picker-native-form-narrative = Name in the text
picker-native-copy-citation = Copy Citation
picker-native-copy-key = Copy Citation Key
picker-native-window-document = This Document
picker-native-window-document-empty = Drop a document here to check its citations and export what it cites.
picker-native-window-cited = Cited
picker-native-window-cited-empty = Citations you make show here, by document and app.
picker-native-window-inbox = Inbox
picker-native-window-inbox-empty = Review added references in Ibis Settings on Mac.
picker-native-window-share = Share
picker-native-window-share-empty = Build a pack of references, a .bib file and PDFs to share.
picker-native-copy-references = Copy References
picker-native-paste-reference-list = Paste Reference List
picker-native-copy-reference-list = Copy Reference List
picker-native-reference-list-detail =
    { $count ->
        [one] The reference you cited in { $app } since Ibis opened
       *[other] The { $count } references you cited in { $app } since Ibis opened
    }
picker-native-paste-reference-bibtex = Paste BibTeX of Cited References
picker-native-copy-reference-bibtex = Copy BibTeX of Cited References
picker-native-reference-bibtex-detail =
    { $count ->
        [one] BibTeX for the reference you cited in { $app } since Ibis opened, for your .bib file
       *[other] BibTeX for the { $count } references you cited in { $app } since Ibis opened, for your .bib file
    }
picker-native-format-preview = Preview
picker-native-format-preview-unavailable = No preview available
picker-why-format = Why This Format?
picker-why-documents = documents
picker-why-keys = citation keys
picker-why-this-app = this app
picker-why-in-use = In use
picker-why-alternative = Another format
picker-why-yours-label = Your usual format for { $kind }
picker-why-suggested-label = Suggested format
picker-why-project = { $project } uses { $format } as its format.
picker-why-remembered = Ibis remembers { $format } for { $app }.
picker-why-yours = { $format } is your usual format for { $kind }.
picker-why-suggestion = Ibis suggests { $format } for { $kind }.
picker-why-held = You chose { $format } for this citation. { $reason }
picker-why-use-once = Use Once
picker-why-show-preview = Show preview
picker-why-make-default = Make Default
picker-why-make-default-for = Make Default for { $app }
picker-peek-heading = Rendered in { $format }
picker-sample-sentence = Harbor towns kept their own tide tables long after printed almanacs arrived
picker-sample-sentence-end = .
picker-sample-heading-references = References
picker-sample-heading-bibliography = Bibliography
picker-sample-heading-works-cited = Works Cited
picker-peek-key = Key
picker-peek-citation = Citation
picker-peek-entry = Bibliography
picker-peek-choose-format = Choose a citation format to see a preview.
picker-peek-project = Check the project’s bibliography before previewing this reference.
picker-peek-no-entry = This format leaves the bibliography to your writing app.
picker-peek-numbered = The document supplies the in-text citation number.
picker-peek-unavailable = The preview couldn’t be prepared.
picker-native-paste-short = Paste
picker-native-linux-paste-destination = the previous app

picker-native-remember-format = Remember for { $app }
picker-native-format-project = Project: { $name }
picker-native-format-project-blocked = Open { $name } in the desktop picker to check its bibliography before citing.
picker-native-use-usual = Use { $format } again
picker-native-forget-format = Forget format for { $app }

# Settings navigation and preferences
settings-libraries = Libraries
settings-connections = Connections
settings-connection-writing = Writing apps
settings-connection-services = Assistants and online services
settings-connection-open = Open Details
settings-google-docs = Google Docs
settings-google-docs-line = Insert and update citations from the Ibis sidebar in Google Docs.
settings-google-docs-add = Add to Google Docs
settings-google-docs-connected = Connected.
settings-google-docs-off = Not connected.
google-docs-pair = Google Docs wants to use your library. Allow?
google-docs-allow = Allow
google-docs-connect = Connect to Ibis
google-docs-import-word = Load citation data from Word
google-docs-return-word = Save citation data for Word
google-docs-pairing = Allow access in Ibis to use your library here.
google-docs-caret = Place the cursor in a paragraph outside a citation.
google-docs-storage = This document has too much citation data. Try a shorter document.
google-docs-missing = A citation is missing its data. Check the original document.
google-docs-bibl = This tab already has a bibliography. Refresh it to update the entries.
google-docs-kept = Kept as edited
google-docs-origin-help = Exact HTTPS origin of the deployed sidebar or bridge
google-docs-language-help = Interface language tag for the sidebar
google-docs-service = Serve the Google Docs sidebar on this computer
google-docs-start-failed = Ibis couldn’t start the Google Docs connection. Check the sidebar origin and port 37478.
settings-libreoffice = LibreOffice
## The Ibis add-on inside LibreOffice Writer: its menu, Undo steps and messages.
libreoffice-addon-document = Name an existing .odt file with --document.
libreoffice-addon-position = Use --at with a positive paragraph number and insert or bibliography.
libreoffice-addon-program = LibreOffice with bundled Python is required. Set LIBREOFFICE_PROGRAM to its program folder.
libreoffice-addon-close = Writer automation couldn’t close cleanly.
libreoffice-addon-reply = Writer automation ended without a reply.
libreoffice-addon-format = The file isn’t a Writer text document.
libreoffice-addon-start = The private LibreOffice instance didn’t start.
libreoffice-addon-open = Writer couldn’t open the document.
libreoffice-addon-read-only = Writer opened the document read-only. Close it in other apps and check permissions.
libreoffice-addon-paragraph = No body paragraph at the requested position.
libreoffice-addon-field-changed = A Writer field changed before it could be saved.
libreoffice-addon-no-citation = The citation from the Ibis picker didn’t arrive in time. Choose it again.
libreoffice-addon-unfinished = LibreOffice didn’t finish the change. Check the document, then try again.
libreoffice-addon-open-first = Open a Writer document first.
libreoffice-addon-automation = Writer automation failed ({ $kind }).
libreoffice-addon-add-citation = Add Citation…
libreoffice-addon-add-bibliography = Add Bibliography
libreoffice-addon-refresh = Refresh Citations
libreoffice-addon-restyle = Restyle Document…
libreoffice-addon-locator = Edit Citation…
libreoffice-addon-step-insert = Add Citation
libreoffice-addon-step-bibliography = Add Bibliography
libreoffice-addon-step-refresh = Refresh Citations
libreoffice-addon-step-locator = Edit Citation
libreoffice-addon-not-writer = Ibis citations go into Writer documents. The citation is on the clipboard.
libreoffice-addon-no-ibis = Ibis isn’t installed, or this add-on can’t find it. Install Ibis from ibiscite.org, then try again.
libreoffice-addon-no-picker = Ibis couldn’t open its picker. Open Ibis, then press its shortcut.
libreoffice-addon-failed = Ibis couldn’t finish. Nothing was changed.
libreoffice-addon-selection = Put the cursor in the main text or a footnote, then try again.
libreoffice-addon-on-clipboard = The citation is on the clipboard, so you can paste it instead.

settings-libreoffice-line = Live citations in Writer, from the picker and an Ibis menu.
settings-libreoffice-help = Add to LibreOffice opens the Ibis add-on in LibreOffice, which asks before installing it. Then restart LibreOffice. In Writer, the picker inserts citations you can update later, and the Ibis menu adds a bibliography and refreshes every citation. Citations are stored as Zotero stores them.
settings-libreoffice-words = libreoffice writer odt add-on extension citations bibliography zotero
settings-libreoffice-ready = Added. In Writer, open the picker or use the Ibis menu.
settings-libreoffice-needed = Not added yet
settings-libreoffice-outdated = An update for the add-on is ready
settings-libreoffice-missing = LibreOffice isn’t installed on this computer.
settings-libreoffice-python = LibreOffice’s Python support isn’t installed. On Ubuntu and Debian, install libreoffice-script-provider-python, then restart LibreOffice.
settings-libreoffice-add = Add to LibreOffice
settings-libreoffice-update = Update Add-on
settings-doi = DOI and PubMed lookup
settings-doi-line = Looks up a DOI or PubMed identifier when you ask.
settings-retractions = Crossref
settings-retractions-line = Checks Crossref for retractions when you ask.
settings-links = Link checks and Wayback Machine
settings-links-line = Checks a link or asks the Wayback Machine for an archived copy when you ask.
settings-accent = Accent
settings-accent-line = Choose the picker’s accent color.
settings-accent-ibis = Ibis
settings-interface-language = Interface language
language-preview = Machine-translated preview.
language-preview-name = { $name } (machine-translated preview)
settings-interface-language-line = { $review ->
    [machine] { language-preview } Choose the language of Ibis’s menus and messages.
   *[reviewed] Choose the language of Ibis’s menus and messages.
}
# The Mac's row, which opens System Settings. $review is "machine" while the
# language is a machine translation nobody fluent has reviewed yet.
settings-interface-language-system-line = { $review ->
    [machine] { language-preview } Choose Ibis’s language under Language & Region › Applications in System Settings.
   *[reviewed] Choose Ibis’s language under Language & Region › Applications in System Settings.
}
settings-interface-language-open = Open System Settings
settings-bibliography-format = Bibliography format
settings-bibliography-format-line = Choose how Ibis copies bibliography entries from the picker.
settings-bibliography-rich-text = Rich Text
settings-bibliography-plain-text = Plain Text
settings-row-citekey = Show citation key
settings-row-citekey-line = Show each reference’s citation key in the results.
settings-row-doi = Show DOI
settings-row-doi-line = Show the DOI when a reference has one.
settings-row-tags = Show tags
settings-row-tags-line = Show the tags stored with each reference.
settings-pinned-styles = Pinned formats
settings-pinned-styles-line = Keep favorite formats near the top of the picker’s Format menu.
settings-custom-styles = Custom CSL styles
settings-custom-styles-line = Load an independent .csl file to use it in the picker and pin it as a favorite.
settings-custom-style-load = Load Style…
settings-custom-style-folder = Installed style files
settings-open-folder = Open Folder
settings-recent-citations = Citation history
settings-recent-citations-line = Remember recently cited references on this computer.
settings-clear-history = Clear citation history
settings-clear-history-line = Remove the recent references Ibis has saved.
settings-learn-search = Learn from what I cite
settings-learn-search-line = Use citations on this computer to order equally relevant search results.
settings-clear-search-history = Clear search history
settings-clear-search-history-line = Remove what Ibis has learned from your citations.
settings-clear-button = Clear
settings-screen-access = Screen reading
settings-screen-access-line = Allows Ibis to read text from a screen capture you take.
settings-permission-review = Review Access
settings-ai-access = AI access
ai-apps-success = Succeeded
ai-apps-failure = Failed
ai-apps-test = Test Search
ai-apps-test-help = Copy the prompt and paste it into a new chat in this app.
ai-apps-test-prompt = Use Ibis to search my library for a title. Ask me which title to find.
ai-add-reviewed = All additions reviewed
settings-pause-ai = Pause All AI Access
settings-resume-ai = Resume AI Access
settings-pause-paste = Pause Pasting
settings-resume-paste = Resume Pasting
settings-pause-ai-line = Stop all assistant requests across Ibis until you resume access.
settings-ai-paused = AI access is paused in Ibis.
settings-install-cli = Install Command Line Tool
settings-install-cli-line = Choose a folder on your PATH for the ibis command.
settings-install-cli-windows = Add the folder containing ibis.exe to your user PATH.
settings-install-cli-linux = Link the ibis command into ~/.local/bin without changing system settings.
settings-tool-path-installed = Command-line tool installed. Open a new terminal to use it.
settings-install-cli-button = Install…
settings-copy-key = Copy Setting Key
settings-cancel = Cancel
settings-reset-page-confirm = Reset this page to its defaults?
settings-licence-no-text = No license text was supplied with this package.
settings-licence-see-notices = See the packaged license notices.
settings-welcome-create = Start Fresh…
settings-welcome-practice-prompt = Search for “shannon”
settings-welcome-filename = references.bib
settings-tool-installed = Command-line tool installed.
settings-install-cli-failed = Ibis couldn’t create the link. Choose a writable folder without an existing ibis command.
settings-app-remembered-format = { $value }, remembered for this app or site.
settings-permission-screen-open = Open Screen Recording Settings
settings-library-path = Path
settings-library-details = Library details
settings-remembered = Remembered apps and sites
settings-remembered-line = Review or forget the choices you saved for individual apps and sites.
settings-remembered-empty = No apps or sites are remembered yet.
settings-detail-select = Select
settings-detail-selected = Selected
settings-detail-no-results = No matching settings.
settings-detail-refresh = Refresh
settings-about-links = Links
settings-about-copy-version = Copy Version
settings-doi-field = DOI
settings-doi-lookup = Look Up
settings-doi-enable = Allow online lookups in Settings to cite by DOI.
ai-apps-reveal-config = Reveal Config
ai-apps-search-and-cite = Search and cite
settings-project-append = Allow additions to this project’s bibliography
ai-add-setting = Add references
ai-add-setting-line = Ibis asks you to confirm each reference before adding it.
ai-add-verified = The catalog matched this identifier.
ai-add-manual = Add references from manually configured apps
ai-add-review = Added by AI
ai-add-review-count =
    { $count ->
        [one] 1 AI addition to review
       *[other] { $count } AI additions to review
    }
ai-add-keep = Keep
ai-add-remove = Remove
ai-add-keep-all = Keep All Verified
ai-add-review-previous = Previous
ai-add-review-next = Next
ai-add-confirm-title = { $app } wants to add a reference
ai-add-confirm-message = Add “{ $reference }” to { $library }? { $reason }
ai-add-confirm-yes = Add
ai-add-confirm-no = Don’t Add
ai-add-no-identifier = The request doesn’t include a recognized catalog identifier.
ai-add-online-off = Online actions are off, so Ibis couldn’t check this reference.
ai-add-no-match = Ibis couldn’t find a matching catalog record.
ai-add-lookup-unavailable = Ibis couldn’t verify this reference with the catalog.
ai-add-conflicting-title = The catalog returned a different title from the one supplied.
ai-add-receipt = { $app } added { $reference }
ai-add-zotero-authorize = Authorize Zotero Additions…
ai-add-mcp-pending = Waiting for the user to confirm in Ibis.
ai-add-mcp-writing = Ibis is checking whether the addition reached the library.
ai-add-mcp-added = Ibis added the reference.
ai-add-mcp-rejected = The request was closed without an addition.
ai-add-mcp-removed = The user removed the addition in Ibis.
ai-apps-online = Look up online
ai-apps-attachments = Read files
ai-apps-allow-once = Allow Once
ai-apps-remember = Remember
ai-apps-recent = Recent requests
ai-apps-log-queries = Include query text in the activity log
ai-apps-connect-for-controls = Reconnect this app to set its permissions separately.
ai-apps-attachment-defaults = Default file access
ai-apps-use-default = Use Default
ai-apps-granted-settings = You allowed this in Ibis Settings
ai-apps-granted-cli = You allowed this from the command line
ai-apps-propose-outputs = Propose inserts and exports
ai-apps-propose-outputs-line = Review proposed citations and choose where to save exports in the picker.
picker-assistant-output = { $app } proposed { $title }.
picker-assistant-output-more = { $app } proposed { $title } and { $count } more.
picker-assistant-insert = Review Citation
picker-assistant-export = Save Export…
picker-assistant-export-done = Saved the proposed export.
mcp-proposed-output = The proposal is waiting in the Ibis picker for the person to review.
mcp-paused = AI access is paused. Resume it in Ibis Settings.
mcp-search-disabled = Search and cite is off for this assistant.
cli-settings-key-unknown = Ibis has no setting called { $key }; use the key shown in the setting’s help, such as row_year.
cli-settings-value-invalid = { $key } can’t be set to { $value }; use a value that setting offers, such as true, false or null.
mcp-error-paused = AI access is paused. Resume it in Ibis Settings.
mcp-error-search-disabled = Search and cite is off for this assistant.
settings-library-include = Include in picker search
settings-library-include-line = Search this saved library when opening Ibis.

## .bib tools: one line summing up a change before it is made.
bib-change-changed = { $count ->
        [one] 1 entry changed
       *[other] { $count } entries changed
    }
bib-change-added = { $count ->
        [one] 1 entry added
       *[other] { $count } entries added
    }
bib-change-removed = { $count ->
        [one] 1 entry removed
       *[other] { $count } entries removed
    }
bib-change-moved = { $count ->
        [one] 1 entry moved
       *[other] { $count } entries moved
    }
bib-change-outside = Text outside the entries changes.
bib-change-none = No changes.
cli-engine-stopped = Ibis’s background engine stopped before it answered, so this command may or may not have finished. Check its result, then run it again.
cli-bib-clean = No problems found.
cli-bib-needs = bib { $action } needs { $option }. See: ibis bib --help
cli-bib-pattern-invalid = --find isn’t a regular expression Ibis can use. Escape characters such as ( [ . with a backslash to match them as written.
cli-bib-preview = Nothing was written. Run again with --yes to write this change.
cli-bib-ask = Write this change to { $name }? [y/N]
cli-bib-not-written = Nothing was written.
cli-bib-applied = Wrote { $name }. To undo: ibis bib undo { $name } { $undo }
cli-bib-undone = The file is as it was before the change.
cli-bib-renamed = { $key } becomes { $new }.
cli-bib-renamed-cited = { $key } becomes { $new }; change its citations in { $documents }.
cli-bib-file-renamed = The file { $from } becomes { $to }.
cli-bib-free-pdf = { $key }: a free PDF ({ $version }) from { $url } is saved as { $to }.
cli-bib-not-saved = { $key }: the free PDF couldn’t be downloaded; open the reference's link to save it yourself.
cli-bib-kept = { $key } keeps its key: a group in a @comment block lists it.
cli-bib-duplicate = { $key } is left out: the file already has this work as { $existing }.
cli-bib-missing = { $key } is cited but the file has no entry for it.
cli-bib-skipped = The entry at line { $line } of { $name } can’t be read, so it is left out.
cli-bib-damaged-at = The entry at line { $line } can’t be read, so Ibis leaves the file alone. Fix it, then run the command again; ibis bib check lists every problem.

## The Obsidian plugin. `node scripts/gen.mjs` writes these into
## plugins/obsidian/main.js, each by its name after `obsidian-` in camel case,
## in every language. The plugin fills in each variable as it is, so no
## translation may select on one, except `$count`: a message with it goes
## to the plugin as one text for each plural category, which the plugin
## picks by the number. Write the number as `{ $count }`, not as a word.

obsidian-no-matches = No matching references
obsidian-type-to-search = Type to search your references
obsidian-too-long = This note is longer than the panel reads at once (64 KB), so its citations aren’t listed.
obsidian-update-ibis = Ibis: this needs a newer ibis command. Update Ibis, then try again.
obsidian-not-installed = Ibis: the ibis command wasn’t found. Install Ibis from ibiscite.org, or set the command’s path in this plugin’s settings.
obsidian-failed = Ibis: { $reason }
obsidian-no-citation = Ibis: no citation for this reference
obsidian-untitled = Untitled
obsidian-paragraph-too-long = Ibis: this paragraph is too long to read at once.
obsidian-paragraph-unreadable = Ibis couldn’t read this paragraph’s citations.
obsidian-not-in-libraries = Ibis: { $key } isn’t in your libraries.
obsidian-not-in-libraries-to-edit = Ibis: { $key } isn’t in your libraries, so this citation can’t be edited here.
obsidian-put-cursor = Ibis: put the cursor in a citation such as [@key, p. 4] to edit it.
obsidian-no-note-at = Ibis: no note at { $path }.
obsidian-search-placeholder = Search by author, title, year or key; add a page such as p 12
obsidian-edit-placeholder = Add a reference, or press Enter to update the citation
obsidian-key-insert = insert
obsidian-key-update = update
obsidian-key-add = add another
obsidian-key-narrative = author in the sentence
obsidian-key-link = link its note
obsidian-key-cancel = cancel
obsidian-chip = { $title }. Click to change its page or wording.
obsidian-remove = Remove
obsidian-page-or-place = Page or place
obsidian-before = Before
obsidian-before-example = see
obsidian-after = After
obsidian-after-example = emphasis added
obsidian-narrative = Author in the sentence
obsidian-suppress = Leave out the author
obsidian-insert-row = Insert { $citation }
obsidian-update-row = Update to { $citation }
obsidian-inserts = Inserts { $citation }
obsidian-updates = Updates to { $citation }
obsidian-no-key-to-cite = Ibis: this reference has no citation key to cite with.
obsidian-missing-details = Ibis: this result is missing citation details. Search again.
obsidian-no-key = no citation key
obsidian-author-left-out = author left out
obsidian-chosen = chosen
obsidian-in-this-note = in this note
obsidian-recent = recent
obsidian-note-changed = Ibis: the note changed while citing, so nothing was inserted. Try again.
obsidian-missing = Not in your libraries.
obsidian-missing-keys = Not in your libraries: { $keys }.
obsidian-no-note-named = No note named { $links }.
obsidian-zotero-failed = Ibis: Zotero couldn’t open { $key }.
obsidian-view = References
obsidian-open-a-note = Open a note to see what it cites.
obsidian-note-unreadable = Ibis couldn’t read this note’s citations: { $reason }
obsidian-cites-nothing-yet = This note cites nothing yet.
obsidian-cites-nothing = Ibis: this note cites nothing in your libraries yet.
obsidian-note-cites-nothing = This note cites nothing in your libraries yet.
obsidian-notes-cite-nothing = These notes cite nothing in your libraries yet.
obsidian-notes-heading = Notes
obsidian-copy-list = Copy reference list
obsidian-list-copied = Ibis: reference list copied.
obsidian-insert-list-text = Insert reference list as text
obsidian-written-in-full = Written out in full.
obsidian-partly-read = The note is longer than Ibis reads at once; later citations aren’t listed.
obsidian-note-link = note
obsidian-template-not-found = Ibis: the template { $path } wasn’t found.
obsidian-folder-not-note = Ibis: { $path } is a folder, not a note.
obsidian-open-note-placeholder = Open the note for a reference: search by author, title, year or key
obsidian-no-key-to-name = Ibis: this reference has no citation key to name its note.
obsidian-library-files = Library files
obsidian-library-files-about = A .bib, CSL-JSON or RIS file to search, one path per line: a full path, one starting with ~/, or one in this vault, such as References/library.bib. Leave empty to use the libraries chosen in the Ibis app.
obsidian-zotero-about = Also search the local Zotero library, open or closed.
obsidian-command = ibis command
obsidian-command-about = Leave empty to use the Ibis app’s own, or find it on PATH or where Ibis and Homebrew install it. Kept on this computer only.
obsidian-citations = Citations
obsidian-suggest = Suggest references as you type
obsidian-suggest-about = Typing the trigger in a note lists matching references, most cited lately first; Enter writes @ and the citation key. Choose [@ or @@ if another plugin also answers @.
obsidian-trigger-brackets = [@ inside brackets
obsidian-style = Citation style
obsidian-style-about = How notes show citations, and the references panel’s list and Insert reference list write them. A note’s own csl and lang properties, as Pandoc reads them, take its place in that note.
obsidian-render = Show citations in the style
obsidian-render-about = In reading view and Live Preview, show each citation as the style prints it in the note, such as (Vale, 2024a, p. 4) or a note’s number. The source shows when the cursor enters it.
obsidian-reference-notes = Reference notes
obsidian-folder = Folder
obsidian-folder-about = Where Open reference note keeps one note for each reference, named by its citation key.
obsidian-template = Template
obsidian-template-about = A note in this vault to start each reference note from, using any of { $fields }. Leave empty for Ibis’s own.
obsidian-references-base = References base
obsidian-references-base-about = A base in the folder above that lists your reference notes by year, with a view grouped by type. Made the first time you open it.
obsidian-open-base = Open base
obsidian-insert-citation = Insert citation
obsidian-edit-citation-at-cursor = Edit citation at cursor
obsidian-insert-live-list = Insert live reference list
obsidian-insert-list = Insert reference list
obsidian-open-reference-note = Open reference note
obsidian-open-references-base = Open references base
# The base of reference notes: its file name, its views and the name column.
obsidian-base-name = References
obsidian-base-all = All references
obsidian-base-by-type = By type
obsidian-base-key = Key
obsidian-show-references = Show references in this note
obsidian-edit-citation = Edit citation
obsidian-open-note-for = Open note for { $key }
# How many works a note cites, in the References view and the status bar.
obsidian-byline-pair = { $first } and { $second }
obsidian-byline-others = { $first } { row-et-al }
obsidian-picked-count = { $count ->
    [one] { $count } reference
   *[other] { $count } references
}
obsidian-cited-count = { $count } cited
# How many of a note's citations are not in the libraries, after the above.
obsidian-missing-count = { $count } missing
# A reference note's section in the References view: the notes that cite it.
obsidian-cited-in =
    { $count ->
        [one] Cited in one note
       *[other] Cited in { $count } notes
    }
obsidian-cited-in-none = No note in this vault cites { $key } yet.
# A picker row for a DOI, arXiv ID or ISBN that no library has.
obsidian-look-up = Look up { $id } online
obsidian-look-up-about = Not in your libraries. Ibis shows the entry before adding it.
obsidian-online-off = Ibis: looking up references online is off. Turn on Online actions in Ibis › Settings › Libraries, then try again.
obsidian-service-off = Ibis: the online service this lookup needs is off. Turn it on in Ibis › Settings › Libraries › Online services, then try again.
# A citation whose reference Ibis has but cannot write in the chosen style.
obsidian-unwritten = Ibis can’t write this reference in the style. Its record may be incomplete, such as an author list that ends in “and others”.
# A library file named in the plugin's settings that is not on this computer.
obsidian-library-not-found = Ibis: { $path } wasn’t found, so it is left out. Check Library files in this plugin’s settings.
obsidian-no-library = No library file was found: { $path }. Check Library files in this plugin’s settings.
obsidian-library-gone = Ibis: a library file wasn’t found. Check Library files in this plugin’s settings.
# The ibis command the plugin keeps running stopped by itself.
obsidian-stopped-because = Ibis stopped: { $reason }
obsidian-stopped-unexpectedly = Ibis stopped unexpectedly. Try again, or update Ibis.
obsidian-add-where = Ibis: to add a reference, name a .bib file under Library files, or turn on Zotero, in this plugin’s settings.
obsidian-add-to = Add to { $library }
obsidian-cancel = Cancel
# Quoting a reference's PDF, with the page the quotation is printed on.
obsidian-quote-from-pdf = Quote from a reference’s PDF
obsidian-quote-reference-placeholder = Search for the reference to quote
obsidian-quote-placeholder = Type words from { $key }’s PDF
obsidian-quote-type-words = Type three or more letters of the words to quote
obsidian-quote-no-pdf = Ibis: { $key } has no PDF whose text Ibis can read.
obsidian-quote-page = p. { $page }
obsidian-quote-pdf-page = PDF page { $page }
obsidian-quoted = “{ $quote }”
obsidian-quote-page-unknown = Ibis: this PDF doesn’t say which printed page the quotation is on, so the citation names none. Add the page by hand.
obsidian-choose-style = Choose citation style for this note
obsidian-browse-styles = Browse all
obsidian-style-placeholder = Search citation styles by name, field or journal
obsidian-style-default = Use the default style ({ $style })
obsidian-in-use = in use
obsidian-style-set = Ibis: this note now cites in { $style }.
obsidian-copy-note = Copy note with formatted citations
obsidian-note-copied = Ibis: note copied with its citations and references in { $style }.
obsidian-references-heading = References
obsidian-read-on-computer = Open this note once on a computer with Ibis, and its references show here too.
# Ibis runs, but neither its app nor this plugin names a library to read.
obsidian-no-library-chosen = Ibis: no library is chosen yet. Choose one in the Ibis app, or name a library file or turn on Zotero in this plugin’s settings.
# Said once, when the plugin is turned on and Ibis answers.
obsidian-ready = Ibis is ready. Type @ in a note to cite.
# Under a key no library holds: a library key a letter or two away, or the one reference the key's words name.
obsidian-did-you-mean = Did you mean { $keys }?
# A link that writes $key in place of the missing key wherever the note cites it.
obsidian-use-key = Use { $key }
# After the above: $old and $new are keys such as @vale2024.
obsidian-key-changed = Changed { $old } to { $new } in this note.
obsidian-undo = Undo
# After a looked-up reference is added: $key such as @lin2025, $library a file's name or Zotero.
obsidian-added = Added { $key } to { $library }.
# After Undo of the above.
obsidian-add-undone = Removed { $key } again.
obsidian-flatpak-no-host = Ibis: Obsidian from Flathub can’t reach the ibis command. In Flatseal, let Obsidian talk to org.freedesktop.Flatpak, or run `flatpak override --user --talk-name=org.freedesktop.Flatpak md.obsidian.Obsidian`. Then restart Obsidian.

## The Word pane. `ibis word serve` hands the pane these in the app's
## interface language, each by its name after `word-pane-` in camel case,
## with the locator terms above. The pane fills in each variable as it is,
## so no translation may select on one, except `$count`, as for Obsidian.

word-pane-views = Ibis task pane
word-pane-cite = Cite
word-pane-document = Document
word-pane-clues = Placeholders
word-pane-waiting = Waiting for Office.
word-pane-desktop = Ibis needs desktop Word, PowerPoint or Excel on Mac or Windows. Update Office if you’re already using the desktop app.
word-pane-shortcut = { $keys } brings Ibis back with the search ready.
word-pane-plain-text = Citations here are plain text. Ibis keeps what this file cites for its reference list.
word-pane-reference-list = Insert Reference List
word-pane-nowhere = Click where the citation goes, in a slide’s text or a cell, then try again.
word-pane-unsaved = The citation is in, but Ibis couldn’t note it for the reference list.
word-pane-search-library = Search your library
word-pane-search-replacement = Search for a replacement
word-pane-clear-search = Clear Search
word-pane-dismiss = Dismiss Message
word-pane-references = References
word-pane-start-title = Cite as you write
word-pane-start-search = Search your library by author, title or year. Add a page or chapter after it, like Vale 2024 p. 41.
word-pane-start-insert = { $key } inserts the citation.
word-pane-start-add = { $key } adds another reference to it.
word-pane-cited-here = Cited in This Document
word-pane-cited-in-file = Cited in This File
word-pane-export-cited = Copy Cited Works
word-pane-find-in-pdf = Find in PDF
word-pane-pdf-words = Words to find
word-pane-back-to-results = Back to results
word-pane-pdf-nothing = Those words aren’t in this PDF.
word-pane-pdf-page = PDF page { $page }
word-pane-printed-page = p. { $page }
word-pane-quote = Quote
word-pane-show-page = Show Page
word-pane-hide-page = Hide Page
word-pane-zoom-page = Click to zoom in or out
word-pane-reading-list = Reading List
word-pane-untitled-heading = Untitled heading
word-pane-not-copied = Word didn’t allow copying. Try again.
word-pane-nothing-cited = This document cites nothing yet.
word-pane-cite-again = Search for { $title }
word-pane-locator = Locator
word-pane-locator-for = Locator for { $title }
word-pane-untitled = Untitled reference
word-pane-style = Citation Style
word-pane-style-for-new = Citation style
word-pane-restyled = The document now uses { $title }.
word-pane-insert = Insert Citation
word-pane-add = Add
word-pane-add-tip = Add another reference to this citation ({ $key }+Enter)
word-pane-more = More
word-pane-prefix = Text Before
word-pane-suffix = Text After
word-pane-omit-author = Omit author
word-pane-author-omitted = author omitted
word-pane-in-citation = In This Citation
word-pane-remove = Remove { $title }
word-pane-citations = Citations
word-pane-no-citations = No citations yet.
word-pane-empty-citation = Empty citation
word-pane-manual = Edited by hand
word-pane-missing = Reference details missing
word-pane-locked = Locked in Zotero
word-pane-keep = Keep
word-pane-restore = Restore
word-pane-citation-copied = Citation copied.
word-pane-pdf-open-failed = Ibis couldn’t open this PDF.
word-pane-update-citation = Update Citation
word-pane-swap = Swap
word-pane-cancel = Cancel
word-pane-save = Save
word-pane-bibliography = Insert Bibliography
word-pane-go-to-bibliography = Go to Bibliography
word-pane-document-preferences = Document Preferences
word-pane-more-actions = More actions
word-pane-adopt-zotero = Let Ibis manage and update the Zotero citations and bibliography in this document?
word-pane-adopt-confirm = Use Ibis
word-pane-refusal-zotero-confirmation = Zotero manages these citations. Choose Refresh Citations in Ibis to switch.
word-pane-tracked-title = Track Changes is on
word-pane-tracked-body = Ibis will update the citations in this document, and Word will record each update as a tracked change.
word-pane-tracked-confirm = Update Anyway
word-pane-refresh-library = Refresh from Current Library
word-pane-delay-updates = Delay other updates until Refresh
word-pane-embedded-kept = Ibis couldn’t match some references and kept their saved details.
word-pane-edit-bibliography = Edit Bibliography
word-pane-entry-text = Replacement entry
word-pane-omit-entry = Omit Entry
word-pane-restore-entry = Restore Entry
word-pane-refresh = Refresh All Citations
word-pane-language = Citation language
word-pane-style-language = Style’s language
word-pane-include-paginated-urls = Include URLs of paginated articles in references
word-pane-use-medline-abbreviations = Use MEDLINE journal abbreviations
word-pane-unlink = Unlink Citations
word-pane-unlink-title = Unlink citations?
word-pane-unlink-body = Every citation and the bibliography become plain text. Ibis and Zotero can no longer update them. Word’s Undo brings them back.
word-pane-unlink-confirm = Unlink
word-pane-unlinked = The citations and bibliography are now plain text.
word-pane-clue-help = While you write, type a placeholder like { $example }. Find Placeholders shows what each one matches, and Cite All turns them into citations.
word-pane-find = Find Placeholders
word-pane-pick = Pick Another Match
word-pane-hide-matches = Hide Matches
word-pane-include = Include { $clue } in Cite All
word-pane-no-match = No match found
word-pane-cite-all = Cite All
word-pane-no-clues = No placeholders found.
word-pane-invalid-clue-empty-reference = Every part of a placeholder needs a reference.
word-pane-invalid-clue-too-long = This placeholder is too long.
word-pane-invalid-clue-too-many-references = There are too many references in this placeholder.
word-pane-changed = Some citations changed in Word. Refresh the list and try again.
word-pane-unavailable = Ibis couldn’t answer. Open Ibis, then try again.
word-pane-no-library = Choose a library in Ibis, then try again.
word-pane-reconnected = Ibis restarted, so the pane reloaded. Try that again.
word-pane-word-error = Word couldn’t finish this action.
word-pane-did-not-finish = Ibis couldn’t update the citations.
word-pane-empty-left = { $message } An empty citation or bibliography may still be in the document.
word-pane-action-engine-unavailable = Ibis couldn’t be reached.
word-pane-action-engine-invalid-reply = Ibis returned an invalid answer.
word-pane-action-engine-failed = Ibis failed: { $reason }
word-pane-action-fields-refused = Ibis refused: { $reason }
word-pane-action-document-changed = The document changed while Ibis worked. Run it again.
word-pane-action-citation-changed = The selected citation changed. Read the citations again.
word-pane-action-placeholder-changed = The document changed after placing the new field. Run it again.
word-pane-action-style-placement = Choose a style that keeps citations in the same place, in the text or in notes.
word-pane-action-choose-language = Choose a language from the list.
word-pane-action-clues-changed = The document changed. Find Placeholders again.
word-pane-action-field-missing = Word didn’t keep the new field.
word-pane-action-clues-not-formatted = Ibis didn’t format every selected placeholder.
# Diagnostics for the English command-line Word adapters.
word-pane-action-automation-failed = { word-pane-word-error }
word-pane-action-automation-code = Word couldn’t finish this action (error { $code }).
word-pane-action-need-key = Specify the reference with --key.
word-pane-action-need-field = Use --field to choose a citation listed by read.
word-pane-action-unknown-command = Unknown command: { $command }
word-pane-action-unknown-field = No such field: { $id }
word-pane-action-document-switched = Another document came to the front, so Ibis stopped making changes.
word-pane-refusal-no-style = Choose a citation style for this document.
word-pane-refusal-unknown-style = Ibis doesn’t recognize this citation style.
word-pane-refusal-unreadable-prefs = Ibis couldn’t read the citation preferences in this document.
word-pane-refusal-unreadable-field = Ibis couldn’t read a citation. Check for a missing reference and try Swap.
word-pane-refusal-same-id = Ibis couldn’t tell two citations apart. Refresh the list and try again.
word-pane-refusal-reference = Ibis couldn’t find a reference in your library.
word-pane-refusal-citation = This citation style can’t format one of the references as requested.
word-pane-refusal-locator-not-printed = This citation style can’t show the page or section you entered.
word-pane-refusal-style-cannot-write = This citation style can’t format the document’s citations.
# After a work's authors in the results, when the document cites it more than once.
word-pane-cited-times =
    { $count ->
        [one] cited { $count } time
       *[other] cited { $count } times
    }
word-pane-copied =
    { $count ->
        [one] Copied { $count } work as { $format }.
       *[other] Copied { $count } works as { $format }.
    }
# How many of the placeholders found are ready to cite.
word-pane-clues-ready = { $count } of { $total } ready
word-pane-clues-cited =
    { $count ->
        [one] { $count } placeholder cited.
       *[other] { $count } placeholders cited.
    }
word-pane-updates-made =
    { $count ->
        [one] { $count } update made in Word.
       *[other] { $count } updates made in Word.
    }
word-pane-no-updates = No updates needed.
# Citations whose text the writer edited by hand, which a refresh left alone.
word-pane-kept-edited = { $count } kept as edited.
# Citations another reference manager ($app, such as Mendeley or EndNote) put in the document. Ibis does not change them.
word-pane-other-citations =
    { $count ->
        [one] { $count } citation from { $app } stays as it is. Update it in { $app }.
       *[other] { $count } citations from { $app } stay as they are. Update them in { $app }.
    }

## Each language's name in that language, for Settings' Language menu.
## Translations leave these out, so every reader finds their own language.

language-name-en-US = English
language-name-ar = العربية
language-name-zh-Hans = 简体中文
language-name-es = Español
language-name-ja = 日本語
home-library-kind-zotero = Zotero library
home-library-kind-file = Library file
home-library-references = { $count ->
    [one] One reference
   *[other] { $count } references
}
home-library-checked-never = Not checked yet
home-library-checked-today = Checked today
home-library-checked-days = { $count ->
    [one] Checked yesterday
   *[other] Checked { $count } days ago
}

## PDF previews
preview-window = Preview
preview-open = Open Preview
open-preview = Open Preview
preview-open-window = Open Preview
preview-recent = Open Preview…
preview-contents = Contents
preview-pages = Pages
preview-sidebar = Toggle Sidebar
preview-back = Back
preview-forward = Forward
preview-find = Find
preview-matches = Matches
preview-previous-match = Previous Match
preview-next-match = Next Match
preview-previous-page = Previous Page
preview-next-page = Next Page
preview-find-count = { $index } of { $count }
preview-match-count = { $index } of { $count }
preview-no-matches = No matches
preview-no-text = This page is an image without text
preview-page-text = Page text
preview-fit-width = Fit Width
preview-actual-size = Actual Size
preview-zoom-in = Zoom In
preview-zoom-out = Zoom Out
preview-zoom-reset = Reset Zoom
preview-go-to-page = Go to Page
preview-link = Link to Reference
preview-link-search = Search references
preview-link-create = Create a new reference in Ibis from “{ $title }”
preview-link-confirm = Link
preview-link-create-confirm = Create and Link
preview-link-cancel = Cancel
preview-link-empty = No matching references
preview-link-missing = This PDF was linked to { $title }, which Ibis can’t find now.
preview-link-changed = This PDF was linked to { $title }, whose entry has changed.
preview-link-unavailable = The selected library is unavailable. You can still use references saved in Ibis.
preview-link-id = Matching identifier
preview-link-title = Matching title
preview-link-local = Ibis Library
preview-cite = Cite
preview-cite-page = Cite This Page
preview-cite-through-page = Cite Through This Page
preview-cite-selection = Cite Selection
preview-copy-selection = Copy
preview-copy = Copy
preview-copy-with-citation = Copy with Citation
preview-review-scan = Review recognized text
preview-highlight = Save Highlight
preview-note = Note (optional)
preview-passages = Passages
preview-export-passages = Export Passages…
preview-empty-passages = No saved passages for this PDF revision
preview-recognized = Recognized text
preview-error-print = Couldn’t print this PDF
preview-error-scan = Couldn’t recognize text on this page
preview-share = Share
preview-print = Print…
preview-open-in = Open in…
preview-open-original = Open in…
preview-open-zotero = Open in Zotero
preview-save-as = Save As…
preview-try-again = Try Again
preview-retry = Try Again
preview-loading = Opening PDF…
preview-page-loading = Drawing page…
preview-page-failed = Couldn’t draw this page
preview-page-thumbnail = Page thumbnail
preview-print-page = What number is printed on PDF page { $page }?
preview-enter-printed-page = What number is printed on PDF page { $page }?
preview-use-printed-page = Use for Nearby Pages
preview-use-page = Use for Nearby Pages
preview-page-indicator = p. { $label } · PDF page { $page } of { $count }
preview-page-unknown = PDF page { $page } of { $count } · no printed page
preview-page-not-citable = A page number has up to 16 letters, digits, hyphens or periods, such as 12, xii or A-3.
preview-page-uncitable = PDF page { $page } of { $count } · “{ $label }” · no printed page
preview-page-duplicate = { " · " }also PDF page { $page }
preview-page-pdf-label = From the PDF’s page labels
preview-page-confirmed-label = From a printed page you confirmed
preview-error-no-pdf = No PDF for this reference
preview-error-missing = Can’t find this PDF
preview-error-cloud = This PDF isn’t on this computer
preview-error-password = This PDF is password-protected
preview-error-damaged = This PDF is damaged
preview-error-large = This PDF is too large to open in Ibis
preview-error-slow = This PDF took too long to open
preview-error-unavailable = Ibis couldn’t open this PDF
preview-error-page = Couldn’t draw this page
preview-error-image = Part of this page is too large to draw
preview-inferred = Inferred
preview-choose-file = Choose PDF…
preview-copied = Copied
preview-no-printed-page = No page printed { $page } in this PDF
preview-go-to-pdf-page = Go to PDF Page { $page }
preview-shortcuts = In Preview
preview-zoom = Zoom
preview-pdf-page = PDF page { $page }
preview-printed-not-found = No page printed { $page } in this PDF

# Local Library workspace
home-my-library = My Library
home-local-save = Save
home-local-edit = Edit Reference
home-local-title = Title
home-local-author = Author
home-local-year = Year
home-local-notes = Notes
home-local-cite = Copy Citation
home-local-trash = Trash
home-local-move-to-trash = Move to Trash
home-local-restore = Restore
home-local-collections = Collections
home-local-new-collection = New Collection
home-local-add-to-collection = Add to Collection
home-local-saved-searches = Saved Searches
home-local-save-search = Save Search
home-local-name = Name
home-local-all = All
home-local-filter = Filter
home-local-sort = Sort
home-local-date-added = Date Added
home-local-relevance = Relevance
home-local-with-pdf = With PDF
home-local-without-pdf = Without PDF
home-local-import = Import Files…
home-local-back = Back
home-local-ready = Your library is ready
home-local-trash-empty = Trash is empty
home-local-no-matches = No matching references
home-local-unavailable-filter = This saved search uses an unavailable collection.
home-local-clear-filters = Clear Filters
home-local-select-all = Select All (up to 1,000)
home-local-remove-from-collection = Remove from Collection
home-local-rename-collection = Rename Collection
home-local-delete-collection = Delete Collection
home-local-delete-permanently = Delete Permanently
home-local-confirm-delete = Permanently delete the selected references? You can’t undo this.
home-local-apply-venue = Change Publication
home-local-changed = Changes applied: { $count }
home-local-pdf = PDF

collection-preview = Preview collection in { $library }
collection-preview-help = See which cited items are in { $library } before creating a collection.
collection-create = Create collection in { $library }
collection-create-help = Add the listed items to a new collection in { $library }. Existing collections stay unchanged.
collection-review = Review “{ $name }” in { $library }.
collection-existing = A collection named “{ $name }” already exists in { $library }. No items were added.
collection-empty = No cited items could be added to “{ $name }” in { $library }.
collection-saved = Created “{ $name }” in { $library }.
collection-partial = “{ $name }” exists in { $library }. Check the items in Zotero. Some additions are unconfirmed.
collection-unknown = Check Zotero for “{ $name }” in { $library }. Ibis couldn’t confirm creation.
collection-receipt = Collection { $key } · Confirmed { $added } of { $total }
collection-members = Selected items · { $keys }
collection-duplicates = Repeated citations, counted once · { $keys }
collection-unresolved = Unresolved citations, skipped · { $keys }
cli-set-path = The project’s CSL-JSON set, or a manuscript with --collection
cli-set-collection = Preview a collection named after the manuscript in the library from ibis libraries
cli-set-confirm = Create the collection using the token from the preview

record-journal = Journal Article
record-conference = Conference Paper
record-web = Web Page
record-other = Other
record-date = Date
record-publisher = Publisher
record-isbn = ISBN
record-url = URL
record-abstract = Abstract
record-editor = Editor
record-translator = Translator
record-people = People
record-person = Person
record-organization = Organization
record-role = Role
record-family = Family name
record-given = Given name
record-longer = Notes and abstract
record-add-person = Add Person
record-up = Move Up
record-down = Move Down
record-save = Save Changes
record-aliases = Previous citation keys
record-kept = Ibis also keeps these fields unchanged. { $fields }
record-empty-name = Enter a name or remove this row.
record-empty-title = Enter a title.
record-invalid-date = Enter a year, a date like 2026-05 or 2026-05-21, or text like “in press”.
record-invalid-doi = Enter a complete DOI, like 10.1234/river.
record-invalid-key = Enter a valid citation key.
record-duplicate-key = Another reference uses this key. Choose a different one.
record-length = Shorten this text and remove any null characters.
