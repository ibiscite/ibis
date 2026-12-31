//! Editable citations in Word and LibreOffice, stored as Zotero stores them,
//! so Zotero and Ibis can each refresh the other's documents.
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

mod codec;
pub(crate) use codec::{instruction, spot, stamp, with_heading, with_id};
mod works;

use super::super::formatting::formatter_error;
use super::super::{Cancellation, Engine, error, select};
use super::format::{office_request, within_document};
use super::placement::{CitationPlace, MoveStep, numbers_after, plan_moves};
use super::{Problem as KeyProblem, key_problem};
pub(crate) use crate::library::identity::field_record;
use crate::request::ItemSelector;
use crate::service::verification::ConfirmedWork;
use codec::*;
use ibis_core::citable::CitableFields;
use ibis_core::contract::picker::{PickerDetails, PickerWordReference};
use ibis_core::contract::{
    CitationError, CitationForm, CitationItem, DisplayRun, EngineError, ErrorCode, ItemRef, LibraryId, LibraryObject,
    Locator, LocatorTerm, Script,
};
use ibis_csl::DocumentOptions;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use works::Works;

/// The most fields one request may hold.
pub const MAX_FIELDS: usize = 10_000;

/// Which program holds the document: it decides how codes are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FieldsApp {
    /// Fields (Word for Mac and Windows).
    Word,
    /// Reference marks (LibreOffice).
    Libreoffice,
    /// Named ranges carrying their own codes (Google Docs).
    GoogleDocs,
}

/// A document's citation and bibliography fields, in document order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FieldsRequest {
    pub app: FieldsApp,
    /// The person agreed to let Ibis manage the Zotero citations in this snapshot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adopt_zotero: bool,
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
    /// document has none yet; otherwise it changes the document's style.
    #[serde(default)]
    pub style: Option<String>,
    /// `style` is only for a document that has none yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub default_style: bool,
    /// A language tag to write the citations in; empty, the style's own.
    /// Absent, the document keeps the language it has.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locale: Option<String>,
    /// Where the citations an answer named in `move_fields` stand in this same
    /// document, in document order. The answer then holds the `steps` that move
    /// them, and its edits are for the document as those leave it: nothing is
    /// left to ask once the document has begun to change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<Vec<CitationPlace>>,
    /// Every Zotero field, a note's where its reference mark is.
    #[schemars(length(max = 10000))]
    pub fields: Vec<Field>,
}

impl FieldsRequest {
    pub fn needs_library(&self) -> bool {
        self.current_library
            || self
                .fields
                .iter()
                .any(|field| field.set.as_ref().is_some_and(FieldSet::needs_library))
    }
}

impl FieldSet {
    pub fn needs_library(&self) -> bool {
        match self {
            Self::Citation(_) => true,
            Self::Correct { cites, .. } => cites.iter().any(CorrectedCite::needs_library),
            Self::Keep | Self::Restore | Self::EditBibliography(_) | Self::Bibliography | Self::ResolvedCitation(_) => {
                false
            }
        }
    }
}

impl CorrectedCite {
    pub fn needs_library(&self) -> bool {
        match self {
            Self::Cite(_) => true,
            Self::Kept { .. } | Self::New(_) => false,
        }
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
    /// The note is an endnote.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub endnote: bool,
    /// It stands where no note can, as in a header or a caption's frame, so
    /// it stays in the text in every style.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// Its text holds more than a citation can say, such as a part marked as
    /// deleted or a note. Neither the text nor its place changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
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
    ResolvedCitation(Vec<PickerWordReference>),
    Bibliography,
    /// Entry URI to replacement text. Empty text omits, null restores.
    /// An empty map requests the editable list without writing anything.
    EditBibliography(BTreeMap<String, Option<String>>),
    /// Make an existing citation cite these. Each reference it has can be
    /// named once, and there must be one.
    Correct {
        cites: Vec<CorrectedCite>,
        /// In this order, whatever the style sorts by.
        #[serde(default)]
        unsorted: bool,
    },
    /// Lock the existing result without rewriting its runs.
    Keep,
    /// Restore the formatted text using the references carried by the citation,
    /// or the bibliography over what was changed in it by hand. Entries worded
    /// through `EditBibliography` stay.
    Restore,
}

/// One reference of a citation that came back from the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum CorrectedCite {
    /// The citation's own reference at `index`, as the document has it. Only
    /// what differs between `was` and `now` changes.
    Kept {
        index: usize,
        was: PickerDetails,
        now: PickerDetails,
    },
    New(PickerWordReference),
    /// A work from the library, added or in the place of another one.
    Cite(FieldCite),
}

/// A document to look over: its preferences as stored, and its citations.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewRequest {
    app: FieldsApp,
    prefs: Option<String>,
    fields: Vec<Field>,
}

/// What a document's citations need, from their stored codes and visible
/// text alone: it asks for no library and no usable style.
#[derive(Serialize)]
pub struct Review {
    /// The preferences the citations are written in, which are not the stored
    /// ones after an Undo.
    prefs: Option<String>,
    fields: Vec<FieldReview>,
}

impl ReviewRequest {
    pub fn answer(&self) -> Review {
        let codes = self.fields.iter().map(|field| field.code.as_str());
        Review {
            prefs: settled(self.app, self.prefs.as_deref(), codes),
            fields: self.fields.iter().map(Field::review).collect(),
        }
    }
}

#[derive(Serialize)]
struct FieldReview {
    issues: Vec<&'static str>,
    actions: Vec<FieldSet>,
}

// Only an addition on one side of the entire old result can become an
// affix. A sorted or collapsed cluster has no reliable first or last item.
fn affix_correction(field: &Field) -> Option<(FieldSet, &str)> {
    let Read::Citation { json, .. } = Read::parse(&field.code)? else {
        return None;
    };
    let properties = json.get("properties")?;
    if properties.get("custom").is_some() || properties["dontUpdate"] == true || field.held {
        return None;
    }
    let old = properties.get("plainCitation")?.as_str()?;
    let open = old.chars().next()?;
    let close = match open {
        '[' => ']',
        '(' => ')',
        _ => return None,
    };
    let inside = old.strip_prefix(open)?.strip_suffix(close)?;
    let shown = field.text.strip_prefix(open)?.strip_suffix(close)?;
    if inside.is_empty() || shown.find(inside)? != shown.rfind(inside)? {
        return None;
    }
    let items = json.get("citationItems")?.as_array()?;
    let unsorted = is_unsorted(&json);
    if items.len() > 1 && (!unsorted || inside.split("; ").count() != items.len()) {
        return None;
    }
    let (at, key, piece) = if let Some(tail) = shown.strip_prefix(inside) {
        (items.len().checked_sub(1)?, "suffix", tail)
    } else {
        (0, "prefix", shown.strip_suffix(inside)?)
    };
    // A digit touching the old number could be a correction to that number.
    let boundary = if key == "suffix" {
        piece.chars().next()?
    } else {
        piece.chars().next_back()?
    };
    if boundary.is_alphanumeric()
        || piece.chars().any(char::is_numeric)
        || !piece.chars().any(char::is_alphabetic)
        || items.get(at)?.get(key).is_some()
    {
        return None;
    }
    let cites = (0..items.len())
        .map(|index| {
            let mut now = PickerDetails::default();
            if index == at {
                if key == "suffix" {
                    now.suffix = Some(piece.into());
                } else {
                    now.prefix = Some(piece.into());
                }
            }
            CorrectedCite::Kept {
                index,
                was: PickerDetails::default(),
                now,
            }
        })
        .collect();
    Some((FieldSet::Correct { cites, unsorted }, piece))
}

fn kept_reason(properties: &Value, text: &str, new: bool) -> Option<KeptReason> {
    if properties["dontUpdate"] == true {
        Some(KeptReason::DontUpdate)
    } else if properties["plainCitation"]
        .as_str()
        .map_or(!new && !text.is_empty(), |plain| plain != text)
        || properties["custom"].as_str().is_some_and(|custom| !custom.is_empty())
    {
        Some(KeptReason::Edited)
    } else {
        None
    }
}

