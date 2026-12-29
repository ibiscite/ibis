//! What Ibis found out, each answer beside the question it answers.
//!
//! A question names everything its answer depends on. That is the whole rule for when an
//! answer is old: it is, once another question is asked.
use super::delivery::Front;
use super::field::Pick;
use super::view::Cite;
use super::{Item, Out, Person};
use crate::citations::SessionId;
use crate::picker::draft::KeptItem;
use crate::picker::{Bibliography, Entries, PickerSearchResult, SearchPresentation};
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::{
    PickerEditTarget, PickerEntry, PickerPreviewResult, PickerRow, PickerSection, PickerSort, PickerStatus,
};
use ibis_core::contract::{EngineError, ItemRef, Language, Locator};
use std::collections::HashMap;
use std::sync::Arc;

pub(in crate::picker) type Entry = Arc<serde_json::Value>;
use ibis_core::contract::{
    FormDetails,
    picker::{PickerFormatPreviewResult, PickerFormsRequest, PickerPeekText},
};
#[derive(Clone, PartialEq)]
pub(in crate::picker) enum Fact {
    Browser(String),
    Pdf(String),
    Page(ibis_core::contract::picker::PickerReaderPage),
}
#[derive(Clone, PartialEq)]
pub(in crate::picker) struct Dropped {
    pub path: String,
    pub hash: ibis_core::contract::Fingerprint,
    pub record: Entry,
}
pub(in crate::picker) enum Hint {
    Found(Box<PickerRow>),
    NewPdf(Dropped),
    Message(String),
}

type Clue = (Fact, Library, Language);
type Forms = (String, String, usize);
type Results = Result<Vec<Entry>, String>;

pub(in crate::picker) struct Known {
    clue: Slot<Clue, Option<Hint>>,
    sample: Slot<CitationAsked, Option<PickerFormatPreviewResult>>,
    examples: Slot<Forms, Option<FormDetails>>,
    lookup: Slot<(String, String), Results>,
    passages: Slot<Passages, ()>,
    rows: Slot<RowsAsked, Result<Rows, EngineError>>,
    works: Slot<WorksAsked, HashMap<u64, Standing>>,
    citation: Slot<CitationAsked, Result<Citation, PickerStatus>>,
    pub keys: Vec<crate::write::SuggestedKey>,
    pub front: Front,
    /// The last order whose ticket was used.
    pub spent: u64,
    pub library: Option<Library>,
    pub(super) recent: Arc<Vec<ItemRef>>,
    jobs: u64,
}

/// The library that is open. The number rises with everything a list of it depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::picker) struct Library {
    pub reading: u64,
}

struct Slot<Q, A> {
    running: Option<(Q, u64)>,
    have: Option<(Q, A)>,
}

impl<Q, A> Default for Slot<Q, A> {
    fn default() -> Self {
        Self {
            running: None,
            have: None,
        }
    }
}

impl<Q: PartialEq + Clone, A> Slot<Q, A> {
    fn want(&mut self, question: Option<Q>, jobs: &mut u64, ask: fn(Q) -> Question, out: &mut Vec<Out>) {
        let runs = self.running.as_ref().map(|(asked, _)| asked);
        let has = self.have.as_ref().map(|(asked, _)| asked);
        if question.is_some() && question.as_ref() == runs {
            return;
        }
        if let Some((_, job)) = self.running.take() {
            out.push(Out::Stop(job));
        }
        if let Some(question) = question.filter(|question| has != Some(question)) {
            *jobs += 1;
            self.running = Some((question.clone(), *jobs));
            out.push(Out::Start(*jobs, ask(question)));
        }
    }

    fn take(&mut self, job: u64, answer: A) -> bool {
        match self.running.take_if(|(_, running)| *running == job) {
            Some((question, _)) => {
                self.have = Some((question, answer));
                true
            }
            None => false,
        }
    }

