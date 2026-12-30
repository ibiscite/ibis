//! What one version of a document leaves behind for the next one never shows:
//! after every edit the document reads as if it were written from nothing.
use ibis_core::contract::*;
use ibis_csl::{Cluster, Formatter, ResolvedOutput};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

/// Few names, titles and years, so references often look alike and an edit
/// changes how others are told apart.
fn library(rng: &mut Rng, works: usize) -> Snapshot {
    let records = (0..works).map(|index| {
        let people = |rng: &mut Rng| -> Vec<Value> {
            (0..=rng.below(4))
                .map(|_| json!({"family": rng.of(&["Taylor", "Moreau", "de Vries"]), "given": rng.of(&["Avery", "Ada", "B. J."])}))
                .collect()
        };
        let mut csl = json!({
            "type": rng.of(&["book", "chapter", "article-journal", "legal_case", "webpage"]),
            "title": format!("{} {}", rng.of(&["Signals", "Atlas", "The quiet river"]), index / 2),
            "issued": {"date-parts": [[2000 + rng.below(2)]]},
            "container-title": "Journal of invented things",
            "page": "11-32",
        });
        if rng.below(8) > 0 {
            csl["author"] = json!(people(rng));
        }
        let record = json!({"id": {"library": LibraryId::digest(b"remember"), "key": format!("w{index}")},
            "csl": csl, "citation_keys": [], "aliases": [], "warnings": [], "identifiers": []});
        LibraryObject::Record(serde_json::from_value(record).unwrap())
    });
    Snapshot::new(records.collect()).unwrap()
}

fn citation(rng: &mut Rng, works: usize) -> Vec<Value> {
    let count = if rng.below(3) == 0 { 2 } else { 1 };
    (0..count)
        .map(|_| {
            let mut item =
                json!({"item": {"library": LibraryId::digest(b"remember"), "key": format!("w{}", rng.below(works))}});
            if rng.below(2) == 0 {
                item["locator"] = json!({"term": "page", "value": format!("{}", 1 + rng.below(3))});
            }
            if rng.below(5) == 0 {
                item["prefix"] = json!([{"text": rng.of(&["see ", "cf. "])}]);
            }
            item
        })
        .collect()
}

fn write(formatter: &Formatter, library: &Snapshot, style: &str, document: &[Vec<Value>]) -> (String, Duration) {
    let output = ResolvedOutput::new(style, None).unwrap();
    let notes = output.writes_notes();
    write_as(formatter, library, &output, notes, document)
}

fn write_as(
    formatter: &Formatter,
    library: &Snapshot,
    output: &ResolvedOutput,
    notes: bool,
    document: &[Vec<Value>],
) -> (String, Duration) {
    let mut items = Vec::new();
    let clusters: Vec<_> = (1u32..)
        .zip(document)
        .map(|(number, cites)| {
            let first = items.len();
            items.extend(cites.iter().cloned());
            Cluster {
                items: (first..items.len()).collect(),
                note: if notes { number } else { 0 },
                unsorted: false,
            }
        })
        .collect();
    let request: CitationRequest =
        serde_json::from_value(json!({"items": items, "strict": true, "output": {"kind": "csl", "style": "apa"}}))
            .unwrap();
    let start = Instant::now();
    let answer = formatter
        .submit_document(library, &request, output, &clusters)
        .and_then(|task| task.wait_document(|_, _| ()));
    (format!("{answer:?}"), start.elapsed())
}

#[test]
fn an_edited_document_reads_as_if_written_from_nothing() {
    let _guard = super::format_test();
    // Author and year, notes, numbers, and author and title.
    for (seed, style) in [
        (77, "apa"),
        (79, "chicago-notes-bibliography"),
        (80, "ieee"),
        (81, "modern-language-association"),
    ] {
        let mut rng = Rng(seed);
        let library = library(&mut rng, 8);
        let mut document: Vec<_> = (0..8).map(|_| citation(&mut rng, 8)).collect();
        let kept = Formatter::new().unwrap();
        for edit in 0..8 {
            let (after, _) = write(&kept, &library, style, &document);
            let (fresh, _) = write(&Formatter::new().unwrap(), &library, style, &document);
            assert_eq!(after, fresh, "{style}, edit {edit}: {document:?}");
            assert!(after.contains("Formatted"), "{style}, edit {edit}: {after}");
            let at = rng.below(document.len());
            match rng.below(3) {
                0 => drop(document.remove(at)),
                1 => document[at] = citation(&mut rng, 8),
                _ => document.insert(at, citation(&mut rng, 8)),
            }
        }
    }
}

