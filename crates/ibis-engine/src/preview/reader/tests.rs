use super::*;

use ibis_core::contract::LibraryId;

#[test]
fn a_highlight_reads_as_its_words_then_its_page_and_note() {
    let mark = |top| rect(0, top, 10, 5);
    let places = vec![PreviewSelectionPage {
        page: 3,
        rects: vec![mark(90), mark(40)],
    }];
    let row = |text: &str, comment: &str, page: Option<&str>, places| {
        let row = highlight((
            ibis_sources::zotero_local::ItemAnnotation {
                key: "A".into(),
                attachment: "B".into(),
                kind: ibis_sources::zotero_local::AnnotationKind::Highlight,
                text: text.into(),
                comment: comment.into(),
                page_label: page.map(Into::into),
                color: None,
                places: vec![],
            },
            places,
        ));
        let detail = row.detail.as_deref().map(catalogue::unmarked);
        (row.title, detail, row.place)
    };
    let (title, detail, place) = row("Reeds slow the tide", "Check this", Some("417"), places);
    assert_eq!(
        (title.as_str(), detail.as_deref()),
        ("Reeds slow the tide", Some("p. 417 · Check this"))
    );
    assert_eq!(place, Some(PreviewPlace { page: 3, y: 40 }));
    let (title, detail, place) = row("", "Only a note", None, vec![]);
    assert_eq!((title.as_str(), detail, place), ("Only a note", None, None));
    assert_eq!(row(" ", "", None, vec![]).0, "Marked Area");
}

#[test]
fn reader_handle_key_tracks_the_authorized_snapshot() {
    let root = crate::test_support::scratch().unwrap();
    let file = root.path().join("atlas.pdf");
    std::fs::write(&file, b"%PDF-invented").unwrap();
    let (mut source, revision, _) = Engine::new()
        .unwrap()
        .preview_snapshot(PreviewTarget::File(file), &Cancellation::default())
        .unwrap();
    source.reference = Some(ItemRef {
        library: LibraryId::digest(b"invented"),
        key: "atlas".into(),
    });
    // A link from a loose file cannot be re-resolved as a library attachment.
    assert!(source.reader_page(&revision, 1, Some("iv")).is_none());
    source.selected = Some(Fingerprint::of_bytes(b"attachment"));
    source.library_revision = Some(Fingerprint::of_bytes(b"first"));
    let key = source.handle_key(&revision, None);
    source.title = Some("Atlas".into());
    assert_eq!(key, source.handle_key(&revision, None));
    assert_ne!(key, source.handle_key(&Fingerprint::of_bytes(b"new bytes"), None));
    // The library can change elsewhere while the PDF stays open.
    source.library_revision = Some(Fingerprint::of_bytes(b"second"));
    assert_eq!(key, source.handle_key(&revision, None));
    let said = source.cite.replace(Fingerprint::of_bytes(b"corrected"));
    assert_ne!(key, source.handle_key(&revision, None));
    source.cite = said;
    source.reference.as_mut().unwrap().key = "map".into();
    assert_ne!(key, source.handle_key(&revision, None));
    source.reference.as_mut().unwrap().key = "atlas".into();
    let stamp = source.stamp.take();
    assert_ne!(key, source.handle_key(&revision, None));
    source.stamp = stamp;
    source.identity = Fingerprint::of_bytes(b"other attachment");
    assert_ne!(key, source.handle_key(&revision, None));
}

pub(super) fn rect(left: i32, top: i32, width: i32, height: i32) -> PreviewRect {
    let (right, bottom) = (left + width, top + height);
    PreviewRect {
        left,
        top,
        right,
        bottom,
    }
}