/// Why Ibis leaves the bibliography as it is.
fn bibliography_kept(json: &Value, text: &str) -> Option<KeptReason> {
    // Never guess how to rewrite another editor's custom entries.
    if ["uncited", "omitted", "custom"].iter().any(|key| {
        json.get(key)
            .is_some_and(|value| !value.as_array().is_some_and(Vec::is_empty))
    }) {
        Some(KeptReason::CustomBibliography)
    } else if json
        .get("ibisText")
        .is_some_and(|previous| previous != &bibliography_digest(text))
    {
        Some(KeptReason::Edited)
    } else {
        None
    }
}

impl Field {
    fn edit_code(&self, code: String) -> FieldEdit {
        FieldEdit {
            remove_note: false,
            id: self.id.clone(),
            expect: self.code.clone(),
            code,
            paragraphs: Vec::new(),
            text: self.text.clone(),
            indent: None,
            code_only: true,
            heading: None,
        }
    }

    fn sets_locator(&self) -> bool {
        match &self.set {
            Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)) => true,
            Some(FieldSet::Correct { cites, .. }) => cites.iter().any(|cite| match cite {
                CorrectedCite::Kept { was, now, .. } => now.locator.is_some() && now.locator != was.locator,
                CorrectedCite::New(new) => new.locator.is_some(),
                CorrectedCite::Cite(cite) => cite.locator.is_some(),
            }),
            _ => false,
        }
    }

    /// Whether the person changed its text by hand, which `Restore` takes back.
    pub fn corrected(&self) -> bool {
        self.review().issues.contains(&"manual")
    }

    // Identical URIs do not mean an identical citation: pages, affixes and
    // order can change. Only a no-op correction can keep a protected result.
    fn replaces_citation(&self, now: &Map<String, Value>) -> bool {
        match &self.set {
            Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)) => true,
            Some(FieldSet::Correct { cites, .. }) => {
                let Some(Read::Citation { json, .. }) = Read::parse(&self.code) else {
                    return true;
                };
                is_unsorted(&json) != is_unsorted(now)
                    || json.get("citationItems").and_then(Value::as_array).map(Vec::len) != Some(cites.len())
                    || cites.iter().enumerate().any(|(i, cite)| {
                        !matches!(cite, CorrectedCite::Kept { index, was, now } if *index == i && was == now)
                    })
            }
            _ => false,
        }
    }

    fn damaged(&self) -> bool {
        self.code.contains(CITATION) && self.review().issues.contains(&"missing")
    }

    /// A new citation's field that stayed when Ibis was stopped before it wrote
    /// the citation. It cites nothing, whatever Word shows in it, and is left alone.
    fn placeholder(&self) -> bool {
        matches!(Read::parse(&self.code), Some(Read::Citation { json, .. }) if json.is_empty())
    }

    /// Whether what is asked of this field gives it a reference again. A new
    /// citation's field has nothing in it yet to repair.
    fn repaired(&self) -> bool {
        !self.placeholder()
            && matches!(self.set, Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)))
            && self.damaged()
    }

    fn review(&self) -> FieldReview {
        let mut review = FieldReview {
            issues: Vec::new(),
            actions: Vec::new(),
        };
        let json = match Read::parse(&self.code) {
            Some(Read::Citation { json, .. }) => json,
            Some(Read::Bibliography { json, .. }) => {
                if self.held {
                    review.issues.push("held");
                } else if bibliography_kept(&json, &self.text) == Some(KeptReason::Edited) {
                    review.issues.push("manual");
                    review.actions.push(FieldSet::Restore);
                }
                return review;
            }
            None => {
                review.issues.push("missing");
                return review;
            }
        };
        let missing = json.get("citationItems").and_then(Value::as_array).is_none_or(|items| {
            items.is_empty()
                || items
                    .iter()
                    .any(|item| first_uri(item).is_none() || !item["itemData"].is_object())
        });
        if self.held {
            review.issues.push("held");
        } else if let Some(reason) = kept_reason(json.get("properties").unwrap_or(&Value::Null), &self.text, false) {
            review.issues.push(if reason == KeptReason::Edited {
                "manual"
            } else {
                "locked"
            });
            if !missing {
                if reason == KeptReason::Edited {
                    review.actions.push(FieldSet::Keep);
                }
                review.actions.push(FieldSet::Restore);
            }
        }
        if missing {
            review.issues.push("missing");
        }
        review
    }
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
    Refreshed(Box<FieldsAnswer>),
    Refused(FieldsRefusal),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldsAnswer {
    /// The preferences to store; in Word, in 255-character pieces
    /// `ZOTERO_PREF_1`, `ZOTERO_PREF_2`, …, with any later pieces removed.
    pub prefs: String,
    /// The style writes notes: put a new citation in the text into a new
    /// footnote. `move_fields` names those a restyle puts on the other side.
    pub notes: bool,
    /// The style cites with raised numbers, which stand right after their word.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raised: bool,
    /// Citations on the other side of the text than `notes` asks. Before
    /// writing anything, measure where they stand and ask again with `places`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub move_fields: Vec<String>,
    /// Carry these out in order, then write the edits. Last place first, so no
    /// step moves a place still to come. The fields keep their order, and a
    /// citation no step names stays where it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<MoveStep>,
    /// The heading a new bibliography goes under, as the style's kind of list
    /// is usually called, in the document's language when Ibis speaks it.
    pub bibliography_heading: String,
    /// What to write into each field that changes, in document order.
    pub edits: Vec<FieldEdit>,
    /// Fields left as they are, and why.
    pub kept: Vec<KeptField>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style_back: Option<String>,
    /// Names the citations worded by hand that Ibis would write another way by
    /// now, such as one whose number moved, and what it would write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale: Option<String>,
    /// The titles of the records an update took from the library, each once and
    /// those with new details first: all of the library that is in this answer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_library: Vec<String>,
    /// Names the references the library did not match, which keep the details
    /// the document carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved: Option<String>,
    /// Fields whose page or other locator this style does not print. The
    /// field keeps it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unprinted: Vec<String>,
    /// Damaged citations left alone while another one was cited anew. The rest
    /// of the document waits too: the last one's repair settles it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub damaged: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    /// The current library could not be read, so the document's own details were used.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub outdated: bool,
    /// The preferences say this Word document came from Writer, and none of
    /// its citations did: they were saved as plain text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lost: bool,
    /// Entries in style order: identity, generated text, optional override.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<(String, String, Option<String>)>,
}

impl FieldsAnswer {
    /// Reuse the formatter's numbering when the host reads the moves back.
    pub fn note_numbers(&self, fields: &[Field], places: &[CitationPlace]) -> Vec<u32> {
        numbers_after(fields, places, &self.steps)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FieldEdit {
    /// Undo may remove the note only while the field is its entire content.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remove_note: bool,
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
    /// Only a list has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<HeadingEdit>,
}

/// The paragraph right above a list, while it still says `was` and nothing
/// hangs on it, becomes `now`, or goes when `now` is empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HeadingEdit {
    pub was: String,
    pub now: String,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub correction: Option<FieldSet>,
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
    /// Its text holds more than Ibis can write again ([`Field::held`]).
    Held,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "reason", content = "detail", rename_all = "kebab-case")]
