use super::*;
use serde_json::json;

#[test]
fn attachment_consent_is_bound_to_the_complete_profile_library_identity() {
    use ibis_sources::zotero_source::{Library, ZoteroSource};
    let library = |profile: &[u8]| {
        ZoteroSource::new(&[Library::User])
            .unwrap()
            .on_profile(profile)
            .id_of(Library::User)
            .unwrap()
    };
    let first_library = library(b"invented-profile-a");
    let other_library = library(b"invented-profile-b");
    assert_ne!(first_library, other_library);
    let engine = Engine::new().unwrap();
    let empty = Snapshot::new(vec![]).unwrap();
    for id in [&first_library, &other_library] {
        let mut info = LibraryInfo::clean(
            id.clone(),
            LibraryKind::Zotero,
            &[SourceCapability::AttachmentText],
            empty.fingerprints().full.clone(),
        );
        info.zotero = Some(ZoteroLibrary::User);
        engine.shared.install(info, &empty, None).unwrap();
    }
    let mut settings = crate::settings::Settings::default();
    settings.device.attachment_text = vec![first_library.clone()];
    assert!(engine.attachment_text_allowed(&settings, None, &first_library).unwrap());
    assert!(!engine.attachment_text_allowed(&settings, None, &other_library).unwrap());
    settings.device.pause_ai = true;
    assert!(!engine.attachment_text_allowed(&settings, None, &first_library).unwrap());
    settings.device.pause_ai = false;
    settings
        .device
        .ai_grants
        .entry("cursor".into())
        .or_default()
        .disconnected = true;
    assert!(
        !engine
            .attachment_text_allowed(&settings, Some("cursor"), &first_library)
            .unwrap()
    );
    assert!(
        engine
            .attachment_text_allowed(&settings, Some("codex"), &first_library)
            .unwrap()
    );
}

fn attachment_snapshot(title: &str, media_type: &str, content: &[u8]) -> Snapshot {
    let id = ItemRef {
        library: LibraryId::digest(b"invented-reading"),
        key: "atlas".into(),
    };
    Snapshot::new(vec![
        LibraryObject::Record(Record {
            id: id.clone(),
            added_at: None,
            csl: serde_json::from_value(json!({"type":"book","title":"Invented atlas"})).unwrap(),
            citation_keys: vec![CitationKey {
                value: "atlas".into(),
                source: CitationKeySource::Bibtex,
            }],
            aliases: vec![],
            warnings: vec![],
            identifiers: vec![],
        }),
        LibraryObject::Attachment(Attachment {
            id: ItemRef {
                library: id.library.clone(),
                key: "PDFA0001".into(),
            },
            parent: Some(id),
            title: title.into(),
            media_type: media_type.into(),
            availability: Availability::OnDisk,
            content_hash: Some(Fingerprint::of_bytes(content)),
        }),
    ])
    .unwrap()
}

#[test]
fn a_cited_page_opens_the_selected_zotero_pdf() {
    let snapshot = attachment_snapshot("Invented atlas", "application/pdf", b"invented");
    let library = LibraryId::digest(b"invented-reading");
    let mut info = LibraryInfo::clean(
        library.clone(),
        LibraryKind::Snapshot,
        &[],
        snapshot.fingerprints().full.clone(),
    );
    info.zotero = Some(ZoteroLibrary::User);
    let engine = Engine::new().unwrap();
    engine.shared.install(info, &snapshot, None).unwrap();
    let request = serde_json::from_value(json!({
        "item": {"by":"id", "value":{"library":library,"key":"atlas"}},
        "target": {"kind":"printed", "printed":"23"}
    }))
    .unwrap();
    let link = engine.zotero_link(&request, &Cancellation::default()).unwrap();
    assert_eq!(link.value.uri, "zotero://open-pdf/library/items/PDFA0001?page=23");
}

#[test]
fn attachment_outline_omits_private_titles_and_malformed_media_types() {
    for private in [
        "file:///synthetic/private/letter.pdf",
        "/synthetic/private/letter.pdf",
        r"C:\synthetic\private\letter.pdf",
        "file&#58;///synthetic/private/letter.pdf",
        "<span class=\"nocase\" title=\"/synthetic/private/letter.pdf\">Invented</span>",
    ] {
        let engine = Engine::from_snapshot(Arc::new(attachment_snapshot(private, private, b"invented")));
        let outline = serde_json::to_value(outline(&engine, "atlas").unwrap()).unwrap();
        assert!(outline["attachments"][0].get("title").is_none(), "{outline}");
        assert!(outline["attachments"][0].get("media_type").is_none(), "{outline}");
    }
}

fn paged(pages: &[&str]) -> DocumentText {
    let pages: Vec<String> = pages.iter().map(|page| (*page).to_owned()).collect();
    let count = u32::try_from(pages.len()).ok();
    DocumentText {
        revision: Fingerprint::of_bytes(b"invented paged text"),
        body: Body::Pages(pages),
        indexed_pages: count,
        total_pages: count,
        cite_pages: None,
    }
}

fn whole(text: &str) -> DocumentText {
    DocumentText {
        revision: Fingerprint::of_bytes(text.as_bytes()),
        body: Body::Whole(text.to_owned()),
        indexed_pages: None,
        total_pages: None,
        cite_pages: None,
    }
}

fn ask(first_page: Option<u32>, last_page: Option<u32>, offset: Option<usize>) -> ReadRequest {
    ReadRequest {
        attachment: String::new(),
        first_page,
        last_page,
        offset,
    }
}

fn numbers(pages: &[PageText]) -> Vec<Option<u32>> {
    pages.iter().map(|page| page.pdf_page).collect()
}

fn reason(failure: EngineError) -> Option<ErrorReason> {
    failure.reason
}

#[test]
fn a_read_gives_at_most_five_marked_pages_and_says_where_to_go_on() {
    let text = paged(&["One.", "Two.", "Three.", "Four.", "Five.", "Six.", "Seven."]);
    let (pages, next) = read_pages(&text, &ask(None, None, None)).unwrap();
    assert_eq!(numbers(&pages), [1, 2, 3, 4, 5].map(Some));
    assert!(pages.iter().all(|page| page.cite_page.is_none() && !page.cut));
    assert_eq!(
        next,
        Some(ReadNext {
            first_page: Some(6),
            offset: None
        })
    );
    let (pages, next) = read_pages(&text, &ask(Some(6), Some(20), None)).unwrap();
    assert_eq!(numbers(&pages), [Some(6), Some(7)]);
    assert_eq!(pages[1].text, "Seven.");
    assert_eq!(next, None);
    let (pages, _) = read_pages(&text, &ask(Some(3), Some(3), None)).unwrap();
    assert_eq!(numbers(&pages), [Some(3)]);
    for (first, last) in [(Some(0), None), (Some(8), None), (Some(4), Some(3))] {
        assert_eq!(
            read_pages(&text, &ask(first, last, None)).err().and_then(reason),
            Some(ErrorReason::NoSuchPages)
        );
    }
}

