## The app’s interface.

# Citation language and text direction have separate owners.
# Settings interface copy; native guidance and key notation keep their owners.
settings-pages = Settings pages
settings-general = General
settings-shortcuts = Shortcuts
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
settings-permissions = Permissions
settings-permission-words = permission accessibility privacy security allow access
settings-ai = AI & Integrations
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
# $value is the new version, such as 0.5.
settings-updates-ready = Ibis { $value } is ready
settings-updates-check-now = Check Now
settings-updates-restart = Restart to Update
settings-updates-install = Install and Relaunch
settings-updates-automatic = Keep Ibis up to date
settings-updates-automatic-line = Installs a new version while you are not using Ibis.
settings-updates-automatic-description = Installs a new version while you are not using Ibis. When this is off, a new version waits until you choose Restart to Update.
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
settings-row-details-words = row details byline authors year date journal venue website site show hide
settings-file = Settings file
settings-file-line = Every setting lives in one text file you can edit.
settings-file-open = Open Settings File
settings-file-unreadable = Ibis can’t use this file until it’s mended: { $reason }
settings-file-unknown = Ibis doesn’t use these settings, so it leaves them as they are: { $names }.
settings-file-words = settings file json text edit editor config configuration advanced
settings-reset-all = Reset all settings
settings-reset-all-line = Puts every setting back as Ibis came, apart from your library.
settings-reset-all-button = Reset All Settings…
settings-reset-all-confirm = Reset all settings?
settings-reset-all-confirm-detail = Shortcuts, keys, text size, row details, pasting and formats go back to how Ibis came. Your library, writings and permissions stay. You can’t undo this.
settings-reset-all-confirm-button = Reset
settings-reset-all-words = reset defaults restore clear start over
settings-density-words = rows spacing compact comfortable list size
settings-about = About Ibis
settings-about-description = The version, updates and where Ibis comes from.