    fn now(&self, question: &Q) -> Option<&A> {
        self.have
            .as_ref()
            .filter(|(asked, _)| asked == question)
            .map(|(_, answer)| answer)
    }
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) enum Question {
    Clue(Clue),
    Sample(CitationAsked),
    Examples(Forms),
    Lookup((String, String)),
    Rows(RowsAsked),
    Passages(Passages),
    Works(WorksAsked),
    Citation(CitationAsked),
}

pub(in crate::picker) enum Answer {
    Clue(Option<Hint>),
    Sample(Option<PickerFormatPreviewResult>),
    Examples(Option<FormDetails>),
    Lookup(Results),
    Rows(Result<Rows, EngineError>),
    Passages(Vec<Pick>),
    Works(HashMap<u64, Standing>),
    Citation(Result<Citation, PickerStatus>, Vec<crate::write::SuggestedKey>),
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct RowsAsked {
    // Retyping the same words is a new search. Highlights may have
    // arrived since the earlier answer.
    typing: u64,
    pub text: String,
    pub sort: PickerSort,
    pub language: Language,
    pub library: Library,
    pub recent: Arc<Vec<ItemRef>>,
}

/// Whether the papers of the citation are still the ones that were cited.
#[derive(Clone, PartialEq)]
pub(in crate::picker) struct WorksAsked {
    pub library: Library,
    pub language: Language,
    pub works: Vec<(u64, KeptItem)>,
}

/// The whole citation, as it would be written.
#[derive(Clone, PartialEq)]
pub(in crate::picker) struct CitationAsked {
    pub cites: Vec<Asked>,
    pub format: String,
    pub form: ibis_core::contract::CitationForm,
    pub locale: Option<String>,
    pub keep_order: bool,
    pub language: Language,
    pub library: Library,
    pub spent: u64,
}

#[derive(Clone)]
pub(in crate::picker) struct Asked(pub Cite);

impl PartialEq for Asked {
    /// Why a search found a paper doesn't change its citation.
    fn eq(&self, other: &Self) -> bool {
        let read = |Self(cite): &Self| (cite.row.id.clone(), cite.row.cite.clone(), cite.occurrence());
        read(self) == read(other) && self.0.details == other.0.details
    }
}

pub(in crate::picker) struct Citation {
    pub shown: PickerPreviewResult,
    pub add_page: Option<ibis_core::contract::picker::PickerAddPage>,
    pub bibliography: Option<Bibliography>,
    /// Word and Writer can keep it editable.
    pub editable: bool,
    /// What the text leaves out, where it stays editable and where it doesn't.
    left_out: [Option<String>; 2],
}

impl Citation {
    pub fn left_out(&self, live: bool) -> Option<&String> {
        self.left_out[usize::from(live)].as_ref()
    }
}

pub(in crate::picker) enum Standing {
    /// The same work, as the library shows it now.
    Same(PickerRow),
    /// Another one took its address.
    Changed(PickerRow),
    Missing,
}

type Passages = (RowsAsked, crate::service::PassageRequest, u64);

/// The papers for a search.
pub(in crate::picker) struct Rows {
    /// During a field correction the original work can come from another library.
    pub source: Option<Arc<ibis_core::contract::Snapshot>>,
    /// The words that found the last part's papers.
    pub words: String,
    passages: Option<(crate::service::PassageRequest, u64)>,
    fallback: Option<crate::picker::near::Sample>,
    pub entry: Option<Entry>,
    pub disclosure: Option<(String, String, String)>,
    pub sections: Vec<PickerSection>,
    /// The papers of `sections`, in order.
    pub picks: Arc<Vec<Arc<Pick>>>,
    /// Nothing matches fully: these are only close, and none is taken by itself.
    pub near: bool,
    parts: Vec<Found>,
    pub status: Vec<PickerStatus>,
    pub count_label: Option<String>,
    pub empty: Option<String>,
    pub hint: Option<String>,
}

/// What one part of the search names.
#[derive(Default)]
pub(in crate::picker) struct Found {
    pub best: Option<Arc<Pick>>,
    pub locator: Option<Locator>,
    pub prefix: Option<String>,
    /// A pasted list of keys cites every paper it names.
    pub list: Option<Vec<Arc<Pick>>>,
    /// It names something the library doesn't have.
    pub unresolved: bool,
}

pub(super) fn paper(row: &PickerRow) -> bool {
    row.is_reference() && row.id.library != crate::online::lookup_library()
}

impl Rows {
    pub fn part(&self, at: usize) -> Option<&Found> {
        self.parts.get(at)
    }

