#![cfg(test)]
use ibis_core::contract::*;
use ibis_engine::settings::{Settings, writings};
use ibis_engine::{
    Cancellation, Engine, KeyCheck, ProjectAssessmentState as Assessment, SourceCapability, request::KeyCitationRequest,
};
use serde_json::json;
use std::sync::Arc;

fn engine() -> Engine {
    let id = ItemRef {
        library: LibraryId::digest(b"invented-writing"),
        key: "book".into(),
    };
    let object = LibraryObject::Record(Record {
        id, added_at: None,
        csl: serde_json::from_value(json!({"type":"book","title":"Invented Atlas","author":[{"family":"Vale","given":"Ada"}],"issued":{"date-parts":[[2024]]}})).unwrap(),
        citation_keys: vec![CitationKey { value: "vale2024".into(), source: CitationKeySource::Bibtex }],
        aliases: vec![], warnings: vec![], identifiers: vec![],
    });
    Engine::from_snapshot(Arc::new(Snapshot::new(vec![object]).unwrap()))
}

#[test]
fn a_writing_without_a_bibliography_cites_without_requesting_setup() {
    let engine = engine();
    let writing = writings::create(
        &mut Settings::default(),
        "Atlas".into(),
        OutputSpec::Key {
            syntax: "pandoc".into(),
            command: None,
        },
        None,
    )
    .unwrap();
    let request: KeyCitationRequest =
        serde_json::from_value(json!({"keys":[{"key":"vale2024"}],"output":{"kind":"csl","style":"apa"}})).unwrap();
    let normal = engine
        .cite_writing_keys(&writing, &request, &Cancellation::default())
        .unwrap();
    assert_eq!(normal.citation.text, "[@vale2024]");
    assert!(normal.bibliography.is_none());
    let strict = engine
        .cite_writing_keys(
            &writing,
            &KeyCitationRequest {
                strict: true,
                ..request
            },
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(
        strict,
        EngineError::because(ErrorCode::BadInput, ErrorReason::StrictCitation)
    );
}

#[test]
fn one_explicit_writing_controls_output_and_checks_its_bibliography() {
    let engine = engine();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("refs.bib");
    std::fs::write(
        &path,
        "@book{vale2024,title={Invented Atlas},author={Vale, Ada},year={2024}}\n",
    )
    .unwrap();
    let mut settings = Settings::default();
    let writing = writings::create(
        &mut settings,
        "Atlas".into(),
        OutputSpec::Key {
            syntax: "latex".into(),
            command: Some("cite".into()),
        },
        Some(path),
    )
    .unwrap();
    let request: KeyCitationRequest =
        serde_json::from_value(json!({"keys":[{"key":"vale2024"}],"output":{"kind":"csl","style":"apa"}})).unwrap();
    let result = engine
        .cite_writing_keys(&writing, &request, &Cancellation::default())
        .unwrap();
    assert_eq!(result.citation.text, "\\cite{vale2024}");
    assert_eq!(result.name, writing.name);
    assert!(matches!(
        result.bibliography.as_ref().unwrap().keys[0].check,
        KeyCheck::In { .. }
    ));
    let json = serde_json::to_string(&result).unwrap();
    assert!(!json.contains(directory.path().to_str().unwrap()));
    let mut newer = serde_json::to_value(&result).unwrap();
    newer["added"] = json!(true);
    assert_eq!(
        serde_json::from_value::<ibis_engine::WritingCitation>(newer).unwrap(),
        result
    );
    let ordinary = engine
        .cite_keys_checked(&request, &Cancellation::default())
        .unwrap()
        .value;
    assert!(ordinary.text.contains("Vale"));
    let evidence = result.citation.receipt.as_ref().unwrap().project.as_ref().unwrap();
    assert!(!evidence.revision.is_empty());
    assert!(evidence.bibliography.is_some());
    assert!(evidence.checked_at_ms.unwrap() > 0);
    let mut renamed = writing.clone();
    renamed.name = "Revised Atlas".into();
    let renamed = engine
        .cite_writing_keys(&renamed, &request, &Cancellation::default())
        .unwrap();
    assert_ne!(
        renamed.citation.receipt.unwrap().project.unwrap().revision,
        evidence.revision
    );
    let strict = KeyCitationRequest {
        strict: true,
        ..request
    };
    assert!(
        engine
            .cite_writing_keys(&writing, &strict, &Cancellation::default())
            .is_ok()
    );
    std::fs::remove_file(writing.bibliography.as_ref().unwrap()).unwrap();
    assert_eq!(
        engine
            .cite_writing_keys(&writing, &strict, &Cancellation::default())
            .unwrap_err(),
        EngineError::because(ErrorCode::BadInput, ErrorReason::StrictCitation)
    );
    let unverified = engine
        .cite_writing_keys(
            &writing,
            &KeyCitationRequest {
                strict: false,
                ..strict
            },
            &Cancellation::default(),
        )
        .unwrap();
    assert_eq!(unverified.citation.text, "\\cite{vale2024}");
    let evidence = unverified.citation.receipt.unwrap().project.unwrap();
    assert_eq!(evidence.bibliography, None);
    assert_eq!(evidence.checked_at_ms, None);
}

fn engine_with_doi() -> Engine {
    let engine = engine();
    let snapshot = engine.snapshot().unwrap();
    let LibraryObject::Record(mut record) = snapshot.objects()[0].object.clone() else {
        panic!("record");
    };
    record.csl.insert("DOI".into(), json!("10.1000/intended"));
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            record.id.library.clone(),
            LibraryKind::Snapshot,
            SourceCapability::SNAPSHOT,
            Snapshot::new(vec![LibraryObject::Record(record)]).unwrap(),
        ))
        .unwrap();
    engine
}

