//! An explicit destination for a lookup. The bibliography remains the source
//! of truth. Undo carries only a receipt identifying the bytes Ibis appended.
use super::{Answer, answer, input};
use crate::{Cancellation, Engine, write};
use ibis_core::citable::CitableFields;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::atomic_file::AtomicFile;
use ibis_sources::bibtex_edit::BibFile;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Destination {
    Bibtex { path: PathBuf },
    Zotero {},
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddRequest {
    pub record: Value,
    pub destination: Destination,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BibUndo {
    pub key: String,
    file: Fingerprint,
    offset: usize,
    length: usize,
    appended: Fingerprint,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "destination", rename_all = "kebab-case")]
pub enum Added {
    Bibtex { key: String, undo: BibUndo },
    Zotero {},
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoRequest {
    pub path: PathBuf,
    pub undo: BibUndo,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct Undone {
    pub key: String,
}

fn failed() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::OnlineBib)
}

pub(crate) fn add(engine: &Engine, request: AddRequest, cancel: &Cancellation) -> Answer<Added> {
    let settings = engine.online_permission(cancel)?;
    let Value::Object(fields) = request.record else {
        return Err(input());
    };
    let fields = CitableFields::new(fields);
    if !fields
        .plain()
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(|title| !title.trim().is_empty())
    {
        return Err(input());
    }
    match request.destination {
        Destination::Zotero {} => {
            let session = format!(
                "{:016x}{:016x}",
                RandomState::new().hash_one(0),
                RandomState::new().hash_one(1)
            );
            let item = connector_item(&fields);
            let uri = item["url"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| public_doi_uri(&fields))
                .unwrap_or_else(|| "about:blank".into());
            engine
                .online_http(cancel)?
                .zotero(&json!({"sessionID":session,"uri":uri,"items":[item]}))?;
            answer(Added::Zotero {}, "Added to Zotero.".into(), false)
        }
        Destination::Bibtex { path } => {
            let _lock = write::Proposals::beside(settings).lock().map_err(|_| failed())?;
            let (path, before) = bibliography(&path)?;
            let file = BibFile::read(&before).map_err(|_| failed())?;
            let key = write::citation_key(&fields, |key| file.key_taken(key)).ok_or_else(failed)?;
            let entry = ibis_core::syntax::bibtex_entry(&key, &fields).ok_or_else(failed)?;
            let after = file.append(&entry);
            let appended = &after[before.len()..];
            let undo = BibUndo {
                key: key.clone(),
                file: identity(&path),
                offset: before.len(),
                length: appended.len(),
                appended: Fingerprint::of_bytes(appended.as_bytes()),
            };
            replace(&path, &before, &after, cancel)?;
            let text = format!("Added {key} to BibTeX.");
            answer(Added::Bibtex { key, undo }, text, false)
        }
    }
}

pub(crate) fn undo(engine: &Engine, request: UndoRequest, cancel: &Cancellation) -> Answer<Undone> {
    let settings = engine.online_permission(cancel)?;
    let _lock = write::Proposals::beside(settings).lock().map_err(|_| failed())?;
    let (path, before) = bibliography(&request.path)?;
    let undo = request.undo;
    if identity(&path) != undo.file {
        return Err(failed());
    }
    let end = undo.offset.checked_add(undo.length).ok_or_else(failed)?;
    let appended = before.get(undo.offset..end).ok_or_else(failed)?;
    let exact_entry = BibFile::read(appended).is_ok_and(|file| {
        file.entry(&undo.key)
            .is_ok_and(|entry| entry.text().trim() == appended.trim())
    });
    if !exact_entry || Fingerprint::of_bytes(appended.as_bytes()) != undo.appended {
        return Err(failed());
    }
    let mut after = before.clone();
    after.replace_range(undo.offset..end, "");
    BibFile::read(&after).map_err(|_| failed())?;
    replace(&path, &before, &after, cancel)?;
    let text = format!("Removed {} from BibTeX.", undo.key);
    answer(Undone { key: undo.key }, text, false)
}

fn bibliography(path: &Path) -> Result<(PathBuf, String), EngineError> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
        || !std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
    {
        return Err(failed());
    }
    let path = path.canonicalize().map_err(|_| failed())?;
    let before = write::bib::read(&path).map_err(|_| failed())?;
    Ok((path, before))
}