    /// The match the last part takes when nobody chooses.
    pub fn first(&self) -> Option<&Arc<Pick>> {
        let listed = self.parts.last().is_some_and(|part| part.list.is_some());
        self.picks.first().filter(|_| !self.near && !listed)
    }

    fn new(asked: &RowsAsked, mut found: PickerSearchResult) -> Self {
        let entry = crate::online::lookup_input::pasted_record(&asked.text).map(Arc::new);
        if entry.is_some() {
            found.sections.clear();
            found.segments.clear();
            found.count_label = None;
        }
        let pages = found.evidence.pages;
        let pick = |row: &PickerRow, page: Option<&Locator>| {
            Arc::new(Pick {
                row: row.clone(),
                passage: None,
                page: page.or_else(|| pages.get(&row.id)).cloned(),
            })
        };
        let rows = found.sections.iter().flat_map(|section| &section.rows);
        let picks = rows.filter(|row| paper(row)).map(|row| pick(row, None)).collect();
        // The search answers for the parts that say something, in order.
        let mut segments = found.segments.iter();
        let mut parts: Vec<_> = crate::picker::pieces(&asked.text)
            .into_iter()
            .map(
                |text| match (!text.trim().is_empty()).then(|| segments.next()).flatten() {
                    Some(segment) => Found {
                        best: segment.row.as_ref().map(|row| pick(row, segment.proposed.as_ref())),
                        locator: segment.locator.clone(),
                        prefix: segment.prefix.clone(),
                        list: segment
                            .list
                            .as_ref()
                            .map(|rows| rows.iter().map(|row| pick(row, None)).collect()),
                        unresolved: segment.unresolved,
                    },
                    None => Found::default(),
                },
            )
            .collect();
        if parts.is_empty() {
            parts.push(Found::default());
        }
        Self {
            source: None,
            entry,
            disclosure: None,
            passages: found.passages,
            fallback: found.sample,
            words: found.words.trim().to_owned(),
            picks: Arc::new(picks),
            sections: found.sections,
            near: found.near,
            parts,
            status: found.status,
            count_label: found.count_label,
            empty: found.empty_search,
            hint: found.hint,
        }
    }
}

impl Known {
    pub fn new(recent: Vec<ItemRef>) -> Self {
        Self {
            clue: Slot::default(),
            sample: Slot::default(),
            examples: Slot::default(),
            lookup: Slot::default(),
            rows: Slot::default(),
            passages: Slot::default(),
            works: Slot::default(),
            citation: Slot::default(),
            keys: vec![],
            front: Front::default(),
            spent: 0,
            library: None,
            recent: Arc::new(recent),
            jobs: 0,
        }
    }

    pub fn rows_asked(&self, person: &Person, language: Language) -> Option<RowsAsked> {
        Some(RowsAsked {
            typing: person.field.number(),
            text: person.field.asked(),
            sort: person.sort,
            language,
            library: self.library?,
            recent: if person.field.is_empty()
                || self.front.pane
                    && person
                        .field
                        .parts()
                        .last()
                        .is_some_and(|part| part.text.trim().is_empty())
            {
                self.recent.clone()
            } else {
                Arc::default()
            },
        })
    }

    /// Reads the shelf again with every new state of the library.
    pub fn works_asked(&self, person: &Person, language: Language) -> Option<WorksAsked> {
        let works = person.draft.items.iter().map(|item: &Item| {
            let mut kept = item.kept.clone();
            // Which work it is doesn't depend on its page.
            kept.details = Default::default();
            kept.page_proposed = false;
            (item.occurrence, kept)
        });
        Some(WorksAsked {
            library: self.library?,
            language,
            works: works.collect(),
        })
        .filter(|asked| !asked.works.is_empty())
    }

