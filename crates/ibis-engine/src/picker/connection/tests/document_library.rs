use super::*;

fn offer(picker: &mut Switcher<'_>, path: &str) -> PickerState {
    picker.act(PickerIntent::SuggestDocument { path: path.into() })
}

fn accept(picker: &mut Switcher<'_>, state: &PickerState) -> PickerState {
    picker.act(PickerIntent::UseDocumentLibrary { shown: state.revision })
}

fn reopen(picker: &mut Switcher<'_>) -> PickerOpenResult {
    serde_json::from_value(picker.call(
        ShellMethod::Open,
        json!({"language":"en-US", "resume":true, "summoned":false}),
    ))
    .unwrap()
}

#[test]
fn a_first_opening_offers_only_the_named_sibling_and_cites_in_the_documents_syntax() {
    for (name, text, expected) in [
        ("draft.tex", r"\bibliography{refs}", r"\cite{vale}"),
        ("draft.md", "---\nbibliography: refs.bib\n---", "[@vale]"),
        ("draft.qmd", "---\nbibliography: [refs.bib]\n---", "[@vale]"),
        ("draft.typ", r#"#bibliography("refs.bib")"#, "@vale"),
    ] {
        let rig = Switching::new();
        rig.file("refs.bib", "@book{vale,title={Paper bridges},author={Vale, Ann}}");
        rig.file("other.bib", "@book{fen,title={River maps}}");
        let path = rig.file(name, text);
        let mut picker = rig.picker();
        picker.call(ShellMethod::Open, json!({"language":"en-US"}));
        picker.act(PickerIntent::OpenPalette { target: None });
        let command = type_in(&mut picker, "Choose Document for Citations");
        assert_eq!(
            command.palette.as_ref().unwrap().action,
            Some(PickerActionId::ChooseManuscript)
        );
        assert_eq!(
            picker.act(press(&command, None)).effect,
            Some(PickerEffect::Run {
                action: PickerActionId::ChooseManuscript
            })
        );
        let before = std::fs::read(&rig.settings).ok();
        let shown = offer(&mut picker, &path);
        let card = shown.suggestion.as_ref().unwrap();
        assert_eq!(card.kind, PickerSuggestionKind::DocumentLibrary);
        assert!(card.item.is_none());
        assert_eq!(card.title, "refs.bib");
        assert!(picker.picker.source().is_none());
        assert_eq!(std::fs::read(&rig.settings).ok(), before);
        assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
        let opened = reopen(&mut picker);
        assert_eq!(opened.libraries[0].name, "refs.bib");
        let result = type_in(&mut picker, "bridges");
        assert_eq!(deliver(&mut picker, &result), expected);

        // The permission never becomes a global library choice. Even the same
        // manuscript needs another press, and only it gets the reminder.
        let saved = settings::load(&rig.settings);
        assert!(saved.settings.portable.library.is_none());
        assert_eq!(saved.settings.device.document_libraries.len(), 1);
        let mut later = rig.picker();
        later.call(ShellMethod::Open, json!({"language":"en-US"}));
        assert!(offer(&mut later, &path).suggestion.unwrap().excerpt.contains("again"));
        assert!(
            !offer(&mut later, &rig.file(&format!("other-{name}"), text))
                .suggestion
                .unwrap()
                .excerpt
                .contains("again")
        );
        assert!(later.picker.source().is_none());
    }
}

#[test]
fn never_guesses_from_the_directory_or_a_partial_list() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    picker.call(ShellMethod::Open, json!({"language":"en-US"}));
    rig.file("one.bib", "");
    rig.file("two.bib", "");
    rig.file("refs.json", "[]");
    std::fs::create_dir(rig.home.path().join("folder.bib")).unwrap();
    std::fs::create_dir(rig.home.path().join("sub")).unwrap();
    rig.file("sub/three.bib", "");
    #[cfg(unix)]
    std::os::unix::fs::symlink("one.bib", rig.home.path().join("linked.bib")).unwrap();
    for text in [
        "No declaration",
        r"\bibliography{missing}",
        r"\bibliography{one,two}",
        r"\bibliography{one,missing}",
        r"\addbibresource{one.bib}\addbibresource{\dynamic}",
        r"\addbibresource{refs.json}",
        r"\bibliography{folder}",
        r"\bibliography{sub/three}",
        r"\bibliography{linked}",
    ] {
        assert!(
            offer(&mut picker, &rig.file("draft.tex", text)).suggestion.is_none(),
            "{text}"
        );
    }
}

