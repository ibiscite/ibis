use super::*;
use serde_json::json;
pub(super) fn library(records: Vec<serde_json::Value>) -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invented.csljson");
    std::fs::write(&path, serde_json::to_vec(&records).unwrap()).unwrap();
    let engine = Engine::new().unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    (dir, engine)
}

#[test]
fn library_counts_use_the_same_words_in_the_picker() {
    let health = health::SourceHealth {
        status: health::HealthStatus::Findings,
        findings: vec![health::SourceFinding::SourceWarnings {
            library: LibraryId::new("invented").unwrap(),
            count: 3,
        }],
    };
    assert_eq!(health.entries_to_check(), 3);
    let status = source_status(health, Language::English);
    assert_eq!(status[0].text, "3 entries to check");
    assert!(status[0].cause == PickerProblemKind::LibraryWarnings);
}

fn find(engine: &Engine, query: &str, recent: &[ItemRef], language: Language) -> PickerSearchResult {
    search(
        engine,
        query,
        recent,
        language,
        SearchPresentation::default(),
        &Cancellation::default(),
    )
    .unwrap()
}

pub(super) fn two_books() -> (tempfile::TempDir, Engine) {
    library(vec![
        json!({"id":"vale", "citation-key":"vale2024", "title":"Imaginary lanterns", "type":"article-journal",
            "author":[{"family":"Vale","given":"Mira"}], "issued":{"date-parts":[[2024]]}}),
        json!({"id":"fen", "citation-key":"fen2023", "title":"Invented bridges", "type":"book",
            "author":[{"family":"Fen","given":"Tavi"}], "issued":{"date-parts":[[2023]]}}),
    ])
}

#[test]
fn empty_search_shows_the_last_five_bib_entries_in_file_order_only_without_recents() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tides.bib");
    let entries = ["coast", "waves", "shoal", "atoll", "reef", "delta", "bay"]
        .map(|key| format!("@book{{{key}, title={{{key}}}}}"))
        .join("\n");
    std::fs::write(&path, &entries).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let found = find(&engine, "", &[], Language::English);
    let [section] = found.sections.as_slice() else {
        panic!("expected one section")
    };
    assert!(section.heading);
    assert_eq!(section.title.as_deref(), Some("Last in \u{2068}tides\u{2069}"));
    let keys = |section: &PickerSection| {
        section
            .rows
            .iter()
            .map(|row| row.citation_key.clone().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(section), ["shoal", "atoll", "reef", "delta", "bay"]);

    let cited = find(&engine, "", &[section.rows[1].id.clone()], Language::English);
    assert_eq!(cited.sections.len(), 1);
    assert_eq!(keys(&cited.sections[0]), ["atoll"]);

    std::fs::write(
        &path,
        format!("{entries}\n@book{{dated, title={{New}}, dateadded={{2026-12-01}}}}"),
    )
    .unwrap();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let added = find(&engine, "", &[], Language::English);
    assert_eq!(added.sections.len(), 1);
    assert_eq!(keys(&added.sections[0]), ["dated"]);
}

