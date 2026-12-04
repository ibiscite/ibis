//! The picker session: one per picker connection, owning everything a shell
//! would otherwise keep a copy of (decision 0066). A shell sends intents and
//! draws the state each reply carries; it keeps only windows, focus and keys.
use super::{DRAFT_KEPT_FOR, PickerChoices, PickerResume, PickerSearchResult, preview, problem_status, search, word};
use crate::catalogue;
use crate::citations::SessionId;
use crate::{Cancellation, Engine, ProjectRead, outputs};
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use super::PickerOpening;
use super::actions::ScreenInput;

mod notice;
pub use notice::NoticeMemory;

static OPENINGS: AtomicU64 = AtomicU64::new(1);
use notice::{NoticeCandidates, NoticeOpening};

fn tidy(mut details: PickerDetails) -> PickerDetails {
    let keep = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    details.locator = details.locator.filter(|locator| !locator.value.trim().is_empty());
    details.prefix = keep(details.prefix);
    details.suffix = keep(details.suffix);
    details
}

enum PickerUndo {
    Selection {
        added: Vec<(PickerRow, PickerDetails)>,
        keep_order: bool,
    },
    Removal {
        index: usize,
        entry: Box<(PickerRow, PickerDetails)>,
    },
}

#[derive(Default)]
pub struct PickerSession {
    language: Language,
    opening: PickerOpening,
    practice: bool,
    presentation: PickerPresentation,
    recent: Vec<ItemRef>,
    scope: Option<PickerFormatScope>,
    held: Option<String>,
    query: String,
    found: Option<PickerSearchResult>,
    highlight: Option<ItemRef>,
    /// The row the person highlighted, until a search moves the highlight.
    chosen: Option<ItemRef>,
    added: Vec<(PickerRow, PickerDetails)>,
    keep_order: bool,
    undo: Option<PickerUndo>,
    /// What the last Undo took away, until the citation changes again.
    redo: Option<PickerUndo>,
    rendered: Option<(Vec<PickerEntry>, OutputSpec, bool, PickerPreviewResult)>,
    bibliography: Option<ProjectRead>,
    source_choices: BTreeMap<String, RowSelection>,
    forced_source: Option<String>,
    choice_opening: u64,
    problem: Option<PickerStatus>,
    revision: u64,
    dismissed_at: Option<SystemTime>,
    resumed: Option<String>,
    notice_opening: NoticeOpening,
    notice_memory: NoticeMemory,
    notice_offers: Vec<NoticePrompt>,
    notice_tip: bool,
    notice_completed_deliveries: u64,
    notice_generation: u64,
    notice_prompt: Option<NoticePrompt>,
    removal_notice: Option<(Instant, String)>,
}

impl PickerSession {
    pub(super) fn open_practice(engine: &Engine, language: Language) -> (Self, PickerState) {
        // Practice has no format scope, so the normal preview cannot publish a ticket.
        let mut session = Self {
            language,
            practice: true,
            ..Self::default()
        };
        let state = session.refresh(engine);
        (session, state)
    }

    pub(super) fn practice_selection(&self) -> Option<&PickerRow> {
        self.highlight
            .as_ref()
            .filter(|_| !self.blocked())
            .and_then(|item| self.rows().find(|row| &row.id == item))
    }

    /// Open over the current library and target, with any citation to take back.
    pub fn open(
        &mut self,
        engine: &Engine,
        opening: PickerOpening,
        scope: PickerFormatScope,
        recent: Vec<ItemRef>,
        language: Language,
        resume: Option<PickerResume>,
    ) -> PickerState {
        let PickerResume {
            citation,
            query,
            highlight,
            chosen,
            dismissed_for,
        } = resume.unwrap_or_default();
        let resumed = dismissed_for.and_then(|age| match age.as_secs() / 60 {
            0 => Some(word(language, "picker-native-resumed-now", &[])),
            minutes => catalogue::count_in(language, "picker-native-resumed-minutes", minutes as usize),
        });
        let revision = self.revision;
        let notice_memory = std::mem::take(&mut self.notice_memory);
        let notice_opening = std::mem::take(&mut self.notice_opening);
        let notice_generation = self.notice_generation;
        let ready = opening.ready();
        *self = Self {
            language,
            presentation: PickerPresentation {
                text_percent: opening.text_percent,
                ..PickerPresentation::default()
            },
            opening,
            recent,
            scope: Some(scope),
            query,
            highlight,
            chosen,
            resumed,
            notice_opening,
            notice_memory,
            notice_generation,
            revision,
            ..Self::default()
        };
        if ready {
            self.restore_citation(engine, citation);
        }
        self.refresh(engine)
    }

