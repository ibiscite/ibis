//! Review plain citations before replacing the selected words.
use crate::{
    Field, FieldCite, FieldEdit, FieldSet, FieldsAnswer, FieldsApp, FieldsRequest, TypedCitation, TypedDoubt,
    TypedReference, TypedRequest, TypedResult,
    word::{self as document, Document, Outcome, PLACEHOLDER, Problem, Snapshot},
};
use crate::{catalogue, request::ItemSelector};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The pane measures the ranges. The same rules as Writer decide which
/// rows can be ticked, and whether the fields still say what was shown.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Review {
    Rows(Vec<TypedCitation>),
    Check {
        selected: Vec<Choice>,
        edits: Vec<FieldEdit>,
    },
}

#[derive(Debug, Deserialize)]
pub struct Choice {
    index: usize,
    records: Vec<Value>,
    says: String,
    italic: bool,
}

impl Review {
    pub fn answer(self) -> Value {
        let (selected, edits) = match self {
            Self::Rows(citations) => {
                return Value::Array(
                    citations
                        .into_iter()
                        .map(|citation| {
                            let row = Row::new(
                                citation,
                                Place {
                                    kind: Kind::Text,
                                    before: 0,
                                    plain: true,
                                    italic: vec![],
                                },
                            );
                            json!({"sure":row.sure, "picks":row.picks, "doubts":row.doubts()})
                        })
                        .collect(),
                );
            }
            Self::Check { selected, edits } => (selected, edits),
        };
        let answer = FieldsAnswer {
            edits,
            ..Default::default()
        };
        let distinct = answer
            .edits
            .iter()
            .map(|e| &e.id)
            .collect::<std::collections::HashSet<_>>();
        if distinct.len() != answer.edits.len() || distinct.len() < selected.len() {
            return Value::Null;
        }
        let mut rows = Vec::new();
        let count = answer.edits.len() - selected.len();
        for Choice {
            index,
            records,
            says,
            italic,
        } in selected
        {
            let edit = match checked(&answer, &format!("clue-{index}"), &records.iter().collect::<Vec<_>>()) {
                Ok(edit) => edit,
                Err(Problem::Refused(_)) => return json!({"changed":index}),
                Err(_) => return Value::Null,
            };
            let text = words(edit);
            let same = same_words(&text, &says);
            let formatted = italic
                && (!same
                    || !records.first().and_then(|r| r["title"].as_str()).is_some_and(|title| {
                        let end = title.chars().count();
                        edit.paragraphs
                            .iter()
                            .flatten()
                            .flat_map(|r| r.text.chars().map(|_| r.italic))
                            .enumerate()
                            .all(|(i, on)| on == (1..=end).contains(&i))
                    }));
            rows.push((index, text, same, formatted));
        }
        json!({"rows":rows,"count":count})
    }
}

/// A reviewed replacement in the pane, in projected field order.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: String,
    references: Vec<FieldCite>,
    records: Vec<Value>,
    says: String,
    runs: Vec<Vec<ibis_core::contract::DisplayRun>>,
    others: usize,
}

pub(super) fn links(
    snapshot: &Snapshot,
    rows: &[Link],
    look: &document::Look,
    fields: &mut document::Fields<'_>,
) -> Result<FieldsAnswer, Problem> {
    let mut all: Vec<_> = snapshot.fields().collect();
    for field in &mut all {
        if let Some(row) = rows.iter().find(|r| r.id == field.id) {
            if field.held
                || field.code != PLACEHOLDER
                || field.text.is_empty()
                || row.references.is_empty()
                || !field.id.starts_with("clue-")
            {
                return Err(Problem::Changed);
            }
            field.text.clear();
            field.set = Some(FieldSet::Citation(row.references.clone()));
        }
    }
    let answer = render(fields, FieldsApp::Word, snapshot, look.style.clone(), all, false)?;
    if rows.is_empty() || !answer.steps.is_empty() || answer.edits.len() < rows.len() {
        return Err(Problem::Changed);
    }
    for row in rows {
        let edit = checked(&answer, &row.id, &row.records.iter().collect::<Vec<_>>())?;
        if edit.paragraphs != row.runs
            || !same_words(&words(edit), &row.says)
            || row.others != answer.edits.len() - rows.len()
        {
            return Err(Problem::Changed);
        }
    }
    Ok(answer)
}