fn identity(path: &Path) -> Fingerprint {
    Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes())
}

fn replace(path: &Path, before: &str, after: &str, cancel: &Cancellation) -> Result<(), EngineError> {
    if after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(EngineError::new(ErrorCode::ResourceLimit));
    }
    let stage = AtomicFile::new(path, after.as_bytes()).map_err(|_| failed())?;
    if write::bib::read(path).map_err(|_| failed())? != before {
        return Err(failed());
    }
    cancel.check()?;
    stage.replace().map_err(|_| failed())
}

fn public_doi_uri(fields: &CitableFields) -> Option<String> {
    let doi = fields.doi()?.identifier();
    let mut uri = url::Url::parse("https://doi.org/").ok()?;
    uri.path_segments_mut().ok()?.pop_if_empty().extend(doi.split('/'));
    Some(uri.into())
}

fn connector_item(fields: &CitableFields) -> Value {
    let plain = fields.plain();
    let item_type = match plain.get("type").and_then(Value::as_str) {
        Some("article-journal") => "journalArticle",
        Some("article-magazine") => "magazineArticle",
        Some("article-newspaper") => "newspaperArticle",
        Some("book") => "book",
        Some("chapter") => "bookSection",
        Some("paper-conference") => "conferencePaper",
        Some("manuscript") => "manuscript",
        Some("report") => "report",
        Some("thesis") => "thesis",
        Some("webpage") => "webpage",
        _ => "document",
    };
    let mut item = json!({"itemType": item_type});
    for (csl, zotero) in [
        ("title", "title"),
        ("DOI", "DOI"),
        ("URL", "url"),
        ("publisher", "publisher"),
        ("publisher-place", "place"),
        ("volume", "volume"),
        ("issue", "issue"),
        ("page", "pages"),
        ("ISBN", "ISBN"),
        ("ISSN", "ISSN"),
        ("language", "language"),
    ] {
        if let Some(text) = plain.get(csl).and_then(Value::as_str) {
            item[zotero] = json!(text);
        }
    }
    if let Some(title) = plain.get("container-title").and_then(Value::as_str) {
        let field = match item_type {
            "bookSection" => "bookTitle",
            "conferencePaper" => "proceedingsTitle",
            _ => "publicationTitle",
        };
        item[field] = json!(title);
    }
    if let Some(issued) = plain.get("issued") {
        if let Some(parts) = issued.pointer("/date-parts/0").and_then(Value::as_array) {
            let date = parts
                .iter()
                .filter_map(Value::as_u64)
                .take(3)
                .map(|part| format!("{part:02}"))
                .collect::<Vec<_>>()
                .join("-");
            if !date.is_empty() {
                item["date"] = json!(date);
            }
        } else if let Some(date) = issued
            .get("literal")
            .or_else(|| issued.get("raw"))
            .and_then(Value::as_str)
        {
            item["date"] = json!(date);
        }
    }
    item["creators"] = json!(
        ["author", "editor", "translator"]
            .into_iter()
            .flat_map(|role| {
                fields.names(role).iter().filter_map(move |name| {
                    if let Some(literal) = &name.literal {
                        Some(json!({"creatorType": role, "lastName": literal, "fieldMode": 1}))
                    } else if name.family.is_some() || name.given.is_some() {
                        Some(
                            json!({"creatorType": role, "firstName": name.given.as_deref().unwrap_or(""),
                    "lastName": name.family.as_deref().unwrap_or("")}),
                        )
                    } else {
                        None
                    }
                })
            })
            .collect::<Vec<_>>()
    );
    item
}