    /// Only a fresh summon consumes the previous opening's offer cooldown.
    pub fn begin_notices(&mut self, mut memory: NoticeMemory) {
        self.notice_opening = NoticeOpening::begin(&mut memory);
        self.notice_memory = memory;
        self.notice_generation = self.notice_generation.wrapping_add(1);
    }

    pub fn suppress_notices(&mut self) {
        self.notice_opening = NoticeOpening::default();
        self.notice_prompt = None;
        self.notice_tip = false;
    }

    /// Confirm a shell effect against the prompt in this opening.
    pub fn accepts_notice_feedback(&self, opening: u64, prompt: NoticePrompt, feedback: NoticeFeedback) -> bool {
        self.notice_generation != 0
            && self.notice_generation == opening
            && (self.notice_prompt == Some(prompt)
                || matches!(feedback, NoticeFeedback::Shown) && self.notice_opening.selected(prompt))
    }

    /// Resume a warm dismissal once, or refresh the current opening.
    pub fn take_resume(&mut self, continuing: bool) -> Option<PickerResume> {
        self.take_resume_at(continuing, SystemTime::now())
    }

    pub(super) fn take_resume_at(&mut self, continuing: bool, now: SystemTime) -> Option<PickerResume> {
        let dismissed_for = if let Some(at) = self.dismissed_at.take() {
            Some(now.duration_since(at).ok().filter(|age| *age < DRAFT_KEPT_FOR)?)
        } else if continuing {
            None
        } else {
            return None;
        };
        Some(PickerResume {
            citation: self.draft(),
            query: self.query.clone(),
            highlight: self.highlight.clone(),
            chosen: self.chosen.clone(),
            dismissed_for,
        })
    }

    pub(super) fn dismiss_at(&mut self, now: SystemTime) {
        let moved_highlight = self
            .highlight
            .as_ref()
            .is_some_and(|highlight| self.rows().next().is_some_and(|first| &first.id != highlight));
        if !self.query.is_empty() || !self.added.is_empty() || self.held.is_some() || moved_highlight {
            self.dismissed_at.get_or_insert(now);
        }
    }

    pub(super) fn added(&self) -> impl Iterator<Item = &(PickerRow, PickerDetails)> {
        self.added.iter()
    }

    pub(super) fn keeps_order(&self) -> bool {
        self.keep_order
    }

    pub(super) fn held_format(&self) -> Option<&str> {
        self.held.as_deref()
    }

    pub(super) fn language(&self) -> Language {
        self.language
    }

    /// A saved citation comes back: only formats Ibis offers, and forms that format has.
    pub(super) fn restored(&mut self, added: Vec<(PickerRow, PickerDetails)>, keep_order: bool, held: Option<String>) {
        self.held = held.filter(|id| outputs::outputs().iter().any(|output| &output.id == id));
        let forms = self.forms();
        self.added = added
            .into_iter()
            .map(|(row, mut details)| {
                details.form = details.form.filter(|form| forms.contains(form));
                (row, details)
            })
            .collect();
        self.keep_order = keep_order;
        self.undo = None;
        self.redo = None;
        self.rendered = None;
    }

    /// After a delivery or Start Over, there is no citation left to resume.
    pub fn delivered(&mut self) {
        self.added.clear();
        self.retire_choices();
        self.undo = None;
        self.redo = None;
        self.rendered = None;
        self.query.clear();
        self.clear_selection();
        self.keep_order = false;
        self.held = None;
        self.dismissed_at = None;
        self.resumed = None;
        self.removal_notice = None;
    }