#[test]
fn dismissal_stale_presses_and_unreadable_files_preserve_the_open_library() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    let library = rig.file("open.bib", "@book{fen,title={River maps}}");
    picker.choose(&library);
    picker.open(false);
    let refs = rig.file("refs.bib", HARBOUR);
    let text = r"\bibliography{refs}";
    let draft = rig.file("draft.tex", text);
    let shown = offer(&mut picker, &draft);
    assert!(shown.suggestion.is_some());
    picker.act(PickerIntent::DismissSuggestion);
    assert!(accept(&mut picker, &shown).effect.is_none());
    let shown = offer(&mut picker, &draft);
    let other = offer(&mut picker, &rig.file("other.tex", text));
    assert!(accept(&mut picker, &shown).effect.is_none());
    assert!(other.suggestion.is_some());
    let shown = offer(&mut picker, &draft);
    rig.file("draft.tex", &format!("Changed\n{text}"));
    assert!(accept(&mut picker, &shown).effect.is_none());
    let shown = offer(&mut picker, &draft);
    std::fs::remove_file(&refs).unwrap();
    assert!(accept(&mut picker, &shown).effect.is_none());
    std::fs::write(&refs, [0xff, 0xfe, 0xff]).unwrap();
    let shown = offer(&mut picker, &draft);
    assert!(shown.suggestion.is_some(), "an offer reads no bibliography content");
    assert!(accept(&mut picker, &shown).effect.is_none());
    rig.file("refs.bib", HARBOUR);
    let shown = offer(&mut picker, &draft);
    let typed = type_in(&mut picker, "River");
    assert!(typed.suggestion.is_none());
    assert!(accept(&mut picker, &shown).effect.is_none());
    picker.act(add());
    let kept = offer(&mut picker, &draft);
    assert!(kept.suggestion.is_none());
    assert_eq!(titles(&kept), ["River maps"]);
    assert!(!shows_command(&kept));
    assert_eq!(
        picker.picker.source(),
        Some(&settings::LibrarySetting::Bibtex(library.into()))
    );
    assert!(
        settings::load(&rig.settings)
            .settings
            .device
            .document_libraries
            .is_empty()
    );
}

#[test]
fn only_the_confirmed_opening_uses_the_document_library() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    let library = rig.file("open.bib", "@book{fen,title={River maps}}");
    picker.choose(&library);
    picker.open(false);
    rig.file("refs.bib", HARBOUR);
    let draft = rig.file("draft.tex", r"\bibliography{refs}");
    let shown = offer(&mut picker, &draft);
    assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
    rig.file("draft.tex", r"\bibliography{open}");
    let declined = reopen(&mut picker);
    assert_eq!(declined.libraries[0].name, "open.bib");
    assert!(declined.state.screen.notice.unwrap().text.contains("changed"));
    assert!(
        settings::load(&rig.settings)
            .settings
            .device
            .document_libraries
            .is_empty()
    );

    rig.file("draft.tex", r"\bibliography{refs}");
    let shown = offer(&mut picker, &draft);
    assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
    assert_eq!(reopen(&mut picker).libraries[0].name, "refs.bib");
    assert_eq!(picker.open(false).1.libraries[0].name, "open.bib");
    let request = json!({"language":"en-US", "file":library});
    assert!(!shows_command(&picker.open_with(request).1.state));
    assert!(offer(&mut picker, &draft).suggestion.is_none());
}

