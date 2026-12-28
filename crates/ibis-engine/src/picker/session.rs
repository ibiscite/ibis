//! The picker session: one per picker connection, owning everything a shell
//! would otherwise keep a copy of. A shell sends intents and
//! draws the state each reply carries; it keeps only windows, focus and keys.
use super::{
    DRAFT_KEPT_FOR, PickerDraft, PickerResume, PickerSearchResult, PickerSegment, preview, problem_status, search,
};
use crate::catalogue;
use crate::citations::SessionId;
use crate::settings::LibraryUndo;
use crate::{Cancellation, Engine, outputs};
use ibis_core::contract::picker::*;
use ibis_core::contract::preview::PreviewNext;
use ibis_core::contract::*;
use ibis_core::destination::CopyReason;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, mpsc};
use std::time::{Instant, SystemTime};

use super::actions::ScreenInput;
use super::draft::{Missing, Origin, RepeatOf};
use super::{Bibliography, PickerChoices, PickerOpening, RenderedPreview, WriterBinding};

pub(super) mod again;
mod drag;
mod enter;
mod notice;
mod online;
pub(crate) mod palette;
pub(crate) mod peek;
mod row_menu;
mod suggestion;
pub(super) mod surface;
mod why_format;
use ibis_core::search::query::{filter_tokens, without_filters};
use notice::{NoticeCandidates, NoticeOpening, NoticeProjection};
pub use notice::{NoticeMemory, today};
use suggestion::{SuggestionCard, SuggestionRead};

fn tidy(mut details: PickerDetails) -> PickerDetails {
    let keep = |text: Option<String>| text.filter(|text| !text.trim().is_empty());
    details.locator = details.locator.filter(|locator| !locator.value.trim().is_empty());
    details.prefix = keep(details.prefix);
    details.suffix = keep(details.suffix);
    details
}

/// The format a reference list for citation keys is delivered in.
const REFERENCE_LIST_RECORDS: &str = "bibtex";

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReferenceListKind {
    Bibliography,
    Bibtex,
}

#[derive(Clone)]
struct Added {
    occurrence: u64,
    row: PickerRow,
    details: PickerDetails,
    /// The page Ibis read from a highlight, when nobody typed one.
    proposed: Option<Locator>,
    /// A page or prefix taken away by hand stays away while this search still has it.
    cleared_page: bool,
    cleared_prefix: bool,
    origin: Origin,
}

enum PickerUndo {
    Selection {
        added: Vec<Added>,
        missing: Vec<Missing>,
        keep_order: bool,
        restore_format: Option<Option<String>>,
    },
    Removal {
        index: usize,
        entry: Box<Added>,
    },
    RemoveAgain(u64),
}

struct ShownPreview {
    preview: PickerShownPreview,
    pages: Vec<(ItemRef, Locator)>,
}

struct CachedPreview {
    entries: Vec<PickerEntry>,
    format: String,
    keep_order: bool,
    result: Result<RenderedPreview, PickerStatus>,
    wants_page: bool,
    add_page: Option<PickerAddPage>,
}

/// One reference in the search, as typed, and the row the person moved to for it.
#[derive(Clone, Default)]
pub(super) struct Typed {
    text: String,
    pub(super) picked: Option<Picked>,
    removed: HashSet<ItemRef>,
    details_owner: Option<ItemRef>,
    /// The paper these words and their page or prefix last described.
    /// A library refresh may reuse even the same citation key.
    detailed_row: Option<DetailRow>,
}

#[derive(Clone)]
struct DetailRow {
    id: ItemRef,
    cite: Fingerprint,
    /// A tied or unseen highlight can veto a replacement. It cannot turn
    /// a semicolon into a choice.
    decided: bool,
}

/// Compare the words independently of the library: it may no longer hold
/// the original paper. A partly typed page still belongs to that paper.
fn detail_words(text: &str, labels: &[(String, LocatorTerm)]) -> String {
    let text = text.trim();
    let text = text
        .rsplit_once(',')
        .filter(|(_, tail)| ibis_core::locator::settled(tail) == Some(""))
        .map_or(text, |(head, _)| head.trim_end());
    ibis_core::shorthand::read_with_labels_from(text, labels, 0, true)
        .or_else(|| ibis_core::shorthand::read_media(text))
        .map_or_else(|| text.to_owned(), |read| read.search)
}

impl Typed {
    fn exclude(&mut self, item: &ItemRef) {
        self.detailed_row = None;
        self.details_owner.get_or_insert_with(|| item.clone());
        self.removed.insert(item.clone());
    }

    pub(super) fn selected_item(&self) -> Option<&ItemRef> {
        match &self.detailed_row {
            Some(row) => row.decided.then_some(&row.id),
            None => self.picked.as_ref().map(|picked| &picked.item),
        }
    }

    pub(super) fn accepts_row(&self, row: &PickerRow) -> bool {
        self.detailed_row
            .as_ref()
            .is_none_or(|original| row.id == original.id && row.cite == original.cite)
    }

    fn details_for(&self, item: &ItemRef) -> bool {
        self.details_owner.as_ref().is_none_or(|owner| owner == item)
    }
}

/// A row the person moved to, kept while the search holds the words that found it.
#[derive(Clone)]
pub(super) struct Picked {
    pub(super) item: ItemRef,
    pub(super) group: Option<String>,
    words: String,
}

// Dropping the job interrupts the ranking pass.
// Each search owns its receiver, so even a completed old answer cannot slip in.
struct PassageJob {
    generation: u64,
    cancel: Cancellation,
    received: mpsc::Receiver<Vec<ibis_core::search::ClosestPassage>>,
    snapshot: Arc<Snapshot>,
}

impl Drop for PassageJob {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl PassageJob {
    fn start(
        engine: &Engine,
        snapshot: &Arc<Snapshot>,
        query: crate::service::PassageRequest,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Self> {
        let generation = query.generation;
        let (index, content) = engine.passage_source(snapshot, generation)?;
        let (send, received) = mpsc::sync_channel(1);
        let cancel = Cancellation::default();
        let worker = cancel.clone();
        std::thread::Builder::new()
            .name("ibis-picker-passages".into())
            .spawn(move || {
                let found = query.prepare().and_then(|query| {
                    index.closest_passages(&query, &content, Default::default(), Default::default(), &|| {
                        worker.is_cancelled()
                    })
                });
                if !worker.is_cancelled() && send.send(found.unwrap_or_default()).is_ok() {
                    wake();
                }
            })
            .ok()?;
        Some(Self {
            cancel,
            generation,
            received,
            snapshot: snapshot.clone(),
        })
    }
}

/// An arrow fell back to the newer list while the shell still showed an older one.
struct Unconfirmed {
    item: ItemRef,
    shown: u64,
    revision: u64,
}

#[derive(Default)]
pub struct PickerSession {
    pub(crate) shown_works: crate::home::Shown,
    pub(super) announcements: super::announcements::Announcements,
    language: Language,
    pub(super) opening: PickerOpening,
    /// An editor opening never replaces the ordinary draft, even after delivery.
    opened_for_editor: bool,
    /// The citation of the open document this opening changes.
    pub(super) correction: Option<super::correction::Correction>,
    /// The editor got this citation, or may have. It is never offered again.
    editor_has_it: bool,
    /// The citation that was waiting when an editor asked, for as long as Undo brings it back.
    waiting: Option<PickerDraft>,
    pub(super) practice: bool,
    /// What the practice asks for, when the introduction chose it.
    practice_words: Option<String>,
    presentation: PickerPresentation,
    prepared_reference_list: Option<std::sync::Arc<()>>,
    recent: Vec<ItemRef>,
    /// The citations of this document that the list offers to make again, and their format.
    again: Vec<again::Again>,
    again_format: Option<String>,
    pub(super) has_last_citation: bool,
    scope: Option<PickerFormatScope>,
    held: Option<String>,
    held_return: Option<(enter::Press, Option<ItemRef>)>,
    /// Presses made on screens before this revision mean nothing any more.
    presses_from: u64,
    /// The last screen before the picker last closed.
    closed_at: u64,
    /// Why the last search or move was refused. What was typed ahead of the
    /// answer meant other rows, so it is refused too until the shell shows these.
    pub(super) refused: Option<EngineError>,
    /// The screens a press may still name, newest last.
    shown: VecDeque<enter::Shown>,
    /// What was on the shelf before a reload temporarily hid it.
    reloading_shelf: Option<Vec<Fingerprint>>,
    query: String,
    /// Nobody typed this search in this opening.
    query_offered: bool,
    /// The PDF window emptied this search, which the next reply says.
    query_emptied: bool,
    read_query: bool,
    /// The app's selection that last became the search.
    selected: Option<String>,
    /// The words that found the rows of the last search.
    searched: Option<String>,
    /// What the last search still lacked of the words inside PDFs, until something
    /// is done with its rows.
    early: Option<u64>,
    passage_locations: HashMap<ItemRef, ibis_core::search::Passage>,
    passage_due: Option<(Instant, Arc<Snapshot>)>,
    passages: Option<PassageJob>,
    /// The references in the search. Each keeps the row the person moved to while they
    /// type around its words, or go on to another. The last one is being typed.
    typed: Vec<Typed>,
    last_search: String,
    palette_source_query: String,
    palette_open: bool,
    palette_rows: Vec<ItemRef>,
    palette_highlight: Option<ItemRef>,
    palette_commands: HashMap<ItemRef, (PickerActionId, PickerEffect, Option<PickerIntent>)>,
    palette_feedback: Option<String>,
    found: Option<PickerSearchResult>,
    highlight: Option<ItemRef>,
    pub(super) wake: Option<std::sync::Arc<dyn Fn() + Send + Sync>>,
    pending_clue: Option<(suggestion::LocalClue, Instant)>,
    suggestion_read: Option<SuggestionRead>,
    suggestion_card: Option<SuggestionCard>,
    /// The format a suggestion over Zotero cites in, once one may be offered.
    suggestion_format: Option<Option<String>>,
    local_pdfs: Option<row_menu::LocalPdfs>,
    file_page: Option<row_menu::FilePage>,
    /// The words of the file in the open reading view, when it has more than one part.
    reading: Option<crate::service::CleanReading>,
    pdf_places: Option<super::PdfPlaces>,
    /// The explicitly chosen work. After Add it can be on the shelf with no result selected.
    chosen: Option<ItemRef>,
    /// The row an arrow fell back to in a list nobody had seen, and the revision it had then.
    /// Only a later screen can have shown the person that choice.
    unconfirmed: Option<Unconfirmed>,
    added: Vec<Added>,
    next_occurrence: u64,
    focused_occurrence: Option<u64>,
    // Input-use reports and preview replies can land between focus and the edit.
    passive_since: Option<u64>,
    /// A native editor may send several keystrokes before the first reply,
    /// including one that promotes a suggestion to an added occurrence.
    editing: Option<(PickerEditTarget, u64)>,
    keep_order: bool,
    /// Kept references that the open library doesn't have.
    missing: Vec<Missing>,
    undo: Option<PickerUndo>,
    redo: Option<PickerUndo>,
    rendered: Option<CachedPreview>,
    entries: super::Entries,
    /// The next reply leaves a changed citation unformatted (`preview_pending`).
    defer_preview: bool,
    /// The last reply did so, and its citation is still to be formatted.
    pub(super) owes_preview: bool,
    /// The citation last shown, kept on screen while the next is pending.
    last_shown: Option<ShownPreview>,
    shown_order: Vec<(ItemRef, Option<u64>)>,
    format_previews: HashMap<String, PickerFormatPreviewResult>,
    peeks: peek::Peeks,
    problem: Option<PickerStatus>,
    screen_problem: Option<PickerStatus>,
    /// The app never took the citation. It stands until the person does something else.
    not_taken: Option<PickerStatus>,
    /// When Return was pressed, until its delivery asks.
    entered: Option<Instant>,
    receipt_loss: Option<(String, String)>,
    /// A single press on a displayed placeholder. Passive search results can
    /// redraw the screen between Return and the shell asking for delivery.
    placeholder_order: Option<(PickerDelivery, String)>,
    /// The main button says Word or Writer gets an editable citation.
    promises_editable: bool,
    /// Writer's add-on takes it, not a paste into Word.
    writer_takes_it: bool,
    revision: u64,
    dismissed_at: Option<SystemTime>,
    resumed: Option<String>,
    sort: PickerSort,
    notice_opening: NoticeOpening,
    notice_memory: NoticeMemory,
    notice_offers: Vec<NoticePrompt>,
    /// When the crash report the shell offers was written, if it offers one.
    notice_crash_report: Option<u64>,
    notice_tip: Option<(NoticePrompt, String)>,
    notice_completed_deliveries: u64,
    notice_generation: u64,
    notice_prompt: Option<NoticePrompt>,
    notices: notice::Notices,
    /// Undo took this library switch back; the connection owns the settings.
    pub(super) undone_library: Option<u64>,
    pub(super) additions: Option<crate::additions::Additions>,
    pub(super) assistant_notice: Option<PickerNotice>,
    pub(super) project_reference: Option<ibis_core::contract::picker::ProjectOpenReference>,
    choices: PickerChoices,
    surface: surface::Surface,
    online: online::Online,
    /// Chosen Zotero references without a citation key, and the keys the notice offers to save.
    keyless: Vec<crate::write::SuggestedKey>,
}

impl PickerSession {
    pub(super) fn can_review_output(&self, kind: PickerOutputKind) -> bool {
        self.opening.ready()
            && !self.asked_from_outside()
            && (kind == PickerOutputKind::Export || (self.added.is_empty() && self.query.trim().is_empty()))
    }

    pub(super) fn prepare_output_insert(
        &self,
        engine: &Engine,
        items: &[ItemRef],
    ) -> Result<Vec<PickerRow>, EngineError> {
        let snapshot = engine.snapshot()?;
        items
            .iter()
            .map(|item| {
                snapshot
                    .get(item)
                    .and_then(|object| super::row(object, self.language, self.choices.details))
                    .ok_or_else(|| ErrorCode::NotFound.into())
            })
            .collect()
    }