    pub fn want_citation(&mut self, citation: Option<CitationAsked>, out: &mut Vec<Out>) {
        // A different preparation can spend the old ticket even if cancelled
        // before its answer arrives. Going back must prepare a fresh ticket.
        if let Some((running, _)) = &self.citation.running
            && citation.as_ref() != Some(running)
        {
            self.citation.have = None;
        }
        self.citation.want(citation, &mut self.jobs, Question::Citation, out);
    }

    pub fn want(&mut self, rows: Option<RowsAsked>, works: Option<WorksAsked>, out: &mut Vec<Out>) {
        let passages = rows.as_ref().and_then(|asked| {
            let rows = self.rows.now(asked)?.as_ref().ok()?;
            if rows.entry.is_some() {
                return None;
            }
            let (request, generation) = rows.passages.as_ref()?;
            Some((asked.clone(), request.clone(), *generation))
        });
        self.passages.want(passages, &mut self.jobs, Question::Passages, out);
        self.rows.want(rows, &mut self.jobs, Question::Rows, out);
        self.works.want(works, &mut self.jobs, Question::Works, out);
    }

    pub fn want_clue(&mut self, fact: Option<Fact>, language: Language, out: &mut Vec<Out>) {
        let ask = fact.zip(self.library).map(|(f, l)| (f, l, language));
        self.clue.want(ask, &mut self.jobs, Question::Clue, out);
    }
    pub fn clue(&self, fact: &Fact, language: Language) -> Option<&PickerRow> {
        match self.hint(fact, language)? {
            Hint::Found(row) => Some(row),
            _ => None,
        }
    }
    pub fn hint(&self, fact: &Fact, language: Language) -> Option<&Hint> {
        self.clue.now(&(fact.clone(), self.library?, language))?.as_ref()
    }

    pub fn panels(&mut self, sample: Option<CitationAsked>, examples: Option<Forms>, out: &mut Vec<Out>) {
        self.sample.want(sample, &mut self.jobs, Question::Sample, out);
        self.examples.want(examples, &mut self.jobs, Question::Examples, out);
    }
    pub fn sample(&self, question: &CitationAsked) -> Option<PickerFormatPreviewResult> {
        self.sample.now(question)?.clone()
    }
    pub fn examples(&self, question: &Forms) -> Option<FormDetails> {
        self.examples.now(question)?.clone()
    }

    pub fn lookup(&mut self, query: Option<(String, String)>, out: &mut Vec<Out>) {
        self.lookup.want(query, &mut self.jobs, Question::Lookup, out);
    }
    pub fn results(&self, query: &(String, String)) -> Option<&Results> {
        self.lookup.now(query)
    }

    pub fn take(&mut self, job: u64, answer: Answer) -> bool {
        match answer {
            Answer::Clue(result) => self.clue.take(job, result),
            Answer::Sample(result) => self.sample.take(job, result),
            Answer::Examples(result) => self.examples.take(job, result),
            Answer::Lookup(result) => self.lookup.take(job, result),
            Answer::Passages(picks) => {
                if !self.passages.take(job, ()) {
                    return false;
                }
                let Some((asked, Ok(rows))) = &mut self.rows.have else {
                    return false;
                };
                let new: Vec<_> = picks
                    .into_iter()
                    .filter(|p| !rows.picks.iter().any(|old| old.row.id == p.row.id))
                    .collect();
                if new.is_empty() {
                    let Some(sample) = rows.fallback.take().filter(|s| !s.sections.is_empty()) else {
                        return false;
                    };
                    rows.sections = sample.sections;
                    rows.picks = Arc::new(
                        rows.sections
                            .iter()
                            .flat_map(|s| &s.rows)
                            .filter(|r| paper(r))
                            .map(|row| {
                                Arc::new(Pick {
                                    row: row.clone(),
                                    page: None,
                                    passage: None,
                                })
                            })
                            .collect(),
                    );
                    rows.near = true;
                    rows.count_label = None;
                    return true;
                }
                if rows.picks.is_empty() {
                    rows.near = true;
                }
                rows.sections.push(PickerSection {
                    kind: ibis_core::contract::picker::PickerSectionKind::Closest,
                    title: Some(crate::catalogue::say(asked.language, "search-closest-passages", &[])),
                    heading: true,
                    word: None,
                    more: None,
                    rows: new.iter().map(|p| p.row.clone()).collect(),
                });
                Arc::make_mut(&mut rows.picks).extend(new.into_iter().map(Arc::new));
                rows.empty = None;
                rows.count_label = None;
                true
            }
            Answer::Rows(rows) => self.rows.take(job, rows),
            Answer::Works(works) => self.works.take(job, works),
            Answer::Citation(citation, keys) => {
                if !self.citation.take(job, citation) {
                    return false;
                }
                self.keys = keys;
                true
            }
        }
    }

