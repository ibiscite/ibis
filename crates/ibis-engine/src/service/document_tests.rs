use super::*;
use crate::Cancellation;
use ibis_core::contract::DisplayRun;
use std::io::Write;

const LIBRARY: &str = "\
@book{vale2024, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
@book{twice, title = {One}, year = {2020}}
@book{twice, title = {Two}, year = {2021}}
";

struct Fixture {
    engine: Engine,
    folder: tempfile::TempDir,
}

impl Fixture {
    fn new(library: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
        std::fs::write(&path, library).unwrap();
        let engine = Engine::new()
            .unwrap()
            .without_file_watches()
            .with_online_settings(path.with_file_name("settings.json"))
            .with_documents_in_process();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        Self { engine, folder }
    }
    fn file(&self, name: &str, text: &str) -> PathBuf {
        // macOS reaches its temporary folder through a link; documents are read without following one.
        let path = ibis_sources::real_path(self.folder.path()).unwrap().join(name);
        std::fs::write(&path, text).unwrap();
        path
    }
    fn check(&self, document: &Path, set: Option<&Path>) -> CheckResult {
        self.engine
            .check_document(
                &CheckRequest {
                    document: Some(document.to_owned()),
                    set: set.map(Path::to_owned),
                    ..CheckRequest::default()
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value
    }
    fn export(&self, document: &Path, syntax: &'static str) -> ExportResult {
        self.engine
            .export_document(
                &ExportRequest {
                    output_locale: None,
                    document: document.to_owned(),
                    output: OutputSpec::Key {
                        syntax: syntax.into(),
                        command: None,
                    },
                    destination: None,
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value
    }
}

fn read(result: CheckResult) -> Read {
    match result {
        CheckResult::Checked(checked) => checked.read,
        refused => panic!("{refused:?}"),
    }
}

fn problems(read: &Read) -> Vec<(usize, Option<&str>, Problem)> {
    read.findings
        .iter()
        .map(|finding| {
            (
                finding.place.map_or(0, |place| place.line),
                finding.key.as_deref(),
                finding.problem,
            )
        })
        .collect()
}

#[test]
fn only_quarto_treats_figure_prefixes_as_cross_references() {
    let fixture = Fixture::new("@book{fig-coast, title={Invented Coast}, author={Vale, Ada}, year={2024}}\n");
    for extension in ["md", "Rmd", "qmd"] {
        let draft = fixture.file(&format!("coast.{extension}"), "See [@fig-coast; @unlisted].\n");
        let read = read(fixture.check(&draft, None));
        let expected_keys = if extension == "qmd" { 1 } else { 2 };
        assert_eq!(
            (read.kind, read.citations, read.keys),
            (ManuscriptKind::Markdown, 1, expected_keys)
        );
        assert_eq!(problems(&read), [(1, Some("unlisted"), Problem::Missing)]);
    }
}

#[test]
fn ordinary_check_requests_from_tools_do_not_follow_bibliography_commands() {
    let fixture = Fixture::new(LIBRARY);
    fixture.file("ungranted.bib", "@book{hidden, title={Not open}}");
    let draft = fixture.file("paper.tex", r"\cite{hidden}\bibliography{ungranted}");
    let checked = read(fixture.check(&draft, None));
    assert_eq!(checked.bibliography, ["refs.bib"]);
    assert_eq!(problems(&checked), [(1, Some("hidden"), Problem::Missing)]);
}

#[test]
fn markdown_leaves_out_cross_references_only_when_absent_from_the_library() {
    let fixture = Fixture::new(
        "@book{fig-coast, title={Invented Coast}, author={Vale, Ada}, year={2024}}\n\
         @book{vale2024, title={Invented Lanterns}, author={Vale, Ada}, year={2024}}\n",
    );
    let draft = fixture.file(
        "draft.md",
        "See @fig-lamps, [@tbl-counts], [@eq-tide], [@sec-methods], [@fig-coast], and [@vale2024].\n",
    );
    let read = read(fixture.check(&draft, None));
    assert_eq!((read.citations, read.keys), (2, 2));
    assert!(read.findings.is_empty(), "{:?}", read.findings);
}

#[test]
fn a_check_names_every_citation_that_cannot_be_built() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file(
        "draft.md",
        "Lanterns [@vale2024, p. 12].\n\nClouds [@fen2023; @ghost] and @twice.\n\nBroken [@vale2024\n",
    );
    let read = read(fixture.check(&draft, None));
    assert_eq!((read.kind, read.citations, read.keys), (ManuscriptKind::Markdown, 3, 4));
    assert_eq!(
        problems(&read),
        [
            (3, Some("ghost"), Problem::Missing),
            (3, Some("twice"), Problem::Duplicate),
            (5, None, Problem::Unclosed),
        ]
    );
    assert!(read.complete && !read.settled());

    let clean = fixture.file("clean.tex", "\\textcite{vale2024} and \\parencite[p.~2]{fen2023}.\n");
    let read = super::tests::read(fixture.check(&clean, None));
    assert!(read.settled(), "{read:?}");
}

#[test]
fn included_files_that_were_not_read_are_named() {
    let fixture = Fixture::new(LIBRARY);
    let tex = fixture.file(
        "thesis.tex",
        concat!(
            "\\input{chapters/intro}\n",
            "\\include{chapters/methods}\n",
            "\\subfile{chapters/results}\n",
            "% \\input{chapters/commented}\n",
            "\\begin{verbatim}\n\\include{chapters/verbatim}\n\\end{verbatim}\n",
            "\\cite{vale2024}\n",
        ),
    );
    assert_eq!(
        read(fixture.check(&tex, None)).unread_files.as_ref(),
        ["chapters/intro", "chapters/methods", "chapters/results"]
    );
    let typ = fixture.file(
        "thesis.typ",
        "// #include \"old.typ\"\n#include \"chapters/intro.typ\"\n#include(\"chapters/methods.typ\")\n@vale2024\n",
    );
    assert_eq!(
        read(fixture.check(&typ, None)).unread_files.as_ref(),
        ["chapters/intro.typ", "chapters/methods.typ"]
    );
    let qmd = fixture.file(
        "thesis.qmd",
        "`{{< include _code.qmd >}}`\n{{{< include _escaped.qmd >}}}\n{{< include _intro.qmd >}}\n{{< include \"chapters/part 2.qmd\" >}}\n[@vale2024]\n",
    );
    assert_eq!(
        read(fixture.check(&qmd, None)).unread_files.as_ref(),
        ["_intro.qmd", "chapters/part 2.qmd"]
    );
}

#[test]
fn a_document_ibis_cannot_read_refuses_without_checking() {
    let fixture = Fixture::new(LIBRARY);
    let missing = ibis_sources::real_path(fixture.folder.path()).unwrap().join("gone.md");
    assert_eq!(
        fixture.check(&missing, None),
        CheckResult::Refused {
            file: Which::Document,
            reason: Refusal::Missing
        }
    );
    let docx = fixture.file("draft.docx", "PK");
    assert_eq!(
        fixture.check(&docx, None),
        CheckResult::Refused {
            file: Which::Document,
            reason: Refusal::Unsupported
        }
    );
}

#[cfg(unix)]
#[test]
fn formatting_refuses_linked_parents_before_comparing_file_identity() {
    use super::format::{FormatRefusal, FormatRequest, FormatResult};
    let fixture = Fixture::new(LIBRARY);
    let root = ibis_sources::real_path(&fixture.folder.path()).unwrap();
    let draft = fixture.file("draft.docx", "not parsed during preflight");
    let linked = root.join("linked");
    std::os::unix::fs::symlink(&root, &linked).unwrap();
    for (document, output, expected) in [
        (
            linked.join("draft.docx"),
            draft.clone(),
            FormatRefusal::Document(Refusal::NotLocal),
        ),
        (
            draft.clone(),
            linked.join("draft.docx"),
            FormatRefusal::OutputUnwritable,
        ),
        (draft.clone(), linked.join("new.docx"), FormatRefusal::OutputUnwritable),
    ] {
        assert_eq!(
            fixture
                .engine
                .format_document(
                    &FormatRequest {
                        document,
                        output,
                        style: "apa".into(),
                        output_locale: None
                    },
                    &Cancellation::default(),
                )
                .unwrap(),
            FormatResult::Refused(expected)
        );
    }
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), "not parsed during preflight");
    assert!(!root.join("new.docx").exists());
}

#[test]
fn formatting_detects_the_same_file_by_checked_handle_identity() {
    use super::format::{FormatRefusal, FormatRequest, FormatResult};
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.docx", "not parsed during preflight");
    let alias = draft.with_file_name("alias.docx");
    std::fs::hard_link(&draft, &alias).unwrap();
    assert_eq!(
        fixture
            .engine
            .format_document(
                &FormatRequest {
                    document: draft.clone(),
                    output: alias,
                    style: "apa".into(),
                    output_locale: None
                },
                &Cancellation::default(),
            )
            .unwrap(),
        FormatResult::Refused(FormatRefusal::SameFile)
    );
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), "not parsed during preflight");
}

