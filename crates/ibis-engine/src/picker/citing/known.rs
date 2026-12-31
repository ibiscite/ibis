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
use crate::picker::{Bibliography, Entries, PickerSearchResult, RowDetails, SearchPresentation};
use crate::{Cancellation, Engine};
use ibis_core::contract::picker::{
    PickerActionId, PickerPreviewResult, PickerRow, PickerSection, PickerSort, PickerStatus,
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
    Check(Arc<str>),
    Clipboard(Arc<str>),
    Zotero(Vec<String>),
    Online(PickerActionId, String, u64),
    Pdf(String),
    CheckPdf(Box<Dropped>),
    Page(ibis_core::contract::picker::PickerReaderPage),
}
#[derive(Clone, PartialEq)]
pub(in crate::picker) struct Dropped {
    pub sends: Option<(String, String)>,
    pub path: String,
    pub hash: ibis_core::contract::Fingerprint,
    pub record: Entry,
}
pub(in crate::picker) enum Hint {
    Found(Box<PickerRow>),
    Selection(Arc<Vec<PickerRow>>),
    Identifier(String),
    NewPdf(Dropped),
    Message(String),
    Report(String, Option<String>),
}

pub(in crate::picker) type Repeats = (
    Vec<Arc<crate::picker::draft::PickerDraft>>,
    String,
    Option<String>,
    Language,
    Library,
);
type Clue = (Fact, Library, Language);
type Forms = (String, String, usize);
pub(in crate::picker) struct Hit {
    pub record: Entry,
    pub held: Option<PickerRow>,
    pub lookup: Option<PickerRow>,
    pub version: bool,
    pub grants: Vec<crate::online::GrantMatch>,
    pub pdf: Option<String>,
}

type Results = Result<Vec<Hit>, String>;