general-login-label =
    { $platform ->
        [macos] Open at login
        [windows] Start when you sign in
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
general-login-unsupported = This system cannot start { $name } when you { general-login-when }. You can add it in { general-login-place }.
general-login-needs-approval = macOS is waiting for your approval. Turn on { $name } in { general-login-place }.
general-login-refused = The system did not let { $name } change this. You can change it in { general-login-place }.
general-login-unreadable = { $name } could not check whether it starts when you { general-login-when }. Look in { general-login-place }.

general-menu-bar-label = Show in menu bar
general-placement = Where Ibis opens
general-placement-description = On the display you’re working on, unless you’ve moved Ibis there.
general-placement-words = position screen display corner centre center opens
general-placement-centre = Centre
general-placement-top-left = Top left
general-placement-top-right = Top right
general-placement-bottom-left = Bottom left
general-placement-bottom-right = Bottom right
general-menu-bar-description = If hidden, open Ibis from Applications to come back here.
general-paste-title = Pasting
general-behavior-title = Behaviour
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
general-paste-drag-fallback = If Ibis is not in the list, drag it there.
general-paste-drag-failed = Couldn’t drag this copy of Ibis. Use the + button in System Settings to add it.
general-paste-waiting = Waiting for your OK…
general-paste-unreadable = Ibis could not read this permission, so pasting stays off until it can.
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
shortcuts-configure-failed = The desktop could not open its shortcut settings. Try again.
shortcuts-failed = Ibis could not change the shortcut. Try again.
shortcuts-read-failed = Ibis could not check the shortcut. Try reopening Settings.
shortcuts-refusal-invalid = Ibis cannot use that key combination. Try another shortcut.
shortcuts-refusal-needs-modifier = Include Control, Alt or Command. Shift alone is not enough.
shortcuts-refusal-app-shortcut = That shortcut is used for app commands. Add another modifier.
shortcuts-refusal-alt-gr = Ctrl+Alt with a typing key is used for AltGr on Windows. Try another shortcut.
shortcuts-refusal-in-use = Another app or the system may be using that shortcut. Try another.
shortcuts-refusal-unavailable =
    { $platform ->
        [windows] Another app may be using this shortcut. Open Ibis from the Start menu.
       *[linux] Global shortcuts are unavailable on this desktop. Open Ibis from your application launcher.
    }
shortcuts-refusal-not-saved = The shortcut works now, but Ibis could not save it for next time. Try again.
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
about-check-failed = Ibis could not check for updates. Try again.
about-check-newest = You have the newest version.
about-check-busy = Ibis is already checking, or an update is waiting for your answer.
about-copied = Copied
about-copy-failed = The version could not be copied.
about-version = Version { $version }
about-mission = One shortcut to cite from your library in any app.
about-updates = Updates
about-links = Links
about-website = Website
about-source = Source Code
about-problem = Report a Problem
about-licences = Licences
about-free = Free software under the AGPL 3.0
about-unavailable = This copy does not update itself. Updates come from where you installed it, such as the Microsoft Store.


# Settings window pages and visual choices.
settings-look = Appearance
settings-citations = Citations
attachment-text-title = Attachment text
attachment-text-label = Let AI apps read attachment text
attachment-text-description = This switch covers connected AI apps: they can read attachment text with page numbers, never the files. A terminal running ibis does not need this switch.
attachment-text-words = attachment full text PDF
attachment-text-empty = No library is open.
attachment-text-loading = Reading library choices…
attachment-text-outside-label = Allow attachment text outside the library’s folder
attachment-text-outside-description = Allow CLI and AI apps to read attachment files outside the library file’s folder or Zotero’s storage folder on this computer.
settings-search = Search Settings
settings-no-results = No settings match ‘{ $query }’
settings-results = Search results
settings-results-count = { $count ->
    [one] 1 result
   *[other] { $count } results
    }
settings-read-failed = Ibis could not read your settings; reopen Settings to try again.
settings-forget-failed = Ibis could not forget the app’s format; the saved choice is shown.
settings-open-failed = Ibis could not open the settings file.
settings-choice-failed = Ibis could not save this choice; the saved value is shown.
settings-startup-words = startup launch restart login
settings-paste-words = paste copy clipboard Enter
settings-appearance-words = dark mode light theme system
look-appearance = Appearance
look-appearance-description = Follow the system, or choose Light or Dark for Ibis.
look-system = System
look-light = Light
look-dark = Dark
look-accent = Accent
look-accent-description = The colour of selection and buttons: the Mac’s accent, or Ibis scarlet.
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
look-sample-title = The quiet garden
look-sample-authors = Mira Vale and Noah Reed
look-sample-journal = Journal of Imagined Studies
citations-default = Default format

citations-default-description = Used in word processors, mail and browsers when the app has no remembered format.
citations-recent = Recent citations
citations-recent-description = Shows what you cited recently in each app. Turning this off forgets them.
citations-recent-words = history recents cited here forget privacy
citations-editor = Cite from your editor
citations-editor-description = Lets an editor on this computer open the picker and receive the citation you choose, through Better BibTeX’s Cite as You Write. Web pages can’t use it, and nothing leaves this computer.
citations-editor-words = cayw cite as you write vs code vscode better bibtex zotero endpoint port url editor
citations-editor-address = Address for your editor
citations-editor-address-description = Paste this into the editor’s Cite as You Write URL setting. Anyone with it can open the picker on this computer; switching off and on makes a new one.
citations-editor-copy = Copy Address
citations-editor-copied = Copied
citations-editor-port-in-use = Another program is using the endpoint’s port, so it is off.
citations-editor-bad-setting = The saved endpoint can’t be used. Switch it off and on to make a new address.
citations-editor-not-saved = The endpoint could not be changed. Try again.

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
look-sample-title-2 = Paths through the orchard
look-sample-title-3 = A map of quiet places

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
   *[other] Citation { NUMBER($count) }
    }
delight-anniversary = One year with Ibis today.
delight-about-words = ibis version about thoth
canvas-hovered = Hovered
canvas-pressed = Pressed
canvas-focused = Keyboard focus

general-small-surprises-label = Bird facts and milestones
general-small-surprises-description = A fact when you click the bird in About, and a short note when you reach a milestone.
settings-surprises-words = delight easter egg fun
delight-name = Named for the bird ancient Egyptians linked with Thoth, god of writing and keeper of records.
delight-fact-touch = White ibises find food by touch as they probe the mud.
delight-fact-scarlet = Scarlet ibises get their colour from pigments in the shellfish they eat.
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
backup-note-library = The backup’s bibliography is not on this computer. It is kept, and Ibis finds it once the file is there.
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
