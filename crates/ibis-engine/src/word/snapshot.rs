use super::Problem;
use crate::{CitationPlace, Field, FieldEdit, FieldIndent, FieldsAnswer, FieldsApp, MoveStep};
use ibis_core::contract::{DisplayRun, Script};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The code of a citation field before the engine fills it in.
pub const PLACEHOLDER: &str = " ADDIN ZOTERO_ITEM CSL_CITATION {} ";
pub const BIBLIOGRAPHY: &str = " ADDIN ZOTERO_BIBL {\"uncited\":[],\"omitted\":[],\"custom\":[]} CSL_BIBLIOGRAPHY ";
pub const PREF: &str = "ZOTERO_PREF_";
const PREF_PIECE: usize = 255;

/// One Zotero field as the document holds it. `id` is `b<n>` in the text,
/// `n<note>.<n>` in a footnote and `e<note>.<n>` in an endnote; `at` orders a
/// note's fields at its reference.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct DocField {
    pub id: String,
    #[serde(skip)]
    pub at: i64,
    #[serde(default)]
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
pub struct Snapshot {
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

/// Google Docs names its fields freely, so an `e` alone says nothing.
fn endnote(id: &str) -> bool {
    id.strip_prefix('e')
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(note, _)| !note.is_empty() && note.bytes().all(|b| b.is_ascii_digit()))
}

impl Snapshot {
    pub fn style(&self, app: FieldsApp) -> Option<String> {
        Field::document_style(app, self.prefs.as_deref(), self.fields.iter().map(|f| f.code.as_str()))
    }

    /// The citation of the text that starts here, for the picker to open on.
    pub fn citation_at(&self, start: i64) -> Option<crate::Asked> {
        let here = |field: &&DocField| field.note == 0 && field.at == start && !field.code.contains("ZOTERO_BIBL ");
        self.asked(FieldsApp::Word, self.fields.iter().find(here)?)
    }

    /// This citation, as [`Snapshot::find_asked`] finds it again.
    pub fn asked(&self, app: FieldsApp, field: &DocField) -> Option<crate::Asked> {
        if !self.fields.contains(field) {
            return None;
        }
        let alone = self.like(&field.code).count() == 1;
        Some(crate::Asked {
            document: self.name.clone(),
            id: field.id.clone(),
            code: field.code.clone(),
            text: field.text.clone(),
            style: self.style(app),
            among: (!alone).then(|| self.citations()),
        })
    }

    /// The citation the picker was opened on, where the document has it now.
    ///
    /// Its number is only its place in the list, which any citation added before it
    /// moves. So of several alike it counts only while the whole list is the same.
    pub(super) fn find_asked(&self, app: FieldsApp, asked: &crate::Asked) -> Option<DocField> {
        if self.name != asked.document {
            return None;
        }
        let codes = self.fields.iter().map(|field| field.code.as_str());
        if Field::document_style(app, self.prefs.as_deref(), codes) != asked.style {
            return None;
        }
        if let Some(among) = &asked.among {
            let same = |field: &&DocField| field.id == asked.id && field.code == asked.code;
            let field = self.fields.iter().find(same)?;
            return (self.citations() == *among).then(|| field.clone());
        }
        let mut like = self.like(&asked.code);
        let only = like.next()?;
        (like.next().is_none() && only.code == asked.code).then(|| only.clone())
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
    pub fn new(name: String, mut pieces: Vec<(String, String)>, mut fields: Vec<DocField>) -> Self {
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

    pub fn fields(&self) -> impl Iterator<Item = Field> + '_ {
        self.fields.iter().map(|field| Field {
            id: field.id.clone(),
            code: field.code.clone(),
            text: field.text.clone(),
            note: field.note,
            endnote: endnote(&field.id),
            fixed: field.fixed,
            held: field.held,
            set: None,
        })
    }

    pub(super) fn check(&self, now: &Self) -> Result<(), Problem> {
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
    pub(super) fn follow(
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
                } else if endnote(&before.id) {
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
    pub(super) fn reuse(
        &self,
        next: &Self,
        id: &str,
        app: FieldsApp,
        code: &str,
        answer: FieldsAnswer,
    ) -> Option<FieldsAnswer> {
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
            || endnote(&added.id)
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
                || endnote(&now.id) != endnote(&before.id)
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

pub(super) fn writer_suffix<'a>(now: &'a str, bare: &str) -> Option<&'a str> {
    let suffix = now.strip_prefix(bare)?.strip_prefix(' ')?;
    let id = suffix.strip_prefix("RND")?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(suffix)
}

/// One write, as the desktop scripts take it: the text with `\r` between
/// paragraphs and its formatting as `(start, end, flags)` spans counted in
/// UTF-16 units, as Word counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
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
    pub fn new(edit: &FieldEdit, old_text: &str) -> Self {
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
pub fn pref_pieces(prefs: &str) -> Vec<(String, String)> {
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
