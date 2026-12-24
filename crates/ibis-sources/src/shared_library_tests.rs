//! One invented library in every format Ibis reads. Each source must give the
//! references in `fixtures/shared-sources/expected.json`, which also lists what
//! a format cannot hold.
use crate::{
    LoadedLibrary,
    zotero_local::{
        api::{Response, TransportError},
        closed,
    },
    zotero_source::ZoteroSource,
    zotero_web::{WebCopy, WebLibrary, WebTransport},
};
use ibis_core::{
    contract::{LibraryObject, Record},
    zotero::Library,
};
use serde_json::{Map, Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared-sources")
}

fn read(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(folder().join(name)).unwrap()).unwrap()
}

/// zotero.org answering from the fixture's items and collections.
struct Web;

impl WebTransport for Web {
    fn get(&mut self, path: &str, _: Option<u64>) -> Result<Response, TransportError> {
        let items = read("zotero-web.json");
        let body = if path.contains("format=versions") {
            let versions = items.as_array().unwrap().iter();
            versions
                .map(|item| (item["key"].as_str().unwrap().to_owned(), item["version"].clone()))
                .collect::<Map<_, _>>()
                .into()
        } else if path.contains("/collections") {
            read("zotero-collections.json")
        } else {
            items
        };
        let mut headers = vec![
            ("Zotero-API-Version".to_owned(), "3".to_owned()),
            ("Last-Modified-Version".to_owned(), "1".to_owned()),
        ];
        if let Some(rows) = body.as_array() {
            headers.push(("Total-Results".to_owned(), rows.len().to_string()));
        }
        Ok(Response {
            status: 200,
            headers,
            body: body.to_string().into_bytes(),
        })
    }
}

fn load(source: &str, file: &str) -> Arc<LoadedLibrary> {
    match source {
        "zotero-web" => {
            let mut copy = WebCopy::new(WebLibrary::User(475));
            copy.sync(&mut Web, 1, &|| false).unwrap();
            copy.loaded(&|| false).unwrap()
        }
        "zotero-closed" => {
            // Zotero's folder is only ever read, so the reader gets a copy.
            let data = tempfile::tempdir().unwrap();
            std::fs::copy(folder().join(file), data.path().join("zotero.sqlite")).unwrap();
            let read = closed::read_selected(data.path(), vec![Library::User], Arc::new(|| false)).unwrap();
            ZoteroSource::default()
                .publish_closed(&read, None, &|| false)
                .unwrap()
                .remove(0)
        }
        _ => Arc::new(crate::load_file(&folder().join(file)).unwrap()),
    }
}

/// `{id}` is the shared ID, `{32 hex}` and `{64 hex}` a digest of that length.
fn matches(rule: &Value, id: &str, actual: Option<&str>) -> bool {
    let (Some(rule), Some(actual)) = (rule.as_str(), actual) else {
        return rule.is_null() && actual.is_none();
    };
    match rule.split_once('{') {
        Some((prefix, "id}")) => actual == format!("{prefix}{id}"),
        Some((prefix, digest)) => {
            let length: usize = digest.trim_end_matches(" hex}").parse().unwrap();
            actual
                .strip_prefix(prefix)
                .is_some_and(|hex| hex.len() == length && hex.bytes().all(|byte| byte.is_ascii_hexdigit()))
        }
        None => actual == rule,
    }
}

fn records(library: &LoadedLibrary) -> Vec<&Record> {
    let objects = library.snapshot.objects().iter();
    objects
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        })
        .collect()
}

/// The title and issue tell every shared reference apart, the duplicate too.
fn name(csl: &Map<String, Value>) -> String {
    json!([csl.get("title"), csl.get("issue")]).to_string()
}

#[test]
fn every_source_gives_the_same_references() {
    let expected = read("expected.json");
    let mut wrong = vec![];
    for (source, rules) in expected["sources"].as_object().unwrap() {
        let library = load(source, rules["file"].as_str().unwrap());
        let mut found: BTreeMap<String, (&Record, Map<String, Value>)> = records(&library)
            .into_iter()
            .map(|record| {
                let csl = serde_json::to_value(&record.csl).unwrap();
                let csl = csl.as_object().unwrap().clone();
                (name(&csl), (record, csl))
            })
            .collect();
        let count = found.len();
        if json!(count) != rules["recordCount"] {
            wrong.push(format!("{source}: {count} references, not {}", rules["recordCount"]));
        }
        let mut skips = vec![];
        for item in expected["items"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap();
            let overrides = &item["overrides"][source];
            if overrides["skip"].is_object() {
                skips.push(overrides["skip"].clone());
                continue;
            }
            let mut csl = item["csl"].as_object().unwrap().clone();
            for (field, value) in overrides["csl"].as_object().into_iter().flatten() {
                if value.is_null() {
                    csl.remove(field);
                } else {
                    csl.insert(field.clone(), value.clone());
                }
            }
            let Some((record, mut actual)) = found.remove(&name(&csl)) else {
                wrong.push(format!("{source}: {id} is missing"));
                continue;
            };
            let own_id = actual.remove("id");
            let own_key = actual.remove("citation-key");
            let key = record.citation_keys.first().map(|key| key.value.as_str());
            for (rule, value) in [
                ("itemKey", Some(record.id.key.as_str())),
                ("citationKey", key),
                ("cslId", own_id.as_ref().and_then(Value::as_str)),
                ("cslCitationKey", own_key.as_ref().and_then(Value::as_str)),
            ] {
                if !matches(&rules[rule], id, value) {
                    wrong.push(format!("{source}: {id} {rule} is {value:?}, not {}", rules[rule]));
                }
            }
            let fields: std::collections::BTreeSet<_> = csl.keys().chain(actual.keys()).collect();
            for field in fields {
                if csl.get(field) != actual.get(field) {
                    let (was, is) = (json!(csl.get(field)), json!(actual.get(field)));
                    wrong.push(format!("{source}: {id} {field} is {is}, not {was}"));
                }
            }
        }
        wrong.extend(found.keys().map(|name| format!("{source}: unexpected {name}")));
        let warnings: Vec<Value> = library
            .warnings
            .iter()
            .map(|warning| json!([warning.code, warning.cause, warning.field]))
            .collect();
        let skips: Vec<Value> = skips
            .iter()
            .map(|skip| json!([skip["code"], skip["cause"], skip["field"]]))
            .collect();
        if warnings != skips {
            wrong.push(format!("{source}: warnings {warnings:?}, not {skips:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Every key BibTeX would answer to, and a warning only where two entries differ.
#[test]
fn a_messy_library_offers_the_first_entry_under_each_key() {
    let loaded = crate::load_file(&folder().join("messy.bib")).unwrap();
    let title = |key: &str| {
        let id = loaded.snapshot.unique_key_owner(key).expect(key);
        let record = loaded.snapshot.get(id).unwrap().object.as_record().unwrap();
        record.csl["title"].as_str().unwrap().to_owned()
    };
    assert_eq!(title("messy-samekey"), "Clockwork harbors, measured at low tide");
    assert_eq!(title("messy-twin"), "Clockwork twins under one key");
    assert_eq!(loaded.duplicate_keys.keys().collect::<Vec<_>>(), ["messy-samekey"]);
}