fn render(
    fields: &mut document::Fields<'_>,
    app: FieldsApp,
    snapshot: &Snapshot,
    style: Option<String>,
    mut all: Vec<Field>,
    adopt_zotero: bool,
) -> Result<FieldsAnswer, Problem> {
    // Without the old text Ibis can't tell if someone changed the list.
    for field in &mut all {
        field.held |= field.code.contains("ZOTERO_BIBL ") && !has_digest(&field.code);
    }
    document::answered(fields(
        &FieldsRequest {
            adopt_zotero,
            current_library: false,
            app,
            prefs: snapshot.prefs.clone(),
            style,
            default_style: true,
            locale: None,
            places: None,
            fields: all,
        },
        None,
    )?)
}

fn checked<'a>(answer: &'a FieldsAnswer, id: &str, records: &[&Value]) -> Result<&'a FieldEdit, Problem> {
    let edit = answer
        .edits
        .iter()
        .find(|edit| edit.id == id && !edit.code_only && !words(edit).trim().is_empty())
        .ok_or(Problem::Changed)?;
    let data = data(&edit.code).ok_or(Problem::Engine)?;
    let items = data["citationItems"].as_array().ok_or(Problem::Engine)?;
    if items.len() != records.len()
        || items
            .iter()
            .zip(records)
            .any(|(item, record)| item["itemData"] != **record)
    {
        return Err(refused("typed-work-changed"));
    }
    Ok(edit)
}

/// Where the document has a citation, and whether Ibis can take its place.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Place {
    kind: Kind,
    /// The fields before it, in the order the document was read in.
    #[serde(default)]
    before: usize,
    /// Its text looks like the text beside it, so new text there can too.
    #[serde(default)]
    plain: bool,
    /// Which of its characters are italic.
    #[serde(default)]
    italic: Vec<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Text,
    /// Already in a citation or bibliography Ibis or Zotero keeps.
    Live,
    Formatted,
    Revised,
    Annotated,
    Protected,
}

/// One citation in the review.
struct Row {
    citation: TypedCitation,
    place: Place,
    /// The chosen work for each reference, or none where the person has to say.
    picks: Vec<Option<usize>>,
    sure: bool,
    ticked: bool,
    /// The words this row showed the person, which are all it may become.
    says: String,
}

/// What the style writes for the chosen rows.
struct Preview {
    answer: FieldsAnswer,
    /// By row.
    edits: BTreeMap<usize, FieldEdit>,
    /// Other citations and lists that change with them.
    others: usize,
}

#[derive(Serialize)]
struct Shown<'a> {
    text: &'a str,
    label: String,
    /// The other words it would become, for the list.
    becomes: Option<String>,
    ticked: bool,
    can: bool,
    notes: Vec<String>,
    says: Option<String>,
    distinct: bool,
    references: Vec<ShownReference<'a>>,
}

#[derive(Serialize)]
struct ShownReference<'a> {
    text: &'a str,
    pick: Option<usize>,
    /// Each work's identity and what the person reads.
    works: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Chosen {
    ticked: Vec<usize>,
    picks: Vec<Vec<Option<usize>>>,
}

fn say(id: &str, args: &[(&str, &str)]) -> String {
    catalogue::say(None, id, args)
}

fn counted(id: &str, count: usize) -> String {
    catalogue::counted(id, &[], &[("count", count)]).unwrap_or_default()
}

fn refused(reason: &str) -> Problem {
    Problem::Refused(reason.into())
}

pub trait Dialog: Document {
    fn ask(&mut self, request: Value) -> Result<Value, Problem>;
}