    fn with_preview(
        &self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<Vec<Added>, EngineError> {
        if !self.opening.ready() {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        let mut added = self.added.clone();
        if let Some(index) = self.added_index(item, None) {
            added[index].cleared_page = locator.is_none();
            added[index].details.locator = locator;
            added[index].proposed = None;
        } else {
            let row = self
                .prepare_output_insert(engine, std::slice::from_ref(item))?
                .pop()
                .ok_or(ErrorCode::NotFound)?;
            let mut details = self.typed_details(item);
            let cleared_page = locator.is_none();
            details.locator = locator;
            added.push(Added {
                origin: Origin {
                    read: self.read_query,
                    ..Origin::default()
                },
                occurrence: self.next_occurrence + 1,
                row,
                details,
                proposed: None,
                cleared_page,
                cleared_prefix: false,
            });
        }
        Ok(added)
    }

    pub(super) fn picker_draft<'a>(
        &self,
        items: impl IntoIterator<Item = (&'a PickerRow, &'a PickerDetails)>,
        format: &str,
        keep_order: bool,
    ) -> Draft {
        let mut draft = super::citation_draft(items, format, keep_order);
        if let Some(form) = self.opening.editor_form {
            draft.form = form;
        }
        draft.output_locale.clone_from(&self.choices.citation_locale);
        draft
    }

    /// Render the same draft as staging, without touching undo or the picker's delivery ticket.
    pub(crate) fn preview_citation(
        &self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
    ) -> Result<(CitationRequest, String), EngineError> {
        let added = self.with_preview(engine, item, locator)?;
        let entries = self.pending_with(&added).0;
        let format = self.format().ok_or(ErrorCode::BadInput)?;
        // Adding the PDF always leaves a nonempty citation, so history no longer sets the order.
        let draft = self.picker_draft(
            entries.iter().map(|entry| (&entry.row, &entry.details)),
            &format,
            self.keep_order && entries.len() > 1,
        );
        let request = crate::citations::draft_request(draft).map_err(|_| ErrorCode::BadInput)?;
        let prepared = engine.prepare_picker_citation(&request, self.outside().as_ref(), &Cancellation::default())?;
        let text = prepared
            .result()
            .copy_content(entries.len())
            .ok_or(ErrorCode::BadInput)?
            .text
            .to_owned();
        Ok((request, text))
    }

    pub(crate) fn stage_preview(
        &mut self,
        engine: &Engine,
        item: &ItemRef,
        locator: Option<Locator>,
        next: PreviewNext,
    ) -> Result<(), EngineError> {
        let added = self.with_preview(engine, item, locator)?;
        self.save_undo();
        if added.len() > self.added.len() {
            self.next_occurrence += 1;
        }
        self.added = added;
        self.rendered = None;
        self.entries.clear();
        match next {
            PreviewNext::Deliver => Ok(()),
            PreviewNext::Search => {
                self.query_emptied = true;
                self.search_for_next(engine)
            }
        }
    }

    pub(super) fn stage_output_insert(&mut self, rows: Vec<PickerRow>) {
        self.save_undo();
        self.replace_added(rows.into_iter().map(|row| (row, PickerDetails::default())));
        self.keep_order = true;
        self.rendered = None;
        self.entries.clear();
    }

    pub(super) fn open_practice(
        engine: &Engine,
        language: Language,
        words: Option<String>,
        choices: PickerChoices,
    ) -> (Self, PickerState) {
        // Practice has no format scope, so the normal preview cannot publish a ticket.
        let mut session = Self {
            language,
            practice: true,
            practice_words: words,
            choices,
            ..Self::default()
        };
        let state = session.refresh(engine);
        (session, state)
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
        let mut resume = resume.unwrap_or_default();
        let revision = self.revision;
        let notice_memory = std::mem::take(&mut self.notice_memory);
        let choices = std::mem::take(&mut self.choices);
        let surface = std::mem::take(&mut self.surface);
        let mut notices = std::mem::take(&mut self.notices);
        notices.opening();
        let notice_opening = std::mem::take(&mut self.notice_opening);
        let notice_generation = self.notice_generation;
        let ready = opening.ready();
        let last_search = std::mem::take(&mut self.last_search);
        *self = Self {
            reloading_shelf: self.reloading_shelf.take().or_else(|| {
                (!self.shown.is_empty()).then(|| self.added.iter().map(|entry| entry.row.cite.clone()).collect())
            }),
            shown_works: self.shown_works.clone(),
            wake: self.wake.take(),
            additions: self.additions.take(),
            language,
            opened_for_editor: opening.editor_form.is_some(),
            presentation: std::mem::take(&mut opening.presentation),
            opening,
            recent,
            again: Vec::new(),
            again_format: None,
            has_last_citation: self.has_last_citation,
            scope: Some(scope),
            not_taken: resume.not_taken.take(),
            query_offered: resume.query_offered,
            read_query: resume.read_query,
            query: std::mem::take(&mut resume.query),
            selected: self.selected.take(),
            last_search,
            highlight: resume.highlight.take(),
            chosen: resume.chosen.take(),
            typed: std::mem::take(&mut resume.typed),
            sort: self.sort,
            notice_opening,
            notice_memory,
            notice_generation,
            revision,
            choices,
            surface,
            notices,
            next_occurrence: self.next_occurrence,
            // A reload keeps what is on screen; closing has emptied this.
            shown: std::mem::take(&mut self.shown),
            closed_at: self.closed_at,
            online: self.online.reopened(),
            ..Self::default()
        };
        if ready {
            self.resume_citation(engine, resume);
        }
        let mut state = self.refresh(engine);
        state.query_set = true;
        state
    }

    /// Install the read into the live session. Search, presentation and
    /// notice context may all have changed since the initial reply.
    pub(super) fn complete_library(
        &mut self,
        engine: &Engine,
        opening: PickerOpening,
        resume: Option<PickerResume>,
    ) -> PickerState {
        self.opening = opening;
        if let Some(mut resume) = resume {
            if self.query == resume.query && self.highlight.is_none() && self.chosen.is_none() {
                self.highlight = resume.highlight.take();
                self.chosen = resume.chosen.take();
            }
            self.resume_citation(engine, resume);
        }
        self.forget_preview();
        self.entries.clear();
        let mut state = self.refresh(engine);
        if let Some((clue, expires)) = self.pending_clue.take()
            && Instant::now() < expires
            && self.held_return.is_none()
        {
            self.offer_clue(engine, clue, expires);
            state = self.state(engine);
        }
        if let Some((press, clicked)) = self.held_return.take()
            && (clicked.is_none() || clicked == state.highlight)
            && self.opening.ready()
            // Never run a recovery button or command that just appeared.
            && matches!(state.screen.enter_action, Some(PickerEnterAction::Deliver))
        {
            self.delivery(&mut state, press, None);
        }
        state
    }

    pub(super) fn resume_citation(&mut self, engine: &Engine, mut resume: PickerResume) {
        if let Some(correcting) = resume.correcting.take() {
            self.correct(engine, correcting);
            return;
        }
        // First, so that nothing below speaks of a citation that stays in its document.
        let had_citation = !resume.citation.is_empty();
        resume.citation.retain(|kept| self.takes_back(kept));
        if had_citation && resume.citation.is_empty() {
            // Its order and one-time format were for that citation alone.
            resume.citation.keep_order = false;
            resume.citation.held = None;
            if self.query.is_empty() {
                resume.dismissed_for = None;
            }
        }
        self.resumed = resume.dismissed_for.and_then(|age| match age.as_secs() / 60 {
            0 => Some(crate::catalogue::say(self.language, "picker-native-resumed-now", &[])),
            minutes => catalogue::count_in(self.language, "picker-native-resumed-minutes", minutes as usize),
        });
        if resume.dismissed_for.is_some()
            && !resume.citation.is_empty()
            && resume.destination.is_some()
            && self.opening.target_app.is_some()
            && resume.destination != self.opening.target_app
        {
            self.notices.set_resumed(
                crate::catalogue::say(self.language, "picker-native-resumed-other-app", &[]),
                Instant::now(),
            );
        }
        let mut undo = None;
        let waiting = resume.citation.waiting.take();
        if let Some(waiting) = &waiting {
            self.restore_citation(engine, (**waiting).clone());
            undo = self
                .has_citation()
                .then(|| self.selection_undo(Some(self.held.clone())));
        }
        self.restore_citation(engine, resume.citation);
        self.waiting = waiting.filter(|_| undo.is_some()).map(|waiting| *waiting);
        self.undo = undo;
    }

    /// What settings choose for this picker. Rows already found take other
    /// details at once; the preview and its ticket stay as they are.
    pub fn set_choices(&mut self, engine: &Engine, choices: PickerChoices) {
        let rows_changed = self.choices.details != choices.details;
        if self.choices.citation_locale != choices.citation_locale {
            self.presses_from = self.revision + 1;
            self.held_return = None;
            self.again_format = None;
            self.forget_preview();
            engine.citations().invalidate(SessionId::PICKER);
            self.format_previews.clear();
            self.peeks = peek::Peeks::default();
        }
        if !choices.remember_search {
            self.last_search.clear();
        }
        self.choices = choices;
        if rows_changed
            && !self.added.is_empty()
            && let Ok(snapshot) = engine.snapshot()
        {
            for Added { row, .. } in &mut self.added {
                if let Some(updated) = snapshot
                    .get(&row.id)
                    .and_then(|item| super::row(item, self.language, self.choices.details))
                    && updated.cite == row.cite
                {
                    *row = updated;
                }
            }
        }
        if rows_changed && self.found.is_some() {
            // A failed search keeps the old rows until the next one.
            let _ = self.search(engine);
        }
    }

    pub(super) fn set_paste_refusal(&mut self, refusal: Option<CopyReason>, writer_ready: bool) {
        self.opening.paste_refusal = refusal;
        self.opening.writer_ready = writer_ready;
    }

    pub(super) fn delivery_refusal(&self) -> Option<CopyReason> {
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

    pub(super) fn can_paste_text(&self) -> bool {
        // The native window alone cannot prove which Writer document is
        // active. Only an editable citation can go through insert_for.
        self.paste_ready() && self.opening.writer_binding == WriterBinding::Ordinary
    }

    pub(super) fn word_pane(&self) -> bool {
        self.presentation.word_pane
    }

    pub(super) fn keep_open(&self) -> bool {
        self.surface.keep_open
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

    /// Another library starts with an empty search.
    pub(super) fn forget_search(&mut self) {
        self.read_query = false;
        self.query.clear();
        self.palette_source_query.clear();
        self.last_search.clear();
    }

    /// A delivery without its own Return, as from Try Again, counts from its request.
    pub(super) fn take_entered(&mut self) -> Option<Instant> {
        self.entered.take()
    }

    pub(super) fn take_receipt_loss(&mut self, ticket: &str) -> Option<String> {
        let (issued, line) = self.receipt_loss.take()?;
        (issued == ticket).then_some(line)
    }

    pub(super) fn promises_editable(&self) -> bool {
        self.promises_editable
    }

    /// Whether the app takes the citation itself, instead of a paste.
    fn app_takes_it(&self) -> bool {
        let app = self.opening.target_app.as_ref();
        self.writer_takes_it
            || app.and_then(ibis_core::destination::citation_host) == Some(ibis_core::destination::CitationHost::Lyx)
    }

    /// The app never took the citation. It stays here, with a button to send it again.
    pub(super) fn not_taken(&mut self, reason: &str) {
        self.forget_preview();
        let cause = PickerProblemKind::NotTaken;
        self.not_taken = Some(PickerStatus {
            kind: cause.kind(),
            cause,
            text: reason.to_owned(),
            fix: Some(PickerFix::DeliverAgain),
            subject: None,
            item: None,
            occurrence: None,
        });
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

    /// When the crash report on offer was written, so its answer names it.
    pub fn notice_crash_report(&self) -> Option<u64> {
        self.notice_crash_report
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
        self.notices.set_remark(text, Instant::now());
    }

    /// Says that the library was switched, and has Undo switch it back.
    pub(super) fn set_library_undo(&mut self, undo: LibraryUndo) {
        let text = crate::catalogue::say(self.language, crate::settings::LIBRARY_SWITCHED, &[]);
        self.notices.set_library_undo(text, undo, Instant::now());
    }

    pub(super) fn undoes_library(&self) -> bool {
        self.notices.library_undo(Instant::now()).is_some()
    }

    fn can_undo(&self) -> bool {
        self.undo.is_some() || self.undoes_library()
    }

    pub(super) fn delivery_closed(&mut self) {
        if !self.surface.keep_open {
            self.forget_shown();
        }
        self.surface.close();
        self.announcements = Default::default();
        self.delivered();
    }

    pub(super) fn set_receipt(&mut self, receipt: &mut DeliveryReceipt) {
        use ibis_core::contract::picker::DeliveryEffect;

        // A refusal belongs to the draft until the person acts. Even a pinned
        // picker stays hidden if the person moved on to another document.
        match receipt.effect {
            DeliveryEffect::WriteFailed {} => self.not_taken(&receipt.text),
            DeliveryEffect::Stopped {} => receipt.say_outside = false,
            _ => receipt.say_outside = receipt.show && receipt.needs_attention && !self.surface.keep_open,
        }
        self.notices.set_receipt(receipt, Instant::now());
    }

    pub(super) fn has_remark(&self) -> bool {
        self.notices.remark(Instant::now()).is_some()
    }

    fn teach(&mut self, action: PickerActionId) {
        use NoticePrompt::*;
        if !self.choices.show_tips || !self.opening.ready() || !self.notice_opening.can_teach() {
            return;
        }
        let Some(prompt) = notice::shortcut_tip(action) else {
            return;
        };
        if self.notice_memory.is_retired(prompt) {
            return;
        }
        let key = self
            .choices
            .keys
            .get(&action)
            .and_then(|keys| keys.first().cloned())
            .or_else(|| {
                crate::keys::defaults(action, crate::SYSTEM)
                    .first()
                    .and_then(|key| crate::keys::Binding::parse(key))
            });
        let id = match prompt {
            PageTip => "picker-tip-page",
            AddTip => "picker-tip-add",
            ActionsTip => "picker-tip-actions",
            _ => unreachable!(),
        };
        if let Some(key) = key {
            let label = key.label(crate::SYSTEM);
            self.notice_tip = Some((prompt, crate::catalogue::say(self.language, id, &[("key", &label)])));
        }
    }

    /// Resume a warm dismissal once, or refresh the current opening.
    pub fn take_resume(&mut self, continuing: bool) -> Option<PickerResume> {
        self.take_resume_at(continuing, SystemTime::now())
    }

    pub(super) fn take_resume_at(&mut self, continuing: bool, now: SystemTime) -> Option<PickerResume> {
        if self.has_prepared_reference_list() {
            return None;
        }
        let dismissed_for = if let Some(at) = self.dismissed_at.take() {
            Some(now.duration_since(at).ok().filter(|age| *age < DRAFT_KEPT_FOR)?)
        } else if continuing {
            None
        } else {
            return None;
        };
        let correcting = self.take_correction(None);
        Some(PickerResume {
            not_taken: self.not_taken.take(),
            // One of the document's is never the ordinary draft.
            citation: if correcting.is_none() {
                self.draft()
            } else {
                PickerDraft::default()
            },
            query: self.reference_query().to_owned(),
            query_offered: self.query_offered || dismissed_for.is_some(),
            read_query: self.read_query,
            highlight: if dismissed_for.is_some() {
                self.moved_to().cloned()
            } else {
                self.highlight.clone()
            },
            chosen: self.chosen.clone(),
            typed: self.typed.clone(),
            dismissed_for,
            destination: self.opening.target_app.clone(),
            correcting,
        })
    }

    pub(super) fn dismiss_at(&mut self, now: SystemTime) {
        self.reading = None;
        self.held_return = None;
        self.refused = None;
        self.forget_shown();
        self.surface.close();
        self.notices.shown(None, Instant::now());
        self.clear_suggestion();
        if self.has_draft() {
            self.dismissed_at.get_or_insert(now);
        }
    }

    /// The highlighted row, when the person moved to it. The first row of a list is only
    /// where the list starts, and the next list can start with another.
    fn moved_to(&self) -> Option<&ItemRef> {
        self.highlight.as_ref().filter(|row| self.chosen.as_ref() == Some(*row))
    }

    /// What a closed picker keeps, and Start Over clears.
    pub(super) fn has_draft(&self) -> bool {
        let moved_highlight = || {
            self.moved_to()
                .is_some_and(|row| self.rows().next().is_some_and(|first| &first.id != row))
        };
        !self.query.is_empty() || self.has_citation() || self.held.is_some() || moved_highlight()
    }

    /// The references of the citation, by the number each keeps while it is on the shelf.
    pub(super) fn occurrences(&self) -> impl Iterator<Item = u64> {
        self.added.iter().map(|entry| entry.occurrence)
    }

    pub(super) fn added(&self) -> impl Iterator<Item = (&PickerRow, &PickerDetails)> {
        self.added.iter().map(|entry| (&entry.row, &entry.details))
    }

    pub(super) fn kept_added(&self) -> impl Iterator<Item = super::draft::KeptItem> {
        self.added.iter().map(|entry| {
            let proposed = entry.proposed.is_some() && entry.proposed == entry.details.locator;
            super::draft::KeptItem {
                origin: entry.origin.clone(),
                ..super::draft::KeptItem::new(&entry.row, &entry.details, proposed)
            }
        })
    }

    pub(super) fn missing(&self) -> &[Missing] {
        &self.missing
    }

    pub(super) fn has_citation(&self) -> bool {
        !self.added.is_empty() || !self.missing.is_empty()
    }

    pub(super) fn keeps_order(&self) -> bool {
        self.keep_order
    }

    pub(super) fn held_format(&self) -> Option<&str> {
        self.held.as_deref()
    }

    pub(super) fn delivery_draft(&self, entries: Vec<PickerEntry>) -> PickerDraft {
        PickerDraft {
            items: entries
                .into_iter()
                .map(|entry| {
                    super::draft::KeptItem::new(&entry.row, &entry.details, self.proposed_in(&entry).is_some())
                })
                .collect(),
            keep_order: self.pending_order(),
            held: self.format(),
            waiting: None,
        }
    }

    /// Which papers on the shelf took details from the search and whether they took a page.
    fn filled_on_shelf(&self) -> Vec<(ItemRef, bool)> {
        self.typed_for_added(&self.added)
            .map(|(id, typed)| (id.clone(), typed.locator.is_some()))
            .collect()
    }

    /// The pending citation starts with the shelf in occurrence order. The
    /// current search can fill in a page on a previously added paper.
    fn pending_origins(&self, entries: &[PickerEntry], filled: &[(ItemRef, bool)]) -> Vec<Origin> {
        let mut repeated = self.marked_origins();
        entries
            .iter()
            .map(|entry| {
                if let Some(added) = self.added.get(entry.edit_target.index).filter(|_| entry.added) {
                    let mut origin = added.origin.clone();
                    origin.read |= self.read_query && filled.iter().any(|(id, _)| id == &entry.row.id);
                    origin
                } else {
                    repeated.next().unwrap_or(Origin {
                        read: self.read_query,
                        ..Origin::default()
                    })
                }
            })
            .collect()
    }

    /// A replaced clipboard restores a placeholder's search, never the paper
    /// that happened to be highlighted under Commands.
    pub(super) fn copy_resume(&mut self, placeholder: bool) -> PickerResume {
        if placeholder {
            return PickerResume {
                query: self.query.clone(),
                read_query: self.read_query,
                ..PickerResume::default()
            };
        }
        let entries = self.pending();
        let origins = self.pending_origins(&entries, &self.filled_on_shelf());
        if self.corrects() {
            // Writer owns these references, including ones only its document has.
            let shown = entries
                .into_iter()
                .zip(origins)
                .map(|(entry, origin)| {
                    let proposed = self.proposed_in(&entry).is_some();
                    let place = self.place_in_document(&entry);
                    ((entry.row, entry.details, proposed, origin), place)
                })
                .collect();
            return PickerResume {
                correcting: self.take_correction(Some(shown)),
                ..PickerResume::default()
            };
        }
        let mut draft = self.delivery_draft(entries);
        for (item, origin) in draft.items.iter_mut().zip(origins) {
            item.origin = origin;
        }
        self.with_missing_and_waiting(draft).into()
    }

    pub(super) fn restore_copy(&mut self, engine: &Engine, resume: PickerResume) -> Result<(), EngineError> {
        if resume.query.is_empty() {
            self.resume_citation(engine, resume);
            return Ok(());
        }
        self.query = resume.query;
        self.read_query = resume.read_query;
        self.search(engine)
    }

    pub(super) fn read_search(&self) -> bool {
        self.read_query || self.added.iter().any(|entry| entry.origin.read)
    }

    pub(super) fn reopen_last(&mut self, engine: &Engine, mut draft: PickerDraft) -> Result<PickerState, EngineError> {
        if self.asked_from_outside() || self.practice || !self.opening.ready() {
            return Err(ErrorCode::Usage.into());
        }
        let snapshot = engine.snapshot()?;
        for kept in &mut draft.items {
            let item = kept.located(&snapshot).ok_or(ErrorCode::NotFound)?;
            if kept.origin.work.is_none() {
                let record = snapshot
                    .get(&item)
                    .and_then(|object| object.object.as_record())
                    .ok_or(ErrorCode::NotFound)?;
                kept.origin.work = Some(again::last_work(record, &kept.work).ok_or(ErrorCode::NotFound)?);
            }
            kept.origin.repeat = Some(*self.opening.history_epoch);
            kept.origin.of = Some(RepeatOf::Last);
        }
        let replaced = self.discarded();
        self.delivered();
        self.restore_citation(engine, draft);
        self.undo = replaced;
        Ok(self.refresh(engine))
    }

    pub(super) fn language(&self) -> Language {
        self.language
    }

    /// A saved citation comes back: only formats Ibis offers, and forms that format has.
    pub(super) fn restored(
        &mut self,
        added: impl IntoIterator<Item = (PickerRow, PickerDetails, bool, Origin)>,
        missing: Vec<Missing>,
        keep_order: bool,
        held: Option<String>,
    ) {
        self.missing = missing;
        self.held = held.filter(|id| !outputs::or_default(Some(id)).zotero_items);
        self.added.clear();
        for (row, details, proposed, origin) in added {
            if proposed {
                self.stage_proposed(row, details);
            } else {
                self.stage(row, details);
            }
            if let Some(entry) = self.added.last_mut() {
                entry.origin = origin;
            }
        }
        self.retain_supported_forms();
        self.keep_order = keep_order;
        self.undo = None;
        self.redo = None;
        self.rendered = None;
        self.entries.clear();
    }

    /// After a delivery or Start Over, there is no citation left to resume.
    pub fn delivered(&mut self) {
        self.placeholder_order = None;
        self.editor_has_it = false;
        self.correction = None;
        self.waiting = None;
        self.not_taken = None;
        self.held_return = None;
        self.prepared_reference_list = None;
        self.passive_since = None;
        self.revision += 1;
        self.format_previews.clear();
        self.peeks = peek::Peeks::default();
        self.clear_suggestion();
        self.added.clear();
        self.missing.clear();
        self.undo = None;
        self.redo = None;
        self.rendered = None;
        self.entries.clear();
        self.query.clear();
        self.read_query = false;
        // The results and the removals in typed belong to the same search.
        // A replaced copy must not propose its pasted list a second time.
        self.found = None;
        self.searched = None;
        self.early = None;
        self.passage_due = None;
        self.passages = None;
        self.passage_locations.clear();
        self.typed.clear();
        self.clear_selection();
        self.keep_order = false;
        self.held = None;
        self.dismissed_at = None;
        self.resumed = None;
        self.notices.clear_draft();
        self.leave_palette();
        self.online.delivered();
    }

    fn clear_selection(&mut self) {
        self.highlight = None;
        self.chosen = None;
        self.unconfirmed = None;
    }

    pub(super) fn read_suggestion(
        &mut self,
        engine: &Engine,
        format: Option<String>,
        change: Option<suggestion::Completion>,
    ) -> bool {
        self.suggestion_format = Some(format);
        self.start_suggestion(engine, Vec::new(), change)
    }

    fn start_suggestion(
        &mut self,
        engine: &Engine,
        titles: Vec<String>,
        change: Option<suggestion::Completion>,
    ) -> bool {
        if self.query.is_empty()
            && let Some(format) = self.suggestion_format.clone()
        {
            self.suggestion_read = SuggestionRead::start(engine, format, self, titles, change);
        }
        self.suggestion_read.is_some()
    }

    /// Read the suggestion again with the titles of the rows selected in
    /// Zotero's window, unless a suggestion already shows.
    pub(super) fn zotero_selected_rows(&mut self, engine: &Engine, titles: Vec<String>) {
        const MOST: usize = 25;
        const LONGEST: usize = 2000;
        let titles: Vec<String> = titles
            .into_iter()
            .map(|title| title.trim().to_owned())
            .filter(|title| !title.is_empty() && title.len() <= LONGEST)
            .take(MOST)
            .collect();
        if titles.is_empty() || self.suggestion_card.is_some() || self.word_pane() {
            return;
        }
        self.start_suggestion(engine, titles, None);
    }

    pub(super) fn suggestion_deadline(&self) -> Option<Instant> {
        self.suggestion_card.as_ref()?.expires
    }

    pub(super) fn take_suggestion(&mut self) -> Option<(u64, Option<PickerSuggestion>)> {
        if self.expire_suggestion() {
            return Some((self.revision, None));
        }
        let card = self.suggestion_read.as_ref()?.take()?;
        self.suggestion_read = None;
        self.suggestion_card = card.filter(|card| self.still_wanted(card));
        self.expire_suggestion();
        self.note_suggestion();
        Some((
            self.revision,
            self.suggestion_card.as_ref().map(|card| card.shown.clone()),
        ))
    }

    pub(super) fn clear_suggestion(&mut self) {
        self.pending_clue = None;
        self.suggestion_read = None;
        self.suggestion_card = None;
        self.suggestion_format = None;
    }

    /// Whether the next reply leaves a changed citation unformatted.
    pub(super) fn defer_preview(&mut self, defer: bool) {
        self.defer_preview = defer;
    }

    /// A delivery spent its ticket but its write failed: the next state renders a new one.
    pub fn forget_preview(&mut self) {
        self.rendered = None;
        self.entries.clear();
    }

    pub(super) fn app_reference_list(&self) -> Option<&super::reference_list::AppReferenceList> {
        self.opening.reference_list.as_ref()
    }

    pub(super) fn has_prepared_reference_list(&self) -> bool {
        self.prepared_reference_list.is_some()
    }

    pub(super) fn reference_list_is_current(&self, saved: Option<&crate::settings::Settings>) -> bool {
        self.prepared_reference_list.as_ref().is_none_or(|epoch| {
            saved.is_some_and(|saved| saved.portable.recent_citations())
                && self.app_reference_list().is_some_and(|list| list.is_current(epoch))
        })
    }

    fn reference_list(&self, engine: &Engine) -> Option<super::reference_list::ResolvedList> {
        let list = self.app_reference_list()?;
        if !self.opening.ready()
            || self.scope.as_ref().is_some_and(|scope| scope.requires_bibliography)
            || self.reference_list_kind().is_none()
        {
            return None;
        }
        list.in_library(engine)
    }

    /// What the reference list holds in the current format: a style's
    /// bibliography, or, for citation keys (LaTeX, Typst, Pandoc), the BibTeX
    /// of the keys cited, ready for the project's .bib.
    fn reference_list_kind(&self) -> Option<ReferenceListKind> {
        let format = self.format();
        let format = format.as_deref().and_then(outputs::find)?;
        match format.output {
            OutputSpec::Csl { .. } if format.forms.contains(&CitationForm::BibliographyOnly) => {
                Some(ReferenceListKind::Bibliography)
            }
            OutputSpec::Key { .. } if !format.exports_records && !format.zotero_items && format.id != "cayw-json" => {
                Some(ReferenceListKind::Bibtex)
            }
            _ => None,
        }
    }

    pub fn scope(&self) -> Option<&PickerFormatScope> {
        self.scope.as_ref()
    }

    pub(super) fn format_menu_scope(&self, revision: u64) -> Option<&PickerFormatScope> {
        (self.revision == revision && self.opening.ready() && !self.asked_from_outside())
            .then_some(self.scope.as_ref())
            .flatten()
    }

    pub(super) fn bibliography(&self) -> Option<&Bibliography> {
        if self.asked_from_outside() || self.palette_input().is_some() {
            return None;
        }
        self.rendered.as_ref()?.result.as_ref().ok()?.bibliography.as_ref()
    }

    pub(super) fn is_editor(&self) -> bool {
        self.opening.editor_form.is_some()
    }

    /// The editor that asked is a Google document, which takes only live citations.
    fn is_docs(&self) -> bool {
        self.scope
            .as_ref()
            .is_some_and(|scope| scope.from == ibis_core::destination::FormatFrom::GoogleDocs)
    }

    /// An editor asked for this citation, or it is one of a document.
    pub(super) fn asked_from_outside(&self) -> bool {
        self.is_editor() || self.corrects()
    }

    pub(super) fn has_library(&self) -> bool {
        self.opening.ready()
    }

    pub(super) fn keeps_draft(&self) -> bool {
        !self.opened_for_editor && !self.opening.corrects
    }

    pub(super) fn editor_has_it(&mut self) {
        self.editor_has_it = true;
    }

    pub(super) fn has_unsent_editor_citation(&self) -> bool {
        self.opened_for_editor && !self.editor_has_it && !self.added.is_empty()
    }

    pub(super) fn waiting(&self) -> Option<&PickerDraft> {
        self.waiting.as_ref()
    }

    pub(super) fn keep_editor_citation(&mut self, waiting: Option<PickerDraft>) {
        self.opened_for_editor = false;
        self.waiting = waiting;
    }

    pub(super) fn answers_editor(&self, request: &super::editors::Request) -> bool {
        self.opening.editor_form == Some(request.form)
            && self.held.is_none()
            && self.scope.as_ref().and_then(|scope| scope.format.as_deref()) == Some(request.format.id.as_str())
    }

    pub(super) fn end_editor(&mut self, scope: PickerFormatScope) {
        // Only a successful acknowledgement closes the delivery. If the
        // editor went away, leave the draft available with a new ticket.
        self.opening.editor_form = None;
        self.replace_scope(scope);
    }

    /// A remembered format changed: the one used once gives way to it. The
    /// change withdraws the shown ticket, so the citation is drawn again even
    /// when it reads the same.
    pub fn set_scope(&mut self, engine: &Engine, scope: PickerFormatScope) -> PickerState {
        self.replace_scope(scope);
        self.refresh(engine)
    }

    fn replace_scope(&mut self, scope: PickerFormatScope) {
        self.held_return = None;
        // Making the saved format the default again still replaces the
        // format offered by the manuscript, even if the settings are identical.
        self.opening.document_format = None;
        self.scope = Some(scope);
        self.held = None;
        self.rendered = None;
        self.entries.clear();
        self.redo = None;
        self.retain_supported_forms();
    }

    pub(super) fn screen_text(&mut self, lines: &[String]) -> Result<Option<PickerIntent>, EngineError> {
        if !self.opening.searchable() || self.practice {
            return Err(EngineError::because(ErrorCode::NotFound, ErrorReason::NoLibraryChosen));
        }
        if let Some(query) = super::screen_text::query(lines) {
            // A screen search replaces the reference query even when Commands owns the field.
            self.leave_palette();
            self.query_offered = false;
            self.read_query = true;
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

    /// The words selected in the app become the search, and replace an older one. The same
    /// words once more leave what was typed over them.
    fn search_selected(&mut self, engine: &Engine, text: &str) -> Result<(), EngineError> {
        let Some(words) = ibis_core::search::selected_words(text) else {
            return Ok(());
        };
        let again = self.selected.as_deref() == Some(words) && !self.query.is_empty();
        if again
            || !self.opening.searchable()
            || self.practice
            || self.asked_from_outside()
            || self.palette_input().is_some()
        {
            return Ok(());
        }
        // The address bar can select itself. Never turn a refused URL into
        // a search or retain the original address as a selection.
        if let Some(app) = &self.opening.target_app
            && ibis_core::destination::is_browser(app)
        {
            if suggestion::looks_like_link(words) {
                self.suggest(engine, PickerSuggestionKind::Browser, words);
                return Ok(());
            }
            if let Some(link) = ibis_core::identifier::parse_lookup(words).and_then(|id| id.public_link()) {
                self.suggest(engine, PickerSuggestionKind::Browser, &link);
                return Ok(());
            }
        }
        self.selected = Some(words.to_owned());
        self.clear_suggestion();
        self.read_query = true;
        self.query = words.to_owned();
        self.query_offered = true;
        self.search(engine)
    }

    /// The selection's words are still the search and nobody touched them.
    fn selection_untouched(&self) -> bool {
        self.query_offered && self.selected.as_deref() == Some(&self.query)
    }

    pub(super) fn observe_input(&mut self, intent: &PickerIntent) -> Option<String> {
        self.early = self.early.filter(|_| intent.is_passive());
        // The view covers Search. A shell drops a reading that answers after more typing.
        if matches!(intent, PickerIntent::Type { .. }) {
            self.reading = None;
        }
        if !intent.is_passive() {
            self.placeholder_order = None;
            self.passage_due = None;
            self.passages = None;
        }
        if !intent.is_passive()
            && !matches!(
                intent,
                PickerIntent::Enter {
                    clicked: None,
                    page: None,
                    ..
                }
            )
        {
            self.held_return = None;
        }
        if !intent.is_passive() {
            if let Some(found) = &mut self.found {
                found.sample = None;
            }
            self.entered = matches!(intent, PickerIntent::Enter { .. }).then(Instant::now);
            if !matches!(intent, PickerIntent::Dismiss) {
                self.not_taken = None;
            }
        }
        // Type echoes the field. Other actions can replace it, even by calling Type.
        (!matches!(intent, PickerIntent::Type { .. })).then(|| self.query.clone())
    }

    pub(super) fn chooses_rows(intent: &PickerIntent) -> bool {
        use PickerIntent::*;
        matches!(
            intent,
            Type { .. }
                | CompleteScope { .. }
                | ScreenText { .. }
                | ClearSearch
                | StartOver
                | Move { .. }
                | Highlight { .. }
        )
    }

    pub(super) fn after_refusal(&self, intent: &PickerIntent) -> Result<(), EngineError> {
        use PickerIntent::*;
        match (self.refused, intent) {
            (
                Some(refused),
                Add { .. } | OpenReference { .. } | Toggle { .. } | Move { .. } | Highlight { .. } | Enter { .. },
            ) => Err(refused),
            _ => Ok(()),
        }
    }

    pub fn act(&mut self, engine: &Engine, intent: PickerIntent) -> Result<PickerState, EngineError> {
        let before = self.observe_input(&intent);
        let mut state = self.apply_intent(engine, intent)?;
        self.say_query(before, &mut state);
        Ok(state)
    }

    /// Marks a search the shell has to put in its field, as nobody typed it there.
    pub(super) fn say_query(&mut self, before: Option<String>, state: &mut PickerState) {
        let emptied = std::mem::take(&mut self.query_emptied) && state.query.is_empty();
        state.query_set = emptied || before.is_some_and(|text| text != state.query);
    }

    pub(super) fn apply_intent(&mut self, engine: &Engine, intent: PickerIntent) -> Result<PickerState, EngineError> {
        use PickerIntent::*;
        for prompt in notice::learned(&intent) {
            self.notice_memory.retire(prompt);
            if self.notice_tip.as_ref().is_some_and(|(shown, _)| *shown == prompt) {
                self.notice_tip = None;
            }
        }
        let passive = intent.is_passive();
        if !passive && !matches!(intent, Details { .. }) {
            self.editing = None;
        }
        match intent {
            NoticeContext {
                offers,
                completed_deliveries,
                crash_report,
            } => {
                self.notice_memory.offered(&offers);
                self.notice_offers = offers;
                self.notice_completed_deliveries = completed_deliveries;
                self.notice_crash_report = crash_report;
            }
            InputUsed {
                action: Some(action),
                mouse: true,
            } => self.teach(action),
            InputUsed {
                action: None,
                mouse: true,
            } => {}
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
                self.notice_memory.record(prompt, feedback, self.notice_crash_report);
                if matches!(feedback, ibis_core::contract::picker::NoticeFeedback::Shown) {
                    self.notice_opening.shown(prompt);
                } else if notice::is_tip(prompt) {
                    self.notice_tip = None;
                }
            }
            // The field shows a command now, so a key must not send the search behind it.
            Online {
                command: PickerActionId::LookupOnline,
                ..
            } if self.palette_input().is_some() => {}
            Online { command, sends } if command != PickerActionId::SaveCitationKeys => {
                self.run_online(engine, command, sends.as_deref())?
            }
            // Only an answer that names the offer it saw saves keys.
            Online { .. } => return Err(ErrorCode::BadInput.into()),
            SaveCitationKeys { offer } => self.save_offered_keys(engine, &offer)?,
            LookupPdf { path } => self.lookup_pdf(engine, path.into())?,
            LookupText { text } => self.lookup_text(engine, text, false, None)?,
            AddReference { text, sends } => self.lookup_text(engine, text, true, sends.as_deref())?,
            LookupBibtex { path } => self.preview_bibtex(engine, path.into())?,
            ConfirmLookup { confirm } => self.confirm_lookup(engine, confirm)?,
            CancelLookupPreview => self.cancel_lookup_preview(engine)?,
            RowAction { item, action } => return self.run_row_action(engine, &item, action),
            OpenReference { item } => return self.open_reference(engine, item),
            OpenAttachment { item, attachment } => return self.use_attachment(engine, &item, &attachment, None),
            ReadAttachment { item, attachment, part } => {
                return self.read_attachment(engine, &item, &attachment, part);
            }
            SaveAttachment {
                item,
                attachment,
                destination,
                replace,
            } => {
                return self.use_attachment(engine, &item, &attachment, Some((&destination, replace)));
            }
            SavePdfCopy {
                item,
                destination,
                replace,
            } => return self.save_pdf_copy(engine, &item, &destination, replace),
            ReopenLast | SuggestDocument { .. } | UseDocumentLibrary { .. } => return Err(ErrorCode::Usage.into()),
            DismissOnlineResult => self.online.dismiss(),
            ScreenText { lines } => {
                if let Some(typed) = self.screen_text(&lines)? {
                    return self.act(engine, typed);
                }
            }
            Selected { text } => self.search_selected(engine, &text)?,
            // The connection reads it, once the library is there.
            CitationHere { .. } | TextHere { .. } => return Err(ErrorCode::BadInput.into()),
            Suggest { source, text } => self.suggest(engine, source, &text),
            SuggestReaderPage { reader } => self.suggest_reader(engine, reader),
            DismissSuggestion => self.clear_suggestion(),
            ZoteroRows { titles } => self.zotero_selected_rows(engine, titles),
            Type { query } => {
                if !accepts_query(&query) {
                    return Err(ErrorCode::BadInput.into());
                }
                self.presses_from = 0;
                self.clear_suggestion();
                // A single key over the selected search starts a fresh search.
                if self.query_offered && query.chars().count() == 1 {
                    self.read_query = false;
                }
                self.query_offered = false;
                self.palette_feedback = None;
                self.notice_tip = None;
                self.notices.typed();
                let previous = std::mem::replace(&mut self.query, query);
                if self.palette_input().is_none() {
                    self.focused_occurrence = None;
                    self.palette_highlight = None;
                    // A shell that empties its field again as it closes has not typed anything.
                    if previous != self.query {
                        // Typed anew, both count again, for a paper that Undo brings back too.
                        let kept = [&mut self.undo, &mut self.redo].into_iter().flatten();
                        let kept = kept.flat_map(|step| match step {
                            PickerUndo::Selection { added, .. } => added.iter_mut(),
                            PickerUndo::Removal { entry, .. } => std::slice::from_mut(&mut **entry).iter_mut(),
                            PickerUndo::RemoveAgain(_) => [].iter_mut(),
                        });
                        for entry in self.added.iter_mut().chain(kept) {
                            entry.cleared_page = false;
                            entry.cleared_prefix = false;
                        }
                        self.online.reset();
                    } else if !self.query.is_empty() {
                        for typing in &mut self.typed {
                            typing.removed.clear();
                            typing.details_owner = None;
                        }
                    }
                    self.read_query &= !self.query.is_empty();
                    if !self.read_query
                        && self.choices.remember_search
                        && self.opening.searchable()
                        && !self.asked_from_outside()
                    {
                        self.last_search.clone_from(&self.query);
                    }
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
            OpenPalette { target } if !self.practice && self.palette_input().is_none() => {
                if let Some(target) = target {
                    if !self.current_target(&target) {
                        return Ok(self.state(engine));
                    }
                    self.focused_occurrence = target.occurrence;
                }
                self.clear_suggestion();
                self.leave_palette();
                self.palette_source_query = std::mem::take(&mut self.query);
                self.palette_open = true;
                self.palette_feedback = None;
            }
            OpenPalette { .. } => {}
            ClosePalette if self.palette_input().is_some() => {
                self.close_palette(engine)?;
            }
            ClosePalette => {}
            CompleteScope { shown, index } => {
                if let Some(query) = self.scope_query(shown, index) {
                    return self.act(engine, Type { query });
                }
            }
            RemoveFilter { query, start } if query == self.query && self.palette_input().is_none() => {
                let query = without_filters(&self.query, &[start]);
                if query != self.query {
                    return self.act(engine, Type { query });
                }
            }
            RemoveFilter { .. } => {}
            Sort { sort } => {
                self.sort = sort;
                if self.chosen != self.highlight {
                    self.highlight = None;
                    if let Some(last) = self.typed.last_mut() {
                        last.detailed_row = None;
                    }
                }
                self.search(engine)?;
                // Sorted another way, the same words can lose the chosen row. What took its place counts.
                // A search nobody asked for never forgets it: the row can be back in the next answer.
                if self.chosen.is_none()
                    && self.highlight.is_some()
                    && let Some(typing) = self.typed.last_mut()
                {
                    typing.picked = None;
                }
            }
            Highlight { item } => {
                self.point_on_screens(&item);
                if self.palette_rows.contains(&item)
                    || self.palette_input().is_none() && self.rows().any(|row| row.id == item)
                {
                    self.mark(item);
                }
            }
            Preview => {}
            Enter {
                press,
                shown,
                variant,
                copy,
                seen,
                clicked,
                page,
                run_action,
            } => {
                let Some(press) = self.press(press, shown, variant, copy, seen, clicked.as_ref()) else {
                    return Ok(self.state(engine));
                };
                if clicked.is_none() && self.palette_highlight.as_ref().is_some_and(|id| self.unconfirmed(id)) {
                    return Ok(self.state(engine));
                }
                if self.palette_input().is_none() && page.is_none() && variant != DeliveryVariant::ReferenceList {
                    if let Some(item) = clicked.as_ref().filter(|item| !self.palette_rows.contains(item)) {
                        if !self.same_row(shown, item) || !self.rows().any(|row| row.id == *item) {
                            return Ok(self.state(engine));
                        }
                        self.point_on_screens(item);
                        self.pick(item.clone());
                    }
                    if self.opening.loading() {
                        self.held_return = Some((press, clicked));
                        return Ok(self.state(engine));
                    }
                }
                return self.enter(engine, press, clicked, page, run_action);
            }
            Move { shown: Some(shown), .. } if self.awaiting_choice() && shown < self.presses_from => {}
            Move { step, shown } => {
                let target = self.move_on_screen(shown, step);
                let rows = self.listed(self.palette_input().is_some());
                let meant = target.filter(|id| rows.contains(id));
                let fallback = shown.filter(|_| meant.is_none());
                let marked = self.palette_highlight.as_ref().or(self.highlight.as_ref());
                // A new search can start on Look Up below the guesses. Down
                // from an older list hasn't seen that command or those papers.
                let from = marked.filter(|id| !(fallback.is_some() && step > 0 && self.lookup_row(id)));
                if let Some(item) = meant.or_else(|| moved(&rows, from, step))
                    && (marked != Some(&item) || !self.removed(&item))
                {
                    self.mark(item.clone());
                    self.unconfirmed = fallback.map(|shown| Unconfirmed {
                        item,
                        shown,
                        revision: self.revision,
                    });
                }
            }
            Backspace { shown } => self.backspace(shown),
            Add { shown, details } => {
                // A queued Add carries the screen of the press, even when
                // newer search results reached the engine first.
                if self.palette_input().is_none()
                    && self.highlight.as_ref().is_none_or(|id| self.same_row(shown, id))
                    && details.as_ref().is_none_or(|item| self.proposed_on(shown, item))
                    && (self.pending_decided().1
                        || self.highlight.as_ref().is_some_and(|id| {
                            (shown.is_none() && self.typed_best(id))
                                || self.repeat_for_add(shown, id)
                                || self.proposed_on(shown, id)
                                || self.queued_move_for_add(shown, id)
                        }))
                {
                    self.add_pending(engine, false, false)?;
                }
            }
            CiteSuggestion { offer } => {
                self.expire_suggestion();
                if let Some(card) = self
                    .suggestion_card
                    .take_if(|card| card.shown.offer == offer && card.shown.item.is_some())
                    && let Some(item) = &card.shown.item
                {
                    if matches!(
                        card.shown.kind,
                        PickerSuggestionKind::Pdf | PickerSuggestionKind::Clipboard | PickerSuggestionKind::Browser
                    ) {
                        if self.added_index(item, None).is_none()
                            && card
                                .reader
                                .as_ref()
                                .is_none_or(|reader| engine.matches_reader_page(reader, &Cancellation::default()))
                        {
                            self.save_undo();
                            for (row, details) in card.entries {
                                self.stage_proposed(row, details);
                            }
                        }
                    } else {
                        let entries = card.entries;
                        let held = card.format.map(|format| self.held.replace(format));
                        self.save_selection_undo(held);
                        self.added.clear();
                        for (row, details) in entries {
                            self.stage_proposed(row, details);
                        }
                        self.keep_order = false;
                    }
                }
            }
            Toggle {
                item,
                target: Some(target),
            } => {
                if target.item == item && self.current_target(&target) {
                    self.toggle(engine, &item, target.occurrence)?;
                }
            }
            Toggle { item, target: None } => self.toggle(engine, &item, None)?,
            Repeat { occurrence } => {
                if self.can_repeat(self.format().as_deref())
                    && let Some(entry) = self.added.iter().find(|entry| entry.occurrence == occurrence)
                {
                    let row = entry.row.clone();
                    // A second mention of a document's citation stays in that document too.
                    let origin = Some(&entry.origin)
                        .filter(|origin| matches!(origin.of, Some(RepeatOf::Document(_))))
                        .cloned();
                    if self.only_in_document(&row.id) {
                        self.set_remark(crate::catalogue::say(self.language, "picker-only-in-document", &[]));
                        return Ok(self.state(engine));
                    }
                    let details = self.typed_details(&row.id);
                    self.save_undo();
                    self.stage(row, details);
                    if let Some((entry, origin)) = self.added.last_mut().zip(origin) {
                        entry.origin = Origin {
                            read: entry.origin.read,
                            ..origin
                        };
                    }
                    self.focused_occurrence = Some(self.next_occurrence);
                }
            }
            Remove { item, occurrence } => {
                if let Some(index) = self.added_index(&item, occurrence) {
                    self.remove_added(index);
                } else if occurrence.is_none() && self.highlight.as_ref() == Some(&item) {
                    self.clear_selection();
                    if let Some(typing) = self.typed.last_mut() {
                        typing.picked = None;
                        typing.exclude(&item);
                    }
                }
            }
            Reorder { item, occurrence, step } => {
                if let Some(index) = self.added_index(&item, occurrence) {
                    let ranks: HashMap<_, _> = self
                        .shown_order
                        .iter()
                        .filter_map(|(_, id)| *id)
                        .enumerate()
                        .map(|(i, id)| (id, i))
                        .collect();
                    let Some(&index) = ranks.get(&self.added[index].occurrence) else {
                        return Ok(self.state(engine));
                    };
                    let next = index as i64 + i64::from(step);
                    if next != index as i64 && (0..self.added.len() as i64).contains(&next) {
                        self.save_undo();
                        self.added
                            .sort_by_key(|entry| ranks.get(&entry.occurrence).copied().unwrap_or(usize::MAX));
                        self.added.swap(index, next as usize);
                        self.keep_order = true;
                    }
                }
            }
            Details {
                target,
                details,
                keep_search,
            } => {
                let occurrence = if self.current_target(&target) {
                    if target.occurrence.is_none() {
                        self.add_pending(engine, keep_search == Some(true), true)?;
                    }
                    self.added
                        .get(target.index)
                        .filter(|entry| entry.row.id == target.item)
                        .map(|entry| entry.occurrence)
                } else {
                    self.editing
                        .as_ref()
                        .filter(|(active, _)| active == &target)
                        .map(|(_, id)| *id)
                };
                let mut details = tidy(details);
                if self.is_editor() {
                    details.form = None;
                }
                // The field showed what the search gives, so an empty one takes it away.
                let typed = self
                    .typed_for_added(&self.added)
                    .find_map(|(id, typed)| (*id == target.item).then_some(typed))
                    .unwrap_or_default();
                if let Some(id) = occurrence
                    && let Some(entry) = self.added.get_mut(target.index)
                    && entry.occurrence == id
                    && entry.row.id == target.item
                {
                    self.editing = Some((target, id));
                    let gone = |shown: bool, stays: bool| shown && !stays;
                    entry.cleared_page |= gone(
                        typed.locator.is_some() || entry.details.locator.is_some(),
                        details.locator.is_some(),
                    );
                    entry.cleared_prefix |= gone(
                        typed.prefix.is_some() || entry.details.prefix.is_some(),
                        details.prefix.is_some(),
                    );
                    if entry.details != details {
                        self.redo = None;
                        entry.details = details;
                    }
                }
            }
            ToggleKeepOrder {} => {
                self.save_undo();
                self.keep_order = !self.keep_order;
            }
            KeepOrder { on } => {
                self.save_undo();
                self.keep_order = on;
            }
            UseFormat { id } => {
                if self.asked_from_outside() {
                    return Err(ErrorCode::Usage.into());
                }
                let known = id.as_ref().is_none_or(|id| {
                    outputs::find(id).map_or_else(|| self.word_pane() && !id.is_empty(), |output| !output.zotero_items)
                });
                if !known {
                    return Err(ErrorCode::BadInput.into());
                }
                let use_saved = id.is_none() && self.opening.document_format.take().is_some();
                if self.held != id || use_saved {
                    self.held = id;
                    self.redo = None;
                    self.retain_supported_forms();
                }
            }
            Undo => {
                self.undone_library = self.notices.library_undo(Instant::now());
                self.notices.clear_undo();
                if self.undone_library.is_none()
                    && let Some(undo) = self.undo.take()
                {
                    self.waiting = None;
                    self.redo = self.apply_edit(undo);
                }
            }
            Redo => {
                if let Some(redo) = self.redo.take() {
                    self.undo = self.apply_edit(redo);
                }
            }
            ClearSearch => {
                if self.palette_input().is_some() {
                    self.query.clear();
                    return Ok(self.state(engine));
                }
                self.query.clear();
                self.read_query = false;
                self.last_search.clear();
                self.palette_feedback = None;
                self.online.reset();
                self.search(engine)?;
            }
            AssistantOutput { .. } => return Err(ErrorCode::BadInput.into()),
            Dismiss => {
                if self.selection_untouched() {
                    self.read_query = false;
                    self.query.clear();
                    self.search(engine)?;
                }
                self.dismiss_at(SystemTime::now());
            }
            StartOver => {
                let discarded = self.discarded();
                // The document still waits for its citation, in its own style.
                let correction = self.correction.take().map(|correction| (correction, self.held.take()));
                self.delivered();
                if let Some((correction, held)) = correction {
                    (self.correction, self.held) = (Some(correction), held);
                }
                if discarded.is_some() {
                    let text = crate::catalogue::say(self.language, "palette-started-over", &[]);
                    self.notices.set_removal(text, Instant::now());
                }
                self.undo = discarded;
                self.last_search.clear();
                self.palette_feedback = None;
                self.search(engine)?;
            }
            ToggleKeepOpen {} => self.surface.keep_open = !self.surface.keep_open,
            SetKeepOpen { on } => self.surface.keep_open = on,
            ToggleLargerPicker {} => self.surface.larger = !self.surface.larger,
            RefreshNotice {} => {}
            CloseReading {} => self.reading = None,
            NoticeInteraction { id, paused } => self.notices.interact(id, paused, Instant::now()),
        }
        // Toggle, details and history can change which rows are visible without a search.
        self.move_hidden_highlight_to_shelf();
        let since = passive.then_some(self.passive_since.unwrap_or(self.revision));
        let state = self.state(engine);
        self.passive_since = since;
        Ok(state)
    }

    pub(super) fn waiting_for_zotero(&self) -> bool {
        self.opening
            .problem
            .iter()
            .chain(self.found.iter().flat_map(|found| &found.status))
            .any(|status| {
                status.cause == PickerProblemKind::LibraryRefreshFailed && status.fix == Some(PickerFix::OpenZotero)
            })
    }

    pub(super) fn set_refresh_problem(&mut self, status: Option<PickerStatus>) {
        if status.is_some()
            || self.opening.problem.as_ref().is_some_and(|problem| {
                matches!(
                    problem.cause,
                    PickerProblemKind::LibraryRefreshFailed | PickerProblemKind::LibraryMissing
                )
            })
        {
            self.opening.problem = status;
        }
    }

    /// Search again and redraw, as after opening or a changed scope.
    pub fn refresh(&mut self, engine: &Engine) -> PickerState {
        self.suggestion_card = None;
        // A pending reader check belongs to the library we just replaced.
        // Zotero reads have their own format and follow the opening.
        if self.suggestion_format.is_none() {
            self.suggestion_read = None;
        }
        if self.search(engine).is_err() {
            self.found = None;
            self.passage_locations.clear();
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

    /// The search again, if it came before the words inside PDFs and they are there now.
    /// Rows somebody already uses stay, and so does a screen they do not change.
    pub(super) fn search_late(&mut self, engine: &Engine) -> Option<PickerState> {
        // Nobody asked for this redraw, so a page typed on the screen before it still counts.
        let since = self.passive_since.unwrap_or(self.revision);
        let state = self.find_late(engine)?;
        self.passive_since = Some(since);
        Some(state)
    }

    fn find_late(&mut self, engine: &Engine) -> Option<PickerState> {
        let due = self.early.is_some()
            && !self.practice
            && self.palette_input().is_none()
            && !self.online.has_lookup()
            && self.early != engine.words_unread(self.wake.clone());
        if !due {
            self.start_passages(engine, Instant::now());
            // Word samples can include the very paper whose passage is on the way.
            // Let the passage claim its row before presenting those samples.
            if let Some(state) = self.take_passages(engine) {
                return Some(state);
            }
            if self.passage_due.is_some() || self.passages.is_some() {
                return None;
            }
            let sample = self.found.as_ref()?.sample.as_ref()?.take()?;
            let found = self.found.as_mut()?;
            found.sample = None;
            if !sample.apply(found) {
                return None;
            }
            if self.moved_to().is_some_and(|id| !self.rows().any(|row| row.id == *id)) {
                self.clear_selection();
            }
            return Some(self.state(engine));
        }
        let next = self.find(engine).ok()?;
        // A file check can finish without publishing new words. Compare the
        // ordinary search without the section we appended after ranking.
        if let Some(current) = &mut self.found
            && !self.passage_locations.is_empty()
            && current.words == next.words
            && let Some((_, snapshot)) = &self.passage_due
            && let Some(generation) = current.generation
            && next.generation == Some(generation)
            && engine.passage_source(snapshot, generation).is_some()
            && let Some(passages) = current.sections.pop()
        {
            let unchanged = current.same_screen(&next);
            current.sections.push(passages);
            if unchanged {
                self.passage_due = None;
                return None;
            }
        }
        if let Some(current) = &mut self.found
            && current.same_screen(&next)
        {
            // Only the reader changes. A press still names the whole search on screen.
            current.sample = next.sample;
            current.passage_query = next.passage_query;
            current.generation = next.generation;
            return None;
        }
        self.suggestion_card = None;
        self.install_search(engine, next);
        Some(self.state(engine))
    }

    #[cfg(test)]
    pub(super) fn sample_pending(&self) -> bool {
        self.found.as_ref().is_some_and(|found| found.sample.is_some())
    }

    pub(super) fn passage_deadline(&self) -> Option<Instant> {
        self.passage_due.as_ref().map(|(due, _)| *due)
    }

    pub(super) fn start_passages(&mut self, engine: &Engine, now: Instant) {
        if self.passage_deadline().is_some_and(|due| due <= now)
            && let Some((_, snapshot)) = self.passage_due.take()
            && let Some(query) = self.found.as_mut().and_then(|found| found.passage_query.take())
            && let Some(wake) = self.wake.clone()
        {
            self.passages = PassageJob::start(engine, &snapshot, query, wake);
        }
    }

    fn take_passages(&mut self, engine: &Engine) -> Option<PickerState> {
        let matches = match self.passages.as_ref()?.received.try_recv() {
            Ok(matches) => matches,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.passages = None;
                return None;
            }
        };
        let job = self.passages.take()?;
        if matches.is_empty()
            || self.palette_input().is_some()
            || self.online.has_lookup()
            || !Arc::ptr_eq(&engine.snapshot().ok()?, &job.snapshot)
            || engine.passage_source(&job.snapshot, job.generation).is_none()
        {
            return None;
        }
        self.append_passages(engine, &job.snapshot, matches)
    }

    fn append_passages(
        &mut self,
        engine: &Engine,
        snapshot: &Snapshot,
        matches: Vec<ibis_core::search::ClosestPassage>,
    ) -> Option<PickerState> {
        let status = engine.online_status();
        let zotero = engine.zotero_reading_now();
        let mut rows = Vec::new();
        for passage in matches {
            // A picker identity can occur only once. Leave existing guesses
            // where they are, with the same reason and selection.
            if self.rows().any(|row| row.id == passage.item) {
                continue;
            }
            let item = snapshot.get(&passage.item)?;
            let record = item.object.as_record()?;
            let mut row = super::row(item, self.language, self.choices.details)?;
            let retracted = zotero.as_ref().is_some_and(|z| z.retracted(&record.id));
            row.flag = super::flag(status.as_deref(), record, retracted, self.language).map(|(flag, _)| flag);
            let mut location = ibis_core::search::Passage::sentence(&passage.sentence)?;
            location.source = Some((
                crate::picker::pdf_places::key(&passage.item, &passage.attachment),
                passage.near_page,
            ));
            self.passage_locations.insert(passage.item, location);
            row.match_reasons
                .push(catalogue::say(self.language, "search-passages-label", &[]));
            if let Some(page) = passage.near_page {
                row.match_reasons.push(catalogue::say(
                    self.language,
                    "search-near-page",
                    &[("page", &page.to_string())],
                ));
            }
            row.sentence = Some(PickerSentence {
                words: vec![ibis_core::contract::preview::PreviewWords {
                    text: passage.sentence,
                    found: false,
                }],
                place: row.match_reasons.join(" · "),
            });
            rows.push(row);
        }
        if rows.is_empty() {
            return None;
        }
        // Append after every search result, before commands. A late guess
        // never changes the selection, even when nothing was selected.
        let found = self.found.as_mut()?;
        // The single-word fallback must not replace a finished passage search.
        found.sample = None;
        found.sections.push(PickerSection {
            word: None,
            more: None,
            kind: PickerSectionKind::Closest,
            title: Some(catalogue::say(self.language, "search-closest-passages", &[])),
            heading: true,
            rows,
        });
        Some(self.state(engine))
    }

    fn search(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.passage_due = None;
        self.passages = None;
        if self.palette_input().is_some() {
            return Ok(());
        }
        self.follow_query();
        if !self.opening.searchable() && !self.practice && !self.online.has_lookup() {
            self.clear_commands();
            self.found = None;
            self.passage_locations.clear();
            self.clear_selection();
            return Ok(());
        }
        let found = self.find(engine)?;
        self.install_search(engine, found);
        Ok(())
    }

    fn clear_commands(&mut self) {
        self.problem = None;
        self.screen_problem = None;
        if self.rows().next().is_none() {
            // Nobody moved to the command: it was marked because no paper fitted.
            self.palette_highlight = None;
        }
        self.palette_rows.clear();
        self.palette_commands.clear();
        self.palette_source_query.clear();
    }

    fn find(&mut self, engine: &Engine) -> Result<PickerSearchResult, EngineError> {
        let shelf: Vec<_> = self.added.iter().map(|entry| entry.row.id.clone()).collect();
        let context = crate::recents::learning::Context {
            app: self.opening.target_app.as_ref(),
            document: self.opening.history_document.as_ref().map(|doc| doc.identity.as_str()),
            shelf: &shelf,
        };
        let look = || {
            // Asked first: words that arrive during the search are looked at again.
            let early = (!self.query.trim().is_empty())
                .then(|| engine.words_unread(self.wake.clone()))
                .flatten();
            let found = search(
                engine,
                self.settled_query(),
                &self.recent,
                self.language,
                super::SearchPresentation {
                    wake: self.wake.clone(),
                    details: self.choices.details,
                    sort: self.sort,
                    context,
                    typed: &self.typed,
                },
                &Cancellation::default(),
            )?;
            Ok::<_, EngineError>((early, found))
        };
        let (early, mut found) = look()?;
        // Words that came between the whole search and the one by word give half an answer.
        if found.near && early.is_some() && early != engine.words_unread(self.wake.clone()) {
            found = look()?.1;
        }
        let snapshot = engine.snapshot()?;
        let library = self.opening.library.as_ref().map(|library| library.name.as_str());
        self.online.supply_row(
            &self.query,
            &mut found,
            self.language,
            self.choices.details,
            &snapshot,
            library,
        );
        // Keep the word groups and their evidence while a page edit repeats the search.
        if self.searched.as_ref() == Some(&found.words)
            && found.sample.is_some()
            && self.moved_to().is_some_and(|id| snapshot.get(id).is_some())
            && let Some(previous) = self.found.as_ref()
            && previous.sections.iter().any(|section| section.word.is_some())
        {
            found.sections = previous.sections.iter().filter(|s| s.word.is_some()).cloned().collect();
            found.evidence.clone_from(&previous.evidence);
            found.count_label = None;
        }
        self.early = found
            .generation
            .and_then(|used| engine.listen_for_words(used, self.wake.clone()));
        self.passage_due = None;
        self.passages = None;
        if found
            .passage_query
            .as_ref()
            .is_some_and(|request| request.generation != 0)
            && self.wake.is_some()
            && !self.practice
            && !self.online.has_lookup()
            && self.settled_query() == self.query
        {
            self.passage_due = Some((Instant::now() + std::time::Duration::from_millis(250), snapshot));
        }
        Ok(found)
    }

    fn install_search(&mut self, engine: &Engine, mut found: PickerSearchResult) {
        self.passage_locations.clear();
        self.clear_commands();
        // New words select the first match. A reload keeps the row already on screen.
        let same = self.searched.as_ref().is_none_or(|words| *words == found.words);
        if !same && self.chosen != self.highlight {
            self.highlight = None;
        }
        self.searched = Some(found.words.clone());
        let near = found.near;
        let pieces = self.typed.iter().filter(|typing| !typing.text.trim().is_empty());
        for (typing, segment) in pieces.zip(&mut found.segments) {
            if segment.complete && segment.row.as_ref().is_some_and(|row| !typing.details_for(&row.id)) {
                segment.locator = None;
                segment.prefix = None;
            }
        }
        self.found = Some(found);
        self.list_cited(engine);
        // Only a paper chosen in this search can stay marked among suggestions.
        if near && !(same && self.moved_to().is_some_and(|id| self.rows().any(|row| row.id == *id))) {
            self.clear_selection();
            return;
        }
        self.move_hidden_highlight_to_shelf();
        let shelf_selected = self.highlight.is_none() && self.chosen.as_ref().is_some_and(|item| self.shelf_only(item));
        // A search in between can miss the row, for a page not yet typed out or a library read again.
        let back = self.typed.last().and_then(|typing| typing.picked.as_ref());
        let back = back.and_then(|picked| self.rows().find(|row| row.id == picked.item));
        let back = back.map(|row| row.id.clone());
        let shown = |id: &ItemRef| self.rows().any(|row| &row.id == id);
        let returns = self.chosen.is_none() && back.is_some();
        if !shelf_selected && (returns || !self.highlight.as_ref().is_some_and(shown)) {
            self.highlight = back.clone().or_else(|| self.rows().next().map(|row| row.id.clone()));
            self.chosen = back;
        }
        // Keep the search editable, but never give its page to the fallback row.
        if let Some(typing) = self.typed.last().filter(|typing| typing.detailed_row.is_some())
            && let Some(id) = &self.highlight
            && self.rows().any(|row| &row.id == id && !typing.accepts_row(row))
        {
            self.clear_selection();
            self.presses_from = self.revision + 1;
            return;
        }
        // What stays selected is still the choice, for the words as they are now.
        if self.chosen.is_some() && self.chosen == self.highlight {
            self.keep_choice();
        }
    }

    /// An arrow reached this row or command in a list nobody has seen yet.
    fn unconfirmed(&self, item: &ItemRef) -> bool {
        self.unconfirmed.as_ref().is_some_and(|moved| &moved.item == item)
    }

    /// The person moved to a row.
    /// Every row an arrow can reach, in order: a palette's commands, or the papers and
    /// the commands below them.
    fn listed(&self, palette: bool) -> Vec<ItemRef> {
        let papers = self.rows().filter(|_| !palette).map(|row| row.id.clone());
        papers.chain(self.palette_rows.iter().cloned()).collect()
    }

    fn lookup_row(&self, item: &ItemRef) -> bool {
        matches!(
            self.palette_commands.get(item),
            Some((PickerActionId::LookupOnline, ..))
        )
    }

    fn mark(&mut self, item: ItemRef) {
        if self.palette_rows.contains(&item) {
            if self.lookup_row(&item) || !self.palette_open && self.placeholder_row(&item) {
                self.clear_selection();
                if let Some(typing) = self.typed.last_mut() {
                    typing.picked = None;
                    typing.detailed_row = None;
                }
            }
            self.unconfirmed = None;
            self.palette_highlight = Some(item);
        } else {
            self.pick(item);
        }
    }

    fn pick(&mut self, item: ItemRef) {
        self.unconfirmed = None;
        self.palette_highlight = None;
        self.focused_occurrence = None;
        self.highlight = Some(item.clone());
        for typing in &mut self.typed {
            typing.removed.remove(&item);
        }
        if let Some(typing) = self.typed.last_mut() {
            typing.detailed_row = None;
        }
        self.chosen = Some(item);
        self.keep_choice();
    }

    fn removed(&self, item: &ItemRef) -> bool {
        self.typed.iter().any(|typing| typing.removed.contains(item))
    }

    /// Keep the chosen row with the words that found it, but not with a page behind them.
    fn keep_choice(&mut self) {
        let words = self.searched.as_deref().unwrap_or_default().trim();
        if let Some(typing) = self.typed.last_mut() {
            let text = typing.text.trim();
            let words = if text.contains(words) { words } else { text };
            typing.picked = self.chosen.clone().filter(|_| !words.is_empty()).map(|item| Picked {
                group: self.found.as_ref().and_then(|found| {
                    found
                        .sections
                        .iter()
                        .find(|section| section.rows.iter().any(|row| row.id == item))?
                        .word
                        .clone()
                }),
                item,
                words: words.to_owned(),
            });
        }
    }

    /// Match the references in the search with those before the last edit, so that each
    /// keeps its row. Another reference being typed starts without one.
    fn follow_query(&mut self) {
        let texts = super::pieces(&self.query);
        let mut before = std::mem::take(&mut self.typed);
        let count = before.len();
        // A semicolon must not turn an unseen fallback into a finished choice.
        if count != texts.len()
            && let Some(last) = before.last_mut()
            && last
                .picked
                .as_ref()
                .is_some_and(|picked| self.unconfirmed(&picked.item))
        {
            last.picked = None;
        }
        let start = before
            .iter()
            .zip(&texts)
            .take_while(|(typed, text)| typed.text == **text)
            .count();
        let left = count.min(texts.len()) - start;
        let end = before.iter().rev().zip(texts.iter().rev()).take(left);
        let end = end.take_while(|(typed, text)| typed.text == **text).count();
        let after = before.split_off(count - end);
        let edited = before.split_off(start);
        self.typed = before;
        let labels = edited
            .iter()
            .any(|typing| typing.detailed_row.is_some())
            .then(|| super::locator_labels(self.language));
        // Match every edited piece, including a finished reference before
        // a semicolon. A reload alone must never discard its binding.
        let mut old = edited
            .into_iter()
            .map(|typing| {
                let words = typing
                    .detailed_row
                    .as_ref()
                    .and(labels.as_deref())
                    .map(|labels| detail_words(&typing.text, labels));
                (typing, words)
            })
            .collect::<Vec<_>>();
        for text in &texts[start..texts.len() - end] {
            let words = labels.as_deref().map(|labels| detail_words(text, labels));
            let holds = |picked: &Picked| text.contains(&picked.words);
            let from = old
                .iter()
                .position(|(_, previous)| previous.is_some() && *previous == words)
                .or_else(|| {
                    old.iter()
                        .position(|(typing, _)| typing.picked.as_ref().is_some_and(holds))
                });
            let mut next = Typed {
                text: (*text).to_owned(),
                ..Typed::default()
            };
            if let Some((typing, previous)) = from.and_then(|from| old.drain(..=from).next_back()) {
                // A partial label still belongs to its paper. Deleting the
                // entire detail returns to an ordinary, unbound search.
                if previous == words && words.as_deref() != Some(text.trim()) {
                    next.detailed_row = typing.detailed_row;
                }
                next.picked = typing.picked.filter(holds);
            }
            self.typed.push(next);
        }
        self.typed.extend(after);
        if end == 0 && count > 0 && count != texts.len() {
            self.clear_selection();
        }
    }

    /// The typed search. A page still being typed after a chosen row's words is not
    /// searched for: `lantern, p` would find other references than `lantern, p. 23`.
    fn settled_query(&self) -> &str {
        let read = || {
            if self.moved_to().is_none() && self.typed.last()?.detailed_row.is_none() {
                return None;
            }
            let words = self
                .searched
                .as_deref()
                .map(str::trim)
                .filter(|words| !words.is_empty())?;
            // The last letters of the words can arrive together with the page.
            let last = *super::pieces(&self.query).last()?;
            let typing = last.as_ptr() as usize - self.query.as_ptr() as usize;
            let start = typing + self.query[typing..].find(words)? + words.len();
            let (end, tail, whole) = self.query[start..].match_indices(',').find_map(|(comma, _)| {
                let tail = &self.query[start + comma + 1..];
                Some((start + comma, tail, ibis_core::locator::settled(tail)?))
            })?;
            Some(match whole {
                "" => &self.query[..end],
                _ => &self.query[..self.query.len() - (tail.len() - whole.len())],
            })
        };
        read().unwrap_or(&self.query)
    }

    pub(super) fn palette_input(&self) -> Option<&str> {
        self.palette_open.then(|| self.query.trim())
    }

    /// A command below the papers is marked, so no paper is.
    pub(super) fn marks_command(&self) -> bool {
        !self.palette_open && self.palette_highlight.is_some()
    }

    fn reference_query(&self) -> &str {
        if self.palette_input().is_some() {
            &self.palette_source_query
        } else {
            &self.query
        }
    }

    fn close_palette(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.leave_palette();
        self.query = std::mem::take(&mut self.palette_source_query);
        self.search(engine)
    }

    fn rows(&self) -> impl Iterator<Item = &PickerRow> {
        self.found
            .iter()
            .flat_map(|found| &found.sections)
            .flat_map(|section| &section.rows)
            .filter(|row| self.visible_result(&row.id))
            .chain(self.cited_rows())
    }

    fn visible_result(&self, item: &ItemRef) -> bool {
        !self.offers_cited() && !self.shelf_only(item)
    }

    // A list of previous citations replaces search results without moving them to the shelf.
    fn shelf_only(&self, item: &ItemRef) -> bool {
        self.reference_query().trim().is_empty() && self.added_index(item, None).is_some()
    }

    fn move_hidden_highlight_to_shelf(&mut self) {
        if self.highlight.as_ref().is_some_and(|item| self.shelf_only(item)) {
            self.chosen = self.highlight.take();
        }
    }

    fn stage(&mut self, mut row: PickerRow, details: PickerDetails) {
        if self.passage_locations.contains_key(&row.id) {
            row.sentence = None;
            row.match_reasons.clear();
        }
        self.next_occurrence += 1;
        self.added.push(Added {
            origin: Origin {
                read: self.read_query,
                ..Origin::default()
            },
            occurrence: self.next_occurrence,
            row,
            details,
            proposed: None,
            cleared_page: false,
            cleared_prefix: false,
        });
    }

    /// Stage a citation whose page Ibis proposed: Return still checks that it was seen.
    fn stage_proposed(&mut self, row: PickerRow, details: PickerDetails) {
        let proposed = details.locator.clone();
        self.stage(row, details);
        if let Some(added) = self.added.last_mut() {
            added.proposed = proposed;
        }
    }

    fn replace_added(&mut self, entries: impl IntoIterator<Item = (PickerRow, PickerDetails)>) {
        self.added.clear();
        for (row, details) in entries {
            self.stage(row, details);
        }
    }

    fn toggle(&mut self, engine: &Engine, item: &ItemRef, occurrence: Option<u64>) -> Result<(), EngineError> {
        if let Some(index) = self
            .added_index(item, occurrence.or(self.focused_occurrence))
            .or_else(|| self.added_index(item, None))
        {
            self.remove_added(index);
            return Ok(());
        }
        if self.chooses_first(engine, Some(item))? {
            return Ok(());
        }
        if self.lookup_item(item) {
            self.set_remark(crate::catalogue::say(self.language, "picker-online-save-to-stage", &[]));
        } else {
            let Some(row) = self.rows().find(|row| &row.id == item).cloned() else {
                return Ok(());
            };
            // Adding a visible row answers the same question as clicking it
            // when a reload left the typed page without a selection.
            if self.awaiting_choice() {
                self.point_on_screens(item);
                self.pick(item.clone());
            }
            self.save_undo();
            self.stage_row(row);
        }
        Ok(())
    }

    /// Stage a row with what was typed for it, or with the page its highlight gives.
    fn stage_row(&mut self, row: PickerRow) {
        let details = self.cited_details(&row.id);
        if self.proposed_page(&row.id).is_some() {
            self.stage_proposed(row, details);
        } else {
            self.stage(row, details);
        }
    }

    /// Moves the pending references onto the shelf in a single undoable edit.
    /// `replaces` stages what Return would send, where a paper takes the place of the
    /// document's. Adding keeps both.
    fn add_pending(&mut self, engine: &Engine, keep_search: bool, replaces: bool) -> Result<(), EngineError> {
        if self.blocked() || self.chooses_first(engine, None)? {
            return Ok(());
        }
        let filled = self.filled_on_shelf();
        let keep_order = self.pending_order();
        let entries = if replaces {
            self.pending()
        } else {
            self.pending_with(&self.added).0
        };
        let origins = self.pending_origins(&entries, &filled);
        let (added, pending): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| entry.added);
        let pending: Vec<_> = pending.into_iter().map(|entry| (entry.row, entry.details)).collect();
        if pending.iter().any(|(row, _)| self.lookup_item(&row.id)) {
            self.set_remark(crate::catalogue::say(self.language, "picker-online-save-to-stage", &[]));
            return Ok(());
        }
        if pending.is_empty() && filled.is_empty() {
            let Some(id) = self
                .highlight
                .as_ref()
                .filter(|id| self.added_index(id, None).is_some())
            else {
                return Ok(());
            };
            if self.typed_details(id) != PickerDetails::default() && self.can_repeat(self.format().as_deref()) {
                self.set_remark(crate::catalogue::say(
                    self.language,
                    "picker-reference-already-added",
                    &[],
                ));
                return Ok(());
            }
        } else {
            self.save_undo();
            self.keep_order = keep_order;
        }
        self.added.retain(|entry| {
            added
                .iter()
                .any(|shown| shown.edit_target.occurrence == Some(entry.occurrence))
        });
        for (entry, shown) in self.added.iter_mut().zip(added) {
            if filled.iter().any(|(id, page)| id == &entry.row.id && *page) {
                entry.proposed = None;
            }
            entry.details = shown.details;
        }
        for (row, details) in pending {
            if details.locator.is_some() && details.locator.as_ref() == self.proposed_page(&row.id) {
                self.stage_proposed(row, details);
            } else {
                self.stage(row, details);
            }
        }
        for (entry, origin) in self.added.iter_mut().zip(origins) {
            entry.origin = origin;
        }
        if keep_search {
            Ok(())
        } else {
            self.search_for_next(engine)
        }
    }

    /// An empty search after a reference was added, with that one marked.
    fn search_for_next(&mut self, engine: &Engine) -> Result<(), EngineError> {
        self.read_query = false;
        self.query.clear();
        self.chosen = self
            .highlight
            .take()
            .filter(|item| self.added_index(item, None).is_some())
            .or_else(|| self.added.last().map(|entry| entry.row.id.clone()));
        self.search(engine)
    }

    fn save_undo(&mut self) {
        self.save_selection_undo(None);
    }

    fn save_selection_undo(&mut self, restore_format: Option<Option<String>>) {
        self.notices.clear_undo();
        self.waiting = None;
        self.redo = None;
        self.undo = Some(self.selection_undo(restore_format));
    }

    fn selection_undo(&self, restore_format: Option<Option<String>>) -> PickerUndo {
        PickerUndo::Selection {
            added: self.added.clone(),
            missing: self.missing.clone(),
            keep_order: self.keep_order,
            restore_format,
        }
    }

    /// What brings back a citation that Start Over or Reopen Last is about to replace.
    /// The search goes with it, so what the search gave its papers is kept with them.
    fn discarded(&self) -> Option<PickerUndo> {
        if !self.has_citation() && self.held.is_none() {
            return None;
        }
        let mut added = self.added.clone();
        for (id, typed) in self.typed_for_added(&self.added) {
            for entry in added.iter_mut().filter(|entry| &entry.row.id == id) {
                if typed.locator.is_some() {
                    entry.proposed = None;
                }
                entry.details.locator = typed.locator.clone().or(entry.details.locator.take());
                entry.details.prefix = typed.prefix.clone().or(entry.details.prefix.take());
                entry.origin.read |= self.read_query;
            }
        }
        Some(PickerUndo::Selection {
            added,
            missing: self.missing.clone(),
            keep_order: self.keep_order,
            restore_format: Some(self.held.clone()),
        })
    }

    fn apply_edit(&mut self, edit: PickerUndo) -> Option<PickerUndo> {
        let inverse = match edit {
            PickerUndo::Selection {
                added,
                missing,
                keep_order,
                restore_format,
            } => PickerUndo::Selection {
                added: std::mem::replace(&mut self.added, added),
                missing: std::mem::replace(&mut self.missing, missing),
                keep_order: std::mem::replace(&mut self.keep_order, keep_order),
                restore_format: restore_format.map(|held| std::mem::replace(&mut self.held, held)),
            },
            PickerUndo::Removal { index, entry } => {
                let id = entry.occurrence;
                self.added.insert(index, *entry);
                PickerUndo::RemoveAgain(id)
            }
            PickerUndo::RemoveAgain(id) => {
                let index = self.added.iter().position(|entry| entry.occurrence == id)?;
                self.take_added(index)
            }
        };
        self.retain_supported_forms();
        Some(inverse)
    }

    /// A page or signal stays with a removed paper when the highlight moves.
    fn typed_highlight(&self) -> Option<&ItemRef> {
        self.highlight
            .as_ref()
            .filter(|item| self.typed.last().is_none_or(|typing| typing.details_for(item)))
    }

    /// Whether the search names this paper, finished or as the row it is at.
    pub(super) fn names(&self, item: &ItemRef) -> bool {
        self.found.iter().flat_map(|found| &found.segments).any(|segment| {
            let list = segment.list.iter().flatten();
            let row = segment.row.as_ref().filter(|_| segment.complete);
            list.chain(row).any(|row| &row.id == item)
                || !segment.complete && segment.list.is_none() && self.typed_highlight() == Some(item)
        })
    }

    fn typed_details(&self, item: &ItemRef) -> PickerDetails {
        if self.typed_highlight() != Some(item) {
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

    /// A finished segment names its row. An unfinished one follows the highlight.
    fn typed_segments(&self) -> impl Iterator<Item = (&ItemRef, &PickerSegment)> {
        self.found
            .iter()
            .flat_map(|found| &found.segments)
            .filter(|segment| segment.list.is_none() && (segment.locator.is_some() || segment.prefix.is_some()))
            .filter_map(|segment| {
                let item = if segment.complete {
                    &segment.row.as_ref()?.id
                } else {
                    self.typed_highlight()?
                };
                Some((item, segment))
            })
    }

    /// Repeated mentions share the first page the person typed.
    fn typed_locator(&self, item: &ItemRef) -> Option<&Locator> {
        self.typed_segments()
            .filter(|(id, _)| *id == item)
            .find_map(|(_, segment)| segment.locator.as_ref())
    }

    fn typed_for_added<'a>(&'a self, added: &'a [Added]) -> impl Iterator<Item = (&'a ItemRef, PickerDetails)> {
        self.typed_segments().filter_map(move |(id, segment)| {
            let entry = added.iter().find(|entry| &entry.row.id == id)?;
            let locator = segment.locator.as_ref().filter(|_| !entry.cleared_page);
            let prefix = segment.prefix.as_ref().filter(|_| !entry.cleared_prefix);
            if (locator.is_none() && prefix.is_none()) || !self.has_room(added, id, locator, prefix.map(String::as_str))
            {
                return None;
            }
            Some((
                id,
                PickerDetails {
                    locator: locator.cloned(),
                    prefix: prefix.cloned(),
                    ..PickerDetails::default()
                },
            ))
        })
    }

    /// A typed page never replaces one the person gave, and never lands on one of two mentions.
    fn has_room(&self, added: &[Added], item: &ItemRef, locator: Option<&Locator>, prefix: Option<&str>) -> bool {
        if locator.is_some() && locator != self.typed_locator(item) {
            return false;
        }
        let mut added = added.iter().filter(|entry| &entry.row.id == item);
        let Some(entry) = added.next() else { return true };
        let own = &entry.details;
        let page = own
            .locator
            .as_ref()
            .filter(|page| entry.proposed.as_ref() != Some(*page));
        added.next().is_none()
            && (locator.is_none() || !entry.cleared_page && (page.is_none() || page == locator))
            && (prefix.is_none() || own.prefix.is_none() || own.prefix.as_deref() == prefix)
    }

    /// Whether the reference being cited likely wants a page. Most citations are complete without
    /// one, so the picker offers it only for a quotation, or where the citations made so far have
    /// pages, unless the person always wants it offered.
    fn wants_page(&self, entries: &[PickerEntry]) -> bool {
        let quoted = || {
            let found = self.found.as_ref()?;
            Some(found.evidence.quoted.contains(&entries.last()?.row.id))
        };
        let works = || self.opening.cited.iter().flat_map(|cited| &cited.items);
        let paged = works().filter(|kept| kept.details.locator.is_some()).count();
        let likely = quoted() == Some(true) || paged > 0 && 2 * paged >= works().count();
        // One that was made without a page is repeated without.
        self.choices.always_add_page || likely && self.marked_again().is_none()
    }

    /// The page the row's highlight gives, unless a page was typed for it.
    fn proposed_page(&self, item: &ItemRef) -> Option<&Locator> {
        if self.passage_locations.contains_key(item) {
            return None;
        }
        let found = self.found.as_ref()?;
        if self.typed_locator(item).is_some() {
            return None;
        }
        if let Some(segment) = found.segments.iter().find(|segment| {
            segment.complete && segment.list.is_none() && segment.row.as_ref().is_some_and(|row| &row.id == item)
        }) {
            return segment.proposed.as_ref();
        }
        found.evidence.pages.get(item)
    }

    fn cited_details(&self, item: &ItemRef) -> PickerDetails {
        let mut details = self.typed_details(item);
        if details.locator.is_none() {
            details.locator = self.proposed_page(item).cloned();
        }
        details
    }

    /// Each page Ibis proposes on this screen: in the citation, or beside a row outside it.
    /// Pages the person typed are not here.
    fn proposed_pages(&self, citation: &[PickerEntry]) -> Vec<(ItemRef, Locator)> {
        let cited = |item: &ItemRef| citation.iter().any(|entry| &entry.row.id == item);
        let beside = self.rows().map(|row| &row.id).filter(|item| !cited(item));
        citation
            .iter()
            .filter_map(|entry| Some((&entry.row.id, self.proposed_in(entry)?)))
            .chain(beside.filter_map(|item| Some((item, self.proposed_page(item)?))))
            .map(|(item, page)| (item.clone(), page.clone()))
            .collect()
    }

    /// The page of a citation entry, when Ibis proposed it and nobody changed it since.
    fn proposed_in<'a>(&'a self, entry: &'a PickerEntry) -> Option<&'a Locator> {
        let proposed = if entry.added {
            self.added
                .iter()
                .find(|added| Some(added.occurrence) == entry.edit_target.occurrence)?
                .proposed
                .as_ref()
                .filter(|_| {
                    !self
                        .typed_for_added(&self.added)
                        .any(|(id, typed)| *id == entry.row.id && typed.locator.is_some())
                })
        } else {
            self.proposed_page(&entry.row.id)
        };
        entry.details.locator.as_ref().filter(|page| Some(*page) == proposed)
    }

    fn current_target(&self, target: &PickerEditTarget) -> bool {
        (self.passive_since.unwrap_or(self.revision)..=self.revision).contains(&target.revision)
            && self
                .pending()
                .get(target.index)
                .is_some_and(|entry| entry.row.id == target.item && entry.edit_target.occurrence == target.occurrence)
    }

    /// The citation as it stands: what was added, then each finished typed
    /// reference, then the highlighted one while a reference is being typed or
    /// the citation would otherwise be empty.
    pub(super) fn pending(&self) -> Vec<PickerEntry> {
        self.pending_decided().0
    }

    fn typed_best(&self, id: &ItemRef) -> bool {
        self.found
            .as_ref()
            .and_then(|found| found.segments.last())
            .filter(|segment| !segment.complete)
            .and_then(|segment| segment.row.as_ref())
            .is_some_and(|best| &best.id == id)
    }

    /// The pending citation, and whether it is decided: a highlighted row it
    /// cites is the person's choice or the engine's unambiguous best match for
    /// what is being typed.
    /// The count is how many pending references come from finished searches
    /// and pasted lists, independent of the row the person moves to.
    fn pending_decided(&self) -> (Vec<PickerEntry>, bool, usize) {
        let mut pending = self.pending_with(&self.added);
        self.stand_in(&mut pending.0);
        pending
    }

    fn pending_with(&self, added: &[Added]) -> (Vec<PickerEntry>, bool, usize) {
        let mut entries: Vec<_> = added
            .iter()
            .enumerate()
            .map(|(index, entry)| PickerEntry {
                locator_kind: locator_kind(&entry.row, &entry.details),
                row: entry.row.clone(),
                details: entry.details.clone(),
                added: true,
                edit_target: PickerEditTarget {
                    index,
                    item: entry.row.id.clone(),
                    revision: self.revision,
                    occurrence: Some(entry.occurrence),
                },
                note: None,
            })
            .collect();
        let has = |entries: &[PickerEntry], id: &ItemRef| entries.iter().any(|entry| &entry.row.id == id);
        let proposed = |index, row: &PickerRow, details| PickerEntry {
            locator_kind: locator_kind(row, &details),
            row: row.clone(),
            details,
            added: false,
            edit_target: PickerEditTarget {
                index,
                item: row.id.clone(),
                revision: self.revision,
                occurrence: None,
            },
            note: None,
        };
        let segments = self.found.iter().flat_map(|found| &found.segments);
        // A pasted list cites every reference it names, in order, wherever it was typed.
        for segment in segments.filter(|segment| segment.complete || segment.list.is_some()) {
            for row in segment
                .list
                .iter()
                .flatten()
                .chain(segment.row.as_ref().filter(|_| segment.complete))
            {
                if !has(&entries, &row.id) {
                    let locator = if segment.list.is_some() {
                        segment.locator.as_ref()
                    } else {
                        self.typed_locator(&row.id).or(segment.proposed.as_ref())
                    };
                    let details = PickerDetails {
                        locator: locator.cloned(),
                        prefix: segment.prefix.clone(),
                        ..PickerDetails::default()
                    };
                    entries.push(proposed(entries.len(), row, details));
                }
            }
        }
        for (id, typed) in self.typed_for_added(added) {
            if let Some(entry) = entries.iter_mut().find(|entry| &entry.row.id == id) {
                entry.details.locator = typed.locator.or(entry.details.locator.take());
                entry.details.prefix = typed.prefix.or(entry.details.prefix.take());
                entry.locator_kind = locator_kind(&entry.row, &entry.details);
            }
        }
        let typing = self
            .found
            .as_ref()
            .and_then(|found| found.segments.last())
            .is_some_and(|segment| !segment.complete && segment.list.is_none());
        let selection_start = entries.len();
        let mut decided = true;
        // A row chosen while nothing is being typed counts, after finished searches too.
        let chose_from_empty_search =
            self.typed.last().is_none_or(|typing| typing.text.trim().is_empty()) && self.chosen == self.highlight;
        if let Some(again) = self.marked_again().filter(|_| !self.blocked() && !self.marks_command()) {
            // The highlighted history row disappears as soon as the PDF is added.
            if added.is_empty() {
                decided = chose_from_empty_search && !self.highlight.as_ref().is_some_and(|id| self.unconfirmed(id));
                for (row, details, _) in &again.entries {
                    entries.push(proposed(entries.len(), row, details.clone()));
                }
            }
        } else if !self.blocked()
            && !self.marks_command()
            && (typing || entries.is_empty() || chose_from_empty_search)
            && let Some(row) = self
                .highlight
                .as_ref()
                .and_then(|id| self.rows().find(|row| &row.id == id))
        {
            // A tied search still needs a choice when its first paper is already cited.
            decided = !self.unconfirmed(&row.id) && (self.chosen.as_ref() == Some(&row.id) || self.typed_best(&row.id));
            if !has(&entries, &row.id) {
                entries.push(proposed(entries.len(), row, self.cited_details(&row.id)));
            }
        }
        let mut fixed = 0;
        let mut index = 0;
        entries.retain_mut(|entry| {
            if !entry.added && self.removed(&entry.row.id) {
                if self.highlight.as_ref() == Some(&entry.row.id) {
                    decided = true;
                }
                return false;
            }
            if !entry.added && entry.edit_target.index < selection_start {
                fixed += 1;
            }
            entry.edit_target.index = index;
            index += 1;
            true
        });
        (entries, decided, fixed)
    }

    /// A move made while the library is loading still names a visible row,
    /// even though the picker cannot prepare its citation yet.
    fn remember_typed_details(&mut self) {
        let Some(found) = self.found.as_ref().filter(|_| self.palette_input().is_none()) else {
            return;
        };
        let decided = self
            .highlight
            .as_ref()
            .is_some_and(|id| !self.unconfirmed(id) && (self.chosen.as_ref() == Some(id) || self.typed_best(id)));
        let pieces = self.typed.iter_mut().filter(|typing| !typing.text.trim().is_empty());
        for (typing, segment) in pieces.zip(&found.segments) {
            if typing.detailed_row.is_some()
                || segment.list.is_some()
                || (segment.locator.is_none() && segment.prefix.is_none())
            {
                continue;
            }
            let row = if segment.complete {
                segment.row.as_ref()
            } else {
                found
                    .sections
                    .iter()
                    .flat_map(|section| &section.rows)
                    .find(|row| self.highlight.as_ref() == Some(&row.id))
            };
            if let Some(row) = row
                && !typing.removed.contains(&row.id)
                && typing.details_for(&row.id)
            {
                typing.detailed_row = Some(DetailRow {
                    id: row.id.clone(),
                    cite: row.cite.clone(),
                    decided: segment.complete || decided,
                });
            }
        }
    }

    fn awaiting_choice(&self) -> bool {
        self.highlight.is_none() && self.typed.last().is_some_and(|typing| typing.detailed_row.is_some())
    }

    /// Something typed names no reference: nothing is cited or added until it does.
    pub(super) fn blocked(&self) -> bool {
        self.opening.loading()
            || self.awaiting_choice()
            || self
                .found
                .iter()
                .flat_map(|found| &found.segments)
                .any(|segment| segment.unresolved)
    }

    /// The format as the person has it, also where a reference can't be cited in it.
    fn chosen_format(&self) -> Option<String> {
        self.held
            .clone()
            .or_else(|| self.opening.document_format.map(str::to_owned))
            .or_else(|| self.scope.as_ref().and_then(|scope| scope.format.clone()))
            .filter(|format| !format.is_empty())
    }

    pub(super) fn format(&self) -> Option<String> {
        let format = self.chosen_format();
        if self
            .highlight
            .as_ref()
            .is_some_and(|item| item.library == crate::online::lookup_library())
            && format
                .as_deref()
                .and_then(outputs::find)
                .is_some_and(|entry| matches!(entry.output, OutputSpec::Key { .. }) && !entry.exports_records)
        {
            return Some(outputs::DEFAULT_STYLE.into());
        }
        format
    }

    /// References the library does not have: one looked up online, and those the
    /// document holds.
    pub(super) fn outside(&self) -> Option<Arc<Snapshot>> {
        let held = self
            .correction
            .as_ref()
            .and_then(super::correction::Correction::outside);
        match (self.online.lookup(), held) {
            (Some(found), Some(held)) => held.merged(found, |_| true).ok().map(Arc::new),
            (one, other) => one.or(other).cloned(),
        }
    }

    fn lookup_item(&self, item: &ItemRef) -> bool {
        self.online
            .lookup()
            .is_some_and(|snapshot| snapshot.get(item).is_some())
    }

    fn retain_supported_forms(&mut self) {
        if self.shares_references() {
            return;
        }
        let forms = self.forms();
        for entry in &mut self.added {
            entry.details.form = entry.details.form.filter(|form| forms.contains(form));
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
        format
            .as_deref()
            .and_then(outputs::find)
            .map(|output| output.forms.clone())
            .unwrap_or_default()
            .into_iter()
            // A field in a document has only these.
            .filter(|form| !self.corrects_field() || matches!(form, CitationForm::Normal | CitationForm::YearOnly))
            .collect()
    }

    fn can_keep_order(&self) -> bool {
        let format = self.format();
        format
            .as_deref()
            .and_then(outputs::find)
            .is_some_and(|output| matches!(output.output, OutputSpec::Csl { .. }))
    }

    fn reads_as(&self) -> Option<String> {
        let found = self.found.as_ref()?;
        let language = self.language;
        let current = found.segments.last().filter(|segment| !segment.complete);
        let mut parts: Vec<_> = found
            .hint
            .iter()
            .filter(|_| found.empty_search.is_none())
            .cloned()
            .collect();
        // A page the citation does not take must not read as if it did.
        if self
            .typed_segments()
            .any(|(id, segment)| !self.has_room(&self.added, id, segment.locator.as_ref(), segment.prefix.as_deref()))
        {
            let key = if self.can_repeat(self.format().as_deref()) {
                "picker-reference-already-added"
            } else {
                "picker-reference-has-page"
            };
            parts.push(crate::catalogue::say(language, key, &[]));
            return Some(parts.join(" · "));
        }
        if let Some(locator) = current.and_then(|segment| segment.locator.as_ref()) {
            let term = crate::catalogue::say(language, &catalogue::id("locator", locator.term), &[]);
            parts.push(crate::catalogue::say(
                language,
                "picker-native-read-locator",
                &[("term", &term), ("value", &locator.value)],
            ));
        }
        if let Some(prefix) = current.and_then(|segment| segment.prefix.as_ref()) {
            parts.push(crate::catalogue::say(
                language,
                "picker-native-read-prefix",
                &[("text", prefix)],
            ));
        }
        let finished = found.segments.iter().filter(|segment| segment.complete).count();
        if finished > 0 {
            parts.extend(catalogue::count_in(language, "picker-native-read-more", finished));
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn added_index(&self, item: &ItemRef, occurrence: Option<u64>) -> Option<usize> {
        self.added
            .iter()
            .position(|entry| entry.row.id == *item && occurrence.is_none_or(|id| id == entry.occurrence))
    }

    fn can_repeat(&self, format: Option<&str>) -> bool {
        use ibis_core::syntax::{FieldSupport, capabilities};

        self.opening.ready()
            && !self.is_editor()
            && !self.has_prepared_reference_list()
            && format
                .and_then(outputs::find)
                .is_some_and(|output| match &output.output {
                    OutputSpec::Csl { .. } => !output.entries,
                    key @ OutputSpec::Key { .. } => capabilities(key)
                        .is_ok_and(|caps| matches!(caps.locator, FieldSupport::Native | FieldSupport::Flattened)),
                    _ => false,
                })
    }

    fn remove_added(&mut self, index: usize) {
        self.waiting = None;
        self.redo = None;
        self.undo = Some(self.take_added(index));
    }

    fn take_added(&mut self, index: usize) -> PickerUndo {
        let entry = self.added.remove(index);
        let row = &entry.row;
        let pieces = self.typed.iter_mut().filter(|typing| !typing.text.trim().is_empty());
        for (typing, segment) in pieces.zip(self.found.iter().flat_map(|found| &found.segments)) {
            if segment.complete && segment.row.as_ref().is_some_and(|work| work.id == row.id)
                || segment.list.iter().flatten().any(|work| work.id == row.id)
            {
                typing.exclude(&row.id);
            }
        }
        if self.highlight.as_ref() == Some(&row.id)
            && let Some(typing) = self.typed.last_mut()
        {
            typing.exclude(&row.id);
        }
        let name = row.first_author.clone().unwrap_or_else(|| row.title.clone());
        let text = crate::catalogue::say(self.language, "undo-removed", &[("reference", &name)]);
        self.notices.set_removal(text, Instant::now());
        PickerUndo::Removal {
            index,
            entry: Box::new(entry),
        }
    }

    /// Alternate text for the currently shown state. One bounded cache per
    /// revision covers pointer and keyboard visits without issuing tickets.
    pub fn format_preview(
        &mut self,
        engine: &Engine,
        request: PickerFormatPreviewRequest,
    ) -> Result<PickerFormatPreviewResult, EngineError> {
        const CACHE_SIZE: usize = 16;
        let PickerFormatPreviewRequest { id, revision } = request;
        let output = outputs::find(&id)
            .filter(|output| !output.zotero_items)
            .ok_or(ErrorCode::BadInput)?;
        if self.revision != revision || !self.opening.ready() || self.asked_from_outside() || self.blocked() {
            return Ok(PickerFormatPreviewResult::default());
        }
        if let Some(preview) = self.format_previews.get(&id) {
            return Ok(preview.clone());
        }
        let entries = self.pending();
        let note = matches!(&output.output, OutputSpec::Csl { style }
            if crate::settings::custom_styles::resolve(style, None).map(|style| style.writes_notes()).unwrap_or(false));
        let show = |text, display| PickerPeekText {
            label: crate::catalogue::say(
                self.language,
                if note {
                    "picker-preview-note"
                } else {
                    "picker-peek-citation"
                },
                &[],
            ),
            text,
            display,
            html: None,
            rtf: None,
        };
        let mut preview = if entries.is_empty() {
            PickerFormatPreviewResult::default()
        } else if let Some(cached) = self.rendered.as_ref().filter(|cached| cached.format == id) {
            if let Ok(rendered) = &cached.result {
                PickerFormatPreviewResult {
                    citation: Some(show(rendered.shown.text.clone(), rendered.shown.display.clone())),
                    entry: rendered.shown.entry.clone(),
                    sample: None,
                }
            } else {
                PickerFormatPreviewResult::default()
            }
        } else {
            let mut draft = super::citation_draft(
                entries.iter().map(|entry| (&entry.row, &entry.details)),
                &id,
                self.pending_order() && entries.len() > 1,
            );
            draft.output_locale.clone_from(&self.choices.citation_locale);
            for item in &mut draft.items {
                item.form = item.form.filter(|form| output.forms.contains(form));
            }
            let citation = crate::citations::draft_request(draft)
                .ok()
                .and_then(|request| {
                    engine
                        .prepare_picker_citation(&request, self.online.lookup(), &Cancellation::default())
                        .ok()
                })
                .map(crate::PreparedCitation::into_result)
                .filter(|result| result.copy_content(entries.len()).is_some())
                .map(|result| show(result.text, result.display));
            let keep_order = self.pending_order();
            let entry = citation.as_ref().and_then(|citation| {
                super::bibliography(
                    engine,
                    &mut self.entries,
                    entries.iter().map(|entry| &entry.row),
                    &id,
                    keep_order,
                    self.choices.citation_locale.as_deref(),
                    self.language,
                    self.online.lookup(),
                )
                .map(|entry| entry.content)
                .filter(|entry| entry.text != citation.text)
            });
            PickerFormatPreviewResult {
                citation,
                entry,
                sample: None,
            }
        };
        if preview.citation.is_some() {
            preview.sample = Some(format_sample(
                &output.output,
                note,
                preview.entry.is_some(),
                self.language,
            ));
        }
        for line in [&mut preview.citation, &mut preview.entry].into_iter().flatten() {
            bound_format_preview(line);
        }
        if self.format_previews.len() >= CACHE_SIZE {
            self.format_previews.clear();
        }
        self.format_previews.insert(id, preview.clone());
        Ok(preview)
    }

    pub(super) fn state(&mut self, engine: &Engine) -> PickerState {
        if self
            .prepared_reference_list
            .as_ref()
            .is_some_and(|epoch| !self.app_reference_list().is_some_and(|list| list.is_current(epoch)))
        {
            self.delivered();
            let _ = self.search(engine);
        }
        self.expire_suggestion();
        if self.wake.is_none() {
            self.take_suggestion();
        }
        self.passive_since = None;
        self.revision += 1;
        self.format_previews.clear();
        self.peeks = peek::Peeks::default();
        self.keep_cited(engine);
        let language = self.language;
        let (mut entries, citation_decided, fixed) = self.pending_decided();
        self.remember_typed_details();
        // Remember draft order before the style arranges the preview.
        let proposed = enter::Pending::new(&entries, fixed, self.opening.loading());
        for entry in &mut entries {
            entry.note = entry.details.locator.as_ref().map(|locator| {
                let short = crate::catalogue::say(language, &catalogue::id("locator-short", locator.term), &[]);
                format!("{short} {}", locator.value)
            });
        }
        // A reviewed addition shows the key it will have. Nothing can deliver that before it is saved.
        let raw_format = self.chosen_format();
        let gets_key = raw_format
            .as_deref()
            .and_then(outputs::find)
            .is_some_and(|output| matches!(output.output, OutputSpec::Key { .. }) && !output.exports_records)
            && entries.iter().any(|entry| self.online.gets_key(&entry.row.id));
        let format = if gets_key { raw_format.clone() } else { self.format() };
        let keep_order = self.pending_order() && entries.len() > 1;
        let defer = std::mem::take(&mut self.defer_preview) && !self.practice;
        let mut pending = false;
        let (mut preview, render_problem) = match &format {
            Some(id) if outputs::find(id).is_none() && !self.blocked() => {
                self.rendered = None;
                engine.citations().invalidate(SessionId::PICKER);
                (
                    None,
                    Some(problem_status(
                        language,
                        PickerProblemKind::FormatUnavailable,
                        "reason-unknown-style",
                        None,
                        Some(PickerFix::ChooseFormat),
                        None,
                    )),
                )
            }
            Some(format) if !entries.is_empty() && !self.blocked() => {
                let wants_page = self.wants_page(&entries);
                let unchanged = self.rendered.as_ref().is_some_and(|cached| {
                    cached.format == *format
                        && cached.wants_page == wants_page
                        && cached.keep_order == keep_order
                        && cached.entries.len() == entries.len()
                        && cached.entries.iter().zip(&entries).all(|(before, after)| {
                            before.row.id == after.row.id
                                && before.row.cite == after.row.cite
                                && before.details == after.details
                        })
                });
                if !unchanged && defer {
                    // Rows first: no citation for these rows exists until the
                    // shell asks, so nothing earlier can be delivered for them.
                    self.rendered = None;
                    engine.citations().invalidate(SessionId::PICKER);
                    pending = true;
                } else if !unchanged {
                    let cited = self.picker_draft(
                        entries.iter().map(|entry| (&entry.row, &entry.details)),
                        format,
                        keep_order,
                    );
                    let outside = self.outside();
                    let result = preview(
                        engine,
                        &mut self.entries,
                        &entries,
                        cited,
                        format,
                        language,
                        outside.as_ref(),
                    );
                    let add_page = result.as_ref().ok().filter(|_| wants_page).and_then(|result| {
                        super::add_page::find(
                            engine,
                            &entries,
                            |items| self.picker_draft(items, format, keep_order),
                            &result.shown,
                            language,
                            outside.as_ref(),
                        )
                    });
                    let result = result.map_err(|problem| match problem.cause {
                        PickerProblemKind::NoCitationKey => self.offer_keys(engine, &entries, problem),
                        _ => problem,
                    });
                    self.rendered = Some(CachedPreview {
                        entries: entries.clone(),
                        format: format.clone(),
                        keep_order,
                        result,
                        wants_page,
                        add_page,
                    });
                }
                match self.rendered.as_ref().map(|cached| &cached.result) {
                    Some(Ok(rendered)) => (Some(rendered.shown.clone()), None),
                    Some(Err(problem)) => (None, Some(problem.clone())),
                    None => (None, None),
                }
            }
            _ => {
                // Nothing can be delivered now, so neither can a ticket shown
                // before, even one Start Over or a delivery already let go of.
                self.rendered = None;
                engine.citations().invalidate(SessionId::PICKER);
                (None, None)
            }
        };
        self.owes_preview = pending;
        // Targets and form requests still address the draft. Only the preview's
        // display nodes address the rows on screen.
        if let Some(shown) = &mut preview {
            let mut ranks = vec![usize::MAX; entries.len()];
            for (rank, owner) in shown.display.nodes.iter().filter_map(|node| node.item).enumerate() {
                if let Some(place) = ranks.get_mut(owner) {
                    *place = (*place).min(rank);
                }
            }
            if !keep_order && !ranks.contains(&usize::MAX) {
                entries.sort_by_key(|entry| ranks[entry.edit_target.index]);
                for (position, entry) in entries.iter().enumerate() {
                    ranks[entry.edit_target.index] = position;
                }
                for node in &mut shown.display.nodes {
                    node.item = node.item.and_then(|index| ranks.get(index).copied());
                }
            }
        } else if pending {
            let ranks: HashMap<_, _> = self
                .shown_order
                .iter()
                .enumerate()
                .map(|(i, (item, id))| ((item, *id), i))
                .collect();
            entries.sort_by_key(|entry| {
                ranks
                    .get(&(&entry.row.id, entry.edit_target.occurrence))
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        self.shown_order = entries
            .iter()
            .map(|entry| (entry.row.id.clone(), entry.edit_target.occurrence))
            .collect();
        let mut status: Vec<PickerStatus> = self.problem.iter().cloned().collect();
        if let Some(found) = &self.found {
            status.extend(found.status.iter().cloned());
        }
        if self.opening.ready() && self.awaiting_choice() && status.is_empty() {
            status.push(problem_status(
                language,
                PickerProblemKind::UnmatchedReference,
                "picker-native-unmatched-segment",
                Some(("query", &self.query)),
                Some(PickerFix::ClearSearch),
                None,
            ));
        }
        if self.opening.ready()
            && let Some(problem) = &self.opening.problem
            && !status.iter().any(|status| status.cause == problem.cause)
        {
            status.push(problem.clone());
        }
        let problem = render_problem.or_else(|| {
            status
                .iter()
                .find(|status| status.kind == PickerStatusKind::Citation)
                .cloned()
        });
        status.extend(self.screen_problem.iter().cloned());
        let shows_citation = preview.as_ref().is_some_and(|preview| {
            !preview.ticket.is_empty() && !preview.content_hash.is_empty() && !preview.text.is_empty()
        });
        // One of several works found is not cited before the person chooses it.
        let unchosen = entries
            .iter()
            .any(|entry| !entry.added && self.online.awaits_choice(&entry.row.id));
        let can_deliver = shows_citation && !gets_key && !unchosen;
        // Return saves the reviewed addition and cites it, in the format the person chose.
        let saves_and_cites = shows_citation
            && !self.practice
            && !self.word_pane()
            && self.online.reviews()
            && format == raw_format
            && entries.iter().any(|entry| self.lookup_item(&entry.row.id));
        // A pending citation is offered as deliverable: Return waits for it.
        let offers_delivery = can_deliver || pending && !unchosen;
        let input = self.palette_input().map(str::to_owned);
        let shares = self.shares_references();
        let mut delivery_plan = if self.is_editor() {
            super::delivery::editor_plan(language, self.is_docs())
        } else {
            super::delivery::plan(
                language,
                crate::SYSTEM,
                self.delivery_target(),
                if shares { None } else { self.delivery_refusal() },
                !(offers_delivery || saves_and_cites) || !self.can_paste_text(),
                shares,
            )
        };
        let writer = self.opening.writer_ready
            && self.opening.writer_binding != WriterBinding::Unverified
            && (self.choices.word_fields || self.corrects_field())
            && offers_delivery
            && !shares
            && !self.is_editor()
            && super::delivery::only_keys_refused(self.delivery_refusal());
        let prepared = preview.as_ref().and_then(|preview| {
            engine
                .citations()
                .prepared(SessionId::PICKER, &preview.ticket, &preview.content_hash)
                .ok()
        });
        // Not formatted yet, it already says what it will say then. Return looks again.
        let editable = if pending {
            use ibis_core::contract::CitationForm::{Normal, YearOnly};
            let fields = |entry: &PickerEntry| matches!(entry.details.form, None | Some(Normal | YearOnly));
            let style = format.as_deref().and_then(outputs::find);
            style.is_some_and(|style| matches!(style.output, OutputSpec::Csl { .. })) && entries.iter().all(fields)
        } else {
            prepared
                .as_ref()
                .is_some_and(|citation| citation.word_citation().is_some())
        };
        (self.promises_editable, self.writer_takes_it) = (false, false);
        if (writer
            || super::delivery::word_paste(
                &delivery_plan,
                self.opening.target_app.as_ref(),
                self.choices.word_fields,
            ))
            && editable
        {
            (self.promises_editable, self.writer_takes_it) = (true, writer);
            if writer {
                delivery_plan =
                    super::delivery::plan(language, crate::SYSTEM, self.delivery_target(), None, false, false);
            }
        }
        if self.corrects_field() || self.corrects() && delivery_plan.action == DeliveryAction::Paste {
            super::delivery::label_correction(&mut delivery_plan, language);
        } else if (offers_delivery || saves_and_cites) && entries.len() > 1 {
            super::delivery::label_several(&mut delivery_plan, entries.len(), language);
        }
        use ibis_core::destination::CopyReason;
        let copy = delivery_plan
            .reason
            .filter(|reason| {
                !matches!(
                    reason,
                    CopyReason::PasteOff
                        | CopyReason::NoTarget
                        | CopyReason::CopyOnly
                        | CopyReason::UnsupportedSystem
                        | CopyReason::Terminal
                        | CopyReason::RemoteDesktop
                        | CopyReason::VirtualMachine
                        | CopyReason::NonstandardShortcut
                )
            })
            .filter(|_| offers_delivery)
            .and(delivery_plan.recovery.as_ref())
            .map(|text| {
                notice::copy_notice(
                    text.clone(),
                    super::delivery::permission_fix(crate::SYSTEM, delivery_plan.reason),
                )
            });
        let library_notice = |cause| {
            status
                .iter()
                .find(|status| status.cause == cause)
                .cloned()
                .map(notice::problem)
        };
        // A Library that opened keeps its references when their file is gone.
        let reload = library_notice(PickerProblemKind::LibraryRefreshFailed)
            .or_else(|| library_notice(PickerProblemKind::LibraryMissing));
        // A setting offer waits for a calm moment: the empty picker before typing,
        // with no citation being built, so it never sits over results. A staged
        // update and a crash report are news, not offers, and show whenever no problem does.
        // Opening Actions over that empty picker keeps the offer, so its commands stay listed.
        let searched = if self.palette_open {
            &self.palette_source_query
        } else {
            &self.query
        };
        let calm = (input.is_none() || self.palette_open)
            && !self.practice
            && self.added.is_empty()
            && searched.trim().is_empty();
        let offers = self
            .notice_offers
            .iter()
            .filter_map(|prompt| {
                let text = match prompt {
                    NoticePrompt::OpenAtLogin if calm && self.notice_completed_deliveries >= 3 => {
                        crate::catalogue::say(language, "picker-native-login-offer", &[])
                    }
                    NoticePrompt::OpenAtLogin => return None,
                    NoticePrompt::RestartToUpdate => {
                        crate::catalogue::say(language, "picker-native-notice-restart", &[])
                    }
                    _ => return None,
                };
                Some((*prompt, notice::prompt(text, *prompt)))
            })
            // Each crash's report is offered until it is answered.
            .chain(
                self.notice_crash_report
                    .filter(|written| self.notice_memory.crash_report_is_new(*written))
                    .map(|_| {
                        let text = crate::catalogue::say(language, "picker-native-notice-crash", &[]);
                        (
                            NoticePrompt::CrashReport,
                            notice::prompt(text, NoticePrompt::CrashReport),
                        )
                    }),
            )
            .collect();
        // Between searches the library can be checked even with a citation in progress.
        let between_searches = !self.practice
            && input.is_none()
            && self.query.is_empty()
            && !self.word_pane()
            && !self.online.reviews()
            && self.suggestion_card.is_none()
            && self.suggestion_read.is_none();
        let warnings = between_searches
            .then(|| library_notice(PickerProblemKind::LibraryWarnings))
            .flatten();
        let quiet = between_searches && self.added.is_empty();
        let teach_keys = quiet
            && self.opening.ready()
            && self.choices.show_tips
            && self.notice_opening.teach_keys(&self.notice_memory);
        let tip = self
            .notice_tip
            .as_ref()
            .filter(|_| self.choices.show_tips)
            .map(|(prompt, text)| (*prompt, notice::prompt(text.clone(), *prompt)))
            .or_else(|| {
                if !quiet || teach_keys || warnings.is_some() || !self.choices.show_tips {
                    return None;
                }
                let prompt = self.notice_memory.daily_tip(notice::today(SystemTime::now()))?;
                if prompt == NoticePrompt::CommandsTip && !self.choices.commands_in_search {
                    return None;
                }
                let (_, id, command) = notice::TIPS.iter().find(|(tip, ..)| *tip == prompt)?;
                Some((prompt, notice::tip(catalogue::say(language, id, &[]), prompt, *command)))
            });
        let online = self.offered_online(engine);
        let notice_query = if input.is_some() {
            &self.palette_source_query
        } else {
            &self.query
        };
        let now = Instant::now();
        let assistant = self
            .assistant_notice
            .as_ref()
            .filter(|notice| {
                notice
                    .assistant_output
                    .as_ref()
                    .is_some_and(|output| self.can_review_output(output.kind))
            })
            .cloned();
        let project_reference = self.project_reference.as_ref().filter(|_| !self.practice);
        let assistant = project_reference
            .map(notice::project_reference)
            .or(assistant)
            .or_else(|| {
                if self.practice {
                    return None;
                }
                notice::ai_additions(language, self.additions.as_ref()?.awaiting_confirmation())
            });
        let card = self.offers_lookup_on_card(&online);
        // While the question to go online stands, it says so itself.
        let disclosure = (online.contains(&PickerActionId::LookupOnline) || self.awaiting_lookup_consent())
            .then(|| self.disclosure(engine))
            .flatten();
        let sends = disclosure
            .as_ref()
            .filter(|_| !self.awaiting_lookup_consent())
            .map(crate::online::Disclosure::token);
        let lookup = sends
            .as_deref()
            .filter(|_| {
                input.is_none()
                    && self.opening.ready()
                    && !self.word_pane()
                    && self.added.is_empty()
                    && self
                        .found
                        .as_ref()
                        .is_some_and(|found| found.near && found.segments.len() == 1)
                    && !self.query.trim_start().starts_with('-')
            })
            .filter(|_| crate::online::lookup_input::offers_row(engine, &self.query))
            .and(disclosure.as_ref())
            .map(|line| line.say(language, "picker-look-sends", &[]));
        // With no match, the card or the marked row has the same line and button.
        let online_notice = input
            .is_none()
            .then(|| {
                self.online.notice(
                    language,
                    &online,
                    sends.as_deref().filter(|_| !card && lookup.is_none()),
                    disclosure.as_ref(),
                )
            })
            .flatten();
        // The line answers what the person just did; the library's message can wait.
        let waits = online_notice.is_some() && self.online.waits();
        let mut notice = self.notice_opening.project(
            NoticeProjection {
                loading: (self.opening.loading() && self.rows().next().is_some())
                    .then(|| notice::remark(crate::catalogue::say(language, "delight-loading", &[]))),
                library_ready: self.opening.ready(),
                reload: reload.filter(|_| !waits),
                screen_problem: self
                    .not_taken
                    .as_ref()
                    .or(self.screen_problem.as_ref())
                    .cloned()
                    .map(notice::problem),
                online: online_notice,
                undo: self.notices.undo(now),
                ordinary: NoticeCandidates {
                    problem: problem.clone().map(notice::problem),
                    copy: copy.or_else(|| self.notices.receipt(now)),
                    // What Return would leave out matters more than where the draft came from.
                    resumed: self.notices.resumed(now).filter(|_| self.missing.is_empty()),
                    remark: self.notices.remark(now).or_else(|| {
                        // It stands as long as it is true: these won't be in what Return inserts.
                        (!self.missing.is_empty())
                            .then(|| catalogue::count_in(language, "picker-citation-missing", self.missing.len()))
                            .flatten()
                            .map(notice::remark)
                    }),
                    assistant,
                    offers,
                    tip,
                },
                warnings,
                query: notice_query,
            },
            &self.notice_memory,
        );
        self.notices.shown(notice.as_mut().filter(|_| input.is_none()), now);
        if let Some(notice) = notice.as_mut() {
            notice.opening = match &self.project_reference {
                Some(open) if notice.prompt == Some(NoticePrompt::ProjectReference) => crate::additions::message(open),
                _ => self.notice_generation,
            };
            notice::resolve_action_label(notice, language);
            // Ask for another screen even if the person leaves the search untouched.
            if notice.command == Some(PickerActionId::OpenSource) && self.waiting_for_zotero() {
                notice.remaining_ms = Some(3000);
            }
        }
        let links = input
            .as_deref()
            .map(|input| {
                let (_, page) = palette::page_input(input);
                let highlight = self.reference_target().map(|row| row.id.clone());
                let page = page
                    .zip(highlight.as_ref())
                    .map(|(page, item)| self.file_page(engine, item, page));
                palette::Links::for_reference(engine, highlight.as_ref(), page, &Cancellation::default())
            })
            .unwrap_or_default();
        let snapshot = engine.snapshot().ok();
        let quick_look = self.quick_look_available(engine);
        let placeholder = (input.is_some() || lookup.is_some())
            .then(|| self.placeholder())
            .flatten();
        let mut screen = ScreenInput {
            language,
            library: self.opening.library.as_ref(),
            library_problem: self.opening.problem.as_ref().or(self.problem.as_ref()),
            library_problem_detail: self.opening.problem_detail.as_deref(),
            practice: self.practice,
            practice_words: self.practice_words.as_deref().unwrap_or("shannon"),
            presentation: &self.presentation,
            delivery_plan,
            placeholder: placeholder.as_ref().map(|mark| mark.label(language)),
            reference_list_bibtex: self.reference_list_kind() == Some(ReferenceListKind::Bibtex),
            reference_list: self.reference_list(engine).map(|list| {
                let plan = super::delivery::plan(
                    language,
                    crate::SYSTEM,
                    self.delivery_target(),
                    self.delivery_refusal(),
                    !self.can_paste_text(),
                    false,
                );
                (list.items.len(), plan)
            }),
            target_app: self.opening.target_app.as_ref().map(|app| app.id.as_str()),
            query: &self.query,
            sends: sends.as_deref(),
            disclosure: disclosure.as_ref(),
            question: self.question(disclosure.as_ref()),
            has_rows: input.is_some() || self.rows().next().is_some(),
            hidden: self.found.as_ref().and_then(|found| found.hidden.as_ref()),
            palette: input.is_some(),
            clipboard_available: !self.practice
                && !self.asked_from_outside()
                && !self.word_pane()
                && self.reference_query().is_empty(),
            open_reference: !self.practice && (self.reference_target().is_some() || self.typed_link().is_some()),
            open_at_page: links.page.is_some(),
            quick_look,
            reveal_in_zotero: links.zotero.is_some(),
            library_empty: snapshot.as_ref().is_some_and(|snapshot| {
                !snapshot
                    .objects()
                    .iter()
                    .any(|object| matches!(object.object, ibis_core::contract::LibraryObject::Record(_)))
            }),
            keep_order: self.keep_order,
            reference: self.reference_target(),
            focused: problem
                .as_ref()
                .and_then(|status| status.occurrence)
                .or(self.focused_occurrence)
                .and_then(|id| entries.iter().find(|entry| entry.edit_target.occurrence == Some(id)))
                .map(|entry| &entry.edit_target),
            entries: &entries,
            can_keep_order: self.can_keep_order(),
            can_undo: self.can_undo(),
            can_redo: self.redo.is_some(),
            // The highlighted row alone is nothing the person built.
            has_draft: self.has_draft(),
            has_last_citation: self.has_last_citation,
            scope: self.scope.as_ref(),
            format: format.as_deref(),
            held: self.held.is_some(),
            can_choose_manuscript: self.can_choose_manuscript(),
            document_format: self.opening.document_format.is_some(),
            can_deliver: offers_delivery,
            can_copy_entry: can_deliver
                && self
                    .rendered
                    .as_ref()
                    .and_then(|cached| cached.result.as_ref().ok())
                    .is_some_and(|rendered| rendered.bibliography.is_some()),
            notice: notice.as_ref(),
            citation_problem: problem.as_ref(),
            keys: &self.choices.keys,
            reader_keys: &self.choices.reader_keys,
            online: &online,
            key_offer: self.key_offer().as_ref(),
            sort: self.sort,
            text_size: self.choices.text_size,
            surface: &self.surface,
            size: self.choices.picker_size,
        }
        .screen();
        if let Some(empty) = screen.empty.as_mut()
            && matches!(empty.kind, PickerEmptyKind::NoMatches)
            && let Some(message) = self.found.as_ref().and_then(|found| found.empty_search.as_ref())
        {
            empty.title.clone_from(message);
            empty.detail = (sends.as_ref())
                .and(disclosure.as_ref())
                .map(|line| line.say(language, "picker-online-sends", &[]));
        }
        self.notice_prompt = notice.as_ref().and_then(|notice| notice.prompt);
        let mut sections = self
            .found
            .as_ref()
            .map(|found| found.sections.clone())
            .unwrap_or_default();
        let mut reads_as = self.palette_feedback.clone().or_else(|| self.reads_as());
        let mut count_label = self.found.as_ref().and_then(|found| found.count_label.clone());
        let mut highlight = self.highlight.clone();
        let palette = input.as_deref().map(|input| {
            let actions = palette::actions(&screen, input, language);
            let rows = self.list_commands(&actions, &links, screen.row_menu_target.as_ref());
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
                .map(|(action, ..)| *action);
            reads_as = if rows.is_empty() {
                Some(crate::catalogue::say(language, "palette-no-actions", &[]))
            } else {
                actions
                    .get(selected)
                    .and_then(|action| action.refusal.as_ref())
                    .map(|refusal| refusal.text.clone())
            };
            let commands = palette::sections(&actions, rows, input, language);
            count_label = None;
            PickerPalette {
                action,
                about: self.reference_target().map(|row| row.title.clone()),
                behind: self.headed(std::mem::replace(&mut sections, commands)),
                marked: self.highlight.clone(),
            }
        });
        if palette.is_some() {
            for section in &mut sections {
                section.heading = section.title.is_some();
            }
        } else {
            sections = self.headed(sections);
            if let Some(commands) = self.commands_below(&mut screen, language, lookup) {
                sections.push(commands);
            }
            if self.marks_command() {
                highlight = self.palette_highlight.clone();
                screen.enter_action = Some(PickerEnterAction::RunPalette);
                if self.rows().next().is_none() {
                    // A lookup answers a search with zero results. A named command has no count.
                    screen.empty = None;
                    if !self.palette_rows.first().is_some_and(|id| self.lookup_row(id)) {
                        count_label = None;
                    }
                }
                reads_as = screen
                    .lookup_line
                    .as_ref()
                    .and_then(|_| self.found.as_ref()?.empty_search.clone());
            }
        }
        if palette.is_none() && screen.search_prompt.is_some() {
            if !self.word_pane() && self.opening.ready() && !self.practice && !self.online.waits() {
                screen.scope_suggestions = engine.picker_scopes(&self.query);
            }
            screen.chosen_label = (!self.added.is_empty())
                .then(|| catalogue::count_in(language, "picker-chosen-count", self.added.len()).unwrap_or_default());
            screen.repeat_reference = (!self.added.is_empty() && self.can_repeat(format.as_deref()))
                .then(|| crate::catalogue::say(language, "picker-native-repeat-reference", &[]));
            if screen.scope_suggestions.is_some() {
                screen.empty = None;
                reads_as = None;
            } else {
                screen.filters = filter_tokens(&self.query)
                    .filter(|token| token.finished)
                    .map(|token| {
                        let label = super::filters::label(engine, language, &token);
                        PickerFilter {
                            start: token.start,
                            remove: crate::catalogue::say(language, "picker-remove-filter", &[("filter", &label)]),
                            label,
                        }
                    })
                    .collect();
            }
            screen.sort = self.sort;
            screen.sort_options = screen
                .actions
                .iter()
                .filter_map(|action| match super::commands::command(action.id).run {
                    super::commands::Run::Sort(value, id) => Some((value, id)),
                    _ => None,
                })
                .map(|(value, id)| PickerSortOption {
                    value,
                    label: crate::catalogue::say(language, id, &[]),
                })
                .collect();
        }
        if palette.is_none() {
            let cite_label = saves_and_cites.then(|| {
                let action = if screen.delivery_plan.action == DeliveryAction::Copy {
                    "picker-online-save-and-copy"
                } else {
                    "picker-online-save-and-cite"
                };
                let action = crate::catalogue::say(language, action, &[]);
                if entries.len() == 1 {
                    return action;
                }
                let several = &[("action", action.as_str())];
                catalogue::count_with(language, "picker-bar-several", entries.len(), several).unwrap_or(action)
            });
            screen.addition = self.online.addition(language, &screen.actions, cite_label);
            if !self.opening.ready() && self.online.has_lookup() {
                // The lookup replaces the library card, including its Return action.
                screen.empty = None;
                screen.show_action_row = offers_delivery;
                screen.enter_action = offers_delivery.then_some(PickerEnterAction::Deliver);
            }
            if screen
                .addition
                .as_ref()
                .is_some_and(|addition| addition.review.is_some())
            {
                screen.enter_action = Some(PickerEnterAction::ConfirmAddition);
            }
        }
        if palette.is_none() && !self.practice && self.opening.ready() {
            screen.row_menus = self.row_menus(engine, &sections, &screen.actions, &entries);
            if !self.added.is_empty() {
                screen.tokens = entries
                    .iter()
                    .filter(|entry| entry.added || Some(&entry.row.id) == self.highlight.as_ref())
                    .map(|entry| PickerCitationToken {
                        item: entry.row.id.clone(),
                        label: citation_token_label(
                            &entry.row,
                            snapshot
                                .as_ref()
                                .and_then(|snapshot| match &snapshot.get(&entry.row.id)?.object {
                                    LibraryObject::Record(record) => Some(record),
                                    _ => None,
                                }),
                            language,
                        ),
                        locator: entry.note.clone(),
                        added: entry.added,
                    })
                    .collect();
            }
        }
        if highlight.as_ref().is_some_and(|id| self.placeholder_row(id)) {
            reads_as = Some(catalogue::say(language, "picker-placeholder-fill", &[]));
        }
        screen.sections = sections;
        let keyed = preview
            .as_ref()
            .filter(|_| gets_key || unchosen)
            .map(|preview| PickerShownPreview {
                text: preview.text.clone(),
                display: preview.display.clone(),
            });
        screen.preview = (can_deliver && screen.show_action_row).then_some(preview).flatten();
        screen.preview_pending = pending && screen.show_action_row;
        screen.replaces = (screen.preview.as_ref()).and_then(|preview| self.replaces(&preview.text));
        if let Some(preview) = &screen.preview
            && self
                .receipt_loss
                .as_ref()
                .is_none_or(|(ticket, _)| *ticket != preview.ticket)
            && let Some(citation) = prepared.as_deref()
        {
            screen.left_out = notice::left_out(language, citation, self.promises_editable || self.word_pane());
        }
        screen.add_page = self
            .rendered
            .as_ref()
            .filter(|_| screen.preview.is_some())
            .and_then(|cached| {
                let mut add_page = cached.add_page.clone()?;
                let entry = entries
                    .iter()
                    .find(|entry| entry.edit_target.index == add_page.target.index)?;
                add_page.target = entry.edit_target.clone();
                Some(add_page)
            });
        if let Some(shown) = &screen.preview {
            self.last_shown = Some(ShownPreview {
                preview: PickerShownPreview {
                    text: shown.text.clone(),
                    display: shown.display.clone(),
                },
                pages: entries
                    .iter()
                    .filter_map(|entry| Some((entry.row.id.clone(), entry.details.locator.clone()?)))
                    .collect(),
            });
        } else if !screen.preview_pending {
            self.last_shown = None;
        }
        screen.shown_preview = if screen.preview_pending {
            self.last_shown.as_ref().map(|shown| shown.preview.clone())
        } else {
            keyed
        };
        screen.notice = if palette.is_some() { None } else { notice };
        if teach_keys
            && palette.is_none()
            && screen.search_prompt.is_some()
            && screen.notice.is_none()
            && reads_as.is_none()
            && screen.empty.as_ref().is_none_or(|empty| empty.primary.is_none())
        {
            self.notice_opening.offer_keys();
            let id = if crate::SYSTEM == ibis_core::destination::System::Macos {
                "picker-first-return"
            } else {
                "picker-first-enter"
            };
            screen.empty_search_hint = Some(PickerSearchHint {
                opening: self.notice_generation,
                text: catalogue::say(language, id, &[]),
            });
        }
        // Read off the finished screen: a command or a suggestion can take the card's place.
        let on_card = screen.empty.as_ref().is_some_and(|empty| {
            let actions = [&empty.primary, &empty.secondary];
            let offers = |action: &&PickerAction| action.id == PickerActionId::LookupOnline;
            matches!(empty.kind, PickerEmptyKind::NoMatches)
                && empty.detail.is_some()
                && actions.into_iter().flatten().any(|action| offers(&action))
        });
        let in_message = screen
            .notice
            .as_ref()
            .is_some_and(|notice| waits && notice.command == Some(PickerActionId::LookupOnline));
        self.online.shown = sends.filter(|_| on_card || in_message || screen.lookup_line.is_some());
        screen.lookup_sends.clone_from(&self.online.shown);
        // Every system and the Word pane decide what adds from this one rule.
        if palette.is_none() && (self.practice || self.opening.ready()) {
            screen.add_key = crate::keys::default_chords(PickerActionId::Toggle, crate::SYSTEM).pop();
            screen.can_add = !self.blocked()
                && !self.marks_command()
                && entries.iter().any(|entry| {
                    !entry.added || (highlight.as_ref() == Some(&entry.row.id) && !self.query.trim().is_empty())
                });
        }
        let added = entries.iter().filter(|entry| entry.added).count();
        let added_label = (added > 1)
            .then(|| crate::catalogue::count_in(language, "picker-native-reference-count", added))
            .flatten();
        for entry in &entries {
            self.shown_works.remember(
                &entry.row.id,
                crate::service::verification::ConfirmedWork::shown(&entry.row),
            );
        }
        let state = PickerState {
            announcement: None,
            revision: self.revision,
            query: self.query.clone(),
            query_set: false,
            query_selected: self.query_offered && !self.query.is_empty(),
            kept_seconds: (self.dismissed_at.is_some()).then_some(ibis_core::contract::PICKER_DRAFT_RETENTION_SECONDS),
            screen,
            resumed: self.resumed.clone(),
            count_label,
            added_label,
            highlight,
            suggestion: self.suggestion_card.as_ref().map(|card| card.shown.clone()),
            suggestion_pending: self.suggestion_read.is_some(),
            reads_as,
            palette,
            effect: None,
            citation: entries,
            citation_decided,
            deliver: None,
            keep_order,
            can_keep_order: self.can_keep_order(),
            can_undo: self.can_undo(),
            can_redo: self.redo.is_some(),
            format_scope: self.scope.clone(),
            format,
            format_held: self.held.is_some(),
            forms: if self.is_editor() { Vec::new() } else { self.forms() },
            status,
        };
        self.note_shown(&state, proposed, placeholder);
        state
    }
}

/// Films, songs and broadcasts are cited by time and laws by section; the rest start at a page.
fn locator_kind(row: &PickerRow, details: &PickerDetails) -> LocatorTerm {
    if let Some(locator) = &details.locator {
        return locator.term;
    }
    match row.item_type.as_deref() {
        Some("broadcast" | "motion_picture" | "song") => LocatorTerm::Timestamp,
        Some("legislation" | "regulation") => LocatorTerm::Section,
        _ => LocatorTerm::Page,
    }
}

fn citation_token_label(row: &PickerRow, record: Option<&Record>, language: Language) -> String {
    let authors = record.map(|record| record.summary().authors).unwrap_or_default();
    let name = match authors.as_slice() {
        [author] if !author.others => author.short.clone(),
        [first, last] if !first.others && !last.others => crate::catalogue::say(
            language,
            "picker-token-two-authors",
            &[("first", &first.short), ("last", &last.short)],
        ),
        [first, ..] if !first.others => {
            crate::catalogue::say(language, "picker-native-author-others", &[("author", &first.short)])
        }
        _ => row.first_author.clone().unwrap_or_else(|| row.title.clone()),
    };
    let name = ibis_core::summary::capped(&name, 32);
    match &row.year {
        Some(year) => format!("{name} {year}"),
        None => name,
    }
}

/// The sample page's words: an invented sentence, and the heading the style's
/// kind of bibliography usually takes.
fn format_sample(output: &OutputSpec, note: bool, entry: bool, language: Language) -> PickerFormatSample {
    let style = match output {
        OutputSpec::Csl { style } => Some(style.as_str()),
        _ => None,
    };
    let heading = entry.then(|| crate::service::bibliography_heading(style, note, language));
    PickerFormatSample {
        before: crate::catalogue::say(language, "picker-sample-sentence", &[]),
        after: crate::catalogue::say(language, "picker-sample-sentence-end", &[]),
        note_mark: note.then(|| "1".to_owned()),
        heading,
        hanging_indent: entry
            && style.is_some_and(|style| {
                crate::settings::custom_styles::resolve(style, None)
                    .map(|style| style.hangs_entries())
                    .unwrap_or(false)
            }),
    }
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

fn moved(rows: &[ItemRef], highlight: Option<&ItemRef>, step: i32) -> Option<ItemRef> {
    let current = highlight.and_then(|id| rows.iter().position(|row| row == id));
    moved_index(rows.len(), current, step).map(|i| rows[i].clone())
}

pub(crate) fn moved_index(count: usize, current: Option<usize>, step: i32) -> Option<usize> {
    let last = count.checked_sub(1)? as i64;
    let current = current.map_or(if step > 0 { -1 } else { 0 }, |index| index as i64);
    Some((current + i64::from(step)).clamp(0, last) as usize)
}

pub(super) const QUERY_LIMIT: usize = 64 * 1024;

/// Whether a typed query is short enough to search.
pub(crate) fn accepts_query(query: &str) -> bool {
    query.len() <= QUERY_LIMIT
}

#[cfg(test)]
mod passage_tests {
    use crate::picker::tests::{act, bird_passages, bird_picker, indexed_birds, library, session};
    use serde_json::json;

    #[test]
    fn an_unchanged_pdf_check_keeps_the_passage_on_screen() {
        let (_home, engine) = indexed_birds("Nesting gulls shelter from winter storms.");
        let mut picker = bird_picker(&engine);
        let shown = bird_passages(&mut picker, &engine);
        let paper = shown.screen.references().next().unwrap();
        let generation = picker.found.as_ref().unwrap().generation.unwrap();

        // The reader was checking this generation and has now finished.
        picker.early = Some(generation);
        assert!(picker.search_late(&engine).is_none());
        assert!(picker.early.is_none());
        assert!(picker.passage_deadline().is_none());
        assert!(picker.rows().any(|row| row.id == paper.id));
        assert!(picker.passage_locations.contains_key(&paper.id));
        assert_eq!(picker.revision, shown.revision);

        // The same words can still have a different status to show.
        picker.early = Some(generation);
        picker.found.as_mut().unwrap().hint = Some("Still reading".into());
        assert!(picker.search_late(&engine).is_some());
        assert!(picker.passage_deadline().is_some());
    }

    #[test]
    fn a_page_typed_before_a_late_redraw_is_kept() {
        let (_dir, engine) = library(vec![json!({"id":"atlas","title":"Invented Atlas","type":"book"})]);
        let mut picker = session(&engine, "apa");
        let shown = act(&mut picker, &engine, json!({"intent":"type","query":"invented atlas"}));
        picker.early = Some(1);
        picker.found.as_mut().unwrap().hint = Some("Still reading".into());
        assert!(picker.search_late(&engine).is_some());
        let typed = act(
            &mut picker,
            &engine,
            json!({"intent":"details", "target":shown.citation[0].edit_target, "keep_search":true,
                "details":{"locator":{"term":"page","value":"2"}}}),
        );
        assert!(typed.citation[0].added);
        assert_eq!(typed.citation[0].details.locator.as_ref().unwrap().value, "2");
    }

    #[test]
    fn a_late_passage_follows_existing_matches_and_precedes_commands_without_moving_the_mark() {
        let (_dir, engine) = library(vec![
            json!({"id":"book","title":"Settings of a Quiet Valley","type":"book"}),
            json!({"id":"other","title":"Northern Coast","type":"book"}),
        ]);
        let mut picker = session(&engine, "apa");
        let coast = act(&mut picker, &engine, json!({"intent":"type","query":"coast"}))
            .highlight
            .unwrap();
        let first = act(&mut picker, &engine, json!({"intent":"type","query":"settings"}));
        let snapshot = engine.snapshot().unwrap();
        let row = ibis_core::search::ClosestPassage {
            item: coast.clone(),
            attachment: "file".into(),
            near_page: Some(12),
            sentence: "The settings of the harbour.".into(),
        };
        let late = picker.append_passages(&engine, &snapshot, vec![row]).unwrap();
        assert_eq!(late.highlight, first.highlight);
        let rows: Vec<_> = late.screen.sections.iter().flat_map(|s| &s.rows).collect();
        assert_eq!(Some(&rows[0].id), first.highlight.as_ref());
        assert_eq!(rows[1].id, coast);
        assert!(rows[1].match_reasons.iter().any(|s| s == "near page 12"));
        assert!(rows[2].command.is_some());
    }
}