#[test]
fn sections_count_the_untruncated_search_and_fill_recent_sections() {
    let (_dir, engine) = library(
        (0..53)
            .map(|n| {
                json!({
                    "id": format!("invented-{n:02}"), "title": format!("Imaginary lantern {n}"),
                    "type": "article-journal", "author": [{"family": "Vale", "given": "Mira"}],
                    "container-title": "Journal of Imaginary Lanterns", "date-added": "2026-01-05"
                })
            })
            .collect(),
    );
    let result = find(&engine, "lantern", &[], Language::English);
    assert_eq!(result.count_label.as_deref(), Some("53 results"));
    assert_eq!(result.sections[0].kind, PickerSectionKind::Best);
    assert_eq!(result.sections[0].rows.len(), 50);
    let selected = &result.sections[0].rows[0];
    assert_eq!(selected.authors, ["Mira Vale"]);
    assert_eq!(selected.first_author.as_deref(), Some("Vale"));
    assert_eq!(selected.item_type.as_deref(), Some("article-journal"));
    assert_eq!(
        selected.bylines,
        [
            "Mira Vale · Journal of Imaginary Lanterns",
            "Vale · Journal of Imaginary Lanterns",
            "Mira Vale",
            "Vale",
        ]
    );
    let recents = find(&engine, "", std::slice::from_ref(&selected.id), Language::English);
    assert_eq!(recents.count_label, None);
    assert_eq!(recents.sections[0].kind, PickerSectionKind::CitedHere);
    assert_eq!(recents.sections[0].rows[0].id, selected.id);
    assert_eq!(recents.sections[1].kind, PickerSectionKind::RecentlyAdded);
    assert_eq!(recents.sections[1].rows.len(), 12);
    assert!(recents.sections[1].rows.iter().all(|row| row.id != selected.id));
    assert_eq!(recents.sections[0].rows[0].full_byline, selected.full_byline);
}

#[test]
fn picker_projects_journal_and_web_details_from_a_ris_library() {
    let engine = Engine::new().unwrap().without_file_watches();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ris/picker-row-metadata.ris");
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let inspect = |query| find(&engine, query, &[], Language::English).sections[0].rows[0].clone();

    let article = inspect("lantern survey");
    assert_eq!(article.journal.as_deref(), Some("Journal of Imaginary Quays"));
    assert_eq!(article.date_text.as_deref(), Some("2024"));
    assert_eq!(
        article
            .line_parts
            .iter()
            .map(|p| (p.text.as_str(), p.priority))
            .collect::<Vec<_>>(),
        [("Mira Vale", 1), ("2024", 2), ("Journal of Imaginary Quays 12(3)", 0)]
    );
    assert_eq!(article.bylines[0], "Mira Vale · Journal of Imaginary Quays 12(3)");
    assert_eq!(
        article.full_byline,
        "Mira Vale · 2024 · Journal of Imaginary Quays 12(3)"
    );

    let published = inspect("tide calendar");
    assert_eq!(published.year.as_deref(), Some("2025"));
    assert_eq!(published.date_text.as_deref(), Some("2025-02-19"));
    assert_eq!(
        published.bylines,
        [
            "Imaginary Harbour Observatory · harbour.example.org",
            "Imaginary Harbour Observatory"
        ]
    );
    assert_eq!(
        published.full_byline,
        "Imaginary Harbour Observatory · 2025-02-19 · harbour.example.org"
    );

    let accessed = inspect("tide report");
    assert!(accessed.year.is_none());
    assert!(accessed.journal.is_none());
    assert_eq!(accessed.date_text.as_deref(), Some("read 2025-03-04"));
    assert_eq!(accessed.bylines[0], "Tavi Fen · tides.example.org");
    assert_eq!(accessed.full_byline, "Tavi Fen · read 2025-03-04 · tides.example.org");

    let missing = inspect("untimed notice");
    assert!(missing.date_text.is_none());
    assert!(missing.journal.is_none());
    assert!(missing.full_byline.is_empty() && missing.bylines.is_empty());

    let book = inspect("bridge book");
    assert_eq!(book.bylines[0], "Ada Linn · Invented Society Press");
    assert_eq!(book.date_text.as_deref(), Some("2021"));
}