fn printed(text: &str) -> PageText {
    let mut chars = Vec::new();
    let mut runs = Vec::new();
    for (line, content) in (0..).zip(text.split_inclusive('\n')) {
        let start = chars.len() as u32;
        let top = line * 20000;
        for (i, c) in (0..).zip(content.chars()) {
            let rect = (c != '\n').then(|| rect(i * 10000, top, 10000, 12000));
            chars.push(PreviewChar { rect, font_size: 12000 });
        }
        let end = chars.len() as u32;
        let rect = rect(0, top, 10000 * (end - start) as i32, 12000);
        runs.push(PreviewRun { start, end, rect });
    }
    PageText {
        text: text.into(),
        chars,
        runs,
    }
}

pub(super) fn sheet(page: u32, content: &str) -> (PageInfo, Option<PageText>) {
    let label = Some((page + 10).to_string());
    let info = PageInfo {
        page,
        width: 600_000,
        height: 800_000,
        rotation: 0,
        label,
    };
    (info, Some(printed(content)))
}

fn drag(mode: Mode, from: (u32, i32, i32), to: (u32, i32, i32)) -> Select {
    let point = |(page, x, y)| Point { page, x, y };
    Select {
        doc: 1,
        from: point(from),
        to: point(to),
        mode,
        expected: None,
    }
}

#[test]
fn quoted_find_offers_context_without_moving_or_selecting_even_when_the_words_changed() {
    let mut view = Screen {
        place: Some(PreviewPlace { page: 1, y: 0 }),
        ..Default::default()
    };
    let query = "“The ships reached port”";
    let first = view.find_batch(query.into(), 0, 1, 2, false, vec![sheet(1, "The boats reached port.")]);
    assert!(first.review && !first.done);
    assert!(
        first.hits.is_empty(),
        "F3 must not take an approximate hit before later exact matches"
    );
    let second = view.find_batch(
        query.into(),
        1,
        2,
        2,
        false,
        vec![sheet(2, "East. The ships reached port. West. The ships reached port.")],
    );
    assert!(second.done && second.review && second.notice.is_none());
    assert_eq!(second.hits.len(), 3);
    assert_eq!(second.hits[2].place.page, 1);
    assert!(second.hits[2].snippet.contains("Approximate"));
    assert!(second.hits[2].snippet.contains("The boats reached port"));
    assert!(
        second.hits[..2]
            .iter()
            .all(|hit| hit.snippet.contains("Exact") && hit.place.page == 2)
    );
    assert_ne!(second.hits[0].snippet, second.hits[1].snippet);
    assert!(second.hits[0].rects != second.hits[1].rects);
    assert_eq!(view.place.unwrap().page, 1);
    assert!(view.selection.is_none());
    let near = view.find_batch(query.into(), 0, 1, 1, false, vec![sheet(1, "The boats reached port.")]);
    assert!(near.notice.is_none() && near.hits.len() == 1);
    assert!(near.hits[0].snippet.contains("Approximate"));
    view.find_batch(query.into(), 0, 1, 2, false, vec![sheet(1, "The boats reached port.")]);
    let missing = view.find_batch(query.into(), 0, 1, 1, false, vec![sheet(1, "No sign of land.")]);
    assert!(missing.hits.is_empty());
    assert_eq!(missing.notice, Some(word("quote-missing", &[])));
    let unread = view.find_batch(query.into(), 0, 1, 1, false, vec![]);
    assert_ne!(unread.notice, missing.notice);
}