#[test]
fn a_new_project_invalidates_the_offer_before_a_press() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    rig.file("refs.bib", HARBOUR);
    let draft = rig.file("draft.tex", r"\bibliography{refs}");
    let open = json!({"language":"en-US","app":"org.example.Ink"});
    picker.call(ShellMethod::Open, open.clone());
    let shown = offer(&mut picker, &draft);
    assert!(shown.suggestion.is_some());
    let app = crate::app_context::app_key(picker.picker.target.as_ref().unwrap());
    picker
        .picker
        .owner()
        .change(|saved| {
            let keys = crate::outputs::find("pandoc").unwrap().output.clone();
            let project = settings::writings::create(saved, "Draft".into(), keys, None).unwrap();
            saved.device.writing_apps.insert(app, project.name);
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    assert!(accept(&mut picker, &shown).effect.is_none());
    picker.call(ShellMethod::Open, open);
    let blocked = offer(&mut picker, &draft);
    assert!(blocked.suggestion.is_none());
    assert!(!shows_command(&blocked));
}

fn shows_command(state: &PickerState) -> bool {
    state
        .screen
        .actions
        .iter()
        .any(|action| action.id == PickerActionId::ChooseManuscript)
}

#[test]
fn a_query_clear_or_queued_typing_does_not_cancel_an_accepted_choice() {
    for query in ["", "Atlas"] {
        let rig = Switching::new();
        let mut picker = rig.picker();
        picker.choose(&rig.file("open.bib", "@book{fen,title={River maps}}"));
        picker.open(false);
        type_in(&mut picker, "River");
        rig.file("refs.bib", HARBOUR);
        let shown = offer(&mut picker, &rig.file("draft.tex", r"\bibliography{refs}"));
        assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
        type_in(&mut picker, query);
        assert_eq!(reopen(&mut picker).libraries[0].name, "refs.bib");
        assert_eq!(
            settings::load(&rig.settings).settings.device.document_libraries.len(),
            1
        );
    }
}

#[test]
fn reload_keeps_the_shelf_and_a_new_summon_says_where_to_resume_it() {
    for configured in [true, false] {
        let rig = Switching::new();
        let mut picker = rig.picker();
        if configured {
            picker.choose(&rig.file("open.bib", "@book{fen,title={River maps}}"));
            picker.open(false);
        } else {
            picker.call(ShellMethod::Open, json!({"language":"en-US"}));
        }
        rig.file("refs.bib", HARBOUR);
        let draft = rig.file("draft.tex", r"\bibliography{refs}");
        let shown = offer(&mut picker, &draft);
        assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
        reopen(&mut picker);
        type_in(&mut picker, "Atlas");
        assert_eq!(titles(&picker.act(add())), ["Island Atlas"]);

        rig.file("draft.tex", "New paragraph.\n\\bibliography{refs}");
        let reloaded = picker.open(true).1;
        assert_eq!(reloaded.libraries[0].name, "refs.bib");
        assert_eq!(titles(&reloaded.state), ["Island Atlas"]);
        assert_eq!(reloaded.state.format.as_deref(), Some("cite"));

        picker.act(PickerIntent::Dismiss);
        let fresh: PickerOpenResult = if configured {
            picker.open(false).1
        } else {
            serde_json::from_value(picker.call(
                ShellMethod::Open,
                json!({"language":"en-US","resume":true,"summoned":true}),
            ))
            .unwrap()
        };
        assert_eq!(
            fresh.libraries.first().map(|lib| lib.name.as_str()),
            configured.then_some("open.bib")
        );
        let message = fresh.state.screen.notice.unwrap().text;
        assert!(
            message.contains("refs.bib") && message.contains("draft.tex"),
            "{message}"
        );
        let again = offer(&mut picker, &draft);
        assert_eq!(accept(&mut picker, &again).effect, Some(PickerEffect::ReopenLibrary {}));
        assert_eq!(titles(&reopen(&mut picker).state), ["Island Atlas"]);
    }
}

#[test]
fn a_different_document_in_the_same_app_cannot_take_the_confirmation_or_reload() {
    for reload in [false, true] {
        let rig = Switching::new();
        let mut picker = rig.picker();
        let open = |identity: &str, reload: bool| {
            json!({
                "language":"en-US","app":"org.example.Ink","resume":true,"summoned":false,"reload":reload,
                "history_document":{"name":"Draft.tex","identity":identity.repeat(64)}
            })
        };
        picker.call(ShellMethod::Open, open("a", false));
        rig.file("refs.bib", HARBOUR);
        let shown = offer(&mut picker, &rig.file("draft.tex", r"\bibliography{refs}"));
        assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
        if reload {
            assert_eq!(picker.open_with(open("a", false)).1.libraries[0].name, "refs.bib");
        }
        let declined: PickerOpenResult =
            serde_json::from_value(picker.call(ShellMethod::Open, open("b", reload))).unwrap();
        assert!(declined.libraries.is_empty());
        assert!(declined.state.screen.notice.unwrap().text.contains("changed"));
        assert_eq!(
            settings::load(&rig.settings).settings.device.document_libraries.len(),
            usize::from(reload)
        );
    }
}

fn latex_over_pandoc(rig: &Switching) -> (Switcher<'_>, Value) {
    let mut picker = rig.picker();
    let mut open = json!({"language":"en-US","app":"org.example.Ink","resume":true,"summoned":false});
    picker.call(ShellMethod::Open, open.clone());
    let app = picker.picker.target.clone().unwrap();
    picker
        .picker
        .owner()
        .change(|saved| {
            saved.remember_app_output(&app, "pandoc".into());
            Ok::<_, settings::SettingsError>(())
        })
        .unwrap();
    picker.call(ShellMethod::Open, open.clone());
    rig.file("refs.bib", HARBOUR);
    let shown = offer(&mut picker, &rig.file("draft.tex", r"\bibliography{refs}"));
    assert!(shows_command(&shown));
    assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
    assert_eq!(picker.open_with(open.clone()).1.state.format.as_deref(), Some("cite"));
    assert_eq!(settings::load(&rig.settings).settings.app_output(&app), Some("pandoc"));
    open["reload"] = json!(true);
    (picker, open)
}

#[test]
fn making_an_existing_or_new_default_overrides_the_document_format_and_survives_reload() {
    for (choice, text, add_to_shelf) in [("pandoc", "[@atlas]", false), ("typst", "@atlas", true)] {
        let rig = Switching::new();
        let (mut picker, reload) = latex_over_pandoc(&rig);
        let read = picker.call(ShellMethod::Format, json!({}));
        assert_eq!(read["format"], "cite");
        assert_eq!(read["format_scope"]["format"], "pandoc");
        let found = type_in(&mut picker, "Atlas");
        assert_eq!(found.screen.preview.unwrap().text, r"\cite{atlas}");
        if add_to_shelf {
            picker.act(add());
        }
        let chosen: PickerState = serde_json::from_value(picker.call(
            ShellMethod::ChangeFormat,
            json!({"action":"remember","format":choice,"expected":read["format_scope"]}),
        ))
        .unwrap();
        assert_eq!(chosen.format.as_deref(), Some(choice));
        assert!(!chosen.format_held);
        assert_eq!(chosen.screen.preview.unwrap().text, text);

        let reopened = picker.open_with(reload).1;
        assert_eq!(reopened.libraries[0].name, "refs.bib");
        assert_eq!(reopened.state.format.as_deref(), Some(choice));
        assert!(!reopened.state.format_held);
        assert_eq!(titles(&reopened.state).len(), usize::from(add_to_shelf));
        assert_eq!(deliver(&mut picker, &reopened.state), text);
    }
}

#[test]
fn reload_respects_both_a_one_time_choice_and_a_return_to_the_saved_format() {
    let rig = Switching::new();
    let (mut picker, reload) = latex_over_pandoc(&rig);
    type_in(&mut picker, "Atlas");
    picker.act(add());
    picker.act(PickerIntent::UseFormat {
        id: Some("typst".into()),
    });
    assert_eq!(picker.call(ShellMethod::Format, json!({}))["format"], "typst");
    let once = picker.open_with(reload.clone()).1;
    assert_eq!(once.libraries[0].name, "refs.bib");
    assert!(once.state.format_held);
    assert_eq!(once.state.screen.preview.unwrap().text, "@atlas");
    let usual = picker.act(PickerIntent::UseFormat { id: None });
    assert!(!usual.format_held);
    assert_eq!(usual.format.as_deref(), Some("pandoc"));
    let reopened = picker.open_with(reload).1;
    assert_eq!(reopened.libraries[0].name, "refs.bib");
    assert_eq!(titles(&reopened.state), ["Island Atlas"]);
    assert_eq!(deliver(&mut picker, &reopened.state), "[@atlas]");
}

fn shortcut(url: &str) -> Value {
    json!({
        "language":"en-US", "app":"org.example.Ink", "summoned":true, "resume":true,
        "presentation":{"foreground_document":url}
    })
}

fn confirmed(rig: &Switching) -> String {
    let path = rig.file("First draft.tex", r"\bibliography{refs}");
    rig.file("refs.bib", HARBOUR);
    let mut picker = rig.picker();
    let url = url::Url::from_file_path(&path).unwrap().to_string();
    picker.call(
        ShellMethod::Open,
        json!({"language":"en-US", "app":"org.example.Ink", "summoned":true, "resume":true}),
    );
    let shown = offer(&mut picker, &path);
    assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
    let opened = picker
        .open_with(json!({
            "language":"en-US", "app":"org.example.Ink", "resume":true, "summoned":false
        }))
        .1;
    assert_eq!(opened.libraries[0].name, "refs.bib");
    assert!(
        !std::fs::read_to_string(&rig.settings)
            .unwrap()
            .contains("First draft.tex")
    );
    url
}

#[test]
fn foreground_offers_the_confirmed_pair_again_without_switching() {
    let rig = Switching::new();
    let url = confirmed(&rig);
    rig.file("First draft.tex", "More text.\n\\bibliography{refs}");
    let mut picker = rig.picker();
    let (wake, ready) = std::sync::mpsc::channel();
    picker.picker.services.wake_changes = Arc::new(move || {
        let _ = wake.send(());
    });
    picker.call(ShellMethod::ChangesSubscribe, json!({}));
    let opened: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, shortcut(&url))).unwrap();
    assert!(opened.libraries.is_empty());
    assert!(opened.state.suggestion.is_none() && opened.state.suggestion_pending);
    let until = Instant::now() + Duration::from_secs(5);
    let row = loop {
        ready
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .unwrap();
        if let Some(row) = picker.picker.drain_changes().into_iter().find_map(|change| {
            if let Event::Suggestion { suggestion } = change.event {
                assert_eq!(change.revision, opened.state.revision);
                Some(suggestion.unwrap())
            } else {
                None
            }
        }) {
            break row;
        }
    };
    assert_eq!(row.kind, PickerSuggestionKind::DocumentLibrary);
    assert!(row.excerpt.contains("again"));
    assert_eq!(row.title, "refs.bib");
    assert_eq!(
        accept(&mut picker, &opened.state).effect,
        Some(PickerEffect::ReopenLibrary {})
    );
    let opened = picker
        .open_with(json!({
            "language":"en-US", "app":"org.example.Ink", "resume":true, "summoned":false
        }))
        .1;
    assert_eq!(opened.libraries[0].name, "refs.bib");
    assert!(settings::load(&rig.settings).settings.portable.library.is_none());
}

