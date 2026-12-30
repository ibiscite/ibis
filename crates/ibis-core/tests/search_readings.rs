//! Deterministic author readings, exercised through SnapshotIndex.
#![cfg(test)]
use std::sync::Arc;

use ibis_core::{
    contract::*,
    search::{MatchField, SnapshotIndex},
};
use serde_json::{Value, json};

fn record(key: &str, csl: Value) -> LibraryObject {
    LibraryObject::Record(Record {
        id: ItemRef {
            library: LibraryId::digest(b"invented kana library"),
            key: key.into(),
        },
        added_at: None,
        csl: serde_json::from_value(csl).unwrap(),
        citation_keys: vec![CitationKey {
            value: key.into(),
            source: CitationKeySource::Bibtex,
        }],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
        parent_missing: false,
    })
}

fn person(key: &str, name: &str) -> LibraryObject {
    record(key, json!({"title": "Invented signals", "author": [{"literal": name}]}))
}

fn snapshot(objects: Vec<LibraryObject>) -> Arc<Snapshot> {
    Arc::new(Snapshot::new(objects).unwrap())
}

fn keys(index: &SnapshotIndex, query: &str) -> Vec<String> {
    index
        .search(query, 20, None, &|| false)
        .unwrap()
        .iter()
        .map(|hit| hit.item.object.id().key.clone())
        .collect()
}

#[test]
fn hangul_authors_match_their_romanised_names() {
    let source = snapshot(vec![
        record(
            "author",
            json!({"title": "Invented river study", "author": [{"family": "나무", "given": "하나"}]}),
        ),
        record(
            "title",
            json!({"title": "나무 하나", "author": [{"family": "Example"}]}),
        ),
        record(
            "mixed",
            json!({"title": "Invented bridge survey", "author": [{"family": "나무", "given": "Han"}]}),
        ),
    ]);
    let index = SnapshotIndex::new(source.clone());
    let hits = index.search("a:\"namu hana\"", 10, None, &|| false).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].item.object.id().key, "author");
    assert_eq!(hits[0].matched, [MatchField::Author]);
    assert!(!hits[0].typo && !hits[0].partial);
    assert_eq!(keys(&index, "a:namu"), ["author"]);
    assert!(keys(&index, "t:namu").is_empty());
    assert_eq!(index.snapshot().fingerprints(), source.fingerprints());
}

#[test]
fn hangul_readings_share_nfc_nfd_and_romanised_author_queries() {
    let index = SnapshotIndex::new(snapshot(vec![
        person(
            "nfd",
            "\u{1100}\u{1175}\u{11B7} \u{1107}\u{1169}\u{11A8}\u{1102}\u{1161}\u{11B7}",
        ),
        person("latin", "Gim Boknam"),
    ]));
    for query in ["a:\"gim boknam\"", "a:\"김 복남\""] {
        let mut found = keys(&index, query);
        found.sort();
        assert_eq!(found, ["latin", "nfd"], "{query}");
    }
}

#[test]
fn greek_authors_match_their_latin_spelling_both_ways() {
    let index = SnapshotIndex::new(snapshot(vec![
        record(
            "greek",
            json!({"title": "Invented harbour lights", "author": [{"family": "Παπαδόπουλος", "given": "Θεόδωρος"}]}),
        ),
        person("latin", "Eleni Georgiou"),
    ]));
    assert_eq!(keys(&index, "Papadopoulos"), ["greek"]);
    assert_eq!(keys(&index, "a:theodoros"), ["greek"]);
    assert_eq!(keys(&index, "a:Γεωργίου"), ["latin"]);
}

#[test]
fn kana_width_script_and_composed_voicing_share_author_readings() {
    // Family first, one space between name parts; kana-only literal names too.
    for (family, given) in [
        ("かざね", "しゅう"),
        ("カザネ", "シュウ"),
        ("ｶｻﾞﾈ", "ｼｭｳ"),
        ("かさ\u{3099}ね", "しゅう"),
    ] {
        let source = snapshot(vec![record(
            "source",
            json!({
                "title": "Invented observations", "author": [{"family": family, "given": given}]
            }),
        )]);
        let original = serde_json::to_value(source.as_ref()).unwrap();
        let index = SnapshotIndex::new(source.clone());
        for query in [
            "kazane shuu",
            "a:kazane a:shuu",
            "a:\"kazane shuu\"",
            "かざね",
            "カザネ",
            "ｶｻﾞﾈ",
        ] {
            let hits = index.search(query, 10, None, &|| false).unwrap();
            assert_eq!(hits.len(), 1, "{family}: {query}");
            assert_eq!(hits[0].matched, [MatchField::Author]);
            assert!(!hits[0].typo && !hits[0].partial, "{query}");
        }
        assert!(keys(&index, "t:kazane").is_empty());
        assert!(keys(&index, "k:kazane").is_empty());
        // Search cannot alter original names, CSL, keys, aliases or fingerprints.
        assert_eq!(serde_json::to_value(index.snapshot().as_ref()).unwrap(), original);
    }
}