pub enum FieldsRefusal {
    /// Ask before writing anything, including the document preferences.
    ZoteroConfirmation,
    /// The document has no style yet: name one.
    NoStyle,
    /// Ibis does not carry the document's style.
    UnknownStyle(String),
    /// The document's preferences could not be read.
    UnreadablePrefs,
    /// A field's code could not be read.
    UnreadableField(String),
    Damaged {
        field: String,
        message: String,
    },
    /// The document has a bibliography, and one list serves all of it.
    SecondBibliography,
    /// Two fields share one id.
    SameId(String),
    /// This field was asked to cite other papers, and its text is the person's.
    KeptEdited(String),
    /// The same, and its text holds more than Ibis can write again.
    KeptHeld(String),
    /// A reference the libraries cannot give.
    Reference {
        field: String,
        problem: KeyProblem,
    },
    /// This field cites another work than the reference to cite now, which has
    /// got its citation key since. Writing one would change the other.
    AnotherWork(String),
    /// The style cannot cite this field's reference this way.
    Citation {
        field: String,
        problem: CitationError,
    },
    /// The style would print the citation this field was asked to become
    /// without its locator.
    LocatorNotPrinted(String),
    /// The style could not write the document's citations as a whole.
    StyleCannotWrite,
    /// Writing the citations stood still, so Ibis stopped.
    Stalled,
    /// The document cites more than Ibis can write at once.
    TooLarge,
}

impl FieldsRefusal {
    /// The field it is about.
    pub fn field(&self) -> Option<&str> {
        match self {
            Self::UnreadableField(field)
            | Self::Damaged { field, .. }
            | Self::SameId(field)
            | Self::Reference { field, .. }
            | Self::AnotherWork(field)
            | Self::Citation { field, .. }
            | Self::LocatorNotPrinted(field) => Some(field),
            _ => None,
        }
    }
}

impl FieldsRequest {
    fn damaged_citation(&self, safe: bool) -> Option<(&Field, String)> {
        let mut damaged = self
            .fields
            .iter()
            .filter(|field| {
                (field.set.is_none() || !field.text.is_empty())
                    && field
                        .code
                        .trim_start()
                        .trim_start_matches("ADDIN ")
                        .starts_with("ZOTERO_ITEM ")
            })
            .enumerate()
            .filter(|(_, field)| field.set.is_none() && field.review().issues.contains(&"missing"));
        let first = damaged.next()?;
        let id = match (self.app, safe) {
            (FieldsApp::Libreoffice, _) => "picker-writer-damaged",
            (_, true) => "picker-damaged-kept",
            (FieldsApp::GoogleDocs, _) => "google-docs-damaged",
            _ => "picker-damaged-citation",
        };
        let describe = |(position, field): (usize, &Field)| {
            let text: String = field.text.trim().chars().take(80).collect();
            let position = (position + 1).to_string();
            let mut line = crate::catalogue::say(None, id, &[("position", &position), ("text", &text)]);
            if self.app == FieldsApp::Libreoffice && field.note != 0 {
                let note = if field.endnote {
                    "picker-writer-endnote"
                } else {
                    "picker-writer-footnote"
                };
                line.push(' ');
                line.push_str(&crate::catalogue::say(
                    None,
                    note,
                    &[("number", &field.note.to_string())],
                ));
            }
            line
        };
        let mut message = describe(first);
        if self.app == FieldsApp::Libreoffice {
            for line in damaged.map(describe) {
                message.push('\n');
                message.push_str(&line);
            }
            message.push_str("\n\n");
            message.push_str(&crate::catalogue::say(None, "picker-writer-repair", &[]));
        }
        Some((first.1, message))
    }

    /// The other damaged citations of a document whose damaged citation is
    /// being repaired. They would refuse the repair, and each the other's.
    fn damaged_beside_a_repair(&self) -> Vec<String> {
        if !self.fields.iter().any(Field::repaired) {
            return Vec::new();
        }
        let others = self
            .fields
            .iter()
            .filter(|field| field.set.is_none() && field.damaged());
        others.map(|field| field.id.clone()).collect()
    }
}

impl Engine {
    /// Refresh a document's Zotero fields, inserting and changing citations as asked.
    pub fn document_fields(&self, request: &FieldsRequest, cancel: &Cancellation) -> Result<FieldsResult, EngineError> {
        self.document_fields_moving(request, cancel, &mut |_, _| ())
    }

