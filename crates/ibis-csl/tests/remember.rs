#![cfg(test)]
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
    let notes = Formatter::style_writes_notes(style).unwrap();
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
        serde_json::from_value(json!({"items": items, "strict": true, "output": {"kind": "csl", "style": style}}))
            .unwrap();
    let output = ResolvedOutput::new(style, None).unwrap();
    let start = Instant::now();
    let answer = formatter
        .submit_document(library, &request, &output, &clusters)
        .and_then(|task| task.wait_document(|_, _| ()));
    (format!("{answer:?}"), start.elapsed())
}

#[test]
fn an_edited_document_reads_as_if_written_from_nothing() {
    for (seed, style) in [
        "apa",
        "chicago-author-date",
        "chicago-notes-bibliography",
        "ieee",
        "modern-language-association",
        "nature",
    ]
    .into_iter()
    .enumerate()
    {
        let mut rng = Rng(seed as u64 + 77);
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

#[test]
fn one_more_citation_costs_its_own_work() {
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