#[test]
fn document_copy_keeps_the_file_created_between_staging_and_commit() {
    use super::copy::BEFORE_COMMIT;
    use super::{FormatRefusal, FormatRequest, FormatResult};
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    const COMPETING: &[u8] = b"another writer got here first";
    let occupy = |path: &Path| {
        ibis_os::atomic_file::create_private(path)
            .unwrap()
            .write_all(COMPETING)
            .unwrap();
    };

    let fixture = Fixture::new(LIBRARY);
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, xml) in [
        (
            "[Content_Types].xml",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#,
        ),
        (
            "word/document.xml",
            concat!(
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#,
                r#"<w:p><w:r><w:t>[@vale2024]</w:t></w:r>"#,
                r#"<w:sdt><w:sdtPr><w:id w:val="1"/><w:tag w:val="ibis:cite:first"/></w:sdtPr><w:sdtContent><w:r><w:t>Citation</w:t></w:r></w:sdtContent></w:sdt></w:p>"#,
                r#"<w:sdt><w:sdtPr><w:id w:val="2"/><w:tag w:val="ibis:bibliography"/></w:sdtPr><w:sdtContent><w:p/></w:sdtContent></w:sdt>"#,
                "</w:body></w:document>"
            ),
        ),
    ] {
        archive.start_file(name, SimpleFileOptions::default()).unwrap();
        archive.write_all(xml.as_bytes()).unwrap();
    }
    let original = archive.finish().unwrap().into_inner();
    let input = ibis_sources::real_path(fixture.folder.path())
        .unwrap()
        .join("draft.docx");
    std::fs::write(&input, &original).unwrap();

    let cancel = Cancellation::default();
    let formatted = input.with_file_name("formatted.docx");
    BEFORE_COMMIT.set(Some(occupy));
    assert_eq!(
        fixture.engine.format_document(
            &FormatRequest {
                document: input.clone(),
                output: formatted.clone(),
                style: "apa".into(),
                output_locale: None,
            },
            &cancel,
        ),
        Ok(FormatResult::Refused(FormatRefusal::OutputExists))
    );
    assert_eq!(std::fs::read(formatted).unwrap(), COMPETING);

    assert_eq!(std::fs::read(input).unwrap(), original);
}

#[test]
fn a_cancelled_format_stops_before_file_identity_preflight() {
    use super::format::FormatRequest;
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.docx", "not parsed during preflight");
    let cancel = Cancellation::default();
    cancel.cancel();
    let result = fixture.engine.format_document(
        &FormatRequest {
            document: draft.clone(),
            output: draft,
            style: "apa".into(),
            output_locale: None,
        },
        &cancel,
    );
    assert_eq!(result.unwrap_err().code, ErrorCode::Cancelled);
}

