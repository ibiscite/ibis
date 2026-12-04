## The app’s native windows and dialogs, and its words about other apps.

app-window-settings = Ibis Settings
picker-native-settings-libraries = Libraries
picker-native-settings-paste-access = Paste access
picker-native-settings-give-back = Restore the clipboard after pasting
picker-native-settings-give-back-description = A second after a paste, Ibis puts back what you had copied, when macOS lets Ibis read the clipboard without asking. Passwords, copies an app marks as private and text copied in Ibis are not put back. An app that is slow to read a paste could get your earlier copy instead.
picker-native-settings-give-back-words = clipboard restore earlier history manager
picker-native-settings-library-description = Choose the library Ibis searches.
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
picker-native-shortcut-needs-modifier = Include Control, Option or Command. Shift alone is not enough.
picker-native-copy-diagnostics = Copy Diagnostics
picker-native-diagnostics-copied = Diagnostics copied. They hold no titles, keys or file paths.
# Read by screen readers; never the citation.
app-window-notice = Ibis notice
app-open-link-title = Open Link
app-open-link-copied = Ibis could not open your browser. The link was copied: paste it into your browser.
# The link follows on its own line.
app-open-link-failed = Ibis could not open your browser. Open this link in your browser:
# The list in System Settings › Privacy & Security that holds the switch, as macOS names it.
app-paste-list-before-27 = Accessibility
app-paste-list-since-27 = Device Control and Data Access
# ChatGPT's own menus, in the words its window uses.
app-agent-steps-chatgpt = In ChatGPT desktop: Settings › MCP servers › Add server › STDIO, command ibis, arguments mcp --app-libraries.
# A change an AI app proposes for the library. $title and $label name the reference.
app-proposal-add = Add “{ $title }” as { $key }.
app-proposal-fields = Change { $fields } of “{ $label }”.
app-proposal-tags =
    { $state ->
        [add] Add the tags { $add } on “{ $label }”.
        [remove] Remove the tags { $remove } on “{ $label }”.
       *[both] Add the tags { $add } and remove the tags { $remove } on “{ $label }”.
    }

# Why a proposed library change was not recorded, shown or applied. $field
# names a field or tag as the proposal did; $count and $kib are numbers.
-proposal-ask-again = Ask the app that made it to propose the change again.
-proposal-choose-library = Use `proposals` to find an open .bib library, or ask the user to open one.
-proposal-edit-input = Revise the proposal and try again.
refusal-unknown-proposal = No proposal has this id.
    .cli = Run `ibis proposals list` with the same options to find the id.
    .app = Return to Proposed Changes to refresh the list.
refusal-proposal-unreadable = This proposal’s file cannot be read.
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
    .agent = Propose the change again.
refusal-store-unreadable = Ibis could not read the proposals folder. Check that Ibis can read it, then try again.
refusal-not-saved = The proposal could not be saved beside Ibis’s settings. Check that Ibis can write there, then try again.
refusal-too-many = { $count } proposals are waiting already.
    .cli = Use `ibis proposals list` to find proposals you can reject.
    .app = Apply or reject a waiting proposal to make room.
    .agent = Use `proposals` to list yours and ask the user to review them in Ibis.
refusal-too-large = A proposal holds at most { $kib } KiB.
    .agent = Shorten the proposed change or split it into smaller proposals.
refusal-decided = This proposal was applied or rejected already.
refusal-invalid = A field in this proposal cannot be used.
    .agent = { -proposal-edit-input }
refusal-invalid-field = `{ $field }` cannot be used in a proposal.
    .agent = { -proposal-edit-input }
refusal-no-target = Choose a library to add to.
    .agent = { -proposal-choose-library }
refusal-unknown-library = The named library is not open.
    .agent = { -proposal-choose-library }
refusal-unknown-reference = The reference is not in an open library; search again.
refusal-library-kind = Ibis can only propose adding references to .bib files.
    .app = Choose a .bib library for the new reference.
    .agent = { -proposal-choose-library }
refusal-library-kind-edit = Ibis can only propose edits to references in .bib files.
    .app = Edit the reference in the app you use to manage this library.
    .agent = Ask the user to edit the reference in the app they use to manage this library.
refusal-already-in-library = A reference with this DOI is in the library already.
    .agent = Search the library for the existing reference.
refusal-not-open = The library is not open in Ibis.
    .app = Open the proposal’s library in Ibis, then try again.
refusal-changed = The reference changed since this was proposed; nothing was written.
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
    .agent = Search for the current reference and propose the change again.
refusal-folder-changed = The PDF folder or its bibliography changed while Ibis was keeping PDFs. Run the command again.
refusal-key-taken = Another entry now uses this citation key; nothing was written.
    .cli = { -proposal-ask-again }
    .app = { -proposal-ask-again }
refusal-no-free-key = All the candidate citation keys are in use in this library.
    .agent = { -proposal-choose-library }
refusal-damaged = Some entry in the file cannot be read, so Ibis leaves the file alone.
    .cli = Check the library for malformed entries.
    .app = Check the library for malformed entries.
    .agent = Ask the user to check the library for malformed entries.
refusal-repeated = Two entries in the file have this citation key.
    .cli = Give each entry a unique key in the library file.
    .app = Give each entry a unique key in the library file.
    .agent = Ask the user to give each entry a unique key in the library file.
refusal-not-literal = A field uses a @string macro or joins values, so Ibis does not edit it.
    .cli = Check the field in the library file.
    .app = Check the field in the library file.
    .agent = Ask the user to check the field in the library file.
