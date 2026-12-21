//! Editable citations in Word and LibreOffice, stored as Zotero stores them
//! (decision 0073), so Zotero and Ibis can each refresh the other's documents.
//!
//! A citation is a Word field whose code is
//! ` ADDIN ZOTERO_ITEM CSL_CITATION {json} ` (in LibreOffice, a reference mark
//! named `ZOTERO_ITEM CSL_CITATION {json} RND…`), the bibliography is
//! `ZOTERO_BIBL {json} CSL_BIBLIOGRAPHY`, and the style is in Zotero's
//! document preferences. Each citation carries its records' CSL-JSON, so a
//! document refreshes with no library open, as Zotero does with a reference it
//! does not hold.
//!
//! The client reads the document's fields in order and sends them; Ibis never
//! opens the file. The answer names what to write in each field that changes,
//! with the code it had when read, so a client writes nothing into a field
//! that changed meanwhile. Every write replaces a whole field, so running the
//! same request again after a partial write finishes it.

use super::super::formatting::formatter_error;
use super::super::{Cancellation, Engine, error, select};
use super::format::office_request;
use super::{Problem as KeyProblem, key_problem};
pub(crate) use crate::library::identity::field_record;
use crate::request::ItemSelector;
use ibis_core::citable::CitableFields;
use ibis_core::contract::{
    CitationError, CitationForm, CitationItem, DisplayRun, EngineError, ErrorCode, LibraryId, LibraryObject, Locator,
    LocatorTerm, Script, TextRun,
};
use ibis_csl::DocumentOptions;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashSet};
use std::hash::{BuildHasher, Hasher};

/// The most fields one request may hold.
pub const MAX_FIELDS: usize = 10_000;
const STYLE_PREFIX: &str = "http://www.zotero.org/styles/";
const SCHEMA: &str = "https://github.com/citation-style-language/schema/raw/master/csl-citation.json";
const CITATION: &str = "ZOTERO_ITEM CSL_CITATION ";
const BIBLIOGRAPHY: &str = "ZOTERO_BIBL ";
const BIBLIOGRAPHY_END: &str = " CSL_BIBLIOGRAPHY";

/// Which program holds the document: it decides how codes are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FieldsApp {
    /// Fields (Word for Mac and Windows).
    Word,
    /// Reference marks (LibreOffice).
    Libreoffice,
    /// Named ranges with codes in document properties (Google Docs).
    GoogleDocs,
}

/// A document's citation and bibliography fields, in document order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldsRequest {
    pub app: FieldsApp,
    /// Explicitly resolve the manuscript against the open library. Ordinary
    /// refreshes and delivery grants use only the records they carry.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub current_library: bool,
    /// The document's Zotero preferences as stored (in Word the custom
    /// properties `ZOTERO_PREF_1`, `ZOTERO_PREF_2`, … joined); absent when
    /// the document has none.
    #[serde(default)]
    pub prefs: Option<String>,
    /// A CSL style id from `styles` to write the document in. Needed when the
    /// document has no preferences; otherwise it changes the document's style.
    #[serde(default)]
    pub style: Option<String>,
    /// Every Zotero field, a note's where its reference mark is.
    #[schemars(length(max = 10000))]
    pub fields: Vec<Field>,
}