#[test]
fn lab_note_citation_never_chooses_between_conflicting_saved_records() {
    let fixture = Fixture::new("@book{wash, title={Invented Wash}, version={9}}");
    let saved =
        serde_json::json!({"type":"book","title":"Invented Wash","id":"wash","citation-key":"wash","version":"1"});
    let other = |id: &str, key: &str| serde_json::json!({"type":"book","title":"Invented Wash","id":id,"citation-key":key,"version":"2"});
    for records in [
        vec![saved.clone(), other("wash", "wash")],
        vec![other("wash", "different"), saved.clone()],
        vec![saved, other("different", "wash")],
        vec![other("different", "wash")],
        vec![other("Wash", "Wash")],
        vec![other("wash", "different")],
        vec![],
    ] {
        let set = fixture.file("lab.json", &serde_json::to_string(&records).unwrap());
        let result = fixture
            .engine
            .check_document(
                &CheckRequest {
                    text: Some("[@wash]".into()),
                    kind: Some(TextKind::Markdown),
                    set: Some(set),
                    citation: Some("wash".into()),
                    ..Default::default()
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value;
        assert!(!result.settled());
        // Duplicate CSL ids already fail when the set is read.
        if records.len() == 2 && records[0]["id"] == records[1]["id"] {
            assert_eq!(
                result,
                CheckResult::Refused {
                    file: Which::Set,
                    reason: Refusal::Damaged
                }
            );
            continue;
        }
        let CheckResult::Checked(checked) = result else {
            panic!("{records:?}: {result:?}")
        };
        let entry = &checked.revisions["wash"];
        assert!(entry.saved.is_none() && entry.current.is_none(), "{entry:?}");
        assert!(checked.read.findings.iter().all(|finding| finding.revision.is_none()));
    }
}

#[test]
fn a_set_keeps_the_cited_revision_and_shows_it_beside_the_librarys() {
    let library = |title: &str, version: &str, date: &str, doi: &str| {
        format!(
            "@dataset{{tides, author = {{Vale, Avery}}, title = {{{title}}}, date = {{{date}}}, \
             version = {{{version}}}, doi = {{{doi}}}, publisher = {{Imaginary Archive}}}}\n"
        )
    };
    let first = Fixture::new(&library("Invented tides", "1.2", "2025-03-04", "10.5555/tides.v1"));
    let draft = first.file("draft.md", "Tides [@tides].\n");
    let ExportResult::Exported {
        records: Some(records), ..
    } = first.export(&draft, "csl-json")
    else {
        panic!()
    };
    let saved: Vec<Value> = serde_json::from_str(&records.text).unwrap();
    assert_eq!(saved[0]["version"], "1.2");
    assert_eq!(saved[0]["DOI"], "10.5555/tides.v1");
    assert_eq!(saved[0]["issued"]["date-parts"], serde_json::json!([[2025, 3, 4]]));

    let check = |library: &str| {
        let later = Fixture::new(library);
        let draft = later.file("draft.md", "Tides [@tides].\n");
        let set = later.file("references.json", &records.text);
        let read = read(later.check(&draft, Some(&set)));
        assert_eq!(std::fs::read_to_string(set).unwrap(), records.text);
        read
    };
    let changed = check(&library("Invented tides", "2.0", "2026-05-06", "10.5555/tides.v2"));
    assert_eq!(problems(&changed), [(1, Some("tides"), Problem::Changed)]);
    let change = changed.findings[0].revision.as_ref().unwrap();
    assert_eq!(
        change.saved.texts().collect::<Vec<_>>(),
        ["1.2", "2025-03-04", "10.5555/tides.v1"]
    );
    assert_eq!(
        change.current.texts().collect::<Vec<_>>(),
        ["2.0", "2026-05-06", "10.5555/tides.v2"]
    );

    // Another title is a change, but not another revision.
    let retitled = check(&library("Imagined tides", "2.0", "2026-05-06", "10.5555/tides.v2"));
    assert_eq!(problems(&retitled), [(1, Some("tides"), Problem::Changed)]);
    assert_eq!(retitled.findings[0].revision, None);
    assert!(
        check(&library("Invented tides", "1.2", "2025-03-04", "10.5555/tides.v1"))
            .findings
            .is_empty()
    );
}

#[test]
fn an_exported_set_locks_the_cited_records() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.typ", "As @vale2024 says, #cite(<fen2023>) and @ghost.\n");
    let set = draft.with_file_name("references.json");
    let ExportResult::Exported {
        read,
        records: Some(records),
        written: true,
    } = fixture
        .engine
        .export_document(
            &ExportRequest {
                output_locale: None,
                document: draft.clone(),
                output: csl_json_output(),
                destination: Some(set.clone()),
            },
            &Cancellation::default(),
        )
        .unwrap()
        .value
    else {
        panic!()
    };
    assert_eq!(problems(&read), [(1, Some("ghost"), Problem::Missing)]);
    let exported: Vec<Value> = serde_json::from_str(&records.text).unwrap();
    let keys: Vec<&str> = exported
        .iter()
        .map(|record| record["citation-key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["vale2024", "fen2023"]);
    assert_eq!(std::fs::read_to_string(&set).unwrap(), records.text);

    // The set reads back as the same records: nothing has drifted.
    let read = super::tests::read(fixture.check(&draft, Some(&set)));
    assert_eq!(problems(&read), [(1, Some("ghost"), Problem::Missing)]);

    // A record that changed in the library, and a key the set never had.
    let changed = Fixture::new(&LIBRARY.replace("Lanterns of the North", "Lanterns of the Far North"));
    let draft = changed.file("draft.typ", "@vale2024 and @fen2023, then @twice.\n");
    let set = changed.file("references.json", &records.text);
    let read = super::tests::read(changed.check(&draft, Some(&set)));
    assert_eq!(
        problems(&read),
        [
            (1, Some("twice"), Problem::Duplicate),
            (1, Some("vale2024"), Problem::Changed),
        ]
    );
    let draft = changed.file("more.typ", "@vale2024 @fen2023 @fen2023\n");
    let set = changed.file("partial.json", "[]");
    let read = super::tests::read(changed.check(&draft, Some(&set)));
    assert_eq!(
        problems(&read),
        [
            (1, Some("vale2024"), Problem::NotInSet),
            (1, Some("fen2023"), Problem::NotInSet),
        ]
    );
    // Both co-authors' versions of a record survived a merge.
    let mut merged: Vec<Value> = serde_json::from_str(&records.text).unwrap();
    merged.push(
        serde_json::json!({"id": "vale2024-theirs", "citation-key": "vale2024", "type": "book", "title": "Theirs"}),
    );
    let set = changed.file("merged.json", &serde_json::to_string(&merged).unwrap());
    let read = super::tests::read(changed.check(&draft, Some(&set)));
    assert_eq!(problems(&read)[0], (1, Some("vale2024"), Problem::TwiceInSet));
    let damaged = changed.file("damaged.json", "{\"not\": \"a set\"}");
    assert_eq!(
        changed.check(&draft, Some(&damaged)),
        CheckResult::Refused {
            file: Which::Set,
            reason: Refusal::Damaged
        }
    );
}

#[test]
fn export_writes_records_and_formatted_entries_and_refuses_key_citations() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.md", "[@fen2023; @vale2024] and [@fen2023].\n");
    let ExportResult::Exported {
        records: Some(records), ..
    } = fixture.export(&draft, "bibtex")
    else {
        panic!()
    };
    assert!(records.text.starts_with("@article{fen2023,"), "{}", records.text);
    assert_eq!(records.text.matches("@book{vale2024,").count(), 1);
    let ExportResult::Exported {
        records: Some(records), ..
    } = fixture.export(&draft, "ris")
    else {
        panic!()
    };
    assert!(records.text.starts_with("TY  - JOUR\r\n"));
    assert_eq!(records.text.matches("TY  - BOOK\r\n").count(), 1);
    let result = fixture
        .engine
        .export_document(
            &ExportRequest {
                output_locale: None,
                document: draft.clone(),
                output: OutputSpec::Csl { style: "apa".into() },
                destination: None,
            },
            &Cancellation::default(),
        )
        .unwrap();
    let ExportResult::Exported {
        records: Some(entries), ..
    } = result.value
    else {
        panic!();
    };
    assert!(entries.html.unwrap().contains("csl-entry"));
    let failure = fixture
        .engine
        .export_document(
            &ExportRequest {
                output_locale: None,
                document: draft,
                output: OutputSpec::Preset { name: "pandoc".into() },
                destination: None,
            },
            &Cancellation::default(),
        )
        .unwrap_err();
    assert_eq!(failure, EngineError::citation(CitationError::UnsupportedOutput));
}

#[test]
fn an_export_keeps_alias_selections_and_reports_duplicate_output_keys() {
    use ibis_core::contract::{LibraryId, Snapshot};

    let library = format!("{LIBRARY}\n@book{{aster2025, title = {{Invented tidal stations}}, year = {{2025}}}}\n");
    for duplicate in [false, true] {
        let mut fixture = Fixture::new(&library);
        let snapshot = fixture.engine.snapshot().unwrap();
        let mut objects: Vec<_> = snapshot.objects().iter().map(|item| item.object.clone()).collect();
        for object in &mut objects {
            let LibraryObject::Record(record) = object else {
                continue;
            };
            match record.citation_key().unwrap() {
                Some("vale2024") => record.aliases = vec!["oldvale".into(), "oldervale".into()],
                Some("fen2023") => {
                    record.id.library = LibraryId::digest(b"invented group");
                    record.aliases = vec!["oldfen".into()];
                    if duplicate {
                        record.citation_keys[0].value = "vale2024".into();
                    } else {
                        record.aliases.push("vale2024".into());
                    }
                }
                _ => {}
            }
        }
        fixture.engine = Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()))
            .with_online_settings(fixture.folder.path().join("settings.json"))
            .with_documents_in_process();
        let draft = fixture.file("draft.md", "[@oldvale; @oldfen; @oldervale; @aster2025].\n");
        let destination = draft.with_file_name("references.json");
        let ExportResult::Exported {
            read,
            records: Some(records),
            written: true,
        } = fixture
            .engine
            .export_document(
                &ExportRequest {
                    output_locale: None,
                    document: draft,
                    output: csl_json_output(),
                    destination: Some(destination.clone()),
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value
        else {
            panic!("expected a reference set");
        };
        assert_eq!(read.findings.len(), 3);
        assert!(read.findings.iter().all(|finding| finding.problem == Problem::Renamed));
        let exported = std::fs::read_to_string(destination).unwrap();
        let rows: Vec<Value> = serde_json::from_str(&exported).unwrap();
        let keys: Vec<_> = rows.iter().map(|row| row["citation-key"].as_str().unwrap()).collect();
        if duplicate {
            assert_eq!(keys, ["aster2025"]);
            assert_eq!(
                records.outcomes,
                [
                    ItemOutcome::Refused {
                        item: 0,
                        error: CitationError::AmbiguousKey,
                    },
                    ItemOutcome::Refused {
                        item: 1,
                        error: CitationError::AmbiguousKey,
                    },
                    ItemOutcome::Rendered { item: 2 },
                ]
            );
        } else {
            assert_eq!(keys, ["vale2024", "fen2023", "aster2025"]);
            assert!(records.is_complete());
        }
    }
}

#[test]
fn export_creates_only_a_new_file_with_records() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.md", "Read [@vale2024].\n");
    let output = OutputSpec::Key {
        syntax: "bibtex".into(),
        command: None,
    };
    let source = draft.with_file_name("refs.bib");
    let request = ExportRequest {
        output_locale: None,
        document: draft.clone(),
        output,
        destination: Some(source.clone()),
    };
    let failure = fixture
        .engine
        .export_document(&request, &Cancellation::default())
        .unwrap_err();
    assert_eq!(
        failure,
        EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists)
    );
    assert_eq!(std::fs::read_to_string(source).unwrap(), LIBRARY);
    assert_eq!(std::fs::read_to_string(&draft).unwrap(), "Read [@vale2024].\n");

    let destination = draft.with_file_name("exported.bib");
    let request = ExportRequest {
        destination: Some(destination.clone()),
        ..request
    };
    let cancelled = Cancellation::default();
    cancelled.cancel();
    let failure = fixture.engine.export_document(&request, &cancelled).unwrap_err();
    assert_eq!(failure.code, ErrorCode::Cancelled);
    assert!(!destination.exists());

    let empty = ExportRequest {
        document: fixture.file("empty.md", "Text without a citation.\n"),
        ..request.clone()
    };
    let result = fixture
        .engine
        .export_document(&empty, &Cancellation::default())
        .unwrap()
        .value;
    assert!(matches!(
        result,
        ExportResult::Exported {
            written: false,
            records: None,
            ..
        }
    ));
    assert!(!destination.exists());

    let start = std::sync::Barrier::new(2);
    let (written, refused) = std::thread::scope(|scope| {
        let export = || {
            start.wait();
            fixture.engine.export_document(&request, &Cancellation::default())
        };
        let first = scope.spawn(export);
        let second = export();
        match (first.join().unwrap(), second) {
            (Ok(written), Err(refused)) | (Err(refused), Ok(written)) => (written, refused),
            outcomes => panic!("expected one writer for the destination: {outcomes:?}"),
        }
    });
    assert_eq!(
        refused,
        EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationExists)
    );
    let ExportResult::Exported {
        records: Some(records),
        written: true,
        ..
    } = written.value
    else {
        panic!("expected a new BibTeX file");
    };
    let text = std::fs::read_to_string(destination).unwrap();
    assert_eq!(text, records.text);
    assert!(text.starts_with("@book{vale2024,"));
}

