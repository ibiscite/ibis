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
peek-label = Details of { $title }
peek-container = Published in
peek-year = Year
peek-type = Type
peek-key = Citation key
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
operation-failures-recent-history = Recent citations could not be forgotten. Try again.
operation-failures-project = The .bib file to check against could not be changed. Try again.
operation-failures-row-context = The row menu could not open. Enter copies, Shift+Enter adds.
operation-failures-status = Ibis could not check your library. Choose the file again.
operation-failures-shortcut = Could not check the shortcut. Open Ibis from the menu bar or tray.
operation-failures-choose = The file chooser did not open. Try again.
operation-failures-drop-refused = Drop one { -library-formats } file at a time.
operation-failures-zotero = Ibis could not start reading Zotero. Try again.
operation-failures-samples = Ibis could not change the sample library. Try again.
operation-failures-zotero-groups = Ibis could not list your Zotero groups. Check that Zotero is open, then try again.
operation-failures-reload = Ibis could not reload your library. Choose the file again.
operation-failures-hide = Ibis could not hide this window. Try again.
operation-failures-pin = Ibis could not change the pin. Try again.
operation-failures-preferences = Your picker choices could not be saved. They apply until restart.
operation-failures-window-size = Ibis could not save the window size. It will be kept until you quit.
operation-failures-quit = Ibis could not quit. Try again.
operation-failures-update-events = Update progress is unavailable.
operation-failures-picker-events = Ibis could not focus the search box. Restart Ibis to try again.
operation-failures-library-events = Your library may not update automatically. Use Reload, or restart Ibis.
operation-failures-find-sources = Ibis could not look for libraries here. Choose a file instead.
operation-failures-open-found = That file could not be opened. Pick it again from the new list.
operation-failures-settings = Settings could not open. Try again.
operation-failures-app-choices = App choices were damaged. Choose Paste or Copy Only again.
operation-failures-app-read = Ibis could not tell which app this is. Your default applies.
operation-failures-app-choice = Ibis could not save the choice for this app. Try again.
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
setup-samples-help = Three invented ones to try
setup-sample-label = Sample
setup-sample-title = Sample references
setup-sample-search-help = Search for “lantern”, choose the lantern gardens reference, then press Enter.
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
       *[other] You paste with Ctrl+V
    }
onboarding-paste-line =
    { $platform ->
        [macos] macOS asks you to allow it once. Until then, or with pasting off, Ibis copies the citation and you press ⌘V.
        [windows] Return pastes the citation into the app you came from. Alt+Return copies it instead.
       *[other] Ibis copies the citation, and you press Ctrl+V where you’re typing.
    }
onboarding-shortcut-title = Open Ibis from any app
onboarding-shortcut-line =
    { $platform ->
        [linux] Press the shortcut wherever you write. Your system’s settings can change it.
       *[other] Press the shortcut wherever you write. Choose another if an app already uses it.
    }
onboarding-try-title = Try it
onboarding-try-line =
    { $platform ->
        [macos] Type a few words of a title or an author, then press Return.
       *[other] Type a few words of a title or an author, then press Enter.
    }