#[derive(Default)]
pub(in crate::picker) struct Known {
    repeated: Slot<Repeats, Vec<Option<String>>>,
    clue: Slot<Clue, Option<Hint>>,
    sample: Slot<CitationAsked, Option<PickerFormatPreviewResult>>,
    examples: Slot<Forms, Option<FormDetails>>,
    lookup: Slot<(String, String), Results>,
    passages: Slot<Passages, ()>,
    rows: Slot<RowsAsked, Result<Rows, EngineError>>,
    /// Whether Return can open the marked paper here.
    pub opens: bool,
    pub details: RowDetails,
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
    fn want(&mut self, question: Option<Q>, jobs: &mut u64, ask: impl FnOnce(Q) -> Question, out: &mut Vec<Out>) {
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
    Repeats(Repeats),
    Clue(Clue),
    Sample(CitationAsked),
    Examples(Forms),
    Lookup((String, String), Language),
    Rows(RowsAsked),
    Passages(Passages),
    Works(WorksAsked),
    Citation(CitationAsked),
}

pub(in crate::picker) enum Answer {
    Repeats(Vec<Option<String>>),
    Clue(Option<Hint>),
    Sample(Option<PickerFormatPreviewResult>),
    Examples(Option<FormDetails>),
    Lookup(Results),
    Rows(Box<Result<Rows, EngineError>>),
    Passages(Vec<Pick>),
    Works(HashMap<u64, Standing>),
    Citation(Box<Result<Citation, PickerStatus>>, Vec<crate::write::SuggestedKey>),
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct RowsAsked {
    // Retyping the same words is a new search. Highlights may have
    // arrived since the earlier answer.
    typing: u64,
    pub text: String,
    pub sort: PickerSort,
    /// What each row says beside its title, as chosen in Settings.
    pub details: RowDetails,
    pub language: Language,
    pub library: Library,
    pub recent: Arc<Vec<ItemRef>>,
    /// Return can open a paper here, so say which of them have something to open.
    pub opens: bool,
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
    pub lookup: Option<Entry>,
    pub cites: Vec<Cite>,
    pub page_at: Option<usize>,
    pub format: String,
    pub form: ibis_core::contract::CitationForm,
    pub locale: Option<String>,
    pub keep_order: bool,
    pub language: Language,
    pub library: Library,
    pub spent: u64,
}

impl PartialEq for Cite {
    /// Why a search found a paper doesn't change its citation.
    fn eq(&self, other: &Self) -> bool {
        self.row.id == other.row.id
            && self.row.cite == other.row.cite
            && self.occurrence() == other.occurrence()
            && self.details == other.details
    }
}

impl CitationAsked {
    pub(in crate::picker) fn draft(
        &self,
        page: Option<(usize, &ibis_core::contract::picker::PickerDetails)>,
    ) -> crate::picker::Draft {
        let items = self.cites.iter().enumerate().map(|(i, c)| {
            let details = match page {
                Some((at, details)) if at == i => details,
                _ => &c.details,
            };
            (&c.row, details)
        });
        let mut draft = crate::picker::citation_draft(items, &self.format, self.keep_order && self.cites.len() > 1);
        draft.form = self.form;
        draft.output_locale.clone_from(&self.locale);
        draft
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
    DocumentOnly(PickerRow),
    /// Another one took its address.
    Changed(PickerRow),
    Missing,
}

type Passages = (RowsAsked, crate::service::PassageRequest, u64);

pub(in crate::picker) struct Links {
    pub doi: Option<String>,
    pub url: Option<String>,
    pub flagged: Option<(String, String)>,
    /// Open Reference has something to open.
    pub opens: bool,
}

/// The papers for a search.
pub(in crate::picker) struct Rows {
    /// During a field correction the original work can come from another library.
    pub source: Option<Arc<ibis_core::contract::Snapshot>>,
    /// The words that found the last part's papers.
    pub words: String,
    pub quoted: Vec<ItemRef>,
    passages: Option<(crate::service::PassageRequest, u64)>,
    fallback: Option<crate::picker::near::Sample>,
    pub entry: Option<Entry>,
    pub links: HashMap<ItemRef, Links>,
    pub hidden: Option<crate::picker::filters::Hidden>,
    pub filters: Vec<(String, String)>,
    pub scopes: Vec<(String, String)>,
    pub disclosure: Option<(String, crate::online::Disclosure)>,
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
    /// Further copies of a listed paper, by the one each can stand for.
    pub copies: HashMap<ItemRef, ItemRef>,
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
                        copies: segment.copies.iter().cloned().collect(),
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
            links: HashMap::new(),
            hidden: found.hidden,
            filters: vec![],
            scopes: vec![],
            disclosure: None,
            passages: found.passages,
            quoted: found.evidence.quoted,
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
            recent: Arc::new(recent),
            ..Self::default()
        }
    }

