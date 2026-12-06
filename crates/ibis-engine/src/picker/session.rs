//! The picker session: one per picker connection, owning everything a shell
//! would otherwise keep a copy of (decision 0066). A shell sends intents and
//! draws the state each reply carries; it keeps only windows, focus and keys.
use super::{DRAFT_KEPT_FOR, PickerResume, PickerSearchResult, preview, problem_status, search, word};
use crate::catalogue;
use crate::citations::SessionId;
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::picker::*;
use ibis_core::contract::*;
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime};

use super::actions::ScreenInput;
use super::{PickerChoices, PickerOpening};

mod highlight;
mod notice;
mod online;
mod palette;
mod peek;
mod why_format;
use highlight::{HighlightCard, HighlightRead};
use ibis_core::search::query::palette_input;
pub use notice::NoticeMemory;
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
        restore_format: Option<Option<String>>,
    },
    Removal {
        index: usize,
        entry: Box<(PickerRow, PickerDetails)>,
    },
    RemoveAgain(ItemRef),
}

#[derive(Default)]
pub struct PickerSession {
    language: Language,
    opening: PickerOpening,
    /// An editor opening never replaces the ordinary draft, even after delivery.
    opened_for_editor: bool,
    practice: bool,
    presentation: PickerPresentation,
    recent: Vec<ItemRef>,
    scope: Option<PickerFormatScope>,
    held: Option<String>,
    query: String,
    last_search: String,
    palette_source_query: String,
    palette_rows: Vec<ItemRef>,
    palette_highlight: Option<ItemRef>,
    palette_commands: HashMap<ItemRef, PickerPaletteEffect>,
    palette_feedback: Option<String>,
    found: Option<PickerSearchResult>,
    highlight: Option<ItemRef>,
    highlight_read: Option<HighlightRead>,
    highlight_card: Option<HighlightCard>,
    /// The row the person highlighted, until a search moves the highlight.
    chosen: Option<ItemRef>,
    added: Vec<(PickerRow, PickerDetails)>,
    keep_order: bool,
    undo: Option<PickerUndo>,
    redo: Option<PickerUndo>,
    rendered: Option<(Vec<PickerEntry>, String, bool, PickerPreviewResult)>,
    format_previews: HashMap<String, Option<String>>,
    peeks: peek::Peeks,
    problem: Option<PickerStatus>,
    screen_problem: Option<PickerStatus>,
    revision: u64,
    dismissed_at: Option<SystemTime>,
    resumed: Option<String>,
    notice_opening: NoticeOpening,
    notice_memory: NoticeMemory,
    notice_offers: Vec<NoticePrompt>,
    notice_tip: Option<(NoticePrompt, String)>,
    remark: Option<(Instant, String)>,
    notice_completed_deliveries: u64,
    notice_generation: u64,
    notice_prompt: Option<NoticePrompt>,
    removal_notice: Option<(Instant, String)>,
    choices: PickerChoices,
    online: online::Online,
}

