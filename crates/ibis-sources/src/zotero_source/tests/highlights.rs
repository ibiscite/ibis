use super::*;
use std::collections::VecDeque;

struct Pages(VecDeque<(&'static str, Result<Response, TransportError>)>);

impl Transport for Pages {
    fn get(&mut self, path: &str) -> Result<Response, TransportError> {
        let (expected, answer) = self.0.pop_front().unwrap();
        assert!(path.contains(expected), "{path}");
        if expected == FULL {
            assert!(!path.contains("since="));
        }
        answer
    }
}

impl Drop for Pages {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            assert!(self.0.is_empty());
        }
    }
}

const FULL: &str = "itemType=annotation&format=json&include=data&limit=1000&start=0";
const VERSIONS: &str = "itemType=annotation&format=versions";

fn page(server: &str, version: u64, rows: Value) -> Result<Response, TransportError> {
    let mut response = ItemsApi(vec![]).get("items")?;
    let count = rows
        .as_array()
        .map_or_else(|| rows.as_object().unwrap().len(), Vec::len);
    response.body = serde_json::to_vec(&rows).unwrap();
    for (name, value) in &mut response.headers {
        match name.as_str() {
            "Zotero-Server-ID" => *value = server.to_owned(),
            "Last-Modified-Version" => *value = version.to_string(),
            "Total-Results" => *value = count.to_string(),
            _ => {}
        }
    }
    Ok(response)
}

fn file(key: &str, parent: &str) -> Value {
    json!({"key":key,"data":{"key":key,"parentItem":parent,"itemType":"attachment","linkMode":"linked_file","contentType":"application/pdf"}})
}

fn mark(key: &str, version: u64, text: &str) -> Value {
    json!({"key":key,"data":{"key":key,"version":version,"parentItem":"FILE0001","itemType":"annotation",
        "annotationType":"highlight","annotationText":text,"annotationPosition":"{\"pageIndex\":48}"}})
}