#[test]
fn foreground_rejects_wrong_sources_paths_and_changed_declarations() {
    let rig = Switching::new();
    let url = confirmed(&rig);
    let mut picker = rig.picker();
    for bad in [
        url.replace("file:///", "file://server/"),
        url.replace("file:///", "https://example.invalid/"),
        url.replace("file:///", "file:////"),
        url.replace("First", "other/../First"),
        format!("{url}#fragment"),
        format!("{url}?query"),
        rig.file("First draft.tex", r"\bibliography{refs}"),
        url::Url::from_file_path(rig.file("Two.tex", r"\bibliography{refs,more}"))
            .unwrap()
            .to_string(),
        url::Url::from_file_path(rig.file("Gone.tex", r"\bibliography{missing}"))
            .unwrap()
            .to_string(),
    ] {
        assert!(picker.call(ShellMethod::Open, shortcut(&bad))["state"]["suggestion"].is_null());
    }
    for (field, value) in [
        ("summoned", json!(false)),
        ("reload", json!(true)),
        ("app", Value::Null),
        ("writer_token", json!("not-a-launch")),
        ("site", json!("example.invalid")),
        ("presentation", Value::Null),
    ] {
        let mut open = shortcut(&url);
        open[field] = value;
        open["history_document"] = json!({"name":"First draft.tex","identity":"a".repeat(64)});
        assert!(
            picker.call(ShellMethod::Open, open)["state"]["suggestion"].is_null(),
            "{field}"
        );
    }
    let mut request: PickerOpenRequest = serde_json::from_value(shortcut(&url)).unwrap();
    request.editor = Some("editor".into());
    assert!(document::foreground_document(&mut request, Some(&settings::load(&rig.settings).settings)).is_none());
    let mut pane = shortcut(&url);
    pane["presentation"]["word_pane"] = json!(true);
    let mut request: PickerOpenRequest = serde_json::from_value(pane).unwrap();
    assert!(document::foreground_document(&mut request, Some(&settings::load(&rig.settings).settings)).is_none());
    rig.file("new.bib", HARBOUR);
    rig.file("First draft.tex", r"\bibliography{new}");
    assert!(picker.call(ShellMethod::Open, shortcut(&url))["state"]["suggestion"].is_null());
    let manual = offer(&mut picker, &rig.file("First draft.tex", r"\bibliography{new}"));
    assert_eq!(manual.suggestion.unwrap().title, "new.bib");
}

