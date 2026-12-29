//! One shared picker declaration. The contract takes only the two wire IDs.
//! The engine type-checks the whole row in picker/commands.rs and projects
//! actions, keys, menus and Settings. The optional bracket holds a shortcut
//! row, section and order. The three symbols and key sets are Mac, Windows, GNOME.
#[doc(hidden)]
#[macro_export]
#[rustfmt::skip]
macro_rules! picker_commands {
    ($emit:ident) => { $emit! {
    FocusFooter => { "picker-native-focus-footer", symbol("arrow.down.to.line", "\u{E74B}", "go-bottom-symbolic"), "palette-citation", 0, keys: all(&["Shift+Tab"]) }
    Toggle => { "key-add-to-citation", symbol("plus.circle", "\u{E710}", "list-add-symbolic"), "palette-citation", 1, keys: all(&["Shift+Return"]) }
    Page [KeyPage, Citing, 0] => { "picker-native-edit-page", symbol("pencil", "\u{E70F}", "document-edit-symbolic"), "palette-citation", 2, keys: desktop(&["Command+l", "Alt+Return"], &["Control+l", "Alt+Return"]), web: Some(&["Control+l"]) }
    CitationDetails [KeyCitationDetails, Citing, 7] => { "picker-citation-details", symbol("quote.bubble", "\u{E8A5}", "text-x-generic-symbolic"), "palette-citation", 3 }
    AddReference [KeyAddReference, Library, 4] => { "picker-add-reference", symbol("plus.rectangle.on.rectangle", "\u{E710}", "list-add-symbolic"), "palette-library", 37, keys: desktop(&["Command+n"], &["Control+n"]) }
    Peek [KeyPeek, View, 0] => { "palette-peek", symbol("eye", "\u{E7B3}", "view-reveal-symbolic"), "palette-citation", 4, keys: (&["Command+y"], &["Alt+p"], &["F9"]) }
    QuickLookPdf [KeyQuickLookPdf, Library, 5] => { "picker-row-quick-look-pdf", symbol("doc.richtext", "\u{EA90}", "x-office-document-symbolic"), "palette-library", 5 }
    OpenReference => { "palette-open-reference", symbol("arrow.up.right.square", "\u{E8E5}", "document-open-symbolic"), "palette-reference", 26, keys: desktop(&["Command+Return"], &["Control+Return"]), web: Some(&[]) }
    Format [KeyFormat, Citing, 1] => { PickerFix::ChooseFormat.label_id(), symbol("textformat", "\u{E8D2}", "preferences-desktop-font-symbolic"), "palette-citation", 6, keys: desktop(&["Shift+Command+f"], &["Control+Shift+f"]) }
    WhyFormat [KeyWhyFormat, Citing, 2] => { "picker-why-format", symbol("questionmark.circle", "\u{E9CE}", "help-about-symbolic"), "palette-citation", 7 }
    KeepOrder [KeyKeepOrder, Citing, 3] => { "picker-keep-my-order", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-ascending-symbolic"), "palette-citation", 8 }
    Undo [KeyUndo, Citing, 8] => { "picker-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "palette-citation", 9, keys: desktop(&["Command+z"], &["Control+z"]) }
    Redo [KeyRedo, Citing, 9] => { "picker-native-redo", symbol("arrow.uturn.forward", "\u{E7A6}", "edit-redo-symbolic"), "palette-citation", 10, keys: (&["Shift+Command+z"], &["Control+y"], &["Control+Shift+z"]) }
    StartOver [KeyStartOver, Citing, 10] => { "picker-native-start-over", symbol("trash", "\u{E74D}", "edit-clear-all-symbolic"), "palette-citation", 11 }
    ReopenLast [KeyReopenLast, Citing, 11] => { "picker-reopen-last", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-citation", 12, keys: desktop(&["Command+e"], &["Control+e"]) }
    DeliverBibliography [KeyDeliverBibliography, Citing, 5] => { "picker-deliver-entry", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 47 }
    CopyEntry [KeyCopyEntry, Citing, 12] => { "picker-copy-entry", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "palette-citation", 53, keys: desktop(&["Shift+Command+c"], &["Control+Shift+c"]), web: Some(&[]) }
    ReferenceList [KeyReferenceList, Citing, 6] => { "picker-native-paste-reference-list", symbol("list.bullet", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 15 }
    RowMenu => { "picker-row-menu", symbol("ellipsis.circle", "\u{E712}", "view-more-symbolic"), "palette-reference", 13, keys: all(&["Shift+F10"]) }
    ClearSearch [KeyClearSearch, Navigation, 0] => { PickerFix::ClearSearch.label_id(), symbol("xmark.circle", "\u{E894}", "edit-clear-symbolic"), "palette-citation", 14, keys: desktop(&[], &["Escape"]) }
    SuggestClipboard [KeySuggestClipboard, Navigation, 4] => { "picker-native-suggest-clipboard", symbol("doc.on.clipboard", "\u{E77F}", "edit-paste-symbolic"), "palette-citation", 55 }
    SearchFromScreen [KeySearchFromScreen, Navigation, 1] => { "picker-native-search-from-screen", symbol("text.viewfinder", "\u{EE6F}", "edit-find-symbolic"), "palette-citation", 16, keys: desktop(&["Shift+Command+s"], &["Control+Shift+s"]) }
    ReadPagePhoto [KeyReadPagePhoto, Navigation, 5] => { "picker-native-read-page-photo", symbol("photo", "\u{EB9F}", "image-x-generic-symbolic"), "palette-citation", 75 }
    RespondToNotice [KeyRespondToNotice, Navigation, 2] => { "settings-key-notice-action", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-citation", 17 }
    DismissNotice [KeyDismissNotice, Navigation, 3] => { "picker-native-notice-dismiss", symbol("xmark", "\u{E711}", "window-close-symbolic"), "palette-citation", 18 }
    OpenSource [KeyOpenSource, Library, 0] => { "picker-native-open-source", symbol("arrow.up.forward.app", "\u{E8A7}", "document-open-symbolic"), "palette-library", 25 }
    OpenIbisWindow [KeyOpenIbisWindow, Help, 3] => { "home-open", symbol("macwindow", "\u{E8A7}", "window-new-symbolic"), "palette-ibis", 22, keys: desktop(&["Shift+Command+l"], &["Control+Shift+l"]) }
    ShareReferences [KeyShareReferences, Help, 4] => { "home-share-references", symbol("square.and.arrow.up", "\u{E72D}", "send-to-symbolic"), "palette-ibis", 23 }
    VerifyCitations [KeyVerifyCitations, Help, 5] => { "verify-command", symbol("checkmark.seal", "\u{E9D5}", "object-select-symbolic"), "palette-ibis", 24 }
    CheckCopiedCitation [KeyCheckCopiedCitation, Help, 7] => { "verify-copied-citation", symbol("checkmark.shield", "\u{E73E}", "object-select-symbolic"), "palette-ibis", 74 }
    LocateLibrary [KeyLocateLibrary, Library, 1] => { PickerFix::LocateLibrary.label_id(), symbol("questionmark.folder", "\u{E838}", "folder-open-symbolic"), "palette-library", 29 }
    ChooseLibrary [KeyChooseLibrary, Library, 2] => { PickerFix::ChooseLibrary.label_id(), symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 30, keys: desktop(&["Shift+Command+o"], &["Control+Shift+o"]) }
    ChooseManuscript [KeyChooseManuscript, Library, 10] => { "picker-choose-manuscript", symbol("doc.text", "\u{E8A5}", "document-open-symbolic"), "palette-library", 72 }
    Reload [KeyReload, Library, 3] => { PickerFix::ReloadLibrary.label_id(), symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-library", 31, keys: desktop(&["Command+r"], &["Control+r", "F5"]) }
    SortRelevance [KeySortRelevance, Library, 6] => { "picker-sort-by-relevance", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-descending-symbolic"), "palette-library", 41 }
    SortYear [KeySortYear, Library, 7] => { "picker-sort-by-year", symbol("calendar", "\u{E787}", "x-office-calendar-symbolic"), "palette-library", 42 }
    SortDateAdded [KeySortDateAdded, Library, 8] => { "picker-sort-by-date-added", symbol("clock", "\u{E823}", "document-open-recent-symbolic"), "palette-library", 43 }
    CitedSinceOpening [KeyCitedSinceOpening, Library, 9] => { "picker-cited-since-opening", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-library", 38 }
    LargerText [KeyLargerText, View, 1] => { "picker-native-text-larger", symbol("textformat.size.larger", "\u{E8E8}", "zoom-in-symbolic"), "palette-ibis", 32, keys: desktop(&["Command+="], &["Control+=", "Control++"]) }
    SmallerText [KeySmallerText, View, 2] => { "picker-native-text-smaller", symbol("textformat.size.smaller", "\u{E8E7}", "zoom-out-symbolic"), "palette-ibis", 33, keys: desktop(&["Command+-"], &["Control+-"]) }
    ResetTextSize [KeyResetTextSize, View, 3] => { "picker-native-text-reset", symbol("textformat.size", "\u{E8D2}", "zoom-original-symbolic"), "palette-ibis", 34, keys: desktop(&["Command+0"], &["Control+0"]) }
    LargerPicker [KeyLargerPicker, View, 4] => { "picker-larger-picker", symbol("arrow.up.left.and.arrow.down.right", "\u{E740}", "view-fullscreen-symbolic"), "palette-ibis", 45 }
    KeepOpen [KeyKeepOpen, View, 5] => { "picker-keep-open", symbol("pin", "\u{E718}", "view-pin-symbolic"), "palette-ibis", 39 }
    ResetPosition [KeyResetPosition, View, 6] => { "picker-native-reset-position", symbol("arrow.counterclockwise", "\u{E72C}", "view-restore-symbolic"), "palette-ibis", 40 }
    Settings [KeySettings, Help, 1] => { "app-tray-settings", symbol("gearshape", "\u{E713}", "emblem-system-symbolic"), "palette-ibis", 35, keys: desktop(&["Command+,"], &["Control+,"]) }
    Actions [KeyActions, Help, 0] => { "palette-actions-title", symbol("command", "\u{E756}", "view-more-symbolic"), "", 36, keys: desktop(&["Command+k"], &["Control+k"]) }
    KeyboardHelp [KeyKeyboardHelp, Help, 2] => { "picker-keyboard-help", symbol("keyboard", "\u{E765}", "input-keyboard-symbolic"), "palette-ibis", 44, keys: (&["Command+/"], &["Control+/"], &["Control+?"]) }
    Copy [KeyCopy, Citing, 4] => { "picker-native-copy-citation", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "", 46, keys: desktop(&["Command+c"], &["Control+c"]), short: Some("key-copy"), web: Some(&["Control+Shift+c"]) }
    Deliver => { "settings-key-deliver", symbol("text.insert", "\u{E77F}", "edit-paste-symbolic"), "", 48, keys: all(&["Return"]) }
    Practice [KeyPractice, Help, 6] => { "setup-samples", symbol("graduationcap", "\u{E7BE}", "help-about-symbolic"), "", 49 }
    LookupOnline [KeyLookupOnline, Online, 0] => { "picker-online-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 60, short: Some("picker-look-online") }
    RetractionCheck [KeyRetractionCheck, Online, 1] => { "picker-online-retraction", symbol("exclamationmark.triangle", "\u{E7BA}", "dialog-warning-symbolic"), "settings-online-actions", 62 }
    FindFreeCopy [KeyFindFreeCopy, Online, 2] => { "picker-online-free-copy", symbol("lock.open", "\u{E785}", "changes-allow-symbolic"), "settings-online-actions", 63 }
    DeadLinkCheck [KeyDeadLinkCheck, Online, 3] => { "picker-online-dead-link", symbol("link", "\u{E71B}", "insert-link-symbolic"), "settings-online-actions", 64 }
    ArchiveLink [KeyArchiveLink, Online, 4] => { "picker-online-archive", symbol("archivebox", "\u{E7B8}", "document-save-symbolic"), "settings-online-actions", 65 }
    SaveArchiveLink [KeySaveArchiveLink, Online, 5] => { "picker-online-save", symbol("archivebox", "\u{E74E}", "document-save-symbolic"), "settings-online-actions", 66 }
    CopyOnlineResult [KeyCopyOnlineResult, Online, 6] => { "picker-online-copy", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "settings-online-actions", 70 }
    WordBibliography [KeyWordBibliography, Word, 0] => { "picker-word-bibliography", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-word", 50 }
    WordRefresh [KeyWordRefresh, Word, 1] => { "picker-word-refresh", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-word", 51 }
    WordRestyle [KeyWordRestyle, Word, 2] => { "picker-word-restyle", symbol("paintbrush", "\u{E790}", "preferences-desktop-appearance-symbolic"), "palette-word", 52 }

    @buttons
    LeavePlaceholder => { "picker-leave-placeholder", symbol("text.badge.plus", "\u{E70F}", "insert-text-symbolic"), "palette-citation", 56 }
    CheckLibrary => { "home-check-library", symbol("checklist", "\u{E9D5}", "object-select-symbolic"), "", 73 }
    ReviewAiAdditions => { "home-added-by-ai", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "", 54 }
    AllowPaste => { PickerFix::AllowPaste.label_id(), symbol("checkmark.shield", "\u{EA18}", "security-high-symbolic"), "", 19 }
    AllowFileAccess => { PickerFix::AllowFileAccess.label_id(), symbol("folder.badge.plus", "\u{E8B7}", "folder-symbolic"), "palette-library", 20 }
    Library => { "picker-library-region", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 21 }
    OpenAtPage => { "palette-open-at-page", symbol("doc.text.magnifyingglass", "\u{E8E5}", "x-office-document-symbolic"), "", 27 }
    RevealInZotero => { "palette-reveal-in-zotero", symbol("folder", "\u{E838}", "folder-open-symbolic"), "", 28 }
    EnableOnlineLookup => { "picker-online-enable-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 61 }
    AddLookupBibtex => { "picker-online-bibtex", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 67 }
    AddLookupZotero => { "picker-online-zotero", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 68 }
    SaveCitationKeys => { PickerFix::SaveCitationKeys.label_id(), symbol("key", "\u{E8D7}", "dialog-password-symbolic"), "settings-online-actions", 71 }
    UndoLookup => { "picker-online-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "settings-online-actions", 69 }
    } };
}
