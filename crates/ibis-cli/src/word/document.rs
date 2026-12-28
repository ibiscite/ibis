//! What every desktop Word client does, as `plugins/word/client.mjs` does it
//! for the pane: read the document's Zotero fields, ask the engine's `fields`
//! method what to write, and write it into the same document only if nothing
//! changed meanwhile. The document side is a [`Document`]: Apple Events on the
//! Mac, COM on Windows, and a stand-in in tests.
#[cfg(any(target_os = "macos", windows, test))]
use ibis_core::contract::picker::{WordInsertion, WordRefusal};
use ibis_core::contract::{DisplayRun, Script};
use ibis_engine::{
    CitationPlace, Field, FieldCite, FieldEdit, FieldIndent, FieldSet, FieldsAnswer, FieldsApp, FieldsRefusal,
    FieldsRequest, FieldsResult, KeptReason, MoveStep, WordInsertion as Insertion,
};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The code of a citation field before the engine fills it in.
pub(crate) const PLACEHOLDER: &str = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
pub(super) const BIBLIOGRAPHY: &str =
    " ADDIN ZOTERO_BIBL {\"uncited\":[],\"omitted\":[],\"custom\":[]} CSL_BIBLIOGRAPHY ";
pub(super) const PREF: &str = "ZOTERO_PREF_";
const PREF_PIECE: usize = 255;

/// One Zotero field as the document holds it. `id` is `b<n>` in the text,
/// `n<note>.<n>` in a footnote and `e<note>.<n>` in an endnote; `at` orders a
/// note's fields at its reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
pub(crate) struct DocField {
    pub id: String,
    #[serde(skip)]
    pub at: i64,
    pub note: u32,
    pub code: String,
    pub text: String,
    /// It stands where no note can, such as a caption's frame.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// Its text holds more than Ibis can write again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
}

/// The front document's name, its preferences as `(name, value)` pieces, and its fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Snapshot {
    pub name: String,
    pub prefs: Option<String>,
    pub fields: Vec<DocField>,
    /// Every footnote and endnote, with or without a citation.
    #[serde(skip)]
    pub notes: usize,
    /// Whether Track Changes is on.
    #[serde(skip)]
    pub tracked: bool,
}

/// Whether a field is a citation or a bibliography, not another that only
/// names Zotero, such as a link to a bookmark it made.
fn is_citation(code: &str) -> bool {
    let code = code.trim_start();
    let code = code.strip_prefix("ADDIN ").unwrap_or(code);
    ["ZOTERO_ITEM ", "ZOTERO_BIBL "]
        .iter()
        .any(|kind| code.starts_with(kind))
}