#[test]
fn foreground_yields_to_typing_a_draft_and_withdrawn_approval() {
    let rig = Switching::new();
    let url = confirmed(&rig);
    let mut picker = rig.picker();
    let opened: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, shortcut(&url))).unwrap();
    assert!(opened.state.suggestion.is_some());
    picker.call(
        ShellMethod::SettingsChange,
        json!(SettingsChangeRequest::ClearHistory {}),
    );
    assert!(
        settings::load(&rig.settings)
            .settings
            .device
            .document_libraries
            .is_empty()
    );
    let withdrawn = accept(&mut picker, &opened.state);
    assert!(withdrawn.suggestion.is_none() && withdrawn.effect.is_none());
    // Forgotten, so the document is new again.
    let anew = picker.call(ShellMethod::Open, shortcut(&url));
    let excerpt = anew["state"]["suggestion"]["excerpt"].as_str().unwrap();
    assert!(!excerpt.contains("again"), "{excerpt}");

    let rig = Switching::new();
    let url = confirmed(&rig);
    let mut picker = rig.picker();
    picker.choose(&rig.file("open.bib", "@book{fen,title={River maps}}"));
    let opening: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, shortcut(&url))).unwrap();
    assert!(opening.libraries[0].condition == PickerLibraryCondition::Loading);
    type_in(&mut picker, "River");
    type_in(&mut picker, "");
    let read = picker.loaded.recv_timeout(Duration::from_secs(5)).unwrap();
    let ready = picker.picker.complete_library(read).unwrap();
    assert!(ready.state.query.is_empty() && ready.state.suggestion.is_none());
    let offered = picker.open_with(shortcut(&url)).1;
    assert!(offered.state.suggestion.is_some());
    assert_eq!(offered.libraries[0].name, "open.bib");
    let typed = type_in(&mut picker, "River");
    assert!(typed.suggestion.is_none());
    assert!(accept(&mut picker, &offered.state).effect.is_none());
    picker.act(add());
    picker.act(PickerIntent::Dismiss);
    let resumed = picker.open_with(shortcut(&url)).1;
    assert_eq!(titles(&resumed.state), ["River maps"]);
    assert!(resumed.state.suggestion.is_none());
}