/// A style of the person's own can do what no published style does.
fn own_style(macros: &str, citation: &str, bibliography: &str) -> ResolvedOutput {
    let xml = format!(
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0"><info><title>Invented</title><id>invented</id><updated>2026-01-01T00:00:00+00:00</updated></info>
{macros}
<citation><layout delimiter="; ">{citation}</layout></citation><bibliography {bibliography}</bibliography></style>"#
    );
    ResolvedOutput::custom("invented", xml.into(), None, None).unwrap()
}

/// Writes each document in turn with one formatter, and each again from nothing.
fn assert_as_from_nothing(style: &ResolvedOutput, documents: &[&[usize]]) {
    let library = library(&mut Rng(9), 8);
    let kept = Formatter::new().unwrap();
    for (version, works) in documents.iter().enumerate() {
        let document: Vec<_> = works
            .iter()
            .map(|work| vec![json!({"item": {"library": LibraryId::digest(b"remember"), "key": format!("w{work}")}})])
            .collect();
        let (after, _) = write_as(&kept, &library, style, false, &document);
        let (fresh, _) = write_as(&Formatter::new().unwrap(), &library, style, false, &document);
        assert!(after.contains("Formatted"), "version {version}: {after}");
        assert_eq!(after, fresh, "version {version}");
    }
}