pub fn repair(
    writer: &mut dyn Dialog,
    fields: &mut document::Fields<'_>,
    style: String,
    no_library: bool,
    lookup: impl FnOnce(&TypedRequest) -> Result<TypedResult, Problem>,
) -> Result<(Outcome, Option<String>), Problem> {
    let original = writer.read()?;
    let (snapshot, converted) = carried(&original);
    // Fields pasted from Word change too, if only into Writer's own.
    let others_of = |shown: &Preview| {
        let kept = |item: &&FieldEdit| !shown.answer.edits.iter().any(|edit| edit.id == item.id);
        shown.others + converted.iter().filter(kept).count()
    };
    let paragraphs: Vec<String> = answer(writer, json!({"action": "texts"}))?;
    let request = TypedRequest {
        paragraphs,
        prefs: snapshot.prefs.clone(),
        style: Some(style.clone()),
        marks: true,
    };
    let found = lookup(&request)?;
    let cites: Vec<_> = found.citations.iter().map(spot).collect();
    let places: Vec<Place> = answer(writer, json!({"action": "locate", "cites": cites}))?;
    if places.len() != found.citations.len() {
        return Err(Problem::Word(None));
    }
    let mut rows: Vec<_> = found
        .citations
        .into_iter()
        .zip(places)
        .filter(|(_, place)| place.kind != Kind::Live)
        .map(|(citation, place)| Row::new(citation, place))
        .collect();
    if rows.is_empty() {
        return Err(refused("typed-none"));
    }
    let unknown = |reference: &TypedReference| reference.doubt == Some(TypedDoubt::NotInLibrary);
    if rows.iter().all(|row| row.citation.references.iter().all(unknown)) && no_library {
        return Err(refused("typed-no-library"));
    }
    let mut ask = |rows: &[Row], adopt| {
        render(
            fields,
            FieldsApp::Libreoffice,
            &snapshot,
            Some(style.clone()),
            projected(&snapshot, rows),
            adopt,
        )
    };
    if ask(&[], true)?.notes {
        return Err(refused("typed-notes"));
    }
    let mut preview = |rows: &[Row], adopt| Preview::new(rows, ask(rows, adopt)?);

    // One that stays text can change what the others say, as `2020a` without its `2020b`.
    let mut others = 0;
    while rows.iter().any(|row| row.ticked) {
        let shown = preview(&rows, true)?;
        let mut settled = true;
        for (index, edit) in &shown.edits {
            let row = &mut rows[*index];
            if !row.keeps_formatting(edit) {
                row.place.kind = Kind::Formatted;
            } else if !same_words(&words(edit), &row.says) {
                row.says = words(edit);
                // A mark always gets other words, and the first list already shows them.
                if row.citation.mark {
                    continue;
                }
            } else {
                continue;
            }
            (row.sure, row.ticked, settled) = (false, false, false);
        }
        if settled {
            others = others_of(&shown);
            break;
        }
    }

    let mut message = None;
    let shown = loop {
        choose(writer, &mut rows, others, message.take())?;
        let shown = preview(&rows, true)?;
        let mut different = 0;
        for (index, edit) in &shown.edits {
            let row = &mut rows[*index];
            if !row.keeps_formatting(edit) {
                row.place.kind = Kind::Formatted;
                row.ticked = false;
                different += 1;
            } else if !same_words(&words(edit), &row.says) {
                row.says = words(edit);
                different += 1;
            }
        }
        if different > 0 {
            message = Some(counted("word-pane-typed-other", different));
        } else if others_of(&shown) != others {
            message = Some(say("word-pane-typed-recheck", &[]));
        } else {
            break shown;
        }
        others = others_of(&shown);
    };
    let adopt = match preview(&rows, false) {
        Err(Problem::Refused(reason)) if reason == "zotero-confirmation" => {
            writer.confirm_zotero()?;
            true
        }
        checked => {
            checked?;
            false
        }
    };

    // Write only into the very text the person looked at.
    let changed = |problem| match problem {
        Problem::Changed => refused("typed-changed"),
        problem => problem,
    };
    let picked: Vec<_> = rows.iter().enumerate().filter(|(_, row)| row.ticked).collect();
    let cites: Vec<_> = picked.iter().map(|(_, row)| spot(&row.citation)).collect();
    let ids: Vec<_> = picked.iter().map(|(index, _)| pending(*index)).collect();
    let same = |writer: &mut dyn Dialog| -> Result<(), Problem> {
        let texts: Vec<String> = answer(writer, json!({"action":"texts"}))?;
        let places: Vec<Place> = answer(writer, json!({"action":"locate","cites":cites,"ids":ids}))?;
        if texts == request.paragraphs && places.iter().eq(picked.iter().map(|(_, row)| &row.place)) {
            Ok(())
        } else {
            Err(refused("typed-changed"))
        }
    };
    original.check(&writer.read()?).map_err(changed)?;
    same(writer)?;
    let mut marked = original;
    let mut written = preview(&rows, adopt)?;
    if written.others != shown.others
        || written
            .edits
            .iter()
            .any(|(index, edit)| words(edit) != words(&shown.edits[index]))
    {
        return Err(refused("typed-changed"));
    }
    // Adopt pasted Word fields in this same write. Expectations still name the original codes.
    for edit in converted {
        if let Some(rendered) = written.answer.edits.iter_mut().find(|e| e.id == edit.id) {
            rendered.expect = edit.expect;
        } else {
            written.answer.edits.push(edit);
        }
    }
    for (index, row) in &picked {
        let id = pending(*index);
        let edit = written
            .answer
            .edits
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(Problem::Changed)?;
        marked.fields.push(document::DocField {
            id,
            code: edit.expect.clone(),
            text: row.citation.cite.clone(),
            ..Default::default()
        });
        if row.is_written(edit) {
            edit.code_only = true;
            edit.paragraphs.clear();
        }
    }
    let outcome = super::steps::save(
        writer,
        &marked,
        &written.answer,
        &ids.iter().map(String::as_str).collect::<Vec<_>>(),
        None,
    )?;
    let listed = marked.fields.iter().any(|field| field.code.contains("ZOTERO_BIBL "));
    let typed = picked.iter().filter(|(_, row)| !row.citation.mark).count();
    Ok((
        outcome,
        (!listed && typed > 0).then(|| counted("word-pane-typed-repaired", typed)),
    ))
}