impl FieldsRequest {
    pub fn needs_library(&self) -> bool {
        self.current_library
            || self.fields.iter().any(|field| {
                matches!(
                    field.set,
                    Some(FieldSet::Citation(_) | FieldSet::Revise { item: Some(_), .. })
                )
            })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// The client's name for the field, echoed in its edit.
    pub id: String,
    /// The field's code as stored; empty for a field just inserted.
    #[serde(default)]
    pub code: String,
    /// The text the field shows.
    #[serde(default)]
    pub text: String,
    /// The number of the footnote or endnote holding the field; 0 in the text.
    #[serde(default)]
    pub note: u32,
    /// What the field is to become: a citation of these references, or the
    /// bibliography. Absent, it stays what it is and is refreshed.
    #[serde(default)]
    pub set: Option<FieldSet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum FieldSet {
    Citation(Vec<FieldCite>),
    /// Share-safe items held by a delivery grant. Never reread their source.
    ResolvedCitation(Vec<ibis_core::contract::picker::PickerWordReference>),
    Bibliography,
    /// Entry URI to replacement text. Empty text omits, null restores.
    /// An empty map requests the editable list without writing anything.
    EditBibliography(BTreeMap<String, Option<String>>),
    /// Rewrite one reference in an existing citation. A null locator removes it.
    Revise {
        index: usize,
        item: Option<ItemSelector>,
        locator: Option<Locator>,
    },
    /// Restore the formatted text using the references carried by the citation.
    Fix,
}

/// One reference in a citation, from a library or an online lookup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldCite {
    pub item: ItemSelector,
    /// The CSL-JSON of a lookup from the picker that has not been saved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub record: Option<String>,
    #[serde(default)]
    pub locator: Option<Locator>,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default)]
    pub suppress_author: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub enum FieldsResult {
    Refreshed(FieldsAnswer),
    Refused(FieldsRefusal),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldsAnswer {
    /// The preferences to store; in Word, in 255-character pieces
    /// `ZOTERO_PREF_1`, `ZOTERO_PREF_2`, …, with any later pieces removed.
    pub prefs: String,
    /// The style writes notes: put a new citation in the text into a new
    /// footnote. A citation on the wrong side after a restyle is moved by the
    /// client (into a footnote at its place, or out to its note's reference),
    /// then the document is asked again.
    pub notes: bool,
    /// The heading a new bibliography goes under, as the style's kind of list
    /// is usually called, in the document's language when Ibis speaks it.
    pub bibliography_heading: String,
    /// What to write into each field that changes, in document order.
    pub edits: Vec<FieldEdit>,
    /// Fields left as they are, and why.
    pub kept: Vec<KeptField>,
    /// Field IDs and zero-based citation positions kept on embedded data.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub unresolved: BTreeMap<String, Vec<usize>>,
    /// Entries in style order: identity, generated text, optional override.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<(String, String, Option<String>)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldEdit {
    pub id: String,
    /// The code the field had when read: write only if it still has it.
    pub expect: String,
    pub code: String,
    /// The text to show, as paragraphs of runs; a citation is one paragraph.
    pub paragraphs: Vec<Vec<DisplayRun>>,
    /// The same text, plain, paragraphs ended by `\n`. A citation's must be
    /// exactly what the field then shows, or Zotero calls it edited by hand.
    pub text: String,
    /// Indentation to apply to the field's paragraphs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub indent: Option<FieldIndent>,
    /// Write only the code: the field keeps the text the person gave it,
    /// and `paragraphs` is empty.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub code_only: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldIndent {
    pub left_points: i16,
    pub first_line_points: i16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct KeptField {
    pub id: String,
    pub reason: KeptReason,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum KeptReason {
    /// Its text was changed by hand since it was written.
    Edited,
    /// Zotero was told to leave it as it is.
    DontUpdate,
    /// The bibliography was edited in Zotero (entries added, left out or rewritten).
    CustomBibliography,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reason", content = "detail", rename_all = "kebab-case")]
pub enum FieldsRefusal {
    /// The document has no style yet: name one.
    NoStyle,
    /// Ibis does not carry the document's style.
    UnknownStyle(String),
    /// The document's preferences could not be read.
    UnreadablePrefs,
    /// A field's code could not be read.
    UnreadableField(String),
    /// Two fields share one id.
    SameId(String),
    /// A reference the libraries cannot give.
    Reference { field: String, problem: KeyProblem },
    /// The style cannot cite this field's reference this way.
    Citation { field: String, problem: CitationError },
    /// The style printed this field's citation without its locator.
    LocatorNotPrinted(String),
    /// The style could not write the document's citations as a whole.
    StyleCannotWrite,
}

/// A field as read: a citation's JSON, or the bibliography's.
enum Read {
    Citation { json: Map<String, Value>, suffix: String },
    Bibliography { json: Value, suffix: String },
}

/// The document's preferences as stored and the values needed for rendering.
struct Prefs {
    xml: String,
    style: String,
    locale: Option<String>,
    options: DocumentOptions,
    delay_updates: bool,
}

impl Engine {
    /// Refresh a document's Zotero fields, inserting and changing citations as asked.
    pub fn document_fields(&self, request: &FieldsRequest, cancel: &Cancellation) -> Result<FieldsResult, EngineError> {
        cancel.check()?;
        if request.fields.len() > MAX_FIELDS {
            return Err(error(ErrorCode::ResourceLimit));
        }
        match refresh(self, request, cancel)? {
            Ok(answer) => Ok(FieldsResult::Refreshed(answer)),
            Err(refusal) => Ok(FieldsResult::Refused(refusal)),
        }
    }
}

fn refresh(
    engine: &Engine,
    request: &FieldsRequest,
    cancel: &Cancellation,
) -> Result<Result<FieldsAnswer, FieldsRefusal>, EngineError> {
    let operations = request.fields.iter().filter_map(|field| field.set.as_ref());
    let review = operations
        .clone()
        .any(|set| matches!(set, FieldSet::EditBibliography(edits) if edits.is_empty()));
    let count = operations.count();
    if (request.current_library && count != 0) || (review && count != 1) {
        return Err(error(ErrorCode::BadInput));
    }
    let prefs = match (&request.prefs, &request.style) {
        (Some(xml), style) if !xml.is_empty() => {
            let Some(mut prefs) = Prefs::read(xml) else {
                return Ok(Err(FieldsRefusal::UnreadablePrefs));
            };
            if let Some(style) = style.as_deref().filter(|style| *style != prefs.style) {
                // A change between note and in-text styles is answered with `notes`;
                // the client moves the citations, as Zotero does.
                let after = ibis_csl::Formatter::style_writes_notes(style).ok();
                prefs.restyle(style, after.unwrap_or(false));
            }
            prefs
        }
        (_, Some(style)) => Prefs::new(style, request.app),
        _ => return Ok(Err(FieldsRefusal::NoStyle)),
    };
    let resolved = match ibis_csl::ResolvedOutput::new(&prefs.style, prefs.locale.as_deref()) {
        Ok(resolved) => resolved.with_document_options(prefs.options),
        Err(ibis_csl::FormatError::UnsupportedStyle | ibis_csl::FormatError::InvalidLocale) => {
            return Ok(Err(FieldsRefusal::UnknownStyle(prefs.style)));
        }
        Err(failure) => return Err(formatter_error(failure)),
    };
    let notes = ibis_csl::Formatter::style_writes_notes(&prefs.style).map_err(formatter_error)?;

    if notes && request.app == FieldsApp::GoogleDocs {
        return Ok(Err(FieldsRefusal::StyleCannotWrite));
    }

    let mut ids = HashSet::new();
    let mut citation_ids = HashSet::new();
    let mut reads = Vec::with_capacity(request.fields.len());
    for field in &request.fields {
        if !ids.insert(field.id.as_str()) {
            return Ok(Err(FieldsRefusal::SameId(field.id.clone())));
        }
        let read = match &field.set {
            Some(FieldSet::Bibliography) => Read::Bibliography {
                json: json!({"uncited": [], "omitted": [], "custom": []}),
                suffix: random_suffix(request.app),
            },
            Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)) if field.code.trim().is_empty() => {
                Read::Citation {
                    json: Map::new(),
                    suffix: random_suffix(request.app),
                }
            }
            _ => match Read::parse(&field.code) {
                Some(read) => read,
                None => return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone()))),
            },
        };
        reads.push(read);
    }

    // New citations first, so the library's record of a work is the one
    // every citation of it is written with, however old the others.
    let wanted: usize = request
        .fields
        .iter()
        .zip(&reads)
        .map(|(field, read)| match (&field.set, read) {
            (Some(FieldSet::Citation(cites)), _) => cites.len(),
            (Some(FieldSet::ResolvedCitation(cites)), _) => cites.len(),
            (_, Read::Citation { json, .. }) => json.get("citationItems").and_then(Value::as_array).map_or(0, Vec::len),
            _ => 0,
        })
        .sum();
    ibis_core::citation::check_item_limit(wanted).map_err(|_| EngineError::citation(CitationError::TooManyItems))?;
    let mut fresh: BTreeMap<String, Value> = BTreeMap::new();
    for (field, read) in request.fields.iter().zip(&mut reads) {
        cancel.check()?;
        let Some(set) = &field.set else {
            continue;
        };
        if matches!(set, FieldSet::Bibliography | FieldSet::EditBibliography(_)) {
            if !matches!(read, Read::Bibliography { .. }) {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            }
            continue;
        }
        let Read::Citation { json, .. } = read else {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        };
        match revise(engine, set, json) {
            Ok(new) => fresh.extend(new),
            Err(Err(problem)) => {
                return Ok(Err(FieldsRefusal::Reference {
                    field: field.id.clone(),
                    problem,
                }));
            }
            Err(Ok(failure)) => return Err(failure),
        }
    }

    let current = request.current_library.then(|| engine.snapshot()).transpose()?;
    let mut unresolved = BTreeMap::<String, Vec<usize>>::new();
    let mut redirects = BTreeMap::new();
    // The works the document cites, one record each, by their first URI.
    let library = LibraryId::digest(b"references a document carries");
    let mut works: Vec<Value> = Vec::new();
    let mut by_uri: BTreeMap<String, usize> = BTreeMap::new();
    let mut item_uris = Vec::with_capacity(wanted);
    let mut items = Vec::new();
    let mut clusters = Vec::new();
    let mut cited: Vec<Option<usize>> = Vec::with_capacity(reads.len());
    for (field, read) in request.fields.iter().zip(&mut reads) {
        cancel.check()?;
        let Read::Citation { json, .. } = read else {
            cited.push(None);
            continue;
        };
        // A copied citation keeps its own identity.
        let id = json.get("citationID").and_then(Value::as_str).map(str::to_owned);
        let id = match id {
            Some(id) if citation_ids.insert(id.clone()) => id,
            _ => {
                let id = random_id(10);
                citation_ids.insert(id.clone());
                id
            }
        };
        json.insert("citationID".into(), Value::String(id));
        let mut cluster = ibis_csl::Cluster {
            items: Vec::new(),
            note: field.note,
            unsorted: json
                .get("properties")
                .and_then(|properties| properties.get("unsorted"))
                .and_then(Value::as_bool)
                == Some(true),
        };
        let Some(Value::Array(list)) = json.get_mut("citationItems") else {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        };
        if list.is_empty() {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        }
        ibis_core::citation::check_item_limit(items.len() + list.len())
            .map_err(|_| EngineError::citation(CitationError::TooManyItems))?;
        for (index, entry) in list.iter_mut().enumerate() {
            let Some(mut uri) = first_uri(entry) else {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            };
            if let Some(snapshot) = &current {
                if let Some(record) = snapshot.cited_record(&uri) {
                    let (live, data) = field_record(record)?;
                    if live != uri {
                        redirects.insert(uri, live.clone());
                        uri = live;
                        entry["id"] = json!(uri);
                        if let Some(uris) = entry.get_mut("uris").and_then(Value::as_array_mut) {
                            uris[0] = json!(uri);
                        } else {
                            entry["uri"] = json!(uri);
                        }
                    }
                    entry["itemData"] = Value::Object(data);
                } else {
                    unresolved.entry(field.id.clone()).or_default().push(index);
                }
            }
            let Some(cite) = read_cite(entry, &uri, &library, &mut works, &mut by_uri, &fresh) else {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            };
            item_uris.push(uri);
            cluster.items.push(items.len());
            items.push(cite);
        }
        cited.push(Some(clusters.len()));
        clusters.push(cluster);
    }

    let formatted = if clusters.is_empty() {
        None
    } else {
        let snapshot = match ibis_sources::request_records(&library, &works) {
            Ok(read) if read.records.len() == works.len() => {
                ibis_core::contract::Snapshot::new(read.records.into_iter().map(LibraryObject::Record).collect())
                    .map_err(|_| error(ErrorCode::Internal))?
            }
            _ => {
                let field = request.fields.iter().zip(&cited).find(|(_, cited)| cited.is_some());
                return Ok(Err(FieldsRefusal::UnreadableField(
                    field.map_or_else(String::new, |(field, _)| field.id.clone()),
                )));
            }
        };
        let answer = engine.render_office(
            &snapshot,
            &resolved,
            office_request(&prefs.style, prefs.locale.as_deref(), items),
            &clusters,
            cancel,
        )?;
        let field_of = |item: usize| {
            let cluster = clusters.iter().position(|cluster| cluster.items.contains(&item))?;
            let field = cited.iter().position(|cited| *cited == Some(cluster))?;
            Some(request.fields[field].id.clone())
        };
        match answer {
            ibis_csl::DocumentAnswer::Formatted(formatted) if formatted.unprinted_locators.is_empty() => {
                Some(formatted)
            }
            ibis_csl::DocumentAnswer::Refused(refused) => {
                return Ok(Err(refused
                    .first()
                    .and_then(|(item, problem)| {
                        Some(FieldsRefusal::Citation {
                            field: field_of(*item)?,
                            problem: *problem,
                        })
                    })
                    .unwrap_or(FieldsRefusal::StyleCannotWrite)));
            }
            ibis_csl::DocumentAnswer::Formatted(formatted) => {
                let field = formatted
                    .unprinted_locators
                    .first()
                    .and_then(|item| field_of(*item))
                    .ok_or_else(|| error(ErrorCode::Internal))?;
                return Ok(Err(FieldsRefusal::LocatorNotPrinted(field)));
            }
        }
    };
    if formatted
        .as_ref()
        .is_some_and(|formatted| formatted.citations.len() != clusters.len())
    {
        return Err(error(ErrorCode::Internal));
    }

    // During an insertion or revision, leave the other fields untouched.
    // An explicit refresh has no set operations and settles the whole document.
    let delayed = prefs.delay_updates && count != 0;
    let mut edits = Vec::new();
    let mut kept = Vec::new();
    let mut entries = Vec::new();
    for ((field, read), cited) in request.fields.iter().zip(reads).zip(cited) {
        cancel.check()?;
        let defer = delayed && field.set.is_none();
        if (review || defer) && field.set.is_none() && fresh.is_empty() {
            continue;
        }
        if defer && matches!(read, Read::Bibliography { .. }) {
            continue;
        }
        let keep = |reason| KeptField {
            id: field.id.clone(),
            reason,
        };
        match read {
            Read::Citation { mut json, suffix } => {
                let (Some(cluster), Some(formatted)) = (cited, &formatted) else {
                    return Err(error(ErrorCode::Internal));
                };
                let runs = &formatted.citations[cluster];
                let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
                let old = json.get("properties").cloned().unwrap_or_else(|| json!({}));
                let new = field.set.is_some();
                let old_plain = old.get("plainCitation").and_then(Value::as_str);
                let kept_as = if new && !matches!(field.set, Some(FieldSet::Revise { .. })) {
                    None
                } else if old.get("dontUpdate").and_then(Value::as_bool) == Some(true) {
                    Some(KeptReason::DontUpdate)
                } else if old_plain.is_some_and(|old_plain| old_plain != field.text)
                    || old
                        .get("custom")
                        .and_then(Value::as_str)
                        .is_some_and(|custom| !custom.is_empty())
                {
                    Some(KeptReason::Edited)
                } else {
                    None
                };
                if defer || kept_as.is_some() {
                    if let Some(reason) = kept_as {
                        kept.push(keep(reason));
                    }
                    // The person's text stays, but a copy needs its own identity
                    // and every citation of a work carries its newest record, or
                    // the next refresh would take an older one back.
                    with_fresh_data(&mut json, &fresh);
                    if Read::parse(&field.code).is_some_and(|read| !read.same(&json)) {
                        edits.push(FieldEdit {
                            id: field.id.clone(),
                            expect: field.code.clone(),
                            code: citation_code(request.app, &json, &suffix)?,
                            paragraphs: Vec::new(),
                            text: field.text.clone(),
                            indent: None,
                            code_only: true,
                        });
                    }
                    continue;
                }
                with_fresh_data(&mut json, &fresh);
                let mut properties = old.as_object().cloned().unwrap_or_default();
                // The same words keep Zotero's own formatting, so neither
                // program rewrites what the other wrote.
                if old_plain != Some(plain.as_str()) || !properties.contains_key("formattedCitation") {
                    properties.insert("formattedCitation".into(), Value::String(rtf(runs)));
                }
                properties.insert("plainCitation".into(), Value::String(plain.clone()));
                properties.insert("noteIndex".into(), json!(field.note));
                json.insert("properties".into(), Value::Object(properties));
                json.entry("schema").or_insert_with(|| json!(SCHEMA));
                let code = citation_code(request.app, &json, &suffix)?;
                if new || field.text != plain || Read::parse(&field.code).is_none_or(|read| !read.same(&json)) {
                    edits.push(FieldEdit {
                        id: field.id.clone(),
                        expect: field.code.clone(),
                        code,
                        paragraphs: vec![runs.clone()],
                        text: plain,
                        indent: None,
                        code_only: false,
                    });
                }
            }
            Read::Bibliography { mut json, suffix } => {
                // Never guess how to rewrite another editor's custom entries.
                if ["uncited", "omitted", "custom"].iter().any(|key| {
                    json.get(key)
                        .is_some_and(|value| !value.as_array().is_some_and(Vec::is_empty))
                }) {
                    kept.push(keep(KeptReason::CustomBibliography));
                    continue;
                }
                if let Some(previous) = json.get("ibisText")
                    && previous != &bibliography_digest(&field.text)
                {
                    kept.push(keep(KeptReason::Edited));
                    continue;
                }
                let Ok(mut overrides) = serde_json::from_value::<BTreeMap<String, String>>(
                    json.get("ibisEntries").cloned().unwrap_or_else(|| json!({})),
                ) else {
                    return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
                };
                // Two different overrides for one survivor need a human choice.
                for (old, live) in &redirects {
                    if let Some(text) = overrides.remove(old)
                        && let Some(other) = overrides.insert(live.clone(), text.clone())
                        && other != text
                    {
                        return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
                    }
                }
                let mut paragraphs = Vec::new();
                let mut hanging_indent = false;
                let changes = match &field.set {
                    Some(FieldSet::EditBibliography(changes)) => Some(changes),
                    _ => None,
                };
                let mut applied = 0;
                if let Some(formatted) = &formatted {
                    hanging_indent = formatted.hanging_indent;
                    for (entry, item) in formatted.entries.iter().zip(&formatted.entry_items) {
                        let mut runs = entry.margin.clone();
                        if !runs.is_empty() {
                            runs.push(plain_run("\t"));
                        }
                        if let Some(uri) = item.and_then(|i| item_uris.get(i)) {
                            if let Some(change) = changes.and_then(|changes| changes.get(uri)) {
                                applied += 1;
                                if let Some(text) = change {
                                    if text.chars().any(char::is_control) {
                                        return Err(error(ErrorCode::BadInput));
                                    }
                                    overrides.insert(uri.clone(), text.clone());
                                } else {
                                    overrides.remove(uri);
                                }
                            }
                            if changes.is_some_and(BTreeMap::is_empty) {
                                let original = entry.content.iter().map(|run| run.text.as_str()).collect();
                                entries.push((uri.clone(), original, overrides.get(uri).cloned()));
                            }
                            if let Some(custom) = overrides.get(uri) {
                                if !custom.is_empty() {
                                    runs.push(plain_run(custom));
                                    paragraphs.push(runs);
                                }
                                continue;
                            }
                        }
                        runs.extend(entry.content.iter().cloned());
                        paragraphs.push(runs);
                    }
                }
                if changes.is_some_and(BTreeMap::is_empty) {
                    continue;
                }
                if changes.is_some_and(|changes| applied != changes.len() || paragraphs.is_empty()) {
                    return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
                }
                if !overrides.is_empty() || json.get("ibisEntries").is_some() {
                    json["ibisEntries"] = json!(overrides);
                }
                let text: String = paragraphs
                    .iter()
                    .map(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>() + "\n")
                    .collect();
                json["ibisText"] = bibliography_digest(&text);
                let code = bibliography_code(request.app, &json, &suffix)?;
                if field.set.is_some() || normalized(&field.text) != normalized(&text) || code != field.code {
                    edits.push(FieldEdit {
                        id: field.id.clone(),
                        expect: field.code.clone(),
                        code,
                        paragraphs,
                        text,
                        indent: hanging_indent.then_some(FieldIndent {
                            left_points: 36,
                            first_line_points: -36,
                        }),
                        code_only: false,
                    });
                }
            }
        }
    }
    let language = prefs
        .locale
        .as_deref()
        .map(|locale| ibis_core::contract::Language::negotiate([locale]));
    Ok(Ok(FieldsAnswer {
        bibliography_heading: bibliography_heading(Some(&prefs.style), notes, language),
        prefs: prefs.xml,
        notes,
        edits,
        kept,
        unresolved,
        entries,
    }))
}

