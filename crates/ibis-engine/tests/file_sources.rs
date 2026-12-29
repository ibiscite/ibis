#![cfg(test)]
use ibis_core::contract::*;
use ibis_engine::{Cancellation, Engine, Method, request::*};
use serde_json::json;

#[test]
fn file_to_search_to_citation_uses_one_private_source_owner() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@article{demo,title={Synthetic research},author={Researcher, Synthetic},year={2026}}\n",
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    let opened = engine
        .dispatch(Method::Libraries, &json!({"action":"open-file","path":path}), &cancel)
        .unwrap();
    assert_eq!(opened.exit_code, ExitCode::Ok);
    assert!(!opened.data.to_string().contains(dir.path().to_str().unwrap()));
    let hits = engine
        .search(
            &SearchRequest {
                display: None,
                context: None,
                tag: None,
                collection: None,
                interpret_locator: false,
                query: "research".into(),
                limit: 10,
                libraries: None,
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(hits.hits.len(), 1);
    let result = engine
        .cite_keys_checked(
            &KeyCitationRequest {
                keys: vec!["demo".into()],
                output: OutputSpec::Key {
                    syntax: "pandoc".into(),
                    command: None,
                },
                form: CitationForm::Normal,
                strict: false,
                output_locale: None,
                keep_order: false,
            },
            &cancel,
        )
        .unwrap()
        .value;
    assert_eq!(result.copy_content(1).unwrap().text, "[@demo]");
    assert_eq!(engine.libraries().unwrap().libraries.len(), 1);
}

fn open(engine: &Engine, path: &std::path::Path) -> LibraryId {
    let result = engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":path}),
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(result.exit_code, ExitCode::Ok);
    engine.libraries().unwrap().libraries.last().unwrap().id.clone()
}
fn write_record(path: &std::path::Path, key: &str, title: &str) {
    std::fs::write(path, format!("@article{{{key},title={{{title}}},year={{2026}}}}\n")).unwrap();
}

#[test]
fn a_moved_file_keeps_the_cached_reference_and_tells_clients_to_locate_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.bib");
    write_record(&path, "lantern2026", "Invented lantern");
    let engine = Engine::new().unwrap().without_file_watches();
    let id = open(&engine, &path);
    std::fs::rename(&path, dir.path().join("renamed.bib")).unwrap();
    let error = engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":id}),
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(error.reason, Some(ErrorReason::MissingFile));
    let shown = engine
        .show_checked(&ShowRequest {
            item: ItemSelector::Key("lantern2026".into()),
        })
        .unwrap();
    let health = serde_json::to_value(shown.source_health).unwrap();
    assert_eq!(health["findings"][0]["reason"], "missing-file");
    assert_eq!(health["findings"][0]["recovery"]["action"], "locate-file");
    assert_eq!(health["findings"][0]["focus"], "library-picker");
}

#[test]
fn jabref_groups_are_searchable_collections_even_after_a_membership_only_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("jabref.bib");
    let bib = include_str!("../../../fixtures/bibtex/jabref.bib");
    std::fs::write(&path, bib).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let library = open(&engine, &path);
    let cancel = Cancellation::default();
    let search = |query: &str| {
        engine
            .search(&serde_json::from_value(json!({"query":query})).unwrap(), &cancel)
            .unwrap()
            .hits
    };
    let results = search(r#"in:"Estuary maps""#);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].item.object.id().key, "record:reed2026");
    assert_eq!(search(r#"in:"To read""#).len(), 2);
    let snapshot = engine.snapshot().unwrap();
    let group = |name: &str| {
        snapshot
            .objects()
            .iter()
            .find_map(|item| match &item.object {
                LibraryObject::Collection(group) if group.name == name => Some(group),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(group("Estuary maps").parent.as_ref(), Some(&group("Fieldwork").id));

    std::fs::write(&path, bib.replace("Estuary maps, To read", "Estuary maps")).unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"reload","library":library}),
            &cancel,
        )
        .unwrap();
    let results = search(r#"in:"To read""#);
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].item.object.id().key, "record:loam2025");
}