impl PickerSession {
    pub(super) fn open_practice(engine: &Engine, language: Language, choices: PickerChoices) -> (Self, PickerState) {
        // Practice has no format scope, so the normal preview cannot publish a ticket.
        let mut session = Self {
            language,
            practice: true,
            choices,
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
        mut opening: PickerOpening,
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
        let choices = std::mem::take(&mut self.choices);
        let notice_opening = std::mem::take(&mut self.notice_opening);
        let notice_generation = self.notice_generation;
        let ready = opening.ready();
        let last_search = std::mem::take(&mut self.last_search);
        *self = Self {
            language,
            opened_for_editor: opening.editor_form.is_some(),
            presentation: std::mem::take(&mut opening.presentation),
            opening,
            recent,
            scope: Some(scope),
            query,
            last_search,
            highlight,
            chosen,
            resumed,
            notice_opening,
            notice_memory,
            notice_generation,
            revision,
            choices,
            ..Self::default()
        };
        if ready {
            self.restore_citation(engine, citation);
        }
        self.refresh(engine)
    }

    /// What settings choose for this picker. Rows already found take other
    /// details at once; the preview and its ticket stay as they are.
    pub fn set_choices(&mut self, engine: &Engine, choices: PickerChoices) {
        let rows_changed =
            self.choices.details != choices.details || self.choices.commands_in_search != choices.commands_in_search;
        if self.choices.citation_locale != choices.citation_locale {
            self.forget_preview();
            engine.citations().invalidate(SessionId::PICKER);
            self.format_previews.clear();
            self.peeks = peek::Peeks::default();
        }
        if !choices.remember_search {
            self.last_search.clear();
        }
        self.choices = choices;
        if rows_changed && self.found.is_some() {
            // A failed search keeps the old rows until the next one.
            let _ = self.search(engine);
        }
    }

    pub(super) fn delivery_refusal(&self) -> Option<ibis_core::destination::CopyReason> {
        use ibis_core::destination::CopyReason;
        let policy = self.opening.paste_refusal;
        let native = self.presentation.copy;
        match (policy, native) {
            (Some(CopyReason::PasteOff | CopyReason::UnsupportedSystem), _) => policy,
            (_, Some(CopyReason::ElevatedApp | CopyReason::SecureField | CopyReason::SecureInput)) => native,
            _ => policy.or(native),
        }
    }

    pub(super) fn paste_ready(&self) -> bool {
        self.presentation.paste_ready
    }

    pub(super) fn captured_name(&self) -> Option<&str> {
        self.presentation.target_name.as_deref()
    }

    pub(super) fn delivery_target(&self) -> Option<String> {
        super::delivery::target_label(
            self.language,
            crate::SYSTEM,
            self.opening.target_app.as_ref(),
            self.captured_name(),
        )
    }

    fn palette_input(&self) -> Option<&str> {
        self.choices
            .commands_in_search
            .then(|| palette_input(&self.query))
            .flatten()
    }

    pub(super) fn last_search(&self) -> Option<&str> {
        (!self.last_search.trim().is_empty()).then_some(&self.last_search)
    }

    pub(super) fn choices(&self) -> &PickerChoices {
        &self.choices
    }

    /// What this opening remembers of answered notices.
    pub fn notice_memory(&self) -> &NoticeMemory {
        &self.notice_memory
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
        self.notice_tip = None;
    }

    /// Confirm a shell effect against the prompt in this opening.
    pub fn accepts_notice_feedback(&self, opening: u64, prompt: NoticePrompt, feedback: NoticeFeedback) -> bool {
        self.notice_generation != 0
            && self.notice_generation == opening
            && if matches!(feedback, NoticeFeedback::Shown) {
                self.notice_opening.accepts_shown(prompt)
            } else {
                self.notice_prompt == Some(prompt)
            }
    }

    pub(super) fn set_remark(&mut self, text: String) {
        self.remark = Some((Instant::now(), text));
    }

    pub(super) fn has_remark(&self) -> bool {
        self.remark.is_some()
    }

    fn teach(&mut self, action: Option<PickerActionId>) {
        use NoticePrompt::*;
        if !self.opening.ready() || !self.notice_opening.can_teach(&self.notice_memory) {
            return;
        }
        if let Some(action) = action {
            let Some(prompt) = notice::shortcut_tip(action) else {
                return;
            };
            if self.notice_memory.retired.contains(&prompt) {
                return;
            }
            let key = self
                .choices
                .keys
                .get(&action)
                .and_then(|keys| keys.first().map(String::as_str))
                .or_else(|| crate::keys::defaults(action, crate::SYSTEM).first().copied());
            let id = match prompt {
                PageTip => "picker-tip-page",
                AddTip => "picker-tip-add",
                ActionsTip => "picker-tip-actions",
                _ => unreachable!(),
            };
            if let Some(key) = key.and_then(crate::keys::Binding::parse) {
                let label = key.label(crate::SYSTEM);
                self.notice_tip = Some((prompt, word(self.language, id, &[("key", &label)])));
            }
        } else if self.query.trim().is_empty() {
            for (prompt, id) in [
                (AuthorTip, "picker-tip-author"),
                (YearTip, "picker-tip-year"),
                (CommandsTip, "picker-tip-commands"),
                (ShorthandTip, "picker-shorthand-hint"),
            ] {
                if self.notice_memory.retired.contains(&prompt) {
                    continue;
                }
                let example = self
                    .rows()
                    .find_map(|row| row.first_author.as_deref())
                    .and_then(|name| name.split_whitespace().next());
                if prompt != ShorthandTip || example.is_some() {
                    self.notice_tip = Some((prompt, word(self.language, id, &[("word", example.unwrap_or(""))])));
                    break;
                }
            }
        }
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
        self.clear_zotero_highlight();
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
        self.held = held.filter(|id| outputs::find(id).is_some_and(|output| !output.zotero_items));
        self.added = added;
        self.retain_supported_forms();
        self.keep_order = keep_order;
        self.undo = None;
        self.redo = None;
        self.rendered = None;
    }

    /// After a delivery or Start Over, there is no citation left to resume.
    pub fn delivered(&mut self) {
        self.revision += 1;
        self.format_previews.clear();
        self.peeks = peek::Peeks::default();
        self.clear_zotero_highlight();
        self.added.clear();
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

    fn clear_selection(&mut self) {
        self.highlight = None;
        self.chosen = None;
    }

    pub(super) fn read_zotero_highlight(&mut self, engine: &Engine, format: Option<String>) -> bool {
        if self.query.is_empty() {
            self.highlight_read = HighlightRead::start(engine, format, self.language, self.choices.details);
        }
        self.highlight_read.is_some()
    }

    pub(super) fn clear_zotero_highlight(&mut self) {
        self.highlight_read = None;
        self.highlight_card = None;
    }

    /// A delivery spent its ticket but its write failed: the next state renders a new one.
    pub fn forget_preview(&mut self) {
        self.rendered = None;
    }

    pub fn scope(&self) -> Option<&PickerFormatScope> {
        self.scope.as_ref()
    }

    pub(super) fn is_editor(&self) -> bool {
        self.opening.editor_form.is_some()
    }

    pub(super) fn keeps_draft(&self) -> bool {
        !self.opened_for_editor
    }

    pub(super) fn answers_editor(&self, request: &super::editors::Request) -> bool {
        self.opening.editor_form == Some(request.form)
            && self.held.is_none()
            && self.scope.as_ref().and_then(|scope| scope.format.as_deref()) == Some(request.format.id.as_str())
    }

    pub(super) fn end_editor(&mut self, scope: PickerFormatScope) {
        self.opening.editor_form = None;
        self.scope = Some(scope);
        self.delivered();
    }

    /// A remembered format changed: the one used once gives way to it. The
    /// change withdraws the shown ticket, so the citation is drawn again even
    /// when it reads the same.
    pub fn set_scope(&mut self, engine: &Engine, scope: PickerFormatScope) -> PickerState {
        self.scope = Some(scope);
        self.held = None;
        self.rendered = None;
        self.redo = None;
        self.retain_supported_forms();
        self.refresh(engine)
    }

    pub(super) fn screen_text(&mut self, lines: &[String]) -> Result<Option<PickerIntent>, EngineError> {
        if !self.opening.ready() || self.practice {
            return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen));
        }
        if let Some(query) = super::screen_text::query(lines) {
            return Ok(Some(PickerIntent::Type { query }));
        }
        self.screen_problem = Some(problem_status(
            self.language,
            PickerProblemKind::NoScreenText,
            "picker-native-snip-no-text",
            None,
            None,
            None,
        ));
        Ok(None)
    }

