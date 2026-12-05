# Native macOS picker and menu bar.
picker-native-app = Ibis
picker-native-panel = Ibis, citation picker
picker-native-open = Open Ibis
picker-native-reset-position = Reset Picker Position
picker-native-quit = Quit Ibis
picker-native-allow-paste = Allow Paste…
picker-native-paste-copy-mode = Ibis copies citations. Press ⌘V to paste.
picker-native-open-library = Open Library
picker-native-shortcut-unavailable = The Ibis shortcut is unavailable.
picker-native-shortcut-not-saved = Ibis could not confirm that the shortcut was saved.
picker-native-start-over = Start Over
picker-native-resumed-now = Where you left off, just now
picker-native-resumed-minutes =
    { $count ->
        [one] Where you left off, 1 minute ago
       *[other] Where you left off, { $count } minutes ago
    }
picker-native-format = Format
picker-native-cite-highlight = Cite This Page
picker-native-format-value = Format, { $format }
picker-native-search-hint = Search by title, author, year or key.
picker-native-choose-title = Choose a library
picker-native-sample-intro = Try one citation here before choosing a library.
picker-native-practice-confirm = Practice Citation
picker-native-practice-result = Your practice citation
picker-native-login-offer = Open Ibis at login?
picker-native-login-offer-turn-on = Turn On
picker-native-login-offer-not-now = Not Now
picker-native-notice-restart = An Ibis update is ready.
picker-native-notice-restart-action = Restart to Update
picker-native-notice-dismiss = Dismiss Notice
picker-native-focus-footer = Focus Picker Footer
picker-native-choose-sources = Choose Zotero or a library file.
picker-native-choose-hint = Choose Zotero or a library file to search.
picker-native-choose-to-search = Choose a library to search
picker-native-use-previous-zotero = Use Zotero from Previous Nightly
picker-native-previous-zotero-unreadable = Ibis couldn’t read the library settings from the previous Nightly. Choose a library to search.
picker-native-settings-read-failed = Ibis could not read your settings.
picker-native-settings-replace-library = Replace Library…
picker-native-settings-paste-ready = Allowed
picker-native-settings-paste-access-needed = Not allowed · Ibis copies instead
picker-native-library-missing = { $name } was moved or deleted. Choose it again.
picker-native-library-unreadable = Ibis couldn’t read { $name }
picker-native-locate-file = Find File…
# $reason is a complete explanation without its final period.
picker-native-library-unreadable-detail = { $reason }.
picker-native-library-unreadable-hint = Choose another library file or connect Zotero.
picker-native-zotero-sharing-off = In Zotero, open Settings › Advanced and turn on “Allow other applications on this computer to communicate with Zotero”. Ibis tries again each time it opens.
picker-native-select-reference = Select a reference first.
picker-native-no-citation = Select a reference to cite.
picker-native-order-unavailable = Keeping your order requires two added references and a citation style.
picker-native-nothing-to-undo = There’s nothing to undo.
picker-native-no-draft = There’s no resumed citation.
picker-native-no-missing-file = There’s no missing library file to find.
picker-native-text-limit = The picker is at its text size limit.
picker-native-no-notice = There’s no notice to act on.
picker-native-no-search = The search is already clear.
picker-native-citation-unavailable = Ibis couldn’t prepare this citation. Check the selected references and format.
picker-native-find-library = Find { $name }…
picker-native-zotero = Zotero
picker-native-untitled = Untitled
picker-native-cited = In citation
picker-native-journal-article = Journal article
picker-native-other-reference = Reference
picker-native-author-others = { $author } { row-et-al }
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
picker-native-copied = Copied. Press ⌘V to paste.
picker-native-paste-off = Pasting is off in Settings.
picker-native-paste-no-target = There’s no app to paste into.
picker-native-paste-copy-only = Automatic paste is unavailable in this app.
picker-native-paste-target-changed = The target app or window changed.
picker-native-paste-secure-field = This field hides what you type.
picker-native-paste-secure-input = Secure Keyboard Entry is on.
picker-native-paste-unavailable = Ibis couldn’t confirm where the text would go.
# Windows only: the system drops keys sent to an app running as administrator.
picker-native-copied-elevated-app = Copied. { $app } runs as administrator; press Ctrl+V there.
# Windows: the paste reached the app, but a key Ibis pressed stayed down.
# Each names the keys still down and never asks for a second paste.
picker-native-paste-ctrl-held = Pasted, but Ibis couldn’t release Ctrl. Press and release Ctrl before you type.
picker-native-paste-v-held = Pasted, but Ibis couldn’t release V. Press and release V, then delete the v it types.
picker-native-paste-ctrl-and-v-held = Pasted, but Ibis couldn’t release Ctrl or V. Press and release Ctrl, then V, and delete the v it types.
picker-native-paste-no-permission = Ibis needs your OK to paste.
# Windows: snip part of the screen and search the library for its text.
picker-native-search-from-screen = Search from Screen…
picker-native-snip-no-text = No text found in the snip.
picker-native-paste-accessibility-required = Ibis needs Accessibility access to paste safely.
picker-allow-paste = Turn On Pasting…
picker-native-paste-selection-not-shown = Ibis replaces only text it showed you.
picker-native-secure-input-shortcut = Secure Keyboard Entry is on. The shortcut may be unavailable.
picker-native-copied-with-reason = Copied. { $reason } Press ⌘V to paste.
picker-native-access-title = Allow { $app } to paste
picker-native-access-why = { $app } needs Accessibility access to press ⌘V in the app you came from. It never reads what you type.
picker-native-access-turn-on = Turn on { $app } in the list
picker-native-access-drag = Not there? Drag this icon in.
picker-native-move-earlier = Move Earlier
picker-native-move-later = Move Later
picker-native-reference-count = { $count } References
picker-native-read-locator = { $term } { $value }
picker-native-read-prefix = “{ $text }” before
picker-native-read-more =
    { $count ->
        [one] then 1 more reference
       *[other] then { $count } more references
    }
picker-native-copy-failed = The clipboard changed or could not be written.
picker-native-engine-disconnected = The Ibis engine stopped. Try again.
picker-native-engine-invalid = The Ibis engine sent an invalid response.
picker-native-engine-peer = Ibis could not verify its local engine.
picker-native-engine-newer = A newer Ibis is running. Quit this Ibis and open the newer one.
picker-native-engine-launch = Ibis could not start its local engine.
picker-native-engine-busy = Another Ibis delivery is in progress.
picker-native-engine-changed = The citation changed. Review it before trying again.
picker-native-request-failed = Ibis couldn’t finish this request. Try again.
picker-native-before-example = see
picker-native-after-example = emphasis added
picker-native-form-narrative = Name in the text
picker-native-copy-citation = Copy Citation
picker-native-paste-short = Paste
picker-native-no-matches-in = No matches in { $name }

picker-native-remember-format = Remember for { $app }
picker-native-format-project = Project: { $name }
picker-native-format-project-blocked = Open { $name } in the desktop picker to check its bibliography before citing.
picker-native-use-usual = Use { $format } again
picker-native-forget-format = Forget format for { $app }