/// Asks the add-on for something this side can read.
fn answer<T: serde::de::DeserializeOwned>(writer: &mut dyn Dialog, request: Value) -> Result<T, Problem> {
    serde_json::from_value(writer.ask(request)?).map_err(|_| Problem::Word(None))
}

fn spot(citation: &TypedCitation) -> (usize, &str, usize) {
    (citation.paragraph, &citation.cite, citation.nth)
}

fn pending(index: usize) -> String {
    format!("typed-{index}")
}

/// The document as it is once fields pasted from Word are Writer's own, which waits for the person's yes.
/// Also which fields that changes.
fn carried(original: &Snapshot) -> (Snapshot, Vec<FieldEdit>) {
    let mut snapshot = original.clone();
    let fields: Vec<_> = original.fields().collect();
    let (prefs, edits) = Field::carry(FieldsApp::Libreoffice, original.prefs.as_deref(), &fields);
    if edits.is_empty() {
        return (snapshot, Vec::new());
    }
    snapshot.prefs = prefs;
    for edit in &edits {
        if let Some(field) = snapshot.fields.iter_mut().find(|field| field.id == edit.id) {
            field.code.clone_from(&edit.code);
        }
    }
    (snapshot, edits)
}

fn has_digest(code: &str) -> bool {
    data(code).is_some_and(|data| data["ibisText"].as_str().is_some_and(|text| !text.is_empty()))
}

/// The JSON a field's code holds.
fn data(code: &str) -> Option<Value> {
    let start = code.find('{')?;
    serde_json::from_str(code.get(start..=code.rfind('}')?)?).ok()
}

fn words(edit: &FieldEdit) -> String {
    edit.paragraphs
        .iter()
        .map(|runs| runs.iter().map(|run| run.text.as_str()).collect::<String>())
        .collect::<Vec<_>>()
        .join("\r")
}

/// The same words to a reader: a space or dash of another kind is no other word.
fn same_words(one: &str, other: &str) -> bool {
    let plain = |text: &str| -> String {
        text.chars()
            .map(|sign| match sign {
                '\u{a0}' | '\u{2009}' | '\u{202f}' => ' ',
                '\u{2010}'..='\u{2013}' => '-',
                '\u{2019}' => '\'',
                sign => sign,
            })
            .collect()
    };
    plain(one) == plain(other)
}

