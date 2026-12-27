use super::super::tests::{act, ready_library, scope, session, two_books};
use super::*;
use crate::picker::PickerOpening;
use ibis_core::contract::picker::PickerActionId;
use serde_json::json;

fn drafts_in(directory: &tempfile::TempDir) -> Drafts {
    Drafts::beside(&directory.path().join("settings.json"))
}

#[test]
fn a_citation_saved_by_one_engine_comes_back_in_another() -> io::Result<()> {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale 12"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let fen = state.citation[1].row.id.clone();
    act(&mut picker, &engine, json!({"intent":"reorder","item":fen,"step":-1}));
    let draft = picker.draft();
    assert_eq!(draft.items.len(), 2);
    assert!(draft.keep_order);

    let directory = tempfile::tempdir()?;
    drafts_in(&directory).save(None, &draft)?;
    let saved = fs::read_to_string(directory.path().join("picker-draft.json"))?;
    assert!(!saved.contains("vale 12"), "the typed search is never saved");
    let loaded = drafts_in(&directory).load(None).map(|(draft, _)| draft);
    assert_eq!(loaded.as_ref(), Some(&draft));

    let mut restarted = session(&engine, "apa");
    let state = restarted.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        loaded.map(Into::into),
    );
    let cited: Vec<_> = state.citation.iter().map(|entry| entry.row.id.clone()).collect();
    assert_eq!(
        cited,
        draft.items.iter().map(|kept| kept.item.clone()).collect::<Vec<_>>()
    );
    assert!(state.citation.iter().all(|entry| entry.added));
    assert!(state.keep_order);
    assert!(
        state
            .citation
            .iter()
            .any(|entry| entry.note.as_deref() == Some("p. 12"))
    );
    assert!(!state.can_undo);
    Ok(())
}

#[test]
fn warm_reopen_retains_the_search_and_details_until_the_boundary() {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"see vale 12"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    act(&mut picker, &engine, json!({"intent":"type","query":"i"}));
    let state = act(&mut picker, &engine, json!({"intent":"move","step":1}));
    let highlight = state.highlight.expect("the second match is highlighted");
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
    assert!(
        picker.take_resume_at(false, at).is_none(),
        "open work needs a dismissal"
    );

    picker.dismiss_at(at);
    let resume = picker.take_resume_at(false, at + Duration::from_secs(179));
    let reopened = picker.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        resume,
    );
    assert_eq!(reopened.resumed.as_deref(), Some("Where you left off, 2 minutes ago"));
    assert!(reopened.screen.notice.is_none());
    assert_eq!(reopened.query, "i");
    assert_eq!(reopened.highlight, Some(highlight));
    let entry = reopened.citation.iter().find(|entry| entry.added).unwrap();
    assert_eq!(entry.note.as_deref(), Some("p. 12"));
    assert_eq!(entry.details.prefix.as_deref(), Some("see"));

    picker.dismiss_at(at);
    picker.dismiss_at(at + Duration::from_secs(1));
    assert!(picker.take_resume_at(false, at + KEPT_FOR).is_none());

    picker.dismiss_at(at);
    assert!(
        picker
            .take_resume_at(false, at + KEPT_FOR - Duration::from_millis(1))
            .is_some()
    );
    let cleared = act(&mut picker, &engine, json!({"intent":"start-over"}));
    assert!(cleared.query.is_empty() && !cleared.citation.iter().any(|entry| entry.added));
    assert!(cleared.resumed.is_none());
    picker.dismiss_at(at);
    assert!(
        picker.take_resume_at(false, at).is_none(),
        "a fresh picker has no draft"
    );
}

