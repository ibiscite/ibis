//! Through the actual engine job API and the real child executable.
use super::fixtures::*;
use ibis_engine::{Cancellation, Engine, preview::*, request::ItemSelector};
use std::path::PathBuf;

fn finish(session: &mut PreviewSession, job: PreviewJob) -> Result<PreviewResult, PreviewError> {
    session.finish(job)?.result
}

fn tile(session: &mut PreviewSession, view: PreviewView, generation: u64) -> TileLease {
    let tile = Tile {
        page: 2,
        scale: 1000,
        clip: Some(PixelRect {
            x: 75,
            y: 160,
            width: 60,
            height: 40,
        }),
    };
    let job = session
        .start(view, generation, PreviewWork::Tile { tile, prefetch: false })
        .unwrap();
    let PreviewResult::Tile(lease) = finish(session, job).unwrap() else {
        panic!()
    };
    lease
}

#[test]
fn session_shares_a_revision_until_last_close_and_disconnect() {
    let root = ibis_engine::test_support::scratch().unwrap();
    library(root.path());
    let file = root.path().join("survey.pdf");
    let engine = Engine::new().unwrap().without_file_watches();
    engine
        .open_file_id(&root.path().join("tides.bib"), &Cancellation::default())
        .unwrap();
    let pool = PreviewPool::new(PathBuf::from(env!("CARGO_BIN_EXE_ibis"))).unwrap();
    let mut peek = pool.session(&engine);
    let mut window = pool.session(&Engine::new().unwrap());
    let a = peek.view().unwrap();
    let b = window.view().unwrap();
    let item = |attachment| {
        PreviewWork::Open(PreviewTarget::Item {
            item: ItemSelector::Key("tides".into()),
            attachment,
        })
    };
    let standalone = || PreviewWork::Open(PreviewTarget::File(file.clone()));
    let pa = peek.start(a, 1, item(None)).unwrap();
    let pb = window
        .start(
            b,
            1,
            PreviewWork::OpenConfigured {
                target: PreviewTarget::File(file.clone()),
                printed: Some("A-3".into()),
                quote: Some("Turning east".into()),
                passage: None,
                library: None,
                profile: None,
            },
        )
        .unwrap();
    if !ibis_engine::test_support::has_pdfium() {
        for result in [finish(&mut peek, pa), finish(&mut window, pb)] {
            assert_eq!(result.err(), Some(PreviewError::Renderer(RenderError::Unavailable)));
        }
        return;
    }
    let PreviewResult::Opened(first) = finish(&mut peek, pa).unwrap() else {
        panic!()
    };
    let PreviewResult::Opened(detached) = finish(&mut window, pb).unwrap() else {
        panic!()
    };
    let hit = detached.hit.as_ref().unwrap();
    assert_eq!(detached.at, Some(5));
    assert_eq!(hit.place.page, 5);
    assert_eq!(hit.snippet, "Turning east");
    // The top of the page, as the words stand less than an inch below it.
    assert_eq!(hit.place.y, 0);
    assert!(hit.rects[0].top.abs_diff(60_000) < 2_000);
    assert_eq!(first.revision, detached.revision);
    assert_ne!(first.source.identity, detached.source.identity);
    assert!(first.source.reference.is_some() && detached.source.reference.is_none());
    assert_eq!(first.pages, 5);
    assert_eq!(first.first.as_ref().unwrap().label.as_deref(), Some("i"));
    assert!(peek.document(a, 1).unwrap().source.reference.is_some());
    assert!(window.document(b, 1).unwrap().source.reference.is_none());
    assert_eq!(peek.document(b, 1).err(), Some(PreviewError::Stale));
    assert_eq!(first.source.attachments.len(), 2);
    let lease = tile(&mut peek, a, 1);
    let path = lease.path().to_owned();
    assert_eq!(std::fs::read(&path).unwrap().len(), 60 * 40 * 4);
    assert_eq!(tile(&mut window, b, 1).path(), path);
    drop(lease);
    let switch = peek
        .start(a, 2, item(Some(first.source.attachments[1].id.clone())))
        .unwrap();
    let PreviewResult::Opened(appendix) = finish(&mut peek, switch).unwrap() else {
        panic!()
    };
    assert_eq!(appendix.pages, 2);
    assert_eq!(peek.document(a, 1).err(), Some(PreviewError::Stale));
    assert_eq!(
        peek.document(a, 2).unwrap().source.selected.as_ref(),
        Some(&first.source.attachments[1].id)
    );
    assert_eq!(peek.start(a, 1, PreviewWork::Text(1)).err(), Some(PreviewError::Stale));
    assert!(peek.close(a));
    assert!(path.exists());
    std::fs::write(&file, duplicate()).unwrap();
    let old = window.start(b, 1, PreviewWork::Text(2)).unwrap();
    let PreviewResult::Text(text) = finish(&mut window, old).unwrap() else {
        panic!()
    };
    assert!(text.text.contains("Coral"));
    let print = window.start(b, 1, PreviewWork::Print(None)).unwrap();
    let PreviewResult::Print(staged) = finish(&mut window, print).unwrap() else {
        panic!("expected the open revision for Print");
    };
    let staged_bytes = std::fs::read(&staged).unwrap();
    assert_eq!(staged_bytes, paper());
    let staged_pdf = lopdf::Document::load_mem(&staged_bytes).unwrap();
    assert_eq!(staged_pdf.get_pages().len(), 5);
    let rotated = staged_pdf.get_dictionary(staged_pdf.get_pages()[&5]).unwrap();
    assert_eq!(rotated.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    let staged_path = staged.to_path_buf();
    drop(staged);
    assert!(!staged_path.exists());
    let range = window.start(b, 1, PreviewWork::Print(Some(vec![2, 5]))).unwrap();
    let PreviewResult::Print(range) = finish(&mut window, range).unwrap() else {
        panic!("expected physical pages 2 and 5");
    };
    let range_pdf = lopdf::Document::load(&range).unwrap();
    let pages = range_pdf.get_pages();
    assert_eq!(pages.len(), 2);
    assert!(range_pdf.extract_text(&[1]).unwrap().contains("Left tide"));
    assert!(range_pdf.extract_text(&[2]).unwrap().contains("Turning east"));
    let rotated = range_pdf.get_dictionary(pages[&2]).unwrap();
    assert_eq!(rotated.get(b"Rotate").unwrap().as_i64().unwrap(), 90);
    let reopen = window.start(b, 2, standalone()).unwrap();
    let PreviewResult::Opened(next) = finish(&mut window, reopen).unwrap() else {
        panic!()
    };
    assert_eq!(next.source.identity, detached.source.identity);
    assert_ne!(next.revision, detached.revision);
    assert!(!path.exists());
    let lease = tile(&mut window, b, 2);
    let path = lease.path().to_owned();
    drop(lease);
    drop(window);
    assert!(!path.exists());
}

#[test]
fn reader_link_reads_identifiers_from_the_frozen_pdf() {
    let bytes = ibis_sources::pdf::invented::invented_pdf_with_details(
        &["Invented winds"],
        &[("Title", "The Red Kite"), ("doi", "10.5555/Kite")],
        None,
    );
    let reader = ibis_sources::pdf::PdfReader::new(env!("CARGO_BIN_EXE_ibis").into());
    let details = reader.snapshot_details(bytes.into(), &|| false).unwrap();
    assert_eq!(details.title.as_deref(), Some("The Red Kite"));
    assert_eq!(details.doi.as_deref(), Some("10.5555/kite"));
}

#[test]
fn a_pdf_opens_at_the_words_a_search_found_in_it() {
    use ibis_core::contract::LibraryObject;
    use ibis_core::search::{SearchContent, SnapshotIndex};
    use ibis_sources::pdf::invented::invented_pdf;

    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let root = ibis_engine::test_support::scratch().unwrap();
    let pages: Vec<String> = (1..=400)
        .map(|n| {
            let heading = format!("Coastal notes {n}\n");
            let filler = "The ridges of sand move with every tide and\nthe wind that follows it.\n".repeat(20);
            let found = match n {
                12 => "shallow water. Then the ridges",
                200 => "Sand rose by 3.4 cm in a week, 8 percent more",
                310 => "Here the shal-\nlow ridges form in winter",
                _ => "",
            };
            heading + &filler + found
        })
        .collect();
    let pages: Vec<&str> = pages.iter().map(String::as_str).collect();
    std::fs::write(
        root.path().join("coast.pdf"),
        invented_pdf(&pages, Some(&[(0, Some("D"), "", 101)])),
    )
    .unwrap();
    std::fs::write(
        root.path().join("extra.pdf"),
        invented_pdf(&["Repeated gull sentence.", "Repeated gull sentence."], None),
    )
    .unwrap();
    let bib = root.path().join("coast.bib");
    std::fs::write(
        &bib,
        "@book{coast,title={Coast},author={Vale, Ada},file={:coast.pdf:PDF;:extra.pdf:PDF}}",
    )
    .unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&bib, &Cancellation::default()).unwrap();
    let snapshot = engine.snapshot().unwrap();
    let record = |object: &LibraryObject| matches!(object, LibraryObject::Record(_)).then(|| object.id().clone());
    let item = snapshot
        .objects()
        .iter()
        .find_map(|found| record(&found.object))
        .unwrap();
    let mut content = SearchContent::default();
    content.add_attachment(
        item.clone(),
        "shallow water ridges harbor sand rose by 3 4 cm in a week 8 percent more",
    );
    content.add_page(item.clone(), 310, "Here the shallow ridges form in winter");
    let index = SnapshotIndex::new(snapshot);
    let query =
        ibis_core::search::PassageQuery::new("Shallow ridges appeared here during the colder winters", false).unwrap();
    let passages = index
        .closest_passages(&query, &content, Default::default(), Default::default(), &|| false)
        .unwrap();
    let sentence = &passages[0].sentence;
    assert_eq!(sentence, "Here the shallow ridges form in winter");
    let pool = PreviewPool::new(PathBuf::from(env!("CARGO_BIN_EXE_ibis"))).unwrap();
    let mut session = pool.session(&engine);
    let mut generation = 0;
    let view = session.view().unwrap();
    let mut open_passage = |passage: ibis_core::search::Passage, printed: Option<&str>| {
        generation += 1;
        let work = PreviewWork::OpenConfigured {
            target: PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: passage.source.as_ref().map(|(id, _)| id.clone()),
            },
            printed: printed.map(String::from),
            quote: None,
            passage: Some(passage),
            library: None,
            profile: None,
        };
        let job = session.start(view, generation, work).unwrap();
        let PreviewResult::Opened(opened) = finish(&mut session, job).unwrap() else {
            panic!()
        };
        opened
    };
    let closest = open_passage(ibis_core::search::Passage::sentence(sentence).unwrap(), None);
    let marked = closest.hit.as_ref().unwrap();
    assert_eq!(marked.place.page, 310);
    assert!(!marked.rects.is_empty());
    let identity = closest
        .source
        .attachments
        .iter()
        .find(|a| a.id != closest.source.identity)
        .unwrap()
        .id
        .clone();
    let mut repeated = ibis_core::search::Passage::sentence("Repeated gull sentence.").unwrap();
    repeated.source = Some((identity.clone(), Some(2)));
    let chosen = open_passage(repeated.clone(), None);
    assert_eq!(chosen.hit.as_ref().unwrap().place.page, 2);
    repeated.source = Some((identity, Some(99)));
    assert_eq!(open_passage(repeated, None).hit.as_ref().unwrap().place.page, 1);
    let mut open = |words: &str, printed: Option<&str>| {
        open_passage(index.passage(words, &item, &content, &|| false).unwrap(), printed)
    };
    let opened = open("vale shallow ridges", None);
    let hit = opened.hit.clone().unwrap();
    assert_eq!(opened.sought, Some(Sought { pages: 1, whole: true }));
    assert_eq!(hit.place.page, 310);
    assert_eq!((hit.rects.len(), hit.place.y), (2, hit.rects[0].top - 72_000));
    // One letter and a number, as in a copied sentence.
    let opened = open("rose by 3.4 cm in a week, 8 percent", None);
    assert_eq!(opened.hit.as_ref().unwrap().place.page, 200);
    // Words the index knows, but no page has.
    let opened = open("harbor", None);
    assert_eq!((opened.sought.unwrap().pages, opened.hit.is_none()), (0, true));
    // Many pages answer equally well, and the first is shown.
    let opened = open("ridges", None);
    assert_eq!(opened.sought.unwrap().pages, 400);
    assert_eq!(opened.hit.as_ref().unwrap().place.page, 1);
    // The page already cited stays when it has the words, and only then.
    let opened = open("ridges", Some("105"));
    assert_eq!(opened.sought, Some(Sought { pages: 1, whole: true }));
    assert_eq!(opened.hit.as_ref().unwrap().place.page, 5);
    let opened = open("vale shallow ridges", Some("105"));
    assert_eq!(opened.hit.as_ref().unwrap().place.page, 310);
    let opened = open("harbor", Some("105"));
    assert_eq!((opened.at, opened.sought.unwrap().pages), (Some(5), 0));
}