    /// The rows for the search as it is now, not those of an earlier one. The library may
    /// have changed since: `searching` says so, and nothing is offered until it is read.
    pub fn rows_now(&self, person: &Person) -> Option<&Rows> {
        let (asked, rows) = self.rows.have.as_ref()?;
        rows.as_ref().ok().filter(|_| {
            Some(asked.library) == self.library
                && asked.typing == person.field.number()
                && asked.sort == person.sort
                && asked.text == person.field.asked()
        })
    }

    /// The newest rows there are. They stay on screen until the next ones come.
    pub fn rows_shown(&self) -> Option<&Result<Rows, EngineError>> {
        self.library?;
        self.rows.have.as_ref().map(|(_, rows)| rows)
    }

    /// Whether an answer that decides what is cited is still on its way.
    pub fn searching(&self, person: &Person, language: Language) -> bool {
        self.rows_asked(person, language)
            .is_none_or(|asked| self.rows.now(&asked).is_none())
            || self
                .works_asked(person, language)
                .is_some_and(|asked| self.works.now(&asked).is_none())
    }

    /// The answer to this very question, if it is there.
    pub fn citation_for(&self, asked: &CitationAsked) -> Option<&Result<Citation, PickerStatus>> {
        self.citation.now(asked)
    }

    /// The newest citation there is. It stays on screen until the next one comes.
    pub fn citation_now(&self) -> Option<&Citation> {
        self.citation.have.as_ref()?.1.as_ref().ok()
    }

