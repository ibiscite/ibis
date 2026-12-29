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

pub(in crate::picker) struct Known {
    rows: Slot<RowsAsked, Result<Rows, EngineError>>,
    works: Slot<WorksAsked, HashMap<u64, Standing>>,
    citation: Slot<CitationAsked, Result<Citation, PickerStatus>>,
    pub front: Front,
    /// The last order whose ticket was used.
    pub spent: u64,
    pub library: Option<Library>,
    recent: Arc<Vec<ItemRef>>,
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
    Rows(RowsAsked),
    Works(WorksAsked),
    Citation(CitationAsked),
}

pub(in crate::picker) enum Answer {
    Rows(Result<Rows, EngineError>),
    Works(HashMap<u64, Standing>),
    Citation(Result<Citation, PickerStatus>),
}

#[derive(Clone, PartialEq)]
pub(in crate::picker) struct RowsAsked {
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

/// The papers for a search.
pub(in crate::picker) struct Rows {
    /// The words that found the last part's papers.
    pub words: String,
    pub entry: Option<String>,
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
        let entry = crate::online::lookup_input::pasted_title(&asked.text);
        if entry.is_some() {
            found.sections.clear();
            found.segments.clear();
            found.count_label = None;
        }
        let pages = found.evidence.pages;
        let pick = |row: &PickerRow, page: Option<&Locator>| {
            Arc::new(Pick {
                row: row.clone(),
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
            entry,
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
            rows: Slot::default(),
            works: Slot::default(),
            citation: Slot::default(),
            front: Front::default(),
            spent: 0,
            library: None,
            recent: Arc::new(recent),
            jobs: 0,
        }
    }

    pub fn rows_asked(&self, person: &Person, language: Language) -> Option<RowsAsked> {
        Some(RowsAsked {
            text: person.field.asked(),
            sort: person.sort,
            language,
            library: self.library?,
            recent: if person.field.is_empty() {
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
        self.rows.want(rows, &mut self.jobs, Question::Rows, out);
        self.works.want(works, &mut self.jobs, Question::Works, out);
    }

    pub fn take(&mut self, job: u64, answer: Answer) -> bool {
        match answer {
            Answer::Rows(rows) => self.rows.take(job, rows),
            Answer::Works(works) => self.works.take(job, works),
            Answer::Citation(citation) => self.citation.take(job, citation),
        }
    }

    /// The rows for the search as it is now, not those of an earlier one. The library may
    /// have changed since: `searching` says so, and nothing is offered until it is read.
    pub fn rows_now(&self, person: &Person) -> Option<&Rows> {
        let (asked, rows) = self.rows.have.as_ref()?;
        rows.as_ref().ok().filter(|_| {
            Some(asked.library) == self.library && asked.sort == person.sort && asked.text == person.field.asked()
        })
    }

    /// The newest rows there are. They stay on screen until the next ones come.
    pub fn rows_shown(&self) -> Option<&Result<Rows, EngineError>> {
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
    cancel: &Cancellation,
) -> Answer {
    match question {
        Question::Rows(asked) => {
            let presentation = SearchPresentation {
                sort: asked.sort,
                ..Default::default()
            };
            let found = crate::picker::search(engine, &asked.text, &asked.recent, asked.language, presentation, cancel);
            Answer::Rows(found.map(|found| Rows::new(asked, found)))
        }
        Question::Works(asked) => {
            let read = |kept: &KeptItem| {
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
        Question::Citation(asked) => Answer::Citation(write(engine, drawn, asked)),
    }
}

fn write(engine: &Engine, drawn: &mut Entries, asked: &CitationAsked) -> Result<Citation, PickerStatus> {
    let entry = |(index, Asked(cite)): (usize, &Asked)| PickerEntry {
        locator_kind: crate::picker::session::locator_kind(&cite.row, &cite.details),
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
    draft.output_locale.clone_from(&asked.locale);
    let written = crate::picker::preview(engine, drawn, &entries, draft, &asked.format, asked.language, None)?;
    let prepared = engine
        .citations()
        .prepared(SessionId::PICKER, &written.shown.ticket, &written.shown.content_hash)
        .ok();
    let left_out = |live| {
        let prepared = prepared.as_deref()?;
        crate::picker::session::left_out(asked.language, prepared, live)
    };
    let add_page = crate::picker::add_page::find(
        engine,
        &entries,
        |items| {
            let mut draft = crate::picker::citation_draft(items, &asked.format, asked.keep_order && entries.len() > 1);
            draft.output_locale.clone_from(&asked.locale);
            draft
        },
        &written.shown,
        asked.language,
        None,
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