/// What a style's list of references is usually called: Works Cited for MLA,
/// Bibliography for a note style, References otherwise.
pub(crate) fn bibliography_heading(
    style: Option<&str>,
    notes: bool,
    language: impl Into<Option<ibis_core::contract::Language>>,
) -> String {
    let id = if style.is_some_and(|style| style.starts_with("modern-language-association")) {
        "picker-sample-heading-works-cited"
    } else if notes {
        "picker-sample-heading-bibliography"
    } else {
        "picker-sample-heading-references"
    };
    crate::catalogue::say(language, id, &[])
}

/// Change an existing field while preserving the references and affixes it carries.
fn revise(
    engine: &Engine,
    set: &FieldSet,
    json: &mut Map<String, Value>,
) -> Result<Vec<(String, Value)>, Result<EngineError, KeyProblem>> {
    let new = match set {
        FieldSet::Citation(_) | FieldSet::ResolvedCitation(_) => {
            let new = match set {
                FieldSet::Citation(cites) => new_items(engine, cites)?,
                FieldSet::ResolvedCitation(cites) => resolved_items(cites)?,
                _ => unreachable!(),
            };
            json.insert("citationItems".into(), Value::Array(new.clone()));
            json.insert("properties".into(), json!({}));
            new
        }
        FieldSet::Revise { index, item, locator } => {
            let entry = json
                .get_mut("citationItems")
                .and_then(Value::as_array_mut)
                .and_then(|items| items.get_mut(*index))
                .and_then(Value::as_object_mut)
                .ok_or(Ok(error(ErrorCode::BadInput)))?;
            let mut new = Vec::new();
            if let Some(item) = item {
                new = new_items(
                    engine,
                    &[FieldCite {
                        item: item.clone(),
                        record: None,
                        locator: None,
                        prefix: String::new(),
                        suffix: String::new(),
                        suppress_author: false,
                    }],
                )?;
                entry.remove("uri");
                if let Some(replacement) = new.first().and_then(Value::as_object) {
                    entry.extend(replacement.clone());
                }
            }
            entry.remove("locator");
            entry.remove("label");
            if let Some(locator) = locator {
                entry.insert("locator".into(), Value::String(locator.value.clone()));
                entry.insert("label".into(), Value::String(label_name(locator.term)));
            }
            new
        }
        FieldSet::Fix | FieldSet::Bibliography | FieldSet::EditBibliography(_) => Vec::new(),
    };
    if matches!(set, FieldSet::Fix)
        && let Some(properties) = json.get_mut("properties").and_then(Value::as_object_mut)
    {
        for key in ["custom", "dontUpdate", "plainCitation", "formattedCitation"] {
            properties.remove(key);
        }
    }
    Ok(new
        .into_iter()
        .filter_map(|item| Some((first_uri(&item)?, item.get("itemData")?.clone())))
        .collect())
}