#[cfg(unix)]
#[test]
fn a_drag_waits_for_recognition_on_the_whole_page_between_its_ends() {
    use std::os::unix::fs::PermissionsExt;
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    for (middle, labelled) in [("", true), ("12", true), ("12", false)] {
        let root = ibis_engine::test_support::scratch().unwrap();
        let file = root.path().join("scan.pdf");
        std::fs::write(
            &file,
            ibis_sources::pdf::invented::invented_pdf(
                &["The tide", middle, "at dawn."],
                labelled.then_some(&[(0, Some("D"), "", 11)]),
            ),
        )
        .unwrap();
        let helper = root.path().join("read");
        std::fs::write(
            &helper,
            r#"#!/bin/sh
cat >/dev/null
test "$1" = 2 || exit 1
printf '%s' '{"read":{"pages":1,"labels":null,"text":["will turn"]}}'
"#,
        )
        .unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        let program = PathBuf::from(env!("CARGO_BIN_EXE_ibis"));
        let reader =
            ibis_sources::pdf::PdfReader::new(program.clone()).with_index(root.path().join("index"), Some(helper));
        let engine = Engine::new().unwrap().with_pdf_reader(reader);
        let pool = PreviewPool::new(program).unwrap();
        let mut session = pool.session(&engine);
        let view = session.view().unwrap();
        let open = session
            .start(view, 1, PreviewWork::Open(PreviewTarget::File(file)))
            .unwrap();
        finish(&mut session, open).unwrap();
        let inspect = session
            .start(
                view,
                1,
                PreviewWork::Inspect {
                    start: 1,
                    end: 3,
                    text: true,
                    recognize_inside: true,
                },
            )
            .unwrap();
        let PreviewResult::Inspected(pages) = finish(&mut session, inspect).unwrap() else {
            panic!()
        };
        assert_eq!(pages[1].1.as_ref().unwrap().text, "will turn");
    }
}