#[test]
fn a_large_set_reads_back_and_a_wildcard_is_named_on_export() {
    let title = "Lanterns ".repeat(6_000);
    let library: String = (0..12)
        .map(|n| format!("@book{{vale{n}, author = {{Vale, Avery}}, title = {{{title}{n}}}, year = {{2024}}}}\n"))
        .collect();
    let fixture = Fixture::new(&library);
    let cites: String = (0..12).map(|n| format!("\\cite{{vale{n}}} ")).collect();
    let draft = fixture.file("draft.tex", &format!("{cites}\\nocite{{*}}\n"));
    let ExportResult::Exported {
        read,
        records: Some(records),
        written: false,
    } = fixture.export(&draft, "csl-json")
    else {
        panic!()
    };
    assert!(records.text.len() > 512 * 1024, "{} {:?}", records.text.len(), read);
    assert_eq!(problems(&read), [(0, None, Problem::CitesEverything)]);
    let set = fixture.file("references.json", &records.text);
    let read = super::tests::read(fixture.check(&draft, Some(&set)));
    assert!(read.settled(), "{read:?}");
}

#[cfg(unix)]
#[test]
fn a_quotation_is_checked_against_the_cited_page_of_the_source() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new(
        "@book{vale2024, title = {Lanterns of the North}, year = {2024}, file = {vale.pdf}}\n\
         @book{fen2023, title = {Clouds over invented hills}, year = {2023}}\n",
    );
    // A stand-in for `ibis __extract-pdf`: two pages printed as 11 and 12.
    let program = fixture.folder.path().join("invented-ibis");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":2,\"labels\":[\"11\",\"12\"],\"text\":[\"The lanterns guide\\\\nevery ship home.\",\"Tides turn when the moon is low.\"]}}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(
        ibis_sources::real_path(&fixture.folder.path())
            .unwrap()
            .join("vale.pdf"),
        "%PDF-1.7\n",
    )
    .unwrap();
    fixture.engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let engine = fixture
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let draft = fixture.file(
        "draft.md",
        "\u{201c}The lanterns guide every ship\u{201d} [@vale2024, p. 11].\n\n\
         \"Tides turn\" [@vale2024, p. 11].\n\n\
         \"The lanterns \u{2026} home\" [@vale2024, pp. 10-12].\n\n\
         \"Lanterns never fail\" [@vale2024].\n\n\
         \"Clouds gather\" [@fen2023].\n\n\
         \"Tides turn when the moon is high\" [@vale2024, p. 12].\n",
    );
    let request = CheckRequest {
        document: Some(draft),
        quotes: true,
        ..CheckRequest::default()
    };
    let read = read(engine.check_document(&request, &Cancellation::default()).unwrap().value);
    let found: Vec<_> = read
        .findings
        .iter()
        .map(|finding| {
            (
                finding.place.map(|place| place.line),
                finding.problem,
                finding.pages.clone(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (Some(3), Problem::QuoteOnOtherPage, vec!["12".to_owned()]),
            (Some(7), Problem::QuoteWithoutLocator, vec![]),
            (Some(7), Problem::QuoteNotFound, vec![]),
            (Some(9), Problem::QuoteWithoutLocator, vec![]),
            (Some(9), Problem::QuoteUnchecked, vec![]),
            (Some(11), Problem::QuoteSimilar, vec!["12".to_owned()]),
        ]
    );
    assert!(read.findings.last().unwrap().files.is_empty());
}

/// Two editions number the same words differently: neither's page passes for
/// the other's.
#[cfg(unix)]
#[test]
fn a_page_of_another_attached_edition_never_passes_unsaid() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new(
        "@book{vale2024, title = {Lanterns}, year = {2024}, file = {Book:vale.pdf:PDF;First edition:first.pdf:PDF}}\n",
    );
    let program = fixture.folder.path().join("invented-ibis");
    std::fs::write(
        &program,
        "#!/bin/sh\nif grep -aq first; then label=302; else label=12; fi\nprintf '{\"read\":{\"pages\":1,\"labels\":[\"%s\"],\"text\":[\"The lanterns guide every ship.\"]}}\\n' $label\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let folder = ibis_sources::real_path(&fixture.folder.path()).unwrap();
    std::fs::write(folder.join("vale.pdf"), "%PDF-1.7\n").unwrap();
    std::fs::write(folder.join("first.pdf"), "%PDF-1.7\nfirst\n").unwrap();
    fixture.engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let engine = fixture
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let quote = "\"The lanterns guide\"";
    let draft = fixture.file(
        "draft.md",
        &format!("{quote} [@vale2024, p. 302].\n\n{quote} [@vale2024, p. 7].\n\n{quote} [@vale2024, pp. 12, 302].\n"),
    );
    let request = CheckRequest {
        document: Some(draft),
        quotes: true,
        ..CheckRequest::default()
    };
    let read = read(engine.check_document(&request, &Cancellation::default()).unwrap().value);
    let found: Vec<_> = read.findings.iter().map(|finding| finding.problem).collect();
    assert_eq!(found, [Problem::QuotePageDiffers, Problem::QuoteOnOtherPage]);
    for finding in &read.findings {
        let files: Vec<_> = finding
            .files
            .iter()
            .map(|file| (file.title.as_str(), file.pages.as_slice()))
            .collect();
        assert_eq!(
            files,
            [
                ("Book", &["12".to_owned()][..]),
                ("First edition", &["302".to_owned()][..])
            ]
        );
    }
}

#[cfg(unix)]
#[test]
fn the_window_checks_both_ends_and_prefers_a_complete_copy() {
    use std::os::unix::fs::PermissionsExt;
    let fixture =
        Fixture::new("@book{north,title={North},file={north.pdf}}\n@book{south,title={South},file={south.pdf}}\n");
    fixture.file("north.pdf", "%PDF-1.7\nnorth\n");
    fixture.file("south.pdf", "%PDF-1.7\nsouth\n");
    let program = fixture.file(
        "invented-ibis",
        r#"#!/bin/sh
case "$(cat)" in
    *north*) printf '%s' '{"read":{"pages":2,"labels":["61","62"],"text":["The tide turns","The coast\nat dawn. The tide turns at dusk."]}}' ;;
    *) printf '%s' '{"read":{"pages":2,"labels":["387","388"],"text":["The tide turns","at dawn."]}}' ;;
esac
"#,
    );
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let cancel = Cancellation::default();
    fixture.engine.reload_libraries(None, &cancel).unwrap();
    let engine = fixture
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let draft = fixture.file(
        "draft.md",
        "\"The tide turns at dawn\" [@north, p. 61].\n\n\
         \"The tide turns at dawn\" [@north, p. 61; @south, p. 388].\n\n\
         \"The tide turns at dawn\" [@north, p. 61; @south, pp. 387–388].\n",
    );
    let result = read(engine.check_with_links(&draft, &cancel).unwrap().result);
    let [start, span] = result.findings.as_slice() else {
        panic!("{:?}", result.findings)
    };
    assert_eq!(start.problem, Problem::QuoteBeginning);
    assert_eq!(start.pages, ["61"]);
    assert_eq!(span.problem, Problem::QuotePageRange);
    assert_eq!(span.pages, ["387–388"]);
    assert_eq!(span.key.as_deref(), Some("south"));
    assert_eq!(span.quote_end(), Some("388"));
}