/// Citation items for new references: their share-safe CSL-JSON, carried in
/// the document, and a URI that is the same wherever the reference is cited.
fn new_items(engine: &Engine, cites: &[FieldCite]) -> Result<Vec<Value>, Result<EngineError, KeyProblem>> {
    if cites.is_empty() {
        return Err(Ok(error(ErrorCode::BadInput)));
    }
    let state = engine.state().map_err(Ok)?;
    let snapshot = state.index.snapshot();
    let mut items = Vec::with_capacity(cites.len());
    for cite in cites {
        let lookup;
        let selected = if let Some(record) = &cite.record {
            let ItemSelector::Id(id) = &cite.item else {
                return Err(Err(KeyProblem::Invalid));
            };
            let record = serde_json::from_str(record).map_err(|_| Err(KeyProblem::Invalid))?;
            lookup = crate::online::lookup_snapshot(&record).map_err(Ok)?;
            lookup.get(id).ok_or(Err(KeyProblem::Invalid))?
        } else {
            select(snapshot, &state.libraries, &cite.item).map_err(|failure| Err(key_problem(&failure)))?
        };
        let LibraryObject::Record(record) = &selected.object else {
            return Err(Err(KeyProblem::Invalid));
        };
        let (identity, data) = field_record(record).map_err(Ok)?;
        items.push(field_item(
            identity,
            data,
            cite.locator.as_ref(),
            &cite.prefix,
            &cite.suffix,
            cite.suppress_author,
        ));
    }
    Ok(items)
}