#[cfg(unix)]
#[test]
#[allow(
    clippy::disallowed_methods,
    reason = "Poll only the invented recognizer's pid and exit."
)]
fn pdf_scan_reading_leaves_drawing_free_and_close_stops_the_child() {
    use nix::sys::signal::kill;
    use nix::unistd::Pid;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };

    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let root = ibis_engine::test_support::scratch().unwrap();
    let file = root.path().join("scan.pdf");
    fs::write(&file, ibis_sources::pdf::invented::invented_pdf(&["", "Harbour"], None)).unwrap();
    let helper = root.path().join("read");
    fs::write(
        &helper,
        "#!/bin/sh\ncat >/dev/null\necho $$ > \"$0.pid\"\nexec sleep 120\n",
    )
    .unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let program = PathBuf::from(env!("CARGO_BIN_EXE_ibis"));
    let reader = ibis_sources::pdf::PdfReader::new(program.clone()).with_index(root.path().join("index"), Some(helper));
    let engine = Engine::new().unwrap().with_pdf_reader(reader);
    let pool = PreviewPool::new(program).unwrap();
    let mut session = pool.session(&engine);
    let open = |session: &mut PreviewSession| {
        let view = session.view().unwrap();
        let job = session
            .start(view, 1, PreviewWork::Open(PreviewTarget::File(file.clone())))
            .unwrap();
        finish(session, job).unwrap();
        view
    };
    let view = open(&mut session);
    let read = session.start(view, 1, PreviewWork::ReadPage(1)).unwrap();
    let start = Instant::now();
    let pid = loop {
        if let Some(pid) = fs::read_to_string(root.path().join("read.pid"))
            .ok()
            .and_then(|s| s.trim().parse().ok())
        {
            break Pid::from_raw(pid);
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    };
    // A second window must not occupy the last worker with another recognition.
    let other = open(&mut session);
    let queued = session.start(other, 1, PreviewWork::ReadPage(1)).unwrap();
    let page = session.start(view, 1, PreviewWork::Page(2)).unwrap();
    assert!(matches!(finish(&mut session, page), Ok(PreviewResult::Page(_))));
    drop(tile(&mut session, view, 1));
    let find = session
        .start(
            view,
            1,
            PreviewWork::Inspect {
                start: 2,
                end: 2,
                text: true,
                recognize_inside: false,
            },
        )
        .unwrap();
    assert!(matches!(finish(&mut session, find), Ok(PreviewResult::Inspected(_))));
    assert!(kill(pid, None).is_ok());
    assert!(session.cancel(queued));
    let text = session.start(other, 1, PreviewWork::ReadPage(2)).unwrap();
    assert!(
        matches!(finish(&mut session, text), Ok(PreviewResult::Reading(_, Some(words), _)) if words.text.contains("Harbour"))
    );
    session.close(view);
    assert!(matches!(finish(&mut session, read), Err(PreviewError::Stale)));
    let start = Instant::now();
    while kill(pid, None).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn mcp_search_reuses_a_warm_index_and_checks_each_contributing_pdf() {
    use ibis_sources::pdf::{PdfReader, invented::invented_pdf};
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let root = ibis_engine::test_support::scratch().unwrap();
    let bib = root.path().join("birds.bib");
    std::fs::write(
        root.path().join("birds.pdf"),
        invented_pdf(&["Invented eider migration."], None),
    )
    .unwrap();
    let supplement = root.path().join("extra.pdf");
    std::fs::write(&supplement, invented_pdf(&["Coastal roosts in spring."], None)).unwrap();
    std::fs::write(
        &bib,
        "@book{birds,title={Invented atlas},file={:birds.pdf:PDF;:extra.pdf:PDF}}",
    )
    .unwrap();
    let reader = PdfReader::new(PathBuf::from(env!("CARGO_BIN_EXE_ibis"))).with_index(root.path().join("index"), None);
    let engine = Engine::new().unwrap().without_file_watches().with_pdf_reader(reader);
    let cancel = Cancellation::default();
    engine.open_file_id(&bib, &cancel).unwrap();
    let allowed = std::collections::BTreeSet::from([engine.libraries().unwrap().libraries[0].id.clone()]);
    let request = serde_json::from_value(serde_json::json!({"query":"eider migration"})).unwrap();
    let found = engine.search_for_mcp(&request, &allowed, &cancel).unwrap();
    assert_eq!(found.hits.len(), 1);
    assert!(found.unread.is_empty());
    let warm = |query: &str| {
        let request = serde_json::from_value(serde_json::json!({"query":query})).unwrap();
        let reply = engine.search_for_mcp(&request, &allowed, &cancel).unwrap();
        assert_eq!(reply.text_generation, found.text_generation, "{query}");
        reply
    };
    assert_eq!(warm("eider roosts").hits[0].attachments.len(), 2);
    assert_eq!(warm("coastal roosts quartz").closest_passages.len(), 1);

    assert!(warm("eider -roosts").hits.is_empty());
    std::fs::remove_file(&supplement).unwrap();
    assert_eq!(warm("eider -roosts").hits.len(), 1);
    assert_eq!(warm("eider migration").hits.len(), 1);
    assert!(warm("eider roosts").hits.iter().all(|h| h.attachments.len() <= 1));
    assert!(warm("coastal roosts quartz").closest_passages.is_empty());
    assert_eq!(warm("Invented atlas").hits.len(), 1);
    std::fs::write(&bib, "@book{birds,title={Invented atlas}}").unwrap();
    assert!(warm("eider migration").hits.is_empty());
    assert_eq!(warm("Invented atlas").hits.len(), 1);
}