/// The document's fields with the ticked rows among them, where each would stand.
fn projected(snapshot: &Snapshot, rows: &[Row]) -> Vec<Field> {
    let mut fields: Vec<_> = snapshot
        .fields()
        .enumerate()
        .map(|(at, field)| (at, 1, field))
        .collect();
    for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.ticked) {
        let field = Field {
            id: pending(index),
            code: PLACEHOLDER.trim().trim_start_matches("ADDIN ").into(),
            text: String::new(),
            note: 0,
            endnote: false,
            fixed: false,
            held: false,
            set: Some(row.cites()),
        };
        fields.push((row.place.before, 0, field));
    }
    // Rows come in the document's order, which a stable sort keeps.
    fields.sort_by_key(|(at, kind, _)| (*at, *kind));
    fields.into_iter().map(|(_, _, field)| field).collect()
}

impl Preview {
    /// Every ticked row has to be written, and with the very record its work was shown from.
    fn new(rows: &[Row], answer: FieldsAnswer) -> Result<Self, Problem> {
        let mut edits = BTreeMap::new();
        for (index, row) in rows.iter().enumerate().filter(|(_, row)| row.ticked) {
            let id = pending(index);
            let edit = checked(&answer, &id, &row.records().ok_or(Problem::Engine)?)?;
            edits.insert(index, edit.clone());
        }
        let others = answer.edits.len() - edits.len();
        Ok(Self { answer, edits, others })
    }
}

impl Row {
    fn new(citation: TypedCitation, place: Place) -> Self {
        let picks = citation
            .references
            .iter()
            .enumerate()
            .map(|(at, reference)| {
                let pick = if citation.distinct.is_empty() {
                    Some(0)
                } else {
                    citation.distinct.get(at).copied().flatten()
                };
                pick.filter(|pick| *pick < reference.candidates.len())
            })
            .collect();
        let mut row = Self {
            says: citation.cite.clone(),
            citation,
            place,
            picks,
            sure: false,
            ticked: false,
        };
        row.sure = row.can()
            && row
                .citation
                .references
                .iter()
                .all(|reference| reference.doubt.is_none());
        row.ticked = row.sure;
        row
    }

    /// Whether every reference has a work, and works that must differ do.
    fn can(&self) -> bool {
        let mut seen = Vec::new();
        self.place.kind == Kind::Text
            && !self.picks.is_empty()
            && self
                .citation
                .references
                .iter()
                .zip(&self.picks)
                .all(|(reference, pick)| {
                    let Some(work) = pick.and_then(|pick| reference.candidates.get(pick)) else {
                        return false;
                    };
                    let new = self.citation.distinct.is_empty() || !seen.contains(&&work.candidate.item);
                    seen.push(&work.candidate.item);
                    new
                })
    }

    fn doubts(&self) -> Vec<TypedDoubt> {
        let mut doubts = Vec::new();
        for doubt in self.citation.references.iter().filter_map(|r| r.doubt) {
            if !doubts.contains(&doubt) {
                doubts.push(doubt);
            }
        }
        if doubts.contains(&TypedDoubt::Several) {
            doubts.retain(|d| *d != TypedDoubt::NoList);
        }
        doubts
    }

    fn records(&self) -> Option<Vec<&Value>> {
        self.citation
            .references
            .iter()
            .zip(&self.picks)
            .map(|(reference, pick)| Some(&reference.candidates.get((*pick)?)?.record))
            .collect()
    }

    fn cites(&self) -> FieldSet {
        let cite = |(reference, pick): (&TypedReference, &Option<usize>)| {
            Some(FieldCite {
                item: ItemSelector::Id(reference.candidates.get((*pick)?)?.candidate.item.clone()),
                record: None,
                locator: reference.locator.clone(),
                prefix: reference.prefix.clone().unwrap_or_default(),
                suffix: String::new(),
                suppress_author: reference.suppress_author,
            })
        };
        FieldSet::Citation(
            self.citation
                .references
                .iter()
                .zip(&self.picks)
                .filter_map(cite)
                .collect(),
        )
    }

    /// Whether the document already shows exactly what the style writes.
    fn is_written(&self, edit: &FieldEdit) -> bool {
        let styled = |run: &ibis_core::contract::DisplayRun| {
            run.bold || run.small_caps || run.underline || run.script != ibis_core::contract::Script::default()
        };
        let runs = || edit.paragraphs.iter().flatten();
        words(edit) == self.citation.cite
            && !runs().any(styled)
            && runs()
                .flat_map(|run| run.text.chars().map(|_| run.italic))
                .eq(self.place.italic.iter().copied())
    }