#[test]
fn a_quotation_can_cross_a_find_batch_but_not_a_gap_or_a_query_change() {
    let query = "“The ships reached port”";
    let mut view = Screen::default();
    let first = sheet(2, "12\nÉté. The ships\n");
    let expected = text_rects(first.1.as_ref().unwrap(), 8, 17);
    let batch = view.find_batch(query.into(), 0, 2, 3, false, vec![sheet(1, "Preface"), first]);
    assert!(batch.hits.is_empty());
    let last = view.find_batch(query.into(), 2, 3, 3, false, vec![sheet(3, "13\nreached port.")]);
    assert!(last.review && last.done && last.notice.is_none());
    assert_eq!(last.hits.len(), 1);
    let hit = &last.hits[0];
    assert!(hit.snippet.contains("PDF pages 2–3") && hit.snippet.contains("Exact"));
    assert_eq!(hit.place.page, 2);
    assert_eq!(hit.rects, expected);
    assert!(!hit.rects.is_empty());
    let gap = view.find_batch(
        query.into(),
        0,
        3,
        3,
        false,
        vec![sheet(1, "The ships"), sheet(3, "reached port.")],
    );
    assert!(gap.hits.is_empty() && gap.notice.is_some());
    view.find_batch("“another query”".into(), 0, 1, 2, false, vec![sheet(1, "The ships")]);
    let changed = view.find_batch(query.into(), 1, 2, 2, false, vec![sheet(2, "reached port.")]);
    assert!(changed.hits.is_empty());
    assert_eq!(changed.notice, Some(word("preview-find-incomplete", &[])));
}

#[test]
fn find_reads_scanned_pages_on_request_and_remembers_their_words() {
    let mut view = Screen::default();
    view.scans.readable = true;
    let scan = |page, text: &str| (sheet(page, "").0, Some(jobs::recognized(text.into())));
    let first = view.find_batch("tide".into(), 0, 2, 4, false, vec![sheet(1, "Tide"), sheet(2, "")]);
    assert!(first.scans.is_none());
    let last = view.find_batch("tide".into(), 2, 4, 4, false, vec![sheet(3, ""), sheet(4, "Moon")]);
    assert_eq!(last.scans.as_deref(), Some("Read 2 Scanned Pages"));

    // Again from the first page. Each scan is a batch of its own.
    assert_eq!(view.scans.batch(0, 2), (1, false));
    let first = view.find_batch("tide".into(), 0, 1, 4, true, vec![sheet(1, "Tide")]);
    assert_eq!(first.reading.as_deref(), Some("Reading scanned page 1 of 2…"));
    assert_eq!(view.scans.batch(1, 3), (2, true));
    let read = view.find_batch("tide".into(), 1, 2, 4, true, vec![scan(2, "The low tide")]);
    assert_eq!((read.hits.len(), read.hits[0].place.page), (1, 2));
    assert_eq!(read.reading.as_deref(), Some("Reading scanned page 2 of 2…"));
    // The third page took too long: it is named, and not offered again.
    assert_eq!(view.scans.batch(2, 4), (3, true));
    view.find_batch("tide".into(), 2, 3, 4, true, vec![]);
    let last = view.find_batch("tide".into(), 3, 4, 4, true, vec![sheet(4, "Moon")]);
    assert!(last.done && last.scans.is_none() && last.reading.is_none());
    assert_eq!(last.notice.as_deref(), Some("Couldn’t search PDF page 3"));

    // The next search needs no recognition for the page already read.
    let again = view.find_batch("low".into(), 0, 2, 4, false, vec![sheet(1, "Tide"), sheet(2, "")]);
    assert_eq!(again.hits.len(), 1);
    let last = view.find_batch("low".into(), 2, 4, 4, false, vec![sheet(3, ""), sheet(4, "Moon")]);
    assert!(last.scans.is_none());
    assert_eq!(last.notice.as_deref(), Some("Couldn’t search PDF page 3"));
}

#[test]
fn each_match_shows_the_sentence_around_it() {
    let mut hits = vec![];
    let page = printed("The foghorn failed.\nNobody heard the foghorn\nin March.");
    find_page("foghorn", 1, &page, &mut hits);
    let shown: Vec<_> = hits.iter().map(|hit| hit.snippet.trim()).collect();
    assert_eq!(shown, ["The foghorn failed.", "Nobody heard the foghorn in March."]);
}

