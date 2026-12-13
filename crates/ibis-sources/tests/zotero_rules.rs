//! Zotero rules carried over from the earlier Web API mapper: refreshes never
//! publish partial libraries, attachment details stay private, malformed items
//! cannot change their neighbours, and diagnostics never copy field labels.
//! Invented API responses only; no Zotero process or library is used.
#![cfg(test)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ibis_core::contract::{LibraryId, LibraryObject, Record};
use ibis_core::search::SnapshotIndex;
use ibis_sources::zotero::{self, ZoteroItem};
use ibis_sources::zotero_local::api::{Response, Transport, TransportError};
use ibis_sources::zotero_source::{LiveError, ZoteroError, ZoteroSource};
use ibis_sources::{LoadedLibrary, WarningCode};
use serde_json::{Value, json};

// --- an invented Zotero 10 local API ------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    /// The inventory declares this many results, whatever it lists.
    InventoryTotal(usize),
    /// The first item request returns only this many of its rows.
    ShortFirstBatch(usize),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Requests {
    total: usize,
    payloads: usize,
    items: usize,
}

struct Api {
    requests: Requests,
    rows: BTreeMap<String, Vec<Vec<u8>>>,
    versions: BTreeMap<String, u64>,
    inventory: Vec<u8>,
    version: u64,
    fault: Fault,
}

impl Api {
    fn new(rows: impl IntoIterator<Item = Value>) -> Self {
        let mut bodies = BTreeMap::<String, Vec<Vec<u8>>>::new();
        let mut versions = BTreeMap::new();
        for row in rows {
            let key = row["key"].as_str().unwrap().to_owned();
            versions.insert(key.clone(), row["version"].as_u64().unwrap());
            bodies.entry(key).or_default().push(serde_json::to_vec(&row).unwrap());
        }
        Self {
            requests: Requests::default(),
            rows: bodies,
            inventory: serde_json::to_vec(&versions).unwrap(),
            versions,
            version: 1,
            fault: Fault::None,
        }
    }

    fn edit(&mut self, key: &str, title: &str, version: u64) {
        let body = &mut self.rows.get_mut(key).unwrap()[0];
        let mut row: Value = serde_json::from_slice(body).unwrap();
        row["version"] = json!(version);
        row["data"]["version"] = json!(version);
        row["data"]["title"] = json!(title);
        row["data"]["dateModified"] = if version == 1 {
            json!("2026-10-26T12:00:00Z")
        } else {
            json!("2026-10-26T12:01:00Z")
        };
        *body = serde_json::to_vec(&row).unwrap();
        self.version = version;
        *self.versions.get_mut(key).unwrap() = version;
        self.inventory = serde_json::to_vec(&self.versions).unwrap();
    }

    fn response(&self, body: Vec<u8>, total: usize) -> Response {
        Response {
            status: 200,
            headers: vec![
                ("Zotero-API-Version".into(), "3".into()),
                ("X-Zotero-Version".into(), "10.0".into()),
                ("Zotero-Server-ID".into(), "synthetic-server".into()),
                ("Last-Modified-Version".into(), self.version.to_string()),
                ("Total-Results".into(), total.to_string()),
            ],
            body,
        }
    }
}

impl Transport for Api {
    fn get(&mut self, path: &str) -> Result<Response, TransportError> {
        self.requests.total += 1;
        if path.contains("/collections?") {
            return Ok(self.response(b"[]".to_vec(), 0));
        }
        if path.ends_with("format=versions") {
            let total = match self.fault {
                Fault::InventoryTotal(total) => total,
                _ => self.versions.len(),
            };
            return Ok(self.response(self.inventory.clone(), total));
        }
        self.requests.payloads += 1;
        let wanted: Vec<&str> = path
            .split(['?', '&'])
            .find_map(|part| part.strip_prefix("itemKey="))
            .unwrap_or_default()
            .split(',')
            .collect();
        let mut rows: Vec<_> = wanted.iter().flat_map(|key| self.rows.get(*key)).flatten().collect();
        if let Fault::ShortFirstBatch(kept) = self.fault
            && wanted.contains(&key(0).as_str())
        {
            rows.truncate(kept);
        }
        self.requests.items += rows.len();
        let mut body = Vec::with_capacity(rows.iter().map(|row| row.len() + 1).sum::<usize>() + 2);
        body.push(b'[');
        for (index, row) in rows.iter().enumerate() {
            if index > 0 {
                body.push(b',');
            }
            body.extend_from_slice(row);
        }
        body.push(b']');
        Ok(self.response(body, rows.len()))
    }
}