    /// Whether this can be written without taking formatting away.
    fn keeps_formatting(&self, edit: &FieldEdit) -> bool {
        self.is_written(edit) || self.place.plain && !self.place.italic.contains(&true)
    }

    fn notes(&self) -> Vec<String> {
        let id = match self.place.kind {
            Kind::Text | Kind::Live => {
                let doubts = self.doubts();
                let mut notes: Vec<String> = Vec::new();
                for doubt in doubts {
                    let name = serde_json::to_value(doubt).unwrap_or_default();
                    let note = if self.citation.mark && doubt == TypedDoubt::Several {
                        say("libreoffice-addon-mark-doubt", &[])
                    } else {
                        say(
                            &format!("word-pane-typed-doubt-{}", name.as_str().unwrap_or("unread")),
                            &[],
                        )
                    };
                    if !notes.contains(&note) {
                        notes.push(note);
                    }
                }
                if self.sure {
                    let settled = if self.citation.mark {
                        "libreoffice-addon-mark-sure"
                    } else {
                        "word-pane-typed-sure"
                    };
                    notes.push(say(settled, &[]));
                }
                return notes;
            }
            Kind::Formatted => "word-pane-typed-formatted",
            Kind::Revised => "word-pane-typed-revised",
            Kind::Annotated => "word-pane-typed-annotated",
            Kind::Protected => "libreoffice-addon-typed-protected",
        };
        vec![say(id, &[])]
    }

    fn shown(&self) -> Shown<'_> {
        let works = |reference: &TypedReference| {
            reference
                .candidates
                .iter()
                .map(|work| {
                    let work = &work.candidate;
                    let authors = work.authors.join(", ");
                    let title = work.title.clone().unwrap_or_else(|| say("word-pane-untitled", &[]));
                    let parts = [
                        Some(title.as_str()),
                        Some(authors.as_str()),
                        work.year.as_deref(),
                        work.detail.as_deref(),
                    ];
                    let label: Vec<_> = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect();
                    (serde_json::to_string(&work.item).unwrap_or_default(), label.join(" · "))
                })
                .collect()
        };
        // An author in the sentence stays, and only what is in brackets is written.
        let becomes = (!same_words(&self.says, &self.citation.cite))
            .then(|| self.citation.text.replacen(&self.citation.cite, &self.says, 1));
        Shown {
            text: &self.citation.text,
            label: say("word-pane-typed-include", &[("text", &self.citation.text)]),
            ticked: self.ticked && self.can(),
            can: self.place.kind == Kind::Text,
            notes: self.notes(),
            says: becomes
                .as_ref()
                .map(|text| say("word-pane-typed-says", &[("text", text)])),
            becomes,
            distinct: !self.citation.distinct.is_empty(),
            references: self
                .citation
                .references
                .iter()
                .zip(&self.picks)
                .map(|(reference, pick)| ShownReference {
                    text: &reference.text,
                    pick: *pick,
                    works: works(reference),
                })
                .collect(),
        }
    }
}

/// Shows the rows and takes over what the person ticked and picked.
fn choose(writer: &mut dyn Dialog, rows: &mut [Row], others: usize, message: Option<String>) -> Result<(), Problem> {
    let changes = if others == 0 {
        say("word-pane-typed-no-changes", &[])
    } else {
        counted("word-pane-typed-changes", others)
    };
    let chosen: Chosen = answer(
        writer,
        json!({
            "action": "typed",
            "rows": rows.iter().map(Row::shown).collect::<Vec<_>>(),
            "changes": changes,
            "message": message,
        }),
    )?;
    if chosen.picks.len() != rows.len() {
        return Err(Problem::Word(None));
    }
    for (index, (row, picks)) in rows.iter_mut().zip(chosen.picks).enumerate() {
        if picks.len() != row.picks.len() {
            return Err(Problem::Word(None));
        }
        if picks != row.picks {
            // The words shown were another work's.
            row.picks = picks;
            row.says.clone_from(&row.citation.cite);
        }
        row.ticked = chosen.ticked.contains(&index);
        if row.ticked && !row.can() {
            return Err(Problem::Word(None));
        }
    }
    if rows.iter().any(|row| row.ticked) {
        Ok(())
    } else {
        Err(refused("cancelled"))
    }
}