onboarding-try-label = Search your library
onboarding-try-help = Opens Ibis, as the shortcut does.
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
setup-cut-short = Some folders were too large to search fully. Choose the file yourself if it is not listed.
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
setup-zotero-profiles-failed = Ibis could not list your Zotero profiles. Open Zotero and Ibis will carry on by itself.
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
session-full = This list is full, so later references were not added.
session-copy = Copy Bibliography
session-save = Save…
session-copied = Copied the bibliography.
session-changed = The list changed. Check it, then try again.
session-not-read = The references could not be read. Try again.
session-not-formatted = These references could not be written as a bibliography. Try another style.
session-not-copied = The bibliography could not be copied. Try again.
session-not-saved = The bibliography could not be saved. Try again.
writing-title = Projects
writing-loading = Loading projects…
writing-saving = Saving project…
writing-menu = New project…
writing-about = A project keeps its citation format and optional bibliography together. Your choice is remembered for this app; changes apply wherever you use this project. Ibis does not identify the document.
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
writing-unsupported = This app version cannot use this project’s format.
writing-not-read = The projects could not be read. Close this sheet, then try again.
writing-not-saved = The project could not be saved. Your previous choice still applies. Try again.
writing-bibliography-not-saved = The bibliography choice could not be saved. Try again.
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
picker-search-error = Ibis could not search your library. Use Reload, then try again.
picker-copy-error = Nothing was copied. Try again, or use Reload.
picker-snapshot-changed = The library changed. Search again and reselect the references before copying.
picker-shared-key = More than one reference has the key { $key }, so it can’t be cited by key. Give one of them a different key in Zotero or your .bib file.
picker-using-shorthand = Using { $value }
picker-apply = Apply
# $word: a word that finds the person’s own cited reference, never a sample one.
picker-shorthand-hint = “{ $word } 417” for a page, “see { $word }” for “see”.
picker-kept-words = Kept as words. For a page, add a comma: “room, 22”.
picker-practice-offer = Try a paste here first: press Enter.
# $citation: exactly what Enter would paste.
picker-practice-pasted = { $citation } pasted here. Next, Enter pastes in your app.
picker-search-as-typed = Search as typed
picker-apply-locator = Apply locator to { $key }
picker-copied = Copied
picker-key-formats = Key formats
picker-formatted-styles = Citation styles
picker-share-formats = Share references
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
picker-citation-details = Citation details
picker-details = Details
picker-citation-warnings = Citation warnings
picker-window-reset = Window position reset.
picker-undo = Undo
picker-notices = Notices
picker-undo-failed = Could not undo. Try again.
picker-preview-pending = Formatting…
picker-preview-error = This citation could not be formatted. Choose another style, or copy citation keys.
picker-preview-refused = This citation could not be prepared. Close and reopen Ibis to try again.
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
picker-no-matches-hint = Try a surname, year or fewer words.
picker-filter-obstacle = No matches with this filter
picker-filter-obstacle-hint = A tag, year or field in your search leaves nothing.
picker-remove-filter = Remove Filter
picker-scope-obstacle-hint = Some of your Zotero libraries are left out of this search.
picker-not-in-libraries = Not in your libraries
picker-not-in-libraries-hint = Add it to your library, then search again.
picker-clear-search = Clear Search
picker-search-all-libraries = Search All Zotero Libraries
picker-type-to-find = Type to find a reference
picker-type-to-find-hint = Search by title, author, year, citation key or DOI.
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
copied-notice-notice-failed = The Copied notice could not be shown.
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
picker-project-damaged = Couldn’t read all of { $name }, so nothing is called missing.
picker-project-failed = Couldn’t read { $name }.
# Why a project bibliography could not be read, after picker-project-failed.
picker-project-problem-unavailable = It is not there, or not on this computer yet.
picker-project-problem-not-a-file = It is not a file.
picker-project-problem-too-large = It is larger than 64 MiB.
picker-project-problem-not-utf8 = It is not UTF-8 text.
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
        [zotero] Zotero could not open. Try again.
       *[file] The source file could not open. Try again.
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
        [identifier] Matched in an ISBN, PubMed ID or arXiv ID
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
picker-shortcut-not-used = Your shortcut setting was not used: { $reason }
picker-shortcut-unavailable = The shortcut { $shortcut } is not available: { $reason }
key-copy-entries =
    { $count ->
        [one] Copy { $style } entry
       *[other] Copy { $count } { $style } entries
    }
library-opening = Opening { $name }…
library-opening-unnamed = Opening library…
library-reloading = Reloading { $name }…
library-reloading-unnamed = Reloading library…
library-zotero-not-read = { $name } could not be read. { $reason }
library-open-zotero-then-reload = Open Zotero, then reload.
library-file-not-opened = The library could not be opened: { $name }. { $reason } Choose it again or reconnect the drive.
library-the-chosen-file = the chosen file
library-empty-title = No references in { $name }
library-empty-title-unnamed = No references in this library
library-checking = Checking library…
library-details-unavailable = Library details unavailable
library-none-chosen = No library chosen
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
library-zotero-unreachable = Zotero could not be reached
library-file-unreadable = the file could not be read
library-where = ({ $lines })
library-key-users = { $count } use the key { $key }
library-others-share =
    { $count ->
        [one] 1 other shares a key
       *[other] { $count } others share a key
    }