#[test]
fn cite_pages_come_only_from_the_pdfs_labels() {
    let mut text = paged(&["Preface.", "Chapter with a lantern.", "Plate."]);
    text.cite_pages = Some(vec![Some("xii".into()), Some("1".into()), None]);
    let (pages, _) = read_pages(&text, &ask(None, None, None)).unwrap();
    assert_eq!(
        pages.iter().map(|page| page.cite_page.as_deref()).collect::<Vec<_>>(),
        [Some("xii"), Some("1"), None]
    );
    let (passages, _, _) = find_passages(&text, "lantern", false, &Cancellation::default()).unwrap();
    assert_eq!(
        (passages[0].pdf_page, passages[0].cite_page.as_deref()),
        (Some(2), Some("1"))
    );
}

#[test]
fn a_quote_marks_only_one_exact_passage_in_the_complete_text_read_returns() {
    let request = ask(Some(1), Some(1), None);
    let read = |raw: &str, request: &ReadRequest| {
        let (pages, next) = read_pages(&paged(&[raw, "Another page."]), request).unwrap();
        ReadResult {
            attachment: request.attachment.clone(),
            pages_known: true,
            pages,
            next,
        }
    };
    let page = read("🌊 ﬁsh at low\r\ntide, oﬀ-\nshore.", &request);
    assert_eq!(page.pages[0].text, "🌊 fish at low\ntide, off-\nshore.");
    for (quote, shown) in [("fish", "fish"), ("low tide", "low\ntide"), ("offshore", "off-\nshore")] {
        let range = page.quote_range(&request, quote).unwrap();
        let chars: Vec<_> = page.pages[0].text.chars().collect();
        assert_eq!(chars[range].iter().collect::<String>(), shown);
    }
    for (raw, quote) in [
        ("low tide, low\ntide", "low tide"),
        ("low tide, LOW TIDE", "low tide"),
        ("Low tide", "low tide"),
        ("ten ten ten", "ten ten"),
        ("ﬁsh fish", "fish"),
        ("ﬁ f", "f"),
        ("high tide", "low tide"),
    ] {
        assert_eq!(read(raw, &request).quote_range(&request, quote), None, "{raw}");
    }
    let long = format!("low tide{}low tide", " ".repeat(MAX_READ_BYTES));
    assert_eq!(read(&long, &request).quote_range(&request, "low tide"), None);
    let tail = ask(Some(1), Some(1), Some(MAX_READ_BYTES));
    assert_eq!(read(&long, &tail).quote_range(&tail, "low tide"), None);
    assert_eq!(page.quote_range(&ask(Some(2), Some(2), None), "fish"), None);
}

#[test]
fn a_read_stops_at_32_kib_and_continues_a_long_page_where_it_stopped() {
    let long = "é".repeat(MAX_READ_BYTES);
    let short = "a".repeat(MAX_READ_BYTES / 2 + 1);
    let text = paged(&[&short, &short, &long]);
    let (pages, next) = read_pages(&text, &ask(None, None, None)).unwrap();
    assert_eq!(numbers(&pages), [Some(1)]);
    assert_eq!(
        next,
        Some(ReadNext {
            first_page: Some(2),
            offset: None
        })
    );
    let (pages, next) = read_pages(&text, &ask(Some(3), None, None)).unwrap();
    assert!(pages[0].cut);
    assert_eq!(pages[0].text.len(), MAX_READ_BYTES);
    let Some(ReadNext {
        first_page: Some(3),
        offset: Some(offset),
    }) = next
    else {
        panic!("a cut page goes on");
    };
    let (rest, next) = read_pages(&text, &ask(Some(3), None, Some(offset))).unwrap();
    assert_eq!(format!("{}{}", pages[0].text, rest[0].text), long);
    assert_eq!(next, None);
    let total: usize = pages.iter().map(|page| page.text.len()).sum();
    assert!(total <= MAX_READ_BYTES);
}

#[test]
fn text_without_verified_pages_reads_by_offset_with_no_page_numbers() {
    let text = whole(&"Invented words. ".repeat(4096));
    let (pages, next) = read_pages(&text, &ask(None, None, None)).unwrap();
    assert_eq!(numbers(&pages), [None]);
    assert_eq!(pages[0].text.len(), MAX_READ_BYTES);
    assert_eq!(
        next,
        Some(ReadNext {
            first_page: None,
            offset: Some(MAX_READ_BYTES)
        })
    );
    assert_eq!(
        read_pages(&text, &ask(Some(1), None, None)).err().and_then(reason),
        Some(ErrorReason::NoSuchPages)
    );
    assert_eq!(
        read_pages(&text, &ask(None, None, Some(usize::MAX)))
            .err()
            .and_then(reason),
        Some(ErrorReason::NoSuchPages)
    );
}

#[test]
fn text_loses_hidden_and_control_characters_but_keeps_its_lines() {
    let text = paged(&["Invented\u{202e} line\u{7}\r\nnext\tline"]);
    let (pages, _) = read_pages(&text, &ask(None, None, None)).unwrap();
    assert_eq!(pages[0].text, "Invented line\nnext\tline");
}

#[test]
fn find_in_ignores_case_and_line_breaks_and_gives_short_one_line_passages() {
    let filler = "word ".repeat(200);
    let page = format!("{filler}a Brass\n  LANTERN glows {filler}");
    let text = paged(&["Nothing here.", &page]);
    let query = PageWords::query("brass lantern");
    let (passages, complete, _) = find_passages(&text, &query, false, &Cancellation::default()).unwrap();
    assert!(complete);
    assert_eq!(passages.len(), 1);
    assert_eq!(passages[0].pdf_page, Some(2));
    assert_eq!(passages[0].cite_page, None);
    let found = &passages[0].text;
    assert!(found.contains("a Brass LANTERN glows"), "{found}");
    assert!(found.starts_with('…') && found.ends_with('…'));
    assert!(!found.contains('\n'));
    assert!(found.chars().count() <= PASSAGE_CHARS + 2);
}