    pub fn rows_asked(&self, person: &Person, language: Language) -> Option<RowsAsked> {
        Some(RowsAsked {
            typing: person.field.number(),
            text: person.field.asked(),
            sort: person.sort,
            details: self.details,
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
            opens: self.opens,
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

    pub fn want_repeats(&mut self, asked: Option<Repeats>, out: &mut Vec<Out>) {
        self.repeated.want(asked, &mut self.jobs, Question::Repeats, out);
    }

    pub fn repeated(&self, asked: &Repeats) -> Option<&Vec<Option<String>>> {
        self.repeated.now(asked)
    }

    pub fn want_clue(&mut self, fact: Option<Fact>, language: Language, out: &mut Vec<Out>) {
        let ask = fact.zip(self.library).map(|(f, l)| (f, l, language));
        if ask.is_none() {
            // Nothing found, or no answer. The next time asks again.
            let message = |(_, hint): &mut (_, Option<Hint>)| matches!(hint, Some(Hint::Message(_)));
            self.clue.have.take_if(message);
        }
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
    pub fn sampling(&self, question: &CitationAsked) -> bool {
        self.sample.now(question).is_none()
    }
    pub fn sample(&self, question: &CitationAsked) -> Option<PickerFormatPreviewResult> {
        self.sample.now(question)?.clone()
    }
    pub fn examples(&self, question: &Forms) -> Option<FormDetails> {
        self.examples.now(question)?.clone()
    }

    pub fn lookup(&mut self, query: Option<(String, String)>, language: Language, out: &mut Vec<Out>) {
        if query.is_none() {
            self.forget_failed_lookup();
        }
        self.lookup
            .want(query, &mut self.jobs, |q| Question::Lookup(q, language), out);
    }
    /// A failure is no answer: the next press asks again.
    pub fn forget_failed_lookup(&mut self) {
        self.lookup.have.take_if(|(_, results)| results.is_err());
    }
    pub fn results(&self, query: &(String, String)) -> Option<&Results> {
        self.lookup.now(query)
    }

    pub fn take(&mut self, job: u64, answer: Answer) -> bool {
        match answer {
            Answer::Repeats(result) => self.repeated.take(job, result),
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
            Answer::Rows(rows) => self.rows.take(job, *rows),
            Answer::Works(works) => self.works.take(job, works),
            Answer::Citation(citation, keys) => {
                if !self.citation.take(job, *citation) {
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
        Question::Repeats((drafts, style, locale, language, _)) => Answer::Repeats(
            drafts
                .iter()
                .map(|draft| {
                    let rows = draft
                        .items
                        .iter()
                        .map(|kept| kept.row(engine, *language, Default::default()))
                        .collect::<Option<Vec<_>>>()?;
                    let mut citation = crate::picker::citation_draft(
                        rows.iter().zip(&draft.items).map(|(row, kept)| (row, &kept.details)),
                        style,
                        draft.keep_order,
                    );
                    citation.output_locale.clone_from(locale);
                    let request = crate::citations::draft_request(citation).ok()?;
                    let result = engine
                        .prepare_picker_citation(&request, None, cancel)
                        .ok()?
                        .into_result();
                    (!result.text.is_empty()).then_some(result.text)
                })
                .collect(),
        ),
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
        Question::Lookup((query, token), language) => {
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
                        let library = engine.snapshot().ok();
                        let mut offered = Vec::<Hit>::new();
                        for choice in r
                            .data
                            .found
                            .into_iter()
                            .map(|f| LookupChoice {
                                record: f.record,
                                grants: vec![],
                                open_pdf: f.open_pdf,
                            })
                            .chain(r.data.choices)
                            .filter(|c| c.record["title"].as_str().is_some_and(|t| !t.is_empty()))
                        {
                            let (item, version) = library
                                .as_ref()
                                .zip(choice.record.as_object())
                                .map(|(lib, fields)| crate::write::held(lib.objects(), fields))
                                .unwrap_or_default();
                            let held = item.and_then(|id| {
                                crate::picker::row(library.as_ref()?.get(&id)?, *language, Default::default())
                            });
                            if held.as_ref().is_some_and(|row| {
                                offered
                                    .iter()
                                    .any(|h| h.held.as_ref().is_some_and(|old| old.id == row.id))
                            }) {
                                continue;
                            }
                            let lookup = if held.is_none() {
                                lookup_snapshot(&choice.record).ok().and_then(|lib| {
                                    crate::picker::row(lib.objects().first()?, *language, Default::default())
                                })
                            } else {
                                None
                            };
                            offered.push(Hit {
                                record: Arc::new(choice.record),
                                held,
                                lookup,
                                version,
                                grants: choice.grants,
                                pdf: choice.open_pdf.as_deref().and_then(public_link),
                            });
                        }
                        offered
                    })
                    .map_err(|e| crate::catalogue::error(&e, crate::catalogue::Audience::App)),
            )
        }
        Question::Rows(asked) => {
            let presentation = SearchPresentation {
                sort: asked.sort,
                details: asked.details,
                ..Default::default()
            };
            let found = crate::picker::search(engine, &asked.text, &asked.recent, asked.language, presentation, cancel);
            Answer::Rows(Box::new(found.map(|found| {
                let mut rows = Rows::new(asked, found);
                if document.is_some() {
                    rows.source = engine.snapshot().ok();
                }
                rows.scopes = engine.picker_scopes(&asked.text).unwrap_or_default();
                if rows.scopes.is_empty() && rows.entry.is_none() {
                    use ibis_core::search::query::{filter_tokens, without_filters};
                    rows.filters = filter_tokens(&asked.text)
                        .filter(|t| t.finished)
                        .map(|t| {
                            (
                                crate::picker::filters::label(engine, asked.language, &t),
                                without_filters(&asked.text, &[t.start]),
                            )
                        })
                        .collect();
                }
                if let Ok(library) = engine.snapshot() {
                    let status = rows
                        .picks
                        .iter()
                        .any(|p| p.row.flag.is_some())
                        .then(|| engine.online_status())
                        .flatten();
                    let with_pdf = if asked.opens {
                        engine.with_pdf_here(rows.picks.iter().map(|pick| &pick.row.id), cancel)
                    } else {
                        Default::default()
                    };
                    for pick in rows.picks.iter() {
                        let row = &pick.row;
                        let Some(record) = library
                            .get(&row.id)
                            .filter(|item| item.fingerprints.cite == row.cite)
                            .and_then(|item| item.object.as_record())
                        else {
                            continue;
                        };
                        let flagged = row.flag.as_ref().and_then(|shown| {
                            let (flag, link) = crate::picker::flag(
                                status.as_deref(),
                                record,
                                shown.kind == ibis_core::contract::picker::PickerRowFlagKind::Retraction,
                                asked.language,
                            )?;
                            (flag == *shown).then_some((flag.action?.label, crate::online::public_link(&link?)?))
                        });
                        rows.links.insert(
                            row.id.clone(),
                            Links {
                                doi: ibis_core::identifier::record_doi(record),
                                url: record
                                    .csl
                                    .get("URL")
                                    .and_then(|u| u.as_str())
                                    .and_then(crate::online::public_link),
                                flagged,
                                opens: asked.opens
                                    && (crate::picker::links::Links::can_open(record, Some(engine))
                                        || with_pdf.contains(&row.id)),
                            },
                        );
                    }
                }
                if (rows.picks.is_empty() || rows.near)
                    && rows.entry.is_none()
                    && rows.hidden.is_none()
                    && rows.scopes.is_empty()
                {
                    let query = crate::online::outgoing(&asked.text);
                    if !query.is_empty()
                        && query.chars().count() <= 300
                        && crate::online::may_leave(&query).is_ok()
                        && crate::online::accepts_text(&query)
                        && crate::online::lookup_input::offers_row(engine, &query)
                        && let Some(d) = crate::online::Disclosure::new(engine, &query)
                    {
                        rows.disclosure = Some((query, d));
                    }
                }
                rows
            })))
        }
        Question::Works(asked) => {
            let read = |kept: &KeptItem| {
                if let Some(row) = document
                    .and_then(|d| d.get(&kept.item))
                    .and_then(|object| crate::picker::row(object, asked.language, Default::default()))
                {
                    if let Ok(snapshot) = engine.snapshot()
                        && !snapshot
                            .objects()
                            .iter()
                            .filter_map(|object| object.object.as_record())
                            .any(|record| {
                                kept.work
                                    .can_be(&crate::service::verification::ConfirmedWork::read(record))
                            })
                    {
                        return Standing::DocumentOnly(row);
                    }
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
                for cite in &asked.cites {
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
            Answer::Citation(Box::new(written), keys)
        }
    }
}

pub(in crate::picker) fn reader_locator(
    page: &ibis_core::contract::picker::PickerReaderPage,
) -> Result<Option<Locator>, ()> {
    use ibis_core::contract::LocatorTerm;
    match &page.typed {
        Some(typed) => ibis_core::locator::read_field(LocatorTerm::Page, typed)
            .ok()
            .filter(|locator| locator.term == LocatorTerm::Page)
            .map(Some)
            .ok_or(()),
        None => Ok(page
            .printed
            .as_deref()
            .and_then(ibis_sources::pdf::citable_label)
            .as_deref()
            .and_then(crate::picker::page_locator)),
    }
}

pub(in crate::picker) fn clue(engine: &Engine, fact: &Fact, language: Language, cancel: &Cancellation) -> Option<Hint> {
    let row = match fact {
        Fact::Page(page) => {
            if reader_locator(page).is_err() {
                return Some(Hint::Message(crate::catalogue::say(
                    language,
                    "preview-page-not-citable",
                    &[],
                )));
            }
            if !engine.matches_reader_page(page, cancel) {
                return None;
            }
            let snapshot = engine.snapshot().ok()?;
            crate::picker::row(snapshot.get(&page.item)?, language, Default::default())
        }
        Fact::CheckPdf(shown) => {
            let file = std::path::Path::new(&shown.path);
            let stop = cancel.clone();
            let bytes =
                ibis_sources::pdf::PdfReader::attachment_bytes(file, Arc::new(move || stop.is_cancelled())).ok()?;
            if ibis_core::contract::Fingerprint::of_bytes(&bytes) != shown.hash {
                return None;
            }
            let checked = crate::online::local_pdf_reference(engine, file, cancel).and_then(|pdf| {
                let lookup = pdf.lookup.ok_or_else(crate::online::input)?;
                let disclosure = crate::online::Disclosure::identifier(&lookup.id);
                if !shown
                    .sends
                    .as_ref()
                    .is_some_and(|(token, _)| *token == disclosure.token())
                {
                    return Err(crate::online::input());
                }
                lookup.read(engine, cancel)
            });
            return Some(match checked {
                Ok(record) => Hint::NewPdf(Dropped {
                    sends: None,
                    record: Arc::new(record),
                    ..(**shown).clone()
                }),
                Err(e) => Hint::Message(crate::catalogue::error(&e, crate::catalogue::Audience::App)),
            });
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
                    sends: pdf.lookup.as_ref().map(|lookup| {
                        let d = crate::online::Disclosure::identifier(&lookup.id);
                        (d.token(), d.say(language, "picker-online-confirm-pdf", &[]))
                    }),
                    path: path.clone(),
                    hash: hash?,
                    record: Arc::new(pdf.record),
                }));
            }
            let snapshot = engine.snapshot().ok()?;
            crate::picker::row(snapshot.get(&pdf.existing?.id)?, language, Default::default())
        }
        Fact::Online(id, value, _) => {
            return Some(report(engine, *id, value, language, cancel).unwrap_or_else(|error| {
                Hint::Message(crate::catalogue::error(&error, crate::catalogue::Audience::App))
            }));
        }
        Fact::Clipboard(text) => return super::suggestions::clipboard(engine, text, language, cancel),
        Fact::Zotero(titles) => return super::suggestions::zotero(engine, titles, language, cancel),
        Fact::Check(text) => {
            let request = crate::VerifyRequest::local_selection(text.to_string());
            let report = match engine.verify(&request, cancel) {
                Ok(found) if found.value.citations.is_empty() => crate::catalogue::say(language, "verify-empty", &[]),
                Ok(found) => found.value.report(language),
                Err(error) => crate::catalogue::error(&error, crate::catalogue::Audience::App),
            };
            return Some(Hint::Message(report));
        }
        Fact::Browser(url) => {
            // All shells reduce the address to a transient local match before the link.
            let page: ibis_core::identifier::BrowserPage = serde_json::from_str(url).ok()?;
            crate::picker::row(engine.page_reference(&page)?.as_ref(), language, Default::default())
        }
    }?;
    Some(Hint::Found(Box::new(row)))
}

fn report(
    engine: &Engine,
    id: PickerActionId,
    value: &str,
    language: Language,
    cancel: &Cancellation,
) -> Result<Hint, EngineError> {
    use crate::online;
    use PickerActionId::*;
    let request = online::CheckOnlineRequest {
        target: online::CheckScope::One { value: value.into() },
    };
    let (text, link) = match id {
        RetractionCheck => {
            let result = online::retraction(engine, request, cancel)?;
            let url = result
                .data
                .checks
                .iter()
                .flat_map(|c| &c.updates)
                .find_map(|u| ibis_core::identifier::public_doi(u.related_doi.as_deref()?))
                .or_else(|| ibis_core::identifier::public_doi(value))
                .map(|doi| format!("https://doi.org/{doi}"));
            (result.text, url)
        }
        FindFreeCopy => {
            let result = online::open_access(engine, request, cancel)?;
            let link = result
                .data
                .checks
                .into_iter()
                .find_map(|c| c.open_access)
                .and_then(|oa| oa.pdf_url.or(oa.url));
            (result.text, link)
        }
        DeadLinkCheck => {
            let result = online::dead_link(engine, request, cancel)?;
            let link = result.data.checks.into_iter().find_map(|c| c.snapshot_url);
            (result.text, link)
        }
        ArchiveLink | SaveArchiveLink => {
            use crate::abilities::{self, Answer, Origin};
            let ability = abilities::for_link().ok_or_else(online::input)?;
            let mut link = crate::request::AbilityRequest::link(ability, value.into());
            // Only Press::Publish on this exact URL becomes the save command.
            link.publish = id == SaveArchiveLink;
            let Answer::Open { text, uri, .. } = engine.run_ability(&link, language, Origin::Command, cancel)?.value
            else {
                return Err(online::input());
            };
            (Some(text), uri)
        }
        _ => return Err(online::input()),
    };
    Ok(Hint::Report(
        text.unwrap_or_default(),
        link.as_deref().and_then(online::public_link),
    ))
}

// A menu sample is never published as a ticket.
fn sample(engine: &Engine, asked: &CitationAsked, cancel: &Cancellation) -> Option<PickerFormatPreviewResult> {
    let output = crate::outputs::find(&asked.format).filter(|o| !o.zotero_items)?;
    let mut draft = asked.draft(None);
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
        }),
        entry: crate::picker::render_bibliography(
            engine,
            asked.cites.iter().map(|c| &c.row),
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
        // A numbered style and the reading list write a whole entry, which has its own full stop.
        after: if !note && result.text.trim_end().ends_with(['.', '。', '!', '?']) {
            String::new()
        } else {
            say("picker-sample-sentence-end")
        },
        note_mark: note.then(|| "1".into()),
        heading: preview
            .entry
            .as_ref()
            .map(|_| crate::service::document::bibliography_heading(style, note, asked.language)),
        hanging_indent: preview.entry.is_some() && resolved.is_some_and(|s| s.hangs_entries()),
    });
    for line in [&mut preview.citation, &mut preview.entry].into_iter().flatten() {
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
    let lookup = asked
        .lookup
        .as_ref()
        .and_then(|record| crate::online::lookup_snapshot(record).ok());
    let document = lookup.as_ref().or(document);
    let written = crate::picker::preview(engine, drawn, asked, document)?;
    let prepared = engine
        .citations()
        .prepared(SessionId::PICKER, &written.shown.ticket, &written.shown.content_hash)
        .ok();
    let left_out = |live| {
        let prepared = prepared.as_deref()?;
        crate::picker::details::left_out(asked.language, prepared, live)
    };
    let add_page = crate::picker::add_page::find(engine, asked, &written.shown, document);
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

#[cfg(test)]
impl super::Session {
    pub(in crate::picker) fn offer_lookup(&mut self, record: Entry) {
        let query = (self.person.field.text().to_owned(), "shown".to_owned());
        self.lookup = Some(query.clone());
        let snapshot = crate::online::lookup_snapshot(&record).unwrap();
        let row = crate::picker::row(&snapshot.objects()[0], Language::English, Default::default()).unwrap();
        self.known.lookup.have = Some((
            query,
            Ok(vec![Hit {
                record,
                lookup: Some(row),
                held: None,
                version: false,
                grants: vec![],
                pdf: None,
            }]),
        ));
    }
}