    fn retire_choices(&mut self) {
        self.source_choices.clear();
        self.forced_source = None;
        self.choice_opening = OPENINGS.fetch_add(1, Ordering::Relaxed);
    }

    fn clear_selection(&mut self) {
        self.highlight = None;
        self.chosen = None;
    }

    /// A delivery spent its ticket but its write failed: the next state renders a new one.
    pub fn forget_preview(&mut self) {
        self.rendered = None;
    }

    pub fn scope(&self) -> Option<&PickerFormatScope> {
        self.scope.as_ref()
    }

    pub fn context_is_current(
        &self,
        saved: Option<&crate::settings::Settings>,
        app: Option<&ibis_core::destination::AppId>,
        site: Option<&ibis_core::destination::AppId>,
    ) -> bool {
        self.scope.as_ref().is_some_and(|scope| {
            super::scope_is_current(scope, saved, app, site)
                && self.opening.writing.as_ref() == saved.and_then(|saved| super::format_scope::writing(scope, saved))
        })
    }

    /// A changed scope withdraws the shown ticket and draws a fresh citation.
    pub fn set_scope(
        &mut self,
        engine: &Engine,
        scope: PickerFormatScope,
        saved: &crate::settings::Settings,
    ) -> PickerState {
        self.opening.writing = super::format_scope::writing(&scope, saved).cloned();
        self.scope = Some(scope);
        self.held = None;
        self.refresh(engine)
    }