    /// [`Self::document_fields`]; `moved` hears how much is written, out of how much.
    pub fn document_fields_moving(
        &self,
        request: &FieldsRequest,
        cancel: &Cancellation,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<FieldsResult, EngineError> {
        self.document_fields_with_options(request, None, cancel, moved)
    }

    /// Apply the document's rendering choices in the same refresh as its style and language.
    pub fn document_fields_with_options(
        &self,
        request: &FieldsRequest,
        options: Option<DocumentOptions>,
        cancel: &Cancellation,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<FieldsResult, EngineError> {
        cancel.check()?;
        if request.fields.len() > MAX_FIELDS {
            return Ok(FieldsResult::Refused(FieldsRefusal::TooLarge));
        }
        let damaged = request.damaged_beside_a_repair();
        let mut request = Cow::Borrowed(request);
        let writer = request.app == FieldsApp::Libreoffice;
        let abandoned =
            |field: &Field| field.set.is_none() && (!writer || field.text.is_empty()) && field.placeholder();
        if !damaged.is_empty() || request.fields.iter().any(abandoned) {
            request
                .to_mut()
                .fields
                .retain(|field| !damaged.contains(&field.id) && !abandoned(field));
        }
        match refresh(self, &request, options, !damaged.is_empty(), cancel, moved)? {
            Ok(mut answer) => {
                answer.damaged = damaged;
                Ok(FieldsResult::Refreshed(Box::new(answer)))
            }
            Err(refusal) => Ok(FieldsResult::Refused(refusal)),
        }
    }

    /// Answer a refresh from a library that could not be read now. A saved copy
    /// can be older than the document, so the document keeps its own details.
    pub fn embedded_fields(
        &self,
        request: &FieldsRequest,
        cancel: &Cancellation,
        moved: &mut dyn FnMut(u32, u32),
    ) -> Result<FieldsResult, EngineError> {
        let mut request = request.clone();
        request.current_library = false;
        let mut result = self.document_fields_moving(&request, cancel, moved)?;
        if let FieldsResult::Refreshed(answer) = &mut result {
            answer.outdated = true;
        }
        Ok(result)
    }
}

/// Only the fields with an operation change while `waits`, as they do when the
/// document delays its updates.
fn refresh(
    engine: &Engine,
    request: &FieldsRequest,
    options: Option<DocumentOptions>,
    waits: bool,
    cancel: &Cancellation,
    moved: &mut dyn FnMut(u32, u32),
) -> Result<Result<FieldsAnswer, FieldsRefusal>, EngineError> {
    let operations = request.fields.iter().filter_map(|field| field.set.as_ref());
    let review = operations
        .clone()
        .any(|set| matches!(set, FieldSet::EditBibliography(edits) if edits.is_empty()));
    let count = operations.count();
    if (request.current_library && count != 0) || (review && count != 1) {
        return Err(error(ErrorCode::BadInput));
    }
    // Writer puts a new citation's mark around typed words, as the person asked.
    if let Some(field) = request.fields.iter().find(|field| {
        request.app != FieldsApp::Libreoffice && field.set.is_some() && !field.text.is_empty() && field.placeholder()
    }) {
        return Ok(Err(FieldsRefusal::KeptEdited(field.id.clone())));
    }
    let codes = request.fields.iter().map(|field| field.code.as_str());
    let settled = settled(request.app, request.prefs.as_deref(), codes);
    let unstyled = settled.is_none();
    let (xml, style) = match (settled, request.style.as_deref()) {
        (Some(xml), style) => (xml, style.filter(|_| !request.default_style)),
        (None, Some(style)) => (Prefs::fresh(style, request.app, &random_id(8)), None),
        (None, None) => return Ok(Err(FieldsRefusal::NoStyle)),
    };
    let restyled = style.is_some();
    let locale = request.locale.as_deref();
    // Only sign the style as written when a citation could take it.
    // Otherwise the old fields would look like a native Undo, even
    // on the first refresh after the person accepts a revision.
    let deferred = request.fields.iter().any(|f| f.held)
        && !request
            .fields
            .iter()
            .any(|f| !f.held && f.code.contains("ZOTERO_ITEM "));
    let Some(prefs) = Prefs::read(
        &xml,
        request.app,
        Some(Change {
            style,
            locale,
            options,
            deferred,
        }),
    ) else {
        return Ok(Err(FieldsRefusal::UnreadablePrefs));
    };
    let lost = request.app == FieldsApp::Word && request.fields.is_empty() && prefs.from_writer;
    let resolved = match crate::settings::custom_styles::resolve(&prefs.written.style, prefs.written.locale.as_deref())
    {
        Ok(resolved) => resolved.with_document_options(prefs.options),
        // What happened to the citations matters more than their style.
        Err(ibis_csl::FormatError::UnsupportedStyle | ibis_csl::FormatError::InvalidLocale) if lost => {
            return Ok(Ok(FieldsAnswer {
                prefs: prefs.xml,
                lost,
                ..FieldsAnswer::default()
            }));
        }
        Err(ibis_csl::FormatError::UnsupportedStyle | ibis_csl::FormatError::InvalidLocale) => {
            let title = prefs.title.unwrap_or(prefs.written.style);
            if request.app == FieldsApp::Libreoffice
                && let Some((field, message)) = request.damaged_citation(false)
            {
                return Ok(Err(FieldsRefusal::Damaged {
                    field: field.id.clone(),
                    message: format!("{message}\n\n{}", crate::libreoffice::missing_style(&title)),
                }));
            }
            return Ok(Err(FieldsRefusal::UnknownStyle(title)));
        }
        Err(failure) => return Err(formatter_error(failure)),
    };
    let notes = resolved.writes_notes();
    let raised = resolved.raises_numbers();

    // Decide with the actual document style, including any inherited rules.
    // During an independent insert leave every existing field and list alone.
    let mut filtered;
    let mut warning = None;
    let inserting = count == 1
        && request.fields.iter().any(|field| {
            matches!(field.set, Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)))
                && (field.code.trim().is_empty() || field.placeholder())
        });
    let safe = inserting && resolved.independent_citations();
    let request = if (request.app == FieldsApp::Libreoffice || inserting)
        && let Some((field, message)) = request.damaged_citation(safe)
    {
        if !safe {
            return Ok(Err(FieldsRefusal::Damaged {
                field: field.id.clone(),
                message,
            }));
        }
        warning = Some(message);
        filtered = request.clone();
        // Still validate readable fields, including ownership and library conflicts.
        filtered
            .fields
            .retain(|f| f.set.is_some() || !f.review().issues.contains(&"missing"));
        &filtered
    } else {
        request
    };
    let mut ids = HashSet::new();
    // A held mark cannot be renamed, even when its copy comes first.
    let mut citation_ids = request
        .fields
        .iter()
        .filter(|f| f.held)
        .filter_map(|f| spot(&f.code)?.strip_prefix("citation ").map(str::to_owned))
        .collect::<HashSet<_>>();
    let mut reads = Vec::with_capacity(request.fields.len());
    for field in &request.fields {
        if !ids.insert(field.id.as_str()) {
            return Ok(Err(FieldsRefusal::SameId(field.id.clone())));
        }
        let mut read = match &field.set {
            Some(FieldSet::Bibliography) => Read::Bibliography {
                json: new_list(&field.code),
                suffix: String::new(),
            },
            Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)) if field.code.trim().is_empty() => {
                Read::Citation {
                    json: Map::new(),
                    suffix: String::new(),
                }
            }
            _ => match Read::parse(&field.code) {
                Some(read) => read,
                // A damaged citation has nothing left to keep when it is cited anew.
                None if matches!(field.set, Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_)))
                    && field.code.contains(CITATION) =>
                {
                    Read::Citation {
                        json: Map::new(),
                        suffix: String::new(),
                    }
                }
                None => return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone()))),
            },
        };
        // Both programs use Zotero envelopes. Ownership travels with each
        // citation, so a pasted Zotero field needs its own decision too.
        if let Read::Citation { json, .. } = &mut read
            && needs_adoption(json)
        {
            if !request.adopt_zotero {
                return Ok(Err(FieldsRefusal::ZoteroConfirmation));
            }
            json.insert("ibisManaged".into(), Value::Bool(true));
        }
        if let Read::Citation { json, .. } = &mut read {
            prefs.written.mark(json)?;
        }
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
            (Some(FieldSet::Correct { cites, .. }), _) => cites.len(),
            (_, Read::Citation { json, .. }) => json.get("citationItems").and_then(Value::as_array).map_or(0, Vec::len),
            _ => 0,
        })
        .sum();
    if within_document(wanted).is_err() {
        return Ok(Err(FieldsRefusal::TooLarge));
    }
    let bibliographies = reads
        .iter()
        .filter(|read| matches!(read, Read::Bibliography { .. }))
        .count();
    let mut fresh: BTreeMap<String, Value> = BTreeMap::new();
    let mut moving: BTreeMap<String, ConfirmedWork> = BTreeMap::new();
    for (field, read) in request.fields.iter().zip(&mut reads) {
        cancel.check()?;
        let Some(set) = &field.set else {
            continue;
        };
        if *set == FieldSet::Bibliography && bibliographies > 1 {
            return Ok(Err(FieldsRefusal::SecondBibliography));
        }
        if matches!(set, FieldSet::Bibliography | FieldSet::EditBibliography(_)) {
            if !matches!(read, Read::Bibliography { .. }) {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            }
            continue;
        }
        if matches!((set, &*read), (FieldSet::Restore, Read::Bibliography { .. })) {
            continue;
        }
        let Read::Citation { json, .. } = read else {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        };
        match revise(engine, set, json) {
            Ok(new) => {
                for New { item, can_move } in new {
                    let Some((uri, data)) = first_uri(&item).zip(item.get("itemData").cloned()) else {
                        continue;
                    };
                    if let Some(work) = held_work(&item).filter(|_| can_move) {
                        moving.insert(uri.clone(), work);
                    }
                    fresh.insert(uri, data);
                }
            }
            Err(Err(problem)) => {
                return Ok(Err(FieldsRefusal::Reference {
                    field: field.id.clone(),
                    problem,
                }));
            }
            Err(Ok(failure)) => return Err(failure),
        }
    }

    // One address stands for one work in the whole document.
    for (field, read) in request.fields.iter().zip(&reads) {
        let Read::Citation { json, .. } = read else {
            continue;
        };
        let cited = json.get("citationItems").and_then(Value::as_array);
        if cited.into_iter().flatten().any(|entry| takes_over(entry, &moving)) {
            return Ok(Err(FieldsRefusal::AnotherWork(field.id.clone())));
        }
    }

    let places = request.places.as_deref().unwrap_or_default();
    let steps = plan_moves(notes, raised, places);
    let numbers = numbers_after(&request.fields, places, &steps);

    let current = request.current_library.then(|| engine.state()).transpose()?;
    let mut unresolved: BTreeMap<String, String> = BTreeMap::new();
    let mut from_library: Vec<(&ItemRef, bool, String)> = Vec::new();
    let mut redirects = BTreeMap::new();
    let library = LibraryId::digest(b"references a document carries");
    let mut works = Works::new(
        reads
            .iter()
            .filter_map(|read| match read {
                Read::Bibliography { json, .. } => json.get("ibisEntries")?.as_object(),
                _ => None,
            })
            .flatten()
            .filter_map(|(uri, words)| Some((uri.clone(), words.as_str()?.to_owned())))
            .collect(),
    );
    let mut item_uris = Vec::with_capacity(wanted);
    let mut item_works = Vec::with_capacity(wanted);
    let mut items = Vec::new();
    let mut clusters = Vec::new();
    let mut cited: Vec<Option<usize>> = Vec::with_capacity(reads.len());
    let mut move_fields = Vec::new();
    let mut stayed = 0;
    for ((field, read), note) in request.fields.iter().zip(&mut reads).zip(&numbers) {
        cancel.check()?;
        let Read::Citation { json, .. } = read else {
            cited.push(None);
            continue;
        };
        // A citation beside prose in a note belongs to that sentence in every
        // in-text style, so citations leave their notes only with a note style.
        if count == 0 && (field.note != 0) != notes && (notes || unstyled || prefs.left_notes) {
            if !field.fixed && !field.held {
                move_fields.push(field.id.clone());
            }
            if request.app == FieldsApp::Word && !field.held && (field.note != 0) == (*note != 0) {
                stayed += 1;
            }
        }
        // A copied citation keeps its own identity.
        let id = json.get("citationID").and_then(Value::as_str).map(str::to_owned);
        let id = match id {
            Some(id) if field.held || citation_ids.insert(id.clone()) => id,
            _ => {
                let id = random_id(10);
                citation_ids.insert(id.clone());
                id
            }
        };
        json.insert("citationID".into(), Value::String(id));
        let mut cluster = ibis_csl::Cluster {
            items: Vec::new(),
            note: *note,
            unsorted: is_unsorted(json),
        };
        let Some(Value::Array(list)) = json.get_mut("citationItems") else {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        };
        if list.is_empty() {
            return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
        }
        for entry in list.iter_mut() {
            let Some(mut uri) = first_uri(entry) else {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            };
            if let Some(state) = &current {
                if state.outdated(state.document_record(&uri).map(|(record, _)| &record.id)) {
                    return Ok(match engine.embedded_fields(request, cancel, moved)? {
                        FieldsResult::Refreshed(answer) => Ok(*answer),
                        FieldsResult::Refused(refusal) => Err(refusal),
                    });
                }
                let uris = entry.get("uris").and_then(Value::as_array);
                let uris = uris.map_or(vec![uri.as_str()], |uris| {
                    uris.iter().filter_map(Value::as_str).collect()
                });
                let found = state.cited_work(uris).ok();
                if let Some((record, linked)) = found.filter(|(record, _)| is_still(request.app, entry, record)) {
                    let (live, mut data) = field_record(record)?;
                    if linked {
                        // A link is not a merge. Keep the source identity usable
                        // by the next reader, even on another computer.
                        data.insert("id".into(), json!(uri));
                    } else if live != uri {
                        redirects.insert(uri, live.clone());
                        uri = live;
                        entry["id"] = json!(uri);
                        if let Some(uris) = entry.get_mut("uris").and_then(Value::as_array_mut) {
                            *uris = vec![json!(uri)];
                        } else {
                            entry["uri"] = json!(uri);
                        }
                    }
                    let data = Value::Object(data);
                    let changed = entry.get("itemData") != Some(&data);
                    match from_library.iter_mut().find(|(id, ..)| **id == record.id) {
                        Some((_, seen, _)) => *seen |= changed,
                        None => from_library.push((&record.id, changed, ConfirmedWork::read(record).title)),
                    }
                    entry["itemData"] = data;
                } else {
                    let title = entry["itemData"]["title"].as_str().map(str::trim);
                    let name = title.filter(|title| !title.is_empty()).unwrap_or(&field.text);
                    let name = name.to_owned();
                    unresolved.entry(uri.clone()).or_insert(name);
                }
            }
            let Some((cite, work)) = read_cite(entry, &uri, &library, &mut works, &fresh) else {
                return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
            };
            item_uris.push(uri);
            item_works.push(work);
            cluster.items.push(items.len());
            items.push(cite);
        }
        cited.push(Some(clusters.len()));
        clusters.push(cluster);
    }
    let joined = works.join();
    let mut placed = clusters
        .iter()
        .zip(request.fields.iter().zip(&cited).filter(|(_, cited)| cited.is_some()));
    if let Some((_, (field, _))) =
        placed.find(|(cluster, _)| cluster.items.iter().any(|item| joined[item_works[*item]].is_none()))
    {
        return Ok(Err(FieldsRefusal::UnreadableField(field.id.clone())));
    }
    for (item, work) in items
        .iter_mut()
        .zip(item_works.iter().filter_map(|cited| joined[*cited]))
    {
        item.item.key = format!("record:w{work}");
    }
    works.settle(&mut fresh);

    let mut unprinted = Vec::new();
    let mut newly_unprinted = false;
    if request.places.is_some() {
        let measured: HashSet<_> = places.iter().flat_map(|place| &place.ids).collect();
        if measured != move_fields.iter().collect() {
            return Err(error(ErrorCode::BadInput));
        }
        move_fields.clear();
    }

    let formatted = if clusters.is_empty() {
        None
    } else {
        let snapshot = match ibis_sources::request_records(&library, works.records()) {
            Ok(read) if read.records.len() == works.records().len() => {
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
        let previous = style
            .and_then(|_| Prefs::read(&xml, request.app, None))
            .filter(|old| old.written.style != prefs.written.style && items.iter().any(|item| item.locator.is_some()))
            .map(|old| (old, items.clone()));
        let answer = match engine.render_office(
            &snapshot,
            &resolved,
            office_request(&prefs.written.style, prefs.written.locale.as_deref(), items),
            &clusters,
            cancel,
            moved,
        ) {
            Err(failure) if failure.code == ErrorCode::TimedOut => return Ok(Err(FieldsRefusal::Stalled)),
            Err(failure) if failure.code == ErrorCode::ResourceLimit => return Ok(Err(FieldsRefusal::TooLarge)),
            answer => answer?,
        };
        let field_of = |item: usize| {
            let cluster = clusters.iter().position(|cluster| cluster.items.contains(&item))?;
            let field = cited.iter().position(|cited| *cited == Some(cluster))?;
            Some(request.fields[field].id.clone())
        };
        match answer {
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
            ibis_csl::DocumentAnswer::Formatted(mut formatted) => {
                if request.app == FieldsApp::GoogleDocs {
                    let entries = formatted.entries.iter_mut();
                    for run in entries
                        .flat_map(|entry| entry.margin.iter_mut().chain(&mut entry.content))
                        .chain(formatted.citations.iter_mut().flatten())
                    {
                        run.text.retain(docs_keep);
                    }
                }
                // A page just asked for must show. One the document already has
                // stays in its citation, for a style that prints it.
                for item in &formatted.unprinted_locators {
                    let field = field_of(*item).ok_or_else(|| error(ErrorCode::Internal))?;
                    let asked = request.fields.iter().find(|each| each.id == field);
                    if asked.is_some_and(Field::sets_locator) {
                        return Ok(Err(FieldsRefusal::LocatorNotPrinted(field)));
                    }
                    if !unprinted.contains(&field) {
                        unprinted.push(field);
                    }
                }
                // A style that already left these pages out has lost nothing.
                if !unprinted.is_empty()
                    && let Some((old, items)) = previous
                {
                    let locale = old.written.locale.as_deref();
                    if let Ok(output) = crate::settings::custom_styles::resolve(&old.written.style, locale)
                        && let Ok(ibis_csl::DocumentAnswer::Formatted(before)) = engine.render_office(
                            &snapshot,
                            &output.with_document_options(old.options),
                            office_request(&old.written.style, locale, items),
                            &clusters,
                            cancel,
                            &mut |_, _| (),
                        )
                    {
                        newly_unprinted = formatted
                            .unprinted_locators
                            .iter()
                            .any(|item| !before.unprinted_locators.contains(item));
                    }
                    cancel.check()?;
                }
                Some(formatted)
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
    let delayed = (waits || prefs.options.delay_updates) && count != 0;
    let mut edits = Vec::new();
    let mut kept = Vec::new();
    let mut stale = Vec::new();
    let mut entries = Vec::new();
    let language = prefs
        .written
        .locale
        .as_deref()
        .map(ibis_core::contract::Language::of_document);
    let bibliography_heading = bibliography_heading(Some(&prefs.written.style), notes, language);
    for (((field, read), cited), note) in request.fields.iter().zip(reads).zip(cited).zip(numbers) {
        cancel.check()?;
        if warning.is_some() && field.set.is_none() {
            continue;
        }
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
            correction: None,
        };
        let convert = request.app.needs_conversion(&field.code);
        match read {
            Read::Citation { mut json, suffix } => {
                let (Some(cluster), Some(formatted)) = (cited, &formatted) else {
                    return Err(error(ErrorCode::Internal));
                };
                let runs = &formatted.citations[cluster];
                let plain: String = runs.iter().map(|run| run.text.as_str()).collect();
                let old = json.get("properties").cloned().unwrap_or_else(|| json!({}));
                // A locator or replacement changes the embedded references.
                // Only Restore may discard the person's words.
                let new = matches!(
                    field.set,
                    Some(FieldSet::Citation(_) | FieldSet::ResolvedCitation(_) | FieldSet::Restore)
                );
                let old_plain = old.get("plainCitation").and_then(Value::as_str);
                // Recheck the exact correction against the original field and
                // require the style to actually print the added words.
                let kept_as = if matches!(field.set, Some(FieldSet::Correct { .. }))
                    && affix_correction(field)
                        .is_some_and(|(set, piece)| field.set.as_ref() == Some(&set) && plain.contains(piece.trim()))
                {
                    None
                } else if field.held {
                    Some(KeptReason::Held)
                } else {
                    // An explicit Swap can rebuild a truncated instruction. A
                    // readable citation without plainCitation still owns its text.
                    let swap = matches!(field.set, Some(FieldSet::Citation(_))) && Read::parse(&field.code).is_none();
                    let fresh = swap
                        || field.set == Some(FieldSet::Restore)
                        || new && (inserting || field.placeholder() || field.text == plain && field.repaired());
                    kept_reason(&old, &field.text, fresh)
                };
                // Only a new placeholder has no previous reference to protect.
                if let Some(reason) = kept_as
                    && !inserting
                    && field.replaces_citation(&json)
                {
                    let id = field.id.clone();
                    return Ok(Err(if reason == KeptReason::Held {
                        FieldsRefusal::KeptHeld(id)
                    } else {
                        FieldsRefusal::KeptEdited(id)
                    }));
                }
                if defer || kept_as.is_some() {
                    if let Some(reason) = kept_as {
                        let mut entry = keep(reason);
                        // Held back, every citation waits, not only this one.
                        if !defer
                            && reason == KeptReason::Edited
                            && old_plain.is_some_and(|written| written != plain && written != field.text)
                        {
                            entry.correction = affix_correction(field).map(|(set, _)| set);
                            stale.push((field.text.as_str(), plain));
                        }
                        kept.push(entry);
                    }
                    // The person's text stays, but a copy needs its own identity
                    // and every citation of a work carries its newest record, or
                    // the next refresh would take an older one back.
                    with_fresh_data(&mut json, &fresh);
                    if !field.held && (convert || Read::parse(&field.code).is_some_and(|read| !read.same(&json))) {
                        edits.push(field.edit_code(citation_code(request.app, &json, &suffix)?));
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
                // Corrected details that print the same leave the text, and
                // what the person did to its look, alone.
                let same = !convert
                    && !new
                    && field.text == plain
                    && properties.get("formattedCitation").and_then(Value::as_str) == Some(rtf(runs).as_str());
                properties.insert("plainCitation".into(), Value::String(plain.clone()));
                properties.insert("noteIndex".into(), json!(note));
                json.insert("properties".into(), Value::Object(properties));
                json.entry("schema").or_insert_with(|| json!(SCHEMA));
                let code = citation_code(request.app, &json, &suffix)?;
                if convert
                    || new
                    || field.text != plain
                    || Read::parse(&field.code).is_none_or(|read| !read.same(&json))
                {
                    edits.push(FieldEdit {
                        remove_note: false,
                        id: field.id.clone(),
                        expect: field.code.clone(),
                        code,
                        paragraphs: if same { Vec::new() } else { vec![runs.clone()] },
                        text: plain,
                        indent: None,
                        code_only: same,
                        heading: None,
                    });
                }
            }
            Read::Bibliography { mut json, suffix } => {
                let changes = match &field.set {
                    Some(FieldSet::EditBibliography(changes)) => Some(changes),
                    _ => None,
                };
                let looks = changes.is_some_and(BTreeMap::is_empty);
                let protected = if field.held {
                    Some(KeptReason::Held)
                } else {
                    bibliography_kept(&json, &field.text)
                        .filter(|reason| *reason != KeptReason::Edited || field.set != Some(FieldSet::Restore))
                };
                if let Some(reason) = protected {
                    kept.push(keep(reason));
                }
                // Its entries can be looked at while the list itself is kept.
                if protected.is_some_and(|reason| reason != KeptReason::Edited || !looks) {
                    if convert {
                        edits.push(field.edit_code(bibliography_code(request.app, &json, &suffix)?));
                    }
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
                let mut applied = 0;
                if let Some(formatted) = &formatted {
                    hanging_indent = formatted.hanging_indent;
                    for (entry, item) in formatted.entries.iter().zip(&formatted.entry_items) {
                        let mut runs = entry.margin.clone();
                        if !runs.is_empty() {
                            runs.push(plain_run("\t"));
                        }
                        if let Some(cited) = item.and_then(|i| item_uris.get(i)) {
                            // Changed words may be filed under another URI of the work.
                            let uri = works
                                .uris(cited)
                                .find(|uri| overrides.contains_key(*uri))
                                .unwrap_or(cited);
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
                            if looks {
                                let original = entry.content.iter().map(|run| run.text.as_str()).collect();
                                entries.push((uri.clone(), original, overrides.get(uri).cloned()));
                            }
                            if let Some(custom) = overrides.get(uri) {
                                let mut custom = custom.clone();
                                if request.app == FieldsApp::GoogleDocs {
                                    // Symbols alone stay, and Docs' side refuses them:
                                    // nothing would mean leaving the entry out.
                                    let left: String = custom.chars().filter(|c| docs_keep(*c)).collect();
                                    if !left.trim().is_empty() {
                                        custom = left;
                                    }
                                }
                                if !custom.is_empty() {
                                    runs.push(plain_run(&custom));
                                    paragraphs.push(runs);
                                }
                                continue;
                            }
                        }
                        runs.extend(entry.content.iter().cloned());
                        paragraphs.push(runs);
                    }
                }
                if looks {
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
                if restyled {
                    rename_heading(&mut json, &bibliography_heading);
                }
                let code = bibliography_code(request.app, &json, &suffix)?;
                if field.set.is_some() || normalized(&field.text) != normalized(&text) || code != field.code {
                    edits.push(FieldEdit {
                        remove_note: false,
                        id: field.id.clone(),
                        heading: HeadingEdit::between(&field.code, &code),
                        expect: field.code.clone(),
                        code,
                        paragraphs,
                        text,
                        // A list that hung in its last style stands straight in
                        // one that doesn't. Otherwise its look is the person's.
                        indent: (hanging_indent || restyled).then_some(if hanging_indent {
                            FieldIndent {
                                left_points: 36,
                                first_line_points: -36,
                            }
                        } else {
                            FieldIndent {
                                left_points: 0,
                                first_line_points: 0,
                            }
                        }),
                        code_only: false,
                    });
                }
            }
        }
    }
    let style_back = style.and_then(|_| {
        let previous = Prefs::read(&xml, request.app, None)?.written.style;
        if previous == prefs.written.style {
            return None;
        }
        let title = crate::settings::custom_styles::document_info(&previous)
            .map(|(name, _)| name)
            .or_else(|| ibis_csl::style_title(&previous).ok().map(str::to_owned))?;
        let back = crate::catalogue::say(None, "document-style-back", &[("style", &title)]);
        if !newly_unprinted {
            Some(back)
        } else {
            let pages = crate::catalogue::say(None, "word-pane-unprinted", &[]);
            Some(format!("{pages} {back}"))
        }
    });
    // A measured place can still contain prose. Count what actually stayed,
    // including fixed citations the editor never had to measure. The app names
    // each held one with its own reason, from `kept`.
    if stayed > 0 && move_fields.is_empty() && warning.is_none() {
        warning = Some(crate::catalogue::stayed(stayed));
    }
    Ok(Ok(FieldsAnswer {
        style_back,
        lost,
        bibliography_heading,
        // Refreshing doesn't take away what tells that they were lost.
        prefs: match &request.prefs {
            Some(unchanged) if lost && request.style.is_none() => unchanged.clone(),
            _ => prefs.xml,
        },
        notes,
        raised,
        move_fields,
        steps,
        edits,
        kept,
        stale: stale_edits(&stale),
        from_library: {
            from_library.sort_by_key(|(_, changed, _)| !changed);
            from_library.into_iter().map(|(.., title)| title).collect()
        },
        unresolved: unmatched(unresolved.into_values().collect()),
        unprinted,
        damaged: Vec::new(),
        warning,
        outdated: false,
        entries,
    }))
}

/// Shows the first few citations worded by hand beside what they would be now,
/// and counts the rest.
fn stale_edits(stale: &[(&str, String)]) -> Option<String> {
    const NAMED: usize = 3;
    let clip = |text: &str| {
        const LONGEST: usize = 60;
        let text = text.trim();
        match text.char_indices().nth(LONGEST) {
            Some((end, _)) => format!("{}…", text[..end].trim_end()),
            None => text.to_owned(),
        }
    };
    let (named, rest) = stale.split_at(stale.len().min(NAMED));
    let citations: Vec<_> = named
        .iter()
        .map(|(text, now)| {
            crate::catalogue::say(
                None,
                "document-stale-edit",
                &[("text", &clip(text)), ("now", &clip(now))],
            )
        })
        .collect();
    if citations.is_empty() {
        return None;
    }
    crate::catalogue::counted(
        "document-stale-edits",
        &[("citations", &citations.join("; "))],
        &[("more", rest.len())],
    )
}

/// Names the first few of the references no library matched, and counts the rest.
fn unmatched(mut names: Vec<String>) -> Option<String> {
    const NAMED: usize = 5;
    names.sort();
    let (named, rest) = names.split_at(names.len().min(NAMED));
    let titles = named.join("; ");
    if titles.is_empty() {
        return None;
    }
    crate::catalogue::counted("document-unmatched", &[("titles", &titles)], &[("more", rest.len())])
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
) -> Result<Vec<New>, Result<EngineError, KeyProblem>> {
    let new = match set {
        FieldSet::Citation(_) | FieldSet::ResolvedCitation(_) => {
            let new = match set {
                FieldSet::Citation(cites) => new_items(engine, cites)?,
                FieldSet::ResolvedCitation(cites) => resolved_items(cites)?,
                _ => unreachable!(),
            };
            let items = new.iter().map(|new| new.item.clone()).collect();
            json.insert("citationItems".into(), Value::Array(items));
            // Preserve unsorted, custom and dontUpdate on a whole-cluster edit.
            // Only Restore clears the protection on a manual result.
            new
        }
        FieldSet::Correct { cites, unsorted } => {
            let bad = || Ok(error(ErrorCode::BadInput));
            let own = json.get_mut("citationItems").and_then(Value::as_array_mut);
            let own = own.ok_or_else(bad)?;
            let (mut items, mut new, mut places) = (Vec::with_capacity(cites.len()), Vec::new(), HashSet::new());
            for cite in cites {
                let added = match cite {
                    CorrectedCite::Kept { index, was, now } => {
                        if !places.insert(*index) {
                            return Err(bad());
                        }
                        let mut item = own.get(*index).cloned().ok_or_else(bad)?;
                        correct(item.as_object_mut().ok_or_else(bad)?, was, now);
                        items.push(item);
                        continue;
                    }
                    CorrectedCite::New(cite) => resolved_items(std::slice::from_ref(cite))?,
                    CorrectedCite::Cite(cite) => new_items(engine, std::slice::from_ref(cite))?,
                };
                items.extend(added.iter().map(|new| new.item.clone()));
                new.extend(added);
            }
            if items.is_empty() {
                return Err(bad());
            }
            *own = items;
            if is_unsorted(json) != *unsorted {
                let properties = json.entry("properties").or_insert_with(|| json!({}));
                properties
                    .as_object_mut()
                    .ok_or_else(bad)?
                    .insert("unsorted".into(), json!(unsorted));
            }
            new
        }
        FieldSet::Keep => {
            let properties = json
                .entry("properties")
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or(Ok(error(ErrorCode::BadInput)))?;
            properties.insert("dontUpdate".into(), Value::Bool(true));
            Vec::new()
        }
        FieldSet::Restore => {
            if let Some(properties) = json.get_mut("properties").and_then(Value::as_object_mut) {
                for key in ["custom", "dontUpdate", "plainCitation", "formattedCitation"] {
                    properties.remove(key);
                }
            }
            Vec::new()
        }
        FieldSet::Bibliography | FieldSet::EditBibliography(_) => Vec::new(),
    };
    Ok(new)
}

/// Whether the citation keeps its own order instead of the style's.
fn is_unsorted(json: &Map<String, Value>) -> bool {
    let properties = json.get("properties");
    properties.and_then(|all| all.get("unsorted")).and_then(Value::as_bool) == Some(true)
}

/// Change what the person changed about a reference, and nothing else of it.
fn correct(item: &mut Map<String, Value>, was: &PickerDetails, now: &PickerDetails) {
    if was.locator != now.locator {
        set_locator(item, now.locator.as_ref());
    }
    for (key, was, now) in [
        ("prefix", &was.prefix, &now.prefix),
        ("suffix", &was.suffix, &now.suffix),
    ] {
        if was != now {
            match now {
                Some(text) => item.insert(key.into(), json!(text)),
                None => item.remove(key),
            };
        }
    }
    if was.form != now.form {
        item.remove("author-only");
        item.remove("suppress-author");
        if now.form == Some(CitationForm::YearOnly) {
            item.insert("suppress-author".into(), json!(true));
        }
    }
}

fn set_locator(item: &mut Map<String, Value>, locator: Option<&Locator>) {
    item.remove("locator");
    item.remove("label");
    if let Some(locator) = locator {
        item.insert("locator".into(), Value::String(locator.value.clone()));
        item.insert("label".into(), Value::String(label_name(locator.term)));
    }
}

/// A citation item written now, and whether its address can go to another work.
struct New {
    item: Value,
    can_move: bool,
}

/// Citation items for new references: their share-safe CSL-JSON, carried in
/// the document, and a URI that is the same wherever the reference is cited.
fn new_items(engine: &Engine, cites: &[FieldCite]) -> Result<Vec<New>, Result<EngineError, KeyProblem>> {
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
        items.push(New {
            can_move: !ibis_core::zotero::is_item_key(&record.id.key),
            item: field_item(
                identity,
                data,
                cite.locator.as_ref(),
                &cite.prefix,
                &cite.suffix,
                cite.suppress_author,
            ),
        });
    }
    Ok(items)
}

fn resolved_items(cites: &[PickerWordReference]) -> Result<Vec<New>, Result<EngineError, KeyProblem>> {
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
            Ok(New {
                can_move: !cite.in_zotero,
                item: field_item(
                    cite.identity.clone(),
                    data,
                    cite.locator.as_ref(),
                    &cite.prefix,
                    &cite.suffix,
                    cite.suppress_author,
                ),
            })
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

impl super::State {
    /// The one reference every known address of a cited work leads to, and
    /// whether the document keeps those addresses, as another reader needs them.
    pub(super) fn cited_work<'a>(
        &self,
        uris: impl IntoIterator<Item = &'a str>,
    ) -> Result<(&ibis_core::contract::Record, bool), super::Problem> {
        let mut found: Option<&ibis_core::contract::Record> = None;
        let mut keep = false;
        for uri in uris {
            let Some((record, linked)) = self.document_record(uri) else {
                keep = true;
                continue;
            };
            if found.replace(record).is_some_and(|other| other.id != record.id) {
                return Err(super::Problem::Ambiguous);
            }
            keep |= linked;
        }
        Ok((found.ok_or(super::Problem::Missing)?, keep))
    }

    /// Resolve against one publication, including Zotero's own item addresses.
    /// Never look up a citation key or a title.
    fn document_record(&self, uri: &str) -> Option<(&ibis_core::contract::Record, bool)> {
        let snapshot = self.index.snapshot();
        if let Some(record) = snapshot.cited_record(uri) {
            return Some((record, false));
        }
        if let Some((origin, key)) = ibis_core::zotero::item_uri(uri) {
            let found = super::zotero_item(self, origin, key).ok()?;
            return Some((found.object.as_record()?, true));
        }
        None
    }

    /// Whether the library a cited reference comes from could not be read
    /// again. A reference that isn't found, or whose source isn't known, may
    /// come from any that failed.
    fn outdated(&self, id: Option<&ItemRef>) -> bool {
        let failed = |library: &LibraryId| {
            self.libraries
                .get(library)
                .is_some_and(|info| info.refresh_error.is_some())
        };
        let known = |id: &&ItemRef| {
            let kind = self.libraries.get(&id.library).map(|info| info.kind);
            kind != Some(ibis_core::contract::LibraryKind::Snapshot)
        };
        match id.filter(known) {
            Some(source) => failed(&source.library),
            None => self.libraries.keys().any(failed),
        }
    }
}

/// Docs drops the other characters from what it inserts, and Ibis marks its
/// text there by length.
fn docs_keep(c: char) -> bool {
    !matches!(c, '\0'..='\u{8}' | '\u{c}'..='\u{1f}' | '\u{e000}'..='\u{f8ff}')
}

/// The work a citation item holds, when it carries one.
fn held_work(entry: &Value) -> Option<ConfirmedWork> {
    let data = entry.get("itemData")?.as_object()?;
    Some(ConfirmedWork::of(&data.clone().into()))
}

/// Whether a reference is still the work a citation holds. Whoever can edit a
/// Google document can change the script that asks for it, so there an address
/// gets nothing: the document has to describe the same work already.
fn is_still(app: FieldsApp, entry: &Value, record: &ibis_core::contract::Record) -> bool {
    match held_work(entry) {
        Some(work) if app == FieldsApp::GoogleDocs => work.described(record),
        Some(work) => work.still(record),
        None => app != FieldsApp::GoogleDocs,
    }
}

/// Whether one of the works to cite now has the address of another that `entry` holds.
fn takes_over(entry: &Value, new: &BTreeMap<String, ConfirmedWork>) -> bool {
    let beside = entry.get("uris").and_then(Value::as_array).into_iter().flatten();
    let first = first_uri(entry);
    let mut uris = beside.filter_map(Value::as_str).chain(first.as_deref());
    uris.any(|uri| {
        new.get(uri)
            .is_some_and(|new| held_work(entry).is_some_and(|held| !held.can_be(new)))
    })
}

/// The URI a citation item's work is known by: its first, as Zotero matches them.
fn needs_adoption(json: &Map<String, Value>) -> bool {
    json.get("ibisManaged") != Some(&Value::Bool(true))
        && json
            .get("citationItems")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| first_uri(item).is_some_and(|uri| !uri.starts_with("urn:ibis:")))
            })
}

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

fn read_locator(entry: &Map<String, Value>) -> Option<Option<Locator>> {
    let value = match entry.get("locator") {
        Some(Value::String(value)) if !value.is_empty() => value.clone(),
        Some(Value::Number(value)) => value.to_string(),
        None | Some(Value::Null | Value::String(_)) => return Some(None),
        _ => return None,
    };
    let term = match entry.get("label") {
        None => LocatorTerm::Page,
        Some(label) => LocatorTerm::labelled(label.as_str()?)?,
    };
    Some(Some(Locator { term, value }))
}

impl Field {
    /// The CSL style a document is written in.
    pub fn document_style<'a>(
        app: FieldsApp,
        prefs: Option<&str>,
        codes: impl Iterator<Item = &'a str>,
    ) -> Option<String> {
        Self::document_preferences(app, prefs, codes).map(|(style, _, _)| style)
    }

    /// The style, language and rendering choices in effect after any Undo.
    pub fn document_preferences<'a>(
        app: FieldsApp,
        prefs: Option<&str>,
        codes: impl Iterator<Item = &'a str>,
    ) -> Option<(String, Option<String>, DocumentOptions)> {
        let prefs = Prefs::read(&settled(app, prefs, codes)?, app, None)?;
        Some((prefs.written.style, prefs.written.locale, prefs.options))
    }

    /// The same citations as `app` stores them, for a document going from one
    /// program's file format to the other's: its preferences, and an edit for
    /// each field whose wrapper changes. Every text, reference and owner stays
    /// as it is, so this asks for no consent and needs no style.
    pub fn carry(app: FieldsApp, prefs: Option<&str>, fields: &[Self]) -> (Option<String>, Vec<FieldEdit>) {
        let edits = fields
            .iter()
            .filter_map(|field| Some(field.edit_code(rewrap(app, &field.code)?)))
            .collect();
        let prefs = prefs.map(|xml| Prefs::read(xml, app, None).map_or_else(|| xml.to_owned(), |prefs| prefs.xml));
        (prefs, edits)
    }

    /// The references of a citation in stored order, even when the style sorts
    /// their displayed text; `None` when one can't be read.
    pub(crate) fn cited(code: &str) -> Option<Vec<Cited>> {
        let Read::Citation { json, .. } = Read::parse(code)? else {
            return None;
        };
        let items = json.get("citationItems")?.as_array()?.iter().map(|item| {
            let item = item.as_object()?;
            let text = |key: &str| {
                let text = item.get(key).and_then(Value::as_str).unwrap_or_default();
                (!text.is_empty()).then(|| text.to_owned())
            };
            let year_only = item.get("suppress-author").and_then(Value::as_bool) == Some(true);
            Some(Cited {
                data: item.get("itemData")?.as_object()?.clone(),
                details: PickerDetails {
                    locator: read_locator(item)?,
                    prefix: text("prefix"),
                    suffix: text("suffix"),
                    form: year_only.then_some(CitationForm::YearOnly),
                },
            })
        });
        items.collect::<Option<Vec<_>>>().filter(|items| !items.is_empty())
    }

    pub fn needs_zotero_consent(&self) -> bool {
        matches!(Read::parse(&self.code), Some(Read::Citation { json, .. }) if needs_adoption(&json))
    }

    pub(crate) fn unsorted(code: &str) -> bool {
        matches!(Read::parse(code), Some(Read::Citation { json, .. }) if is_unsorted(&json))
    }

    /// Whether two codes are one citation with the same references, however it
    /// was numbered or drawn in between. Writer's own mark goes with it: one
    /// pasted from a copy has another.
    pub fn same_citation(one: &str, other: &str) -> bool {
        let read = |code: &str| match Read::parse(code)? {
            Read::Citation { mut json, suffix } => {
                Some((json.remove("citationID"), json.remove("citationItems")?, suffix))
            }
            Read::Bibliography { .. } => None,
        };
        read(one).is_some_and(|one| Some(one) == read(other))
    }
}

/// A reference as a citation in a document has it.
pub(crate) struct Cited {
    pub data: Map<String, Value>,
    pub details: PickerDetails,
}

/// One citation item as the formatter reads it, and its number in `works`,
/// which names its record once every citation is read.
fn read_cite(
    entry: &Value,
    uri: &str,
    library: &LibraryId,
    works: &mut Works,
    fresh: &BTreeMap<String, Value>,
) -> Option<(CitationItem, usize)> {
    let entry = entry.as_object()?;
    let work = works.cited(uri, entry, fresh);
    let text = |key: &str| entry.get(key).and_then(Value::as_str).unwrap_or_default();
    let flag = |key: &str| entry.get(key).and_then(Value::as_bool).unwrap_or(false);
    let locator = read_locator(entry)?;
    let item = CitationItem {
        form: flag("author-only").then_some(CitationForm::AuthorOnly),
        locator,
        prefix: super::format::plain(text("prefix")),
        suffix: super::format::plain(text("suffix")),
        suppress_author: flag("suppress-author"),
        ..CitationItem::new(ibis_core::contract::ItemRef {
            library: library.clone(),
            key: String::new(),
        })
    };
    Some((item, work))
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

#[cfg(test)]
#[path = "fields_tests.rs"]
mod tests;