#[test]
fn each_copy_has_to_supply_both_ends_of_the_match() {
    let span = |first: &str, last: &str| QuoteSpan {
        at: (0, usize::from(first != last)),
        first: Some(first.into()),
        last: Some(last.into()),
    };
    let copies = [span("387", "388"), span("386", "387")];
    assert_eq!(quote_locator("387–388", &copies).0, None);
    assert_eq!(quote_locator("A-3-A-4", &[span("A-3", "A-4")]).0, None);
    assert!(!on_page("A-3", "3"));
    assert!(on_page("12-15", "14"));
    assert_eq!(
        quote_locator("387", &copies),
        (Some(Problem::QuotePageRange), vec!["387–388".into(), "386–387".into()])
    );
    assert_eq!(quote_locator("387", &[span("387", "388"), span("387", "387")]).0, None);
    assert_eq!(
        quote_locator(
            "387",
            &[QuoteSpan {
                at: (0, 1),
                first: Some("387".into()),
                last: None
            }]
        ),
        (Some(Problem::QuotePageUnknown), vec!["387".into()])
    );
    let editions = || {
        copies
            .iter()
            .enumerate()
            .map(|(i, span)| QuotedIn {
                file: format!("Edition {i}"),
                spans: vec![span.clone()],
                doubt: None,
            })
            .collect()
    };
    let (problem, files) = quoted_page("387–388", editions()).unwrap();
    assert_eq!(problem, Problem::QuotePageDiffers);
    assert_eq!(files[0].pages, ["387–388"]);
    assert_eq!(files[1].pages, ["386–387"]);
    assert_eq!(quoted_page("386–388", editions()), None);
    assert_eq!(quoted_page("387", editions()).unwrap().0, Problem::QuotePageDiffers);
    assert_eq!(
        quoted_page("386, 388", editions()).unwrap().0,
        Problem::QuoteOnOtherPage
    );
}

#[test]
fn a_cited_page_holds_its_following_pages_lettered_parts_and_roman_ranges() {
    for (locator, page) in [
        ("12", "12"),
        ("12-14", "13"),
        ("12–14", "14"),
        ("2f", "3"),
        ("2f.", "2"),
        ("2ff", "40"),
        ("12a", "12"),
        ("4, 9", "9"),
        ("i-iii", "ii"),
        ("IV", "iv"),
        ("xii f", "xiii"),
        ("A-3", "A-3"),
    ] {
        assert!(on_page(locator, page), "{locator} holds {page}");
    }
    for (locator, page) in [
        ("12", "13"),
        ("2f", "4"),
        ("12-14", "15"),
        ("ii", "2"),
        ("2", "ii"),
        ("i-iii", "iv"),
        ("iiii", "iv"),
        ("12ab", "12"),
    ] {
        assert!(!on_page(locator, page), "{locator} does not hold {page}");
    }
}

#[test]
fn sent_text_lists_each_citation_with_its_parts_and_end() {
    let fixture = Fixture::new(LIBRARY);
    let request = CheckRequest {
        text: Some("北の灯 🏮 [see @vale2024, p. 4; @fen2023].\n".into()),
        kind: Some(TextKind::Markdown),
        cited: true,
        ..CheckRequest::default()
    };
    let CheckResult::Checked(checked) = fixture
        .engine
        .check_document(&request, &Cancellation::default())
        .unwrap()
        .value
    else {
        panic!("not checked");
    };
    assert!(checked.read.settled(), "{:?}", checked.read);
    let [cited] = checked.cited.as_slice() else {
        panic!("{:?}", checked.cited);
    };
    assert_eq!((cited.place.line, cited.place.column), (1, 7));
    assert_eq!(
        cited.end,
        Some(Place {
            aside: false,
            line: 1,
            column: 38
        })
    );
    assert_eq!(cited.cites[0].prefix, "see");
    assert_eq!(cited.cites[0].locator.as_ref().unwrap().value, "4");
    assert_eq!(cited.cites[1].key, "fen2023");

    // Unasked, the list is left out; text with a path, or with quotes, is refused.
    let unasked = CheckRequest {
        cited: false,
        ..request.clone()
    };
    let CheckResult::Checked(checked) = fixture
        .engine
        .check_document(&unasked, &Cancellation::default())
        .unwrap()
        .value
    else {
        panic!("not checked");
    };
    assert!(checked.cited.is_empty());
    for wrong in [
        CheckRequest {
            document: Some(fixture.file("a.md", "[@vale2024]")),
            ..request.clone()
        },
        CheckRequest {
            quotes: true,
            ..request.clone()
        },
        CheckRequest {
            kind: None,
            ..request.clone()
        },
        CheckRequest::default(),
    ] {
        assert_eq!(
            fixture
                .engine
                .check_document(&wrong, &Cancellation::default())
                .unwrap_err(),
            EngineError::new(ErrorCode::BadInput)
        );
    }
}

