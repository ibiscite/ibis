//! The picker session: one per picker connection, owning everything a shell
//! would otherwise keep a copy of (decision 0066). A shell sends intents and
//! draws the state each reply carries; it keeps only windows, focus and keys.
use super::{
    DRAFT_KEPT_FOR, PickerFix, PickerFormatScope, PickerPreviewResult, PickerResume, PickerRow, PickerSearchResult,
    PickerSection, PickerStatus, PickerStatusKind, preview, search, word,
};
use crate::catalogue::{self, Language};
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime};

use super::actions::{PickerNoticeSurface, PickerPresentation, PickerScreen, ScreenInput};
use super::{PickerOpening, PickerProblemKind};

mod notice;
use notice::{NoticeCandidates, NoticeOpening};
pub use notice::{
    NoticeFeedback, NoticeMemory, NoticePrompt, PickerNotice, PickerNoticeAction, PickerNoticeCopyReason,
    PickerNoticeKind,
};

/// What the person may change about one reference in the citation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PickerDetails {
    pub locator: Option<Locator>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub form: Option<CitationForm>,
}

impl PickerDetails {
    fn tidy(mut self) -> Self {
        let keep = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
        self.locator = self.locator.filter(|locator| !locator.value.trim().is_empty());
        self.prefix = keep(self.prefix);
        self.suffix = keep(self.suffix);
        self
    }
}

/// One reference of the citation Return delivers.
#[derive(Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct PickerEntry {
    pub row: PickerRow,
    pub details: PickerDetails,
    /// Added with Tab or by hand, rather than only typed or highlighted.
    pub added: bool,
    /// The locator as the row shows it, such as "p. 417".
    pub note: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "intent", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PickerIntent {
    /// The search field changed.
    Type {
        query: String,
    },
    Highlight {
        item: ItemRef,
    },
    Move {
        step: i32,
    },
    /// Tab: what is typed and highlighted joins the citation, and the field clears.
    Add,
    /// Add a listed reference, or remove it if it is already in the citation.
    Toggle {
        item: ItemRef,
    },
    Remove {
        item: ItemRef,
    },
    /// Move a reference within the citation; the style then keeps this order.
    Reorder {
        item: ItemRef,
        step: i32,
    },
    Details {
        item: ItemRef,
        details: PickerDetails,
    },
    KeepOrder {
        on: bool,
    },
    /// Use a format for this citation only; `None` returns to the remembered one.
    UseFormat {
        id: Option<String>,
    },
    Undo,
    /// Escape with text: the field clears, the citation stays.
    ClearSearch,
    /// Notice offers and delivery history supplied by the shell.
    NoticeContext {
        offers: Vec<NoticePrompt>,
        tip: bool,
        /// Real deliveries observed by this shell. The engine decides when to offer.
        #[serde(default)]
        completed_deliveries: u64,
    },
    Presentation {
        presentation: PickerPresentation,
    },
    NoticeFeedback {
        opening: u64,
        prompt: NoticePrompt,
        feedback: NoticeFeedback,
    },
    /// The window hid without delivering. The warm session can resume it.
    Dismiss,
    /// Discard the whole citation and return to a fresh search.
    StartOver,
}