#[test]
fn escape_keeps_the_citation_and_start_over_can_be_undone() {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    for query in ["lanterns", "fen"] {
        act(&mut picker, &engine, json!({"intent":"type","query":query}));
        act(&mut picker, &engine, json!({"intent":"add"}));
    }
    let entry = picker.state(&engine).citation[1].clone();
    act(
        &mut picker,
        &engine,
        json!({"intent":"details","target":entry.edit_target,
            "details":{"locator":{"term":"page","value":"12"}}}),
    );
    act(&mut picker, &engine, json!({"intent":"toggle-keep-order"}));
    let built = picker.draft();
    assert_eq!(built.items.len(), 2);
    assert!(built.items[0].details.locator.is_some() && built.keep_order);

    // Escape clears the search, then closes: the order every shell follows.
    act(&mut picker, &engine, json!({"intent":"type","query":"lan"}));
    act(&mut picker, &engine, json!({"intent":"clear-search"}));
    act(&mut picker, &engine, json!({"intent":"dismiss"}));
    let resume = picker.take_resume(false);
    let another_app = PickerOpening {
        target_app: Some(ibis_core::destination::AppId {
            system: crate::SYSTEM,
            id: "invented.editor".into(),
        }),
        ..ready_library()
    };
    let reopened = picker.open(
        &engine,
        another_app,
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        resume,
    );
    assert!(reopened.resumed.is_some());
    assert_eq!(picker.draft(), built);
    // What Return would insert is in the citation and on the button, not only in a line that can be missed.
    let screen = &reopened.screen;
    assert!(screen.delivery_plan.title.contains("2 References"));
    let preview = &screen.preview.as_ref().unwrap().text;
    assert!(preview.contains("Vale") && preview.contains("Fen"), "{preview}");
    let next = act(&mut picker, &engine, json!({"intent":"type","query":"lanterns"}));
    let count = next.citation.len();
    assert!(count >= 2 && next.screen.delivery_plan.title.contains(&format!("{count} References")));
    act(&mut picker, &engine, json!({"intent":"clear-search"}));

    let cleared = act(&mut picker, &engine, json!({"intent":"start-over"}));
    assert!(picker.draft().is_empty() && cleared.can_undo);
    let notice = cleared.screen.notice.unwrap();
    assert_eq!(
        (notice.text.as_str(), notice.command),
        ("Citation cleared.", Some(PickerActionId::Undo))
    );
    act(&mut picker, &engine, json!({"intent":"undo"}));
    assert_eq!(picker.draft(), built);
}

#[test]
fn a_reference_the_open_library_lacks_stays_in_the_draft_and_the_picker_says_so() {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let mut draft = picker.draft();
    let mut gone = draft.items[0].clone();
    gone.item.key = "not-in-this-library".into();
    draft.items.insert(0, gone);
    let items = draft.items.clone();
    draft.held = Some("not-a-format".into());

    let mut restarted = session(&engine, "apa");
    let state = restarted.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        Some(draft.into()),
    );
    assert_eq!(state.citation.len(), 1);
    assert_eq!(restarted.draft().held, None, "a format Ibis does not offer is dropped");
    assert_eq!(restarted.draft().items, items);
    let said = |state: &ibis_core::contract::picker::PickerState| state.screen.notice.as_ref().map(|n| n.text.clone());
    assert_eq!(said(&state).as_deref(), Some("1 paper isn’t in the open library."));
    let cleared = act(&mut restarted, &engine, json!({"intent":"start-over"}));
    assert!(restarted.draft().is_empty() && said(&cleared).as_deref() == Some("Citation cleared."));
    act(&mut restarted, &engine, json!({"intent":"undo"}));
    assert_eq!(restarted.draft().items, items);

    // Over another app it says this first: Return would leave the reference out.
    let app = |id: &str| {
        Some(ibis_core::destination::AppId {
            system: ibis_core::destination::System::Windows,
            id: id.into(),
        })
    };
    let state = session(&engine, "apa").open(
        &engine,
        PickerOpening {
            target_app: app("other.exe"),
            ..ready_library()
        },
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        Some(PickerResume {
            dismissed_for: Some(std::time::Duration::from_secs(1)),
            destination: app("first.exe"),
            ..restarted.draft().into()
        }),
    );
    assert_eq!(said(&state).as_deref(), Some("1 paper isn’t in the open library."));
}

#[test]
fn a_paper_repeated_on_purpose_comes_back_twice() {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    let state = act(&mut picker, &engine, json!({"intent":"add"}));
    let occurrence = state.citation[0].edit_target.occurrence;
    act(&mut picker, &engine, json!({"intent":"repeat","occurrence":occurrence}));
    let draft = picker.draft();
    assert_eq!(draft.items.len(), 2);
    assert_eq!(draft.items[0], draft.items[1]);

    let mut reopened = session(&engine, "apa");
    let state = reopened.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        Some(draft.clone().into()),
    );
    assert_eq!(state.citation.iter().filter(|entry| entry.added).count(), 2);
    assert_eq!(reopened.draft(), draft);
}