    pub fn standing_of(&self, occurrence: u64) -> Option<&Standing> {
        self.works.have.as_ref()?.1.get(&occurrence)
    }
}

/// Answer a question. It runs beside the session, on a thread of its own. `drawn` keeps
/// reference entries that were formatted before.
pub(in crate::picker) fn answer(
    engine: &Engine,
    drawn: &mut Entries,
    question: &Question,
    document: Option<&Arc<ibis_core::contract::Snapshot>>,
    cancel: &Cancellation,
) -> Answer {
    match question {
        Question::Passages((asked, request, generation)) => {
            Answer::Passages(closest(engine, request, *generation, asked.language, cancel).unwrap_or_default())
        }
        Question::Clue((fact, _, language)) => Answer::Clue(clue(engine, fact, *language, cancel)),
        Question::Examples((ticket, hash, item)) => Answer::Examples(
            crate::picker::forms(
                engine,
                PickerFormsRequest {
                    ticket: ticket.clone(),
                    content_hash: hash.clone(),
                    item: *item,
                },
                cancel.clone(),
            )
            .ok(),
        ),
        Question::Sample(asked) => Answer::Sample(sample(engine, asked, cancel)),
        Question::Lookup((query, token)) => {
            use crate::online::*;
            if !Disclosure::new(engine, query).is_some_and(|d| d.token() == *token) {
                return Answer::Lookup(Ok(vec![]));
            }
            let request = LookupRequest {
                identifier: query.clone(),
                style: None,
                related: None,
                cff: None,
                pdf: None,
            };
            Answer::Lookup(
                picker_lookup(engine, request, Some(token), cancel)
                    .map(|r| {
                        r.data
                            .found
                            .into_iter()
                            .map(|f| f.record)
                            .chain(r.data.choices.into_iter().map(|c| c.record))
                            .filter(|r| r["title"].as_str().is_some_and(|t| !t.is_empty()))
                            .map(Arc::new)
                            .collect()
                    })
                    .map_err(|e| crate::catalogue::error(&e, crate::catalogue::Audience::App)),
            )
        }
        Question::Rows(asked) => {
            let presentation = SearchPresentation {
                sort: asked.sort,
                ..Default::default()
            };
            let found = crate::picker::search(engine, &asked.text, &asked.recent, asked.language, presentation, cancel);
            Answer::Rows(found.map(|found| {
                let mut rows = Rows::new(asked, found);
                if document.is_some() {
                    rows.source = engine.snapshot().ok();
                }
                if rows.picks.is_empty() && rows.entry.is_none() {
                    let query = crate::online::outgoing(&asked.text);
                    if !query.is_empty()
                        && query.chars().count() <= 300
                        && crate::online::accepts_text(&query)
                        && crate::online::lookup_input::offers_row(engine, &query)
                        && let Some(d) = crate::online::Disclosure::new(engine, &query)
                    {
                        rows.disclosure = Some((query, d.token(), d.say(asked.language, "picker-online-sends", &[])));
                    }
                }
                rows
            }))
        }
        Question::Works(asked) => {
            let read = |kept: &KeptItem| {
                if let Some(row) = document
                    .and_then(|d| d.get(&kept.item))
                    .and_then(|object| crate::picker::row(object, asked.language, Default::default()))
                {
                    return Standing::Same(row);
                }
                if let Some(row) = kept.row(engine, asked.language, Default::default()) {
                    return Standing::Same(row);
                }
                let item = crate::request::ItemSelector::Id(kept.item.clone());
                let there = engine.show(&crate::request::ShowRequest { item }).ok();
                there
                    .and_then(|there| crate::picker::row(&there, asked.language, Default::default()))
                    .map_or(Standing::Missing, Standing::Changed)
            };
            Answer::Works(
                asked
                    .works
                    .iter()
                    .map(|(occurrence, kept)| (*occurrence, read(kept)))
                    .collect(),
            )
        }
        Question::Citation(asked) => {
            let written = write(engine, drawn, asked, document);
            let mut missing = Vec::new();
            if matches!(&written, Err(status) if status.cause == ibis_core::contract::picker::PickerProblemKind::NoCitationKey)
            {
                for Asked(cite) in &asked.cites {
                    if cite.row.citation_key.is_none() && !missing.contains(&cite.row.id) {
                        missing.push(cite.row.id.clone());
                    }
                }
            }
            let keys = if missing.is_empty() {
                vec![]
            } else {
                engine.suggest_keys(&missing).unwrap_or_default()
            };
            Answer::Citation(written, keys)
        }
    }
}

pub(in crate::picker) fn clue(engine: &Engine, fact: &Fact, language: Language, cancel: &Cancellation) -> Option<Hint> {
    let row = match fact {
        Fact::Page(page) => {
            if !engine.matches_reader_page(page, cancel) {
                return None;
            }
            let snapshot = engine.snapshot().ok()?;
            crate::picker::row(snapshot.get(&page.item)?, language, Default::default())
        }
        Fact::Pdf(path) => {
            let file = std::path::Path::new(path);
            let stop = cancel.clone();
            let hash = ibis_sources::pdf::PdfReader::attachment_bytes(file, Arc::new(move || stop.is_cancelled()))
                .ok()
                .map(|bytes| ibis_core::contract::Fingerprint::of_bytes(&bytes));
            let pdf = match crate::online::local_pdf_reference(engine, file, cancel) {
                Ok(pdf) => pdf,
                Err(e) => {
                    return Some(Hint::Message(crate::catalogue::error(
                        &e,
                        crate::catalogue::Audience::App,
                    )));
                }
            };
            // An identifier alone can point to a different version.
            if !pdf.attached {
                if pdf.existing.is_some() {
                    return Some(Hint::Message(crate::catalogue::say(
                        language,
                        "picker-online-held-unnamed",
                        &[],
                    )));
                }
                return Some(Hint::NewPdf(Dropped {
                    path: path.clone(),
                    hash: hash?,
                    record: Arc::new(pdf.record),
                }));
            }
            let snapshot = engine.snapshot().ok()?;
            crate::picker::row(snapshot.get(&pdf.existing?.id)?, language, Default::default())
        }
        Fact::Browser(url) => {
            let page = ibis_core::identifier::BrowserPage::read(url)?;
            crate::picker::row(engine.page_reference(&page)?.as_ref(), language, Default::default())
        }
    }?;
    Some(Hint::Found(Box::new(row)))
}

// A menu sample is never published as a ticket.
fn sample(engine: &Engine, asked: &CitationAsked, cancel: &Cancellation) -> Option<PickerFormatPreviewResult> {
    let output = crate::outputs::find(&asked.format).filter(|o| !o.zotero_items)?;
    let items = asked.cites.iter().map(|Asked(c)| (&c.row, &c.details));
    let mut draft = crate::picker::citation_draft(items, &asked.format, asked.keep_order && asked.cites.len() > 1);
    draft.form = asked.form;
    draft.output_locale.clone_from(&asked.locale);
    for item in &mut draft.items {
        item.form = item.form.filter(|f| output.forms.contains(f));
    }
    let request = crate::citations::draft_request(draft).ok()?;
    let prepared = engine.prepare_picker_citation(&request, None, cancel).ok()?;
    let result = prepared.result();
    result.copy_content(asked.cites.len())?;
    let style = match &output.output {
        ibis_core::contract::OutputSpec::Csl { style } => Some(style.as_str()),
        _ => None,
    };
    let resolved = style.and_then(|id| crate::settings::custom_styles::resolve(id, None).ok());
    let note = resolved.as_ref().is_some_and(|s| s.writes_notes());
    let say = |id| crate::catalogue::say(asked.language, id, &[]);
    let mut preview = PickerFormatPreviewResult {
        citation: Some(PickerPeekText {
            label: say(if note {
                "picker-preview-note"
            } else {
                "picker-peek-citation"
            }),
            text: result.text.clone(),
            display: result.display.clone(),
            html: None,
            rtf: None,
        }),
        entry: crate::picker::render_bibliography(
            engine,
            asked.cites.iter().map(|Asked(c)| &c.row),
            &asked.format,
            asked.keep_order,
            asked.locale.as_deref(),
            asked.language,
            None,
        )
        .map(|b| b.content),
        sample: None,
    };
    preview.sample = Some(ibis_core::contract::picker::PickerFormatSample {
        before: say("picker-sample-sentence"),
        after: say("picker-sample-sentence-end"),
        note_mark: note.then(|| "1".into()),
        heading: preview
            .entry
            .as_ref()
            .map(|_| crate::service::document::bibliography_heading(style, note, asked.language)),
        hanging_indent: preview.entry.is_some() && resolved.is_some_and(|s| s.hangs_entries()),
    });
    for line in [&mut preview.citation, &mut preview.entry].into_iter().flatten() {
        line.html = None;
        line.rtf = None;
        bound_format_preview(line);
    }
    Some(preview)
}

/// Preserve the styled prefix of a long citation in the format browser.
fn bound_format_preview(line: &mut PickerPeekText) {
    const MAX_CHARS: usize = 512;
    let mut chars = line.text.char_indices();
    let Some((end, _)) = chars.nth(MAX_CHARS - 1) else {
        return;
    };
    if chars.next().is_none() {
        return;
    }
    line.text.truncate(end);
    line.text.push('…');

    let mut remaining = MAX_CHARS - 1;
    line.display.nodes.retain_mut(|node| {
        node.content.retain_mut(|run| {
            if remaining == 0 {
                return false;
            }
            if let Some((index, _)) = run.text.char_indices().nth(remaining - 1) {
                let end = index + run.text[index..].chars().next().map_or(0, char::len_utf8);
                run.text.truncate(end);
                run.text.push('…');
                remaining = 0;
            } else {
                remaining -= run.text.chars().count();
            }
            true
        });
        node.blocks.retain(|block| block.end <= node.content.len());
        !node.content.is_empty()
    });
}

fn write(
    engine: &Engine,
    drawn: &mut Entries,
    asked: &CitationAsked,
    document: Option<&Arc<ibis_core::contract::Snapshot>>,
) -> Result<Citation, PickerStatus> {
    let entry = |(index, Asked(cite)): (usize, &Asked)| PickerEntry {
        locator_kind: crate::picker::details::locator_kind(&cite.row, &cite.details),
        row: cite.row.clone(),
        details: cite.details.clone(),
        added: cite.occurrence().is_some(),
        edit_target: PickerEditTarget {
            index,
            item: cite.row.id.clone(),
            revision: 0,
            occurrence: cite.occurrence(),
        },
        note: None,
    };
    let entries: Vec<_> = asked.cites.iter().enumerate().map(entry).collect();
    let items = entries.iter().map(|entry| (&entry.row, &entry.details));
    let mut draft = crate::picker::citation_draft(items, &asked.format, asked.keep_order && entries.len() > 1);
    draft.form = asked.form;
    draft.output_locale.clone_from(&asked.locale);
    let written = crate::picker::preview(engine, drawn, &entries, draft, &asked.format, asked.language, document)?;
    let prepared = engine
        .citations()
        .prepared(SessionId::PICKER, &written.shown.ticket, &written.shown.content_hash)
        .ok();
    let left_out = |live| {
        let prepared = prepared.as_deref()?;
        crate::picker::details::left_out(asked.language, prepared, live)
    };
    let add_page = crate::picker::add_page::find(
        engine,
        &entries,
        |items| {
            let mut draft = crate::picker::citation_draft(items, &asked.format, asked.keep_order && entries.len() > 1);
            draft.form = asked.form;
            draft.output_locale.clone_from(&asked.locale);
            draft
        },
        &written.shown,
        asked.language,
        document,
    );
    Ok(Citation {
        add_page,
        editable: prepared
            .as_ref()
            .is_some_and(|citation| citation.word_citation().is_some()),
        left_out: [left_out(false), left_out(true)],
        shown: written.shown,
        bibliography: written.bibliography,
    })
}

/// An approximate match supplies a place to read, never a page to cite.
fn closest(
    engine: &Engine,
    request: &crate::service::PassageRequest,
    generation: u64,
    language: Language,
    cancel: &Cancellation,
) -> Option<Vec<Pick>> {
    let snapshot = engine.snapshot().ok()?;
    let (index, text) = engine.passage_source(&snapshot, generation)?;
    let matches = index.closest_passages(
        &request.prepare()?,
        &text,
        Default::default(),
        ibis_core::search::TextAccess::Local,
        &|| cancel.check().is_err(),
    )?;
    engine.passage_source(&snapshot, generation)?;
    Some(
        matches
            .into_iter()
            .filter_map(|hit| {
                let mut row = crate::picker::row(snapshot.get(&hit.item)?, language, Default::default())?;
                let mut passage = ibis_core::search::Passage::sentence(&hit.sentence)?;
                passage.source = Some((
                    crate::picker::pdf_places::key(&hit.item, &hit.attachment),
                    hit.near_page,
                ));
                row.match_reasons
                    .push(crate::catalogue::say(language, "search-passages-label", &[]));
                if let Some(page) = hit.near_page {
                    row.match_reasons.push(crate::catalogue::say(
                        language,
                        "search-near-page",
                        &[("page", &page.to_string())],
                    ));
                }
                row.sentence = Some(ibis_core::contract::picker::PickerSentence {
                    words: vec![ibis_core::contract::preview::PreviewWords {
                        text: hit.sentence,
                        found: false,
                    }],
                    place: row.match_reasons.join(" · "),
                });
                Some(Pick {
                    row,
                    page: None,
                    passage: Some(passage),
                })
            })
            .collect(),
    )
}