#[test]
fn row_details_hide_only_the_shown_lines() {
    let engine = Engine::new().unwrap().without_file_watches();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/ris/picker-row-metadata.ris");
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    let inspect = |query, details| {
        search(
            &engine,
            query,
            &[],
            Language::English,
            SearchPresentation {
                details,
                ..SearchPresentation::default()
            },
            &Cancellation::default(),
        )
        .unwrap()
        .sections[0]
            .rows[0]
            .clone()
    };
    let shown = |authors, year, venue| RowDetails {
        authors,
        year,
        venue,
        ..RowDetails::default()
    };

    let article = inspect("lantern survey", shown(false, true, true));
    assert_eq!(article.bylines[0], "Journal of Imaginary Quays 12(3)");
    assert_eq!(article.full_byline, "2024 · Journal of Imaginary Quays 12(3)");
    // Peek, search and screen readers keep every fact.
    assert_eq!(article.authors, ["Mira Vale"]);
    let article = inspect("lantern survey", shown(true, false, true));
    assert!(article.date_text.is_none());
    assert_eq!(article.year.as_deref(), Some("2024"));
    assert_eq!(article.full_byline, "Mira Vale · Journal of Imaginary Quays 12(3)");
    let article = inspect("lantern survey", shown(true, true, false));
    assert_eq!(article.bylines, ["Mira Vale", "Vale"]);
    assert_eq!(article.journal.as_deref(), Some("Journal of Imaginary Quays"));

    // A web page's site is its venue, so without venues its authors show.
    let page = inspect("tide report", shown(true, true, false));
    assert_eq!(page.bylines[0], "Tavi Fen");
    let page = inspect("tide calendar", shown(true, true, false));
    assert!(
        page.bylines.iter().all(|line| !line.contains("harbour.example.org")),
        "{:?}",
        page.bylines
    );

    for query in ["lantern survey", "tide calendar", "tide report", "bridge book"] {
        let bare = inspect(query, shown(false, false, false));
        assert!(
            bare.full_byline.is_empty() && bare.bylines.is_empty(),
            "{query}: {:?}",
            bare.bylines
        );
        assert!(bare.date_text.is_none(), "{query}");
    }
}

#[test]
fn picker_keeps_only_the_publication_details_given_by_csl() {
    let (_dir, engine) = library(vec![
        json!({"id":"article", "title":"Invented issue only", "type":"article-journal",
            "issue":3, "publisher":"Fictional Press"}),
        json!({"id":"page", "title":"Invented monthly bulletin", "type":"webpage",
            "issued":{"date-parts":[[2025,3]]}, "accessed":{"date-parts":[[2025,4,1]]}}),
        json!({"id":"accessed", "title":"Invented annual report page", "type":"webpage",
            "accessed":{"date-parts":[[2025]]}}),
    ]);
    let inspect = |query| find(&engine, query, &[], Language::English).sections[0].rows[0].clone();
    let article = inspect("issue only");
    assert_eq!(article.bylines, ["(3)"]);
    assert!(article.journal.is_none() && article.date_text.is_none());
    assert_eq!(inspect("monthly bulletin").date_text.as_deref(), Some("2025-03"));
    assert_eq!(inspect("annual report").date_text.as_deref(), Some("read 2025"));
}

#[test]
fn picker_web_date_gives_raw_precedence_over_a_conflicting_literal() {
    let (_dir, engine) = library(vec![json!({
        "id":"invented", "title":"Invented lantern calendar", "type":"webpage",
        "issued":{"raw":"2025-03-04", "literal":"1998"}
    })]);
    let result = find(&engine, "lantern calendar", &[], Language::English);
    let row = &result.sections[0].rows[0];
    assert_eq!(row.year.as_deref(), Some("2025"));
    assert_eq!(row.date_text.as_deref(), Some("2025-03-04"));
    assert_eq!(row.full_byline, "2025-03-04");
}

#[test]
fn picker_web_date_keeps_numeric_and_string_circa_flags() {
    let (_dir, engine) = library(vec![
        json!({"id":"numeric", "title":"Invented numeric flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":1}}),
        json!({"id":"string", "title":"Invented string flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":"1"}}),
        json!({"id":"exact", "title":"Invented exact flag", "type":"webpage",
            "issued":{"date-parts":[[2025,3]], "circa":0}}),
    ]);
    let dates = ["numeric flag", "string flag", "exact flag"].map(|query| {
        let result = find(&engine, query, &[], Language::English);
        result.sections[0].rows[0].date_text.clone().unwrap()
    });
    assert_eq!(dates, ["~2025-03", "~2025-03", "2025-03"]);
}