#[test]
fn no_foreground_offer_when_the_library_and_effective_format_both_match() {
    let rig = Switching::new();
    let url = confirmed(&rig);
    let mut picker = rig.picker();
    let request: PickerOpenRequest = serde_json::from_value(shortcut(&url)).unwrap();
    let app = crate::picker::open_destination(&request).unwrap();
    for (file, format, expected) in [
        ("refs.bib", "cite", false),
        ("refs.bib", "pandoc", true),
        ("other.bib", "cite", true),
    ] {
        picker.choose(&rig.file(file, HARBOUR));
        picker
            .picker
            .owner()
            .change(|saved| {
                saved.remember_app_output(&app, format.into());
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap();
        let opened = picker.open_with(shortcut(&url)).1;
        assert_eq!(opened.libraries[0].name, file);
        assert_eq!(opened.state.format.as_deref(), Some(format));
        assert_eq!(opened.state.suggestion.is_some(), expected);
    }
}

#[test]
fn disabled_history_still_allows_a_manual_choice_without_remembering_it() {
    let rig = Switching::new();
    let url = confirmed(&rig);
    let mut picker = rig.picker();
    picker.call(ShellMethod::SettingsChange, json!(history_off()));
    let opened: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, shortcut(&url))).unwrap();
    assert!(opened.state.suggestion.is_none() && !opened.state.suggestion_pending);
    let shown = offer(&mut picker, &rig.file("First draft.tex", r"\bibliography{refs}"));
    assert!(!shown.suggestion.as_ref().unwrap().excerpt.contains("again"));
    assert_eq!(accept(&mut picker, &shown).effect, Some(PickerEffect::ReopenLibrary {}));
    let opened = picker
        .open_with(json!({
            "language":"en-US", "app":"org.example.Ink", "resume":true, "summoned":false
        }))
        .1;
    assert_eq!(opened.libraries[0].name, "refs.bib");
    let saved = settings::load(&rig.settings).settings;
    assert!(!saved.portable.recent_citations());
    assert!(saved.device.document_libraries.is_empty());
}