#[test]
fn sent_text_is_written_in_a_style_as_one_manuscript() {
    let fixture = Fixture::new(
        "\
@book{vale2024a, author = {Vale, Avery}, title = {Lanterns of the North}, year = {2024}, publisher = {Imaginary Press}}
@book{vale2024b, author = {Vale, Avery}, title = {Lanterns of the South}, year = {2024}, publisher = {Imaginary Press}}
@article{fen2023, author = {Fen, Rowan}, title = {Clouds over invented hills}, journal = {Journal of Made-up Weather}, year = {2023}, volume = {4}, pages = {1--9}}
",
    );
    let written = |style: &str| {
        let request = CheckRequest {
            text: Some("[@vale2024a] and [@vale2024b, p. 4].\n\n[@missing2020]; @fen2023 says so.\n".into()),
            kind: Some(TextKind::Markdown),
            cited: true,
            style: Some(style.into()),
            ..CheckRequest::default()
        };
        let CheckResult::Checked(checked) = fixture
            .engine
            .check_document(&request, &Cancellation::default())
            .unwrap()
            .value
        else {
            panic!("not checked");
        };
        assert_eq!(checked.cited.len(), 4);
        let written = checked.written.unwrap();
        let text = |runs: &[DisplayRun]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
        let citations: Vec<_> = written.citations.iter().map(|runs| runs.as_deref().map(text)).collect();
        let entries: Vec<_> = written
            .entries
            .iter()
            .map(|entry| (entry.key.clone().unwrap_or_default(), text(&entry.margin)))
            .collect();
        (citations, entries, written.notes)
    };

    // Year letters and numbers come from the whole text; the missing key is left out.
    let (citations, entries, notes) = written("apa");
    assert_eq!(
        citations,
        [
            Some("(Vale, 2024a)".into()),
            Some("(Vale, 2024b, p. 4)".into()),
            None,
            Some("Fen (2023)".into())
        ]
    );
    assert!(!notes);
    let keys: Vec<_> = entries.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["fen2023", "vale2024a", "vale2024b"]);

    // A numbered style cannot put the author in the sentence: it cites the work as any other.
    let (citations, entries, _) = written("ieee");
    assert_eq!(
        citations,
        [Some("[1]".into()), Some("[2, p. 4]".into()), None, Some("[3]".into())]
    );
    assert_eq!(entries[2], ("fen2023".into(), "[3]".into()));

    let (citations, entries, notes) = written("chicago-notes-bibliography");
    assert!(notes);
    assert!(citations[3].is_some());
    assert_eq!(entries.len(), 3);
    assert!(
        citations[0].as_deref().unwrap().starts_with("Avery Vale, "),
        "{citations:?}"
    );

    // A style needs the citations listed; a locale needs a style.
    let request = CheckRequest {
        text: Some("[@fen2023]".into()),
        kind: Some(TextKind::Markdown),
        style: Some("apa".into()),
        ..CheckRequest::default()
    };
    for wrong in [
        request.clone(),
        CheckRequest {
            cited: true,
            style: None,
            output_locale: Some("en-GB".into()),
            ..request.clone()
        },
    ] {
        assert_eq!(
            fixture
                .engine
                .check_document(&wrong, &Cancellation::default())
                .unwrap_err(),
            EngineError::new(ErrorCode::BadInput)
        );
    }
}

#[test]
fn multi_key_narrative_citation_falls_back_instead_of_being_dropped() {
    let fixture = Fixture::new(LIBRARY);
    for (style, expected) in [("apa", "(Fen, 2023; Vale, 2024)"), ("ieee", "[1], [2]")] {
        let request = CheckRequest {
            text: Some("As \\citet{vale2024, fen2023} show.\n".into()),
            kind: Some(TextKind::Latex),
            cited: true,
            style: Some(style.into()),
            ..CheckRequest::default()
        };
        let CheckResult::Checked(checked) = fixture
            .engine
            .check_document(&request, &Cancellation::default())
            .unwrap()
            .value
        else {
            panic!("not checked");
        };
        let written = checked.written.unwrap();
        let text: Option<String> = written.citations[0]
            .as_deref()
            .map(|runs| runs.iter().map(|run| run.text.as_str()).collect());
        assert_eq!(text.as_deref(), Some(expected), "{style}");
        assert_eq!(written.entries.len(), 2, "{style}");
    }
}

#[test]
fn a_missing_key_suggests_the_likely_typo_and_the_work_its_words_name() {
    let fixture = Fixture::new(concat!(
        "@book{okafor2019tidal, title={Tidal Gardens}, author={Okafor, Ada}, year={2019}}\n",
        "@article{lin-lanterns, title={Lantern Patterns of the Coast}, author={Lin, Mei}, year={2021}}\n",
    ));
    let draft = fixture.file(
        "draft.tex",
        "\\cite{okafor2019tidl} and \\cite{lin2021lantern}, again \\cite{okafor2019tidl}, \\cite{zzq}.\n",
    );
    let read = read(fixture.check(&draft, None));
    let help = |key: &str| {
        read.findings
            .iter()
            .find(|finding| finding.key.as_deref() == Some(key))
            .and_then(|finding| finding.help.clone())
    };
    let typo = help("okafor2019tidl").unwrap();
    assert_eq!(typo.near_keys, ["okafor2019tidal"]);
    assert_eq!(typo.candidates[0].title.as_deref(), Some("Tidal Gardens"));
    let words = help("lin2021lantern").unwrap();
    assert!(words.near_keys.is_empty());
    assert_eq!(
        words.candidates[0].title.as_deref(),
        Some("Lantern Patterns of the Coast")
    );
    assert!(help("zzq").is_none());
    assert!(
        read.findings
            .iter()
            .filter(|finding| finding.key.as_deref() == Some("okafor2019tidl"))
            .all(|finding| finding.help.is_some())
    );
}

/// The Library offers to add a decided work under the missing key.
#[test]
fn a_missing_key_with_a_year_letter_is_offered_but_never_decided() {
    let fixture = Fixture::new("@article{lanterns, title={Invented lanterns}, author={Moss, Tern}, year={2020}}\n");
    let draft = fixture.file("draft.tex", "\\cite{moss2020a} and \\cite{moss2020lanterns}.\n");
    let read = read(fixture.check(&draft, None));
    let decided = |key: &str| {
        let finding = read.findings.iter().find(|finding| finding.key.as_deref() == Some(key));
        let help = finding.unwrap().help.as_ref().unwrap();
        assert_eq!(help.candidates[0].title.as_deref(), Some("Invented lanterns"));
        help.decided
    };
    assert!(!decided("moss2020a"));
    assert!(decided("moss2020lanterns"));
}

#[test]
fn a_live_citation_never_names_another_work_that_got_its_key() {
    let folder = tempfile::tempdir().unwrap();
    let path = ibis_sources::real_path(folder.path()).unwrap().join("refs.bib");
    let library = |fields: &str| {
        std::fs::write(&path, format!("@book{{tern2021,{fields}}}\n")).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file(&path, &Cancellation::default()).unwrap();
        engine
    };
    let tides = library("title={Tides of the North},author={Tern, Kai},year={2021}");
    let state = tides.state().unwrap();
    let record = state.index.snapshot().objects()[0].object.as_record().unwrap().clone();
    let (uri, fields) = fields::field_record(&record).unwrap();
    let cited = ibis_sources::document::LiveCitation {
        place: ibis_sources::document::OfficePlace {
            part: ibis_sources::document::Part::Body,
            paragraph: 1,
            column: 1,
            text: "(Tern, 2021)".into(),
        },
        works: vec![ibis_sources::document::LiveWork {
            uris: vec![uri],
            title: "Tides of the North".into(),
            fields,
            locator: None,
        }],
        quote: None,
        quote_unclear: false,
    };
    let named = |engine: &Engine| {
        let mut manuscript = Manuscript::default();
        add_live(&engine.state().unwrap(), &mut manuscript, vec![cited.clone()])
    };
    let (works, retitled) = named(&tides);
    assert!(works["tern2021"].is_ok());
    assert!(retitled.is_empty());
    // A corrected title is the same work, and the finding names the new one.
    let corrected = library("title={Tides of the {North} Sea},author={Tern, Kai},year={2021}");
    let (works, retitled) = named(&corrected);
    assert!(works["tern2021"].is_ok());
    let [finding] = retitled.as_slice() else {
        panic!("{retitled:?}")
    };
    assert_eq!(finding.problem, Problem::TitleChanged);
    assert_eq!(finding.key.as_deref(), Some("tern2021"));
    assert_eq!(finding.current.as_deref(), Some("Tides of the North Sea"));
    let reeds = library("title={A Field Guide to Reeds},author={Sedge, Ana},year={1998}");
    assert_eq!(
        named(&reeds).0["“Tides of the North”"].as_ref().err(),
        Some(&Problem::Missing)
    );
}

#[test]
fn short_page_ranges_keep_the_leading_digits() {
    assert!(on_page("123-28", "125"));
    assert!(on_page("1001–09", "1008"));
    assert!(!on_page("123-28", "28"));
    assert!(!on_page("123-28", "129"));
}

