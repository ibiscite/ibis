//! One shared picker declaration. The contract takes only the two wire IDs.
//! The engine type-checks the whole row in picker/commands.rs and projects
//! actions, keys, menus and Settings. The optional bracket holds a shortcut
//! row, section and order. The three symbols and key sets are Mac, Windows, GNOME.
#[doc(hidden)]
#[macro_export]
#[rustfmt::skip]
macro_rules! picker_commands {
    ($emit:ident) => { $emit! {
    FocusFooter => { "picker-native-focus-footer", symbol("arrow.down.to.line", "\u{E74B}", "go-bottom-symbolic"), "palette-citation", 0,
        |c| c.ready && !c.input.practice && !c.input.palette, LibraryRequired,
        keys: all(&["Shift+Tab"]) }
    Toggle => { "key-add-to-citation", symbol("plus.circle", "\u{E710}", "list-add-symbolic"), "palette-citation", 1,
        |c| c.input.reference.is_some(), Select,
        keys: all(&["Shift+Return"]), target: Target::Reference, run: Run::Item(|item, target| I::Toggle { item, target }), menu: true, remove: Some("key-remove-from-citation") }
    Page [KeyPage, Citing, 0] => { "picker-native-edit-page", symbol("pencil", "\u{E70F}", "document-edit-symbolic"), "palette-citation", 2,
        |c| c.edit.is_some(), Select,
        keys: desktop(&["Command+l", "Alt+Return"], &["Control+l", "Alt+Return"]), web: Some(&["Control+l"]), target: Target::Occurrence, menu: true }
    CitationDetails [KeyCitationDetails, Citing, 7] => { "picker-citation-details", symbol("quote.bubble", "\u{E8A5}", "text-x-generic-symbolic"), "palette-citation", 3,
        |c| c.input.can_deliver || c.input.entries.iter().any(|entry| entry.added), NoCitation,
        keys: desktop(&["Command+i"], &[]) }
    AddReference [KeyAddReference, Library, 4] => { "picker-add-reference", symbol("plus.rectangle.on.rectangle", "\u{E710}", "list-add-symbolic"), "palette-library", 37,
        |c| !c.input.practice, LibraryRequired,
        keys: desktop(&["Command+n"], &[]), target: Target::Search, keywords: Keywords::Lookup }
    Peek [KeyPeek, View, 0] => { "palette-peek", symbol("eye", "\u{E7B3}", "view-reveal-symbolic"), "palette-citation", 4,
        |c| c.input.reference.is_some(), Select,
        keys: (&["Command+y"], &["Alt+p", "Control+i"], &["Alt+p", "Control+i", "F9"]), target: Target::Reference, menu: true, keywords: Keywords::Words("palette-words-peek") }
    QuickLookPdf [KeyQuickLookPdf, Library, 5] => { "picker-row-quick-look-pdf", symbol("doc.richtext", "\u{EA90}", "x-office-document-symbolic"), "palette-library", 5,
        |c| c.input.quick_look, Select,
        keys: desktop(&["Alt+Command+y"], &[]), target: Target::Reference, via_palette: true, run: Run::Item(|item, _| I::RowAction { item, action: PickerRowAction::QuickLookPdf }) }
    OpenReference => { "palette-open-reference", symbol("arrow.up.right.square", "\u{E8E5}", "document-open-symbolic"), "palette-reference", 26,
        |c| c.input.open_reference, Select,
        keys: desktop(&["Command+Return"], &["Control+Return"]), web: Some(&[]), target: Target::Reference, via_palette: true, run: Run::Session(|| I::OpenReference { item: None }), help: Some("picker-keys-deliver") }
    Format [KeyFormat, Citing, 1] => { PickerFix::ChooseFormat.label_id(), symbol("textformat", "\u{E8D2}", "preferences-desktop-font-symbolic"), "palette-citation", 6,
        |c| c.can_format, LibraryRequired,
        keys: desktop(&["Shift+Command+f"], &["Control+Shift+f"]) }
    WhyFormat [KeyWhyFormat, Citing, 2] => { "picker-why-format", symbol("questionmark.circle", "\u{E9CE}", "help-about-symbolic"), "palette-citation", 7,
        |c| c.can_format && c.input.format.and_then(outputs::find).is_some(), LibraryRequired }
    KeepOrder [KeyKeepOrder, Citing, 3] => { "picker-keep-my-order", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-ascending-symbolic"), "palette-citation", 8,
        |c| c.input.can_keep_order && c.input.entries.iter().filter(|e| e.added).count() > 1, Order,
        citation_menu: true, run: Run::Session(|| I::ToggleKeepOrder {}), checked: Some(|c| c.input.keep_order) }
    Undo [KeyUndo, Citing, 8] => { "picker-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "palette-citation", 9,
        |c| c.input.can_undo, NothingToUndo,
        keys: desktop(&["Command+z"], &["Control+z"]), citation_menu: true, run: Run::Session(|| I::Undo) }
    Redo [KeyRedo, Citing, 9] => { "picker-native-redo", symbol("arrow.uturn.forward", "\u{E7A6}", "edit-redo-symbolic"), "palette-citation", 10,
        |c| c.input.can_redo, NothingToRedo,
        keys: (&["Shift+Command+z"], &["Control+y"], &["Control+Shift+z"]), citation_menu: true, run: Run::Session(|| I::Redo) }
    StartOver [KeyStartOver, Citing, 10] => { "picker-native-start-over", symbol("trash", "\u{E74D}", "edit-clear-all-symbolic"), "palette-citation", 11,
        |c| c.input.has_draft, NoDraft,
        citation_menu: true, run: Run::Session(|| I::StartOver) }
    ReopenLast [KeyReopenLast, Citing, 11] => { "picker-reopen-last", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-citation", 12,
        |c| c.ready && !c.editor && c.input.has_last_citation, NoCitation,
        keys: desktop(&["Command+e"], &["Control+e"]), run: Run::Connection(|| I::ReopenLast) }
    DeliverBibliography [KeyDeliverBibliography, Citing, 5] => { "picker-deliver-entry", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 47,
        |c| c.input.can_copy_entry && !c.input.practice, NoCitation,
        run: Run::Deliver(DeliveryVariant::Bibliography), help: Some("picker-keys-deliver") }
    CopyEntry [KeyCopyEntry, Citing, 12] => { "picker-copy-entry", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "palette-citation", 53,
        |c| c.input.reference.is_some() && !c.input.practice, NoCitation,
        keys: desktop(&["Shift+Command+c"], &["Control+Shift+c"]), web: Some(&[]), target: Target::Reference, via_palette: true, run: Run::Item(|item, _| I::RowAction { item, action: PickerRowAction::CopyEntry }), help: Some("picker-keys-deliver") }
    ReferenceList [KeyReferenceList, Citing, 6] => { "picker-native-paste-reference-list", symbol("list.bullet", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 15,
        |_| true, NoCitation,
        run: Run::Deliver(DeliveryVariant::ReferenceList), shown: |c| c.input.reference_list.is_some() }
    RowMenu => { "picker-row-menu", symbol("ellipsis.circle", "\u{E712}", "view-more-symbolic"), "palette-reference", 13,
        |c| c.input.reference.is_some(), Select,
        keys: all(&["Shift+F10"]), target: Target::Reference }
    ClearSearch [KeyClearSearch, Navigation, 0] => { PickerFix::ClearSearch.label_id(), symbol("xmark.circle", "\u{E894}", "edit-clear-symbolic"), "palette-citation", 14,
        |c| !c.input.query.trim().is_empty(), EmptySearch,
        keys: desktop(&["Control+Backspace"], &["Escape"]), target: Target::Search, run: Run::Session(|| I::ClearSearch), help: Some("picker-keys-search") }
    SuggestClipboard [KeySuggestClipboard, Navigation, 4] => { "picker-native-suggest-clipboard", symbol("doc.on.clipboard", "\u{E77F}", "edit-paste-symbolic"), "palette-citation", 55,
        |c| c.ready && c.input.clipboard_available, EmptySearch,
        target: Target::Search, shown: |c| c.input.clipboard_available }
    SearchFromScreen [KeySearchFromScreen, Navigation, 1] => { "picker-native-search-from-screen", symbol("text.viewfinder", "\u{EE6F}", "edit-find-symbolic"), "palette-citation", 16,
        |c| c.ready && !c.input.practice, LibraryRequired,
        keys: desktop(&["Shift+Command+s"], &["Control+Shift+s"]), target: Target::Search, help: Some("picker-keys-search") }
    ReadPagePhoto [KeyReadPagePhoto, Navigation, 5] => { "picker-native-read-page-photo", symbol("photo", "\u{EB9F}", "image-x-generic-symbolic"), "palette-citation", 75,
        |c| !c.input.practice, LibraryRequired,
        keywords: Keywords::Literal("ocr") }
    RespondToNotice [KeyRespondToNotice, Navigation, 2] => { "settings-key-notice-action", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-citation", 17,
        |_| false, NoNotice,
        keys: desktop(&["Alt+Command+Return"], &[]) }
    DismissNotice [KeyDismissNotice, Navigation, 3] => { "picker-native-notice-dismiss", symbol("xmark", "\u{E711}", "window-close-symbolic"), "palette-citation", 18,
        |c| c.input.notice.is_some_and(|n| n.dismissible), NoNotice,
        keys: desktop(&["Alt+Command+Backspace"], &[]) }
    OpenSource [KeyOpenSource, Library, 0] => { "picker-native-open-source", symbol("arrow.up.forward.app", "\u{E8A7}", "document-open-symbolic"), "palette-library", 25,
        |c| (c.ready && !c.input.library.is_some_and(|l| l.kind == LibraryKind::Snapshot)) || c.opens_zotero, LibraryRequired,
        keys: desktop(&["Command+o"], &["Control+o"]), menu: true }
    OpenIbisWindow [KeyOpenIbisWindow, Help, 3] => { "home-open", symbol("macwindow", "\u{E8A7}", "window-new-symbolic"), "palette-ibis", 22,
        |c| !c.input.practice, LibraryRequired,
        keys: desktop(&[], &["Control+Shift+l"]) }
    ShareReferences [KeyShareReferences, Help, 4] => { "home-share-references", symbol("square.and.arrow.up", "\u{E72D}", "send-to-symbolic"), "palette-ibis", 23,
        |c| c.ready && !c.input.entries.is_empty() && !c.input.practice, NoCitation }
    VerifyCitations [KeyVerifyCitations, Help, 5] => { "verify-command", symbol("checkmark.seal", "\u{E9D5}", "object-select-symbolic"), "palette-ibis", 24,
        |c| !c.input.practice, LibraryRequired }
    CheckCopiedCitation [KeyCheckCopiedCitation, Help, 7] => { "verify-copied-citation", symbol("checkmark.shield", "\u{E73E}", "object-select-symbolic"), "palette-ibis", 74,
        |c| c.ready && !c.input.practice, LibraryRequired }
    LocateLibrary [KeyLocateLibrary, Library, 1] => { PickerFix::LocateLibrary.label_id(), symbol("questionmark.folder", "\u{E838}", "folder-open-symbolic"), "palette-library", 29,
        |c| c.input.library.is_some_and(|l| l.file.is_some() && !c.ready), NoMissingFile,
        keys: desktop(&["Alt+Command+o"], &[]) }
    ChooseLibrary [KeyChooseLibrary, Library, 2] => { PickerFix::ChooseLibrary.label_id(), symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 30,
        |_| true, LibraryRequired,
        keys: desktop(&["Shift+Command+o"], &["Control+Shift+o"]) }
    ChooseManuscript [KeyChooseManuscript, Library, 10] => { "picker-choose-manuscript", symbol("doc.text", "\u{E8A5}", "document-open-symbolic"), "palette-library", 72,
        |_| true, LibraryRequired,
        shown: |c| c.input.can_choose_manuscript, keywords: Keywords::Literal("bib bibliography latex typst markdown quarto") }
    Reload [KeyReload, Library, 3] => { PickerFix::ReloadLibrary.label_id(), symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-library", 31,
        |c| c.input.library.is_some(), LibraryRequired,
        keys: desktop(&["Command+r"], &["Control+r", "F5"]) }
    SortRelevance [KeySortRelevance, Library, 6] => { "picker-sort-by-relevance", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-descending-symbolic"), "palette-library", 41,
        |c| c.ready, LibraryRequired,
        run: Run::Sort(PickerSort::Relevance, "picker-sort-relevance"), keywords: Keywords::Words("picker-sort") }
    SortYear [KeySortYear, Library, 7] => { "picker-sort-by-year", symbol("calendar", "\u{E787}", "x-office-calendar-symbolic"), "palette-library", 42,
        |c| c.ready, LibraryRequired,
        run: Run::Sort(PickerSort::Year, "picker-sort-year"), keywords: Keywords::Words("picker-sort") }
    SortDateAdded [KeySortDateAdded, Library, 8] => { "picker-sort-by-date-added", symbol("clock", "\u{E823}", "document-open-recent-symbolic"), "palette-library", 43,
        |c| c.ready, LibraryRequired,
        run: Run::Sort(PickerSort::DateAdded, "picker-sort-date-added"), keywords: Keywords::Words("picker-sort") }
    CitedSinceOpening [KeyCitedSinceOpening, Library, 9] => { "picker-cited-since-opening", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-library", 38,
        |c| !c.input.practice, LibraryRequired }
    LargerText [KeyLargerText, View, 1] => { "picker-native-text-larger", symbol("textformat.size.larger", "\u{E8E8}", "zoom-in-symbolic"), "palette-ibis", 32,
        |c| c.input.text_size != TextSize::Larger, TextSize,
        keys: desktop(&["Command+="], &["Control+=", "Control++"]) }
    SmallerText [KeySmallerText, View, 2] => { "picker-native-text-smaller", symbol("textformat.size.smaller", "\u{E8E7}", "zoom-out-symbolic"), "palette-ibis", 33,
        |c| c.input.text_size != TextSize::Smaller, TextSize,
        keys: desktop(&["Command+-"], &["Control+-"]) }
    ResetTextSize [KeyResetTextSize, View, 3] => { "picker-native-text-reset", symbol("textformat.size", "\u{E8D2}", "zoom-original-symbolic"), "palette-ibis", 34,
        |c| c.input.text_size != TextSize::Default, TextSize,
        keys: desktop(&["Command+0"], &["Control+0"]) }
    LargerPicker [KeyLargerPicker, View, 4] => { "picker-larger-picker", symbol("arrow.up.left.and.arrow.down.right", "\u{E740}", "view-fullscreen-symbolic"), "palette-ibis", 45,
        |_| true, LibraryRequired,
        run: Run::Session(|| I::ToggleLargerPicker {}), checked: Some(|c| c.size == PickerSize::Large) }
    KeepOpen [KeyKeepOpen, View, 5] => { "picker-keep-open", symbol("pin", "\u{E718}", "view-pin-symbolic"), "palette-ibis", 39,
        |c| !c.input.practice, LibraryRequired,
        run: Run::Session(|| I::ToggleKeepOpen {}), checked: Some(|c| c.input.surface.keep_open) }
    ResetPosition [KeyResetPosition, View, 6] => { "picker-native-reset-position", symbol("arrow.counterclockwise", "\u{E72C}", "view-restore-symbolic"), "palette-ibis", 40,
        |_| true, LibraryRequired }
    Settings [KeySettings, Help, 1] => { "app-tray-settings", symbol("gearshape", "\u{E713}", "emblem-system-symbolic"), "palette-ibis", 35,
        |_| true, LibraryRequired,
        keys: desktop(&["Command+,"], &["Control+,"]), keywords: Keywords::Words("palette-words-settings") }
    Actions [KeyActions, Help, 0] => { "palette-actions-title", symbol("command", "\u{E756}", "view-more-symbolic"), "", 36,
        |_| true, LibraryRequired,
        keys: desktop(&["Command+k"], &["Control+k"]), palette: false, palette_help: true, help: Some("picker-keys-search") }
    KeyboardHelp [KeyKeyboardHelp, Help, 2] => { "picker-keyboard-help", symbol("keyboard", "\u{E765}", "input-keyboard-symbolic"), "palette-ibis", 44,
        |_| true, LibraryRequired,
        keys: (&["Command+/"], &["Control+/"], &["Control+?"]), palette_help: true }
    Copy [KeyCopy, Citing, 4] => { "picker-native-copy-citation", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "", 46,
        |c| c.input.can_deliver, NoCitation,
        keys: desktop(&["Command+c"], &["Control+c"]), run: Run::Deliver(DeliveryVariant::Copy), help: Some("picker-keys-deliver"), primary: true, short: Some("key-copy"), web: Some(&["Control+Shift+c"]) }
    Deliver => { "settings-key-deliver", symbol("text.insert", "\u{E77F}", "edit-paste-symbolic"), "", 48,
        |c| c.input.can_deliver, NoCitation,
        keys: all(&["Return"]), run: Run::Deliver(DeliveryVariant::Primary), help: Some("picker-keys-deliver"), primary: true, keywords: Keywords::Literal("cite") }
    Practice [KeyPractice, Help, 6] => { "setup-samples", symbol("graduationcap", "\u{E7BE}", "help-about-symbolic"), "", 49,
        |c| c.can_practice, LibraryRequired }
    LookupOnline [KeyLookupOnline, Online, 0] => { "picker-online-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 60,
        |_| true, Select,
        short: Some("picker-look-online"), online: Some(|o| o.lookup && !methods::Lookup::PALETTE.is_empty()), target: Target::Search, run: Run::Online, palette: false }
    RetractionCheck [KeyRetractionCheck, Online, 1] => { "picker-online-retraction", symbol("exclamationmark.triangle", "\u{E7BA}", "dialog-warning-symbolic"), "settings-online-actions", 62,
        |_| true, Select,
        online: Some(|o| o.doi && !methods::RetractionCheck::PALETTE.is_empty()), target: Target::Reference, run: Run::Online }
    FindFreeCopy [KeyFindFreeCopy, Online, 2] => { "picker-online-free-copy", symbol("lock.open", "\u{E785}", "changes-allow-symbolic"), "settings-online-actions", 63,
        |_| true, Select,
        online: Some(|o| o.doi && !methods::OpenAccess::PALETTE.is_empty()), target: Target::Reference, run: Run::Online }
    DeadLinkCheck [KeyDeadLinkCheck, Online, 3] => { "picker-online-dead-link", symbol("link", "\u{E71B}", "insert-link-symbolic"), "settings-online-actions", 64,
        |_| true, Select,
        online: Some(|o| o.url && methods::DeadLinkCheck::METHOD.offered()), target: Target::Reference, run: Run::Online }
    ArchiveLink [KeyArchiveLink, Online, 4] => { "picker-online-archive", symbol("archivebox", "\u{E7B8}", "document-save-symbolic"), "settings-online-actions", 65,
        |_| true, Select,
        online: Some(|o| o.url && methods::ArchiveLink::METHOD.offered()), target: Target::Reference, run: Run::Online }
    SaveArchiveLink [KeySaveArchiveLink, Online, 5] => { "picker-online-save", symbol("archivebox", "\u{E74E}", "document-save-symbolic"), "settings-online-actions", 66,
        |_| true, Select,
        online: Some(|o| o.url && methods::ArchiveLink::METHOD.offered()), target: Target::Reference, run: Run::Online }
    CopyOnlineResult [KeyCopyOnlineResult, Online, 6] => { "picker-online-copy", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "settings-online-actions", 70,
        |_| true, Select,
        online: Some(|o| o.copy) }
    WordBibliography [KeyWordBibliography, Word, 0] => { "picker-word-bibliography", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-word", 50,
        |c| c.ready, LibraryRequired,
        shown: |c| c.in_word }
    WordRefresh [KeyWordRefresh, Word, 1] => { "picker-word-refresh", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-word", 51,
        |c| c.ready, LibraryRequired,
        shown: |c| c.in_word }
    WordRestyle [KeyWordRestyle, Word, 2] => { "picker-word-restyle", symbol("paintbrush", "\u{E790}", "preferences-desktop-appearance-symbolic"), "palette-word", 52,
        |c| c.can_restyle, LibraryRequired,
        shown: |c| c.in_word }

    @buttons
    LeavePlaceholder => { "picker-leave-placeholder", symbol("text.badge.plus", "\u{E70F}", "insert-text-symbolic"), "palette-citation", 56,
        |_| true, Select,
        shown: |c| c.input.placeholder.is_some(), target: Target::Search, keywords: Keywords::Words("picker-leave-placeholder"), run: Run::Placeholder }
    CheckLibrary => { "home-check-library", symbol("checklist", "\u{E9D5}", "object-select-symbolic"), "", 73,
        |_| false, NoNotice,
        palette: false, shown: |c| c.input.notice.is_some_and(|notice| notice.command == Some(PickerActionId::CheckLibrary)) }
    ReviewAiAdditions => { "home-added-by-ai", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "", 54,
        |_| false, NoNotice,
        palette: false, shown: |c| c.input.notice.is_some_and(|notice| notice.command == Some(PickerActionId::ReviewAiAdditions)) }
    AllowPaste => { PickerFix::AllowPaste.label_id(), symbol("checkmark.shield", "\u{EA18}", "security-high-symbolic"), "", 19,
        |_| false, NoNotice,
        shown: |c| !c.input.palette || cfg!(target_os = "macos") }
    AllowFileAccess => { PickerFix::AllowFileAccess.label_id(), symbol("folder.badge.plus", "\u{E8B7}", "folder-symbolic"), "palette-library", 20,
        |c| c.allows_files, LibraryRequired,
        shown: |c| !c.input.palette || cfg!(target_os = "macos") }
    Library => { "picker-library-region", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 21,
        |c| c.input.library.is_some(), LibraryRequired,
        shown: |c| !cfg!(target_os = "macos") && !c.input.palette }
    OpenAtPage => { "palette-open-at-page", symbol("doc.text.magnifyingglass", "\u{E8E5}", "x-office-document-symbolic"), "", 27,
        |c| c.input.open_at_page, OpenPage,
        via_palette: true, run: Run::Link(Link::Page), target: Target::Reference }
    RevealInZotero => { "palette-reveal-in-zotero", symbol("folder", "\u{E838}", "folder-open-symbolic"), "", 28,
        |c| c.input.reveal_in_zotero, Select,
        via_palette: true, run: Run::Link(Link::Zotero), target: Target::Reference }
    EnableOnlineLookup => { "picker-online-enable-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 61,
        |_| true, Select,
        online: Some(|o| o.consent), run: Run::Online }
    AddLookupBibtex => { "picker-online-bibtex", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 67,
        |_| true, Select,
        destination: Some(PickerRowAction::AddLookupBibtex), online: Some(|o| o.unsaved && o.bibtex), run: Run::Online }
    AddLookupZotero => { "picker-online-zotero", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 68,
        |_| true, Select,
        destination: Some(PickerRowAction::AddLookupZotero), online: Some(|o| o.unsaved), run: Run::Online }
    SaveCitationKeys => { PickerFix::SaveCitationKeys.label_id(), symbol("key", "\u{E8D7}", "dialog-password-symbolic"), "settings-online-actions", 71,
        |_| true, Select,
        online: Some(|o| o.keyless), run: Run::Online }
    UndoLookup => { "picker-online-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "settings-online-actions", 69,
        |_| true, Select,
        online: Some(|o| o.undo), run: Run::Online }
    } };
}