fn resolved_items(
    cites: &[ibis_core::contract::picker::PickerWordReference],
) -> Result<Vec<Value>, Result<EngineError, KeyProblem>> {
    if cites.is_empty() {
        return Err(Ok(error(ErrorCode::BadInput)));
    }
    cites
        .iter()
        .map(|cite| {
            let data: Map<String, Value> =
                serde_json::from_str(&cite.item_data).map_err(|_| Err(KeyProblem::Invalid))?;
            if !cite.identity.starts_with("urn:ibis:") || data.get("id").and_then(Value::as_str) != Some(&cite.identity)
            {
                return Err(Err(KeyProblem::Invalid));
            }
            let projected =
                serde_json::to_value(CitableFields::for_shared_file(data)).map_err(|_| Err(KeyProblem::Invalid))?;
            let Value::Object(mut data) = projected else {
                return Err(Err(KeyProblem::Invalid));
            };
            data.insert("id".into(), Value::String(cite.identity.clone()));
            Ok(field_item(
                cite.identity.clone(),
                data,
                cite.locator.as_ref(),
                &cite.prefix,
                &cite.suffix,
                cite.suppress_author,
            ))
        })
        .collect()
}

fn field_item(
    uri: String,
    data: Map<String, Value>,
    locator: Option<&Locator>,
    prefix: &str,
    suffix: &str,
    suppress_author: bool,
) -> Value {
    let mut item = json!({"id": uri, "uris": [uri], "itemData": data});
    if let Some(locator) = locator {
        item["locator"] = json!(locator.value);
        item["label"] = json!(label_name(locator.term));
    }
    for (key, text) in [("prefix", prefix), ("suffix", suffix)] {
        if !text.is_empty() {
            item[key] = json!(text);
        }
    }
    if suppress_author {
        item["suppress-author"] = json!(true);
    }
    item
}