#[test]
fn a_row_says_as_much_as_its_size_allows() {
    use ibis_core::contract::settings::Density;
    let (_dir, engine) = library(vec![
        json!({
            "id":"shore", "type":"article-journal", "title":"Shorelines", "container-title":"Quays",
            "author":[{"family":"Vale"}], "issued":{"date-parts":[[2024]]},
            "abstract":"<p>Abstract: Tides, <i>e.g.</i> in Fen, move sand. More follows.</p>"
        }),
        json!({"id":"fen", "type":"book", "title":"Shoreless", "abstract":" "}),
    ]);
    let snapshot = engine.snapshot().unwrap();
    let shown = |key: &str, size| {
        let object = snapshot
            .objects()
            .iter()
            .find(|object| object.object.id().key.contains(key));
        let details = RowDetails {
            size,
            ..RowDetails::default()
        };
        let row = super::row(object.unwrap(), Language::English, details).unwrap();
        (row.bylines.first().cloned().unwrap_or_default(), row.about)
    };
    let about = Some("Tides, e.g. in Fen, move sand.".to_owned());
    assert_eq!(shown("shore", Density::Small), ("Vale".into(), None));
    assert_eq!(shown("shore", Density::Medium), ("Vale · Quays".into(), None));
    assert_eq!(shown("shore", Density::Large), ("Vale · Quays".into(), about));
    assert_eq!(shown("fen", Density::Large).1, None);
}

#[test]
fn picker_title_keeps_comparisons_and_drops_formatting() {
    let (_dir, engine) = library(vec![json!({"id":"shore","type":"book",
        "title":"<span class = \"nocase\">X</span> <i>Sea birds</i> <I >海鳥</I> p < 0.05"})]);
    let result = find(&engine, "birds", &[], Language::English);
    assert_eq!(result.sections[0].rows[0].title, "X Sea birds 海鳥 p < 0.05");
}

#[test]
fn a_collection_match_names_the_right_parent_when_names_repeat() {
    let home = crate::test_support::scratch().unwrap();
    let engine = crate::service::sources::tests::invented_profiles(home.path(), 0)().unwrap();
    let database = rusqlite::Connection::open(home.path().join("library/zotero.sqlite")).unwrap();
    database
        .execute_batch(
            "INSERT INTO collections VALUES(31,1,'FOLDER01','North',NULL),(32,1,'FOLDER02','South',NULL),
            (33,1,'FOLDER03','Lagoons',31),(34,1,'FOLDER04','Lagoons',32);
         INSERT INTO collectionItems VALUES(34,10);",
        )
        .unwrap();
    drop(database);
    let open = json!({"action":"open-zotero","profile":"Invented library"});
    engine
        .dispatch(crate::Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    let found = find(&engine, "lagoons", &[], Language::English);
    let reasons = &found.sections[0].rows[0].match_reasons;
    assert!(
        reasons
            .iter()
            .any(|why| why.contains("Lagoons") && why.contains("South")),
        "{reasons:?}"
    );
}

#[test]
fn search_explains_an_author_hidden_by_et_al() {
    let (_dir, engine) = library(vec![json!({
        "id":"birds", "title":"Invented birds", "type":"book",
        "author":[{"family":"Rook"},{"family":"Vale"},{"family":"林"},{"family":"Müller"}]
    })]);
    let reasons = |q| {
        find(&engine, q, &[], Language::English).sections[0].rows[0]
            .match_reasons
            .clone()
    };
    assert!(reasons("rook").is_empty());
    assert_eq!(reasons("muller"), ["Matched in the authors"]);
    assert_eq!(reasons("author:muller"), ["Matched in the authors"]);
    assert_eq!(reasons("rook muller"), ["Matched in the authors"]);
}

pub(crate) fn indexed_birds(text: &str) -> (tempfile::TempDir, Engine) {
    bird_library(text, None)
}

fn bird_library(text: &str, second: Option<&str>) -> (tempfile::TempDir, Engine) {
    let home = crate::test_support::scratch().unwrap();
    let engine = crate::service::sources::tests::invented_profiles(home.path(), 0)().unwrap();
    let data = home.path().join("library");
    let database = rusqlite::Connection::open(data.join("zotero.sqlite")).unwrap();
    database
        .execute_batch(
            "INSERT INTO items VALUES(20,1,'PDFILE01',1,4,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemAttachments VALUES(20,10,0,'application/pdf','storage:invented.pdf',NULL);
             INSERT INTO fulltextItems VALUES(20,1,1,20,20,1,1);",
        )
        .unwrap();
    if let Some(second) = second {
        database
            .execute_batch(
                "INSERT INTO items VALUES(21,1,'SYNTH002',1,1,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemDataValues VALUES(21,'Northern colonies');
             INSERT INTO itemData VALUES(21,1,21);
             INSERT INTO items VALUES(22,1,'PDFILE02',1,4,'2020-01-01 00:00:00','2020-01-01 00:00:00');
             INSERT INTO itemAttachments VALUES(22,21,0,'application/pdf','storage:second.pdf',NULL);
             INSERT INTO fulltextItems VALUES(22,1,1,20,20,1,1);",
            )
            .unwrap();
        let folder = data.join("storage/PDFILE02");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(".zotero-ft-cache"), second).unwrap();
    }
    drop(database);
    let folder = data.join("storage/PDFILE01");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("invented.pdf"), b"%PDF-1.7\n").unwrap();
    std::fs::write(folder.join(".zotero-ft-cache"), text).unwrap();
    let open = json!({"action":"open-zotero","profile":"Invented library"});
    engine
        .dispatch(crate::Method::Libraries, &open, &Cancellation::default())
        .unwrap();
    (home, engine)
}