    pub fn act(&mut self, engine: &Engine, intent: PickerIntent) -> Result<PickerState, EngineError> {
        use PickerIntent::*;
        for prompt in notice::learned(&intent) {
            self.notice_memory.retire(prompt);
            if self.notice_tip.as_ref().is_some_and(|(shown, _)| *shown == prompt) {
                self.notice_tip = None;
            }
        }
        match intent {
            NoticeContext {
                offers,
                completed_deliveries,
            } => {
                self.notice_memory.offered(&offers);
                self.notice_offers = offers;
                self.notice_completed_deliveries = completed_deliveries;
            }
            InputUsed { action, mouse: true } => self.teach(action),
            InputUsed { .. } => {}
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
                if matches!(feedback, ibis_core::contract::picker::NoticeFeedback::Shown) {
                    self.notice_opening.shown(prompt);
                } else if notice::is_tip(prompt) {
                    self.notice_tip = None;
                }
            }
            Online { command } => self.run_online(engine, command)?,
            DismissOnlineResult => self.online.dismiss(),
            ScreenText { lines } => {
                if let Some(typed) = self.screen_text(&lines)? {
                    return self.act(engine, typed);
                }
            }
            Type { query } => {
                if !accepts_query(&query) {
                    return Err(ErrorCode::BadInput.into());
                }
                self.clear_zotero_highlight();
                self.palette_feedback = None;
                self.notice_tip = None;
                self.remark = None;
                let previous = std::mem::replace(&mut self.query, query);
                if self.palette_input().is_none() {
                    self.online.dismiss();
                    if self.choices.remember_search && self.opening.ready() && !self.is_editor() {
                        self.last_search.clone_from(&self.query);
                    }
                } else if palette_input(&previous).is_none() {
                    self.palette_source_query = previous;
                }
                self.search(engine)?;
                if self
                    .found
                    .as_ref()
                    .is_some_and(|found| found.segments.iter().any(|segment| segment.locator.is_some()))
                {
                    self.notice_memory.retire(NoticePrompt::ShorthandTip);
                }
            }
            Highlight { item } => {
                if self.palette_input().is_some() {
                    if self.palette_rows.contains(&item) {
                        self.palette_highlight = Some(item);
                    }
                } else if self.rows().any(|row| row.id == item) {
                    self.highlight = Some(item.clone());
                    self.chosen = Some(item);
                }
            }
            Move { step } => {
                if self.palette_input().is_some() {
                    self.palette_highlight = moved(&self.palette_rows, self.palette_highlight.as_ref(), step);
                } else {
                    let rows: Vec<_> = self.rows().map(|row| row.id.clone()).collect();
                    if let Some(item) = moved(&rows, self.highlight.as_ref(), step) {
                        self.highlight = Some(item.clone());
                        self.chosen = Some(item);
                    }
                }
            }
            Add if self.palette_input().is_none() => self.add_pending(engine, true)?,
            Add => {}
            RunPalette { item } if self.palette_input().is_some() => {
                return self.run_palette(engine, item.as_ref());
            }
            RunPalette { .. } => {}
            CiteHighlight => {
                if let Some(card) = &self.highlight_card {
                    let row = card.row.clone();
                    let details = PickerDetails {
                        locator: Some(card.locator.clone()),
                        ..PickerDetails::default()
                    };
                    let held = card.format.clone().map(|format| self.held.replace(format));
                    self.save_selection_undo(held);
                    self.added = vec![(row, details)];
                    self.keep_order = false;
                }
            }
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
                    if next != index as i64 && (0..self.added.len() as i64).contains(&next) {
                        self.save_undo();
                        self.added.swap(index, next as usize);
                        self.keep_order = true;
                    }
                }
            }
            Details { item, details } => {
                let mut details = tidy(details);
                if self.is_editor() {
                    details.form = None;
                }
                if let Some((_, current)) = self.added.iter_mut().find(|(row, _)| row.id == item) {
                    if *current != details {
                        self.redo = None;
                    }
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
                if self.is_editor() {
                    return Err(ErrorCode::Usage.into());
                }
                let known = id
                    .as_ref()
                    .is_none_or(|id| outputs::find(id).is_some_and(|output| !output.zotero_items));
                if !known {
                    return Err(ErrorCode::BadInput.into());
                }
                if self.held != id {
                    self.held = id;
                    self.redo = None;
                    self.retain_supported_forms();
                }
            }
            Undo => {
                self.removal_notice = None;
                if let Some(undo) = self.undo.take() {
                    self.redo = self.apply_edit(undo);
                }
            }
            Redo => {
                if let Some(redo) = self.redo.take() {
                    self.undo = self.apply_edit(redo);
                }
            }
            ClearSearch => {
                self.query.clear();
                self.last_search.clear();
                self.palette_feedback = None;
                self.online.dismiss();
                self.search(engine)?;
            }
            Dismiss => self.dismiss_at(SystemTime::now()),
            StartOver => {
                self.delivered();
                self.last_search.clear();
                self.palette_feedback = None;
                self.online.dismiss();
                self.search(engine)?;
            }
        }
        Ok(self.state(engine))
    }

    /// Search again and redraw, as after opening or a changed scope.
    pub fn refresh(&mut self, engine: &Engine) -> PickerState {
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
        self.screen_problem = None;
        if self.palette_input().is_some() {
            return Ok(());
        }
        self.palette_rows.clear();
        self.palette_source_query.clear();
        self.palette_highlight = None;
        self.palette_commands.clear();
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
            self.choices.details,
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
        self.save_selection_undo(None);
    }

    fn save_selection_undo(&mut self, restore_format: Option<Option<String>>) {
        self.removal_notice = None;
        self.redo = None;
        self.undo = Some(PickerUndo::Selection {
            added: self.added.clone(),
            keep_order: self.keep_order,
            restore_format,
        });
    }

    fn apply_edit(&mut self, edit: PickerUndo) -> Option<PickerUndo> {
        let inverse = match edit {
            PickerUndo::Selection {
                added,
                keep_order,
                restore_format,
            } => PickerUndo::Selection {
                added: std::mem::replace(&mut self.added, added),
                keep_order: std::mem::replace(&mut self.keep_order, keep_order),
                restore_format: restore_format.map(|held| std::mem::replace(&mut self.held, held)),
            },
            PickerUndo::Removal { index, entry } => {
                let id = entry.0.id.clone();
                self.added.insert(index, *entry);
                PickerUndo::RemoveAgain(id)
            }
            PickerUndo::RemoveAgain(id) => self.take_added(&id)?,
        };
        self.retain_supported_forms();
        Some(inverse)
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
        if self.shares_references() {
            return;
        }
        let forms = self.forms();
        for (_, details) in &mut self.added {
            details.form = details.form.filter(|form| forms.contains(form));
        }
    }

    pub(super) fn shares_references(&self) -> bool {
        self.format()
            .as_deref()
            .and_then(outputs::find)
            .is_some_and(|output| output.exports_records)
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
        let mut parts: Vec<_> = found.hint.iter().cloned().collect();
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
        let Some(edit) = self.take_added(item) else {
            return false;
        };
        self.redo = None;
        self.undo = Some(edit);
        true
    }

    fn take_added(&mut self, item: &ItemRef) -> Option<PickerUndo> {
        let index = self.added.iter().position(|(row, _)| row.id == *item)?;
        let (row, details) = self.added.remove(index);
        let name = row.first_author.clone().unwrap_or_else(|| row.title.clone());
        let text = word(self.language, "undo-removed", &[("reference", &name)]);
        self.removal_notice = Some((Instant::now(), text));
        Some(PickerUndo::Removal {
            index,
            entry: Box::new((row, details)),
        })
    }

    /// Alternate text for the currently shown state. One bounded cache per
    /// revision covers pointer and keyboard visits without issuing tickets.
    pub fn format_preview(
        &mut self,
        engine: &Engine,
        request: PickerFormatPreviewRequest,
    ) -> Result<PickerFormatPreviewResult, EngineError> {
        const CACHE_SIZE: usize = 48;
        const MAX_CHARS: usize = 512;
        let PickerFormatPreviewRequest { id, revision } = request;
        let output = outputs::find(&id)
            .filter(|output| !output.zotero_items)
            .ok_or(ErrorCode::BadInput)?;
        if self.revision != revision
            || !self.opening.ready()
            || self.is_editor()
            || self.scope.as_ref().is_some_and(|scope| scope.requires_bibliography)
            || self.blocked()
        {
            return Ok(PickerFormatPreviewResult { text: None });
        }
        if let Some(text) = self.format_previews.get(&id) {
            return Ok(PickerFormatPreviewResult { text: text.clone() });
        }
        let entries = self.pending();
        let text = if entries.is_empty() {
            None
        } else if let Some((_, _, _, preview)) = self.rendered.as_ref().filter(|(_, format, _, _)| format == &id) {
            preview.problem.is_none().then(|| preview.text.clone())
        } else {
            let mut draft = super::citation_draft(
                entries.iter().map(|(row, details, _)| (row, details)),
                &id,
                self.keep_order && entries.len() > 1,
            );
            draft.output_locale.clone_from(&self.choices.citation_locale);
            for item in &mut draft.items {
                item.form = item.form.filter(|form| output.forms.contains(form));
            }
            let result = crate::citations::draft_request(draft)
                .ok()
                .and_then(|request| engine.cite(&request, &Cancellation::default()).ok());
            result
                .filter(|result| result.copy_content(entries.len()).is_some())
                .map(|result| result.text)
        };
        let text = text.map(|mut text| {
            if let Some((end, _)) = text
                .char_indices()
                .nth(MAX_CHARS - 1)
                .filter(|(end, c)| end + c.len_utf8() < text.len())
            {
                text.truncate(end);
                text.push('…');
            }
            text
        });
        if self.format_previews.len() >= CACHE_SIZE {
            self.format_previews.clear();
        }
        self.format_previews.insert(id, text.clone());
        Ok(PickerFormatPreviewResult { text })
    }

    pub(super) fn state(&mut self, engine: &Engine) -> PickerState {
        if let Some(card) = self.highlight_read.as_ref().and_then(HighlightRead::poll) {
            self.highlight_read = None;
            self.highlight_card = card;
        }
        self.revision += 1;
        self.format_previews.clear();
        self.peeks = peek::Peeks::default();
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
                    let mut draft = super::citation_draft(
                        entries.iter().map(|entry| (&entry.row, &entry.details)),
                        format,
                        keep_order,
                    );
                    if let Some(form) = self.opening.editor_form {
                        draft.form = form;
                    }
                    draft.output_locale.clone_from(&self.choices.citation_locale);
                    let result = preview(engine, &entries, draft, language);
                    self.rendered = Some((entries.clone(), format.clone(), keep_order, result));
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
        let problem = self
            .scope
            .as_ref()
            .filter(|scope| scope.requires_bibliography)
            .and_then(|scope| {
                scope.project.as_ref().map(|project| {
                    problem_status(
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
        status.extend(self.screen_problem.iter().cloned());
        let can_deliver = preview.as_ref().is_some_and(|preview| {
            preview.problem.is_none()
                && !preview.ticket.is_empty()
                && !preview.content_hash.is_empty()
                && !preview.text.is_empty()
        });
        let input = self
            .choices
            .commands_in_search
            .then(|| palette_input(&self.query))
            .flatten();
        let shares = self.shares_references();
        let delivery_plan = if self.is_editor() {
            super::delivery::editor_plan(language)
        } else {
            super::delivery::plan(
                language,
                crate::SYSTEM,
                self.delivery_target(),
                if shares { None } else { self.delivery_refusal() },
                !can_deliver || !self.paste_ready(),
                shares,
            )
        };
        let copy = if can_deliver && input.is_none() {
            delivery_plan.recovery.as_ref().map(|text| {
                notice::copy_notice(
                    text.clone(),
                    super::delivery::permission_fix(crate::SYSTEM, delivery_plan.reason),
                )
            })
        } else {
            None
        };
        let reload = status
            .iter()
            .find(|status| status.fix == Some(PickerFix::ReloadLibrary))
            .cloned()
            .map(notice::problem);
        let copy = if self.presentation.notice_surface == PickerNoticeSurface::CopyOnlyStatus
            && delivery_plan.action == DeliveryAction::Copy
        {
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
                    _ => return None,
                };
                Some((*prompt, notice::prompt(text, *prompt)))
            })
            .collect();
        let tip = self
            .notice_tip
            .as_ref()
            .map(|(prompt, text)| (*prompt, notice::prompt(text.clone(), *prompt)));
        let notice = {
            self.notice_opening
                .choose(
                    NoticeCandidates {
                        problem: problem.clone().map(notice::problem).or_else(|| {
                            let (at, text) = self.removal_notice.as_ref()?;
                            (at.elapsed() < Duration::from_secs(4)).then(|| notice::removal(text.clone()))
                        }),
                        copy,
                        resumed: self.resumed.clone().map(notice::resumed),
                        remark: self.remark.as_ref().and_then(|(at, text)| {
                            (at.elapsed() < Duration::from_secs(8)).then(|| notice::remark(text.clone()))
                        }),
                        offers,
                        tip,
                    },
                    &self.query,
                    &self.notice_memory,
                )
                .or(reload)
        };
        let mut notice = self
            .screen_problem
            .clone()
            .map(notice::problem)
            .or_else(|| self.online.notice())
            .or(notice);
        if let Some(notice) = notice.as_mut() {
            notice.opening = self.notice_generation;
            notice::resolve_action_label(notice, language);
        }
        let links = input
            .map(|input| {
                let page = palette::page_input(input).1.or_else(|| {
                    entries
                        .last()?
                        .details
                        .locator
                        .as_ref()
                        .filter(|locator| locator.term == LocatorTerm::Page)?
                        .value
                        .parse()
                        .ok()
                });
                palette::Links::for_reference(engine, self.highlight.as_ref(), page)
            })
            .unwrap_or_default();
        let screen = ScreenInput {
            language,
            library: self.opening.library.as_ref(),
            library_problem: self.opening.problem.as_ref().or(self.problem.as_ref()),
            library_problem_detail: self.opening.problem_detail.as_deref(),
            practice: self.practice,
            presentation: &self.presentation,
            delivery_plan,
            target_app: self.opening.target_app.as_ref().map(|app| app.id.as_str()),
            query: &self.query,
            has_rows: input.is_some() || self.rows().next().is_some(),
            palette: input.is_some(),
            open_reference: links.open.is_some(),
            open_at_page: links.page.is_some(),
            reveal_in_zotero: links.zotero.is_some(),
            library_empty: engine.snapshot().is_ok_and(|snapshot| {
                !snapshot
                    .objects()
                    .iter()
                    .any(|object| matches!(object.object, ibis_core::contract::LibraryObject::Record(_)))
            }),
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
            notice: notice.as_ref(),
            citation_problem: problem.as_ref(),
            keys: &self.choices.keys,
            online: &self.offered_online(engine),
            text_size: self.choices.text_size,
        }
        .screen();
        self.notice_prompt = notice.as_ref().and_then(|notice| notice.prompt);
        let mut sections = self
            .found
            .as_ref()
            .map(|found| found.sections.clone())
            .unwrap_or_default();
        let mut reads_as = self.palette_feedback.clone().or_else(|| self.reads_as());
        let mut count_label = self.found.as_ref().and_then(|found| found.count_label.clone());
        let mut highlight = self.highlight.clone();
        let palette = input.map(|input| {
            let actions = palette::actions(&screen, input, language);
            let rows: Vec<_> = actions.iter().map(|action| palette::row(action)).collect();
            self.palette_rows = rows.iter().map(|row| row.id.clone()).collect();
            self.palette_commands = rows
                .iter()
                .zip(&actions)
                .filter(|(_, action)| action.enabled)
                .map(|(row, action)| {
                    (
                        row.id.clone(),
                        PickerPaletteEffect {
                            action: action.id,
                            uri: links.for_action(action.id),
                        },
                    )
                })
                .collect();
            let selected = self
                .palette_highlight
                .as_ref()
                .and_then(|id| rows.iter().position(|row| &row.id == id))
                .unwrap_or(0);
            highlight = self.palette_rows.get(selected).cloned();
            self.palette_highlight = highlight.clone();
            let action = highlight
                .as_ref()
                .and_then(|id| self.palette_commands.get(id))
                .map(|effect| effect.action);
            reads_as = if rows.is_empty() {
                Some(word(language, "palette-no-actions", &[]))
            } else {
                actions
                    .get(selected)
                    .and_then(|action| action.refusal.as_ref())
                    .map(|refusal| refusal.text.clone())
            };
            sections = vec![PickerSection {
                kind: PickerSectionKind::Best,
                rows,
            }];
            count_label = None;
            PickerPalette { action }
        });
        PickerState {
            revision: self.revision,
            query: self.query.clone(),
            screen,
            resumed: self.resumed.clone(),
            notice,
            sections,
            count_label,
            highlight,
            zotero_highlight: self.highlight_card.as_ref().map(|card| card.shown.clone()),
            zotero_highlight_pending: self.highlight_read.is_some(),
            reads_as,
            palette,
            palette_effect: None,
            citation: entries,
            citation_decided,
            keep_order,
            can_keep_order: self.can_keep_order(),
            can_undo: self.undo.is_some(),
            can_redo: self.redo.is_some(),
            format_scope: self.scope.clone(),
            format,
            format_held: self.held.is_some(),
            forms: if self.is_editor() { Vec::new() } else { self.forms() },
            format_choices: None,
            preview,
            status,
        }
    }
}

fn moved(rows: &[ItemRef], highlight: Option<&ItemRef>, step: i32) -> Option<ItemRef> {
    let current = highlight
        .and_then(|id| rows.iter().position(|row| row == id))
        .unwrap_or(0) as i64;
    let last = rows.len().checked_sub(1)? as i64;
    rows.get((current + i64::from(step)).clamp(0, last) as usize).cloned()
}

pub(super) const QUERY_LIMIT: usize = 64 * 1024;

/// Whether a typed query is short enough to search.
pub(crate) fn accepts_query(query: &str) -> bool {
    query.len() <= QUERY_LIMIT
}
