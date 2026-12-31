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
    /// Create the `.bib` file named in `destination` when nothing is there yet.
    #[serde(default)]
    pub create: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AdditionPreview {
    /// The change, in the one change-set shape. Send `changes.confirm` back
    /// as `confirm` to make it.
    pub changes: ChangeSet,
    /// What is written: the new entry's text, or the reference in words for Zotero.
    pub contents: String,
    /// The PDF attached with it.
    pub attachment: Option<String>,
    /// What saving also sends, when Crossref is asked about the new DOI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sends: Option<String>,
    /// The file saving creates first, when it isn't there yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub creates: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "destination", rename_all = "kebab-case")]
pub enum Added {
    Preview {
        preview: Box<AdditionPreview>,
    },
    Existing {
        record: Box<Record>,
    },
    Bibtex {
        key: String,
        record: Box<Record>,
        /// The change that `undo` takes back, while it can.
        undo: Option<String>,
        /// Whether the PDF was stored, when there was one.
        attachment_saved: Option<bool>,
    },
    Zotero {
        item: ItemRef,
        record: Option<Box<Record>>,
        /// The change that `undo` takes back, while it can.
        undo: Option<String>,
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

/// The DOI that saving this record also sends, from its URL too, and how the
/// question says so; `None` when nothing is sent.
fn asks_crossref(engine: &Engine, record: &Value) -> Option<(String, String)> {
    let doi = ibis_core::identifier::csl_doi(&serde_json::from_value(record.clone()).ok()?)?;
    let http = engine.online_http(&Cancellation::default()).ok()?;
    let line = crate::catalogue::say(crate::catalogue::language(), "cli-add-checks", &[("doi", &doi)]);
    http.allows(super::OnlineService::Crossref).then_some((doi, line))
}

pub(crate) fn add(engine: &Engine, request: AddRequest, cancel: &Cancellation) -> Answer<Added> {
    let sends = asks_crossref(engine, &request.record);
    let line = sends.as_ref().map(|(_, line)| line.clone());
    let mut result = add_saying(engine, request, None, line.clone(), cancel)?;
    if let Added::Bibtex { undo, .. } | Added::Zotero { undo, .. } = &mut result.data {
        let book = engine
            .write_settings()
            .map(|settings| write::Proposals::beside(&settings).logbook());
        *undo = undo.take().filter(|id| {
            let id = serde_json::from_value(json!(id)).ok();
            id.zip(book.as_ref().ok())
                .is_some_and(|(id, book)| book.undo_lasts(&id))
        });
    }
    if let (Added::Preview { preview }, Some(line)) = (&mut result.data, line) {
        let text = result.text.get_or_insert_default();
        text.push('\n');
        text.push_str(&line);
        preview.sends = Some(line);
    }
    // A new work is checked for retractions while Crossref is switched on. Only
    // the DOI the question named is sent.
    if matches!(result.data, Added::Bibtex { .. } | Added::Zotero { .. })
        && let Some((doi, _)) = sends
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

/// A picker draft was read from a particular PDF. Check the bytes that
/// will actually be stored, including on the first review.
pub(crate) fn add_checked(
    engine: &Engine,
    request: AddRequest,
    expected: Option<&Fingerprint>,
    cancel: &Cancellation,
) -> Answer<Added> {
    add_saying(engine, request, expected, None, cancel)
}

/// `also` is what the question says besides the record. The yes covers it too.
fn add_saying(
    engine: &Engine,
    request: AddRequest,
    expected: Option<&Fingerprint>,
    also: Option<String>,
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
    let mut creates = None;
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
            let new = std::fs::symlink_metadata(&path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
            let file = if request.create && new && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
                creates = path.file_name().map(|name| {
                    crate::catalogue::say(
                        crate::catalogue::language(),
                        "cli-add-creates",
                        &[("name", &name.to_string_lossy())],
                    )
                });
                write::bib::new_target(&path)
            } else {
                let (path, _) = bibliography(&path)?;
                write::bib::target(Chosen::saved(&path))
            };
            write::Destination::Bibtex {
                file: file.map_err(EngineError::from)?,
            }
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
    let zotero = matches!(target, write::Destination::Zotero { .. });
    let outcome = engine
        .add(
            &settings,
            write::ReferenceRequest::by_person(target, fields.plain().clone()),
            write::Review::Confirm {
                shown: request.confirm,
                create: creates.is_some(),
                also,
            },
            pdf,
            cancel,
        )
        .map_err(EngineError::from)?;
    let (proposal, record, attachment_saved) = match outcome {
        write::AddOutcome::Preview(preview) => {
            // A .bib file gets this text. What Zotero gets is no text a person reads.
            let contents = if zotero {
                let words = in_words(&projected);
                let rest = the_rest(&preview.contents, &words);
                [words, rest].join("\n\n").trim_end().to_owned()
            } else {
                preview.contents
            };
            return review(AdditionPreview {
                changes: preview.changes,
                contents,
                attachment: title,
                sends: None,
                creates,
            });
        }
        write::AddOutcome::Existing(record) => return existing(record, with_pdf),
        write::AddOutcome::Added {
            proposal,
            record,
            attachment_saved,
        } => (proposal, record, attachment_saved),
    };
    let undo = engine.undo_of(&settings, &proposal).map(|id| id.as_str().to_owned());
    let result = match proposal.receipt.ok_or(write::WriteProblem::NotWritten)? {
        write::AddedTo::Bibtex { key, .. } => Added::Bibtex {
            key,
            record: record.ok_or(write::WriteProblem::NotWritten)?,
            undo,
            attachment_saved,
        },
        write::AddedTo::Zotero { key, .. } => {
            let item = ItemRef {
                library: proposal.target.library().clone(),
                key,
            };
            let record = saved_record(engine, &item);
            Added::Zotero {
                item,
                record,
                undo,
                attachment_saved,
            }
        }
    };
    let text = crate::catalogue::addition(None, &result).ok_or(write::WriteProblem::NotWritten)?;
    answer(result, text, attachment_saved == Some(false))
}

/// A found reference for a person to check: its title, who and when, where, and its DOI.
fn in_words(record: &Value) -> String {
    let text = |field: &str| record[field].as_str().unwrap_or_default().trim().to_owned();
    let name = |name: &Value| {
        let name = ["literal", "family", "given"].map(|part| name[part].as_str().unwrap_or_default());
        let parts: Vec<_> = name.into_iter().filter(|part| !part.is_empty()).collect();
        parts.join(", ")
    };
    let names: Vec<_> = record["author"].as_array().into_iter().flatten().map(name).collect();
    let year = &record["issued"]["date-parts"][0][0];
    let year = year
        .as_str()
        .map_or_else(|| year.as_i64().map(|year| year.to_string()), |year| Some(year.into()));
    let who = [names.join("; "), year.unwrap_or_default()];
    let who: Vec<_> = who.into_iter().filter(|part| !part.is_empty()).collect();
    let lines = [text("title"), who.join(" · "), text("container-title"), text("DOI")];
    lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// What a person calls a field or role of a Zotero item. One without a name keeps Zotero's own.
fn item_field(name: &str) -> String {
    write::bibtools::field_name(match name {
        "abstractNote" => "abstract",
        "publicationTitle" => "journal",
        "ISBN" => "isbn",
        "DOI" => "doi",
        name => name,
    })
}

/// Everything else the new item gets, field by field, which the words above it don't say.
fn the_rest(item: &str, words: &str) -> String {
    let said: Vec<_> = words.split(['\n', '·']).map(str::trim).collect();
    let item: serde_json::Map<String, Value> = serde_json::from_str(item).unwrap_or_default();
    let named = |field: &str| {
        let titles = ["title", "publicationTitle", "bookTitle", "proceedingsTitle"];
        titles.contains(&field) || field == "DOI"
    };
    let mut lines = Vec::new();
    for (name, value) in &item {
        match value {
            Value::Array(people) if name == "creators" => {
                for person in people.iter().filter(|person| person["creatorType"] != "author") {
                    let name = ["name", "lastName", "firstName"].map(|part| person[part].as_str().unwrap_or_default());
                    let name: Vec<_> = name.into_iter().filter(|part| !part.is_empty()).collect();
                    let role = person["creatorType"].as_str().unwrap_or_default();
                    lines.push(format!("{}: {}", item_field(role), name.join(", ")));
                }
            }
            // Words that another field holds too are named for each of them.
            Value::String(text)
                if text.is_empty()
                    || (named(name) || name == "date" && text.len() == 4) && said.contains(&text.trim()) => {}
            Value::String(text) => {
                lines.push(format!("{}: {text}", item_field(name)));
            }
            Value::Array(_) => {}
            other => lines.push(format!("{}: {other}", item_field(name))),
        }
    }
    if !lines.is_empty() {
        lines.insert(
            0,
            crate::catalogue::say(crate::catalogue::language(), "cli-add-also", &[]),
        );
    }
    lines.join("\n")
}

#[cfg(test)]
#[test]
fn a_reference_to_save_to_zotero_is_shown_in_words() {
    let record = json!({
        "title":"An invented tide","type":"article-journal","DOI":"10.5555/tide","container-title":"Invented Letters",
        "author":[{"family":"Reed","given":"Ana"},{"literal":"Tide Group"}],"issued":{"date-parts":[[2023,4]]},
    });
    let words = in_words(&record);
    assert_eq!(
        words,
        "An invented tide\nReed, Ana; Tide Group · 2023\nInvented Letters\n10.5555/tide"
    );
    // Below them stands all the rest that is sent.
    let item = json!({
        "itemType":"journalArticle","title":"An invented tide","DOI":"10.5555/tide","date":"2023-04",
        "publicationTitle":"Invented Letters","url":"https://example.org/tide","abstractNote":"Not published yet",
        "creators":[{"creatorType":"author","lastName":"Reed","firstName":"Ana"},
            {"creatorType":"editor","lastName":"Moor","firstName":"Eli"}],
    });
    let rest = the_rest(&item.to_string(), &words);
    for line in [
        "URL: https://example.org/tide",
        "Abstract: Not published yet",
        "Date: 2023-04",
        "Editor: Moor, Eli",
    ] {
        assert!(rest.lines().any(|shown| shown == line), "{rest}");
    }
    assert!(!rest.contains("Reed") && !rest.contains("Letters"), "{rest}");
    // An abstract that repeats the title is sent too.
    let item = json!({"title":"An invented tide","abstractNote":"An invented tide"});
    let rest = the_rest(&item.to_string(), &words);
    assert!(
        rest.contains("Abstract: An invented tide") && !rest.contains("Title:"),
        "{rest}"
    );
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
    if let Some(line) = &preview.creates {
        text.push('\n');
        text.push_str(line);
    }
    if let Some(attachment) = &preview.attachment {
        text.push_str(&format!("\nPDF: {attachment}"));
    }
    text.push_str(&format!(
        "\nConfirm with --confirm {}",
        preview.changes.confirm.as_str()
    ));
    answer(
        Added::Preview {
            preview: Box::new(preview),
        },
        text,
        false,
    )
}

pub(crate) fn undo(engine: &Engine, request: UndoRequest, cancel: &Cancellation) -> Answer<Undone> {
    let settings = engine.write_settings().map_err(EngineError::from)?;
    let write::undo::Undone { pdfs, claims } =
        crate::abilities::changes::undo(engine, &settings, &request.undo, cancel).map_err(EngineError::from)?;
    let back = claims.iter().filter(|claim| claim.is == Became::TakenBack);
    let key = back.map(|claim| claim.spot.as_str()).collect::<Vec<_>>().join(", ");
    let text = crate::catalogue::left(None, &pdfs, &claims).unwrap_or_default();
    let findings = Claim::none_back(&claims);
    let pdf = pdfs.into_iter().next();
    answer(Undone { key, pdf, claims }, text, findings)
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