    pub fn act(&mut self, engine: &Engine, intent: PickerIntent) -> Result<PickerState, EngineError> {
        use PickerIntent::*;
        match intent {
            NoticeContext {
                offers,
                tip,
                completed_deliveries,
            } => {
                self.notice_offers = offers;
                self.notice_tip = tip;
                self.notice_completed_deliveries = completed_deliveries;
            }
            Presentation { presentation } => {
                self.presentation = presentation;
            }
            NoticeFeedback {
                opening,
                prompt,
                feedback,
            } => {
                if !self.accepts_notice_feedback(opening, prompt, feedback) {
                    return Err(ErrorCode::BadInput.into());
                }
                self.notice_memory.record(prompt, feedback);
            }
            Type { query } => {
                if query.len() > 64 * 1024 {
                    return Err(ErrorCode::BadInput.into());
                }
                self.query = query;
                self.search(engine)?;
            }
            Highlight { item } => {
                if self.rows().any(|row| row.id == item) {
                    self.highlight = Some(item.clone());
                    self.chosen = Some(item);
                }
            }
            Move { step } => {
                let rows: Vec<_> = self.rows().map(|row| row.id.clone()).collect();
                if !rows.is_empty() {
                    let current = self
                        .highlight
                        .as_ref()
                        .and_then(|id| rows.iter().position(|row| row == id))
                        .unwrap_or(0) as i64;
                    let next = (current + i64::from(step)).clamp(0, rows.len() as i64 - 1) as usize;
                    self.highlight = Some(rows[next].clone());
                    self.chosen = self.highlight.clone();
                }
            }
            Add => self.add_pending(engine, true)?,
            Toggle { item } => {
                if !self.remove_added(&item) {
                    let Some(row) = self.rows().find(|row| row.id == item).cloned() else {
                        return Ok(self.state(engine));
                    };
                    self.save_undo();
                    let details = self.typed_details(&row.id);
                    self.added.push((row, details));
                }
            }
            Remove { item } => {
                if !self.remove_added(&item) && self.highlight.as_ref() == Some(&item) {
                    self.clear_selection();
                }
            }
            Reorder { item, step } => {
                if let Some(index) = self.added.iter().position(|(row, _)| row.id == item) {
                    let next = index as i64 + i64::from(step);
                    if (0..self.added.len() as i64).contains(&next) {
                        self.save_undo();
                        self.added.swap(index, next as usize);
                        self.keep_order = true;
                    }
                }
            }
            Details { item, details } => {
                let details = tidy(details);
                if let Some((_, current)) = self.added.iter_mut().find(|(row, _)| row.id == item) {
                    *current = details;
                } else if self.pending().iter().any(|(row, _, _)| row.id == item) {
                    // Changing a typed or highlighted reference keeps it and
                    // every other reference typed beside it.
                    self.add_pending(engine, false)?;
                    if let Some((_, current)) = self.added.iter_mut().find(|(row, _)| row.id == item) {
                        *current = details;
                    }
                }
            }
            ChooseSource { item } => {
                let row = self
                    .rendered
                    .as_ref()
                    .and_then(|(entries, _, _, _)| entries.get(item))
                    .and_then(|entry| entry.row.search_row.as_ref())
                    .ok_or_else(|| EngineError::citation(CitationError::ChangedItem))?;
                self.forced_source = Some(row.reference.clone());
                self.rendered = None;
            }
            CancelSource => {
                if self.forced_source.take().is_some() {
                    self.rendered = None;
                }
            }
            SelectSource { item, selection } => {
                let stale = || EngineError::citation(CitationError::ChangedItem);
                let choice = self
                    .rendered
                    .as_ref()
                    .and_then(|(_, _, _, preview)| {
                        let CitationAlternative { choices, .. } = preview.alternative.as_ref()?;
                        choices.iter().find(|choice| choice.item == item)
                    })
                    .ok_or_else(stale)?;
                let reference = choice.reference.clone();
                let selection = if choice.revision != selection.revision {
                    self.forced_source = Some(reference.clone());
                    self.rendered = None;
                    None
                } else if choice.candidates.iter().any(|output| {
                    output.candidate.record_id == selection.record_id
                        && output.text.is_some()
                        && output.refusal.is_none()
                }) {
                    Some((reference.clone(), selection))
                } else {
                    return Err(stale());
                };
                let next = self.redraw(engine, selection);
                if next
                    .citation
                    .get(item)
                    .and_then(|entry| entry.row.search_row.as_ref())
                    .is_none_or(|row| row.reference != reference)
                {
                    return Err(stale());
                }
                return Ok(next);
            }
            KeepOrder { on } => {
                self.save_undo();
                self.keep_order = on;
            }
            UseFormat { id } => {
                let known = id
                    .as_ref()
                    .is_none_or(|id| outputs::outputs().iter().any(|output| &output.id == id));
                if !known {
                    return Err(ErrorCode::BadInput.into());
                }
                if self.held != id {
                    self.retire_choices();
                    self.rendered = None;
                }
                self.held = id;
                self.retain_supported_forms();
            }
            Undo => {
                self.removal_notice = None;
                if let Some(undo) = self.undo.take() {
                    self.redo = Some(self.snapshot());
                    match undo {
                        PickerUndo::Selection { added, keep_order } => {
                            self.added = added;
                            self.keep_order = keep_order;
                        }
                        PickerUndo::Removal { index, entry } => self.added.insert(index, *entry),
                    }
                    self.retain_supported_forms();
                }
            }
            Redo => {
                if let Some(PickerUndo::Selection { added, keep_order }) = self.redo.take() {
                    self.undo = Some(self.snapshot());
                    self.added = added;
                    self.keep_order = keep_order;
                    self.retain_supported_forms();
                }
            }
            ClearSearch => {
                self.query.clear();
                self.search(engine)?;
            }
            Dismiss => self.dismiss_at(SystemTime::now()),
            StartOver => {
                engine.citations().invalidate(SessionId::PICKER);
                self.delivered();
                self.search(engine)?;
            }
        }
        Ok(self.state(engine))
    }

    /// Search again and redraw, as after opening or a changed scope.
    pub fn refresh(&mut self, engine: &Engine) -> PickerState {
        engine.citations().invalidate(SessionId::PICKER);
        self.retire_choices();
        self.rendered = None;
        if self.search(engine).is_err() {
            self.found = None;
            self.clear_selection();
            self.problem = Some(problem_status(
                self.language,
                PickerProblemKind::LibraryRefreshFailed,
                "app-library-not-refreshed",
                None,
                Some(PickerFix::ReloadLibrary),
                None,
            ));
        }
        self.state(engine)
    }