/// The URI a citation item's work is known by: its first, as Zotero matches them.
fn first_uri(entry: &Value) -> Option<String> {
    Some(match entry.get("uris") {
        Some(Value::Array(uris)) => uris.first()?.as_str()?.to_owned(),
        _ => match entry.get("uri") {
            Some(Value::String(uri)) => uri.clone(),
            _ => format!("id:{}", entry.get("id")?),
        },
    })
}

/// Write every work a new citation cites with the library's record of it.
fn with_fresh_data(json: &mut Map<String, Value>, fresh: &BTreeMap<String, Value>) {
    let Some(Value::Array(items)) = json.get_mut("citationItems") else {
        return;
    };
    for item in items {
        if let Some(data) = first_uri(item).and_then(|uri| fresh.get(&uri))
            && let Some(item) = item.as_object_mut()
        {
            item.insert("itemData".into(), data.clone());
        }
    }
}

/// One citation item as the formatter reads it, its work recorded once.
fn read_cite(
    entry: &Value,
    uri: &str,
    library: &LibraryId,
    works: &mut Vec<Value>,
    by_uri: &mut BTreeMap<String, usize>,
    fresh: &BTreeMap<String, Value>,
) -> Option<CitationItem> {
    let entry = entry.as_object()?;
    let work = match by_uri.get(uri) {
        Some(work) => *work,
        None => {
            let Some(Value::Object(data)) = fresh.get(uri).or_else(|| entry.get("itemData")) else {
                return None;
            };
            let mut data = data.clone();
            data.insert("id".into(), Value::String(format!("w{}", works.len())));
            works.push(Value::Object(data));
            by_uri.insert(uri.to_owned(), works.len() - 1);
            works.len() - 1
        }
    };
    let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
    let flag = |key: &str| entry.get(key).and_then(Value::as_bool).unwrap_or(false);
    let locator = match entry.get("locator") {
        Some(Value::String(value)) if !value.is_empty() => Some(Locator {
            term: label_term(entry.get("label").and_then(Value::as_str).unwrap_or("page"))?,
            value: value.clone(),
        }),
        Some(Value::Number(value)) => Some(Locator {
            term: label_term(entry.get("label").and_then(Value::as_str).unwrap_or("page"))?,
            value: value.to_string(),
        }),
        _ => None,
    };
    Some(CitationItem {
        item: ibis_core::contract::ItemRef {
            library: library.clone(),
            key: format!("record:w{work}"),
        },
        expected_cite: None,
        form: flag("author-only").then_some(CitationForm::AuthorOnly),
        locator,
        prefix: runs(text("prefix")),
        suffix: runs(text("suffix")),
        suppress_author: flag("suppress-author"),
        annotation: None,
        expected_annotation_cite: None,
    })
}