#[test]
fn two_pickers_saving_at_once_keep_the_citations_of_both_libraries() {
    let (_library, engine) = two_books();
    let snapshot = engine.snapshot().unwrap();
    let record = snapshot.objects()[0].object.as_record().unwrap();
    let kept = KeptItem {
        item: record.id.clone(),
        work: ConfirmedWork::read(record),
        details: PickerDetails::default(),
        page_proposed: false,
        origin: Default::default(),
    };
    let directory = tempfile::tempdir().unwrap();
    let libraries = ["harbour.bib", "river.bib"].map(|name| LibrarySetting::Bibtex(name.into()));
    for round in 0..40 {
        let draft = PickerDraft {
            items: vec![kept.clone()],
            keep_order: false,
            held: Some(round.to_string()),
            waiting: None,
        };
        let together = std::sync::Barrier::new(libraries.len());
        std::thread::scope(|scope| {
            for library in &libraries {
                scope.spawn(|| {
                    let drafts = drafts_in(&directory);
                    together.wait();
                    drafts.save(Some(library), &draft).unwrap();
                });
            }
        });
        for library in &libraries {
            let saved = drafts_in(&directory).load(Some(library)).map(|(saved, _)| saved);
            assert_eq!(saved.as_ref(), Some(&draft), "round {round}, {library:?}");
        }
    }
}

#[test]
fn an_empty_or_stale_draft_leaves_nothing_behind() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let drafts = drafts_in(&directory);
    let path = directory.path().join("picker-draft.json");
    drafts.save(None, &PickerDraft::default())?;
    assert!(!path.exists());

    let stale =
        r#"{"version":3,"drafts":[{"library":null,"at_ms":1,"draft":{"items":[],"keep_order":false,"held":null}}]}"#;
    fs::write(&path, stale)?;
    assert_eq!(drafts.load(None), None, "a draft older than ten minutes is ignored");
    drafts.save(None, &PickerDraft::default())?;
    assert!(!path.exists(), "a delivered or emptied citation removes the file");

    fs::write(&path, "not json")?;
    assert_eq!(drafts.load(None), None);
    Ok(())
}

#[test]
fn turning_recent_citations_off_removes_the_draft() -> io::Result<()> {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"fen"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let directory = tempfile::tempdir()?;
    let settings = directory.path().join("settings.json");
    drafts_in(&directory).save(None, &picker.draft())?;
    crate::recents::clear_disabled(&settings)?;
    assert!(
        drafts_in(&directory).load(None).is_some(),
        "Recent citations is on by default"
    );
    fs::write(&settings, r#"{"schema_version":2,"recent_citations":false}"#)?;
    crate::recents::clear_disabled(&settings)?;
    assert!(!directory.path().join("picker-draft.json").exists());
    Ok(())
}

#[test]
fn a_draft_never_brings_back_another_work_under_the_same_key() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().canonicalize().unwrap().join("refs.bib");
    let library = |fields: &str| {
        fs::write(&path, format!("@book{{vale2024,{fields}}}\n")).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &crate::Cancellation::default()).unwrap();
        engine
    };
    let engine = library("title={Imaginary lanterns},author={Vale, Mira},year={2024},doi={10.5555/lanterns}");
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"lanterns 37"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let draft = picker.draft();
    assert_eq!(draft.items.len(), 1);
    let kept = draft.clone();

    let engine = library("title={Invented bridges},author={Fen, Tavi},year={1998},doi={10.5555/bridges}");
    let mut again = session(&engine, "apa");
    let state = again.open(
        &engine,
        ready_library(),
        scope("apa"),
        Vec::new(),
        ibis_core::contract::Language::English,
        Some(draft.into()),
    );
    assert!(state.citation.is_empty());
    let notice = state.screen.notice.as_ref().map(|notice| notice.text.as_str());
    assert_eq!(notice, Some("1 paper isn’t in the open library."));
    assert_eq!(again.draft().items, kept.items, "it comes back with its library");
    assert_eq!(
        again.reopen_last(&engine, kept.clone()).err().map(|error| error.code),
        Some(ibis_core::contract::ErrorCode::NotFound)
    );

    // A corrected title is the same work.
    let engine = library("title={Imaginary lanterns of the north},author={Vale, Mira},year={2024}");
    let state = session(&engine, "apa").reopen_last(&engine, kept).unwrap();
    assert_eq!(state.citation[0].note.as_deref(), Some("p. 37"));
}

#[test]
fn a_missing_custom_style_stays_with_the_draft() {
    let (_library, engine) = two_books();
    let mut picker = session(&engine, "apa");
    act(&mut picker, &engine, json!({"intent":"type","query":"vale"}));
    act(&mut picker, &engine, json!({"intent":"add"}));
    let mut draft = picker.draft();
    let id = "custom-0123456789abcdef0123456789abcdef";
    draft.held = Some(id.into());
    picker.restore_citation(&engine, draft);
    assert_eq!(picker.draft().held.as_deref(), Some(id));
    assert!(picker.state(&engine).screen.preview.is_none());
}