fn key(number: usize) -> String {
    format!("SYN{number:05}")
}

/// One Web API row with the identity fields the live reader requires.
fn row(key: &str, data: Value) -> Value {
    let mut full = json!({"key": key, "version": 1, "dateModified": "2026-10-26T12:00:00Z"});
    full.as_object_mut()
        .unwrap()
        .extend(data.as_object().cloned().unwrap_or_default());
    json!({"key": key, "version": 1, "data": full})
}

fn book(number: usize) -> Value {
    row(
        &key(number),
        json!({"itemType": "book", "title": "Synthetic pagination record"}),
    )
}

#[test]
fn repeat_picker_checks_for_five_thousand_items() {
    let mut api = Api::new((0..5000).map(book));
    let mut source = ZoteroSource::default().with_better_bibtex(false);
    source.refresh(&mut api, false, &|| false).unwrap();
    assert_eq!(std::mem::take(&mut api.requests).total, 103);
    for _ in 0..3 {
        assert!(source.picker_unchanged(&mut api, &|| false).unwrap());
    }
    assert_eq!(
        std::mem::take(&mut api.requests),
        Requests {
            total: 3,
            payloads: 0,
            items: 0,
        }
    );
    source.refresh(&mut api, false, &|| false).unwrap();
    assert_eq!(api.requests.payloads, 0);
    assert_eq!(api.requests.items, 0);
}

fn refresh(api: &mut Api) -> Result<Arc<LoadedLibrary>, ZoteroError> {
    // The default choice is the personal library alone.
    ZoteroSource::default()
        .refresh(api, false, &|| false)
        .map(|mut libraries| libraries.remove(0))
}

fn records(loaded: &LoadedLibrary) -> Vec<&Record> {
    loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        })
        .collect()
}

fn find<'a>(loaded: &'a LoadedLibrary, key: &str) -> &'a Record {
    records(loaded)
        .into_iter()
        .find(|record| record.id.key == key)
        .unwrap_or_else(|| panic!("`{key}` not loaded; warnings: {:?}", loaded.warnings))
}

/// Fixture items, rewritten as rows of the data-only request the live reader
/// makes: the CSL title moves into the item's own `title` field.
fn fixture_rows(file: &str) -> Vec<Value> {
    let path = format!("{}/../../fixtures/zotero/{file}", env!("CARGO_MANIFEST_DIR"));
    let items: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    items
        .into_iter()
        .map(|item| {
            let key = item["key"].as_str().unwrap().to_owned();
            let mut data = item["data"].clone();
            if let Some(title) = item["csljson"]["title"].as_str() {
                data["title"] = json!(title);
            }
            let mut row = row(&key, data);
            row["links"] = item["links"].clone();
            row
        })
        .collect()
}

// --- pagination and declared counts (#263) -------------------------------------------

#[test]
fn a_changed_total_at_one_version_cannot_publish_a_partial_snapshot() {
    let mut api = Api::new((0..51).map(book));
    api.fault = Fault::InventoryTotal(200);
    let result = refresh(&mut api);
    assert!(
        result.is_err(),
        "inconsistent totals must not publish {} synthetic records",
        result.as_ref().map_or(0, |loaded| records(loaded).len())
    );
}

#[test]
fn a_short_page_never_publishes_a_snapshot_with_missing_items() {
    let mut api = Api::new((0..51).map(book));
    api.fault = Fault::ShortFirstBatch(20);
    assert!(refresh(&mut api).is_err());
}

#[test]
fn consistent_pages_publish_every_item() {
    let loaded = refresh(&mut Api::new((0..51).map(book))).unwrap();
    assert_eq!(records(&loaded).len(), 51);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
}

// --- attachments (#573) ------------------------------------------------------------------