library-could-not-read =
    { $skipped ->
        [one] it could not be read
       *[other] { $count } could not be read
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
library-keys-unavailable = Better BibTeX keys could not be read, so some items have none.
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
copied-notice-pasted-into = Pasted into { $app }
copied-notice-pasted = Pasted
# Every "copied, not pasted" sentence says why and ends with its fix, written
# with ⌘V; other systems show Ctrl+V.
copied-notice-reason =
    { $reason ->
        [paste-off] Copied. Pasting is off in Settings. Press ⌘V to paste.
        [unsupported-system] Copied. Ibis can’t paste on this system yet. Press ⌘V to paste.
        [no-target] Copied. There was no app to paste into. Press ⌘V to paste.
        [unknown-app] Copied. Automatic paste is not approved for this app. Press ⌘V to paste.
        [copy-only] Copied. Copy Only is set for this app. Press ⌘V to paste.
        [nonstandard-shortcut] Copied. This app’s paste key does something else. Use its own paste command.
        [target-changed] Copied. The target app or window changed. Press ⌘V to paste.
        [clipboard-changed] Copied. The clipboard changed since. Copy the citation again.
        [paste-expired] Copied. The paste expired. Press ⌘V to paste.
        [no-permission] Copied. Ibis needs your OK to paste. Press ⌘V to paste.
        [accessibility-required] Copied. Ibis needs Accessibility access to paste safely. Press ⌘V to paste.
        [terminal] Copied. Not pasted into a terminal. Press ⌘V to paste.
        [remote-desktop] Copied. Not pasted into a remote desktop. Press ⌘V to paste.
        [virtual-machine] Copied. Not pasted into a virtual machine. Press ⌘V to paste.
        [secure-field] Copied. This field hides what you type. Press ⌘V to paste.
        [secure-input] Copied. Secure typing is on, possibly in another app. Press ⌘V to paste.
        [elevated-app] Copied. Not pasted into an administrator app. Press ⌘V to paste.
        [key-release-failed] Copied. Ibis couldn’t release the keys it pressed. Press and release Ctrl and V to paste.
        [selection-not-shown] Copied. Ibis replaces only text it showed you. Press ⌘V to replace it.
        [citation-not-selected] Copied. Ibis replaces a citation only when it is selected. Select it, then press ⌘V.
       *[paste-unavailable] Copied. Ibis couldn’t confirm where the text would go. Press ⌘V to paste.
    }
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
        [one] 1 more is not listed.
       *[other] { $count } more are not listed.
    }

citations-documents = In Word, LibreOffice and other documents
citations-keys = In LaTeX, Markdown and Obsidian
citations-keys-description = Used where you write citation keys, and in apps Ibis does not know.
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
## The palette: the format chooser and More (ui/Palette).
palette-back = Back
palette-run = Run
palette-recent = Recent
palette-citation = This citation
palette-library = This library
palette-ibis = Ibis
palette-peek = Peek at Reference
palette-actions-title = Actions
palette-search-actions = Search actions
palette-no-actions = No matching actions
picker-format-title = Format
palette-search-formats = Search formats
palette-no-formats = No matching formats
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
mcp-citation-hidden = This citation contains hidden characters and cannot be returned unchanged. Ask the user to fix the source or choose another output.
mcp-citation-source-failed = A source could not be refreshed; this citation uses its last good copy. The receipt records its last successful read.
mcp-citation-source-warnings = A cited source has warnings; its receipt records the warning count.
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
command-failed = Could not change the ibis command. Check the folder permissions and try again.

# Source status and reading warnings; separate from citation warnings.
source-warning-zotero-newer-than-tested = Zotero is newer than this version of Ibis was tested with. Results look right, but update Ibis when you can.
source-warning-cloud-synced-directory = The library is in a cloud-synced folder, so changes can be late.
source-warning-citation-keys-unavailable = Better BibTeX keys could not be read, so some items have none.
source-warning-syntax = An entry could not be read, so Ibis skips it.
source-warning-duplicate-key = More than one entry uses the same key or id, so Ibis skips them all.
source-warning-field = A field could not be fully converted; check this entry.
source-warning-work-limit = The library is too large to read in full.
source-warning-invalid-attachment = An attachment link is not valid.
source-warning-pdfs-not-kept = This folder has PDFs Ibis has not kept yet.

# Per-setting reset actions name their setting for assistive technology.
settings-use-default = Use Default for { $setting }
settings-default-restored = Default restored for { $setting }
settings-undo-default = Restore Default for { $setting }
settings-details = Details…
settings-shortcut-words = keyboard hotkey keybinding
