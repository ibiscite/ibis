//! EndNote libraries for Ibis: the first source adapter (decision 0056,
//! step 4). It speaks only the adapter protocol and is served by
//! `ibis __source endnote`, so it ships wherever `ibis` does.
//!
//! Two routes share one reader and one field mapping, both of EndNote's own
//! XML:
//!
//! - **An open library** (macOS): asked of EndNote through its scripting
//!   interface. Record ids are EndNote's record numbers, which EndNote never
//!   reuses within a library. The scope is the library's EndNote id, its
//!   path and the identity of its `.Data` folder, so a copied, restored or
//!   moved library gets new handles.
//! - **An exported `.xml` file** (every system): record ids are digests of
//!   what each record says, as for RIS, because an export cannot show that
//!   a number still names the same record.
//!
//! EndNote has no citation keys: its Label field holds whatever a person
//! typed, so no key is claimed. Attachments, notes and abstracts are not read.
#[cfg(all(target_os = "macos", feature = "endnote"))]
mod live;
#[cfg(any(all(target_os = "macos", feature = "endnote"), test))]
mod macroman;
mod mapping;
mod xml;

use std::io::{Read, Write};
use std::path::Path;

use ibis_core::contract::Fingerprint;
use ibis_core::contract::adapter::{AdapterRead, AdapterRefusal, AdapterSkip};
use serde_json::{Map, Value, json};

pub(crate) fn load_xml(
    library: &ibis_core::contract::LibraryId,
    text: &str,
) -> Result<crate::ParsedLibrary, crate::SourceError> {
    let records = xml::records(text).map_err(|error| match error {
        xml::XmlError::Invalid => crate::SourceError::InvalidData,
        xml::XmlError::TooLarge => crate::SourceError::TooLarge,
    })?;
    let (mut kept, skipped) = project(records.iter().map(|record| (None, record)));
    // Identical exported records have one content identity, as in RIS.
    kept.dedup();
    let text = serde_json::to_string(&records_with_ids(kept)).map_err(|_| crate::SourceError::InvalidData)?;
    let mut parsed = crate::csl_json::load_str(library, &text)?;
    parsed
        .warnings
        .extend(skipped.iter().map(crate::adapter::skipped_record_warning));
    Ok(parsed)
}

/// The largest live export: the bound on library files.
#[cfg(all(target_os = "macos", feature = "endnote"))]
const MAX_FILE_BYTES: u64 = crate::MAX_LIBRARY_BYTES;

/// Answer one request from `input` on `output`; the exit status.
pub fn serve(input: impl Read, output: impl Write) -> u8 {
    crate::adapter::serve(input, output, answer)
}

fn answer(library: Option<&str>) -> Result<AdapterRead, AdapterRefusal> {
    match library {
        Some(file) if file.to_ascii_lowercase().ends_with(".xml") => exported(Path::new(file)),
        #[cfg(all(target_os = "macos", feature = "endnote"))]
        library => live::read(library),
        #[cfg(not(all(target_os = "macos", feature = "endnote")))]
        _ => Err(AdapterRefusal::Unsupported),
    }
}

/// An exported XML file, by its path.
#[allow(
    clippy::disallowed_methods,
    reason = "The adapter runs in its own process; this one bounded read is its only file access."
)]
fn exported(path: &Path) -> Result<AdapterRead, AdapterRefusal> {
    // The library reader owns placeholder checks, no-recall/nonblocking open,
    // descriptor checks and the byte bound. The adapter's parent bounds time.
    let text = crate::file::read_library_file_sync(path, &|| {}).map_err(|error| match error {
        crate::SourceError::Missing => AdapterRefusal::LibraryNotFound,
        _ => AdapterRefusal::Unreadable,
    })?;
    let path = path.canonicalize().map_err(|_| AdapterRefusal::LibraryNotFound)?;
    let records = xml::records(&text).map_err(|_| AdapterRefusal::Unreadable)?;
    let scope = Fingerprint::of_bytes(&[b"xml\0", path.as_os_str().as_encoded_bytes()].concat());
    Ok(read(scope, records.iter().map(|record| (None, record))))
}