#[test]
fn the_sentence_with_the_found_words_reads_as_one() {
    let places = |raw: &str, words: &[&str]| -> Vec<_> {
        let place = |word: &&str| {
            let at = raw[..raw.find(word).unwrap()].chars().count();
            at..at + word.chars().count()
        };
        words.iter().map(place).collect()
    };
    let read = |words: Vec<PreviewWords>| -> String {
        let read = |words: PreviewWords| {
            if words.found {
                format!("[{}]", words.text)
            } else {
                words.text
            }
        };
        words.into_iter().map(read).collect()
    };
    let shown = |raw: &str, words: &[&str]| read(sentence(raw, &places(raw, words), &[]));
    // Lines and a divided word join, and only its own sentence is shown.
    assert_eq!(
        shown(
            "It was calm. The tidal chan-\nnels moved after a storm. We left.",
            &["tidal", "storm"]
        ),
        "The [tidal] channels moved after a [storm]."
    );
    // Words apart on the page bring their own sentences.
    assert_eq!(
        shown(
            "Reeds held the bank. Nothing moved. Storms cut the shore.",
            &["Reeds", "shore"]
        ),
        "[Reeds] held the bank. Storms cut the [shore]."
    );
    // A word that another field explains is marked there, but brings no sentence of its own.
    let page = "Reeds held the bank after storms. Later storms cut the shore.";
    assert_eq!(
        read(sentence(
            page,
            &places(page, &["bank"]),
            &places(page, &["storms", "shore"])
        )),
        "Reeds held the [bank] after [storms]."
    );
    // A page without punctuation is cut between words.
    let long = format!("{}tidal {}", "word ".repeat(80), "more ".repeat(80));
    let cut = shown(&long, &["tidal"]);
    assert!(
        cut.starts_with("… word ") && cut.contains(" [tidal] more ") && cut.ends_with("more …"),
        "{cut}"
    );
    assert!(cut.chars().count() < SENTENCE + 10, "{cut}");
    assert_eq!(shown("Größe der Flut. Ende.", &["Flut"]), "Größe der [Flut].");
    // A shortened word ends no sentence.
    assert_eq!(
        shown(
            "We agree. Vale et al. The banks in Fig. 3A held, as J. Marsh wrote. Then ice.",
            &["banks"]
        ),
        "Vale et al. The [banks] in Fig. 3A held, as J. Marsh wrote."
    );
    assert_eq!(
        shown(
            "It rained. Readers by a west window (e.g. Norway; Vale et al. 2016) read for lon-\nger. Dusk came.",
            &["west window", "lon"]
        ),
        "Readers by a [west window] (e.g. Norway; Vale et al. 2016) read for [lon]ger."
    );
}

#[test]
fn selecting_across_columns_keeps_both_ends_and_disjoint_geometry() {
    let mut page = sheet(9, "").0;
    page.rotation = 90;
    let a = rect(10, 700000, 100, 100);
    let b = rect(350000, 20, 100, 100);
    let mut text = printed("αβ");
    text.runs.clear();
    for (start, rect) in (0..).zip([a, b]) {
        text.chars[start as usize].rect = Some(rect);
        text.runs.push(PreviewRun {
            start,
            end: start + 1,
            rect,
        });
    }
    let select = drag(Mode::Text, (9, b.left, b.top), (9, a.left, a.top));
    let hit = quote_hit(9, &text, "αβ", false).unwrap();
    let selected = select_pages(1, &select, &[(page, Some(text))]).unwrap();
    assert_eq!(selected.text, "αβ");
    assert_eq!(selected.rects[0].rects, [a, b]);
    assert_eq!(hit.rects, [a, b]);
}

#[test]
fn verified_quotes_count_expanded_letters_but_highlight_whole_pdf_characters() {
    let hit = |content: &str, quote: &str| quote_hit(1, &printed(content), quote, true);
    assert!(hit("ﬁ f", "f").is_none());
    assert!(hit("ﬁ", "i").is_none());
    let fish = hit("a ﬁsh", "fish").unwrap();
    assert_eq!((fish.rects[0].left, fish.rects[0].right), (20000, 50000));
    assert!(hit("1990\u{2}1995", "1990- 1995").is_some());
}