impl Snapshot {
    /// The citation of the text that starts here, for the picker to open on.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn citation_at(&self, start: i64) -> Option<ibis_engine::Asked> {
        let here = |field: &&DocField| field.note == 0 && field.at == start && !field.code.contains("ZOTERO_BIBL ");
        self.asked(FieldsApp::Word, self.fields.iter().find(here)?)
    }

    /// This citation, as [`Snapshot::find_asked`] finds it again.
    pub(crate) fn asked(&self, app: FieldsApp, field: &DocField) -> Option<ibis_engine::Asked> {
        if !self.fields.contains(field) {
            return None;
        }
        let codes = self.fields.iter().map(|field| field.code.as_str());
        let alone = self.like(&field.code).count() == 1;
        Some(ibis_engine::Asked {
            document: self.name.clone(),
            id: field.id.clone(),
            code: field.code.clone(),
            text: field.text.clone(),
            style: Field::document_style(app, self.prefs.as_deref(), codes),
            among: (!alone).then(|| self.citations()),
        })
    }

    /// The citation the picker was opened on, where the document has it now.
    ///
    /// Its number is only its place in the list, which any citation added before it
    /// moves. So of several alike it counts only while the whole list is the same.
    fn find_asked(&self, asked: &ibis_engine::Asked) -> Option<DocField> {
        if self.name != asked.document {
            return None;
        }
        if let Some(among) = &asked.among {
            let same = |field: &&DocField| field.id == asked.id && field.code == asked.code;
            let field = self.fields.iter().find(same)?;
            return (self.citations() == *among).then(|| field.clone());
        }
        let mut like = self.like(&asked.code);
        let only = like.next()?;
        like.next().is_none().then(|| only.clone())
    }

    /// Those that cite the same. A refresh writes a citation's own numbers again.
    fn like<'a>(&'a self, code: &'a str) -> impl Iterator<Item = &'a DocField> {
        let like = move |field: &&DocField| field.code == code || Field::same_citation(&field.code, code);
        self.fields.iter().filter(like)
    }

    /// The citations in their order, as one short value.
    fn citations(&self) -> String {
        let mut all = Sha256::new();
        for field in &self.fields {
            all.update((field.code.len() as u64).to_le_bytes());
            all.update(&field.code);
        }
        all.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// Orders fields as the document does and joins the preference pieces.
    pub(crate) fn new(name: String, mut pieces: Vec<(String, String)>, mut fields: Vec<DocField>) -> Self {
        // Fields in one note share its position and arrive in Word's order.
        fields.sort_by_key(|field| field.at);
        fields.retain(|field| is_citation(&field.code));
        pieces.retain(|(name, _)| name.starts_with(PREF));
        pieces.sort_by_key(|(name, _)| name[PREF.len()..].parse::<u32>().unwrap_or(u32::MAX));
        let prefs: String = pieces.into_iter().map(|(_, value)| value).collect();
        Self {
            name,
            prefs: (!prefs.is_empty()).then_some(prefs),
            fields,
            notes: 0,
            tracked: false,
        }
    }

    pub(crate) fn fields(&self) -> impl Iterator<Item = Field> + '_ {
        self.fields.iter().map(|field| Field {
            id: field.id.clone(),
            code: field.code.clone(),
            text: field.text.clone(),
            note: field.note,
            endnote: field.id.starts_with('e'),
            fixed: field.fixed,
            held: field.held,
            set: None,
        })
    }

    fn check(&self, now: &Self) -> Result<(), Problem> {
        if now.name != self.name {
            return Err(Problem::Switched);
        }
        if now.shape() != self.shape() {
            return Err(Problem::Changed);
        }
        Ok(())
    }

    /// A move must land in the story and note the formatter used. Undo can
    /// restore exactly the old words and field order, with none of the moves.
    fn follow(
        &self,
        moved: &Self,
        answer: FieldsAnswer,
        places: Option<&[CitationPlace]>,
    ) -> Result<FieldsAnswer, Problem> {
        if moved.name != self.name {
            return Err(Problem::Switched);
        }
        if moved.prefs != self.prefs || moved.fields.len() != self.fields.len() {
            return Err(Problem::Halfway);
        }
        if let Some(places) = places {
            let count = answer.steps.iter().try_fold(self.notes, |count, step| match step {
                MoveStep::ToNote { .. } => count.checked_add(1),
                MoveStep::ToText { .. } => count.checked_sub(1),
            });
            let numbers = answer.note_numbers(&self.fields().collect::<Vec<_>>(), places);
            if count != Some(moved.notes) {
                return Err(Problem::Halfway);
            }
            for ((before, now), note) in self.fields.iter().zip(&moved.fields).zip(numbers) {
                let kind = if note == 0 {
                    'b'
                } else if before.id.starts_with('e') {
                    'e'
                } else {
                    'n'
                };
                if now.note != note || !now.id.starts_with(kind) {
                    return Err(Problem::Halfway);
                }
            }
        }
        for (before, now) in self.fields.iter().zip(&moved.fields) {
            if before.held != now.held || before.code.trim() != now.code.trim() || before.text != now.text {
                return Err(Problem::Halfway);
            }
        }
        self.remap(moved, answer, None).ok_or(Problem::Halfway)
    }

    /// Reuses a projected insertion's `answer` for `next` when the new field
    /// `id` landed at the end with the projected flags and every other field
    /// kept its order and flags.
    fn reuse(&self, next: &Self, id: &str, app: FieldsApp, code: &str, answer: FieldsAnswer) -> Option<FieldsAnswer> {
        if next.notes != self.notes
            || next.tracked != self.tracked
            || next.name != self.name
            || next.prefs != self.prefs
            || next.fields.len() != self.fields.len()
        {
            return None;
        }
        let (added, rest) = next.fields.split_last()?;
        let (pending, before) = self.fields.split_last()?;
        if added.id != id
            || added.note != pending.note
            || added.fixed != pending.fixed
            || added.held != pending.held
            || added.id.starts_with('e')
        {
            return None;
        }
        let suffix = if added.code == code {
            None
        } else if app == FieldsApp::Libreoffice {
            Some(writer_suffix(&added.code, code)?)
        } else {
            return None;
        };
        if rest.iter().zip(before).any(|(now, before)| {
            now.code != before.code
                || now.text != before.text
                || now.note != before.note
                || now.fixed != before.fixed
                || now.held != before.held
                || now.id.starts_with('e') != before.id.starts_with('e')
        }) {
            return None;
        }
        self.remap(next, answer, suffix.map(|suffix| (id, suffix)))
    }

    fn remap(&self, next: &Self, mut answer: FieldsAnswer, writer: Option<(&str, &str)>) -> Option<FieldsAnswer> {
        let mut seen = std::collections::HashSet::with_capacity(next.fields.len());
        if !next.fields.iter().all(|field| seen.insert(field.id.as_str())) {
            return None;
        }
        let ids: std::collections::HashMap<_, _> = self
            .fields
            .iter()
            .zip(&next.fields)
            .map(|(before, now)| (before.id.as_str(), now))
            .collect();
        if ids.len() != self.fields.len() {
            return None;
        }
        let map_id = |old: &mut String| {
            old.clone_from(&ids.get(old.as_str())?.id);
            Some(())
        };
        for edit in &mut answer.edits {
            let now = ids.get(edit.id.as_str())?;
            edit.id.clone_from(&now.id);
            edit.expect.clone_from(&now.code);
            if let Some((id, suffix)) = writer
                && edit.id == id
            {
                let (base, tail) = edit.code.rsplit_once(" RND")?;
                if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return None;
                }
                edit.code = format!("{base} {suffix}");
            }
        }
        for kept in &mut answer.kept {
            map_id(&mut kept.id)?;
        }
        for field in answer
            .move_fields
            .iter_mut()
            .chain(&mut answer.unprinted)
            .chain(&mut answer.damaged)
        {
            map_id(field)?;
        }
        for step in &mut answer.steps {
            match step {
                MoveStep::ToNote { id, .. } => map_id(id)?,
                MoveStep::ToText { citations } => {
                    for citation in citations {
                        map_id(&mut citation.id)?;
                    }
                }
            }
        }
        Some(answer)
    }

    /// A range can become unreadable or partly revised without changing its
    /// code or text. Its position alone can change without invalidating a write.
    fn shape(&self) -> Shape<'_> {
        (
            &self.prefs,
            self.fields
                .iter()
                .map(|f| (f.id.as_str(), f.code.as_str(), f.text.as_str(), f.note, f.held))
                .collect(),
        )
    }
}