/// Mapped records, each with its EndNote record number when that is its
/// identity; otherwise identified by what it says.
fn read<'a>(scope: Fingerprint, records: impl Iterator<Item = (Option<String>, &'a xml::XmlRecord)>) -> AdapterRead {
    let (kept, skipped) = project(records);
    let revision = Fingerprint::of_bytes(&serde_json::to_vec(&kept).unwrap_or_default());
    AdapterRead {
        scope: scope.as_str().to_owned(),
        revision: revision.as_str().to_owned(),
        keys: false,
        records: records_with_ids(kept),
        skipped,
    }
}

type Projected = Vec<(String, Map<String, Value>)>;

fn project<'a>(records: impl Iterator<Item = (Option<String>, &'a xml::XmlRecord)>) -> (Projected, Vec<AdapterSkip>) {
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for (number, record) in records {
        match mapping::csl(record) {
            Ok(csl) => {
                let id = number.unwrap_or_else(|| {
                    let fields = serde_json::to_vec(&csl).unwrap_or_default();
                    format!("content-{}", Fingerprint::of_bytes(&fields).as_str())
                });
                kept.push((id, csl));
            }
            Err(skip) => skipped.push(skip),
        }
    }
    // The same records give the same revision, whatever order EndNote lists them in.
    kept.sort_by(|a, b| a.0.cmp(&b.0));
    (kept, skipped)
}

fn records_with_ids(kept: Projected) -> Vec<Value> {
    kept.into_iter()
        .map(|(id, mut csl)| {
            csl.insert("id".into(), json!(id));
            Value::Object(csl)
        })
        .collect()
}

/// A record the live route cannot place in its library.
#[cfg(all(target_os = "macos", feature = "endnote"))]
fn unplaced(record: &xml::XmlRecord) -> AdapterSkip {
    AdapterSkip {
        cause: ibis_core::contract::adapter::AdapterSkipCause::Unreadable,
        entry: record.one("titles/title").map(str::to_owned),
        field: Some("rec-number".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn cloud_placeholder_exports_are_refused_before_reading() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(".Invented.xml.icloud");
        std::fs::write(&path, include_str!("../../../../fixtures/endnote/invented.xml")).unwrap();
        assert_eq!(exported(&path), Err(AdapterRefusal::Unreadable));
    }

    fn exchange(request: &str) -> Value {
        let mut output = Vec::new();
        assert_eq!(serve(request.as_bytes(), &mut output), 0);
        serde_json::from_slice(&output).unwrap_or_default()
    }

    #[test]
    fn an_export_reads_by_content_and_rereads_the_same() {
        let directory = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
        let path = directory.path().join("Invented export.xml");
        let xml = include_str!("../../../../fixtures/endnote/invented.xml");
        std::fs::write(&path, xml).unwrap_or_else(|error| panic!("{error}"));
        let request = json!({"ibis": 1, "method": "read", "library": path}).to_string();
        let first = exchange(&request);
        assert_eq!(first["read"]["keys"], false);
        assert_eq!(first["read"]["records"].as_array().map(Vec::len), Some(4));
        assert_eq!(first["read"]["skipped"][0]["cause"], "unsupported-type");
        assert!(
            first["read"]["records"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|record| record["id"].as_str().is_some_and(|id| id.starts_with("content-")))
        );
        assert_eq!(exchange(&request), first, "a reread is identical");
        std::fs::write(&path, xml.replace("<volume>12</volume>", "<volume>13</volume>"))
            .unwrap_or_else(|error| panic!("{error}"));
        let edited = exchange(&request);
        assert_ne!(edited["read"]["revision"], first["read"]["revision"]);
        assert_eq!(edited["read"]["scope"], first["read"]["scope"]);
        std::fs::write(&path, "<xml><records><record>").unwrap_or_else(|error| panic!("{error}"));
        assert_eq!(exchange(&request)["refused"], "unreadable");
        let missing = json!({"ibis": 1, "method": "read", "library": directory.path().join("gone.xml")});
        assert_eq!(exchange(&missing.to_string())["refused"], "library-not-found");
        assert_eq!(
            exchange("{\"ibis\": 2, \"method\": \"read\"}")["refused"],
            "unsupported"
        );
        assert_eq!(exchange("not json")["refused"], "unsupported");
    }
}