pub(super) fn reviewed(engine: &Engine, format: &str) -> (PickerPreviewResult, PickerDraft) {
    use citing::{Input, Out, Session, known};
    let mut session = Session::new(1, Language::English, vec![]);
    let mut entries = Entries::default();
    let mut work = vec![];
    for input in [
        Input::Front(citing::delivery::Front {
            format: Some(format.into()),
            ..Default::default()
        }),
        Input::Typed {
            text: "lanterns".into(),
            number: 1,
        },
        Input::Library(Some(known::Library { reading: 1 })),
    ] {
        work.extend(session.step(input));
    }
    while let Some(effect) = work.pop() {
        if let Out::Start(job, question) = effect {
            let answer = known::answer(engine, &mut entries, &question, None, &Cancellation::default());
            work.extend(session.step(Input::Answer {
                job,
                answer: Box::new(answer),
            }));
        }
    }
    (
        session.known.citation_now().unwrap().shown.clone(),
        session.delivery_draft(),
    )
}

#[test]
fn only_a_quotation_is_taken_for_one() {
    use ibis_core::search::{MatchField, PassageFit, PassagePlace, Said};
    let quotes = |field, fit, words: usize| {
        let text = "Gulls nest late in the rain.";
        let end = text.match_indices(' ').nth(words - 1).map_or(text.len(), |(at, _)| at);
        is_quotation(&Said {
            field,
            page: None,
            text: text.into(),
            place: PassagePlace {
                fit,
                spread: 0,
                found: std::iter::once(0..end).collect(),
            },
            mentions: Vec::new(),
        })
    };
    use PassageFit::{Apart, Together, Typed};
    assert!(quotes(MatchField::Attachment, Typed, 4));
    // With the author's name typed beside them.
    assert!(quotes(MatchField::Highlight, Together, 5));
    // Three words, words that stand apart, and what the abstract or a note says.
    assert!(!quotes(MatchField::Attachment, Typed, 3));
    assert!(!quotes(MatchField::Attachment, Apart, 5));
    assert!(!quotes(MatchField::Abstract, Typed, 5));
    assert!(!quotes(MatchField::Note, Typed, 5));
}
