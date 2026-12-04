use super::tests::{act, ready_library, two_books};
use super::*;
use crate::format::FormatFrom;
use serde_json::json;

fn word_destination() -> AppId {
    AppId::named("com.microsoft.word", System::Macos)
}

fn open(engine: &Engine, scope: PickerFormatScope) -> (PickerSession, PickerState) {
    let mut picker = PickerSession::default();
    picker.open(
        engine,
        PickerOpening {
            target_app: Some(word_destination().id),
            ..ready_library()
        },
        scope,
        Vec::new(),
        Language::English,
        None,
    );
    let state = picker
        .act(
            engine,
            PickerIntent::Presentation {
                presentation: PickerPresentation {
                    target_name: Some("Word".into()),
                    ..PickerPresentation::default()
                },
            },
        )
        .unwrap();
    (picker, state)
}

fn cite(picker: &mut PickerSession, engine: &Engine) -> PickerWhyFormatRequest {
    let state = act(picker, engine, json!({"intent":"type","query":"lanterns p42"}));
    assert!(
        state
            .screen
            .actions
            .iter()
            .any(|action| action.id == PickerActionId::WhyFormat && action.enabled)
    );
    let preview = state.preview.unwrap();
    PickerWhyFormatRequest {
        ticket: preview.ticket,
        content_hash: preview.content_hash,
    }
}

#[test]
fn remembered_format_shows_the_usual_citation_and_how_to_restore_it() {
    let (_dir, engine) = two_books();
    let word = word_destination();
    let mut saved = settings::Settings::default();
    saved.portable.output = Some("apa".into());
    saved.remember_app_output(&word, "chicago-author-date".into());
    let scope = format_scope::for_destination(&saved, Some(&word), None);
    let (mut picker, _) = open(&engine, scope.clone());
    let request = cite(&mut picker, &engine);
    let why = picker.why_format(&engine, request, Cancellation::default()).unwrap();
    assert_eq!(why.title, "Why this format?");
    assert_eq!(
        why.reason,
        "Word uses Chicago (author-date), chosen there. Your format for documents is APA."
    );
    let [current, usual] = why.options.as_slice() else {
        panic!("expected two formats");
    };
    assert!(current.current && !usual.current);
    assert_eq!(current.format, "chicago-author-date");
    assert!(current.make_default.is_none());
    assert_eq!(usual.format, "apa");
    assert_eq!(usual.use_once.as_deref(), Some("apa"));
    let Some(PickerChangeFormatRequest::Forget { expected }) = &usual.make_default else {
        panic!("expected a request to forget Word's format");
    };
    assert_eq!(expected, &scope);
    let chicago = current.text.as_deref().filter(|text| !text.is_empty()).unwrap();
    let apa = usual.text.as_deref().filter(|text| !text.is_empty()).unwrap();
    assert_ne!(chicago, apa);
    assert!(chicago.contains("42") && apa.contains("42"));
}

#[test]
fn remembered_format_distinguishes_a_suggestion_from_a_chosen_usual_format() {
    let (_dir, engine) = two_books();
    let word = word_destination();
    let mut saved = settings::Settings::default();
    saved.remember_app_output(&word, "chicago-author-date".into());
    let scope = format_scope::for_destination(&saved, Some(&word), None);
    let (mut picker, _) = open(&engine, scope);
    let request = cite(&mut picker, &engine);
    let why = picker.why_format(&engine, request, Cancellation::default()).unwrap();
    assert!(why.reason.ends_with("Ibis suggests APA for documents."));
    assert_eq!(why.options[1].label, "Suggested for documents");
}