#[test]
fn parents_load_and_child_attachments_are_not_records() {
    let loaded = refresh(&mut Api::new(fixture_rows("attachments.json"))).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let keys: Vec<_> = records(&loaded).iter().map(|record| record.id.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "SYN00001", "SYN00002", "SYN00003", "SYN00004", "SYN00005", "SYN00006", "SYN00007"
        ],
        "the child attachment item is still not a reference"
    );
    assert_eq!(find(&loaded, "SYN00001").csl["title"], "Synthetic article with a PDF");
}

#[test]
fn hostile_attachment_links_keep_the_reference() {
    let loaded = refresh(&mut Api::new(fixture_rows("attachments-hostile.json"))).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(records(&loaded).len(), 6, "one bad link never drops an item");
    for key in ["SYN00101", "SYN00102", "SYN00103", "SYN00104", "SYN00105", "SYN00106"] {
        assert!(find(&loaded, key).csl.contains_key("title"), "{key}");
    }
}

#[test]
fn attachment_details_never_reach_the_public_snapshot() {
    let rows = fixture_rows("attachments-hostile.json");
    assert!(
        rows.iter().any(|row| row["links"]["attachment"]["href"].is_string()),
        "the fixture carries sentinels"
    );
    let loaded = refresh(&mut Api::new(rows)).unwrap();
    let text = serde_json::to_string(&loaded.snapshot).unwrap();
    for sentinel in [
        "SENTINEL",
        "sentinel-user",
        "999999999999",
        "localhost:23119",
        "SYN00112",
    ] {
        assert!(!text.contains(sentinel), "`{sentinel}` leaked into {text}");
    }
}

// --- field warnings and labels (#262, #342) ------------------------------------------------

#[test]
fn arbitrary_field_labels_never_enter_diagnostics_or_public_data() {
    let label = format!("SYNTHETIC_PRIVATE_LABEL\n`日本🌙{}", "x".repeat(4096));
    for value in ["Synthetic value", "{\"date-parts\": [[2021, 2, 31]]}", "unreadable"] {
        let mut item = json!({"key": "SYN00001", "itemType": "book", "title": "Synthetic title"});
        item[&label] = json!(value);
        let item: ZoteroItem = serde_json::from_value(item).unwrap();
        let mapped = zotero::map_item(LibraryId::digest(b"invented"), &item).unwrap();
        assert!(!mapped.warnings.is_empty());
        assert!(!format!("{:?}", mapped.warnings).contains("SYNTHETIC_PRIVATE_LABEL"));
        assert!(
            !serde_json::to_string(&mapped.record)
                .unwrap()
                .contains("SYNTHETIC_PRIVATE_LABEL")
        );

        let mut data = json!({"itemType": "book", "title": "Synthetic title"});
        data[&label] = json!(value);
        let loaded = refresh(&mut Api::new(vec![row("SYN00001", data)])).unwrap();
        assert_eq!(records(&loaded).len(), 1);
        assert!(!loaded.warnings.is_empty());
        for warning in &loaded.warnings {
            assert_eq!(warning.code, WarningCode::Field);
            assert!(!format!("{warning:?}").contains("SYNTHETIC_PRIVATE_LABEL"));
        }
        assert!(
            !serde_json::to_string(&loaded.snapshot)
                .unwrap()
                .contains("SYNTHETIC_PRIVATE_LABEL")
        );
    }
}

#[test]
fn compound_creator_names_are_refused_at_neutral_and_live_boundaries() {
    let data = json!({
        "itemType": "book", "title": "Synthetic title",
        "creators": [{"creatorType": "author", "lastName": ["Synthetic"], "firstName": "Visible"}]
    });
    let mut neutral = data.clone();
    neutral["key"] = json!("SYN00001");
    assert!(serde_json::from_value::<ZoteroItem>(neutral).is_err());
    assert_eq!(
        refresh(&mut Api::new(vec![row("SYN00001", data)])).err(),
        Some(ZoteroError::Live(LiveError::Incomplete))
    );
}

// --- canonical normalization -------------------------------------------------------