impl Read {
    fn parse(code: &str) -> Option<Self> {
        let code = code.trim_start();
        let code = code.strip_prefix("ADDIN ").unwrap_or(code);
        if let Some(rest) = code.strip_prefix(CITATION) {
            let (json, suffix) = first_json(rest)?;
            Some(Self::Citation {
                json: json.as_object()?.clone(),
                suffix,
            })
        } else if let Some(rest) = code.strip_prefix(BIBLIOGRAPHY) {
            let (json, suffix) = first_json(rest)?;
            json.is_object().then_some(())?;
            let suffix = suffix.trim().strip_prefix(BIBLIOGRAPHY_END.trim())?.trim().to_owned();
            Some(Self::Bibliography { json, suffix })
        } else {
            None
        }
    }

    fn same(&self, json: &Map<String, Value>) -> bool {
        matches!(self, Self::Citation { json: old, .. } if old == json)
    }
}

/// The JSON at the start of `text`, and what follows it (a LibreOffice mark's `RND…`).
fn first_json(text: &str) -> Option<(Value, String)> {
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    let json = values.next()?.ok()?;
    let rest = text[values.byte_offset()..].trim().to_owned();
    Some((json, rest))
}

fn citation_code(app: FieldsApp, json: &Map<String, Value>, suffix: &str) -> Result<String, EngineError> {
    let json = serde_json::to_string(json).map_err(|_| error(ErrorCode::Internal))?;
    Ok(match app {
        FieldsApp::Word => format!(" ADDIN {CITATION}{json} "),
        FieldsApp::GoogleDocs => format!("{CITATION}{json}"),
        FieldsApp::Libreoffice => format!("{CITATION}{json} {suffix}"),
    })
}

fn bibliography_code(app: FieldsApp, json: &Value, suffix: &str) -> Result<String, EngineError> {
    let json = serde_json::to_string(json).map_err(|_| error(ErrorCode::Internal))?;
    Ok(match app {
        FieldsApp::Word => format!(" ADDIN {BIBLIOGRAPHY}{json}{BIBLIOGRAPHY_END} "),
        FieldsApp::GoogleDocs => format!("{BIBLIOGRAPHY}{json}{BIBLIOGRAPHY_END}"),
        FieldsApp::Libreoffice => format!("{BIBLIOGRAPHY}{json}{BIBLIOGRAPHY_END} {suffix}"),
    })
}

/// A new LibreOffice mark's unique ending; Word fields have none.
fn random_suffix(app: FieldsApp) -> String {
    match app {
        FieldsApp::Word | FieldsApp::GoogleDocs => String::new(),
        FieldsApp::Libreoffice => format!("RND{}", random_id(10)),
    }
}

/// Letters and digits, as Zotero's own ids are.
fn random_id(length: usize) -> String {
    const CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut out = String::with_capacity(length);
    while out.len() < length {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_usize(out.len());
        let mut bits = hasher.finish();
        for _ in 0..8 {
            if out.len() == length {
                break;
            }
            out.push(char::from(CHARS[(bits % CHARS.len() as u64) as usize]));
            bits /= CHARS.len() as u64;
        }
    }
    out
}

fn bibliography_digest(text: &str) -> Value {
    json!(ibis_core::contract::Fingerprint::of_bytes(normalized(text).as_bytes()).as_str())
}

fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n").trim_end().to_owned()
}

fn plain_run(text: &str) -> DisplayRun {
    DisplayRun {
        text: text.into(),
        italic: false,
        bold: false,
        script: Script::Normal,
        small_caps: false,
        underline: false,
    }
}

fn runs(text: &str) -> Vec<TextRun> {
    if text.is_empty() {
        return Vec::new();
    }
    vec![TextRun {
        text: text.into(),
        italic: false,
        bold: false,
        script: Script::Normal,
    }]
}

/// The CSL locator label Zotero writes for a term.
fn label_name(term: LocatorTerm) -> String {
    match term {
        LocatorTerm::SubVerbo => "sub verbo".into(),
        term => serde_json::to_value(term)
            .ok()
            .and_then(|value| value.as_str().map(str::to_owned))
            .unwrap_or_else(|| "page".into()),
    }
}

fn label_term(label: &str) -> Option<LocatorTerm> {
    serde_json::from_value(Value::String(label.trim().replace(' ', "-"))).ok()
}

/// Runs as the RTF Zotero keeps in `formattedCitation`.
fn rtf(runs: &[DisplayRun]) -> String {
    let mut out = String::new();
    for run in runs {
        let mut text = String::new();
        for ch in run.text.chars() {
            match ch {
                '\\' | '{' | '}' => {
                    text.push('\\');
                    text.push(ch);
                }
                '\t' => text.push_str("\\tab{}"),
                ch if ch.is_ascii() => text.push(ch),
                ch => {
                    let mut units = [0; 2];
                    for unit in ch.encode_utf16(&mut units) {
                        text.push_str(&format!("\\uc0\\u{}{{}}", *unit as i16));
                    }
                }
            }
        }
        let mut controls = String::new();
        for (on, control) in [
            (run.italic, "\\i"),
            (run.bold, "\\b"),
            (run.small_caps, "\\scaps"),
            (run.underline, "\\ul"),
            (run.script == Script::Superscript, "\\super"),
            (run.script == Script::Subscript, "\\sub"),
        ] {
            if on {
                controls.push_str(control);
            }
        }
        if controls.is_empty() {
            out.push_str(&text);
        } else {
            out.push_str(&format!("{{{controls}{{}}{text}}}"));
        }
    }
    out
}

const NOTE_TYPE: &str = r#"<pref name="noteType""#;
const NOTE_FOOTNOTES: &str = r#"<pref name="noteType" value="1"/>"#;