#[test]
fn a_slow_foreground_read_is_cancelled_on_typing_dismissal_or_a_new_opening() {
    let rig = Switching::new();
    let mut picker = rig.picker();
    picker.choose(&rig.file("open.bib", HARBOUR));
    for intent in [
        Some(PickerIntent::Type { query: "Atlas".into() }),
        Some(PickerIntent::DismissSuggestion),
        Some(PickerIntent::Dismiss),
        None,
    ] {
        picker.open(false);
        let (started, waiting) = std::sync::mpsc::channel();
        let (release, held) = std::sync::mpsc::channel();
        assert!(picker.picker.session.read_document(move |cancel| {
            started.send(cancel.clone()).unwrap();
            let _ = held.recv_timeout(Duration::from_secs(5));
            None
        }));
        let cancel = waiting.recv_timeout(Duration::from_secs(5)).unwrap();
        if let Some(intent) = intent {
            picker.act(intent);
        } else {
            picker.open(false);
        }
        assert!(cancel.is_cancelled());
        release.send(()).unwrap();
        assert!(picker.picker.session.take_suggestion().is_none());
    }
}

#[test]
fn a_new_document_in_front_offers_its_own_library_and_switches_only_on_a_press() {
    let rig = Switching::new();
    let path = rig.file("Fresh.tex", r"\bibliography{refs}");
    rig.file("refs.bib", HARBOUR);
    let url = url::Url::from_file_path(&path).unwrap().to_string();
    let mut picker = rig.picker();
    let opened: PickerOpenResult = serde_json::from_value(picker.call(ShellMethod::Open, shortcut(&url))).unwrap();
    let card = opened.state.suggestion.as_ref().unwrap();
    assert_eq!(
        (card.kind, card.title.as_str()),
        (PickerSuggestionKind::DocumentLibrary, "refs.bib")
    );
    assert!(card.excerpt.contains("Fresh.tex") && !card.excerpt.contains("again"));
    assert!(opened.libraries.is_empty());
    let remembered = || settings::load(&rig.settings).settings.device.document_libraries.len();
    assert_eq!(remembered(), 0);
    assert_eq!(
        accept(&mut picker, &opened.state).effect,
        Some(PickerEffect::ReopenLibrary {})
    );
    let opened = picker
        .open_with(json!({
            "language":"en-US", "app":"org.example.Ink", "resume":true, "summoned":false
        }))
        .1;
    assert_eq!(opened.libraries[0].name, "refs.bib");
    assert_eq!(remembered(), 1);
}

#[test]
fn a_new_document_left_alone_stops_asking() {
    let rig = Switching::new();
    let path = rig.file("Left alone.tex", r"\bibliography{refs}");
    rig.file("refs.bib", HARBOUR);
    let url = url::Url::from_file_path(&path).unwrap().to_string();
    let mut picker = rig.picker();
    for expected in [true, true, true, false, false] {
        let opened = picker.call(ShellMethod::Open, shortcut(&url));
        assert_eq!(!opened["state"]["suggestion"].is_null(), expected);
        picker.act(PickerIntent::DismissSuggestion);
    }
    // The person can still choose it.
    assert!(offer(&mut picker, &path).suggestion.is_some());
    picker.call(ShellMethod::SettingsChange, json!(history_off()));
    let other = rig.file("Another.tex", r"\bibliography{refs}");
    let url = url::Url::from_file_path(&other).unwrap().to_string();
    assert!(picker.call(ShellMethod::Open, shortcut(&url))["state"]["suggestion"].is_null());
}