#[test]
fn a_writing_doi_conflict_never_returns_copyable_key_output() {
    let engine = engine_with_doi();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("refs.bib");
    std::fs::write(&path, "@book{vale2024,title={Other work},doi={10.1000/other}}\n").unwrap();
    let writing = writings::create(
        &mut Settings::default(),
        "Atlas".into(),
        OutputSpec::Preset { name: "pandoc".into() },
        Some(path),
    )
    .unwrap();
    let request: KeyCitationRequest =
        serde_json::from_value(json!({"keys":[{"key":"vale2024"}],"output":{"kind":"key","syntax":"pandoc"}})).unwrap();
    let result = engine
        .cite_writing_keys(&writing, &request, &Cancellation::default())
        .unwrap();
    assert!(
        result.citation.copy_content(1).is_none(),
        "a known wrong-work key must never be copied"
    );
}

#[test]
fn an_unreadable_writing_bibliography_is_a_warning() {
    let engine = engine();
    let directory = tempfile::tempdir().unwrap();
    let writing = writings::create(
        &mut Settings::default(),
        "Atlas".into(),
        OutputSpec::Preset { name: "pandoc".into() },
        Some(directory.path().join("unavailable.bib")),
    )
    .unwrap();
    let request: KeyCitationRequest =
        serde_json::from_value(json!({"keys":[{"key":"vale2024"}],"output":{"kind":"key","syntax":"pandoc"}})).unwrap();
    let result = engine
        .cite_writing_keys(&writing, &request, &Cancellation::default())
        .unwrap();
    assert_eq!(result.citation.text, "[@vale2024]");
    assert_eq!(result.assessment.unwrap().state, Assessment::Ready);
    assert_eq!(result.bibliography.unwrap().keys[0].check, KeyCheck::CouldNotCheck);
}

#[test]
#[cfg(unix)]
fn a_project_follows_its_link_again_only_when_its_file_is_chosen_again() {
    use std::os::unix::fs::symlink;
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let (link, real) = (root.join("link.bib"), root.join("real.bib"));
    std::fs::write(&real, "").unwrap();
    let mut settings = Settings::default();
    let format = |name: &str| OutputSpec::Preset { name: name.into() };
    writings::create(&mut settings, "Atlas".into(), format("pandoc"), Some(link.clone())).unwrap();
    // The saved place became a link.
    symlink(&real, &link).unwrap();
    let mut save = |bibliography| {
        writings::update(&mut settings, "Atlas", format("pandoc"), bibliography, None)
            .unwrap()
            .bibliography
            .unwrap()
    };
    assert_eq!(save(writings::Bibliography::Keep), link);
    assert_eq!(save(writings::Bibliography::Choose(link.clone())), real);
}