#[test]
fn a_quotation_over_two_pages_leaves_out_the_printed_page_number() {
    let page = |n, label: &str, content: &str| {
        let mut sheet = sheet(n, content);
        sheet.0.label = Some(label.into());
        for (i, c) in (0..).zip(&mut sheet.1.as_mut().unwrap().chars) {
            c.rect = Some(rect(i * 10000, 0, 10000, 10000));
        }
        sheet
    };
    let select = drag(Mode::Text, (1, 5000, 5000), (2, 145000, 5000));
    let selection =
        |first: &str, second: &str| select_pages(1, &select, &[page(1, "387", first), page(2, "388", second)]).unwrap();
    let read = |first: &str, second: &str| selection(first, second).text;
    assert_eq!(
        read("The tide\r\n– 387 –\r\n", "388\r\nturned late."),
        "The tide\nturned lat"
    );
    // Nothing of a page that holds only its number.
    let only = selection("387", "388 nights\r\nmore");
    assert_eq!((only.text.as_str(), only.first, only.last), ("388 nights mor", 2, 2));
    // One sign or brackets may be the text's own.
    assert_eq!(
        read("The change was\r\n−387", "388\r\nper cent late."),
        "The change was −387\nper cent l"
    );
    assert_eq!(
        read("As in\r\n(387)", "388\r\nit turned late."),
        "As in (387)\nit turned"
    );
    // A number that isn't the page's own stays.
    assert_eq!(
        read("The tide of\r\n1204", "nights was the one"),
        "The tide of 1204\nnights was the"
    );
}

#[test]
fn transcript_requires_the_exact_words_even_for_a_single_letter() {
    let mut view = Screen::default();
    for (expected, accepted) in [("I", true), ("It", false), ("", false)] {
        let mut select = drag(Mode::Text, (1, 5000, 6000), (1, 5000, 6000));
        select.expected = Some(expected.into());
        let answer = view.selected(1, &select, vec![sheet(1, "It rises")]);
        assert_eq!(matches!(answer, Reply::Empty {}), accepted);
        assert_eq!(view.selection.is_some(), accepted);
        assert_eq!(view.selection_unresolved, !accepted);
    }
}

#[test]
fn a_click_selects_the_word_or_line_under_it_and_nothing_on_blank_paper() {
    let pages = [sheet(1, "It isn't pier 35.\nÉté clair")];
    let select = |mode, (x, y), (u, v)| select_pages(1, &drag(mode, (1, x, y), (1, u, v)), &pages).unwrap();
    let click = |mode, at| select(mode, at, at).text;
    assert_eq!(click(Mode::Word, (55_000, 6_000)), "isn't");
    assert_eq!(click(Mode::Word, (105_000, 6_000)), "pier");
    assert_eq!(click(Mode::Word, (5_000, 26_000)), "Été");
    assert_eq!(click(Mode::Line, (105_000, 6_000)), "It isn't pier 35.");
    assert_eq!(
        select(Mode::Word, (105_000, 6_000), (55_000, 26_000)).text,
        "pier 35. Été clair"
    );
    // A click on the space means the nearest word, and the margin means none.
    assert_eq!(click(Mode::Word, (24_000, 6_000)), "It");
    assert!(select(Mode::Word, (400_000, 6_000), (400_000, 6_000)).rects.is_empty());
    assert!(
        select(Mode::Line, (400_000, 400_000), (400_000, 400_000))
            .rects
            .is_empty()
    );
}

