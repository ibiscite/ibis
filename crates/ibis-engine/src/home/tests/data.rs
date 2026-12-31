use super::*;
use ibis_core::contract::LibraryObject;
use proptest::prelude::*;
use serde_json::json;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn document_csv_round_trips_every_column(tail in "[a-zé船,;\"]{0,24}") {
        let mut fixture = Fixture::new();
        fixture.library = fixture.path("refs.csljson").into();
        let expected = json!({
            "type": "article-journal",
            "title": format!("Invented atlas, \"first\"\r\nSecond {tail}end"),
            "author": [{"family": "Vale", "given": "Ada"}, {"literal": "Fictional Institute"}],
            "editor": [{"family": "Fen", "given": "Rowan"}],
            "issued": {"date-parts": [[2026, 3, 14]]},
            "container-title": "Journal of Imaginary Places",
            "collection-title": "Field records",
            "volume": "2",
            "issue": "7",
            "page": "19-27",
            "number": "A4",
            "edition": "3",
            "publisher": "Dream Press",
            "publisher-place": "Cloud City",
            "DOI": "10.0000/invented.atlas",
            "ISBN": "9780306406157",
            "ISSN": "2049-3630",
            "URL": "https://example.org/invented-atlas",
            "accessed": {"date-parts": [[2026, 6]]},
        });
        let mut record = expected.clone();
        record["id"] = json!("atlas");
        record["citation-key"] = json!("atlas");
        fs::write(&fixture.library, json!([record]).to_string()).unwrap();
        let path = fixture.path("draft.md");
        fs::write(&path, "See [@atlas].\n").unwrap();
        let destination = fixture.path("atlas.csv");
        let engine = Fixture::engine().unwrap().with_online_settings(fixture.path("settings.json").into());
        let cancel = Cancellation::default();
        engine.open_file(&fixture.library, &cancel).unwrap();
        engine.export_document(
            &crate::ExportRequest {
                output_locale: None,
                document: path.into(),
                output: ibis_core::contract::OutputSpec::Key { syntax: "csv".into(), command: None },
                destination: Some(destination.clone().into()),
            },
            &cancel,
        ).unwrap();

        let text = fs::read_to_string(&destination).unwrap();
        let columns = concat!(
            "type,title,author,editor,issued,container-title,collection-title,volume,issue,page,",
            "number,edition,publisher,publisher-place,DOI,ISBN,ISSN,URL,accessed,ibis\r\n"
        );
        prop_assert!(text.starts_with(columns));
        let read = ibis_sources::load_file(std::path::Path::new(&destination)).unwrap();
        prop_assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        let [entry] = read.snapshot.objects() else {
            panic!("expected one exported record");
        };
        let LibraryObject::Record(record) = &entry.object else {
            panic!("expected a reference");
        };
        let mut fields = record.csl.to_map();
        fields.remove("id");
        prop_assert_eq!(serde_json::Value::Object(fields), expected);
    }
}

#[test]
fn document_findings_rank_unicode_swaps_and_break_ties_by_key() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{øélanters, title={Invented sketches}}\n\
         @book{aélantemn, title={Invented figures}}\n\
         @book{éølantern, title={Invented diagrams}}\n\
         @book{éølune, title={Invented maps}}\n",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@øélune].\nSee [@øélantern].\n").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let [swap, tied] = report.findings.as_slice() else {
        panic!("expected two findings, found {}", report.findings.len());
    };
    let line = swap.action.as_ref().unwrap().line.as_ref().unwrap();
    assert_eq!(
        (line.before.as_str(), line.after.as_str()),
        ("See [@øélune].", "See [@{éølune}].")
    );
    assert!(
        crate::catalogue::unmarked(&tied.text).contains("Did you mean éølantern, øélanters, aélantemn?"),
        "{}",
        tied.text
    );
    assert!(matches!(
        tied.action.as_ref().unwrap().target,
        HomeTarget::OpenDocument { .. }
    ));
}

#[test]
fn document_findings_distinguish_a_damaged_entry_and_keep_the_recovered_one() {
    let mut fixture = Fixture::new();
    fs::write(
        &fixture.library,
        "@book{broken, title={An unfinished book\n\
         @book{recovered, title={An Invented Recovery}}\n",
    )
    .unwrap();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@broken].\nThen [@recovered].\n").unwrap();
    let report = fixture.report(HomeWork::CheckDocumentLocal { path });
    let [damaged, unclosed] = report.findings.as_slice() else {
        panic!(
            "expected the citation and the unclosed bibliography entry, found {}",
            report.findings.len()
        );
    };
    assert!(unclosed.text.contains("line 1"), "{}", unclosed.text);
    assert!(matches!(damaged.kind, HomeFindingKind::Citation));
    assert!(crate::catalogue::unmarked(&damaged.text).contains("The entry for broken can’t be read"));
    assert_eq!(damaged.place.as_ref().map(|place| place.line), Some(1));
    assert_eq!(report.citations[1].works, ["An Invented Recovery"]);
}

#[test]
fn a_document_check_for_shortcuts_uses_only_a_library_that_is_on() {
    let mut fixture = Fixture::new();
    let path = fixture.path("draft.md");
    fs::write(&path, "See [@lantern2026].\n").unwrap();
    let settings_file = fixture.settings.clone();
    let grant = |library: &Path, on: &[&Path]| {
        let on: Vec<_> = on.iter().map(|file| ibis_sources::named_library_id(file)).collect();
        settings::Owner::open(settings_file.clone())
            .change(|saved| {
                saved.portable.library = Some(settings::LibrarySetting::Bibtex(library.to_owned()));
                saved.device.shortcuts_libraries = on.iter().cloned().collect();
                // What Spotlight may show opens nothing here.
                saved.device.spotlight_libraries = [ibis_sources::named_library_id(library)].into();
                Ok::<_, settings::SettingsError>(())
            })
            .unwrap();
    };
    let library = fixture.library.clone();
    let other = PathBuf::from(fixture.path("other.bib"));
    fs::write(&other, "@book{other, title={An Invented Other}}\n").unwrap();
    let work = || HomeWork::CheckDocumentForShortcut { path: path.clone() };
    let refused = Words(Language::default()).error(EngineError::because(
        ErrorCode::NotFound,
        ibis_core::contract::ErrorReason::ShortcutsPermission,
    ));

    grant(&library, &[]);
    // `run` also names the file the app has open, which gives Shortcuts nothing.
    let job = fixture.run(work());
    assert!(job.result.is_none());
    assert_eq!(job.status, refused);
    assert!(!job.status.contains("test.bib"));

    grant(&library, &[&library]);
    let report = fixture.report(work());
    assert_eq!(report.citations[0].works, ["An Invented Lantern"]);

    // The document names a library that is off.
    grant(&other, &[&other]);
    fs::write(&path, "---\nbibliography: test.bib\n---\nSee [@lantern2026].\n").unwrap();
    let job = fixture.run(work());
    assert!(job.result.is_none());
    assert_eq!(job.status, refused);
    // The app's own check still reads it.
    let report = fixture.report(HomeWork::CheckDocumentLocal { path: path.clone() });
    assert_eq!(report.citations[0].works, ["An Invented Lantern"]);
}