#[test]
fn kana_romaji_and_kanji_queries_agree_through_one_reading() {
    // Romaji names are found by a kana query read the same way; Han has no reading.
    let index = SnapshotIndex::new(snapshot(vec![
        record(
            "romaji",
            json!({"title": "Invented tides", "author": [{"family": "Kazane", "given": "Shuu"}]}),
        ),
        record(
            "kana",
            json!({"title": "Invented shores", "author": [{"family": "かざね", "given": "しゅう"}]}),
        ),
        record(
            "han",
            json!({"title": "Invented cliffs", "author": [{"family": "風音", "given": "しゅう"}]}),
        ),
        record(
            "titled",
            json!({"title": "Kazane", "author": [{"literal": "Invented Collective"}]}),
        ),
    ]));
    for query in ["kazane", "かざね", "カザネ", "ｶｻﾞﾈ", "a:かざね", "かざね しゅう", "かざ"] {
        let mut found = keys(&index, query);
        found.retain(|key| key != "titled");
        found.sort();
        assert_eq!(found, ["kana", "romaji"], "{query}");
    }
    // A phrase reads as its romaji does, in the order the name is written.
    assert_eq!(keys(&index, "a:\"かざね しゅう\""), keys(&index, "a:\"kazane shuu\""));
    // A reading is matched in names only, and a kanji name only as written.
    assert!(!keys(&index, "かざね").contains(&"titled".to_string()));
    assert!(keys(&index, "t:かざね").is_empty());
    assert_eq!(keys(&index, "風音"), ["han"]);
    let hits = index.search("かざね", 10, None, &|| false).unwrap();
    assert!(
        hits.iter()
            .all(|hit| hit.matched == [MatchField::Author] && !hit.typo && !hit.partial)
    );
}

#[test]
fn aliases_keep_person_boundaries_and_field_hints() {
    let index = SnapshotIndex::new(snapshot(vec![record(
        "people",
        json!({
            "title": "Invented observations", "container-title": "Invented journal",
            "author": [{"family": "かざね", "given": "しゅう"}, {"family": "みやの", "given": "りか"}]
        }),
    )]));
    for query in ["a:kazane a:rika", "a:\"kazane shuu\"", "a:\"miyano rika\""] {
        assert_eq!(keys(&index, query), ["people"], "{query}");
    }
    for query in [
        "a:\"shuu miyano\"",
        "a:\"みやのりか kazane\"",
        "t:kazane",
        "j:rika",
        "k:kazane",
    ] {
        assert!(keys(&index, query).is_empty(), "{query}");
    }
}

#[test]
fn original_keys_and_exact_titles_outrank_readings() {
    let index = SnapshotIndex::new(snapshot(vec![
        person("author", "かざね"),
        person("kazane", "りか"),
        record("title", json!({"title": "Kazane"})),
        record("かな", json!({"title": "Invented", "author": [{"literal": "りか"}]})),
    ]));
    assert_eq!(keys(&index, "kazane"), ["kazane", "title", "author"]);
    assert_eq!(keys(&index, "a:kazane"), ["author"]);
    assert_eq!(keys(&index, "かな")[0], "かな");
    // A kana citation key never acquires a romanised alias or an exact-key score.
    assert!(keys(&index, "kana").is_empty());
    let hits = index.search("kazane", 10, None, &|| false).unwrap();
    assert_eq!(hits[0].matched, [MatchField::Citekey]);
    assert_eq!(hits[1].matched, [MatchField::Title]);
    assert_eq!(hits[2].matched, [MatchField::Author]);
}

#[test]
fn unsupported_scripts_spellings_and_oversized_names_get_no_reading() {
    // Unsupported readings keep the original searchable spelling.
    for name in [
        "山田",
        "王",
        "김山",
        "김かな",
        "山田かな",
        "かなゝ",
        "ティナ",
        "ゃの",
        "かっ",
        "っあ",
        "ーかな",
        &"か".repeat(257),
    ] {
        let index = SnapshotIndex::new(snapshot(vec![person("unsupported", name)]));
        for query in [
            "a:yamada", "a:wang", "a:gim", "a:kana", "a:tina", "a:yano", "a:ka", "a:a",
        ] {
            assert!(keys(&index, query).is_empty(), "{name}: {query}");
        }
    }
    let index = SnapshotIndex::new(snapshot(vec![person("bounded", &"か".repeat(256))]));
    assert_eq!(keys(&index, &format!("a:\"{}\"", "ka".repeat(256))), ["bounded"]);
    let index = SnapshotIndex::new(snapshot(vec![record(
        "fields",
        json!({"title": "かざね", "keyword": "かざね"}),
    )]));
    assert!(keys(&index, "kazane").is_empty());
}