#[test]
fn numbers_that_count_down_stay_so() {
    let _guard = super::format_test();
    for key in [r#"variable="citation-number""#, r#"macro="number""#] {
        let style = own_style(
            r#"<macro name="number"><text variable="citation-number"/></macro>"#,
            r#"<text variable="citation-number"/>"#,
            &format!(r#"><sort><key {key} sort="descending"/></sort><layout><text variable="title"/></layout>"#),
        );
        assert_as_from_nothing(&style, &[&[0, 2], &[0, 2], &[0, 2, 4], &[2, 0, 4]]);
    }
}

#[test]
fn a_number_written_with_a_character_code_is_still_a_number() {
    let _guard = super::format_test();
    for hyphen in ["&#45;", "&#x2D;"] {
        let style = own_style(
            "",
            &format!(r#"<text variable="citation{hyphen}number"/>"#),
            &format!(
                r#"><layout><text variable="citation{hyphen}number" suffix=". "/><text variable="title"/></layout>"#
            ),
        );
        assert_as_from_nothing(&style, &[&[0, 2, 4], &[0, 4, 2], &[4, 2]]);
    }
}

/// The processor drops space before the style; without that, a locale inside
/// it is the first thing its parser takes for a whole file.
#[test]
fn a_style_file_that_starts_with_a_space_is_read_whole() {
    let _guard = super::format_test();
    let number = r#"<text variable="citation-number" suffix=". "/>"#;
    for start in [" ", "\n\t"] {
        let xml = format!(
            r#"{start}<style xmlns="http://purl.org/net/xbiblio/csl" class="in-text" version="1.0"><info><title>Invented</title><id>invented</id><updated>2026-01-01T00:00:00+00:00</updated></info><locale xml:lang="en"/><citation><layout delimiter="; ">{number}</layout></citation><bibliography><layout>{number}<text variable="title"/></layout></bibliography></style>"#
        );
        let style = ResolvedOutput::custom("invented", xml.into(), None, None).unwrap();
        assert_as_from_nothing(&style, &[&[0, 2, 4], &[0, 4, 2], &[4, 2]]);
    }
}

#[test]
fn an_entry_that_counts_its_books_chapters_counts_them_again() {
    let _guard = super::format_test();
    let types = "book chapter article-journal legal_case webpage";
    for test in ["container-multiple", "container-subsequent"] {
        let style = own_style(
            "",
            r#"<text variable="title"/>"#,
            &format!(
                r#"track-containers="{types}"><layout><text variable="title"/><choose><if {test}="true"><text value=" with others"/></if></choose></layout>"#
            ),
        );
        assert_as_from_nothing(
            &style,
            &[&[0, 1], &[0, 1, 2, 3, 4, 5], &[5, 4, 3, 2, 1, 0], &[5, 6, 7, 0]],
        );
    }
}

/// The end of a range took its delimiter and bold from another date, so from
/// whatever was written before it.
#[test]
fn a_date_range_reads_the_same_whatever_was_written_before_it() {
    let _guard = super::format_test();
    let works = [
        ("range", json!([[2000], [2001]])),
        ("days", json!([[2000, 5, 15], [2001, 3, 6]])),
        ("year", json!([[2000]])),
    ];
    let library = Snapshot::new(
        works
            .into_iter()
            .map(|(key, dates)| {
                LibraryObject::Record(serde_json::from_value(json!({
                "id": {"library": LibraryId::digest(b"remember"), "key": key}, "csl": {"type": "article-journal", "container-title": "Invented Journal", "title": "Signals",
                "author": [{"family": "Moreau", "given": "Ada"}], "issued": {"date-parts": dates}},
                "citation_keys": [], "aliases": [], "warnings": [], "identifiers": []}))
                .unwrap())
            })
            .collect(),
    )
    .unwrap();
    let cite = |key: &str| {
        vec![
            json!({"item": {"library": LibraryId::digest(b"remember"), "key": key}, "locator": {"term": "page", "value": "3"}}),
        ]
    };
    for (style, key, expected) in [
        (
            "biological-journal-of-the-linnean-society",
            "range",
            "(Moreau, 2000–2001",
        ),
        ("nlm-citation-name", "days", "2000 May 15–2001 Mar 6"),
    ] {
        let kept = Formatter::new().unwrap();
        for document in [
            vec![cite(key)],
            vec![cite(key), cite("year")],
            vec![cite("year"), cite(key)],
        ] {
            let (after, _) = write(&kept, &library, style, &document);
            let (fresh, _) = write(&Formatter::new().unwrap(), &library, style, &document);
            assert_eq!(after, fresh, "{style}");
            // One run of text, so in one look.
            assert!(after.contains(expected), "{style}: {after}");
        }
    }
}

#[test]
fn a_changed_style_of_the_same_name_writes_by_its_new_rules() {
    let _guard = super::format_test();
    let library = std::sync::Arc::new(library(&mut Rng(9), 1));
    let formatter = Formatter::new().unwrap();
    let request: CitationRequest = serde_json::from_value(json!({
        "items": [{"item": {"library": LibraryId::digest(b"remember"), "key": "w0"}}],
        "strict": true, "output": {"kind": "csl", "style": "apa"}}))
    .unwrap();
    for term in ["first", "second"] {
        let style = own_style(
            "",
            &format!(r#"<text variable="title" prefix="{term} "/>"#),
            "><layout><text variable=\"title\"/></layout>",
        );
        let task = formatter
            .submit_resolved(
                library.clone(),
                request.clone(),
                &style,
                ibis_core::citable::CitableFields::new,
                ibis_csl::CitationRepresentations::Clipboard,
            )
            .unwrap();
        let text = task.wait().unwrap().text;
        assert!(text.starts_with(term), "{term}: {text}");
    }
}

#[test]
fn one_more_citation_costs_its_own_work() {
    let _guard = super::format_test();
    let mut rng = Rng(5);
    let library = library(&mut rng, 40);
    let mut document: Vec<_> = (0..80).map(|_| citation(&mut rng, 40)).collect();
    let formatter = Formatter::new().unwrap();
    let (_, nothing) = write(&formatter, &library, "apa", &document);
    document.insert(40, citation(&mut rng, 40));
    let (answer, one) = write(&formatter, &library, "apa", &document);
    assert!(answer.contains("Formatted"), "{answer}");
    assert!(one * 2 < nothing, "{one:?} for one more, {nothing:?} from nothing");
}
