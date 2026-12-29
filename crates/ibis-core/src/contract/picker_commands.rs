//! One shared picker declaration. The contract takes only the two wire IDs.
//! The engine type-checks the whole row in picker/citing/commands.rs and projects
//! actions, keys, menus and Settings. The optional bracket holds a shortcut
//! row, section and order. The three symbols and key sets are Mac, Windows, GNOME.
#[doc(hidden)]
#[macro_export]
#[rustfmt::skip]
macro_rules! picker_commands {
    ($emit:ident) => { $emit! {
    FocusFooter => { "picker-native-focus-footer", symbol("arrow.down.to.line", "\u{E74B}", "go-bottom-symbolic"), "palette-citation", 0, web_icon: Some("chevron-down"), keys: all(&["Shift+Tab"]),
        existing: Some("focus-footer"), bind: |c| c.s.menu.is_none().then_some(Press::Cancel) }
    Toggle => { "key-add-to-citation", symbol("plus.circle", "\u{E710}", "list-add-symbolic"), "palette-citation", 1, web_icon: Some("add"), keys: all(&["Shift+Return"]),
        existing: Some("add"), bind: |_| Some(Press::QuickAdd) }
    Page [KeyPage, Citing, 0] => { "picker-native-edit-page", symbol("pencil", "\u{E70F}", "document-edit-symbolic"), "palette-citation", 2, web_icon: Some("document-pdf"), keys: desktop(&["Command+l", "Alt+Return"], &["Control+l", "Alt+Return"]), web: Some(&["Control+l"]),
        bind: |c| c.screen.shown.target.clone().map(Press::OpenDetails) }
    CitationDetails [KeyCitationDetails, Citing, 7] => { "picker-citation-details", symbol("quote.bubble", "\u{E8A5}", "text-x-generic-symbolic"), "palette-citation", 3, web_icon: Some("document-search"),
        bind: |c| c.screen.shown.target.clone().map(Press::OpenDetails) }
    AddReference [KeyAddReference, Library, 4] => { "picker-add-reference", symbol("plus.rectangle.on.rectangle", "\u{E710}", "list-add-symbolic"), "palette-library", 37, keys: desktop(&["Command+n"], &["Control+n"]),
        desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::Home { page: "add-reference".into() })) }
    Peek [KeyPeek, View, 0] => { "palette-peek", symbol("eye", "\u{E7B3}", "view-reveal-symbolic"), "palette-citation", 4, keys: (&["Command+y"], &["Alt+p"], &["F9"]),
        words: "palette-words-peek", desktop: true, row: Some("show-paper"), bind: |c| { let row = c.paper()?; Some(Press::Paper(row.id.clone(), row.cite.clone())) } }
    QuickLookPdf [KeyQuickLookPdf, Library, 5] => { "picker-row-quick-look-pdf", symbol("doc.richtext", "\u{EA90}", "x-office-document-symbolic"), "palette-library", 5,
        desktop: true, row: Some("quick-look"), bind: |c| c.file(Action::QuickLook) }
    OpenReference => { "palette-open-reference", symbol("arrow.up.right.square", "\u{E8E5}", "document-open-symbolic"), "palette-reference", 26, keys: desktop(&["Command+Return"], &["Control+Return"]), web: Some(&[]),
        desktop: true, row: Some("open-paper"), bind: |c| c.open(false) }
    Format [KeyFormat, Citing, 1] => { PickerFix::ChooseFormat.label_id(), symbol("textformat", "\u{E8D2}", "preferences-desktop-font-symbolic"), "palette-citation", 6, web_icon: Some("text-font"), keys: desktop(&["Shift+Command+f"], &["Control+Shift+f"]),
        suggest: true, bind: |c| (!c.s.fixed_style).then(|| Press::Formats(String::new())) }
    WhyFormat [KeyWhyFormat, Citing, 2] => { "picker-why-format", symbol("questionmark.circle", "\u{E9CE}", "help-about-symbolic"), "palette-citation", 7, web_icon: Some("info"),
        bind: |c| ((c.s.scope.is_some() && !c.s.fixed_style) || c.s.why.is_some()).then_some(Press::Command(c.id)), run: |s, out| if s.fixed_style { s.notice = s.why.clone() } else { out.push(Out::Formats(String::new())) } }
    KeepOrder [KeyKeepOrder, Citing, 3] => { "picker-keep-my-order", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-ascending-symbolic"), "palette-citation", 8, web_icon: Some("checkmark"),
        existing: Some("order"), off: Some("picker-native-order-unavailable"), bind: |c| (c.screen.shown.added.len() > 1).then_some(Press::KeepOrder(!c.screen.keep_order)) }
    Undo [KeyUndo, Citing, 8] => { "picker-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "palette-citation", 9, web_icon: Some("arrow-left"), keys: desktop(&["Command+z"], &["Control+z"]),
        existing: Some("undo"), off: Some("picker-native-nothing-to-undo"), bind: |c| c.screen.can_undo.then_some(Press::Undo) }
    Redo [KeyRedo, Citing, 9] => { "picker-native-redo", symbol("arrow.uturn.forward", "\u{E7A6}", "edit-redo-symbolic"), "palette-citation", 10, web_icon: Some("chevron-right"), keys: (&["Shift+Command+z"], &["Control+y"], &["Control+Shift+z"]),
        existing: Some("redo"), off: Some("picker-native-nothing-to-redo"), bind: |c| c.screen.can_redo.then_some(Press::Redo) }
    StartOver [KeyStartOver, Citing, 10] => { "picker-native-start-over", symbol("trash", "\u{E74D}", "edit-clear-all-symbolic"), "palette-citation", 11, web_icon: Some("dismiss"),
        off: Some("picker-native-no-draft"), bind: |c| (!c.screen.shown.added.is_empty() || !c.screen.shown.words.is_empty()).then_some(Press::StartOver) }
    ReopenLast [KeyReopenLast, Citing, 11] => { "picker-reopen-last", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-citation", 12, keys: desktop(&["Command+e"], &["Control+e"]),
        desktop: true, off: Some("picker-no-last"), bind: |c| c.reopen(true) }
    DeliverBibliography [KeyDeliverBibliography, Citing, 5] => { "picker-deliver-entry", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 47,
        desktop: true, off: Some("picker-native-no-citation"), bind: |c| (c.ready && c.s.correction.is_none() && c.s.known.citation_now().is_some_and(|w| w.bibliography.is_some())).then_some(Press::Cite(Way::Bibliography)) }
    CopyEntry [KeyCopyEntry, Citing, 12] => { "picker-copy-entry", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "palette-citation", 53, keys: desktop(&["Shift+Command+c"], &["Control+Shift+c"]), web: Some(&[]),
        desktop: true, row: Some("copy-entry"), bind: |c| c.copy(Kind::Entry) }
    ReferenceList [KeyReferenceList, Citing, 6] => { "picker-stage-list", symbol("list.bullet", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-citation", 15,
        desktop: true, off: Some("picker-no-list"), bind: |c| c.reopen(false) }
    RowMenu => { "picker-row-menu", symbol("ellipsis.circle", "\u{E712}", "view-more-symbolic"), "palette-reference", 13, keys: all(&["Shift+F10"]),
        desktop: true, existing: Some("row-menu"), bind: |c| (c.s.menu.is_none() && !c.screen.searching && c.screen.shown.marked.is_some()).then_some(Press::Cancel) }
    ClearSearch [KeyClearSearch, Navigation, 0] => { PickerFix::ClearSearch.label_id(), symbol("xmark.circle", "\u{E894}", "edit-clear-symbolic"), "palette-citation", 14, web_icon: Some("dismiss"), keys: desktop(&[], &["Escape"]),
        off: Some("picker-native-no-search"), bind: |c| (!c.screen.shown.words.is_empty()).then_some(Press::ClearSearch) }
    SuggestClipboard [KeySuggestClipboard, Navigation, 4] => { "picker-native-suggest-clipboard", symbol("doc.on.clipboard", "\u{E77F}", "edit-paste-symbolic"), "palette-citation", 55, desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::Capture { source: PickerCapture::ClipboardMatch })) }
    SearchFromScreen [KeySearchFromScreen, Navigation, 1] => { "picker-native-search-from-screen", symbol("text.viewfinder", "\u{EE6F}", "edit-find-symbolic"), "palette-citation", 16, keys: desktop(&["Shift+Command+s"], &["Control+Shift+s"]), desktop: true, bind: |c| c.library(), run: |s, out| s.read_image(PickerCapture::Screen, out) }
    ReadPagePhoto [KeyReadPagePhoto, Navigation, 5] => { "picker-native-read-page-photo", symbol("photo", "\u{EB9F}", "image-x-generic-symbolic"), "palette-citation", 75, desktop: true, bind: |c| c.library(), run: |s, out| s.read_image(PickerCapture::Photo, out) }
    RespondToNotice [KeyRespondToNotice, Navigation, 2] => { "settings-key-notice-action", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-citation", 17 }
    DismissNotice [KeyDismissNotice, Navigation, 3] => { "picker-native-notice-dismiss", symbol("xmark", "\u{E711}", "window-close-symbolic"), "palette-citation", 18 }
    OpenSource [KeyOpenSource, Library, 0] => { "picker-native-open-source", symbol("arrow.up.forward.app", "\u{E8A7}", "document-open-symbolic"), "palette-library", 25,
        desktop:true, bind:|c| c.library().filter(|_|c.s.source_uri().is_some()), run:|s,out| {
            if let Some(uri)=s.source_uri() {out.push(Out::Task(PickerTask::Open{uri,page:None}));}
        } }
    OpenIbisWindow [KeyOpenIbisWindow, Help, 3] => { "home-open", symbol("macwindow", "\u{E8A7}", "window-new-symbolic"), "palette-ibis", 22, keys: desktop(&["Shift+Command+l"], &["Control+Shift+l"]),
        suggest: true, desktop: true, bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::Home { page: "library".into() })) }
    ShareReferences [KeyShareReferences, Help, 4] => { "home-share-references", symbol("square.and.arrow.up", "\u{E72D}", "send-to-symbolic"), "palette-ibis", 23,
        suggest: true, desktop: true, bind: |c| c.s.staged_for_share(&c.screen.shown).map(Press::Share) }
    VerifyCitations [KeyVerifyCitations, Help, 5] => { "verify-command", symbol("checkmark.seal", "\u{E9D5}", "object-select-symbolic"), "palette-ibis", 24,
        desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::CheckDocument {})) }
    CheckCopiedCitation [KeyCheckCopiedCitation, Help, 7] => { "verify-copied-citation", symbol("checkmark.shield", "\u{E73E}", "object-select-symbolic"), "palette-ibis", 74,
        desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::Capture { source: PickerCapture::Clipboard })) }
    LocateLibrary [KeyLocateLibrary, Library, 1] => { PickerFix::LocateLibrary.label_id(), symbol("questionmark.folder", "\u{E838}", "folder-open-symbolic"), "palette-library", 29,
        desktop:true, off:Some("picker-native-no-missing-file"), bind:|c| c.library().filter(|_|c.s.missing_library()), run:|s,out| {
            if s.missing_library(){out.push(Out::Task(PickerTask::LocateLibrary {}));}
        } }
    ChooseLibrary [KeyChooseLibrary, Library, 2] => { PickerFix::ChooseLibrary.label_id(), symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 30, keys: desktop(&["Shift+Command+o"], &["Control+Shift+o"]),
        suggest: true, desktop: true, bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::ChooseLibrary {})) }
    ChooseManuscript [KeyChooseManuscript, Library, 10] => { "picker-choose-manuscript", symbol("doc.text", "\u{E8A5}", "document-open-symbolic"), "palette-library", 72,
        desktop: true, bind: |c| (c.s.can_choose_document && c.s.person.field.is_empty() && c.s.sent().is_none() && c.s.correction.is_none() && c.s.refused.is_none() && !c.s.unsaved).then_some(Press::Command(c.id)), run: choose_manuscript }
    Reload [KeyReload, Library, 3] => { PickerFix::ReloadLibrary.label_id(), symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-library", 31, web_icon: Some("refresh"), keys: desktop(&["Command+r"], &["Control+r", "F5"]),
        bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::Reload {})) }
    SortRelevance [KeySortRelevance, Library, 6] => { "picker-sort-by-relevance", symbol("arrow.up.arrow.down", "\u{E8CB}", "view-sort-descending-symbolic"), "palette-library", 41, web_icon: Some("search"),
        words: "picker-sort", suggest: true, bind: |_| Some(Press::Sort(PickerSort::Relevance)) }
    SortYear [KeySortYear, Library, 7] => { "picker-sort-by-year", symbol("calendar", "\u{E787}", "x-office-calendar-symbolic"), "palette-library", 42, web_icon: Some("chevron-down"),
        words: "picker-sort", suggest: true, bind: |_| Some(Press::Sort(PickerSort::Year)) }
    SortDateAdded [KeySortDateAdded, Library, 8] => { "picker-sort-by-date-added", symbol("clock", "\u{E823}", "document-open-recent-symbolic"), "palette-library", 43, web_icon: Some("chevron-down"),
        words: "picker-sort", suggest: true, bind: |_| Some(Press::Sort(PickerSort::DateAdded)) }
    CitedSinceOpening [KeyCitedSinceOpening, Library, 9] => { "picker-cited-since-opening", symbol("clock.arrow.circlepath", "\u{E81C}", "document-open-recent-symbolic"), "palette-library", 38,
        suggest: true, desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::Home { page: "cited-since-opening".into() })) }
    LargerText [KeyLargerText, View, 1] => { "picker-native-text-larger", symbol("textformat.size.larger", "\u{E8E8}", "zoom-in-symbolic"), "palette-ibis", 32, keys: desktop(&["Command+="], &["Control+=", "Control++"]),
        desktop: true, suggest: true, off: Some("picker-native-text-limit"), bind: |c| c.text_size(TextSize::Larger) }
    SmallerText [KeySmallerText, View, 2] => { "picker-native-text-smaller", symbol("textformat.size.smaller", "\u{E8E7}", "zoom-out-symbolic"), "palette-ibis", 33, keys: desktop(&["Command+-"], &["Control+-"]),
        desktop: true, suggest: true, off: Some("picker-native-text-limit"), bind: |c| c.text_size(TextSize::Smaller) }
    ResetTextSize [KeyResetTextSize, View, 3] => { "picker-native-text-reset", symbol("textformat.size", "\u{E8D2}", "zoom-original-symbolic"), "palette-ibis", 34, keys: desktop(&["Command+0"], &["Control+0"]),
        desktop: true, suggest: true, off: Some("picker-native-text-default"), bind: |c| c.text_size(TextSize::Default) }
    LargerPicker [KeyLargerPicker, View, 4] => { "picker-larger-picker", symbol("arrow.up.left.and.arrow.down.right", "\u{E740}", "view-fullscreen-symbolic"), "palette-ibis", 45,
        desktop: true, bind: |c| c.simple(), run: |s, _| s.controls.picker_size = if s.controls.picker_size == PickerSize::Large { PickerSize::Standard } else { PickerSize::Large } }
    KeepOpen [KeyKeepOpen, View, 5] => { "picker-keep-open", symbol("pin", "\u{E718}", "view-pin-symbolic"), "palette-ibis", 39,
        desktop: true, bind: |c| c.simple(), run: |s, _| s.stays = !s.stays }
    ResetPosition [KeyResetPosition, View, 6] => { "picker-native-reset-position", symbol("arrow.counterclockwise", "\u{E72C}", "view-restore-symbolic"), "palette-ibis", 40,
        desktop: true, bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::ResetPosition {})) }
    Settings [KeySettings, Help, 1] => { "app-tray-settings", symbol("gearshape", "\u{E713}", "emblem-system-symbolic"), "palette-ibis", 35, keys: desktop(&["Command+,"], &["Control+,"]),
        words: "palette-words-settings", suggest: true, desktop: true, bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::Settings { page: None })) }
    Actions [KeyActions, Help, 0] => { "palette-actions-title", symbol("command", "\u{E756}", "view-more-symbolic"), "", 36, web_icon: Some("more-horizontal"), keys: desktop(&["Command+k"], &["Control+k"]),
        bind: |_| Some(Press::Commands) }
    KeyboardHelp [KeyKeyboardHelp, Help, 2] => { "picker-keyboard-help", symbol("keyboard", "\u{E765}", "input-keyboard-symbolic"), "palette-ibis", 44, keys: (&["Command+/"], &["Control+/"], &["Control+?"]),
        suggest: true, desktop: true, bind: |c| c.simple(), run: |_, out| out.push(Out::Task(PickerTask::Help {})) }
    Copy [KeyCopy, Citing, 4] => { "picker-native-copy-citation", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "", 46, keys: desktop(&["Command+c"], &["Control+c"]), short: Some("key-copy"), web: Some(&["Control+Shift+c"]),
        desktop: true, existing: Some("copy"), bind: |c| (c.ready && c.s.correction.is_none()).then_some(Press::Cite(Way::Copy)) }
    Deliver => { "settings-key-deliver", symbol("text.insert", "\u{E77F}", "edit-paste-symbolic"), "", 48, web_icon: Some("checkmark"), keys: all(&["Return"]),
        existing: Some("cite"), bind: |_| Some(Press::Cite(Way::Main)) }
    DeliverByNumber => { "picker-key-deliver-by-number", symbol("number", "\u{E77F}", "edit-paste-symbolic"), "", 101,
        existing: Some("cite-row"), bind: |c| c.ready.then_some(Press::CiteRow(c.row?, Way::Main)), keys: desktop(
            &["Command+1", "Command+2", "Command+3", "Command+4", "Command+5", "Command+6", "Command+7", "Command+8", "Command+9"],
            &["Alt+1", "Alt+2", "Alt+3", "Alt+4", "Alt+5", "Alt+6", "Alt+7", "Alt+8", "Alt+9"]) }
    LookupOnline [KeyLookupOnline, Online, 0] => { "picker-online-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 60, short: Some("picker-look-online"), desktop: true, existing: Some("lookup") }
    RetractionCheck [KeyRetractionCheck, Online, 1] => { "picker-online-retraction", symbol("exclamationmark.triangle", "\u{E7BA}", "dialog-warning-symbolic"), "settings-online-actions", 62,
        desktop: true, bind: |c| c.online() }
    FindFreeCopy [KeyFindFreeCopy, Online, 2] => { "picker-online-free-copy", symbol("lock.open", "\u{E785}", "changes-allow-symbolic"), "settings-online-actions", 63,
        desktop: true, bind: |c| c.online() }
    DeadLinkCheck [KeyDeadLinkCheck, Online, 3] => { "picker-online-dead-link", symbol("link", "\u{E71B}", "insert-link-symbolic"), "settings-online-actions", 64,
        desktop: true, bind: |c| c.online() }
    ArchiveLink [KeyArchiveLink, Online, 4] => { "picker-online-archive", symbol("archivebox", "\u{E7B8}", "document-save-symbolic"), "settings-online-actions", 65,
        desktop: true, bind: |c| c.online() }
    SaveArchiveLink [KeySaveArchiveLink, Online, 5] => { "picker-online-save", symbol("archivebox", "\u{E74E}", "document-save-symbolic"), "settings-online-actions", 66,
        desktop: true, bind: |c| c.online() }
    CopyOnlineResult [KeyCopyOnlineResult, Online, 6] => { "picker-online-copy", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "settings-online-actions", 70, desktop: true, existing: Some("copy-report") }
    WordBibliography [KeyWordBibliography, Word, 0] => { "picker-word-bibliography", symbol("list.bullet.rectangle", "\u{E8FD}", "view-list-bullet-symbolic"), "palette-word", 50,
        desktop: true, bind: |c| c.word() }
    WordRefresh [KeyWordRefresh, Word, 1] => { "picker-word-refresh", symbol("arrow.clockwise", "\u{E72C}", "view-refresh-symbolic"), "palette-word", 51,
        desktop: true, bind: |c| c.word() }
    WordRestyle [KeyWordRestyle, Word, 2] => { "picker-word-restyle", symbol("paintbrush", "\u{E790}", "preferences-desktop-appearance-symbolic"), "palette-word", 52,
        desktop: true, bind: |c| c.word() }

    @buttons
    CopyOne => { "picker-copy-one", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 89,
        desktop: true, row: Some("copy-one"), bind: |c| c.copy(Kind::Citation) }
    CopyKey => { "picker-native-copy-key", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 90,
        desktop: true, row: Some("copy-key"), bind: |c| c.copy(Kind::Key) }
    CopyDoi => { "picker-row-copy-doi", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 91,
        desktop: true, row: Some("copy-doi"), bind: |c| c.copy(Kind::Doi) }
    CopyLink => { "picker-row-copy-link", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 92,
        desktop: true, row: Some("copy-link"), bind: |c| c.copy(Kind::Link) }
    OpenLink => { "picker-row-open-link", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 93,
        desktop: true, row: Some("open-link"), bind: |c| c.copy(Kind::OpenLink) }
    CopyBibtex => { "picker-row-copy-bibtex", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 94,
        desktop: true, row: Some("copy-bibtex"), bind: |c| c.copy(Kind::Export("bibtex")) }
    CopyRis => { "picker-row-copy-ris", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 95,
        desktop: true, row: Some("copy-ris"), bind: |c| c.copy(Kind::Export("ris")) }
    CopyCslJson => { "picker-row-copy-csl-json", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 96,
        desktop: true, row: Some("copy-csl-json"), bind: |c| c.copy(Kind::Export("csl-json")) }
    CopySelection => { "picker-row-copy-selection", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 97,
        desktop: true, row: Some("copy-template"), bind: |c| c.copy(Kind::Export("selection")) }
    OpenTime => { "picker-row-open-at-timestamp", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 98,
        desktop: true, row: Some("open-time"), bind: |c| c.copy(Kind::OpenTime) }
    CopyTime => { "picker-row-copy-at-timestamp", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 99,
        desktop: true, row: Some("copy-time"), bind: |c| c.copy(Kind::CopyTime) }
    CopyQuestion => { "picker-row-copy-ai-question", symbol("doc.on.doc", "\u{E8C8}", "edit-copy-symbolic"), "picker-native-copy", 100,
        desktop: true, row: Some("copy-question"), bind: |c| c.copy(Kind::Question) }
    ReadPaper => { "preview-open", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 76,
        desktop: true, row: Some("read-paper"), bind: |c| (!c.screen.searching).then_some(Press::Read(c.row.or(c.screen.shown.marked)?)) }
    Highlights => { "picker-row-highlights", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 77,
        desktop: true, row: Some("highlights"), bind: |c| c.file(Action::Highlights) }
    Attachments => { "picker-row-attachments", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 78,
        desktop: true, row: Some("attachments"), bind: |c| c.file(Action::Attachments) }
    OpenPdf => { "picker-row-open-pdf", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 79,
        desktop: true, row: Some("open-pdf"), bind: |c| c.file(Action::OpenPdf) }
    ZoteroPdf => { "picker-row-open-pdf-in-zotero", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 80,
        desktop: true, row: Some("zotero-pdf"), bind: |c| c.file(Action::ZoteroPdf) }
    RevealPdf => { match crate::SYSTEM { System::Macos => "picker-row-reveal-pdf", System::Windows => "picker-row-reveal-pdf-windows", _ => "picker-row-reveal-pdf-linux" }, symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 81,
        desktop: true, row: Some("reveal-pdf"), bind: |c| c.file(Action::Reveal) }
    CopyPath => { "picker-row-copy-pdf-path", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 82,
        desktop: true, row: Some("copy-path"), bind: |c| c.file(Action::CopyPath) }
    SavePdf => { "picker-row-save-pdf-copy", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 83,
        desktop: true, row: Some("save-pdf"), bind: |c| c.file(Action::SavePdf) }
    CopyFile => { "home-copy-file", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 84,
        desktop: true, row: Some("copy-file"), bind: |c| c.file(Action::CopyFile) }
    ShareFile => { "picker-native-window-share", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 85,
        desktop: true, row: Some("share-file"), bind: |c| c.file(Action::ShareFile) }
    BibDesk => { "picker-row-show-in-bibdesk", symbol("doc", "\u{E8A5}", "text-x-generic-symbolic"), "picker-row-files", 86,
        desktop: true, row: Some("bibdesk"), bind: |c| c.file(Action::BibDesk(c.paper()?.citation_key.clone()?)) }
    LeavePlaceholder => { "picker-leave-placeholder", symbol("text.badge.plus", "\u{E70F}", "insert-text-symbolic"), "palette-citation", 56,
        desktop: true, bind: |c| (!c.screen.searching && c.s.sent().is_none()).then_some(Press::Placeholder(c.s.placeholder()?, Box::new(c.s.known.front.clone()))) }
    CheckLibrary => { "home-check-library", symbol("checklist", "\u{E9D5}", "object-select-symbolic"), "", 73,
        suggest: true, desktop: true, bind: |c| c.library(), run: |_, out| out.push(Out::Task(PickerTask::Home { page: "check-library".into() })) }
    ReviewAiAdditions => { "home-added-by-ai", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "", 54,
        run: |s, out| if s.proposals > 0 { out.push(Out::Task(PickerTask::Home { page: "added-by-ai".into() })) } }
    AllowPaste => { PickerFix::AllowPaste.label_id(), symbol("checkmark.shield", "\u{EA18}", "security-high-symbolic"), "", 19 }
    AllowFileAccess => { PickerFix::AllowFileAccess.label_id(), symbol("folder.badge.plus", "\u{E8B7}", "folder-symbolic"), "palette-library", 20 }
    Library => { "picker-library-region", symbol("books.vertical", "\u{E8F1}", "accessories-dictionary-symbolic"), "palette-library", 21 }
    OpenAtPage => { "palette-open-at-page", symbol("doc.text.magnifyingglass", "\u{E8E5}", "x-office-document-symbolic"), "", 27,
        desktop: true, bind: |c| c.open(true) }
    RevealInZotero => { "palette-reveal-in-zotero", symbol("folder", "\u{E838}", "folder-open-symbolic"), "", 28, desktop: true, row: Some("show-zotero"), bind: |c| c.file(Action::Zotero) }
    EnableOnlineLookup => { "picker-online-enable-lookup", symbol("globe", "\u{E774}", "web-browser-symbolic"), "settings-online-actions", 61 }
    AddLookupBibtex => { "picker-online-bibtex", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 67 }
    AddLookupZotero => { "picker-online-zotero", symbol("plus", "\u{E710}", "list-add-symbolic"), "settings-online-actions", 68 }
    SaveCitationKeys => { PickerFix::SaveCitationKeys.label_id(), symbol("key", "\u{E8D7}", "dialog-password-symbolic"), "settings-online-actions", 71 }
    UndoLookup => { "picker-online-undo", symbol("arrow.uturn.backward", "\u{E7A7}", "edit-undo-symbolic"), "settings-online-actions", 69 }
    } };
}