refusal-not-literal-field = `{ $field }` uses a @string macro or joins values, so Ibis does not edit it.
    .cli = Check the field in the library file.
    .app = Check the field in the library file.
    .agent = Ask the user to check the field in the library file.
refusal-unreadable = The library file cannot be read as text.
    .cli = Check that the library file is still in place and readable.
    .app = Check that the library file is still in place and readable.
    .agent = Ask the user to check that the library file is still in place and readable.
refusal-backup-failed = A backup of the file could not be written; nothing was changed.
    .app = Check that Ibis can write to its settings folder and that there is free disk space, then try again.
refusal-not-written = The file could not be written; nothing was changed.
    .app = Check that the library file is writable and that there is free disk space, then try again.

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
app-update-install-failed = The update could not be installed. Try again later. If Ibis no longer opens, download and reinstall the newest version from GitHub.
app-updates-title = Updates

## The app’s own sentence about a citation.

app-loss = This output cannot fully show { $what }.
    .named = This output cannot fully show { $what } for { $reference }.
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
app-tray-help = Help
app-tray-quit = Quit { $name }
app-tray-shortcuts = Keyboard Shortcuts
app-tray-whats-new = What’s New
app-tray-problem = Report a Problem…
app-tray-idea = Suggest an Idea…
app-tray-reset = Reset Window Position
app-tray-fix-library = Fix in Ibis…
app-tray-library = Library
app-tray-no-library = No library yet
app-tray-opening = Opening { $name }…
app-tray-reading = Reading { $name }…
app-tray-count = { $name } · { $count } references
app-tray-count-one = { $name } · 1 reference
app-tray-zotero-newer = Zotero needs a newer Ibis
app-tray-file-missing = { $name } was moved or is unavailable
app-tray-file-unreadable = { $name } could not be read
app-tray-file-format = { $name } is not a supported library file
app-tray-file-csv = { $name } needs the Ibis CSV template
app-tray-file-too-large = { $name } is larger than 64 MiB
app-tray-file-invalid = { $name } does not contain valid references
app-tray-zotero-sharing = Zotero is not sharing your library
app-tray-zotero-profile = Choose which Zotero profile to read
app-tray-zotero-missing = No Zotero library was found
app-tray-zotero-closed = Open Zotero to read your library
app-tray-zotero-no-space = Free some space or open Zotero to read your library
app-tray-zotero-group-missing = A chosen Zotero group library could not be found
app-tray-zotero-work-limit = Zotero took too long to read
app-tray-not-updated = { $name } could not be updated
app-tray-not-opened = { $name } could not be opened
app-tray-version-copy-failed = The version could not be copied. Try again.
app-tray-fix-problem = Fix 1 Problem…
app-tray-fix-problems = Fix { $count } Problems…
app-tray-fix-failed = The library could not be opened for editing. Open it from the picker to try again.
app-tray-spoken-reading = Ibis, reading { $name }
app-tray-spoken-problem = Ibis, { $problem }
app-tray-spoken-empty = Ibis, no library yet
app-tray-spoken-ready = Ibis, ready
app-saved-title = Save References Cited Since Opening
app-saved-file = Cited since opening
app-saved-page = References cited since opening

## The app’s own words when a library cannot be read or a command fails.
# Most are joined into a longer line, so they start in lower case.

app-library-file-unavailable = the library file could not be read
app-library-file-online-only = the library file is online-only; download it to this computer first
app-library-file-changing = the library file is still being saved; try again once it is saved
app-library-file-permission = Ibis is not allowed to open the library file; check its permissions
app-library-file-moved = the library file was moved, renamed or removed
app-library-file-timed-out = the library file did not finish reading in time
app-library-file-invalid = the library file does not contain valid reference data
app-library-file-too-large = the library file is larger than 64 MiB
app-library-file-unfinished = the library file contains an unfinished entry
app-library-work-limit = the library exceeded the load work limit
app-library-file-not-utf8 = the library file is not UTF-8 text; save it as UTF-8
app-library-zotero-sharing-off = Zotero is open but is not sharing your library with other applications
app-library-zotero-profile-needed = choose which Zotero profile to read
app-library-zotero-closed = Zotero’s library cannot be read while it is closed
app-library-zotero-not-found = no Zotero library was found on this computer
app-library-zotero-no-space = there is not enough free space to read Zotero while it is closed; free some space or open Zotero
app-library-zotero-cancelled = reading Zotero was cancelled
app-library-zotero-work-limit = reading Zotero exceeded its work limit
app-library-zotero-newer = this Zotero database is newer than Ibis can read
app-library-zotero-group-not-found = a chosen Zotero group library was not found; check that you are still a member
app-library-zotero-try-again = Zotero could not be read just now; try again
app-library-not-local = the chosen file is not on this computer
app-library-stopped = loading the library stopped unexpectedly
# $error is one of the sentences above.
app-library-kept = { $error }; keeping the last loaded references
# $name is the library’s name; $error is one of the sentences above.
app-library-retained-not-updated = the retained library { $name } could not be updated: { $error }
app-library-not-refreshed = The library could not be refreshed; keeping the last loaded references.
app-library-retained-not-refreshed = The retained library could not be refreshed; keeping the last loaded references.
app-library-not-saved = the library opened but could not be saved for next time: { $error }
app-command-snapshot-changed = The library changed. Search again.
app-command-library-loading = library is loading
app-command-cancelled = cancelled
app-command-shared-citation-key = the citation key `{ $key }` belongs to more than one reference
app-command-citation-too-large = This citation has too much text. Shorten its fields or remove references.
app-command-not-prepared = The citation could not be prepared. Try again.
app-command-source-not-opened = The source could not be opened. Try again.