#[test]
fn a_later_exact_quotation_survives_a_page_of_suggestions_and_a_gap() {
    let repeated = "The ships reached land. ".repeat(MAX_PASSAGES + 1);
    let text = paged(&[&repeated, "", "The ships reached port."]);
    let (hits, complete, coverage) =
        find_passages(&text, "The ships reached port", true, &Cancellation::default()).unwrap();
    assert!(!complete);
    assert_eq!(hits.len(), MAX_PASSAGES);
    assert_eq!(hits[0].exact, Some(true));
    assert_eq!(hits[0].pdf_page, Some(3));
    assert_eq!(hits[0].cite_page, None);
    assert_eq!(hits[1].exact, Some(false));
    assert_eq!(coverage.ranges(), ["2"]);
}

#[test]
fn similar_quotation_reports_both_labels_only_across_readable_pages() {
    let cancel = Cancellation::default();
    let query = "The ships reached port at dawn";
    let mut text = paged(&["The boats reached", "port at dawn."]);
    text.cite_pages = Some(vec![Some("11".into()), Some("12".into())]);
    let book = PreparedText::new(&text, &cancel).unwrap();
    assert_eq!(book.similar_pages(query, &cancel), Some(vec!["11".into(), "12".into()]));
    let gap = paged(&["The boats reached", "", "port at dawn."]);
    let book = PreparedText::new(&gap, &cancel).unwrap();
    assert_eq!(book.similar_pages(query, &cancel), None);
}

#[test]
fn quotation_review_keeps_both_page_numbers_and_never_bridges_an_unread_page() {
    let cancel = Cancellation::default();
    let query = "The surprisingly efficient lantern";
    let mut text = paged(&["Preface", "11\nÉté. The surprisingly effi-\n", "12\ncient lantern."]);
    text.cite_pages = Some(vec![None, Some("11".into()), Some("12".into())]);
    let (hits, complete, _) = find_passages(&text, query, true, &cancel).unwrap();
    assert!(complete);
    assert_eq!(hits.len(), 1);
    let hit = &hits[0];
    assert_eq!(
        (hit.pdf_page, hit.pdf_page_index, hit.last_pdf_page),
        (Some(2), Some(1), Some(3))
    );
    assert_eq!(
        (hit.cite_page.as_deref(), hit.last_cite_page.as_deref()),
        (Some("11"), Some("12"))
    );
    assert_eq!(hit.exact, Some(true));
    assert_eq!(hit.quote, query);
    assert!(
        find_passages(&text, &PageWords::query(query), false, &cancel)
            .unwrap()
            .0
            .is_empty()
    );
    let gap = paged(&["The surprisingly", "", "efficient lantern."]);
    let (hits, _, coverage) = find_passages(&gap, query, true, &cancel).unwrap();
    assert!(hits.is_empty());
    assert_eq!(coverage.ranges(), ["2"]);
    assert!(!coverage.complete());
    let mut partial = paged(&["A few words."]);
    partial.total_pages = Some(2);
    let (_, _, coverage) = find_passages(&partial, query, true, &cancel).unwrap();
    assert!(!coverage.complete());
    let text = paged(&["The surprisingly efficient lantern.", "A new chapter."]);
    let (hits, _, _) = find_passages(&text, query, true, &cancel).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].last_pdf_page, None);
}

#[test]
fn a_find_match_preserves_punctuation_and_case_and_rejoins_wrapped_words() {
    let text = paged(&["The “surprisingly eﬃ‐ \n  cient” lantern warms the room."]);
    let query = passage_query("“surprisingly efficient”").unwrap();
    let (passages, _, _) = find_passages(&text, &query, false, &Cancellation::default()).unwrap();
    assert_eq!(passages[0].quote, "“surprisingly efficient”");
}

fn engine_with(source: &str) -> (Engine, tempfile::TempDir, std::path::PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("invented.bib");
    std::fs::write(&path, source).unwrap();
    let engine = Engine::new().unwrap();
    engine
        .dispatch(
            Method::Libraries,
            &json!({"action":"open-file","path":path}),
            &Cancellation::default(),
        )
        .unwrap();
    (engine, directory, path)
}

fn outline(engine: &Engine, key: &str) -> Result<OutlineResult, EngineError> {
    let request = OutlineRequest {
        item: ItemSelector::Key(key.into()),
    };
    engine
        .outline(&request, &Cancellation::default())
        .map(|checked| checked.value)
}

#[cfg(unix)]
#[test]
fn a_files_pdf_is_read_by_the_child_and_only_while_the_file_holds_the_reference() {
    use std::os::unix::fs::PermissionsExt;
    let (engine, directory, path) = engine_with("@book{atlas,title={Invented atlas},file={atlas.pdf;notes.key}}\n");
    // A stand-in for `ibis __extract-pdf`, answering for a one-page PDF.
    let program = directory.path().join("invented-ibis");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":[\"7\"],\"text\":[\"Invented lantern.\"]}}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let found = outline(&engine, "atlas").unwrap();
    assert_eq!(found.attachments[0].text, TextAvailability::Missing);
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    // The file's presence is library content. Reload now, so a watch that
    // notices it later republishes equal content and keeps the id.
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let found = outline(&engine, "atlas").unwrap();
    let pdf = &found.attachments[0];
    assert_eq!(pdf.text, TextAvailability::Available);
    assert!(pdf.pages_known && pdf.cite_pages_known && pdf.pages == Some(1));
    // A kind of file Ibis does not read waits.
    assert_eq!(found.attachments[1].text, TextAvailability::NotYet);
    let request = FindInRequest {
        quotation: false,
        attachment: pdf.id.clone(),
        query: "lantern".into(),
    };
    let passages = engine
        .find_in(&request, &Cancellation::default())
        .unwrap()
        .value
        .passages;
    assert_eq!(passages[0].cite_page.as_deref(), Some("7"));
    // An edit not yet reloaded retires the id rather than read another file.
    std::fs::write(&path, "@book{atlas,title={Invented atlas, revised},file={atlas.pdf}}\n").unwrap();
    assert_eq!(
        engine.find_in(&request, &Cancellation::default()).err().map(|e| e.code),
        Some(ErrorCode::NotFound)
    );
}