#[test]
fn highlight_rereads_check_versions_and_keep_the_last_complete_read() {
    let source = ZoteroSource::default();
    let id = library_id(&[], Library::User);
    let read = |server: &str, version, parent: &str, pages| {
        let mut reading = source.search_reading();
        reading.libraries = vec![(id.clone(), Library::User)];
        reading.live_revisions = Some(vec![Some((server.to_owned(), version))]);
        let mut transports = [
            Pages(VecDeque::from([
                (
                    "itemType=attachment",
                    page(server, version, json!([file("FILE0001", parent)])),
                ),
                ("itemType=note", Err(TransportError::TooLarge)),
            ])),
            Pages(pages),
        ]
        .into_iter();
        let reading = reading.child_inventory(|| transports.next().unwrap(), &|| false);
        let known = reading.search_children[&id].highlights.is_some();
        assert_eq!(reading.needs_child_inventory(), !known, "a broken read is tried again");
        reading.search_children[&id].highlights.as_ref().map(|rows| {
            rows.iter()
                .map(|(paper, mark)| format!("{paper} {}", mark.text))
                .collect::<Vec<_>>()
        })
    };
    let mut ink = mark("ANNO0003", 1, "ink");
    ink["data"]["annotationType"] = json!("ink");
    let initial = json!([mark("ANNO0001", 1, "first"), mark("ANNO0002", 1, "deleted"), ink]);
    assert_eq!(
        read("one", 1, "SYNTH001", [(FULL, page("one", 1, initial))].into())
            .unwrap()
            .len(),
        2
    );
    let versions = json!({"ANNO0001":2,"ANNO0003":1,"ANNO0004":2});
    let changes = json!([mark("ANNO0001", 2, "edited"), mark("ANNO0004", 2, "new")]);
    assert_eq!(
        read(
            "one",
            2,
            "SYNTH001",
            [
                (VERSIONS, page("one", 2, versions.clone())),
                ("&since=1", page("one", 2, changes))
            ]
            .into()
        )
        .unwrap(),
        ["SYNTH001 edited", "SYNTH001 new"]
    );
    assert_eq!(
        read(
            "one",
            3,
            "SYNTH002",
            [
                (VERSIONS, page("one", 3, versions.clone())),
                ("&since=2", page("one", 4, json!([])))
            ]
            .into()
        ),
        None
    );
    assert_eq!(
        read(
            "one",
            4,
            "SYNTH002",
            [
                (VERSIONS, page("one", 4, versions)),
                ("&since=2", page("one", 4, json!([])))
            ]
            .into()
        )
        .unwrap(),
        ["SYNTH002 edited", "SYNTH002 new"]
    );
    // The same version again asks for nothing.
    assert_eq!(
        read("one", 4, "SYNTH002", [].into()).unwrap(),
        ["SYNTH002 edited", "SYNTH002 new"]
    );
    let restored = json!([mark("ANNO0002", 1, "restored")]);
    assert_eq!(
        read(
            "one",
            5,
            "SYNTH002",
            [
                (VERSIONS, page("one", 5, json!({"ANNO0002":1}))),
                ("&since=4", page("one", 5, json!([]))),
                (FULL, page("one", 5, restored))
            ]
            .into()
        )
        .unwrap(),
        ["SYNTH002 restored"]
    );
    assert!(
        read("two", 6, "SYNTH002", [(FULL, page("two", 6, json!([])))].into())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_read_that_always_breaks_off_is_given_up_until_zotero_changes() {
    struct Busy;
    impl Transport for Busy {
        fn get(&mut self, _: &str) -> Result<Response, TransportError> {
            Err(TransportError::TimedOut)
        }
    }
    let source = ZoteroSource::default();
    let mut reading = source.search_reading();
    reading.libraries = vec![(library_id(&[], Library::User), Library::User)];
    reading.live_revisions = Some(vec![Some(("one".into(), 1))]);
    let mut tries = 0;
    while reading.needs_child_inventory() {
        reading = reading.child_inventory(|| Busy, &|| false);
        tries += 1;
    }
    assert_eq!(tries, 3);
}

#[test]
fn open_and_closed_highlights_match_by_library() {
    let dir = closed::tests::fixture();
    let db = closed::tests::open(dir.path());
    db.execute_batch("
        CREATE TABLE itemAnnotations(itemID INTEGER PRIMARY KEY,parentItemID INT,type INT,text TEXT,comment TEXT,pageLabel TEXT,sortIndex TEXT,position TEXT);
        INSERT INTO items VALUES
        (20,1,'SYNTH002',1,1,'2020-01-01','2020-01-01'),
        (21,1,'FILE0002',1,4,'2020-01-01','2020-01-01'),
        (22,2,'FILE0001',1,4,'2020-01-01','2020-01-01'),
        (23,1,'FILE0003',1,4,'2020-01-01','2020-01-01'),
        (24,1,'FILE0004',1,4,'2020-01-01','2020-01-01');
        INSERT INTO itemAttachments VALUES
        (14,10,0,'application/pdf','storage:a.pdf',NULL),(21,20,0,'application/pdf','storage:b.pdf',NULL),
        (22,11,0,'application/pdf','storage:c.pdf',NULL),(23,10,0,'application/pdf','storage:d.pdf',NULL),
        (24,12,0,'application/pdf','storage:e.pdf',NULL);
        INSERT INTO deletedItems VALUES(23),(40);
    ").unwrap();
    let mut personal = vec![];
    let mut group = vec![];
    let long = "x".repeat(300_000);
    for (i, (pdf, kind, words, comment, label, sort)) in [
        (14, 1, "same", "", " 37 ", "2"),
        (14, 5, "line", "", "xxiv", "1"),
        (14, 1, "", "comment", "", "3"),
        (14, 2, "", "sticky", "", "4"),
        (14, 4, "", "ink", "", "5"),
        (14, 1, long.as_str(), "", "", "6"),
        (21, 1, "same", "", "", "1"),
        (22, 1, "group", "", "", "1"),
        (23, 1, "binned pdf", "", "", "1"),
        (24, 1, "binned paper", "", "", "1"),
        (14, 1, "binned mark", "", "", "1"),
        (14, 1, "", "", "", "7"),
        (14, 1, "kept", long.as_str(), &long[..256], "6"),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("ANNO{:04}", i + 10);
        let id = i as i64 + 30;
        let library = if pdf == 22 { 2 } else { 1 };
        db.execute(
            "INSERT INTO items VALUES(?1,?2,?3,1,5,'2020-01-01 00:00:00','2020-01-02 00:00:00')",
            rusqlite::params![id, library, key],
        )
        .unwrap();
        db.execute(
            "INSERT INTO itemAnnotations VALUES(?1,?2,?3,?4,?5,?6,?7,'{\"pageIndex\":48}')",
            rusqlite::params![id, pdf, kind, words, comment, label, sort],
        )
        .unwrap();
        if pdf == 23 || id == 40 {
            continue;
        }
        let mut row = mark(&key, 1, words);
        let data = &mut row["data"];
        data["dateAdded"] = json!("2020-01-01T00:00:00Z");
        data["dateModified"] = json!("2020-01-02T00:00:00Z");
        data["parentItem"] = json!(match pdf {
            21 => "FILE0002",
            24 => "FILE0004",
            _ => "FILE0001",
        });
        data["annotationType"] = json!(match kind {
            2 => "note",
            4 => "ink",
            5 => "underline",
            _ => "highlight",
        });
        data["annotationComment"] = json!(comment);
        data["annotationPageLabel"] = json!(label);
        data["annotationSortIndex"] = json!(sort);
        if library == 2 {
            group.push(row)
        } else {
            personal.push(row)
        }
    }
    drop(db);
    let mut snapshot = closed::read_all(dir.path()).unwrap();
    let mut source = ZoteroSource::new(&[Library::User, Library::Group(4321)]).unwrap();
    source.publish_closed(&snapshot, None, &|| false).unwrap();
    let closed = source.reading();
    let mut live = source.reading();
    live.live_revisions = Some(vec![Some(("one".into(), 1)); 2]);
    let answer = |body| page("one", 1, body);
    let mut transports = [
        Pages(VecDeque::from([
            (
                "users/0/items?itemType=attachment",
                answer(json!([file("FILE0002", "SYNTH002"), file("FILE0001", "SYNTH001")])),
            ),
            ("itemType=note", answer(json!([]))),
            (
                "groups/4321/items?itemType=attachment",
                answer(json!([file("FILE0001", "SYNTH001")])),
            ),
            ("itemType=note", answer(json!([]))),
        ])),
        Pages(VecDeque::from([
            (FULL, answer(json!(personal))),
            ("groups/4321/items?itemType=annotation", answer(json!(group))),
        ])),
    ]
    .into_iter();
    let live = live.child_inventory(|| transports.next().unwrap(), &|| false);
    for (id, library) in &live.libraries {
        let rows = live.search_children[id].highlights.as_ref().unwrap();
        assert!(closed.search_children[id].highlights.as_ref() == Some(rows));
        for reading in [&live, &closed] {
            let pdfs = reading.pdf_highlights(id).unwrap().collect::<Vec<_>>();
            assert_eq!(pdfs.len(), rows.len());
            assert!(pdfs.iter().all(|(_, mark)| mark.added == Some(1_577_836_800)));
        }
        if *library == Library::User {
            assert_eq!(rows.len(), 6);
            assert_eq!(rows[0].1.page_label.as_deref(), Some("xxiv"));
            assert_eq!(rows[1].1.page_label.as_deref(), Some("37"));
            assert_eq!(rows[2].1.comment, "comment");
            assert!(rows[2].1.page_label.is_none());
            assert!(!rows[3].1.whole && rows[3].1.text.is_empty());
            assert!(!rows[4].1.whole && rows[4].1.comment.is_empty() && rows[4].1.page_label.is_none());
            assert_eq!(rows[5].0, "SYNTH002");
            assert_eq!(rows[5].1.text, rows[1].1.text);
        } else {
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].1.text, "group");
        }
    }
    snapshot.highlights.as_mut().unwrap()[0].2.text.push('!');
    source.publish_closed(&snapshot, None, &|| false).unwrap();
    assert!(!closed.same_search_content(&source.reading()));
}

#[test]
fn exhausting_the_pdf_budget_leaves_highlights_for_completed_libraries() {
    let mut reading = ZoteroSource::default().reading();
    let user = library_id(&[], Library::User);
    let group = library_id(&[], Library::Group(4321));
    reading.libraries = vec![(user.clone(), Library::User), (group.clone(), Library::Group(4321))];
    reading.live_revisions = Some(vec![Some(("one".into(), 1)); 2]);
    let mut transports = [
        Pages(VecDeque::from([
            (
                "users/0/items?itemType=attachment",
                page("one", 1, json!([file("FILE0001", "SYNTH001")])),
            ),
            ("itemType=note", page("one", 1, json!([]))),
            ("groups/4321/items?itemType=attachment", Err(TransportError::TooLarge)),
            ("itemType=note", Err(TransportError::TooLarge)),
        ])),
        Pages(VecDeque::from([(
            FULL,
            page("one", 1, json!([mark("ANNO0001", 1, "kept")])),
        )])),
    ]
    .into_iter();
    let reading = reading.child_inventory(|| transports.next().unwrap(), &|| false);
    assert_eq!(
        reading.search_children[&user].highlights.as_ref().unwrap()[0].1.text,
        "kept"
    );
    assert!(reading.search_children[&group].highlights.is_none());
}