    fn search(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.problem = None;
        if !self.opening.ready() && !self.practice {
            self.found = None;
            self.clear_selection();
            return Ok(());
        }
        let found = search(
            engine,
            &self.query,
            &self.recent,
            self.language,
            &Cancellation::default(),
        )?;
        let rows: Vec<_> = found.sections.iter().flat_map(|section| &section.rows).collect();
        if !self
            .highlight
            .as_ref()
            .is_some_and(|id| rows.iter().any(|row| &row.id == id))
        {
            self.highlight = rows.first().map(|row| row.id.clone());
            self.chosen = None;
        }
        self.found = Some(found);
        Ok(())
    }

    fn rows(&self) -> impl Iterator<Item = &PickerRow> {
        self.found
            .iter()
            .flat_map(|found| &found.sections)
            .flat_map(|section| &section.rows)
    }

    /// Moves the citation as it stands into what was added and clears the
    /// field. With nothing typed to add, Tab takes the highlighted result,
    /// even beside an added citation where Return would not cite it.
    fn add_pending(&mut self, engine: &Engine, highlighted: bool) -> Result<(), EngineError> {
        if self.blocked() {
            return Ok(());
        }
        let mut pending: Vec<_> = self
            .pending()
            .into_iter()
            .filter(|(_, _, added)| !added)
            .map(|(row, details, _)| (row, details))
            .collect();
        if highlighted
            && pending.is_empty()
            && let Some(row) = self
                .highlight
                .as_ref()
                .and_then(|id| self.rows().find(|row| &row.id == id))
            && !self.added.iter().chain(&pending).any(|(added, _)| added.id == row.id)
        {
            pending.push((row.clone(), self.typed_details(&row.id)));
        }
        if pending.is_empty() {
            return Ok(());
        }
        self.save_undo();
        self.added.extend(pending);
        self.query.clear();
        self.search(engine)
    }

    fn save_undo(&mut self) {
        self.removal_notice = None;
        self.redo = None;
        self.undo = Some(self.snapshot());
    }

    fn snapshot(&self) -> PickerUndo {
        PickerUndo::Selection {
            added: self.added.clone(),
            keep_order: self.keep_order,
        }
    }

    /// The typed signal and locator belong to the highlighted reference.
    fn typed_details(&self, item: &ItemRef) -> PickerDetails {
        if self.highlight.as_ref() != Some(item) {
            return PickerDetails::default();
        }
        let current = self
            .found
            .as_ref()
            .and_then(|found| found.segments.last())
            .filter(|segment| !segment.complete);
        PickerDetails {
            locator: current.and_then(|segment| segment.locator.clone()),
            prefix: current.and_then(|segment| segment.prefix.clone()),
            ..PickerDetails::default()
        }
    }

    /// The citation as it stands: what was added, then each finished typed
    /// reference, then the highlighted one while a reference is being typed or
    /// the citation would otherwise be empty.
    fn pending(&self) -> Vec<(PickerRow, PickerDetails, bool)> {
        self.pending_decided().0
    }

    /// The pending citation, and whether it is decided: a highlighted row it
    /// cites is the person's choice or the engine's unambiguous best match for
    /// what is being typed.
    fn pending_decided(&self) -> (Vec<(PickerRow, PickerDetails, bool)>, bool) {
        let mut entries: Vec<_> = self
            .added
            .iter()
            .map(|(row, details)| (row.clone(), details.clone(), true))
            .collect();
        let has = |entries: &[(PickerRow, PickerDetails, bool)], id: &ItemRef| {
            entries.iter().any(|(row, _, _)| &row.id == id)
        };
        let segments = self.found.iter().flat_map(|found| &found.segments);
        // A pasted list cites every reference it names, in order, wherever it was typed.
        for segment in segments.filter(|segment| segment.complete || segment.list.is_some()) {
            let details = PickerDetails {
                locator: segment.locator.clone(),
                prefix: segment.prefix.clone(),
                ..PickerDetails::default()
            };
            for row in segment
                .list
                .iter()
                .flatten()
                .chain(segment.row.as_ref().filter(|_| segment.complete))
            {
                if !has(&entries, &row.id) {
                    entries.push((row.clone(), details.clone(), false));
                }
            }
        }
        let typing = self
            .found
            .as_ref()
            .and_then(|found| found.segments.last())
            .is_some_and(|segment| !segment.complete && segment.list.is_none());
        let mut decided = true;
        if !self.blocked()
            && (typing || entries.is_empty())
            && let Some(row) = self
                .highlight
                .as_ref()
                .and_then(|id| self.rows().find(|row| &row.id == id))
            && !has(&entries, &row.id)
        {
            let best = self
                .found
                .as_ref()
                .and_then(|found| found.segments.last())
                .filter(|segment| !segment.complete)
                .and_then(|segment| segment.row.as_ref());
            decided = self.chosen.as_ref() == Some(&row.id) || best.is_some_and(|best| best.id == row.id);
            entries.push((row.clone(), self.typed_details(&row.id), false));
        }
        (entries, decided)
    }

