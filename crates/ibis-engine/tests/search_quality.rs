//! Run with --release -- --nocapture to report ranking and keystroke latency.
#![allow(clippy::unwrap_used)]

use crate::support::zotero;

use ibis_core::{contract::*, destination::AppId, search::MatchField};
use ibis_engine::{Cancellation, Engine, request::SearchRequest};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Fixture {
    records: Vec<FixtureRecord>,
    collections: Vec<(String, Vec<String>)>,
    tags: Vec<(String, Vec<String>)>,
    notes: Vec<(String, String)>,
    attachments: Vec<(String, String)>,
    background: Background,
    queries: Vec<Vec<String>>,
}

#[derive(Deserialize)]
struct FixtureRecord(String, String, String, Value, Map<String, Value>);

#[derive(Deserialize)]
struct Background {
    topics: Vec<String>,
    subjects: Vec<String>,
    families: Vec<String>,
    kinds: Vec<String>,
}

fn id(key: &str) -> ItemRef {
    ItemRef {
        library: LibraryId::new("invented-search").unwrap(),
        key: key.into(),
    }
}

fn record(key: &str, kind: &str, title: &str, date: Value, mut fields: Map<String, Value>) -> LibraryObject {
    let parts = date
        .as_str()
        .map(|date| {
            date.split('-')
                .map(|part| part.parse::<i32>().unwrap())
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![date.as_i64().unwrap() as i32]);
    fields.insert("issued".into(), json!({"date-parts":[parts]}));
    fields.insert("title".into(), json!(title));
    fields.insert("type".into(), json!(kind));
    let added_at = fields
        .remove("added")
        .and_then(|value| value.as_str().map(str::to_owned));
    let identifiers = fields
        .remove("eprint")
        .and_then(|value| value.as_str().map(str::to_owned))
        .map(|value| ibis_core::identifier::Identifier::new("arxiv", value));
    LibraryObject::Record(Record {
        id: id(key),
        csl: fields.into_iter().collect(),
        added_at,
        identifiers: identifiers.into_iter().collect(),
        citation_keys: vec![CitationKey {
            value: key.into(),
            source: CitationKeySource::CslJsonCitationKey,
        }],
        aliases: vec![],
        warnings: vec![],
    })
}

impl Fixture {
    fn library(&self, size: usize) -> Engine {
        let mut objects: Vec<_> = self
            .records
            .iter()
            .map(|FixtureRecord(key, kind, title, date, fields)| record(key, kind, title, date.clone(), fields.clone()))
            .collect();
        let background = &self.background;
        let subject_count = background.subjects.len();
        let topic_count = background.topics.len();
        for i in 0..size - self.records.len() {
            let subject = &background.subjects[i % subject_count];
            let topic = &background.topics[i / subject_count % topic_count];
            let family = &background.families[(i * 7 + i / subject_count) % background.families.len()];
            let kind = &background.kinds[i % background.kinds.len()];
            let fields = json!({
                "author": [{"family": family, "given": "Avery"}],
                "abstract": format!("An invented {subject} of {topic} for a longitudinal comparison of samples and instruments."),
                "container-title": "Proceedings of the Synthetic Soundings Society",
                "publisher": "Amber Jetty Press",
                "DOI": format!("10.1000/invented-{i}")
            });
            let edition = if i >= subject_count * topic_count {
                format!(" {i}")
            } else {
                String::new()
            };
            objects.push(record(
                &format!("census-{i:05}"),
                kind,
                &format!("{topic} {subject}{edition}"),
                json!(1950 + i % 75),
                fields.as_object().unwrap().clone(),
            ));
        }
        objects.extend(self.collections.iter().enumerate().map(|(i, (name, ids))| {
            LibraryObject::Collection(Collection {
                id: id(&format!("collection:{i}")),
                name: name.clone(),
                parent: None,
                items: ids.iter().map(|key| id(key)).collect(),
            })
        }));
        objects.extend(self.tags.iter().enumerate().map(|(i, (name, ids))| {
            LibraryObject::Tag(Tag {
                id: id(&format!("tag:{i}")),
                name: name.clone(),
                items: ids.iter().map(|key| id(key)).collect(),
            })
        }));
        objects.extend(self.notes.iter().enumerate().map(|(i, (key, text))| {
            LibraryObject::Note(Note {
                id: id(&format!("note:{i}")),
                parent: Some(id(key)),
                text: text.clone(),
            })
        }));
        Engine::from_snapshot(Arc::new(Snapshot::new(objects).unwrap()))
    }
}

fn request(query: &str, limit: usize) -> SearchRequest {
    SearchRequest {
        display: None,
        context: None,
        query: query.into(),
        limit,
        libraries: None,
        collection: None,
        tag: None,
        interpret_locator: true,
    }
}

fn search(engine: &Engine, query: &str, limit: usize) -> ibis_engine::SearchResult {
    engine.search(&request(query, limit), &Cancellation::default()).unwrap()
}

#[test]
fn search_quality() {
    let fixture: Fixture = serde_json::from_str(include_str!("../../../fixtures/search-quality.json")).unwrap();
    let engine = fixture.library(300);
    let (mut first, mut three, mut sets, mut cases_with_sets) = (0, 0, 0, 0);
    for case in &fixture.queries {
        let [query, expected, rest @ ..] = case.as_slice() else {
            unreachable!()
        };
        let reply = search(&engine, query, 3);
        let keys: Vec<_> = reply.hits.iter().map(|hit| hit.item.object.id().key.as_str()).collect();
        first += usize::from(keys.first() == Some(&expected.as_str()));
        three += usize::from(keys.contains(&expected.as_str()));
        if keys.first() != Some(&expected.as_str()) {
            println!("{query:?} expected {expected}, found {keys:?}");
        }
        if !rest.is_empty() {
            let wanted = rest.iter().map(String::as_str).collect::<BTreeSet<_>>();
            sets += usize::from(keys.iter().copied().collect::<BTreeSet<_>>() == wanted);
            cases_with_sets += 1;
        }
    }
    let total = fixture.queries.len();
    println!("Top 1 {first}/{total}, top 3 {three}/{total}, top-three sets {sets}/{cases_with_sets}");
    assert!(first * 100 >= total * 95);
    assert_eq!(three, total);
    assert_eq!(sets, cases_with_sets);

    // Search through a real source, including private text arriving after the
    // reference search is usable. An agent needs a grant for attachment text.
    let zotero = zotero::Server::new();
    zotero.attachment.lock().unwrap()["data"]["linkMode"] = json!("linked_file");
    for (_, text) in &fixture.attachments {
        zotero.fulltext.lock().unwrap()["content"] = json!(text);
    }
    zotero.pause_children.store(true, Ordering::Release);
    let client = Engine::with_zotero_port(zotero.port).unwrap();
    let cancel = Cancellation::default();
    client
        .dispatch(
            ibis_engine::Method::Libraries,
            &json!({"action":"open-zotero"}),
            &cancel,
        )
        .unwrap();
    zotero.wait_for_payload();
    let calls = zotero.requests.lock().unwrap().len();
    assert_eq!(search(&client, "invented atlas", 3).hits.len(), 1);
    assert!(search(&client, "invented atlas has:pdf", 3).hits.is_empty());
    assert!(search(&client, "invented atlas -has:pdf", 3).hits.is_empty());
    assert_eq!(zotero.requests.lock().unwrap().len(), calls, "typing called Zotero");
    zotero.pause_children.store(false, Ordering::Release);
    let deadline = Instant::now() + Duration::from_secs(4);
    while search(&client, "invented atlas has:pdf", 3).hits.is_empty() {
        assert!(Instant::now() < deadline, "published holdings didn’t become searchable");
        std::thread::sleep(Duration::from_millis(10));
    }
    let attachment = request("amphibolite wheelhouse", 3);
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        let matches = client.search(&attachment, &cancel).unwrap();
        if let Some(hit) = matches.hits.first() {
            assert_eq!(hit.matched, [MatchField::Attachment]);
            break;
        }
        assert!(
            Instant::now() < deadline,
            "published attachment didn’t become searchable"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(search(&client, "invented atlas has:pdf", 3).hits.len(), 1);
    assert!(search(&client, "invented atlas -has:pdf", 3).hits.is_empty());
    let note = request("onyx stylus", 3);
    assert_eq!(
        client.search(&note, &cancel).unwrap().hits[0].matched,
        [MatchField::Note]
    );
    let muted = BTreeSet::new();
    assert!(
        client
            .search_for_agent(&attachment, &muted, &cancel)
            .unwrap()
            .hits
            .is_empty()
    );
    assert!(client.search_for_agent(&note, &muted, &cancel).unwrap().hits.is_empty());
    let library = client.libraries().unwrap().libraries[0].id.clone();
    assert_eq!(
        client
            .search_for_agent(&attachment, &BTreeSet::from([library]), &cancel)
            .unwrap()
            .hits
            .len(),
        1
    );

    let bibdesk = Engine::new().unwrap().without_file_watches();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/matrix/bibdesk.bib");
    bibdesk
        .dispatch(
            ibis_engine::Method::Libraries,
            &json!({"action":"open-file", "path":path}),
            &cancel,
        )
        .unwrap();
    let hits = search(&bibdesk, "invented group", 6).hits;
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().all(|hit| hit.matched.contains(&MatchField::Collection)));
    assert_eq!(search(&bibdesk, r#"in:"Invented Group""#, 6).hits.len(), 2);

    check_learning(&fixture);
}

fn check_learning(fixture: &Fixture) {
    use ibis_core::{
        contract::{
            picker::{PickerFormatScope, PickerIntent, PickerLibrary, PickerLibraryCondition, PickerSectionKind},
            settings::{Preference, PreferenceValue, SettingsChangeRequest},
        },
        destination::{FormatFrom, FormatKind},
    };
    use ibis_engine::{
        picker::{PickerOpening, PickerSession},
        settings::{Owner, native::change_settings},
        test_support::cited_in,
    };
    let profile = tempfile::tempdir().unwrap();
    let path = profile.path().join("settings.json");
    let engine = fixture.library(300).with_online_settings(path.clone());
    let app = |name: &str| AppId {
        system: ibis_engine::SYSTEM,
        id: name.into(),
    };
    let first = app("example.writing");
    let second = app("example.notes");
    for _ in 0..2 {
        cited_in(&path, &first, &[id("old")]).unwrap();
    }
    cited_in(&path, &second, &[id("undated")]).unwrap();
    let query = "garnet compass";
    assert_eq!(search(&engine, query, 3).hits[0].item.object.id(), &id("old"));
    let mut contextual = request(query, 3);
    contextual.context = Some(ibis_engine::request::SearchContext {
        app: Some(second),
        cited: vec![],
    });
    let cancel = Cancellation::default();
    assert_eq!(
        engine.search(&contextual, &cancel).unwrap().hits[0].item.object.id(),
        &id("undated")
    );
    contextual
        .context
        .as_mut()
        .unwrap()
        .cited
        .push(id("fresh").opaque_reference());
    assert_eq!(
        engine.search(&contextual, &cancel).unwrap().hits[0].item.object.id(),
        &id("fresh")
    );

    let saved = std::fs::read_to_string(path.with_file_name("recents.json")).unwrap();
    assert!(!saved.contains("garnet") && !saved.contains("example.notes"));
    let owner = Owner::open(path.clone());
    let clear = SettingsChangeRequest::ClearSearchHistory {};
    let set = |on| SettingsChangeRequest::Set {
        key: Preference::LearnSearch,
        value: PreferenceValue::Switch(on),
    };
    change_settings(clear, &owner, None, |_, _| unreachable!()).unwrap();
    assert_eq!(search(&engine, query, 3).hits[0].item.object.id(), &id("fresh"));
    change_settings(set(false), &owner, None, |_, _| unreachable!()).unwrap();
    cited_in(&path, &first, &[id("old")]).unwrap();
    change_settings(set(true), &owner, None, |_, _| unreachable!()).unwrap();
    assert_eq!(search(&engine, query, 3).hits[0].item.object.id(), &id("fresh"));

    for _ in 0..2 {
        cited_in(&path, &first, &[id("old")]).unwrap();
    }
    cited_in(&path, &first, &[id("rnn"), id("undated")]).unwrap();
    let mut opening = PickerOpening::default();
    opening.library = Some(PickerLibrary {
        name: "Invented library".into(),
        kind: LibraryKind::File,
        condition: PickerLibraryCondition::Ready,
        file: None,
    });
    let scope = PickerFormatScope {
        format: Some("pandoc".into()),
        from: FormatFrom::Yours,
        kind: FormatKind::Keys,
        usual_format: Some("pandoc".into()),
        usual_suggested: false,
        remembers_for: None,
        remembered_for: None,
        project: None,
        requires_bibliography: false,
    };
    let mut picker = PickerSession::default();
    picker.open(&engine, opening, scope, vec![], Language::English, None);
    let type_query = |picker: &mut PickerSession, query: &str| {
        picker
            .act(&engine, PickerIntent::Type { query: query.into() })
            .unwrap()
            .screen
            .sections
            .into_iter()
            .find(|section| section.kind == PickerSectionKind::Best)
            .unwrap()
            .rows
            .remove(0)
            .id
    };
    assert_eq!(type_query(&mut picker, query), id("old"));
    assert_eq!(type_query(&mut picker, "recurrent neural networks"), id("rnn"));
    picker
        .act(
            &engine,
            PickerIntent::Add {
                shown: None,
                details: None,
            },
        )
        .unwrap();
    assert_eq!(type_query(&mut picker, query), id("undated"));
}

#[test]
#[ignore = "keystroke benchmark for the release build"]
fn search_keystrokes() {
    let fixture: Fixture = serde_json::from_str(include_str!("../../../fixtures/search-quality.json")).unwrap();
    let start = Instant::now();
    let engine = fixture.library(20_000);
    let build = start.elapsed();
    let mut elapsed = Vec::new();
    for _ in 0..4 {
        for query in [
            "avery",
            "proceedings",
            "coastal cobbles",
            "wind lattice 1999",
            "smtih 2019",
            "transcontnientl",
            "coastal studies gauge",
            "衝海",
            "synthteic",
            "weather copper signals",
            "2015-2020",
            "1990s",
            "10.1000/invented-17232",
            "muller glass",
            "pulsed beam",
        ] {
            for (start, ch) in query.char_indices() {
                let prefix = &query[..start + ch.len_utf8()];
                let start = Instant::now();
                std::hint::black_box(search(&engine, prefix, 50));
                elapsed.push(start.elapsed().as_secs_f64() * 1000.0);
            }
        }
    }
    elapsed.sort_by(f64::total_cmp);
    let p50 = elapsed[elapsed.len() / 2];
    let p95 = elapsed[elapsed.len() * 95 / 100];
    println!(
        "20,000 records, {} keystrokes, p50 {p50:.2} ms, p95 {p95:.2} ms, max {:.2} ms, build {:.0} ms",
        elapsed.len(),
        elapsed.last().unwrap(),
        build.as_secs_f64() * 1000.0
    );
}