#[cfg(unix)]
#[test]
fn rereading_an_unchanged_library_keeps_attachment_ids_and_a_failed_read_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let (engine, directory, path) = engine_with("@book{atlas,title={Invented atlas},file={atlas.pdf}}\n");
    let program = directory.path().join("invented-ibis");
    let answer = "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":null,\"text\":[\"Invented lantern.\"]}}'\n";
    std::fs::write(&program, answer).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    // The file's presence is library content: take the id once it is read.
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let engine = engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program.clone()));
    let id = outline(&engine, "atlas").unwrap().attachments[0].id.clone();
    let read = |id: &str| {
        engine.read_attachment(
            &ReadRequest {
                attachment: id.into(),
                ..ReadRequest::default()
            },
            &Cancellation::default(),
        )
    };
    // Reloading and reopening publish the library again with the same content.
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    engine.open_file(&path, &Cancellation::default()).unwrap();
    assert_eq!(outline(&engine, "atlas").unwrap().attachments[0].id, id);
    assert_eq!(read(&id).unwrap().value.pages[0].text, "Invented lantern.");
    // A reader failure is reported as one, not as a stale id.
    std::fs::write(&program, "#!/bin/sh\nexit 1\n").unwrap();
    assert_eq!(read(&id).err().map(reason), Some(Some(ErrorReason::NoAttachmentText)));
}

fn quote_pages(text: &DocumentText, quote: &str, cancel: &Cancellation) -> Result<Vec<QuoteSpan>, EngineError> {
    quote_matches(&PreparedText::new(text, cancel)?, quote, cancel)
}

#[test]
fn free_copy_quote_distinguishes_a_missing_label_an_unread_page_and_a_miss() {
    use crate::online::FreeCopyOutcome::*;
    let cancel = Cancellation::default();
    let find = |text: &DocumentText| check_passage(text, "silver lantern", &cancel).unwrap();
    assert_eq!(find(&paged(&["A silver lantern."])), Found { pages: None });
    assert_eq!(find(&paged(&["A silver lamp."])), NotFound);
    let interrupted = paged(&[
        "We saw a silver lantern",
        "Chapter 2: The harbor\nabove the lighthouse.",
    ]);
    assert_eq!(
        check_passage(&interrupted, "a silver lantern above the lighthouse", &cancel).unwrap(),
        Inconclusive
    );
    assert_eq!(find(&paged(&["A silver", "", "lantern."])), Unchecked);
    let mut book = paged(&["A silver lantern.", "Another silver lantern."]);
    book.cite_pages = Some(vec![Some("xi".into()), Some("xii".into())]);
    assert_eq!(find(&book), Multiple);
    cancel.cancel();
    assert_eq!(
        check_passage(&book, "silver lantern", &cancel).unwrap_err().code,
        ErrorCode::Cancelled
    );
}

#[test]
fn a_quotation_matches_across_typography_hyphenation_and_page_breaks() {
    let mut text = paged(&["The ships\u{2019} lan-\nterns guide", "them home \u{2014} always."]);
    text.cite_pages = Some(vec![Some("xi".into()), Some("xii".into())]);
    let pages = |quote: &str| quote_pages(&text, quote, &Cancellation::default()).unwrap();
    let span = |last: &str| QuoteSpan {
        at: (0, usize::from(last == "xii")),
        first: Some("xi".into()),
        last: Some(last.into()),
    };
    assert_eq!(pages("ships' lanterns guide"), [span("xi")]);
    assert_eq!(pages("lanterns guide them home - always"), [span("xii")]);
    assert_eq!(pages("The ships\u{2019} [\u{2026}] always"), [span("xii")]);
    assert!(pages("always \u{2026} ships").is_empty());
    assert_eq!(
        quote_pages(&whole("Lanterns guide."), "lanterns guide", &Cancellation::default()).unwrap(),
        [QuoteSpan {
            at: (0, 0),
            first: None,
            last: None
        }]
    );
}

#[test]
fn words_or_page_numbers_found_twice_are_not_one_place() {
    let cancel = Cancellation::default();
    let one_place = |pages: &[&str], labels: &[&str]| {
        let mut text = paged(pages);
        text.cite_pages = Some(labels.iter().map(|label| Some((*label).into())).collect());
        let book = PreparedText::new(&text, &cancel).unwrap();
        book.names_one_place(&quote_matches(&book, "Lanterns guide them home", &cancel).unwrap())
    };
    assert!(one_place(&["Lanterns guide them home.", "The tide."], &["1", "2"]));
    assert!(!one_place(
        &["Lanterns guide them home.", "Lanterns guide them home."],
        &["1", "2"]
    ));
    assert!(!one_place(
        &["Lanterns guide them home. Lanterns guide them home."],
        &["1"]
    ));
    let words = paged(&["It is illegal to enter today. The distance is 3.4 km to town."]);
    assert!(quote_pages(&words, "legal to enter today", &cancel).unwrap().is_empty());
    assert!(quote_pages(&words, "4 km to town", &cancel).unwrap().is_empty());
    assert_eq!(
        quote_pages(&paged(&["海上灯光指引船只安全归港。"]), "灯光指引船只安全", &cancel)
            .unwrap()
            .len(),
        1
    );
    // Two exhibits in one file can both start at page 1.
    assert!(!one_place(
        &["Lanterns guide them home.", "Lanterns guide them home."],
        &["1", "1"]
    ));
    assert!(!one_place(&["Lanterns guide them home.", "The tide."], &["1", "1"]));
}

#[test]
fn the_last_word_sets_the_end_even_when_it_is_split_at_the_break() {
    let cancel = Cancellation::default();
    for (first, last) in [("Été at the har-\n", "bour"), ("Été at the\n387", "388\nharbour")] {
        let mut text = paged(&[first, last, "The next page"]);
        text.cite_pages = Some(vec![Some("387".into()), Some("388".into()), Some("389".into())]);
        assert_eq!(
            quote_pages(&text, "Été at the harbour", &cancel).unwrap(),
            [QuoteSpan {
                at: (0, 1),
                first: Some("387".into()),
                last: Some("388".into())
            }]
        );
    }
    for (first, last) in [
        ("Été at the", "A book of tides\nharbour"),
        ("Été at the\n1. See the map.", "harbour"),
    ] {
        let text = paged(&[first, last]);
        assert!(quote_pages(&text, "Été at the harbour", &cancel).unwrap().is_empty());
        assert_eq!(
            beginning(
                &PreparedText::new(&text, &cancel).unwrap(),
                "Été at the harbour",
                &cancel
            )
            .unwrap(),
            Some(1)
        );
    }
    let gap = paged(&["Été at the", "", "harbour"]);
    assert!(quote_pages(&gap, "Été at the harbour", &cancel).unwrap().is_empty());
}