#[test]
#[cfg(unix)]
fn a_project_saved_through_a_link_by_an_older_ibis_keeps_working() {
    use ibis_engine::ProjectMutation;
    use ibis_engine::settings;
    use std::os::unix::fs::symlink;
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().canonicalize().unwrap();
    let (link, real, moved) = (root.join("Dropbox"), root.join("real"), root.join("CloudStorage"));
    std::fs::create_dir(&real).unwrap();
    std::fs::write(real.join("refs.bib"), "").unwrap();
    symlink(&real, &link).unwrap();
    let path = root.join("settings.json");
    let project = json!({"name": "Atlas", "format": "pandoc", "bibliography": link.join("refs.bib")});
    std::fs::write(&path, json!({"schema_version": 2, "writings": [project]}).to_string()).unwrap();
    let cite = || {
        let engine = engine().with_online_settings(path.clone());
        let loaded = settings::load(&path);
        let writing = writings::find(loaded.cites().unwrap(), "Atlas").unwrap();
        let request: KeyCitationRequest =
            serde_json::from_value(json!({"keys":[{"key":"vale2024"}],"output":{"kind":"csl","style":"apa"}})).unwrap();
        let cited = engine.cite_writing_keys(writing, &request, &Cancellation::default());
        cited.unwrap().bibliography.unwrap().mutation
    };
    assert!(matches!(cite(), Some(ProjectMutation::Appended { .. })));
    assert!(
        std::fs::read_to_string(real.join("refs.bib"))
            .unwrap()
            .contains("vale2024")
    );
    // The real place is kept, so the link can lead elsewhere from now on.
    let saved: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["writings"][0]["bibliography"], json!(real.join("refs.bib")));
    std::fs::remove_file(&link).unwrap();
    std::fs::write(real.join("refs.bib"), "").unwrap();
    assert!(matches!(cite(), Some(ProjectMutation::Appended { .. })));

    // A cloud app moves the folder: nothing is written until the person looks.
    std::fs::write(real.join("refs.bib"), "").unwrap();
    std::fs::rename(&real, &moved).unwrap();
    symlink(&moved, &real).unwrap();
    let Some(ProjectMutation::Refused { problem }) = cite() else {
        panic!("a moved folder was written to");
    };
    let said = ibis_engine::catalogue::problem(&problem, ibis_engine::catalogue::Audience::App);
    assert!(said.contains("Choose the file again"), "{said}");
    let again = writings::Bibliography::Choose(real.join("refs.bib"));
    let chosen = settings::Owner::open(path.clone()).change(|settings| {
        let format = writings::find(settings, "Atlas")?.format.clone();
        writings::update(settings, "Atlas", format, again, None)
    });
    assert_eq!(chosen.unwrap().1.bibliography, Some(moved.join("refs.bib")));
    assert!(matches!(cite(), Some(ProjectMutation::Appended { .. })));
    assert!(
        std::fs::read_to_string(moved.join("refs.bib"))
            .unwrap()
            .contains("vale2024")
    );
}

#[test]
fn settings_contention_and_outside_edits_have_distinct_retryable_diagnostics() {
    use ibis_core::contract::{FocusTarget, Problem, Recovery};
    use ibis_engine::settings::SettingsError;
    for (error, code) in [
        (SettingsError::Busy, "settings-busy"),
        (SettingsError::Changed, "settings-changed"),
    ] {
        let problem = Problem::from(&error);
        assert_eq!(problem.code, code);
        assert_eq!(problem.info.recovery(), Recovery::Retry);
        assert_eq!(problem.info.recovery().focus(), FocusTarget::RecoveryAction);
        let text = ibis_engine::catalogue::problem(&problem, ibis_engine::catalogue::Audience::App);
        assert!(!text.is_empty() && !text.contains("app-settings-error"), "{text}");
    }
}