type Shape<'a> = (&'a Option<String>, Vec<(&'a str, &'a str, &'a str, u32, bool)>);

fn writer_suffix<'a>(now: &'a str, bare: &str) -> Option<&'a str> {
    let suffix = now.strip_prefix(bare)?.strip_prefix(' ')?;
    let id = suffix.strip_prefix("RND")?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(suffix)
}

/// One write, as the desktop scripts take it: the text with `\r` between
/// paragraphs and its formatting as `(start, end, flags)` spans counted in
/// UTF-16 units, as Word counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Edit {
    pub id: String,
    pub expect: String,
    pub old_text: String,
    pub code: String,
    pub text: String,
    pub spans: Vec<(usize, usize, String)>,
    pub indent: Option<FieldIndent>,
    pub code_only: bool,
    /// The engine's edit as it came, for a client that writes runs itself.
    pub source: FieldEdit,
}

impl Edit {
    fn new(edit: &FieldEdit, old_text: &str) -> Self {
        let mut spans = Vec::new();
        let mut offset = 0;
        for (index, runs) in edit.paragraphs.iter().enumerate() {
            if index > 0 {
                offset += 1;
            }
            for run in runs {
                let end = offset + run.text.encode_utf16().count();
                let flags = flags(run);
                if !flags.is_empty() && end > offset {
                    spans.push((offset, end, flags));
                }
                offset = end;
            }
        }
        Self {
            id: edit.id.clone(),
            expect: edit.expect.clone(),
            old_text: old_text.to_owned(),
            code: edit.code.clone(),
            text: if edit.code_only {
                String::new()
            } else {
                edit.paragraphs
                    .iter()
                    .map(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\r")
            },
            spans,
            indent: edit.indent,
            code_only: edit.code_only,
            source: edit.clone(),
        }
    }
}

fn flags(run: &DisplayRun) -> String {
    [
        (run.italic, 'i'),
        (run.bold, 'b'),
        (run.small_caps, 'c'),
        (run.underline, 'u'),
        (run.script == Script::Superscript, 'p'),
        (run.script == Script::Subscript, 's'),
    ]
    .into_iter()
    .filter_map(|(on, flag)| on.then_some(flag))
    .collect()
}

/// Preferences stored in pieces of at most 255 UTF-16 units, as Zotero stores them.
pub(crate) fn pref_pieces(prefs: &str) -> Vec<(String, String)> {
    let mut pieces = Vec::new();
    let (mut start, mut units) = (0, 0);
    for (at, ch) in prefs.char_indices() {
        if units + ch.len_utf16() > PREF_PIECE {
            pieces.push((format!("{PREF}{}", pieces.len() + 1), prefs[start..at].to_owned()));
            start = at;
            units = 0;
        }
        units += ch.len_utf16();
    }
    if start < prefs.len() {
        pieces.push((format!("{PREF}{}", pieces.len() + 1), prefs[start..].to_owned()));
    }
    pieces
}

/// Why a Word command stopped. The words never quote the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Problem {
    /// Word did not do what it was asked, with its error number when it gave one.
    Word(Option<i64>),
    /// Word failed to return a read-only response before the deadline.
    #[cfg(target_os = "macos")]
    ReadTimedOut,
    /// No document is open in Word, or Word is not running.
    NoDocument,
    /// Another document came to the front while Ibis worked.
    Switched,
    /// The document changed between reading and writing.
    Changed,
    /// An interrupted mutation may still have reached Word.
    ChangeUnconfirmed,
    /// Word stopped answering while Ibis had turned Track Changes off.
    #[cfg(any(target_os = "macos", windows, test))]
    TrackingOff,
    /// A change stopped with only a part of it in the document.
    Halfway,
    Damaged(String),
    /// The engine refused, with its reason.
    Refused(String),
    MissingStyle(String),
    /// The engine could not be asked.
    Engine,
    /// The selection is not in the main text.
    #[cfg(any(target_os = "macos", windows))]
    Selection,
    /// The document is read-only or protected against editing.
    #[cfg(any(target_os = "macos", windows))]
    Protected,
    /// macOS has not let Ibis control Word (Apple Events error -1743).
    #[cfg(target_os = "macos")]
    Automation,
}