impl Prefs {
    fn new(style: &str, app: FieldsApp) -> Self {
        let notes = ibis_csl::Formatter::style_writes_notes(style).unwrap_or(false);
        let field_type = match app {
            FieldsApp::Word => "Field",
            FieldsApp::Libreoffice => "ReferenceMark",
            FieldsApp::GoogleDocs => "NamedRange",
        };
        let xml = format!(
            concat!(
                r#"<data data-version="3" zotero-version="10.0"><session id="{session}"/>"#,
                r#"<style id="{prefix}{style}" hasBibliography="1" bibliographyStyleHasBeenSet="0"/>"#,
                r#"<prefs><pref name="fieldType" value="{field_type}"/>{note}"#,
                r#"<pref name="includeURL" value="false"/>"#,
                r#"<pref name="automaticJournalAbbreviations" value="false"/></prefs></data>"#
            ),
            session = random_id(8),
            prefix = STYLE_PREFIX,
            style = escape(style),
            field_type = field_type,
            note = if notes { NOTE_FOOTNOTES } else { "" },
        );
        Self {
            xml,
            style: style.into(),
            locale: None,
            options: DocumentOptions::default(),
            delay_updates: false,
        }
    }

    /// Preferences Zotero could have written: a whole `<data>` element of a
    /// version this reads, 3 or earlier.
    fn read(xml: &str) -> Option<Self> {
        let trimmed = xml.trim();
        if !trimmed.starts_with("<data ") {
            return None;
        }
        let (options, delay_updates) = document_options(trimmed)?;
        let data = &trimmed[..trimmed.find('>')?];
        let version: u32 = attribute(data, "data-version")?.parse().ok()?;
        if version > 3 {
            return None;
        }
        let element = &xml[xml.find("<style ")?..];
        let element = &element[..element.find('>')?];
        let id = attribute(element, "id")?;
        let style = id.strip_prefix(STYLE_PREFIX).unwrap_or(&id).to_owned();
        let locale = attribute(element, "locale").filter(|locale| !locale.is_empty());
        Some(Self {
            xml: xml.into(),
            style,
            locale,
            options,
            delay_updates,
        })
    }

    /// Zotero's note setting: 0 in the text, 1 footnotes, 2 endnotes.
    fn note_type(&self) -> Option<u8> {
        let from = self.xml.find(NOTE_TYPE)?;
        let element = &self.xml[from..from + self.xml[from..].find("/>")?];
        attribute(element, "value")?.parse().ok()
    }

    /// The same preferences in another style. A style that writes notes keeps
    /// the document's kind of note, footnotes when it had none.
    fn restyle(&mut self, style: &str, notes: bool) {
        let kind = self.note_type().filter(|kind| *kind != 0).unwrap_or(1);
        let Some(start) = self.xml.find("<style ") else {
            return;
        };
        let Some(end) = self.xml[start..].find('>').map(|end| start + end) else {
            return;
        };
        let Some((from, to)) = attribute_span(&self.xml[start..end], "id") else {
            return;
        };
        self.xml
            .replace_range(start + from..start + to, &format!("{STYLE_PREFIX}{}", escape(style)));
        self.style = style.into();
        if let Some(from) = self.xml.find(NOTE_TYPE)
            && let Some(to) = self.xml[from..].find("/>").map(|to| from + to + 2)
        {
            self.xml.replace_range(from..to, "");
        }
        if notes && let Some(at) = self.xml.find("<prefs>").map(|at| at + "<prefs>".len()) {
            self.xml.insert_str(at, &format!(r#"{NOTE_TYPE} value="{kind}"/>"#));
        }
    }
}

/// Validate one `<data>` element with a `<style>`, and read its rendering options.
fn document_options(xml: &str) -> Option<(DocumentOptions, bool)> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = true;
    let (mut depth, mut roots, mut style) = (0usize, 0usize, false);
    let mut prefs = false;
    let mut options = DocumentOptions::default();
    let mut delay_updates = false;
    loop {
        let event = reader.read_event().ok()?;
        let opens = matches!(event, Event::Start(_));
        match event {
            Event::Start(tag) | Event::Empty(tag) => {
                if depth == 0 {
                    roots += 1;
                    if !opens || tag.name().as_ref() != "data" {
                        return None;
                    }
                }
                if depth == 1 {
                    style |= tag.name().as_ref() == "style";
                    prefs = opens && tag.name().as_ref() == "prefs";
                } else if depth == 2 && prefs && tag.name().as_ref() == "pref" {
                    let enabled = tag
                        .try_get_attribute("value")
                        .ok()?
                        .is_some_and(|attr| matches!(attr.value.as_ref(), "true" | "1"));
                    if let Some(name) = tag.try_get_attribute("name").ok()? {
                        match name.value.as_ref() {
                            "delayCitationUpdates" => delay_updates = enabled,
                            "includeURL" => options.include_url = enabled,
                            "automaticJournalAbbreviations" => options.journal_abbreviations = enabled,
                            _ => {}
                        }
                    }
                }
                depth += usize::from(opens);
            }
            Event::End(_) => depth = depth.checked_sub(1)?,
            Event::Text(text) if depth == 0 && !text.as_ref().trim().is_empty() => return None,
            Event::Eof => return (depth == 0 && roots == 1 && style).then_some((options, delay_updates)),
            _ => {}
        }
    }
}

/// The unescaped value of `name="…"` in one element's text.
fn attribute(element: &str, name: &str) -> Option<String> {
    let (from, to) = attribute_span(element, name)?;
    Some(
        element[from..to]
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

fn attribute_span(element: &str, name: &str) -> Option<(usize, usize)> {
    let needle = format!(" {name}=\"");
    let from = element.find(&needle)? + needle.len();
    let to = from + element[from..].find('"')?;
    Some((from, to))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