#[test]
fn suggested_format_can_be_remembered() {
    let (dir, engine) = two_books();
    let word = word_destination();
    let owner = settings::Owner::open(dir.path().join("settings.json"));
    let scope = read_format(&owner, Some(&word), None).unwrap();
    assert_eq!(scope.from, FormatFrom::Suggestion);
    let (mut picker, _) = open(&engine, scope.clone());
    let request = cite(&mut picker, &engine);
    let mut why = picker.why_format(&engine, request, Cancellation::default()).unwrap();
    assert_eq!(why.options.len(), 1);
    let option = why.options.pop().unwrap();
    let request = option.make_default.unwrap();
    assert!(
        matches!(&request, PickerChangeFormatRequest::Remember { expected, format }
        if *expected == scope && *format == option.format)
    );
    let next = change_format(request, &owner, Some(&word), None).unwrap();
    assert_eq!(next.from, FormatFrom::App);
    assert_eq!(next.format.as_deref(), Some(option.format.as_str()));
}

#[test]
fn project_formats_cannot_be_made_default_here() {
    let (_dir, engine) = two_books();
    let word = word_destination();
    let mut saved = settings::Settings::default();
    saved.portable.output = Some("apa".into());
    saved.device.writings.push(settings::writings::Writing {
        name: "Lantern study".into(),
        format: outputs::find("chicago-author-date").unwrap().output.clone(),
        bibliography: None,
    });
    saved
        .device
        .writing_apps
        .insert(crate::app_context::app_key(&word), "Lantern study".into());
    let (mut picker, _) = open(&engine, format_scope::for_destination(&saved, Some(&word), None));
    let request = cite(&mut picker, &engine);
    let why = picker.why_format(&engine, request, Cancellation::default()).unwrap();
    assert!(why.reason.contains("The project Lantern study"));
    assert_eq!(why.options.len(), 2);
    assert!(why.options.iter().all(|option| option.make_default.is_none()));
}

#[test]
fn held_format_offers_return_to_the_destinations_format() {
    let (_dir, engine) = two_books();
    let word = word_destination();
    let mut saved = settings::Settings::default();
    saved.portable.output = Some("apa".into());
    let scope = format_scope::for_destination(&saved, Some(&word), None);
    let (mut picker, _) = open(&engine, scope);
    for held in ["chicago-author-date", "bibtex"] {
        act(&mut picker, &engine, json!({"intent":"use-format","id":held}));
        let request = cite(&mut picker, &engine);
        let why = picker.why_format(&engine, request, Cancellation::default()).unwrap();
        assert!(why.reason.contains("applies to this paste only."));
        let [current, destination] = why.options.as_slice() else {
            panic!("expected two formats");
        };
        assert!(current.current && !destination.current);
        assert_eq!(current.format, held);
        assert_eq!(current.make_default.is_some(), held != "bibtex");
        assert_eq!(destination.format, "apa");
        assert_eq!(destination.use_once, None);
        assert!(destination.make_default.is_none());
    }
}

#[test]
fn a_stale_format_explanation_is_refused() {
    let (_dir, engine) = two_books();
    let scope = format_scope::for_destination(&settings::Settings::default(), None, None);
    let (mut picker, _) = open(&engine, scope);
    let mut request = cite(&mut picker, &engine);
    request.content_hash.clear();
    assert!(matches!(
        picker.why_format(&engine, request, Cancellation::default()),
        Err(SessionError::SnapshotChanged)
    ));
    let request = cite(&mut picker, &engine);
    act(&mut picker, &engine, json!({"intent":"type","query":"bridges"}));
    assert!(matches!(
        picker.why_format(&engine, request, Cancellation::default()),
        Err(SessionError::SnapshotChanged)
    ));
}

#[test]
fn why_format_requires_a_prepared_preview() {
    let (_dir, engine) = two_books();
    let scope = format_scope::for_destination(&settings::Settings::default(), None, None);
    let (_, state) = open(&engine, scope);
    assert!(state.preview.is_none());
    let why = state
        .screen
        .actions
        .iter()
        .find(|action| action.id == PickerActionId::WhyFormat)
        .unwrap();
    assert!(!why.enabled);
    assert!(why.refusal.is_some());
    assert!(why.keys.is_empty());
}