#[derive(Serialize, Deserialize, JsonSchema)]
pub struct PickerState {
    /// Rises with every reply, so a shell can drop one that arrives late.
    pub revision: u64,
    pub query: String,
    pub screen: PickerScreen,
    pub resumed: Option<String>,
    pub notice: Option<PickerNotice>,
    pub sections: Vec<PickerSection>,
    pub count_label: Option<String>,
    pub highlight: Option<ItemRef>,
    /// How the typed text was read, such as "Page 417 · “see” before".
    pub reads_as: Option<String>,
    /// The citation Return delivers, in order.
    pub citation: Vec<PickerEntry>,
    /// Return may deliver this citation before the person has seen it: it
    /// cites no highlighted row the engine only guessed (a closest or typo
    /// match, or one tied with the next) that the person did not choose.
    pub citation_decided: bool,
    pub keep_order: bool,
    pub can_keep_order: bool,
    pub can_undo: bool,
    pub format_scope: Option<PickerFormatScope>,
    /// The format the citation is rendered in, and whether it is used once.
    pub format: Option<String>,
    pub format_held: bool,
    /// The forms the chosen format offers.
    pub forms: Vec<CitationForm>,
    pub preview: Option<PickerPreviewResult>,
    pub status: Vec<PickerStatus>,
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
    rendered: Option<(Vec<PickerEntry>, String, bool, PickerPreviewResult)>,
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
        self.rendered = None;
    }

    /// After a delivery or Start Over, there is no citation left to resume.
    pub fn delivered(&mut self) {
        self.added.clear();
        self.undo = None;
        self.rendered = None;
        self.query.clear();
        self.highlight = None;
        self.chosen = None;
        self.keep_order = false;
        self.held = None;
        self.dismissed_at = None;
        self.resumed = None;
        self.removal_notice = None;
    }

    /// A delivery spent its ticket but its write failed: the next state renders a new one.
    pub fn forget_preview(&mut self) {
        self.rendered = None;
    }

    pub fn scope(&self) -> Option<&PickerFormatScope> {
        self.scope.as_ref()
    }

    /// A remembered format changed: the one used once gives way to it.
    pub fn set_scope(&mut self, engine: &Engine, scope: PickerFormatScope) -> PickerState {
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
                    self.highlight = None;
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
                let details = details.tidy();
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
                self.held = id;
                self.retain_supported_forms();
            }
            Undo => {
                self.removal_notice = None;
                if let Some(undo) = self.undo.take() {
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
            ClearSearch => {
                self.query.clear();
                self.search(engine)?;
            }
            Dismiss => self.dismiss_at(SystemTime::now()),
            StartOver => {
                self.delivered();
                self.search(engine)?;
            }
        }
        Ok(self.state(engine))
    }

    /// Search again and redraw, as after opening or a changed scope.
    pub fn refresh(&mut self, engine: &Engine) -> PickerState {
        if self.search(engine).is_err() {
            self.found = None;
            self.highlight = None;
            self.problem = Some(PickerStatus::problem(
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
            self.highlight = None;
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
        self.undo = Some(PickerUndo::Selection {
            added: self.added.clone(),
            keep_order: self.keep_order,
        });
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
        let undo = word(self.language, "picker-undo", &[]);
        self.undo = Some(PickerUndo::Removal {
            index,
            entry: Box::new((row, details)),
        });
        self.removal_notice = Some((Instant::now(), format!("{text} · {undo} ⌘Z")));
        true
    }

    fn state(&mut self, engine: &Engine) -> PickerState {
        self.revision += 1;
        let language = self.language;
        let (pending, citation_decided) = self.pending_decided();
        let entries: Vec<PickerEntry> = pending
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
        let format = self.format();
        let bibliography = self.scope.as_ref().is_some_and(|scope| scope.requires_bibliography);
        let keep_order = self.keep_order && entries.len() > 1;
        let preview = match &format {
            Some(format) if !entries.is_empty() && !bibliography && !self.blocked() => {
                let unchanged = self
                    .rendered
                    .as_ref()
                    .is_some_and(|(drawn, id, order, _)| drawn == &entries && id == format && *order == keep_order);
                if !unchanged {
                    let result = preview(engine, &entries, format, keep_order, language);
                    self.rendered = Some((entries.clone(), format.clone(), keep_order, result));
                }
                self.rendered.as_ref().map(|(_, _, _, result)| result.clone())
            }
            _ => {
                self.rendered = None;
                None
            }
        };
        let mut status: Vec<PickerStatus> = self.problem.iter().cloned().collect();
        if let Some(found) = &self.found {
            status.extend(found.status.iter().cloned());
        }
        let problem = self
            .scope
            .as_ref()
            .filter(|scope| scope.requires_bibliography)
            .and_then(|scope| {
                scope.project.as_ref().map(|project| {
                    PickerStatus::problem(
                        language,
                        PickerProblemKind::ProjectBibliographyRequired,
                        "picker-native-format-project-blocked",
                        Some(("name", project)),
                        None,
                        None,
                    )
                })
            })
            .or_else(|| preview.as_ref().and_then(|preview| preview.problem.clone()))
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
            .map(|reason| reason.notice(language));
        let reload = status
            .iter()
            .find(|status| status.fix == Some(PickerFix::ReloadLibrary))
            .cloned()
            .map(PickerNotice::problem);
        let copy = if self.presentation.notice_surface == PickerNoticeSurface::CopyOnlyStatus {
            let library_warning = status
                .iter()
                .find(|status| status.cause == PickerProblemKind::LibraryWarnings);
            reload
                .clone()
                .or_else(|| library_warning.cloned().map(PickerNotice::problem))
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
                Some((*prompt, PickerNotice::prompt(text, *prompt)))
            })
            .collect();
        let tip = (self.notice_tip && self.notice_generation != 0)
            .then(|| {
                let author = self.rows().find_map(|row| row.first_author.as_deref())?;
                let word_part = author.split_whitespace().next()?;
                let text = word(language, "picker-shorthand-hint", &[("word", word_part)]);
                Some((
                    NoticePrompt::ShorthandTip,
                    PickerNotice::prompt(text, NoticePrompt::ShorthandTip),
                ))
            })
            .flatten();
        let mut notice = self
            .notice_opening
            .choose(
                NoticeCandidates {
                    problem: problem.clone().map(PickerNotice::problem).or_else(|| {
                        let (at, text) = self.removal_notice.as_ref()?;
                        (at.elapsed() < Duration::from_secs(4)).then(|| PickerNotice::removal(text.clone()))
                    }),
                    copy,
                    resumed: self.resumed.clone().map(PickerNotice::resumed),
                    offers,
                    tip,
                },
                &self.query,
                &self.notice_memory,
            )
            .or(reload);
        if let Some(notice) = notice.as_mut() {
            notice.opening = self.notice_generation;
            notice.resolve_action_label(language);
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
            resumed: self.resumed.is_some(),
            scope: self.scope.as_ref(),
            format: format.as_deref(),
            held: self.held.is_some(),
            can_deliver,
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
            format_scope: self.scope.clone(),
            format,
            format_held: self.held.is_some(),
            forms: self.forms(),
            preview,
            status,
        }
    }
}
