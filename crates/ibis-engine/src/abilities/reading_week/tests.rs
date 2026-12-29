use super::*;
use crate::home::Words;
use crate::request::AbilityRequest;
use crate::service::sources::zotero_fixture::Server;
use crate::{Cancellation, Engine, Method};
use ibis_core::contract::{ErrorCode, Language, LibraryId};
use ibis_core::zotero::Library;
use ibis_sources::zotero_local::HighlightText;
use serde_json::json;

fn add(week: &mut Newest, library: Library, parent: &str, key: &str, added: Option<i64>) {
    let mark = HighlightText {
        key: key.to_owned(),
        added,
        kind: AnnotationKind::Underline,
        attachment: "PDFA0001".into(),
        text: "A brass lantern".into(),
        page_label: Some("xii".into()),
        comment: "Compare lenses".into(),
        whole: true,
    };
    let library_id = if library == Library::User { "personal" } else { "group" };
    let marked = Marked {
        library,
        item: ItemRef {
            library: LibraryId::new(library_id).unwrap(),
            key: parent.to_owned(),
        },
        title: Some("Same title".into()),
        mark: &mark,
    };
    week.add(2 * WEEK, &marked);
}

fn open(server: &Server) -> Engine {
    let engine = Engine::with_zotero_port(server.port).unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-zotero"}),
            &Cancellation::default(),
        )
        .unwrap();
    engine
}

fn at(engine: &Engine, now: i64) -> Checked<ShownRows> {
    let known = Known {
        engine,
        words: Words(Language::English),
        cancel: &Cancellation::default(),
        link: None,
        quotation: None,
        origin: crate::abilities::Origin::Command,
        online: Online::Never,
        answers: &Default::default(),
        document: None,
        project: None,
        works: Vec::new(),
    };
    week(&known, now).unwrap()
}

#[test]
fn it_reads_the_open_libraries_and_ignores_edits_and_deleted_marks() {
    let server = Server::new();
    let mark = |key: &str, date: &str, deleted: bool| {
        json!({
            "key":key, "version":1, "itemType":"annotation", "parentItem":"PDFA0001", "annotationType":"highlight",
            "annotationText":"Invented tides", "annotationComment":"At dusk", "annotationPageLabel":"xii",
            "dateAdded":date, "dateModified":"1970-01-15T00:00:00Z", "deleted":deleted
        })
    };
    *server.highlight.lock().unwrap() = Some(json!([
        mark("ANNO0001", "1970-01-08T00:00:00Z", false),
        mark("ANNO0002", "1970-01-07T23:59:59Z", false),
        mark("ANNO0003", "1970-01-14T23:59:59Z", true),
        mark("ANNO0004", "not a date", false)
    ]));
    *server.group_highlight.lock().unwrap() = Some(mark("ANNO0005", "1970-01-14T23:59:59Z", false));
    let engine = open(&server);
    let shown = at(&engine, 2 * WEEK);
    assert!(shown.source_health.is_ok());
    let rows = shown.value.rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].item.as_ref().unwrap().key, "SYNTH234");
    assert_eq!(rows[0].text, "Invented tides");
    assert_eq!(rows[0].note.as_deref(), Some("At dusk"));
    assert!(rows[0].heading.contains("xii") && rows[0].heading.ends_with("1970-01-08T00:00Z"));
    assert_eq!(
        rows[0].opens.as_deref(),
        Some("zotero://open-pdf/library/items/PDFA0001?annotation=ANNO0001")
    );
    let asked = server.requests.lock().unwrap();
    assert!(!asked.iter().any(|path| path.contains("/groups/7/items")));
    drop(asked);
    let cancel = Cancellation::default();
    cancel.cancel();
    let stopped = engine.ability(&AbilityRequest::of(ABILITY.id), Language::English, &cancel);
    assert_eq!(stopped.unwrap_err().code, ErrorCode::Cancelled);
}

#[test]
fn it_sees_a_mark_added_after_the_library_opened() {
    let server = Server::new();
    let engine = open(&server);
    let now = jiff::Timestamp::now();
    assert!(at(&engine, now.as_second()).value.rows.is_empty());
    // Only the PDF annotations change. A restarted Zotero can serve the same papers with other marks.
    *server.highlight.lock().unwrap() = Some(json!({
        "key":"ANNO0007", "version":1, "itemType":"annotation", "parentItem":"PDFA0001",
        "annotationType":"highlight", "annotationText":"A new observation", "annotationPageLabel":"iv",
        "dateAdded":now.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
    }));
    server.instance.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(at(&engine, now.as_second()).value.rows[0].text, "A new observation");
}

#[test]
fn it_keeps_dates_and_links_across_papers_and_groups() {
    let mut week = Newest::default();
    for time in [None, Some(WEEK - 1), Some(2 * WEEK + 1)] {
        add(&mut week, Library::User, "OTHER001", "ANNO0002", time);
    }
    add(&mut week, Library::User, "PAPER001", "ANNO0001", Some(WEEK));
    add(&mut week, Library::Group(42), "PAPER001", "ANNO0001", Some(2 * WEEK));
    add(&mut week, Library::User, "PAPER002", "BAD&LINK", Some(2 * WEEK));
    assert!(!week.left_out);
    let marks: Vec<_> = week.rows.into_values().collect();
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[0].added, "1970-01-15T00:00Z");
    assert_eq!(marks[0].page.as_deref(), Some("xii"));
    assert_eq!(marks[0].note.as_deref(), Some("Compare lenses"));
    assert_eq!(
        marks[0].opens,
        "zotero://open-pdf/groups/42/items/PDFA0001?annotation=ANNO0001"
    );
    assert_eq!(
        marks[1].opens,
        "zotero://open-pdf/library/items/PDFA0001?annotation=ANNO0001"
    );
}

#[test]
fn it_shows_the_newest_hundred_and_breaks_ties_by_identity() {
    let mut week = Newest::default();
    for i in (0..=MOST).rev() {
        add(&mut week, Library::User, "PAPER001", &format!("ANNO{i:04}"), Some(WEEK));
    }
    add(&mut week, Library::User, "PAPER002", "ANNO9999", Some(WEEK + 1));
    assert!(week.left_out);
    let marks: Vec<_> = week.rows.into_iter().collect();
    assert_eq!(marks.len(), MOST);
    assert_eq!(marks[0].0.1.key, "PAPER002");
    assert!(marks[1].1.opens.ends_with("ANNO0000"));
    assert!(marks[MOST - 1].1.opens.ends_with("ANNO0098"));
}