#[test]
fn check_reports_case_duplicate_keys_and_unclosed_entries_in_the_bibliography() {
    let case_bib = "@book{atlas2026, title = {Atlas}, author = {Lee, Ada}, year = {2026}}\n\
        @book{Vale2024, title = {First}, year = {2024}}\n\
        @book{vale2024, title = {Second}, year = {2024}}\n";
    let fixture = Fixture::new(case_bib);
    let draft = fixture.file("draft.tex", r"See \cite{Vale2024,vale2024}.");
    assert!(
        fixture
            .engine
            .scan_for_share(&draft, &Cancellation::default(), None, true)
            .is_ok()
    );
    let checked = read(fixture.check(&draft, None));
    assert!(!checked.settled(), "{checked:?}");
    assert!(
        checked.findings.iter().any(|finding| {
            finding.problem == Problem::BibliographyCaseDuplicate
                && finding.key.as_deref() == Some("Vale2024")
                && finding.current.as_deref() == Some("vale2024")
                && finding.line == Some(3)
        }),
        "{:?}",
        checked.findings
    );

    let unclosed_bib = "@book{atlas2026, title = {Atlas}, author = {Lee, Ada}, year = {2026}}\n\
        @book{broken, title = {Never closed\n";
    let fixture = Fixture::new(unclosed_bib);
    let draft = fixture.file("draft.md", "See [@atlas2026].\n");
    assert!(
        fixture
            .engine
            .scan_for_share(&draft, &Cancellation::default(), None, true)
            .is_ok()
    );
    let checked = read(fixture.check(&draft, None));
    assert!(!checked.settled(), "{checked:?}");
    assert!(
        checked
            .findings
            .iter()
            .any(|finding| { finding.problem == Problem::BibliographyNotClosed && finding.line == Some(2) }),
        "{:?}",
        checked.findings
    );
}

#[test]
fn manuscript_check_distinguishes_lettered_pages() {
    assert!(!on_page("12a", "12b"));
    assert!(!on_page("12b", "12a"));
    assert!(!on_page("12b-13c", "12a"));
    assert!(!on_page("12b-13c", "13d"));
    assert!(on_page("12a-12c", "12b"));
    assert!(!on_page("12a-12c", "12d"));
    assert!(on_page("12", "12a"));
    assert!(on_page("12f", "13"));
    assert!(on_page("387-8", "388"));
}

#[test]
fn manuscript_check_offers_the_works_behind_an_ambiguous_typo() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.md", "[@twic]");
    let checked = read(fixture.check(&draft, None));
    let help = checked.findings[0].help.as_ref().unwrap();
    assert!(help.near_keys.is_empty());
    assert!(!help.decided);
    let mut titles: Vec<_> = help.candidates.iter().filter_map(|c| c.title.as_deref()).collect();
    titles.sort();
    assert_eq!(titles, ["One", "Two"]);
}

#[test]
fn manuscript_check_counts_only_cited_latex_case_clashes() {
    let fixture = Fixture::new("@book{Vale,title={One}}\n@book{vale,title={Two}}\n@book{sun,title={Sun}}");
    for (name, text, count) in [
        ("draft.tex", r"\cite{Vale,Vale}", 1),
        ("draft.tex", r"\cite{vale}", 1),
        ("draft.tex", r"\cite{sun}", 0),
        ("draft.md", "[@Vale; @vale]", 0),
        ("draft.typ", "@Vale @vale", 0),
    ] {
        let checked = read(fixture.check(&fixture.file(name, text), None));
        assert_eq!(checked.findings.len(), count, "{text}");
    }
}

#[test]
fn manuscript_check_uses_the_same_duplicate_rule_as_a_citation() {
    let book = "@book{vale,title={First}}\n";
    let fixture = Fixture::new(&book.repeat(2));
    let draft = fixture.file("draft.md", "[@val]");
    let checked = read(fixture.check(&draft, None));
    assert_eq!(checked.findings[0].help.as_ref().unwrap().near_keys, ["vale"]);

    let other = fixture.file("more.bib", "@book{vale,title={Second}}");
    fixture.engine.open_file(&other, &Cancellation::default()).unwrap();
    let checked = read(fixture.check(&draft, None));
    let help = checked.findings[0].help.as_ref().unwrap();
    assert!(help.near_keys.is_empty());
    assert!(!help.decided);
    assert_eq!(help.candidates.len(), 2);
}

#[test]
fn reread_ai_names_must_match_every_path_component() {
    let fixture = Fixture::new(LIBRARY);
    let engine = fixture.engine.for_ai_app();
    let check = |name: &str| {
        let text = format!("---\nbibliography: {name}\n---\n[@vale2024]");
        read(
            engine
                .check_text(TextKind::Markdown, &text, None, &Cancellation::default())
                .unwrap()
                .value,
        )
    };
    assert_eq!(check("another/refs.bib").unread_bibliography, ["refs.bib"]);
    assert!(check("refs.bib").settled());
    let project = fixture.folder.path().file_name().unwrap().to_str().unwrap();
    assert!(check(&format!("{project}/refs.bib")).settled());
}

#[test]
fn reread_pandoc_names_a_json_library_by_id() {
    let fixture = Fixture::new(LIBRARY);
    fixture.file(
        "papers.json",
        r#"[{"id":"lamp","type":"book","title":"North","citation-key":"other"}]"#,
    );
    let draft = fixture.file("paper.md", "---\nbibliography: papers.json\n---\n[@lamp]");
    let check = fixture
        .engine
        .check_with_links(&draft, &Cancellation::default())
        .unwrap();
    let checked = read(check.result);
    assert!(checked.settled(), "{checked:?}");
    assert_eq!(checked.bibliography, ["papers.json"]);
}

#[test]
fn manuscript_guard_does_not_mint_a_different_record() {
    let fixture = Fixture::new(LIBRARY);
    let json = fixture.file(
        "papers.json",
        r#"[{"id":"lamp","citation-key":"n","type":"book","title":"North"},
            {"id":"s","citation-key":"lamp","type":"book","title":"South"}]"#,
    );
    fixture.engine.open_file(&json, &Cancellation::default()).unwrap();
    let draft = fixture.file("draft.md", "---\nbibliography: papers.json\n---\n[@lamp]");
    let CheckResult::Checked(check) = fixture.check(&draft, Some(&fixture.file("set.json", "[]"))) else {
        panic!()
    };
    assert_eq!(check.read.findings[0].problem, Problem::NotInSet);
    assert!(check.set_offers.is_empty());
}

#[test]
fn manuscript_guard_keeps_malformed_declarations_local() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.tex", "\\addbibresource{\nPrivate draft sentence");
    let cancel = Cancellation::default();
    let local = fixture.engine.check_with_links(&draft, &cancel).unwrap();
    let ai = fixture.engine.for_ai_app().check_file(&draft, None, &cancel).unwrap();
    let unread = read(ai.value).unread_bibliography;
    assert_eq!(
        unread,
        [crate::catalogue::say(None, "bibliography-name-unreadable", &[])]
    );
    assert_eq!(read(local.result).unread_bibliography, [r"\addbibresource{"]);
}

#[test]
fn manuscript_guard_reports_ris_as_unread_even_with_ids() {
    let fixture = Fixture::new("@book{lam,title={Other}}");
    fixture.file(
        "books.ris",
        "TY  - ADVS\nID  - lam\nTI  - North\nER  - \nTY  - BOOK\nID  - lamp\nTI  - South\nER  - \n",
    );
    let draft = fixture.file("draft.md", "---\nbibliography: books.ris\n---\n[@lam]");
    let check = fixture
        .engine
        .check_with_links(&draft, &Cancellation::default())
        .unwrap();
    let checked = read(check.result);
    assert_eq!(checked.unread_bibliography, ["books.ris"]);
    assert!(checked.bibliography.is_empty());
    assert!(checked.findings.is_empty());
    assert!(!checked.settled());
}

