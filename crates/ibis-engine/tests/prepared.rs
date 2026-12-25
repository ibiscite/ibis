use ibis_core::contract::*;
use ibis_engine::{Cancellation, CitationCommitError, Engine};
use serde_json::json;
use std::sync::Arc;

fn case() -> Result<GoldenCase, Box<dyn std::error::Error>> {
    Ok(serde_json::from_str(include_str!(
        "../../../fixtures/cases/02-pandoc.json"
    ))?)
}

#[test]
fn changed_pick_is_refused_when_copied() -> Result<(), Box<dyn std::error::Error>> {
    let mut case = case()?;
    case.request.output = OutputSpec::Csl { style: "apa".into() };
    let engine = Engine::from_snapshot(Arc::new(case.library.clone()));
    let prepared = engine
        .prepare_citation(&case.request, &Cancellation::default())
        .map_err(|error| format!("{:?}", error.code))?;
    let LibraryObject::Record(mut record) = case.library.objects()[0].object.clone() else {
        return Err("record".into());
    };
    record.csl.insert("title".into(), json!("Changed synthetic title"));
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            record.id.library.clone(),
            ibis_core::contract::LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            Snapshot::new(vec![LibraryObject::Record(record)])?,
        ))
        .map_err(|error| format!("{:?}", error.code))?;
    assert!(matches!(
        engine.recite(&prepared, &Cancellation::default()),
        Err(CitationCommitError::Refused {
            item: 0,
            error: CitationError::ChangedItem
        })
    ));
    Ok(())
}

#[test]
fn key_collision_refuses_keys_but_not_formatted_citations() -> Result<(), Box<dyn std::error::Error>> {
    let mut case = case()?;
    let engine = Engine::from_snapshot(Arc::new(case.library.clone()));
    let key = engine
        .prepare_citation(&case.request, &Cancellation::default())
        .map_err(|_| "prepare")?;
    case.request.output = OutputSpec::Csl { style: "apa".into() };
    let formatted = engine
        .prepare_citation(&case.request, &Cancellation::default())
        .map_err(|_| "prepare")?;
    let LibraryObject::Record(mut other) = case.library.objects()[0].object.clone() else {
        return Err("record".into());
    };
    other.id.library = LibraryId::digest(b"another synthetic library");
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            other.id.library.clone(),
            ibis_core::contract::LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            Snapshot::new(vec![LibraryObject::Record(other)])?,
        ))
        .map_err(|_| "publish")?;
    assert!(matches!(
        engine.recite(&key, &Cancellation::default()),
        Err(CitationCommitError::Refused {
            item: 0,
            error: CitationError::AmbiguousKey
        })
    ));
    assert_eq!(
        engine.recite(&formatted, &Cancellation::default())?.text,
        "(Taylor, 2026)"
    );
    Ok(())
}

#[test]
fn granted_word_items_keep_their_identity_and_data_after_library_publication() -> Result<(), Box<dyn std::error::Error>>
{
    use ibis_engine::{Field, FieldSet, FieldsApp, FieldsRequest, FieldsResult};

    let mut fixture = case()?;
    fixture.request.output = OutputSpec::Csl { style: "apa".into() };
    let engine = Engine::from_snapshot(Arc::new(fixture.library.clone()));
    let cancel = Cancellation::default();
    let describe = |error: EngineError| format!("{:?}", error.code);
    let citation = engine
        .prepare_citation(&fixture.request, &cancel)
        .map_err(describe)?
        .word_citation()
        .ok_or("Word citation")?;
    let LibraryObject::Record(mut record) = fixture.library.objects()[0].object.clone() else {
        return Err("record".into());
    };
    record.csl.insert("title".into(), json!("Changed synthetic title"));
    engine
        .publish_library(&ibis_sources::LoadedLibrary::new(
            record.id.library.clone(),
            LibraryKind::Snapshot,
            ibis_engine::SourceCapability::SNAPSHOT,
            Snapshot::new(vec![LibraryObject::Record(record)])?,
        ))
        .map_err(describe)?;

    let render = |engine: &Engine, app, style: &str, note, title: &str| -> Result<(), Box<dyn std::error::Error>> {
        let request = FieldsRequest {
            adopt_zotero: false,
            default_style: false,
            locale: None,
            current_library: false,
            app,
            prefs: None,
            style: Some(style.into()),
            places: None,
            fields: vec![
                Field {
                    id: "citation".into(),
                    code: String::new(),
                    text: String::new(),
                    note,
                    endnote: false,
                    fixed: false,
                    held: false,
                    set: Some(FieldSet::ResolvedCitation(citation.references.clone())),
                },
                Field {
                    id: "bibliography".into(),
                    code: String::new(),
                    text: String::new(),
                    note: 0,
                    endnote: false,
                    fixed: false,
                    held: false,
                    set: Some(FieldSet::Bibliography),
                },
            ],
        };
        assert!(!request.needs_library());
        let FieldsResult::Refreshed(answer) = engine.document_fields(&request, &cancel).map_err(describe)? else {
            return Err("formatting was refused".into());
        };
        assert_eq!(answer.notes, note > 0);
        assert_eq!(answer.edits.len(), 2);
        assert!(answer.edits[0].code.contains(&citation.references[0].identity));
        assert!(answer.edits[0].code.contains("Synthetic signals"));
        assert!(!answer.edits[0].code.contains("Changed synthetic title"));
        let bibliography = &answer.edits[1].text;
        assert!(bibliography.contains(title), "{style}: {bibliography}");
        assert!(!bibliography.to_lowercase().contains("changed synthetic title"));
        Ok(())
    };
    render(&engine, FieldsApp::Word, "ieee", 0, "Synthetic signals")?;
    render(
        &Engine::new().map_err(describe)?,
        FieldsApp::Libreoffice,
        "chicago-notes-bibliography",
        1,
        "Synthetic Signals",
    )
}