    /// Something typed names no reference: nothing is cited or added until it does.
    fn blocked(&self) -> bool {
        self.found
            .iter()
            .flat_map(|found| &found.segments)
            .any(|segment| segment.unresolved)
    }

    fn format(&self) -> Option<String> {
        self.held
            .clone()
            .or_else(|| self.scope.as_ref().and_then(|scope| scope.format.clone()))
            .filter(|format| !format.is_empty())
    }

    fn retain_supported_forms(&mut self) {
        let forms = self.forms();
        for (_, details) in &mut self.added {
            details.form = details.form.filter(|form| forms.contains(form));
        }
    }

    fn forms(&self) -> Vec<CitationForm> {
        let format = self.format();
        outputs::outputs()
            .iter()
            .find(|output| Some(&output.id) == format.as_ref())
            .map(|output| output.forms.clone())
            .unwrap_or_default()
    }

    fn can_keep_order(&self) -> bool {
        let format = self.format();
        outputs::outputs()
            .iter()
            .find(|output| Some(&output.id) == format.as_ref())
            .is_some_and(|output| matches!(output.output, OutputSpec::Csl { .. }))
    }

    fn reads_as(&self) -> Option<String> {
        let found = self.found.as_ref()?;
        let language = self.language;
        let current = found.segments.last().filter(|segment| !segment.complete);
        let mut parts = Vec::new();
        if let Some(locator) = current.and_then(|segment| segment.locator.as_ref()) {
            let term = word(language, &catalogue::id("locator", locator.term), &[]);
            parts.push(word(
                language,
                "picker-native-read-locator",
                &[("term", &term), ("value", &locator.value)],
            ));
        }
        if let Some(prefix) = current.and_then(|segment| segment.prefix.as_ref()) {
            parts.push(word(language, "picker-native-read-prefix", &[("text", prefix)]));
        }
        let finished = found.segments.iter().filter(|segment| segment.complete).count();
        if finished > 0 {
            parts.extend(catalogue::count_in(language, "picker-native-read-more", finished));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn remove_added(&mut self, item: &ItemRef) -> bool {
        let Some(index) = self.added.iter().position(|(row, _)| row.id == *item) else {
            return false;
        };
        let (row, details) = self.added.remove(index);
        let name = row
            .first_author
            .as_ref()
            .or(row.title.as_ref())
            .cloned()
            .unwrap_or_else(|| word(self.language, "picker-native-untitled", &[]));
        let text = word(self.language, "undo-removed", &[("reference", &name)]);
        self.redo = None;
        self.undo = Some(PickerUndo::Removal {
            index,
            entry: Box::new((row, details)),
        });
        self.removal_notice = Some((Instant::now(), text));
        true
    }

    fn state(&mut self, engine: &Engine) -> PickerState {
        self.redraw(engine, None)
    }

    fn redraw(&mut self, engine: &Engine, selection: Option<(String, RowSelection)>) -> PickerState {
        self.revision += 1;
        let language = self.language;
        let (pending, citation_decided) = self.pending_decided();
        let mut entries: Vec<PickerEntry> = pending
            .into_iter()
            .map(|(row, details, added)| PickerEntry {
                note: details.locator.as_ref().map(|locator| {
                    let short = word(language, &catalogue::id("locator-short", locator.term), &[]);
                    format!("{short} {}", locator.value)
                }),
                row,
                details,
                added,
            })
            .collect();
        let ids = entries.iter().map(|entry| entry.row.id.clone()).collect::<Vec<_>>();
        if let Ok(groups) = engine.picker_groups(&ids) {
            for (entry, group) in entries.iter_mut().zip(groups) {
                entry.row.search_row = group;
            }
        }
        let contains_row = |reference: &str| {
            entries.iter().any(|entry| {
                entry
                    .row
                    .search_row
                    .as_ref()
                    .is_some_and(|row| row.reference == reference)
            })
        };
        self.source_choices.retain(|reference, _| contains_row(reference));
        self.forced_source = self.forced_source.take().filter(|reference| contains_row(reference));
        let format = self.format();
        let writing = self.opening.writing.as_ref();
        let output = writing
            .filter(|_| self.held.is_none())
            .map(|writing| writing.format.clone())
            .or_else(|| format.as_ref().map(|name| OutputSpec::Preset { name: name.clone() }));
        let bibliography = writing
            .and_then(|writing| writing.bibliography.as_ref())
            .filter(|_| !entries.is_empty() && !self.blocked())
            .filter(|_| {
                output
                    .as_ref()
                    .and_then(|output| outputs::resolve(output).ok())
                    .is_some_and(|output| crate::service::uses_citation_keys(&output))
            })
            .map(|path| ProjectRead::read(path, self.bibliography.as_ref()));
        let bibliography_changed = match (&self.bibliography, &bibliography) {
            (Some(previous), Some(current)) => !previous.same_answers(current),
            (None, None) => false,
            _ => true,
        };
        self.bibliography = bibliography;
        if bibliography_changed {
            self.source_choices.clear();
            self.rendered = None;
        }
        if let Some((reference, choice)) = selection.filter(|(reference, _)| contains_row(reference)) {
            if bibliography_changed {
                // A chooser confirmation is bound to the bibliography that was drawn.
                self.forced_source = Some(reference);
            } else {
                self.source_choices.insert(reference, choice);
                self.forced_source = None;
            }
            self.rendered = None;
        }
        let keep_order = self.keep_order && entries.len() > 1;
        let preview = match &output {
            Some(output) if !entries.is_empty() && !self.blocked() => {
                let unchanged = self
                    .rendered
                    .as_ref()
                    .is_some_and(|(drawn, id, order, _)| drawn == &entries && id == output && *order == keep_order);
                if !unchanged {
                    let result = preview(
                        engine,
                        &entries,
                        output.clone(),
                        keep_order,
                        language,
                        writing,
                        PickerChoices {
                            opening: self.choice_opening,
                            selected: &self.source_choices,
                            forced: self.forced_source.as_deref(),
                            bibliography: self.bibliography.as_ref(),
                        },
                    );
                    self.rendered = Some((entries.clone(), output.clone(), keep_order, result));
                }
                self.rendered.as_ref().map(|(_, _, _, result)| result.clone())
            }
            _ => {
                // Nothing can be delivered now, so neither can a ticket shown
                // before, even one Start Over or a delivery already let go of.
                self.rendered = None;
                engine.citations().invalidate(SessionId::PICKER);
                None
            }
        };
        let mut status: Vec<PickerStatus> = self.problem.iter().cloned().collect();
        if let Some(found) = &self.found {
            status.extend(found.status.iter().cloned());
        }
        let problem = preview
            .as_ref()
            .and_then(|preview| preview.problem.clone())
            .or_else(|| {
                status
                    .iter()
                    .find(|status| status.kind == PickerStatusKind::Citation)
                    .cloned()
            });
        let can_deliver = preview.as_ref().is_some_and(|preview| {
            preview.problem.is_none()
                && !preview.ticket.is_empty()
                && !preview.content_hash.is_empty()
                && !preview.text.is_empty()
        });
        let copy = self
            .presentation
            .copy
            .filter(|_| can_deliver)
            .map(|reason| notice::copy_notice(reason, language));
        let reload = status
            .iter()
            .find(|status| status.fix == Some(PickerFix::ReloadLibrary))
            .cloned()
            .map(notice::problem);
        let copy = if self.presentation.notice_surface == PickerNoticeSurface::CopyOnlyStatus {
            let library_warning = status
                .iter()
                .find(|status| status.cause == PickerProblemKind::LibraryWarnings);
            reload
                .clone()
                .or_else(|| library_warning.cloned().map(notice::problem))
                .or(copy)
        } else {
            copy
        };
        let offers = self
            .notice_offers
            .iter()
            .filter_map(|prompt| {
                let text = match prompt {
                    NoticePrompt::OpenAtLogin if self.notice_completed_deliveries >= 3 => {
                        word(language, "picker-native-login-offer", &[])
                    }
                    NoticePrompt::OpenAtLogin => return None,
                    NoticePrompt::RestartToUpdate => word(language, "picker-native-notice-restart", &[]),
                    NoticePrompt::ShorthandTip => return None,
                };
                Some((*prompt, notice::prompt(text, *prompt)))
            })
            .collect();
        let tip = (self.notice_tip && self.notice_generation != 0)
            .then(|| {
                let author = self.rows().find_map(|row| row.first_author.as_deref())?;
                let word_part = author.split_whitespace().next()?;
                let text = word(language, "picker-shorthand-hint", &[("word", word_part)]);
                Some((
                    NoticePrompt::ShorthandTip,
                    notice::prompt(text, NoticePrompt::ShorthandTip),
                ))
            })
            .flatten();
        let mut notice = self
            .notice_opening
            .choose(
                NoticeCandidates {
                    problem: problem.clone().map(notice::problem).or_else(|| {
                        let (at, text) = self.removal_notice.as_ref()?;
                        (at.elapsed() < Duration::from_secs(4)).then(|| notice::removal(text.clone()))
                    }),
                    copy,
                    resumed: self.resumed.clone().map(notice::resumed),
                    offers,
                    tip,
                },
                &self.query,
                &self.notice_memory,
            )
            .or(reload);
        if let Some(notice) = notice.as_mut() {
            notice.opening = self.notice_generation;
            notice::resolve_action_label(notice, language);
        }
        let screen = ScreenInput {
            language,
            library: self.opening.library.as_ref(),
            library_problem: self.opening.problem.as_ref().or(self.problem.as_ref()),
            library_problem_detail: self.opening.problem_detail.as_deref(),
            practice: self.practice,
            presentation: &self.presentation,
            paste_allowed: self.presentation.notice_surface == PickerNoticeSurface::Delivery
                && self.presentation.copy.is_none(),
            target_app: self.opening.target_app.as_deref(),
            query: &self.query,
            has_rows: self.rows().next().is_some(),
            highlight: self.highlight.as_ref(),
            entries: &entries,
            can_keep_order: self.can_keep_order(),
            can_undo: self.undo.is_some(),
            can_redo: self.redo.is_some(),
            resumed: self.resumed.is_some(),
            scope: self.scope.as_ref(),
            format: format.as_deref(),
            held: self.held.is_some(),
            can_deliver,
            choose_source: preview.as_ref().is_some_and(|preview| preview.alternative.is_some()),
            notice: notice.as_ref(),
            citation_problem: problem.as_ref(),
        }
        .screen();
        self.notice_prompt = notice.as_ref().and_then(|notice| notice.prompt);
        PickerState {
            revision: self.revision,
            query: self.query.clone(),
            screen,
            resumed: self.resumed.clone(),
            notice,
            sections: self
                .found
                .as_ref()
                .map(|found| found.sections.clone())
                .unwrap_or_default(),
            count_label: self.found.as_ref().and_then(|found| found.count_label.clone()),
            highlight: self.highlight.clone(),
            reads_as: self.reads_as(),
            citation: entries,
            citation_decided,
            keep_order,
            can_keep_order: self.can_keep_order(),
            can_undo: self.undo.is_some(),
            can_redo: self.redo.is_some(),
            format_scope: self.scope.clone(),
            format,
            format_held: self.held.is_some(),
            forms: self.forms(),
            preview,
            status,
        }
    }
}