#[test]
fn manuscript_guard_skips_keyless_formats_beside_bibtex() {
    let fixture = Fixture::new("@book{lamp,title={South}}");
    let cancel = Cancellation::default();
    for (name, contents) in [
        ("books.ris", "TY  - BOOK\nID  - lam\nTI  - North\nER  - \n"),
        ("books.csv", "type,title\nbook,North\n"),
        ("books.enw", "%0 Book\n%T North\n"),
        (
            "books.xml",
            "<xml><records><record><ref-type>6</ref-type><titles><title>North</title></titles></record></records></xml>",
        ),
    ] {
        fixture.file(name, contents);
        let draft = fixture.file(
            "draft.md",
            &format!("---\nbibliography: [refs.bib, {name}]\n---\n[@lam; @lamp]"),
        );
        let check = fixture.engine.check_with_links(&draft, &cancel).unwrap();
        let checked = read(check.result);
        assert_eq!(checked.unread_bibliography, [name]);
        assert_eq!(checked.bibliography, ["refs.bib"]);
        assert_eq!(check.citations[0].items.len(), 1);
        assert!(checked.findings.is_empty());
    }
}

#[test]
fn manuscript_guard_reports_a_damaged_json_id_even_when_it_looks_like_a_cross_reference() {
    let fixture = Fixture::new(LIBRARY);
    fixture.file(
        "papers.json",
        r#"[{"id":"fig-lam","type":"book","title":"A","title":"B"},{"id":"ok","type":"book"}]"#,
    );
    let draft = fixture.file("draft.md", "---\nbibliography: papers.json\n---\n[@fig-lam]");
    let check = fixture
        .engine
        .check_with_links(&draft, &Cancellation::default())
        .unwrap();
    assert_eq!(problems(&read(check.result)), [(4, Some("fig-lam"), Problem::Damaged)]);
}

#[test]
fn manuscript_guard_keeps_only_unambiguous_names_of_unreadable_records() {
    let fixture = Fixture::new(LIBRARY);
    fixture.file(
        "papers.json",
        r#"[
            {"id":"one","citation-key":"first","type":"book","title":"A","title":"B"},
            {"id":"two","id":"other","citation-key":"second","type":"book"},
            {"id":"three","citation-key":"a","citation-key":"b","type":"book"},
            {"id":"ok","type":"book"}
        ]"#,
    );
    let draft = fixture.file(
        "draft.qmd",
        "---\nbibliography: papers.json\n---\n[@one; @first; @two; @other; @second; @three; @a; @b]",
    );
    let check = fixture
        .engine
        .check_with_links(&draft, &Cancellation::default())
        .unwrap();
    assert_eq!(
        problems(&read(check.result)),
        [
            (4, Some("one"), Problem::Damaged),
            (4, Some("first"), Problem::Damaged),
            (4, Some("two"), Problem::Missing),
            (4, Some("other"), Problem::Missing),
            (4, Some("second"), Problem::Damaged),
            (4, Some("three"), Problem::Damaged),
            (4, Some("a"), Problem::Missing),
            (4, Some("b"), Problem::Missing),
        ]
    );
}

#[test]
fn manuscript_guard_keeps_findings_for_skipped_records_without_a_correction() {
    let fixture = Fixture::new("@book{lamp,title={South}}");
    let cancel = Cancellation::default();
    for (name, contents, problem) in [
        ("more.bib", "@book{lam, title=}", Problem::Damaged),
        (
            "more.bib",
            "@book{lam,title={North}}\n@book{lam,title={West}}",
            Problem::Duplicate,
        ),
        (
            "more.json",
            r#"[{"id":"lam","type":"book"},{"id":"lam","type":"book"}]"#,
            Problem::Duplicate,
        ),
        (
            "more.json",
            r#"[{"id":"lam","type":"unknown","title":"North"},{"id":"other","type":"book","title":"West"}]"#,
            Problem::Damaged,
        ),
    ] {
        fixture.file(name, contents);
        let draft = fixture.file(
            "draft.md",
            &format!("---\nbibliography: [refs.bib, {name}]\n---\n[@lam]"),
        );
        let checked = read(fixture.engine.check_with_links(&draft, &cancel).unwrap().result);
        assert_eq!(checked.findings[0].help, None, "{contents}");
        assert_eq!(problems(&checked), [(4, Some("lam"), problem)], "{contents}");
    }
}

#[test]
fn manuscript_guard_limits_ai_lookups_to_named_libraries() {
    let fixture = Fixture::new("@book{other,title={South}}");
    let json = fixture.file(
        "papers.json",
        r#"[{"id":"lamp","citation-key":"other","type":"book","title":"North"}]"#,
    );
    let cancel = Cancellation::default();
    fixture.engine.open_file(&json, &cancel).unwrap();
    let text = "---\nbibliography: papers.json\n---\n[@other]";
    let check = fixture
        .engine
        .for_ai_app()
        .check_text(TextKind::Markdown, text, None, &cancel)
        .unwrap();
    let checked = read(check.value);
    assert_eq!(problems(&checked), [(4, Some("other"), Problem::Missing)]);
    assert_eq!(checked.bibliography, ["papers.json"]);
}

#[test]
fn manuscript_guard_rejects_an_unreadable_draft() {
    let fixture = Fixture::new(LIBRARY);
    let draft = fixture.file("draft.md", "[@lam]");
    std::fs::remove_file(&draft).unwrap();
    assert!(
        fixture
            .engine
            .bibliography_for_check(&draft, &Cancellation::default())
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn a_hundred_quotations_share_one_read_of_the_book() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new("@book{atlas,title={The tides},file={atlas.pdf}}\n");
    fixture.file("atlas.pdf", "%PDF-1.7\ntides\n");
    let lines: Vec<_> = (1..=100).map(|n| format!("The ship passed buoy {n}")).collect();
    let data = serde_json::json!({"read":{"pages":1,"labels":["7"],"text":[lines.join(". ")]}});
    let program = fixture.file(
        "invented-ibis",
        &format!(
            r#"#!/bin/sh
cat >/dev/null
echo read >> "$0.runs"
printf '%s' '{data}'
"#
        ),
    );
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let cancel = Cancellation::default();
    fixture.engine.reload_libraries(None, &cancel).unwrap();
    let engine = fixture
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let draft = lines
        .iter()
        .map(|line| format!("\"{line}\" [@atlas, p. 7].\n\n"))
        .collect::<String>();
    let path = fixture.file("draft.md", &draft);
    let result = read(engine.check_with_links(&path, &cancel).unwrap().result);
    assert!(result.findings.is_empty(), "{:?}", result.findings);
    assert_eq!(result.citations, 100);
    let runs = std::fs::read_to_string(fixture.folder.path().join("invented-ibis.runs")).unwrap();
    assert_eq!(runs.lines().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_missing_copy_leaves_an_absent_quote_unchecked_but_a_full_match_stands() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = Fixture::new("@book{atlas,title={The tides},file={:atlas.pdf:PDF;:missing.pdf:PDF}}\n");
    fixture.file("atlas.pdf", "%PDF-1.7\ntides\n");
    let program = fixture.file(
        "invented-ibis",
        r#"#!/bin/sh
cat >/dev/null
printf '%s' '{"read":{"pages":1,"labels":["7"],"text":["The tide turns at dawn."]}}'
"#,
    );
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let cancel = Cancellation::default();
    fixture.engine.reload_libraries(None, &cancel).unwrap();
    let engine = fixture
        .engine
        .clone()
        .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let path = fixture.file(
        "draft.md",
        "\"The tide turns at dawn\" [@atlas, p. 7].\n\n\"The ship sailed away\" [@atlas, p. 8].\n",
    );
    let result = read(engine.check_with_links(&path, &cancel).unwrap().result);
    assert_eq!(result.findings.len(), 1);
    assert_eq!(result.findings[0].problem, Problem::QuoteUnchecked);
}