/// A one-reference library whose PDF the stand-in extractor reads as `pages`, with `labels`.
#[cfg(unix)]
fn quoting(labels: &str, pages: &[&str]) -> (Engine, tempfile::TempDir, String) {
    use std::os::unix::fs::PermissionsExt;
    let (engine, directory, _) =
        engine_with("@book{atlas,title={Invented atlas},author={Lee, Ada},year={2026},file={atlas.pdf}}\n");
    let labels: serde_json::Value = serde_json::from_str(labels).unwrap();
    let read = json!({"read": {"pages": pages.len(), "labels": labels, "text": pages}});
    let program = directory.path().join("invented-ibis");
    std::fs::write(&program, format!("#!/bin/sh\ncat >/dev/null\nprintf '%s' '{read}'\n")).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let engine = engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let id = outline(&engine, "atlas").unwrap().attachments[0].id.clone();
    (engine, directory, id)
}

#[cfg(unix)]
fn swap_during_extraction() -> (Engine, tempfile::TempDir, String) {
    use std::fs;
    let (engine, directory, attachment) = quoting(r#"["7"]"#, &["Invented lantern."]);
    let root = directory.path();
    let program = root.join("invented-ibis");
    let engine = engine.with_pdf_reader(
        PdfReader::new(program.clone()).with_index(root.join("index"), Some(root.join("unused-helper"))),
    );
    // Same size, modification time and extractor answer, different file.
    let modified = fs::metadata(root.join("atlas.pdf")).unwrap().modified().unwrap();
    let replacement = root.join("replacement.pdf");
    fs::write(&replacement, "%PDF-1.6\n").unwrap();
    fs::File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    let extractor = fs::read_to_string(&program).unwrap();
    fs::write(
        &program,
        extractor.replace(
            "cat >/dev/null",
            r#"
        cat >/dev/null
        cd "${0%/*}" || exit 1
        if [ -f replacement.pdf ]; then mv replacement.pdf atlas.pdf || exit 1; fi
    "#,
        ),
    )
    .unwrap();
    (engine, directory, attachment)
}

#[cfg(unix)]
#[test]
fn a_page_image_rejects_a_pdf_swapped_while_the_extractor_reads_the_original() {
    let (engine, directory, attachment) = swap_during_extraction();
    let request = crate::request::PageImageRequest {
        attachment,
        pdf_page: 1,
        width: None,
    };
    let result = engine.page_image(&request, &Cancellation::default());
    assert!(!directory.path().join("replacement.pdf").exists());
    assert_eq!(result.err().map(|e| e.code), Some(ErrorCode::NotFound));
    assert_ne!(outline(&engine, "atlas").unwrap().attachments[0].id, request.attachment);
}

#[cfg(unix)]
#[test]
fn a_whole_pdf_rejects_a_replacement_after_the_attachment_check() {
    let (engine, directory, attachment) = swap_during_extraction();
    let result = engine.attachment_file(&attachment, 1024, &Cancellation::default());
    assert!(!directory.path().join("replacement.pdf").exists());
    assert_eq!(result.err().map(|e| e.code), Some(ErrorCode::NotFound));
}

#[cfg(unix)]
#[test]
fn scans_with_the_same_no_text_answer_have_distinct_attachment_ids() {
    use std::fs;
    let (engine, directory, _) = quoting(r#"["7"]"#, &["Invented lantern."]);
    std::fs::write(
        directory.path().join("invented-ibis"),
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"refused\":\"no-text\"}'\n",
    )
    .unwrap();
    let path = directory.path().canonicalize().unwrap().join("atlas.pdf");
    let mut bytes = ibis_sources::pdf::invented::invented_scan();
    fs::write(&path, &bytes).unwrap();
    let stamp = || {
        ibis_sources::pdf::LocalPdf::open(&path, Arc::new(|| false))
            .unwrap()
            .stamp()
    };
    let before = stamp();
    let modified = fs::metadata(&path).unwrap().modified().unwrap();
    let scan = || outline(&engine, "atlas").unwrap().attachments.remove(0);
    let original = scan();
    assert_eq!(original.text, TextAvailability::NoText);
    // Change the invented scan's single grayscale pixel in place.
    let pixel = bytes.windows(8).position(|window| window == b"stream\nP").unwrap() + 7;
    bytes[pixel] = 200;
    fs::write(&path, &bytes).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(before, stamp());
    assert_ne!(original.id, scan().id);
    let cancel = Cancellation::default();
    assert_eq!(
        engine
            .attachment_file(&original.id, bytes.len() as u64, &cancel)
            .err()
            .map(|e| e.code),
        Some(ErrorCode::NotFound)
    );
    assert_eq!(
        engine
            .attachment_file(&scan().id, bytes.len() as u64 - 1, &cancel)
            .err()
            .map(|e| e.code),
        Some(ErrorCode::ResourceLimit)
    );
}

#[cfg(unix)]
#[test]
fn a_quote_rechecks_the_rendered_bytes_even_if_the_file_stamp_survives() {
    use crate::preview::PreviewError;
    use std::fs;
    let (engine, directory, _) = quoting(r#"["7"]"#, &["Invented lantern."]);
    let cancel = Cancellation::default();
    let program = directory.path().join("invented-ibis");
    let path = directory.path().canonicalize().unwrap().join("atlas.pdf");
    // Some versions of touch -r copy only whole seconds.
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
        .unwrap();
    let attachment = outline(&engine, "atlas").unwrap().attachments.remove(0).id;
    let target = engine.preview_quote_target(&attachment, &cancel).unwrap();
    let stamp = || PdfReader::attachment_snapshot(&path, Arc::new(|| false)).unwrap().0;
    let before = stamp();
    let extractor = fs::read_to_string(&program).unwrap();
    fs::write(
        &program,
        extractor.replace(
            "cat >/dev/null",
            r#"
        cat >/dev/null
        cd "${0%/*}" || exit 1
        touch -r atlas.pdf timestamp || exit 1
        printf '%s\n' '%PDF-1.6' > atlas.pdf || exit 1
        touch -r timestamp atlas.pdf || exit 1
    "#,
        ),
    )
    .unwrap();
    let result = engine.preview_snapshot_noting(target, Some(&attachment), &Default::default(), &cancel);
    assert_eq!(before, stamp());
    assert_eq!(fs::read(&path).unwrap(), b"%PDF-1.6\n");
    assert_eq!(result.unwrap_err(), PreviewError::Stale);
}

#[cfg(unix)]
#[test]
fn a_quote_refuses_a_pdf_replaced_between_selection_and_snapshot() {
    use crate::preview::PreviewError;
    let (engine, directory, attachment) = quoting(r#"["7"]"#, &["Invented lantern."]);
    let cancel = Cancellation::default();
    let select = || engine.preview_quote_target(&attachment, &cancel).unwrap();
    let snapshot = |target| engine.preview_snapshot_noting(target, Some(&attachment), &Default::default(), &cancel);
    snapshot(select()).unwrap();

    // Same path, physical page and words, but a different printed page.
    let selected = select();
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\nreplacement\n").unwrap();
    std::fs::write(
        directory.path().join("invented-ibis"),
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":[\"8\"],\"text\":[\"Invented lantern.\"]}}'\n",
    )
    .unwrap();
    assert_eq!(snapshot(selected).unwrap_err(), PreviewError::Stale);
}

#[cfg(unix)]
#[test]
fn a_passage_checks_the_citation_fingerprint_and_rejects_a_replaced_pdf() {
    let pages = [
        "Invented preface.",
        "A brass lantern.",
        "The atlas holds a brass lantern.",
    ];
    let (engine, directory, attachment) = quoting(r#"["i","1","2"]"#, &pages);
    let cancel = Cancellation::default();
    let search = FindInRequest {
        quotation: false,
        attachment: attachment.clone(),
        query: "holds a brass LANTERN".into(),
    };
    let found = engine.find_in(&search, &cancel).unwrap().value;
    let [passage] = found.passages.as_slice() else {
        panic!("expected a single match");
    };
    assert_eq!((passage.pdf_page, passage.cite_page.as_deref()), (Some(3), Some("2")));
    let read = ReadRequest {
        attachment: attachment.clone(),
        first_page: passage.pdf_page,
        last_page: passage.pdf_page,
        offset: None,
    };
    let preview = engine.read_attachment(&read, &cancel).unwrap().value;
    assert_eq!(preview.pages[0].text, passage.text);
    assert_eq!(preview.pages[0].cite_page, passage.cite_page);

    let mut quote = QuoteRequest {
        attachment,
        quote: passage.quote.clone(),
        pdf_page: passage.pdf_page,
        page: None,
        last_pdf_page: None,
        last_page: None,
        style: None,
        expected_cite: Some(Fingerprint::of_bytes(b"obsolete reference")),
    };
    assert_eq!(
        engine.quote(&quote, &cancel).unwrap_err().strict_cause,
        Some(StrictCause::Refused {
            error: CitationError::ChangedItem,
        })
    );
    let (reference, _) = parse_id(&engine.state().unwrap(), &quote.attachment).unwrap();
    quote.expected_cite = Some(reference.fingerprints.cite);
    let cited = engine.quote(&quote, &cancel).unwrap().value;
    assert_eq!(cited.text.as_deref(), Some("“holds a brass lantern” (Lee, 2026, p. 2)"));
    assert_eq!(cited.notice, "Found on PDF page 3, printed page 2.");

    // Even identical extracted words cannot validate a preview or quote from the old file.
    let pdf = directory.path().join("atlas.pdf");
    std::fs::write(&pdf, "%PDF-1.7\nreplacement\n").unwrap();
    assert_eq!(
        engine.read_attachment(&read, &cancel).unwrap_err().code,
        ErrorCode::NotFound
    );
    assert_eq!(engine.quote(&quote, &cancel).unwrap_err().code, ErrorCode::NotFound);

    let replacement = ReadRequest {
        attachment: outline(&engine, "atlas").unwrap().attachments[0].id.clone(),
        ..read
    };
    assert_eq!(
        engine.read_attachment(&replacement, &cancel).unwrap().value.pages[0].text,
        passage.text
    );
    std::fs::remove_file(pdf).unwrap();
    let gone = engine.read_attachment(&replacement, &cancel).unwrap_err();
    assert!(gone.code == ErrorCode::NotFound || gone.reason == Some(ErrorReason::NoAttachmentText));
    assert_eq!(
        outline(&engine, "atlas").unwrap().attachments[0].text,
        TextAvailability::Missing
    );
}

/// The person quotes one reference: a broken entry elsewhere in the file says
/// nothing about it, but a fault in its own fields does.
#[cfg(unix)]
#[test]
fn a_broken_entry_elsewhere_does_not_stop_a_quotation() {
    let (engine, directory, attachment) = quoting(r#"["7"]"#, &["A brass lantern."]);
    let bib = directory.path().join("invented.bib");
    let whole = std::fs::read_to_string(&bib).unwrap();
    std::fs::write(&bib, format!("{whole}@book{{torn, title={{Never closed}}\n")).unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    assert!(engine.libraries().unwrap().libraries[0].warnings_total > 0);
    let quoted = quote_across(&engine, &attachment, "brass lantern", (1, None), (None, None)).unwrap();
    assert_eq!(quoted.text.as_deref(), Some("“brass lantern” (Lee, 2026, p. 7)"));
}

#[cfg(unix)]
fn quote_across(
    engine: &Engine,
    attachment: &str,
    quote: &str,
    pages: (u32, Option<u32>),
    printed: (Option<&str>, Option<&str>),
) -> Result<QuoteResult, EngineError> {
    let request = crate::request::QuoteRequest {
        attachment: attachment.into(),
        quote: quote.into(),
        pdf_page: Some(pages.0),
        page: printed.0.map(str::to_owned),
        last_pdf_page: pages.1,
        last_page: printed.1.map(str::to_owned),
        style: None,
        expected_cite: None,
    };
    engine
        .quote(&request, &Cancellation::default())
        .map(|checked| checked.value)
}

#[cfg(unix)]
#[test]
fn a_quotation_across_a_page_break_cites_both_printed_pages() {
    let pages = [
        "Invented front matter.",
        "The harbour lanterns burned all night and guided the late light-",
        "house keepers home through the fog.",
    ];
    let (engine, _directory, id) = quoting(r#"["213","215","216"]"#, &pages);
    let words = "guided the late lighthouse keepers home";
    let across = quote_across(&engine, &id, words, (2, Some(3)), (None, None)).unwrap();
    assert_eq!(across.quote, words);
    assert_eq!((across.pdf_page, across.cite_page.as_deref()), (2, Some("215")));
    // The style writes the range, with its own dash.
    assert_eq!(
        across.text.as_deref(),
        Some("“guided the late lighthouse keepers home” (Lee, 2026, pp. 215–216)")
    );
    assert_eq!(across.notice, "Found across PDF pages 2 and 3, printed pages 215–216.");
    // Words within one of the two pages cite that page alone.
    let within = quote_across(&engine, &id, "through the fog", (2, Some(3)), (None, None)).unwrap();
    assert_eq!(within.text.as_deref(), Some("“through the fog” (Lee, 2026, p. 216)"));
    // Only the next page continues a quotation.
    for (pages, printed) in [((1, Some(3)), (None, None)), ((2, None), (None, Some("216")))] {
        let refused = quote_across(&engine, &id, "late light", pages, printed).unwrap_err();
        assert_eq!(refused.code, ErrorCode::BadInput);
    }

    let (engine, _directory, id) = quoting(r#"["x","xi","xii"]"#, &pages);
    let roman = quote_across(&engine, &id, "late lighthouse", (2, Some(3)), (None, None)).unwrap();
    assert_eq!(roman.text.as_deref(), Some("“late lighthouse” (Lee, 2026, pp. xi–xii)"));
}

#[cfg(unix)]
#[test]
fn a_quotation_across_pages_the_reader_numbers_cites_the_first_page_without_both_numbers() {
    let pages = ["Invented opening.", "The lanterns guided", "the ships home."];
    let (engine, _directory, id) = quoting("null", &pages);
    let words = "lanterns guided the ships";
    let both = quote_across(&engine, &id, words, (2, Some(3)), (Some("215"), Some("216"))).unwrap();
    assert_eq!(
        both.text.as_deref(),
        Some("“lanterns guided the ships” (Lee, 2026, pp. 215–216)")
    );
    // Without the next page's number, the first page is cited as for one page, and nothing more is said.
    let first = quote_across(&engine, &id, words, (2, Some(3)), (Some("215"), None)).unwrap();
    assert_eq!(
        first.text.as_deref(),
        Some("“lanterns guided the ships” (Lee, 2026, p. 215)")
    );
    assert_eq!(
        first.notice,
        "Found on PDF page 2. Printed page unknown. Citing page 215 as supplied."
    );
    let unnumbered = quote_across(&engine, &id, words, (2, Some(3)), (None, Some("216"))).unwrap();
    assert_eq!(unnumbered.text, None);
    assert_eq!(
        unnumbered.notice,
        "Found on PDF page 2. The PDF doesn’t say which printed page that is, so add it by hand."
    );
}

#[cfg(unix)]
#[test]
fn a_file_outside_the_library_folder_is_listed_beside_the_others() {
    use std::os::unix::fs::PermissionsExt;
    let elsewhere = tempfile::tempdir().unwrap();
    let outside = elsewhere.path().join("outside.pdf");
    std::fs::write(&outside, "%PDF-1.7\n").unwrap();
    let (engine, directory, _) = engine_with(&format!(
        "@book{{atlas,title={{Invented atlas}},file={{:atlas.pdf:PDF;:{}:PDF}}}}\n",
        outside.display()
    ));
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let program = directory.path().join("invented-ibis");
    std::fs::write(
        &program,
        "#!/bin/sh\ncat >/dev/null\nprintf '{\"read\":{\"pages\":1,\"labels\":[\"7\"],\"text\":[\"Invented lantern.\"]}}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
    let engine = engine.with_pdf_reader(ibis_sources::pdf::PdfReader::new(program));
    let found = outline(&engine, "atlas").unwrap();
    let (parent, _) = parse_id(&engine.state().unwrap(), &found.attachments[0].id).unwrap();
    let results = engine
        .find_quotes(
            &engine.state().unwrap(),
            &parent,
            &["Invented lantern", "other"],
            false,
            &Cancellation::default(),
        )
        .unwrap();
    assert!(matches!(results[0], QuoteFound::Found(_)));
    assert_eq!(results[1], QuoteFound::Unread(Vec::new()));
    let texts: Vec<_> = found.attachments.iter().map(|attachment| attachment.text).collect();
    assert_eq!(texts, [TextAvailability::Available, TextAvailability::OutsideLibrary]);
}

#[cfg(unix)]
#[test]
fn a_printed_page_opens_on_the_file_page_its_label_or_a_learned_offset_names() {
    use std::os::unix::fs::PermissionsExt;
    let (engine, directory, _) = engine_with("@book{atlas,title={Invented atlas},file={atlas.pdf}}\n");
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\n").unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let item = engine
        .snapshot()
        .unwrap()
        .objects()
        .iter()
        .find(|object| matches!(object.object, LibraryObject::Record(_)))
        .unwrap()
        .object
        .id()
        .clone();
    let stand_in = |name: &str, labels: &str| {
        // A stand-in for `ibis __extract-pdf`, answering a labels-only read.
        let program = directory.path().join(name);
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\ncat >/dev/null\nprintf '{{\"read\":{{\"pages\":5,\"labels\":{labels},\"text\":null}}}}'\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        engine
            .clone()
            .with_pdf_reader(ibis_sources::pdf::PdfReader::new(program))
    };
    let page = |engine: &Engine, printed: &str, places| {
        engine
            .printed_page(&item, printed, places, &Cancellation::default())
            .map(std::num::NonZeroU32::get)
    };

    let labeled = stand_in("labeled", r#"["i","ii","1","2","3"]"#);
    assert_eq!(page(&labeled, "2", None), Some(4));
    assert_eq!(page(&labeled, "II", None), Some(2));
    assert_eq!(page(&labeled, "9", None), None);

    // Without labels, only an offset learned in a preview of this PDF moves the page.
    let plain = stand_in("plain", "null");
    assert_eq!(page(&plain, "345", None), None);
    let places = crate::picker::PdfPlaces::beside(&directory.path().join("settings.json"));
    let (shown, revision, _) = engine
        .preview_snapshot(
            crate::preview::PreviewTarget::Item {
                item: ItemSelector::Id(item.clone()),
                attachment: None,
            },
            &Cancellation::default(),
        )
        .unwrap();
    places
        .remember_reader(
            &ibis_core::contract::picker::PickerPdfPlaceRequest {
                key: shown.place_key(),
                page: 3,
                printed: Some(ibis_core::contract::picker::PickerPrintedPage {
                    page: 3,
                    label: "347".into(),
                }),
            },
            false,
            &revision,
            ibis_core::contract::preview::PreviewPlace { page: 3, y: 0 },
        )
        .unwrap();
    assert_eq!(page(&plain, "345", Some(&places)), Some(1));
    assert_eq!(page(&plain, "300", Some(&places)), None);
    std::fs::write(directory.path().join("atlas.pdf"), "%PDF-1.7\nReplacement\n").unwrap();
    assert_eq!(page(&plain, "345", Some(&places)), None);
}

#[test]
fn a_bib_librarys_web_page_and_text_notes_are_read_and_searchable() {
    let (engine, directory, _) =
        engine_with("@book{atlas,title={Invented atlas},file={:page.html:text/html;notes.txt;deck.key}}\n");
    std::fs::write(
        directory.path().join("page.html"),
        "<html><head><script>hidden()</script></head><body><p>Lanterns &amp; tides.</p></body></html>",
    )
    .unwrap();
    std::fs::write(directory.path().join("notes.txt"), "Invented field notes.").unwrap();
    std::fs::write(directory.path().join("deck.key"), "not read").unwrap();
    engine.reload_libraries(None, &Cancellation::default()).unwrap();
    let engine = engine.with_documents_in_process();
    let found = outline(&engine, "atlas").unwrap();
    let texts: Vec<_> = found.attachments.iter().map(|attachment| attachment.text).collect();
    assert_eq!(
        texts,
        [
            TextAvailability::Available,
            TextAvailability::Available,
            TextAvailability::NotYet
        ]
    );
    let passages = |attachment: usize, query: &str| {
        engine
            .find_in(
                &FindInRequest {
                    quotation: false,
                    attachment: found.attachments[attachment].id.clone(),
                    query: query.into(),
                },
                &Cancellation::default(),
            )
            .unwrap()
            .value
            .passages
            .len()
    };
    assert_eq!(passages(0, "lanterns & tides"), 1);
    assert_eq!(passages(0, "hidden"), 0);
    assert_eq!(passages(1, "field notes"), 1);
}

#[test]
fn page_words_return_the_matching_spelling() {
    let pages = include_str!("../../../../fixtures/page-words.txt")
        .trim()
        .split("\n\n")
        .collect::<Vec<_>>();
    let text = paged(&pages);
    let cancel = Cancellation::default();
    for (query, expected) in [
        (
            "author's claim about \"quiet lanterns\"",
            "author’s claim about “quiet lanterns”",
        ),
        ("well-known", "well-known"),
        ("wellknown", "wellknown"),
        ("representative", "representative"),
    ] {
        let (hits, _, _) = find_passages(&text, &passage_query(query).unwrap(), false, &cancel).unwrap();
        assert_eq!(hits[0].quote, expected);
        assert!(!quote_pages(&text, query, &cancel).unwrap().is_empty());
    }
}

#[test]
fn closing_punctuation_cannot_shorten_a_measurement_or_word() {
    for (source, quote) in [
        ("30", "3"),
        ("30", "3."),
        ("3.45", "3.4."),
        ("3.4", "3."),
        ("3,4", "3;"),
        ("lanterns", "lantern,"),
    ] {
        let text = whole(&format!("We measured {source} today."));
        let found = |end| {
            !quote_pages(&text, &format!("We measured {end}"), &Cancellation::default())
                .unwrap()
                .is_empty()
        };
        assert!(!found(quote), "{quote} in {source}");
        assert!(found(&format!("{source}.")));
    }
}

#[test]
fn a_frequent_word_does_not_extend_an_editorial_gap() {
    let text = whole(&"the ".repeat(10_000));
    assert!(
        quote_pages(&text, "the [original] harbour measurements", &Cancellation::default())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn editorial_brackets_keep_the_surrounding_words() {
    let text = paged(&["The tide shows a difference of 3.4 cm at water. A mark [red] stays."]);
    let found = |query| !quote_pages(&text, query, &Cancellation::default()).unwrap().is_empty();
    for query in [
        "a difference of 3.4 cm at [low] water",
        "[T]he tide",
        "the tide[s]",
        "the tide [sic] shows",
        "at water [sic].",
        "A mark [red] stays",
        "shows a difference.",
        "3.4 cm at [low] water,",
        "[red]",
        "the tide [at noon] a difference",
    ] {
        assert!(found(query), "{query}");
    }
    for query in [
        "a difference of 3.5 cm at [low] water",
        "the tide [rises and falls every day]",
        "[a long invented description] water",
        "water [at] the tide",
        "the tide show [now] a difference",
        "the tide [now] ifference of 3.4",
        "the tide [at] mark stays",
    ] {
        assert!(!found(query), "{query}");
    }
    for gap in [120, 121] {
        let text = whole(&format!("the tide {} at water", "水".repeat(gap - 2)));
        let pages = quote_pages(&text, "the tide [now] at water", &Cancellation::default()).unwrap();
        assert_eq!(!pages.is_empty(), gap == 120);
    }
    let distant = paged(&[&format!("the tide {} at water", "far ".repeat(300))]);
    assert!(
        !quote_pages(&distant, "the tide [sic] ... at water", &Cancellation::default())
            .unwrap()
            .is_empty()
    );
    assert!(
        quote_pages(&distant, "the tide [now] at water", &Cancellation::default())
            .unwrap()
            .is_empty()
    );
}

#[test]
fn find_names_five_runs_even_when_six_pages_in_a_row_were_skipped() {
    for matched in [true, false] {
        let mut coverage = SearchCoverage {
            matched,
            ..Default::default()
        };
        coverage.record(true, true);
        for _ in 2..=7 {
            coverage.record(false, false);
        }
        assert!(coverage.notice().unwrap().ends_with("6 PDF pages (2–7)"));
        for _ in 0..4 {
            coverage.record(true, true);
            coverage.record(false, true);
        }
        assert!(coverage.notice().unwrap().ends_with("(2–7, 9, 11, 13, 15)"));
        coverage.record(true, true);
        coverage.record(false, false);
        assert!(coverage.notice().unwrap().ends_with("11 PDF pages"));
    }
}

#[test]
fn a_bare_number_on_a_middle_page_is_neither_a_hit_nor_a_bridge() {
    for label in [None, Some("12".into())] {
        let mut text = paged(&["The tide", "12", "turned late.", "In 1204", "At dusk."]);
        text.cite_pages = Some(vec![None, label, None, None, None]);
        let cancel = Cancellation::default();
        let (hits, _, coverage) = find_passages(&text, "12", false, &cancel).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].pdf_page, Some(4));
        assert_eq!(coverage.ranges(), ["2"]);
        let book = PreparedText::new(&text, &cancel).unwrap();
        assert_eq!(book.coverage.ranges(), ["2"]);
        for quote in ["The tide 12 turned", "The tide ... turned"] {
            assert!(quote_matches(&book, quote, &cancel).unwrap().is_empty());
        }
    }
}