#[test]
fn mapping_keeps_canonical_fields_without_a_duplicate_source_item() {
    let item: ZoteroItem = serde_json::from_value(json!({
        "key": "SYN00001", "itemType": "book", "title": "  Été <I>日本🌙</I> & < 0.05  ",
        "series": "  <b >Synthetic</b>  ", "abstractNote": "  Synthetic abstract  ",
        "extra": "  Synthetic extra\n"
    }))
    .unwrap();
    let mapped = zotero::map_item(LibraryId::digest(b"invented"), &item).unwrap();
    assert!(mapped.warnings.is_empty(), "{:?}", mapped.warnings);
    assert_eq!(mapped.record.id.key, "SYN00001");
    assert_eq!(
        serde_json::to_value(&mapped.record.csl).unwrap(),
        json!({
            "type": "book", "title": "Été <i>日本🌙</i> &amp; &lt; 0.05",
            "collection-title": "  <b >Synthetic</b>  ",
            "abstract": "  Synthetic abstract  ", "note": "  Synthetic extra\n"
        })
    );
    assert!(serde_json::to_value(&mapped.record).unwrap().get("raw").is_none());
}

// --- malformed payloads -----------------------------------------------------------------------

#[test]
fn malformed_neutral_payload_roots_are_refused() {
    for value in [json!(null), json!([]), json!({}), json!(false), json!(0), json!("bad")] {
        assert!(serde_json::from_value::<ZoteroItem>(value).is_err());
    }
}

#[test]
fn duplicate_api_rows_cannot_publish_an_ambiguous_identity() {
    assert_eq!(
        refresh(&mut Api::new(vec![book(0), book(0)])).err(),
        Some(ZoteroError::Live(LiveError::Changing))
    );
}

// --- Zotero 10 source-to-search baseline ------------------------------------------------

const BENCH_KEY: &str = "SYN00000";
const BENCH_ORIGINAL: &str = "A study of jasperneedle";
const BENCH_EDITED: &str = "A study of copperfinch";

struct BenchSample {
    elapsed: Duration,
    resident_kib: u64,
    requests: Requests,
}

impl BenchSample {
    fn finish(started: Instant, api: &mut Api) -> Self {
        Self {
            elapsed: started.elapsed(),
            resident_kib: resident_kib(),
            requests: std::mem::take(&mut api.requests),
        }
    }
}

/// RSS of the benchmark process after the query returns, including fixture
/// storage and allocator overhead. The OS query runs outside the elapsed time.
fn resident_kib() -> u64 {
    use std::process::{Command, id};

    #[cfg(windows)]
    let output = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!("(Get-Process -Id {}).WorkingSet64", id()),
        ])
        .output()
        .unwrap();
    #[cfg(not(windows))]
    let output = Command::new("ps")
        .args(["-o", "rss=", "-p", &id().to_string()])
        .output()
        .unwrap();

    assert!(output.status.success(), "could not read benchmark process RSS");
    let size = std::str::from_utf8(&output.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap();
    if cfg!(windows) { size.div_ceil(1024) } else { size }
}

fn bench_search(index: &SnapshotIndex, query: &str, expected_title: &str) {
    let hits = index.search(query, 1, None, &|| false).unwrap();
    let hit = &hits[0];
    let LibraryObject::Record(record) = &hit.item.object else {
        panic!("search returned a non-record");
    };
    assert!(!hit.partial);
    assert_eq!(record.id.key, BENCH_KEY);
    assert_eq!(record.csl["title"], expected_title);
}