#[test]
fn expanding_a_passage_keeps_the_second_pdf() {
    let root = crate::test_support::scratch().unwrap();
    let bib = root.path().join("two.bib");
    std::fs::write(&bib, "@book{two,title={Two},file={:main.pdf:PDF;:other.pdf:PDF}}").unwrap();
    std::fs::write(root.path().join("main.pdf"), b"%PDF-1.7\nfirst").unwrap();
    std::fs::write(root.path().join("other.pdf"), b"%PDF-1.7\nother").unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine.open_file_id(&bib, &cancel).unwrap();
    let target = |attachment| PreviewTarget::Item {
        item: ItemSelector::Key("two".into()),
        attachment,
    };
    let (main, _, _) = engine.preview_snapshot(target(None), &cancel).unwrap();
    let item = main.reference.unwrap();
    let index = ibis_core::search::SnapshotIndex::new(engine.snapshot().unwrap());
    let mut content = ibis_core::search::SearchContent::default();
    let sentence = "Nesting gulls shelter from winter storms.";
    for (name, pages) in [
        ("main.pdf", &["Gulls nest here."][..]),
        ("other.pdf", &["Title", "Preface", sentence][..]),
    ] {
        let path = main.path.with_file_name(name);
        let key = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
        content.add_pdf(item.clone(), key.as_str(), pages, Some(1), None);
    }
    let target = || PreviewTarget::Item {
        item: ItemSelector::Id(item.clone()),
        attachment: None,
    };
    for approximate in [false, true] {
        let mut peek = target();
        let suggested = approximate.then(|| {
            let mut passage = Passage::sentence(sentence).unwrap();
            passage.source = Some((main.attachments[1].id.clone(), Some(3)));
            passage
        });
        let (passage, similar) = peek.locate_passage(suggested, || index.passage(sentence, &item, &content, &|| false));
        assert_eq!(similar, approximate);
        let passage = passage.unwrap();
        assert_eq!(passage.source, Some((main.attachments[1].id.clone(), Some(3))));
        let (source, revision, _) = engine.preview_snapshot(peek, &cancel).unwrap();
        assert_eq!(source.identity, main.attachments[1].id);
        let text = printed(sentence);
        let hit = passage_hit(passage.source.as_ref().unwrap().1.unwrap(), &text, &passage).unwrap();
        let issued = IssuedAnchor {
            item: item.clone(),
            picker: 8,
            attachment: source.selected,
            anchor: PreviewAnchor {
                revision,
                place: hit.place,
                hit: Some(hit),
                quote: None,
            },
            sought: None,
            similar,
        };
        let mut reader = target();
        let expanded = issued.handoff(&mut reader, 8, &issued.anchor).unwrap();
        assert_eq!(expanded.similar, approximate);
        assert_eq!(expanded.anchor.hit.unwrap().place.page, 3);
        let (opened, revision, _) = engine.preview_snapshot(reader, &cancel).unwrap();
        assert_eq!(opened.identity, source.identity);
        assert_eq!(revision, issued.anchor.revision);
    }
}

#[test]
fn an_invisible_word_in_a_drag_is_never_quoted() {
    let mut page = sheet(1, "Both lines\nread clearly");
    let request = drag(Mode::Text, (1, 5000, 5000), (1, 115000, 25000));
    let selected = |p| select_pages(1, &request, &[p]);
    assert_eq!(selected(page.clone()).unwrap().text, "Both lines read clearly");
    let mut overlap = page.clone();
    let chars = &mut overlap.1.as_mut().unwrap().chars;
    chars[1].rect = chars[0].rect;
    assert!(selected(overlap).is_err());
    page.1.as_mut().unwrap().chars[3].rect = None;
    assert!(selected(page).is_err());
}

#[test]
fn printing_outlives_the_view_until_the_consumer_releases_its_copy() {
    use super::super::{PRINT_FILE, stage_print};
    let mut readers = Readers::default();
    let PreviewResult::Print(owner) = stage_print(b"%PDF-Invented", &Cancellation::default()).unwrap() else {
        panic!()
    };
    let path = owner.path().join(PRINT_FILE);
    let pool = PreviewPool::new(PathBuf::new()).unwrap();
    let mut session = pool.session(&Engine::new().unwrap());
    readers.views.insert(1, (session.view().unwrap(), Screen::default()));
    readers.session = Some(session);
    readers.prints.insert(1, (2, owner));
    readers.close(1);
    readers.release(1, 3);
    Engine::new().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"%PDF-Invented");
    readers.release(1, 2);
    assert!(!path.exists());
}