impl Problem {
    /// The same stop, for the app that asked.
    #[cfg(any(target_os = "macos", windows, test))]
    pub(crate) fn insertion(&self) -> WordInsertion {
        let reason = match self {
            Self::Damaged(message) => {
                return WordInsertion::Damaged {
                    message: message.clone(),
                };
            }
            Self::ChangeUnconfirmed | Self::Halfway => return WordInsertion::Unconfirmed {},
            #[cfg(any(target_os = "macos", windows, test))]
            Self::TrackingOff => return WordInsertion::TrackingOff {},
            #[cfg(target_os = "macos")]
            Self::Automation => WordRefusal::Automation,
            #[cfg(target_os = "macos")]
            Self::ReadTimedOut => WordRefusal::Failed,
            #[cfg(any(target_os = "macos", windows))]
            Self::Selection => WordRefusal::Selection,
            #[cfg(any(target_os = "macos", windows))]
            Self::Protected => WordRefusal::Protected,
            Self::NoDocument => WordRefusal::NoDocument,
            Self::Switched => WordRefusal::NotInFront,
            Self::Changed => WordRefusal::Changed,
            Self::MissingStyle(_) => WordRefusal::Style,
            Self::Refused(reason) => match reason.as_str() {
                "zotero-confirmation" => WordRefusal::Zotero,
                "unreadable-prefs" | "unreadable-field" | "same-id" => WordRefusal::Unreadable,
                "citation-changed" => WordRefusal::Changed,
                "kept-edited" => WordRefusal::Edited,
                "kept-held" => WordRefusal::Held,
                "reference" => WordRefusal::Reference,
                "another-work" => WordRefusal::AnotherWork,
                "citation" => WordRefusal::Citation,
                "locator-not-printed" => WordRefusal::Locator,
                "no-style" | "unknown-style" | "style-cannot-write" => WordRefusal::Style,
                "too-large" => WordRefusal::TooLarge,
                _ => WordRefusal::Failed,
            },
            Self::Word(_) | Self::Engine => WordRefusal::Failed,
        };
        WordInsertion::Refused { reason }
    }

    /// Whether the document was found to be another, or changed, before
    /// anything was done to it.
    fn refused(&self) -> bool {
        #[cfg(any(target_os = "macos", windows))]
        if matches!(self, Self::Selection | Self::Protected) {
            return true;
        }
        matches!(self, Self::Switched | Self::Changed | Self::NoDocument)
    }

    /// Whether Track Changes may still be off, which a person has to know.
    fn tracking_off(&self) -> bool {
        #[cfg(any(target_os = "macos", windows, test))]
        return matches!(self, Self::TrackingOff);
        #[cfg(not(any(target_os = "macos", windows, test)))]
        false
    }

