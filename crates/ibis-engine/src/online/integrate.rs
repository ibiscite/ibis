//! Shared review, duplicate check, save and undo for explicit library additions.
use super::{Answer, answer, input, lookup_snapshot};
use crate::chosen::Chosen;
use crate::{Cancellation, Engine, write};
use ibis_core::citable::CitableFields;
use ibis_core::contract::change::ChangeSet;
use ibis_core::contract::write::{Became, Claim};
use ibis_core::contract::{EngineError, Fingerprint, ItemRef, LibraryId, LibraryObject, Record};
use ibis_core::identifier::Identifier;
use ibis_sources::pdf::PdfReader;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Destination {
    Bibtex {
        path: PathBuf,
    },
    /// A Zotero library: the one named, else My Library, never a group.
    Zotero {
        #[serde(default)]
        library: Option<LibraryId>,
    },
    /// A library Ibis has open, by its ID: a `.bib` file or Zotero. Omitted,
    /// the one open library that takes additions, as the picker adds, such as
    /// the file Welcome made; refused when there are several.
    Library {
        #[serde(default)]
        library: Option<LibraryId>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddRequest {
    pub record: Value,
    pub destination: Destination,
    /// The dropped PDF, attached to the new reference. A `.bib` gets a copy
    /// beside it, in the folder its other PDFs are in.
    pub pdf: Option<PathBuf>,
    /// The token returned by a preview of these exact inputs and destination.
    pub confirm: Option<Fingerprint>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdditionPreview {
    /// The change, in the one change-set shape. Send `changes.confirm` back
    /// as `confirm` to make it.
    pub changes: ChangeSet,
    /// What is written: the new entry's text, or the item Zotero receives.
    pub contents: String,
    /// The PDF attached with it.
    pub attachment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "destination", rename_all = "kebab-case")]
pub enum Added {
    Preview {
        preview: AdditionPreview,
    },
    Existing {
        record: Box<Record>,
    },
    Bibtex {
        key: String,
        record: Box<Record>,
        /// The addition in the journal, undone as AI review removes one.
        undo: String,
        /// Whether the PDF was stored, when there was one.
        attachment_saved: Option<bool>,
    },
    Zotero {
        item: ItemRef,
        record: Option<Box<Record>>,
        /// The addition in the journal, undone as AI review removes one.
        undo: String,
        /// Whether the PDF was stored, when there was one.
        attachment_saved: Option<bool>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct UndoRequest {
    pub undo: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Undone {
    pub key: String,
    /// The PDF saved with it, from the `.bib` file's folder. It stays there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<String>,
    /// What became of each place of a change that Ibis keeps in its logbook.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<Claim>,
}

pub(crate) fn add(engine: &Engine, request: AddRequest, cancel: &Cancellation) -> Answer<Added> {
    let mut result = add_reference(engine, request, cancel)?;
    // A new work is checked for retractions while Crossref is switched on.
    let record = match &result.data {
        Added::Bibtex { record, .. }
        | Added::Zotero {
            record: Some(record), ..
        } => Some(record),
        _ => None,
    };
    if let Some(doi) = record.and_then(|record| ibis_core::identifier::record_doi(record))
        && let Ok(settings) = engine.online_permission(cancel)
        && let Ok(http) = engine.online_http(cancel)
        && let Some(line) = super::check_added(settings, &http, &doi, cancel)
    {
        let text = result.text.get_or_insert_default();
        text.push('\n');
        text.push_str(&line);
        result.exit_code = ibis_core::contract::ExitCode::Findings;
    }
    Ok(result)
}

pub(crate) fn add_reference(engine: &Engine, request: AddRequest, cancel: &Cancellation) -> Answer<Added> {
    add_checked(engine, request, None, cancel)
}

/// A picker draft was read from a particular PDF. Check the bytes that
/// will actually be stored, including on the first review.
pub(crate) fn add_checked(
    engine: &Engine,
    request: AddRequest,
    expected: Option<&Fingerprint>,
    cancel: &Cancellation,
) -> Answer<Added> {
    let Value::Object(fields) = request.record else {
        return Err(input());
    };
    let fields = CitableFields::new(fields);
    let mut projected = serde_json::to_value(&fields).map_err(|_| input())?;
    projected["id"] = json!("reference");
    let snapshot = lookup_snapshot(&projected)?;
    let [object] = snapshot.objects() else {
        return Err(input());
    };
    if !matches!(object.object, LibraryObject::Record(_)) {
        return Err(input());
    }
    if !fields
        .plain()
        .get("title")
        .and_then(Value::as_str)
        .is_some_and(|title| !title.trim().is_empty())
        && !ibis_core::citation::has_legal_details(&fields)
    {
        return Err(input());
    }
    let settings = engine.write_settings().map_err(EngineError::from)?;
    let target = match request.destination {
        Destination::Zotero { library } => {
            let library = library
                .map_or_else(|| engine.own_zotero(), Ok)
                .map_err(EngineError::from)?;
            engine
                .zotero_destination(&settings, Some(&library))
                .map_err(EngineError::from)?
        }
        Destination::Bibtex { path } => {
            let (path, _) = bibliography(&path)?;
            let file = write::bib::target(Chosen::saved(&path)).map_err(EngineError::from)?;
            write::Destination::Bibtex { file }
        }
        Destination::Library { library } => engine
            .add_destination(&settings, library.as_ref())
            .map_err(EngineError::from)?,
    };
    let pdf = request.pdf.map(|path| attachment(&path, cancel)).transpose()?;
    if let Some(expected) = expected
        && pdf
            .as_ref()
            .is_none_or(|pdf| &Fingerprint::of_bytes(&pdf.bytes) != expected)
    {
        return Err(EngineError::because(
            ibis_core::contract::ErrorCode::SourceUnavailable,
            ibis_core::contract::ErrorReason::PdfChanged,
        ));
    }
    let title = pdf.as_ref().map(|pdf| pdf.title.clone());
    let with_pdf = pdf.is_some();
    let outcome = engine
        .add(
            &settings,
            write::ReferenceRequest::by_person(target, fields.plain().clone()),
            write::Review::Confirm(request.confirm),
            pdf,
            cancel,
        )
        .map_err(EngineError::from)?;
    let (proposal, record, attachment_saved) = match outcome {
        write::AddOutcome::Preview(preview) => {
            return review(AdditionPreview {
                changes: preview.changes,
                contents: preview.contents,
                attachment: title,
            });
        }
        write::AddOutcome::Existing(record) => return existing(record, with_pdf),
        write::AddOutcome::Added {
            proposal,
            record,
            attachment_saved,
        } => (proposal, record, attachment_saved),
    };
    let undo = proposal.id.clone();
    match proposal.receipt.ok_or(write::WriteProblem::NotWritten)? {
        write::AddedTo::Bibtex { key, .. } => {
            let with = if attachment_saved.is_some() {
                " with the PDF"
            } else {
                ""
            };
            let text = format!("Added {key} to BibTeX{with}.");
            answer(
                Added::Bibtex {
                    key,
                    record: record.ok_or(write::WriteProblem::NotWritten)?,
                    undo,
                    attachment_saved,
                },
                text,
                false,
            )
        }
        write::AddedTo::Zotero { key, .. } => {
            let item = ItemRef {
                library: proposal.target.library().clone(),
                key,
            };
            let record = saved_record(engine, &item);
            let text = match attachment_saved {
                Some(true) => "Added to Zotero with the PDF.",
                Some(false) => "Added to Zotero. Zotero did not attach the PDF.",
                None => "Added to Zotero.",
            };
            answer(
                Added::Zotero {
                    item,
                    record,
                    undo,
                    attachment_saved,
                },
                text.into(),
                attachment_saved == Some(false),
            )
        }
    }
}

fn existing(record: Box<Record>, with_pdf: bool) -> Answer<Added> {
    let selector = record.id.opaque_reference();
    let key = record.citation_key().ok().flatten().unwrap_or(&selector);
    let mut text = format!("This reference is already in the destination. Cite existing: {key}");
    if with_pdf {
        text.push_str("\nThe PDF was not added.");
    }
    answer(Added::Existing { record }, text, false)
}

/// The item as the engine read it back after the write.
fn saved_record(engine: &Engine, item: &ItemRef) -> Option<Box<Record>> {
    let snapshot = engine.snapshot().ok()?;
    let LibraryObject::Record(record) = &snapshot.get(item)?.object else {
        return None;
    };
    Some(Box::new(record.clone()))
}

fn attachment(path: &Path, cancel: &Cancellation) -> Result<write::Pdf, EngineError> {
    let stop = cancel.clone();
    let bytes = PdfReader::attachment_bytes(
        &super::lookup_input::local_pdf(path)?,
        Arc::new(move || stop.is_cancelled()),
    );
    cancel.check()?;
    Ok(write::Pdf {
        title: file_label(path, "PDF"),
        bytes: bytes.map_err(|_| super::lookup_input::pdf_error())?,
    })
}

fn file_label(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback)
        .chars()
        .filter(|ch| !ch.is_control())
        .take(255)
        .collect()
}

fn review(preview: AdditionPreview) -> Answer<Added> {
    let mut text = format!("Save to {}\n{}", preview.changes.file, preview.contents);
    if let Some(attachment) = &preview.attachment {
        text.push_str(&format!("\nPDF: {attachment}"));
    }
    text.push_str(&format!(
        "\nConfirm with --confirm {}",
        preview.changes.confirm.as_str()
    ));
    answer(Added::Preview { preview }, text, false)
}

pub(crate) fn undo(engine: &Engine, request: UndoRequest, cancel: &Cancellation) -> Answer<Undone> {
    let settings = engine.write_settings().map_err(EngineError::from)?;
    if let Some(undone) = crate::abilities::changes::undo(engine, &settings, &request.undo, cancel) {
        let claims = undone.map_err(EngineError::from)?;
        let back = claims.iter().filter(|claim| claim.is == Became::TakenBack);
        let key = back.map(|claim| claim.spot.as_str()).collect::<Vec<_>>().join(", ");
        let text = crate::catalogue::left(None, &[], &claims).unwrap_or_default();
        let findings = Claim::none_back(&claims);
        let undone = Undone { key, pdf: None, claims };
        return answer(undone, text, findings);
    }
    let removed = engine
        .undo_addition(&settings, &request.undo, cancel)
        .map_err(EngineError::from)?;
    let (undone, text) = match removed.receipt.ok_or(write::WriteProblem::NotWritten)? {
        write::AddedTo::Bibtex { key, pdf, .. } => {
            let pdf = pdf.filter(|pdf| removed.target.holds(pdf));
            let mut text = format!("Removed {key} from BibTeX.");
            if let Some(pdf) = &pdf {
                text.push_str(&format!(" The PDF stays at {pdf}."));
            }
            (
                Undone {
                    key,
                    pdf,
                    claims: vec![],
                },
                text,
            )
        }
        write::AddedTo::Zotero { key, .. } => {
            let text = "Moved the Zotero addition to Trash.".into();
            (
                Undone {
                    key,
                    pdf: None,
                    claims: vec![],
                },
                text,
            )
        }
    };
    answer(undone, text, false)
}

fn bibliography(path: &Path) -> Result<(PathBuf, String), EngineError> {
    if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
        return Err(write::WriteProblem::LibraryKind.into());
    }
    if !std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(write::WriteProblem::Unreadable.into());
    }
    let path = ibis_sources::real_path(path).map_err(|_| write::WriteProblem::Unreadable)?;
    let before = write::bib::read(&path).map_err(EngineError::from)?;
    Ok((path, before))
}

pub(crate) fn zotero_item(fields: &CitableFields, arxiv: Option<&str>) -> Value {
    let plain = fields.plain();
    let medium = plain.get("medium").and_then(Value::as_str);
    let item_type = match plain.get("type").and_then(Value::as_str) {
        _ if arxiv.is_some() => "preprint",
        Some("article") => "preprint",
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
        Some("post-weblog") => "blogPost",
        Some("post") => "forumPost",
        Some("motion_picture") => "videoRecording",
        Some("song") => "audioRecording",
        Some("broadcast") if medium == Some("Podcast") => "podcast",
        Some("broadcast") if medium == Some("Video") => "tvBroadcast",
        Some("broadcast") => "radioBroadcast",
        Some("legal_case") => "case",
        Some("legislation") => "statute",
        Some("bill") => "bill",
        Some("software") => "computerProgram",
        Some("dataset") => "dataset",
        Some("patent") => "patent",
        Some("speech") => "presentation",
        Some("map") => "map",
        Some("graphic") => "artwork",
        Some("interview") => "interview",
        Some("entry-encyclopedia") => "encyclopediaArticle",
        _ => "document",
    };
    let mut item = json!({"itemType": item_type});
    let mut extra = Vec::new();
    let container = match item_type {
        "bookSection" => "bookTitle",
        "conferencePaper" => "proceedingsTitle",
        "case" => "reporter",
        "statute" | "bill" => "code",
        _ => "publicationTitle",
    };
    for (csl, zotero) in [
        ("title", "title"),
        ("DOI", "DOI"),
        ("URL", "url"),
        (
            "publisher",
            if item_type == "preprint" {
                "repository"
            } else {
                "publisher"
            },
        ),
        ("publisher-place", "place"),
        ("language", "language"),
        ("source", "libraryCatalog"),
        ("abstract", "abstractNote"),
        ("title-short", "shortTitle"),
        ("edition", "edition"),
        ("collection-title", "series"),
        ("collection-number", "seriesNumber"),
        ("version", "versionNumber"),
        ("container-title", container),
        ("volume", if item_type == "statute" { "codeNumber" } else { "volume" }),
        ("issue", "issue"),
        ("page", "pages"),
        ("ISBN", "ISBN"),
        ("ISSN", "ISSN"),
        ("number", if item_type == "preprint" { "archiveID" } else { "number" }),
        ("genre", if item_type == "preprint" { "genre" } else { "type" }),
        ("authority", "authority"),
        ("section", "section"),
        ("medium", "medium"),
        ("dimensions", "runningTime"),
    ] {
        if let Some(text) = field_text(plain.get(csl)) {
            if let Some(field) = ibis_sources::zotero::writable_field(item_type, zotero) {
                item[field] = json!(text);
            } else if matches!(csl, "DOI" | "authority" | "section" | "medium" | "dimensions")
                || csl == "container-title" && matches!(item_type, "audioRecording" | "videoRecording" | "podcast")
                || csl == "genre" && item_type == "statute"
            {
                extra.push(extra_line(csl, &text));
            }
        }
    }
    for label in ["PMID", "PMCID", "jurisdiction"] {
        if let Some(text) = field_text(plain.get(label)) {
            extra.push(extra_line(label, &text));
        }
    }
    if let Some(id) = plain.get("wikidata").and_then(Value::as_str) {
        extra.push(extra_line("Wikidata", id));
    }
    if let Some(arxiv) = arxiv {
        // With its version, when the reference names one.
        let number = plain.get("number").and_then(Value::as_str);
        let version = number.and_then(|number| Identifier::new("arxiv", arxiv.to_owned()).version_in(number));
        item["archiveID"] = json!(format!("arXiv:{}", version.as_deref().unwrap_or(arxiv)));
        item["repository"] = json!("arXiv");
    }
    for (csl, zotero) in [
        ("issued", "date"),
        ("accessed", "accessDate"),
        ("original-date", "originalDate"),
    ] {
        if let Some(date) = plain.get(csl).and_then(date_text) {
            if let Some(field) = ibis_sources::zotero::writable_field(item_type, zotero) {
                item[field] = json!(date);
            } else if csl == "original-date" {
                extra.push(extra_line(csl, &date));
            }
        }
    }
    item["creators"] = json!(
        ["author", "editor", "translator", "host", "director"]
            .into_iter()
            .filter_map(|role| {
                let native = if role == "host" && item_type == "podcast" {
                    "podcaster"
                } else {
                    role
                };
                Some((role, ibis_sources::zotero::writable_creator(item_type, native)?))
            })
            .flat_map(|(role, native)| {
                fields.names(role).iter().filter_map(move |name| {
                    if let Some(literal) = &name.literal {
                        Some(json!({"creatorType": native, "lastName": literal, "fieldMode": 1}))
                    } else if name.family.is_some() || name.given.is_some() {
                        let join = |parts: [Option<&str>; 2]| {
                            parts
                                .into_iter()
                                .flatten()
                                .filter(|s| !s.is_empty())
                                .collect::<Vec<_>>()
                                .join(" ")
                        };
                        let last = join([name.non_dropping.as_deref(), name.family.as_deref()]);
                        let mut first = join([name.given.as_deref(), name.dropping.as_deref()]);
                        if let Some(suffix) = &name.suffix {
                            first.push_str(", ");
                            first.push_str(suffix);
                        }
                        Some(json!({"creatorType":native,"firstName":first,"lastName":last}))
                    } else {
                        None
                    }
                })
            })
            .collect::<Vec<_>>()
    );
    if !extra.is_empty() {
        item["extra"] = json!(extra.join("\n"));
    }
    item
}

fn extra_line(field: &str, value: &str) -> String {
    format!("{field}: {}", value.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn date_text(date: &Value) -> Option<String> {
    if let Some(ends) = date.get("date-parts").and_then(Value::as_array) {
        let mut text = String::new();
        if date["circa"] == true {
            text.push_str("ca. ");
        }
        if let Some(season) = field_text(date.get("season")) {
            text.push_str(match season.as_str() {
                "1" => "Spring",
                "2" => "Summer",
                "3" => "Autumn",
                "4" => "Winter",
                other => other,
            });
            text.push(' ');
        }
        for (index, end) in ends.iter().enumerate() {
            let mut parts = end.as_array()?.iter().filter_map(Value::as_i64);
            let year = match parts.next() {
                Some(year) => year,
                None if index > 0 => break,
                None => return None,
            };
            if index > 0 {
                text.push('/');
            }
            text.push_str(&format!("{year:04}"));
            for part in parts.take(2) {
                text.push_str(&format!("-{part:02}"));
            }
        }
        (!ends.is_empty()).then_some(text)
    } else {
        date.get("literal")
            .or_else(|| date.get("raw"))
            .and_then(Value::as_str)
            .map(str::to_owned)
    }
}

fn field_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}