/// Run in release mode from the repo root after generating the two JSONL files:
/// ```text
/// node fixtures/zotero/generate.mjs "$BENCH_DIR"
/// IBIS_ZOTERO_BENCH_DIR="$BENCH_DIR" cargo test -p ibis-sources --release --test all -- \
///   --ignored --nocapture --exact zotero_rules::benchmark_zotero_10
/// ```
/// This measures Ibis source acquisition, mapping, indexing and query time
/// against in-memory Zotero 10 responses for one personal library with Better
/// BibTeX disabled. It excludes socket and Zotero server latency. Cold starts
/// with a fresh source and index. Warm repeats a query on the current index.
/// Unchanged checks version metadata before querying that index. Single edit
/// detects a changed version, refreshes and updates the index.
/// Each phase emits its nearest-rank p95 from 20 samples by default. Set
/// IBIS_ZOTERO_BENCH_SAMPLES to override the sample count. The fixture's
/// process RSS is sampled before the first cold read at each size.
#[test]
#[ignore = "release benchmark using generated 5k and 100k fixtures"]
fn benchmark_zotero_10() {
    let directory = std::path::PathBuf::from(std::env::var_os("IBIS_ZOTERO_BENCH_DIR").unwrap());
    let repetitions = std::env::var("IBIS_ZOTERO_BENCH_SAMPLES").map_or(20, |text| text.parse::<usize>().unwrap());
    assert!(repetitions > 0);

    for size in [5_000, 100_000] {
        let file = std::fs::File::open(directory.join(format!("zotero10-{size}.jsonl"))).unwrap();
        let mut api = Api::new(
            BufReader::new(file)
                .lines()
                .map(|line| serde_json::from_str(&line.unwrap()).unwrap()),
        );
        assert_eq!(api.rows.len(), size);
        let fixture_rss = resident_kib();
        let mut phases = [
            ("cold", Vec::<BenchSample>::new()),
            ("warm", Vec::new()),
            ("unchanged", Vec::new()),
            ("single_edit", Vec::new()),
        ];
        for _ in 0..repetitions {
            let start = Instant::now();
            let mut source = ZoteroSource::default().with_better_bibtex(false);
            let loaded = source.refresh(&mut api, false, &|| false).unwrap();
            let mut index = SnapshotIndex::new(Arc::new(loaded[0].snapshot.clone()));
            bench_search(&index, "jasperneedle", BENCH_ORIGINAL);
            let cold = BenchSample::finish(start, &mut api);
            assert_eq!(cold.requests.items, size);
            assert_eq!(index.snapshot().objects().len(), size);
            assert!(loaded[0].warnings.is_empty());
            drop(loaded);

            let start = Instant::now();
            bench_search(&index, "jasperneedle", BENCH_ORIGINAL);
            let warm = BenchSample::finish(start, &mut api);
            assert_eq!(warm.requests, Requests::default());

            let start = Instant::now();
            assert!(source.picker_unchanged(&mut api, &|| false).unwrap());
            bench_search(&index, "jasperneedle", BENCH_ORIGINAL);
            let unchanged = BenchSample::finish(start, &mut api);
            assert_eq!(unchanged.requests.payloads, 0);
            assert_eq!(unchanged.requests.items, 0);

            api.edit(BENCH_KEY, BENCH_EDITED, 2);
            let start = Instant::now();
            assert!(!source.picker_unchanged(&mut api, &|| false).unwrap());
            let loaded = source.refresh(&mut api, false, &|| false).unwrap();
            index = SnapshotIndex::updated(Arc::new(loaded[0].snapshot.clone()), &index);
            bench_search(&index, "copperfinch", BENCH_EDITED);
            let edited = BenchSample::finish(start, &mut api);
            assert_eq!(edited.requests.items, 1);
            assert_eq!(index.snapshot().objects().len(), size);
            api.edit(BENCH_KEY, BENCH_ORIGINAL, 1);

            for ((_, samples), sample) in phases.iter_mut().zip([cold, warm, unchanged, edited]) {
                samples.push(sample);
            }
        }

        for (phase, samples) in phases {
            let rank = (95 * samples.len()).div_ceil(100) - 1;
            let mut elapsed: Vec<_> = samples.iter().map(|sample| sample.elapsed).collect();
            elapsed.sort_unstable();
            let mut rss: Vec<_> = samples.iter().map(|sample| sample.resident_kib).collect();
            rss.sort_unstable();
            let requests = samples[0].requests;
            assert!(samples.iter().all(|sample| sample.requests == requests));
            println!(
                "{}",
                json!({
                    "items": size,
                    "phase": phase,
                    "samples": repetitions,
                    "p95_search_ms": elapsed[rank].as_secs_f64() * 1000.0,
                    "p95_resident_kib": rss[rank],
                    "fixture_process_resident_kib": fixture_rss,
                    "requests": requests.total,
                    "item_payload_requests": requests.payloads,
                    "items_downloaded": requests.items,
                })
            );
        }
    }
}