    pub(crate) fn sentence(&self) -> String {
        match self {
            Self::Damaged(message) => message.clone(),
            Self::Word(Some(code)) => format!("Word did not do it (error {code})."),
            Self::Word(None) => "Word did not do it.".to_owned(),
            #[cfg(target_os = "macos")]
            Self::ReadTimedOut => "Word did not finish reading the document in time.".to_owned(),
            Self::NoDocument => "Open a document in Word first.".to_owned(),
            Self::Switched => "Another document came to the front; nothing more was changed.".to_owned(),
            Self::Changed => "The document changed while Ibis worked. Try again.".to_owned(),
            Self::ChangeUnconfirmed => "Word didn’t confirm the change. Check the document before retrying.".to_owned(),
            #[cfg(any(target_os = "macos", windows, test))]
            Self::TrackingOff => ibis_engine::catalogue::text("word-pane-action-tracking", None, &[])
                .unwrap_or_else(|| Self::Halfway.sentence()),
            Self::Halfway => ibis_engine::catalogue::text("word-pane-action-halfway", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            Self::MissingStyle(style) => {
                let message = Self::Refused("unknown-style".into()).sentence();
                if ibis_engine::outputs::is_custom_style(style) {
                    message
                } else {
                    format!("{style} — {message}")
                }
            }
            Self::Refused(reason) if reason == "citations-lost" => {
                ibis_engine::catalogue::text("word-pane-citations-lost", None, &[]).unwrap_or_else(|| reason.clone())
            }
            Self::Refused(reason) if reason == "no-citations" => "This document has no citations yet.".to_owned(),
            Self::Refused(reason) if reason == "no-style" => {
                "This document has no Ibis citations yet, so there is nothing to update.".to_owned()
            }
            Self::Refused(reason) => ibis_engine::catalogue::text(&format!("word-pane-refusal-{reason}"), None, &[])
                .unwrap_or_else(|| format!("Ibis could not write this citation: {reason}.")),
            Self::Engine => "Ibis could not be asked.".to_owned(),
            #[cfg(any(target_os = "macos", windows))]
            Self::Selection => ibis_engine::catalogue::text("word-pane-action-selection", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            #[cfg(any(target_os = "macos", windows))]
            Self::Protected => ibis_engine::catalogue::text("word-pane-action-protected", None, &[])
                .unwrap_or_else(|| Self::Changed.sentence()),
            #[cfg(target_os = "macos")]
            Self::Automation => "macOS hasn’t let Ibis control Word. In System Settings → Privacy & Security → \
                                 Automation, turn on Microsoft Word under Ibis."
                .to_owned(),
        }
    }
}

/// The front document in Word.
pub(crate) trait Document {
    fn confirm_zotero(&mut self) -> Result<(), Problem> {
        Err(Problem::Refused("zotero-confirmation".into()))
    }
    fn read(&mut self) -> Result<Snapshot, Problem>;
    fn capture_placement(&mut self, _bibliography: bool) -> Result<(), Problem> {
        Ok(())
    }
    /// Adds an empty field with `insert`'s code at the end of the selection and
    /// returns its id. A bibliography with a heading gets its own paragraph
    /// under it, unless one the person wrote is just above.
    fn placeholder(&mut self, insert: Insertion) -> Result<String, Problem>;
    /// What the app itself put in the last placeholder, where it says so.
    fn shown(&self) -> Option<&str> {
        None
    }
    /// Removes the placeholder `id`, only while it is still empty, and the
    /// space Ibis put before it.
    fn remove(&mut self, id: &str, code: &str) -> Result<(), Problem>;
    /// Check every field's code and text before writing any edit. Write
    /// preferences last because Undo does not bring them back.
    fn write(&mut self, prefs: Option<&[(String, String)]>, edits: &[Edit]) -> Result<(), Problem>;
    /// Whether both convert and write check the entire last read themselves
    /// and places uses the field ids from that same read.
    fn checks_last_read(&self) -> bool {
        false
    }
    /// What stands around the citations `ids`, in document order: each in the
    /// text when they go into `notes`, or else by the note holding them.
    fn places(&mut self, notes: bool, ids: &[String]) -> Result<Vec<CitationPlace>, Problem>;
    /// Carries out the engine's steps in order. Each field keeps its code and
    /// text. A refusal means that none was carried out.
    fn convert(&mut self, steps: &[MoveStep]) -> Result<(), Problem>;
    /// Starts (`true`) or ends one Undo step around a command's writes, where
    /// the app can group them.
    fn undo_step(&mut self, _open: bool) -> Result<(), Problem> {
        Ok(())
    }
}

/// What a command asks of the document.
pub(crate) enum Command {
    /// A citation at the selection.
    Insert(Vec<FieldCite>),
    InsertResolved(Vec<ibis_core::contract::picker::PickerWordReference>),
    Revise(DocField, FieldSet),
    /// What the picker made of the citation it was opened on.
    Correct(ibis_engine::Corrected),
    Bibliography,
    /// From the records the document carries.
    Refresh,
    /// From the same references as the library has them now.
    RefreshFromLibrary,
}

impl Command {
    fn refreshes(&self) -> bool {
        matches!(self, Self::Refresh | Self::RefreshFromLibrary)
    }
}

/// What happened to the document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
pub(crate) enum Outcome {
    /// Every write landed, apart from fields kept as edited.
    Written {
        written: usize,
        kept: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        style_back: Option<String>,
        /// The style leaves out pages the person entered.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        unprinted: bool,
        /// Those of `kept` whose text the person changed.
        #[serde(skip_serializing_if = "is_zero")]
        edited: usize,
        /// Those of `kept` whose text holds more than Ibis can write again.
        #[serde(skip_serializing_if = "is_zero")]
        held: usize,
        /// Names the edited ones that are out of date by now.
        #[serde(skip_serializing_if = "Option::is_none")]
        stale: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
        /// Names the references the current library does not have.
        #[serde(skip_serializing_if = "Option::is_none")]
        unresolved: Option<String>,
        /// The library could not be read, so the document kept its own details.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        outdated: bool,
        /// Track Changes is on, and does not show what Ibis rewrote.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        tracked: bool,
    },
}

impl Outcome {
    /// The document needed no change.
    pub(crate) fn nothing() -> Self {
        Self::Written {
            written: 0,
            kept: 0,
            style_back: None,
            unprinted: false,
            edited: 0,
            held: 0,
            stale: None,
            warning: None,
            unresolved: None,
            outdated: false,
            tracked: false,
        }
    }
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde passes the field by reference")]
fn is_zero(count: &usize) -> bool {
    *count == 0
}

pub(crate) fn answered(result: FieldsResult) -> Result<FieldsAnswer, Problem> {
    match result {
        FieldsResult::Refreshed(answer) => Ok(*answer),
        FieldsResult::Refused(ibis_engine::FieldsRefusal::UnknownStyle(style)) => Err(Problem::MissingStyle(style)),
        FieldsResult::Refused(FieldsRefusal::Damaged { message, .. }) => Err(Problem::Damaged(message)),
        FieldsResult::Refused(refusal) => Err(Problem::Refused(
            serde_json::to_value(&refusal)
                .ok()
                .and_then(|value| value["reason"].as_str().map(str::to_owned))
                .unwrap_or_else(|| "unknown".to_owned()),
        )),
    }
}

/// An entry of the bibliography: its name, its text in the style, and the
/// person's words for it, which are empty when it is left out.
pub(crate) type Entry = (String, String, Option<String>);

/// The document's bibliography and the entries in it. Nothing is written.
pub(crate) fn entries(
    snapshot: &Snapshot,
    app: FieldsApp,
    fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<(DocField, Vec<Entry>), Problem> {
    let none = || Problem::Refused("no-entries".into());
    let list = snapshot.fields.iter().find(|field| field.code.contains("ZOTERO_BIBL "));
    let list = list.ok_or_else(none)?;
    let look = FieldSet::EditBibliography(std::collections::BTreeMap::new());
    let answer = answered(fields(&FieldsRequest {
        // Zotero's consent is asked for once something is to be written.
        adopt_zotero: true,
        current_library: false,
        app,
        prefs: snapshot.prefs.clone(),
        style: None,
        default_style: false,
        locale: None,
        places: None,
        fields: snapshot
            .fields()
            .map(|mut field| {
                field.set = (field.id == list.id).then(|| look.clone());
                field
            })
            .collect(),
    })?)?;
    if let Some(kept) = answer.kept.iter().find(|kept| kept.id == list.id) {
        let held = kept.reason == KeptReason::Held;
        return Err(Problem::Refused(if held { "kept-held" } else { "kept-edited" }.into()));
    }
    if answer.entries.is_empty() {
        return Err(none());
    }
    Ok((list.clone(), answer.entries))
}

#[cfg(any(target_os = "macos", test))]
#[path = "restore.rs"]
pub(super) mod restore;

/// Runs `command` on a Word `document`, asking `fields` what to write.
/// `style` is used only for a document that has no style yet, unless `restyle`.
pub(crate) fn run(
    document: &mut dyn Document,
    command: Command,
    style: Option<&str>,
    restyle: bool,
    fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<Outcome, Problem> {
    run_in(document, FieldsApp::Word, command, style, restyle, fields)
}

/// [`run`] for a document in `app`, whose fields name their codes its way:
/// Writer's reference marks hold the code without Word's `ADDIN` and spaces.
pub(crate) fn run_in(
    document: &mut dyn Document,
    app: FieldsApp,
    command: Command,
    style: Option<&str>,
    restyle: bool,
    fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<Outcome, Problem> {
    document.undo_step(true)?;
    let outcome = run_steps(document, app, command, style, restyle, fields);
    let closed = document.undo_step(false);
    if outcome.is_ok() && closed.is_err() {
        return Err(Problem::ChangeUnconfirmed);
    }
    outcome
}

fn run_steps(
    document: &mut dyn Document,
    app: FieldsApp,
    command: Command,
    style: Option<&str>,
    restyle: bool,
    fields: &mut dyn FnMut(&FieldsRequest) -> Result<FieldsResult, Problem>,
) -> Result<Outcome, Problem> {
    let snapshot = document.read()?;
    let empty = command.refreshes() && !restyle && snapshot.fields.is_empty();
    if empty && snapshot.prefs.is_none() {
        return Err(Problem::Refused("no-citations".into()));
    }
    let current_library = matches!(command, Command::RefreshFromLibrary);
    if !command.refreshes() && !matches!(command, Command::Revise(..) | Command::Correct(_)) {
        document.capture_placement(matches!(command, Command::Bibliography))?;
    }
    let mut ask_with =
        |snapshot: &Snapshot, set: Option<(&str, FieldSet)>, adopt_zotero, places| -> Result<FieldsAnswer, Problem> {
            let request = FieldsRequest {
                adopt_zotero,
                current_library,
                app,
                prefs: snapshot.prefs.clone(),
                style: style.map(str::to_owned),
                default_style: !restyle,
                locale: None,
                places,
                fields: snapshot
                    .fields()
                    .map(|mut field| {
                        field.set = set
                            .as_ref()
                            .filter(|(id, _)| *id == field.id)
                            .map(|(_, set)| set.clone());
                        field
                    })
                    .collect(),
            };
            let started = crate::mcp::operation_start();
            let result = fields(&request);
            crate::mcp::operation_status(started, "word", "engine");
            answered(result?)
        };
    let mut ask = |snapshot: &Snapshot, set: Option<(&str, FieldSet)>, adopt| ask_with(snapshot, set, adopt, None);
    if empty {
        let lost = ask(&snapshot, None, false).is_ok_and(|answer| answer.lost);
        return Err(Problem::Refused(
            if lost { "citations-lost" } else { "no-citations" }.into(),
        ));
    }
    let command = match command {
        Command::Correct(corrected) => {
            let field = snapshot
                .find_asked(&corrected.asked)
                .ok_or(Problem::Refused("citation-changed".into()))?;
            let (cites, unsorted) = (corrected.cites, corrected.unsorted);
            Command::Revise(field, FieldSet::Correct { cites, unsorted })
        }
        command => command,
    };
    let (code, set) = match command {
        Command::Revise(original, set) => {
            if !snapshot.fields.contains(&original) {
                return Err(Problem::Changed);
            }
            let answer = match ask(&snapshot, Some((&original.id, set.clone())), false) {
                Err(Problem::Refused(reason)) if reason == "zotero-confirmation" => {
                    document.confirm_zotero()?;
                    ask(&snapshot, Some((&original.id, set)), true)?
                }
                result => result?,
            };
            return store(document, &snapshot, &answer, None);
        }
        Command::Refresh | Command::RefreshFromLibrary => {
            let answer = match ask(&snapshot, None, false) {
                Err(Problem::Refused(reason)) if reason == "zotero-confirmation" && !restyle && !current_library => {
                    document.confirm_zotero()?;
                    // Consent applies only to the unchanged snapshot. Never
                    // move notes or retry a host write on its strength.
                    return store(document, &snapshot, &ask(&snapshot, None, true)?, None);
                }
                result => result?,
            };
            if answer.move_fields.is_empty() {
                return store(document, &snapshot, &answer, None);
            }
            // Field numbers are positions. A newly inserted field must never
            // inherit a move intended for the previous occupant.
            if !document.checks_last_read() {
                snapshot.check(&document.read()?)?;
            }
            let mut places = document.places(answer.notes, &answer.move_fields)?;
            // A kept result keeps all its formatting in Word. A note can
            // leave only as a whole, including every field it contains.
            let mut measured = snapshot.clone();
            if app == FieldsApp::Word {
                let kept: std::collections::HashSet<_> = answer.kept.iter().map(|field| &field.id).collect();
                places.retain(|place| !place.ids.iter().any(|id| kept.contains(id)));
                let mut fixed: std::collections::HashSet<_> = answer.move_fields.iter().collect();
                for id in places.iter().flat_map(|place| &place.ids) {
                    fixed.remove(id);
                }
                for field in &mut measured.fields {
                    if fixed.contains(&field.id) {
                        field.fixed = true;
                    }
                }
            }
            // This answer is whole: the moves, and every field as they leave the
            // document. So once the document starts to change, only the document
            // itself can stop it.
            let answer = ask_with(&measured, None, false, Some(places.clone()))?;
            if answer.steps.is_empty() {
                return store(document, &snapshot, &answer, None);
            }
            let written = match document.convert(&answer.steps) {
                Err(problem) if problem.refused() => return Err(problem),
                converted => converted.and_then(|()| {
                    let moved = document.read()?;
                    let answer = snapshot.follow(&moved, answer, (app == FieldsApp::Word).then_some(&places))?;
                    store(document, &moved, &answer, None)
                }),
            };
            return written.map_err(|problem| stopped(document, &snapshot, problem));
        }
        Command::Correct(_) => return Err(Problem::Changed),
        Command::Insert(references) => (PLACEHOLDER, FieldSet::Citation(references)),
        Command::InsertResolved(references) => (PLACEHOLDER, FieldSet::ResolvedCitation(references)),
        Command::Bibliography => (BIBLIOGRAPHY, FieldSet::Bibliography),
    };
    let code = match app {
        FieldsApp::Word => code,
        FieldsApp::Libreoffice | FieldsApp::GoogleDocs => code.trim().trim_start_matches("ADDIN "),
    };
    // Resolve the new references, and hear any refusal, before Word can change
    // the selection or add a space. When the new citation lands at the end as
    // projected, reuse this answer instead of formatting again.
    let mut projected = snapshot.clone();
    let id = "pending";
    projected.fields.push(DocField {
        id: id.into(),
        at: i64::MAX,
        note: 0,
        code: code.into(),
        text: String::new(),
        fixed: false,
        held: false,
    });
    let (planned, projected_ok) = match ask(&projected, Some((id, set.clone())), false) {
        Err(Problem::Refused(reason))
            if matches!(
                reason.as_str(),
                "citation" | "locator-not-printed" | "style-cannot-write"
            ) =>
        {
            (ask(&snapshot, None, false)?, false)
        }
        planned => (planned?, true),
    };
    let insert = match set {
        // A new bibliography goes under a heading of its own, as the style names its list.
        FieldSet::Bibliography => Insertion::Bibliography {
            code: code.into(),
            heading: planned.bibliography_heading.clone(),
        },
        _ => Insertion::Citation {
            code: code.into(),
            footnote: planned.notes,
            raised: planned.raised,
        },
    };
    let planned =
        (projected_ok && !matches!(set, FieldSet::Bibliography) && !planned.notes && app != FieldsApp::GoogleDocs)
            .then_some(planned);
    let id = document.placeholder(insert)?;
    let written = (|| {
        let next = document.read()?;
        let existing: Vec<_> = next.fields.iter().filter(|field| field.id != id).collect();
        // Inserting a field can renumber fields and notes; the rest must be as they were.
        if next.name != snapshot.name
            || next.prefs != snapshot.prefs
            || existing.len() != snapshot.fields.len()
            || next.fields.len() != existing.len() + 1
            || existing
                .iter()
                .zip(&snapshot.fields)
                .any(|(now, before)| now.code != before.code || now.text != before.text)
        {
            return Err(Problem::Changed);
        }
        // Words typed into the new field meanwhile are the person's.
        let typed = |field: &DocField| field.id == id && document.shown().is_some_and(|shown| field.text != shown);
        if next.fields.iter().any(typed) {
            return Err(Problem::Changed);
        }
        let answer = match planned.and_then(|planned| projected.reuse(&next, &id, app, code, planned)) {
            Some(answer) => answer,
            None => ask(&next, Some((&id, set)), false)?,
        };
        store(document, &next, &answer, Some(&id))
    })();
    // A timed-out Apple Event may still write the field. Leave it for review.
    if written
        .as_ref()
        .is_err_and(|error| *error != Problem::ChangeUnconfirmed && !error.tracking_off())
        && let Err(problem) = document.remove(&id, code)
    {
        return Err(if problem.tracking_off() {
            problem
        } else {
            Problem::ChangeUnconfirmed
        });
    }
    written
}

/// What to say when a change failed after it began: `problem` while the
/// document holds nothing of it, or else that a part of the change is in it. A
/// note made for a citation that never got there counts too.
fn stopped(document: &mut dyn Document, before: &Snapshot, problem: Problem) -> Problem {
    if problem.tracking_off() {
        return problem;
    }
    match document.read() {
        Ok(now) if before.check(&now).is_ok() && before.notes == now.notes => problem,
        _ => Problem::Halfway,
    }
}

/// Stores the document's citations the way `app` does, for a file on its way
/// between Writer and Word. Nothing a person reads changes.
pub(crate) fn carry(document: &mut dyn Document, app: FieldsApp) -> Result<Outcome, Problem> {
    let snapshot = document.read()?;
    let fields: Vec<_> = snapshot.fields().collect();
    let (prefs, edits) = Field::carry(app, snapshot.prefs.as_deref(), &fields);
    let prefs = prefs.filter(|prefs| Some(prefs) != snapshot.prefs.as_ref());
    let edits: Vec<_> = edits.iter().map(|edit| Edit::new(edit, &edit.text)).collect();
    if !edits.is_empty() || prefs.is_some() {
        document.write(prefs.as_deref().map(pref_pieces).as_deref(), &edits)?;
    }
    Ok(Outcome::Written {
        written: edits.len(),
        kept: 0,
        style_back: None,
        unprinted: false,
        edited: 0,
        held: 0,
        stale: None,
        warning: None,
        unresolved: None,
        outdated: false,
        tracked: snapshot.tracked,
    })
}

/// Writes the answer into the document read as `snapshot`, and only if it
/// still holds exactly that.
pub(crate) fn store(
    document: &mut dyn Document,
    snapshot: &Snapshot,
    answer: &FieldsAnswer,
    inserted: Option<&str>,
) -> Result<Outcome, Problem> {
    let prefs = (Some(&answer.prefs) != snapshot.prefs.as_ref()).then(|| pref_pieces(&answer.prefs));
    if !document.checks_last_read() || (prefs.is_none() && answer.edits.is_empty()) {
        snapshot.check(&document.read()?)?;
    }
    let edits: Vec<Edit> = answer
        .edits
        .iter()
        .map(|edit| {
            let old = snapshot
                .fields
                .iter()
                .find(|field| field.id == edit.id)
                .map_or("", |field| field.text.as_str());
            Edit::new(edit, old)
        })
        .collect();
    if inserted.is_some_and(|id| !edits.iter().any(|edit| edit.id == id)) {
        return Err(Problem::Refused("citation-unavailable".into()));
    }
    if prefs.is_some() || !edits.is_empty() {
        match document.write(prefs.as_deref(), &edits) {
            Err(problem) if problem.tracking_off() => return Err(problem),
            Err(problem) if problem.refused() => return Err(problem),
            Err(_) if inserted.is_some() => return Err(Problem::ChangeUnconfirmed),
            Err(problem) => return Err(stopped(document, snapshot, problem)),
            Ok(()) => {}
        }
    }
    let kept = |reason| answer.kept.iter().filter(|field| field.reason == reason).count();
    Ok(Outcome::Written {
        written: edits.len(),
        kept: answer.kept.len(),
        style_back: answer.style_back.clone(),
        unprinted: !answer.unprinted.is_empty(),
        edited: kept(KeptReason::Edited),
        held: kept(KeptReason::Held),
        stale: answer.stale.clone(),
        warning: answer.warning.clone(),
        unresolved: answer.unresolved.clone(),
        outdated: answer.outdated,
        tracked: snapshot.tracked,
    })
}

#[cfg(test)]
#[path = "document_tests.rs"]
mod tests;
