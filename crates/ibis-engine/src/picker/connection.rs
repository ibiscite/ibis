//! One native shell's picker connection: the engine answers each turn of the
//! shell method table. The transport frames requests and replies, holds the
//! delivery fence and bounds the acknowledgement; it knows nothing of turns.
mod acting;
mod citation;
mod delivering;
mod document;
mod history;
mod library;
mod opening;

use super::LibraryRead as Library;
use super::announcements::Change;
use super::correction::{Correcting, Here};
pub use super::delivery::held_effect;
use super::editors::{self, Attached, Editors};
use super::watches;
use super::{
    Drafts, PdfPlaces, PickerDraft, PickerPractice, PickerResume, PickerSession, WriterBinding, assistant, delivery,
};
use crate::citations::SessionId;
use crate::diagnostics::{self, Problems};
use crate::method::{ShellMethod, ShellRow, shell_methods};
use crate::recents::{CitationCapture, DocumentScope, List, RecentGroup, SessionReferences};
use crate::settings::{self, Owner};
use crate::{Cancellation, Engine, PreparedFileReload};
use delivering::Delivered;
pub(in crate::picker) use document::DocumentLibrary;
pub use history::Histories;
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::events::Event;
use ibis_core::contract::picker::*;
use ibis_core::contract::system_actions::{RecentAction, SystemAction, SystemActionResult, SystemCitation};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, Language};
use ibis_core::destination::{AppId, CopyReason, System};
use ibis_os::file_io::{Admission, Error as WorkerError};
use ibis_os::sync::MutexExt;
pub use library::{Checks, LibraryCompletion, current_library};
use library::{Found, Loading};
pub(crate) use library::{LibrarySession, Publication, Selection};
use opening::Opening;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// What every connection of one engine process shares.
pub struct Services<'a> {
    /// A fresh engine over the process's shared caches.
    pub engine: &'a (dyn Fn() -> Result<Engine, EngineError> + Sync),
    /// The one settings owner of a settings file.
    pub settings: &'a (dyn Fn(PathBuf) -> Arc<Owner> + Sync),
    /// Recent citations, one list per settings file.
    pub histories: &'a Histories,
    /// The latest refusals, for the diagnostics report.
    pub problems: &'a Problems,
    /// Shared read limits and immutable Zotero publications.
    pub checks: &'a Checks,
    /// Wake the ordered stream even when no picker turn is in flight.
    pub wake_changes: Arc<dyn Fn() + Send + Sync>,
    /// Submit a completed library opening to the ordered stream.
    pub library_changed: Arc<dyn Fn(LibraryCompletion) + Send + Sync>,
}

/// Who answers a connection, and whether its delivery may paste.
pub enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { paste: bool },
    /// The warm daemon. A delivery turn holds `turn`, so a drain waits for
    /// the shell's acknowledgement. A delivery may paste only when `unfenced`
    /// is given and says the shell holds the delivery fence; with no fence
    /// the connection copies only.
    Warm {
        turn: &'a Mutex<()>,
        draining: &'a AtomicBool,
        unfenced: Option<&'a (dyn Fn() -> io::Result<bool> + Sync)>,
        editors: &'a OnceLock<Arc<Editors>>,
    },
}

impl Access<'_> {
    fn permits_paste(&self) -> bool {
        match self {
            Self::Private { paste } => *paste,
            Self::Warm { unfenced, .. } => unfenced.is_some(),
        }
    }
}

/// How a turn ended.
pub enum Turned {
    /// The reply to send.
    Reply(Result<Value, ShellError>),
    /// A delivery whose grant went out through `grant`; nothing more to send.
    Delivered,
    /// The engine is draining: end the connection without a reply.
    Draining,
}

/// One shell's picker session and the settings profile it reads.
pub struct Connection<'a> {
    services: Services<'a>,
    access: Access<'a>,
    settings: PathBuf,
    changes: Option<Arc<crate::events::Subscription>>,
    engine: Engine,
    selection: Option<Selection>,
    /// When the last look at the open source that succeeded began. None while
    /// only an earlier read's copy is open.
    looked: Option<SystemTime>,
    retained_failure: Option<EngineError>,
    /// The window was asked to come back and look whether Zotero can be read again.
    look_again: bool,
    /// For Settings: the last library read apart from the one open here, as
    /// a reference count or the reason the read failed. A failed open or a
    /// replacement Settings validated sets it; a successful open clears it.
    checked: Option<(settings::LibrarySetting, Result<usize, Option<ErrorReason>>)>,
    target: Option<AppId>,
    target_identity: Option<String>,
    history_document: Option<PickerHistoryDocument>,
    writer_binding: WriterBinding,
    pending_document: Option<(DocumentLibrary, library::Loaded)>,
    active_document: Option<DocumentLibrary>,
    _history_files: Option<watches::Files>,
    site: Option<AppId>,
    session: PickerSession,
    /// The citation at the cursor, until the library is there to open it with.
    here: Option<Here>,
    /// The first revision of the opening that may still hear what is at the cursor.
    asks_here: Option<u64>,
    pending: Option<(Instant, Delivered)>,
    /// Typing and moving answer with the rows; the citation follows (`rows_first`).
    rows_first: bool,
    /// A citation formatted by `send_preview`, for the next drain.
    pushed: Option<PickerState>,
    home: crate::home::Session,
    /// Whose last known references the Library window shows.
    last_known: Option<Selection>,
    /// What the window's rows come from changed since its last overview.
    rows_changed: bool,
    /// The last check read something out of date and has to read again.
    retired: bool,
    preview: crate::preview::shell::Shell,
    preview_picker_open: bool,
    spotlight: crate::system_actions::Spotlight,
    practice: Option<PickerPractice>,
    /// The sample references, kept while the practice sheet changes style.
    samples: Option<Engine>,
    /// The language the shell speaks: the one it named in `picker/hello`, else
    /// the one it last opened in, else English. Every word of a turn uses it.
    language: Language,
    /// Whether the shell named its language in `picker/hello`, after which
    /// the connection keeps that language and refuses another.
    greeted: bool,
    drafts: Drafts,
    /// The library the session's citation belongs to: the one last asked for, also when it could not be read.
    citing: Option<settings::LibrarySetting>,
    /// Citations that wait for the library they were collected in, and since when.
    waiting: Vec<(Option<settings::LibrarySetting>, PickerResume, SystemTime)>,
    /// The Word pane keeps its citation on this connection only.
    memory_only_draft: bool,
    /// The citation last saved to `picker-draft.json`, and when, so typing
    /// alone writes nothing until the saved copy nears its expiry. None
    /// writes at the next turn.
    saved: Option<(PickerDraft, Instant)>,
    /// The check an opening started on the open library, still running or done.
    check: Option<(Cancellation, JoinHandle<()>)>,
    /// When a check may next read this whole Zotero selection again.
    next_full: Option<Instant>,
    /// What the last check found and when it began, not yet taken up.
    found: Arc<Mutex<Option<(SystemTime, Found)>>>,
    /// The library an opening still waits for.
    loading: Option<Loading>,
    editors: Arc<Editors>,
    editor: Option<editors::Request>,
    editor_listener: Option<Attached>,
    /// The citation this connection asked for, for a Google document.
    asked: Option<editors::Asked>,
    last_delivery: Option<delivery::Granted>,
    /// A copy can be replaced while its confirmation travels back to the picker.
    confirming_copy: Option<(DeliveryId, PickerResume)>,
    ai_files: Option<watches::Files>,
    ai_dirty: Arc<AtomicBool>,
    library_files: Option<watches::Files>,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        if let Some((changes, owner)) = self.quote_desktop() {
            owner.quotes.recover_lock().detach(changes);
        }
        self.stop_check();
        self.stop_loading();
        self.leave_editor();
        self.keep_editor_citation();
    }
}

impl<'a> Connection<'a> {
    /// A connection reading that settings file, with its drafts and recent
    /// citations beside it.
    pub fn new(services: Services<'a>, access: Access<'a>, settings: PathBuf) -> Result<Self, EngineError> {
        let create = || Editors::new((services.settings)(settings.clone()));
        let editors = match &access {
            Access::Warm { editors, .. } => editors.get_or_init(create).clone(),
            Access::Private { .. } => create(),
        };
        Ok(Self {
            editors,
            engine: (services.engine)()?.with_online_settings(settings.clone()),
            services,
            changes: None,
            access,
            drafts: Drafts::beside(&settings),
            citing: None,
            waiting: Vec::new(),
            memory_only_draft: false,
            settings,
            selection: None,
            looked: None,
            retained_failure: None,
            look_again: false,
            checked: None,
            target: None,
            target_identity: None,
            history_document: None,
            writer_binding: WriterBinding::Ordinary,
            pending_document: None,
            active_document: None,
            _history_files: None,
            site: None,
            session: PickerSession::default(),
            pending: None,
            rows_first: false,
            pushed: None,
            home: crate::home::Session::default(),
            last_known: None,
            rows_changed: false,
            retired: false,
            preview: Default::default(),
            preview_picker_open: false,
            spotlight: crate::system_actions::Spotlight::default(),
            practice: None,
            samples: None,
            language: Language::default(),
            greeted: false,
            saved: None,
            check: None,
            next_full: None,
            found: Arc::default(),
            here: None,
            asks_here: None,
            loading: None,
            editor: None,
            editor_listener: None,
            asked: None,
            last_delivery: None,
            confirming_copy: None,
            ai_files: None,
            ai_dirty: Arc::default(),
            library_files: None,
        })
    }

    /// The last reply left its citation pending and this shell listens for
    /// changes, so `send_preview` is due once the shell stops sending.
    pub fn owes_preview(&self) -> bool {
        self.changes.is_some() && self.practice.is_none() && self.session.owes_preview
    }

    /// Format the pending citation and queue it with the other changes.
    pub fn send_preview(&mut self) {
        self.session.owes_preview = false;
        let _speaking = crate::catalogue::speak(self.language);
        self.pushed = self.act_announced(PickerIntent::Preview).ok();
    }

    fn quote_desktop(&self) -> Option<(&Arc<crate::events::Subscription>, &Owner)> {
        self.editor_listener.as_ref()?;
        Some((self.changes.as_ref()?, self.preview.quote_owner.as_deref()?))
    }

    /// The next idle turn to withdraw a clue, expire an offer or look for a passage.
    pub fn suggestion_deadline(&self) -> Option<Instant> {
        self.changes.as_ref()?;
        let quote = self
            .quote_desktop()
            .and_then(|(changes, owner)| owner.quotes.recover_lock().deadline(changes));
        self.session
            .suggestion_deadline()
            .into_iter()
            .chain(self.session.passage_deadline())
            .chain(quote)
            .min()
    }

    pub fn drain_changes(&mut self) -> std::collections::VecDeque<ibis_core::contract::events::Change> {
        use ibis_core::contract::{events::Event, preview::PreviewReply};
        if self.changes.is_none() {
            return Default::default();
        }
        let _speaking = crate::catalogue::speak(self.language);
        self.check_history();
        let mut events = Vec::new();
        if let Some(mut state) = self.session.search_late(&self.engine) {
            self.session
                .announcements
                .update(&mut state, Change::Edit, self.language);
            self.pushed = Some(state);
        }
        if let Some(state) = self.pushed.take() {
            events.push((state.revision, Event::Picker { state: Arc::new(state) }));
        }
        if let Some((revision, suggestion)) = self.session.take_suggestion() {
            events.push((revision, Event::Suggestion { suggestion }));
        }
        if let Some(changes) = &self.changes
            && let Some(path) = self.home.outdated(changes)
        {
            events.push((0, Event::Document { path }));
        }
        for include_pdf in [false, true] {
            if let Some((revision, item, mut peek)) = self.session.take_peek(include_pdf) {
                self.show_peek_history(&item, &mut peek);
                events.push((
                    revision,
                    Event::Peek {
                        item,
                        include_pdf,
                        peek: Arc::new(peek),
                    },
                ));
            }
        }
        for job in self.preview.ready() {
            let reply = self
                .preview_turn(true, |shell, mut cx| shell.finish(job, &mut cx))
                .unwrap_or_else(|error| PreviewReply::Failure {
                    title: String::new(),
                    message: crate::catalogue::message_in(
                        self.language,
                        &error.recovery_info().message,
                        crate::catalogue::Audience::App,
                    ),
                    no_pdf: false,
                    retry: false,
                    recovery: None,
                });
            if matches!(reply, PreviewReply::Started { .. }) {
                continue;
            }
            events.push((
                job,
                Event::Preview {
                    job,
                    reply: Arc::new(reply),
                },
            ));
        }
        if let Some((changes, owner)) = self.quote_desktop()
            && let Some(event) = owner.quotes.recover_lock().change(changes, owner)
        {
            events.push((0, event));
        }
        let mut pending = self
            .changes
            .as_ref()
            .map(|changes| changes.drain_workers(events))
            .unwrap_or_default();
        if self.ai_files.is_some() {
            let settings = pending.iter().any(|c| matches!(c.event, Event::Settings { .. }));
            if settings {
                self.editors.refresh();
            }
            if self.ai_dirty.swap(false, Ordering::AcqRel) || settings {
                self.refresh_additions();
                if let Some(changes) = &self.changes {
                    pending.extend(changes.drain());
                }
            }
        }
        pending
    }

    fn preview_turn(
        &mut self,
        settings: bool,
        run: impl FnOnce(
            &mut crate::preview::shell::Shell,
            crate::preview::shell::Context<'_>,
        ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError>,
    ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError> {
        use ibis_core::contract::preview::{PreviewEffect, PreviewReply};
        let places = self.check_history().then(|| PdfPlaces::beside(&self.settings));
        let saved = settings.then(|| self.owner().view());
        let chosen = saved.as_ref().and_then(|s| s.cites().ok());
        let library = chosen.and_then(|s| s.chosen().cloned());
        let loaded = self.source().is_some();
        let profile = chosen.and_then(|s| s.device.zotero_profile.clone());
        let link_source = if self.preview_picker_open {
            self.loading
                .as_ref()
                .map(|pending| &pending.selection)
                .or(self.selection.as_ref())
                .cloned()
        } else {
            chosen
                .and_then(|s| s.chosen().cloned())
                .map(|source| Selection::new(source, chosen))
        };
        let cx = crate::preview::shell::Context {
            links: self.services.checks.session(link_source),
            settings: &self.settings,
            engine: &self.engine,
            picker: self.preview_picker_open.then_some(&mut self.session),
            places,
            library,
            loaded,
            profile,
            output: chosen.map(|settings| crate::format::choose(settings, None).output),
            output_locale: chosen.and_then(|s| s.portable.citation_locale.clone()),
        };

        let result = run(&mut self.preview, cx);
        if matches!(
            result,
            Ok(PreviewReply::Effect {
                value: PreviewEffect::Added { .. },
                ..
            })
        ) {
            self.keep();
        }
        result
    }

    /// A refusal as the shell receives it, in words of the picker's language.
    pub fn refusal(&self, error: EngineError) -> ShellError {
        refusal(self.language, error)
    }

    /// A direct send asks permission before the final native grant.
    pub fn answer(
        &mut self,
        method: ShellMethod,
        params: &Value,
        until: Instant,
        grant: impl FnMut(&PickerDeliverResult) -> io::Result<DeliveryAck>,
    ) -> io::Result<Turned> {
        // Every word in this turn is in the shell's language, whatever the
        // process's: Settings, notices and refusals included.
        let _speaking = crate::catalogue::speak(self.language);
        // Practice holds the session apart from any library until an opening.
        if self.practice.is_some()
            && !matches!(
                method,
                ShellMethod::Hello
                    | ShellMethod::Open
                    | ShellMethod::PracticeOpen
                    | ShellMethod::Practice
                    | ShellMethod::PracticePaper
                    | ShellMethod::WelcomeStep
            )
        {
            return Ok(Turned::Reply(Err(self.refusal(ErrorCode::Usage.into()))));
        }
        let places = self.check_history().then(|| PdfPlaces::beside(&self.settings));
        self.session.set_pdf_places(places);
        if !matches!(method, ShellMethod::DeliveryReceipt) {
            self.confirming_copy = None;
        }
        // A refusal is kept for diagnostics once, where it is made.
        let mut noted = false;
        #[deny(unreachable_patterns)]
        let result = match method {
            ShellMethod::Hello => answer::<shell_methods::Hello>(params, |request| {
                let _speaking = self.speak_as(request.language)?;
                self.greeted = true;
                Ok(PickerHelloResult {
                    language: self.language,
                })
            }),
            ShellMethod::ChangesSubscribe => answer::<shell_methods::ChangesSubscribe>(params, |request| {
                if let Some(changes) = &self.changes {
                    return Ok(changes.snapshot());
                }
                let owner = self.owner();
                let changes = Arc::new(owner.subscribe(request.resume, self.services.wake_changes.clone())?);
                if request.desktop {
                    let dirty = self.ai_dirty.clone();
                    let wake = self.services.wake_changes.clone();
                    self.ai_files = Some(watches::Files::additions(move || {
                        if !dirty.swap(true, Ordering::AcqRel) {
                            wake();
                        }
                    }));
                    if matches!(self.access, Access::Warm { .. }) {
                        owner.quotes.recover_lock().attach(&changes);
                    }
                    self.editor_listener = Some(self.editors.attach(&changes));
                    owner.updates.listen(&owner, &changes);
                    owner.additions.listen(&changes, self.language);
                }
                let wake = self.services.wake_changes.clone();
                let history = self.history();
                if let Some(mut files) = watches::Files::libraries(move || {
                    history.dirty.store(true, Ordering::Release);
                    wake();
                }) {
                    files.bind([crate::recents::file(&self.settings)], false);
                    self._history_files = Some(files);
                }
                self.session.wake = Some(self.services.wake_changes.clone());
                if matches!(self.access, Access::Warm { .. }) {
                    self.preview.quote_owner = Some(owner);
                }
                self.preview.subscribe(self.services.wake_changes.clone());
                self.changes = Some(changes.clone());
                self.refresh_additions();
                Ok(changes.snapshot())
            }),
            ShellMethod::CapturePolicy => answer::<shell_methods::CapturePolicy>(params, |request| {
                super::capture_policy(&request, &self.settings)
            }),
            ShellMethod::Pick => answer::<shell_methods::Pick>(params, |request| Ok(self.pick(&request))),
            ShellMethod::WriteLookup => answer::<shell_methods::WriteLookup>(params, |request| {
                delivery::resolve_write(
                    &self.settings,
                    request,
                    self.language,
                    &self.owner().view().settings.portable,
                )
            }),
            ShellMethod::DeliveryReceipt => answer::<shell_methods::DeliveryReceipt>(params, |mut request| {
                // Only the very next turn can take back this exact copy. Never repeat the write.
                if self.last_delivery.is_none()
                    && request.effect == delivery::CLIPBOARD_CHANGED
                    && request.word.is_none()
                    && let Some((_, resume)) = self.confirming_copy.take_if(|(id, _)| *id == request.delivery)
                {
                    self.session.restore_copy(&self.engine, resume)?;
                    self.keep();
                    let mut receipt = delivery::clipboard_changed(self.language);
                    self.session.set_receipt(&mut receipt);
                    return Ok(receipt);
                }
                let grant = self.last_delivery.as_ref().ok_or(ErrorCode::BadInput)?;
                grant.validate(&mut request)?;
                let delivery::Granted { id, expected, .. } = grant;
                if self.pending.as_ref().is_some_and(|(until, _)| Instant::now() >= *until) {
                    return Err(ErrorCode::TimedOut.into());
                }
                // A refusal or direct send already settled at the grant.
                if !matches!(expected, delivery::Expected::Refused(_) | delivery::Expected::Sent(..)) {
                    let outcome = crate::delivered::Deliveries::beside(&self.settings)
                        .finish(id, request.effect)
                        .map_err(|_| ErrorCode::SourceUnavailable)?;
                    let ack = if let Some((_, mut delivered)) = self.pending.take() {
                        let owed = delivered.owed.take();
                        match request.effect {
                            DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {} => {
                                if let Some(owed) = owed {
                                    owed.failed();
                                }
                                self.session.forget_preview();
                            }
                            DeliveryEffect::Unknown { .. } => {
                                self.citation_left(delivered.library, delivered.corrected);
                            }
                            _ => {
                                if let Some(owed) = owed {
                                    owed.arrived();
                                }
                                let (library, corrected) = (delivered.library.clone(), delivered.corrected);
                                self.record_delivery(delivered);
                                self.citation_left(library, corrected);
                            }
                        }
                        DeliveryAck::Held
                    } else {
                        DeliveryAck::Written
                    };
                    if let Some(changes) = &self.changes {
                        changes.delivery(Some(ack), outcome);
                    }
                }
                let grant = self.last_delivery.take().ok_or(ErrorCode::BadInput)?;
                if !matches!(request.effect, DeliveryEffect::Copied { .. }) {
                    self.confirming_copy = None;
                }
                let mut receipt = grant.finish(request, &self.owner().view().settings.portable);
                self.session.set_receipt(&mut receipt);
                Ok(receipt)
            }),
            ShellMethod::Bib => answer::<shell_methods::Bib>(params, |request| {
                let change = self.home.change(request)?;
                let result = change
                    .engine
                    .as_ref()
                    .unwrap_or(&self.engine)
                    .bib(&change.request, &Cancellation::default())?;
                if let Some(outcome) = result.outcome(&change.request) {
                    self.record_write(outcome)?;
                }
                Ok(self.home.changed(change, result))
            }),
            ShellMethod::ProjectUndo => answer::<shell_methods::ProjectUndo>(params, |request| {
                let store = crate::write::Proposals::beside(&self.settings);
                let project = self.owner().additions.offers(&request.undo);
                let offer = crate::write::change::offer(&store, &request.undo).filter(|_| project.is_some());
                // The Library may have taken it back already.
                let gone = offer.is_none();
                let result = match offer {
                    Some(offer) => self
                        .engine
                        .undo_change(&self.settings, &offer, &Cancellation::default()),
                    None => Err(crate::write::WriteProblem::Changed.into()),
                };
                let project = project.unwrap_or_default();
                let undone = result.is_ok();
                if undone || gone {
                    self.owner().additions.undone(&request.undo);
                }
                let mutation = match &result {
                    Ok(_) => crate::ProjectMutation::Undone,
                    Err(error) => crate::ProjectMutation::Refused {
                        problem: error.problem().clone(),
                    },
                };
                if let Some(outcome) = mutation.outcome(request.undo.as_str()) {
                    self.record_write(outcome)?;
                }
                let message = match result {
                    Ok(_) => crate::catalogue::say(request.language, "picker-project-undone", &[("project", &project)]),
                    Err(error) => {
                        let problem: ibis_core::contract::Problem = error.into();
                        crate::catalogue::message_in(
                            request.language,
                            &problem.info.message,
                            crate::catalogue::Audience::App,
                        )
                    }
                };
                Ok(ProjectUndoResult { undone, message })
            }),
            ShellMethod::ProjectDecide => answer::<shell_methods::ProjectDecide>(params, |request| {
                Ok(ProjectDecideResult {
                    query: self.owner().additions.decide(&request.id, request.decision)?,
                })
            }),
            ShellMethod::Open => answer::<shell_methods::Open>(params, |request| {
                if let Some(changes) = &self.changes {
                    changes.clear_opening();
                }
                let result = self.open(request)?;
                self.preview_picker_open = true;
                Ok(result)
            }),
            ShellMethod::LibraryWatch => {
                answer::<shell_methods::LibraryWatch>(params, |request| self.watch_libraries(request.after))
            }
            ShellMethod::WelcomeStep => {
                answer::<shell_methods::WelcomeStep>(params, |request| Ok(settings::welcome::step(request)))
            }
            ShellMethod::PracticeOpen => {
                answer::<shell_methods::PracticeOpen>(params, |request| self.open_practice(request))
            }
            ShellMethod::Practice => answer::<shell_methods::Practice>(params, |request| {
                self.practice.as_mut().ok_or(ErrorCode::BadInput)?.act(request)
            }),
            ShellMethod::PracticePaper => answer::<shell_methods::PracticePaper>(params, |request| {
                let samples = match &self.samples {
                    Some(samples) => samples,
                    None => self.samples.insert(super::practice::samples()?),
                };
                super::practice::paper(samples, request)
            }),
            ShellMethod::Act => answer::<shell_methods::Act>(params, |intent| self.act_announced(intent)),
            ShellMethod::Format => answer::<shell_methods::Format>(params, |_| {
                let mut state = self.read_format()?;
                // The shell now shows what is really there. What is pressed on that means it.
                if self.session.refused.take().is_some() {
                    self.session.retire_presses(&state);
                }
                self.session
                    .announcements
                    .update(&mut state, Change::Refresh, self.language);
                Ok(state)
            }),
            ShellMethod::FormatMenu => answer::<shell_methods::FormatMenu>(params, |request| self.format_menu(request)),
            ShellMethod::FormatPreview => answer::<shell_methods::FormatPreview>(params, |request| {
                self.session.format_preview(&self.engine, request)
            }),
            ShellMethod::WhyFormat => {
                answer::<shell_methods::WhyFormat>(params, |request| self.session.why_format(&self.engine, request))
            }
            ShellMethod::Peek => answer::<shell_methods::Peek>(params, |request| {
                let item = request.item.clone();
                let mut reply = self.session.peek(&self.engine, request)?;
                if !reply.pending {
                    self.show_peek_history(&item, &mut reply);
                }
                Ok(reply)
            }),
            ShellMethod::Place => answer::<shell_methods::Place>(params, |request| Ok(super::layout::place(&request))),
            ShellMethod::Drag => {
                answer::<shell_methods::Drag>(params, |request| self.session.drag(&self.engine, request))
            }
            ShellMethod::PreviewOpen
            | ShellMethod::PreviewPage
            | ShellMethod::PreviewOutline
            | ShellMethod::PreviewTile
            | ShellMethod::PreviewRelease
            | ShellMethod::PreviewText
            | ShellMethod::PreviewFind
            | ShellMethod::PreviewGoTo
            | ShellMethod::PreviewSelect
            | ShellMethod::PreviewAct
            | ShellMethod::PreviewLink
            | ShellMethod::PreviewPlace
            | ShellMethod::PreviewHighlights
            | ShellMethod::PreviewClose
            | ShellMethod::PreviewCancel
            | ShellMethod::PreviewKeys
            | ShellMethod::PreviewWords => self
                .preview_turn(
                    matches!(method, ShellMethod::PreviewOpen | ShellMethod::PreviewAct),
                    |shell, cx| shell.call(method, params.clone(), cx),
                )
                .map(|reply| serde_json::json!(reply)),
            ShellMethod::ChangeFormat => answer::<shell_methods::ChangeFormat>(params, |request| {
                let mut state = self.change_format(request)?;
                self.session
                    .announcements
                    .update(&mut state, Change::Refresh, self.language);
                Ok(state)
            }),
            ShellMethod::Forms => answer::<shell_methods::Forms>(params, |request| {
                super::forms(&self.engine, request, Cancellation::default()).map_err(|error| {
                    self.services.problems.note(method.as_str(), error.problem());
                    noted = true;
                    ErrorCode::Cancelled.into()
                })
            }),
            ShellMethod::SettingsRead => {
                answer::<shell_methods::SettingsRead>(params, |request| self.read_settings(request))
            }
            ShellMethod::SettingsWatch => answer::<shell_methods::SettingsWatch>(params, |request| {
                use ibis_core::contract::settings::{SettingsReadRequest, SettingsWatchResult};
                let generation = self.watch(&self.owner().changes().settings, request.after, method);
                let snapshot = (generation != request.after)
                    .then(|| self.read_settings(SettingsReadRequest::Read {}))
                    .transpose()?;
                Ok(SettingsWatchResult { generation, snapshot })
            }),
            ShellMethod::SettingsChange => answer::<shell_methods::SettingsChange>(params, |request| {
                use ibis_core::contract::settings::{SettingsChangeRequest, SettingsEntryPurpose};
                // Secret entry and removal never reach the settings owner or its history.
                let account = match &request {
                    // An address is a library choice, saved with Undo like any other.
                    SettingsChangeRequest::Enter {
                        purpose: SettingsEntryPurpose::SharedBib,
                        ..
                    } => None,
                    SettingsChangeRequest::Enter { purpose, text } => Some((*purpose, Some(text.as_str()))),
                    SettingsChangeRequest::ForgetAccount { purpose } => Some((*purpose, None)),
                    _ => None,
                };
                if let Some((purpose, value)) = account {
                    self.engine.change_account(purpose, value)?;
                    return self.read_settings(ibis_core::contract::settings::SettingsReadRequest::Read {});
                }
                if let SettingsChangeRequest::AskZotero {} = &request {
                    // The Settings window opens no library of its own.
                    current_library((self.services.engine)()?, &self.settings, &Cancellation::default())?
                        .ask_zotero()?;
                    return self.read_settings(ibis_core::contract::settings::SettingsReadRequest::Read {});
                }
                if let SettingsChangeRequest::SyncZoteroWeb {} = &request {
                    let read = || {
                        settings::native::read_settings(
                            ibis_core::contract::settings::SettingsReadRequest::Read {},
                            &self.owner(),
                            self.opened().as_ref(),
                        )
                    };
                    let chosen: Vec<crate::settings::WebLibrary> = read()?
                        .zotero_web
                        .iter()
                        .filter_map(|library| library.parse().ok())
                        .collect();
                    if chosen.is_empty() {
                        return Err(ErrorCode::BadInput.into());
                    }
                    // A failed sync keeps the copies; the page says why.
                    match self
                        .engine
                        .open_zotero_web(Some(&chosen), true, &Cancellation::default())
                    {
                        Err(error) if error.code == ErrorCode::Cancelled => return Err(error),
                        _ => return read(),
                    }
                }
                let clear_history = matches!(request, SettingsChangeRequest::ClearHistory {});
                let endpoint_change = matches!(
                    request,
                    SettingsChangeRequest::SetEditorEndpoint { .. }
                        | SettingsChangeRequest::ResetPage {
                            page: ibis_core::contract::settings::SettingsPageId::Editors
                        }
                );
                let engine = self.services.engine;
                let mut checked = None;
                let opened = self.opened();
                let edit = || {
                    settings::native::change_settings(request, &self.owner(), opened.as_ref(), |library, saved| {
                        // Validate a replacement off to the side so the current picker ticket stays usable.
                        let choice = Selection::new(library.clone(), Some(saved));
                        let engine = choice.configure(engine()?.with_online_settings(self.settings.clone()));
                        let profile = choice.profile.as_deref();
                        let cancel = Cancellation::default();
                        let mut folder_without_pdfs = false;
                        if let settings::LibrarySetting::Bibtex(path) = library {
                            let candidate = path.clone();
                            let folder = ibis_sources::inspect_io(move || candidate.is_dir())
                                .ok_or(ErrorCode::SourceUnavailable)?;
                            if folder {
                                let proposals = crate::write::Proposals::beside(&self.settings);
                                let kept = crate::write::Kept::gather(|skip| {
                                    engine.keep_folder(&proposals, path, skip, &cancel)
                                })
                                .map_err(|error| error.category())?;
                                folder_without_pdfs = kept.kept == 0 && kept.retried.is_empty() && !kept.cut_short;
                            }
                        }
                        // Choosing an address is the request to fetch it, and nothing is saved unless it reads.
                        let opened = match library {
                            settings::LibrarySetting::SharedBib(bib) => {
                                engine.fetch_shared_bib(bib, &cancel).map(|_| ())
                            }
                            _ => super::open_library(&engine, library, false, profile, &cancel),
                        };
                        if let Err(error) = opened {
                            if folder_without_pdfs && error.reason == Some(ErrorReason::MissingFile) {
                                return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::UnknownFormat));
                            }
                            return Err(error);
                        }
                        let (snapshot, _) = engine.health()?;
                        let references = crate::health::counts(&snapshot).values().sum();
                        checked = Some((library.clone(), Ok(references)));
                        Ok(references)
                    })
                };
                let (mut saved, endpoint) = if endpoint_change {
                    self.editors.change(edit)?
                } else {
                    (edit()?, self.editors.status())
                };
                saved.editor_endpoint = endpoint;
                let history = self.history();
                if clear_history {
                    history.forget().map_err(|_| ErrorCode::SourceUnavailable)?;
                }
                self.check_history();
                if checked.is_some() {
                    self.checked = checked;
                }
                // A changed key, size or row detail reaches the open picker's next reply.
                // A changed format does not: the shown preview stops delivering, as for any
                // format chosen in Settings while the picker is open.
                if let Ok(settings) = self.owner().read().cites() {
                    self.session
                        .set_choices(&self.engine, settings.portable.picker_choices());
                    // GTK checks focus and consent at delivery. Other shells
                    // capture their paste policy when opening the picker.
                    if crate::SYSTEM == System::Linux {
                        let refusal = self.opening_paste_refusal(settings.portable.paste());
                        let writer = delivery::writer_ready(self.target.as_ref(), settings.portable.paste);
                        self.session.set_paste_refusal(refusal, writer);
                    }
                }
                saved.recent_copies = history.recent_copies(&self.settings);
                self.session.has_last_citation = !saved.recent_copies.is_empty();
                Ok(saved)
            }),
            ShellMethod::SettingsSearch => {
                answer::<shell_methods::SettingsSearch>(params, |request| Ok(settings::declaration::search(&request)))
            }
            ShellMethod::SettingsAi => answer::<shell_methods::SettingsAi>(params, |_| {
                let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                self.ai_settings(crate::agent_apps::settings(&home))
            }),
            ShellMethod::SettingsAiChange => answer::<shell_methods::SettingsAiChange>(params, |request| {
                let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                self.ai_settings(crate::agent_apps::change_settings(&home, &self.settings, request)?)
            }),
            ShellMethod::SystemAction => answer::<shell_methods::SystemAction>(params, |request| {
                if let SystemAction::Recent { copy } = &request.action {
                    self.copy_recent(request.file, copy)
                } else {
                    crate::system_actions::perform(request, &self.settings, self.services.engine, &mut self.spotlight)
                }
            }),
            ShellMethod::Integration => answer::<shell_methods::Integration>(params, |request| {
                // Writer's extension is built in this turn, including its menu and messages.
                let _speaking = self.speak_as(request.language)?;
                crate::system_actions::integration(request, &(self.services.settings)(self.settings.clone()))
            }),
            ShellMethod::Maintenance => answer::<shell_methods::Maintenance>(params, crate::system_actions::maintain),
            ShellMethod::SystemReferenceChange => answer::<shell_methods::SystemReferenceChange>(params, |request| {
                use ibis_core::contract::system_actions::{AiAdditionDecision as Decision, SystemReferenceChange};
                let refresh = matches!(
                    request,
                    SystemReferenceChange::AuthorizeZoteroAdds {} | SystemReferenceChange::ReviewAiAddition { .. }
                );
                let proposal = match &request {
                    SystemReferenceChange::ReviewAiAddition {
                        decision:
                            Decision::Add { id }
                            | Decision::Remove { id }
                            | Decision::ApplyEdit { id, .. }
                            | Decision::UndoEdit { id },
                    } => Some(id.clone()),
                    _ => None,
                };
                let result = crate::system_actions::change_reference(request, &self.settings, self.services.engine);
                if refresh && result.is_ok() {
                    self.read_additions();
                }
                if let Some(id) = proposal
                    && let Ok(proposal) = crate::write::Proposals::beside(&self.settings).get(&id)
                    && let Some(outcome) = proposal.outcome()
                {
                    self.record_write(outcome)?;
                }
                result
            }),
            ShellMethod::SpotlightChange => answer::<shell_methods::SpotlightChange>(params, |request| {
                crate::system_actions::change_spotlight(request, &self.owner(), self.services.engine)
            }),
            ShellMethod::ShortcutsChange => answer::<shell_methods::ShortcutsChange>(params, |request| {
                crate::system_actions::change_shortcuts(request, &self.owner(), self.services.engine)
            }),
            ShellMethod::Updates => {
                answer::<shell_methods::Updates>(params, |request| crate::updates::answer(request, &self.owner()))
            }
            ShellMethod::SettingsFile => {
                answer::<shell_methods::SettingsFile>(params, |_request| settings::native::settings_file(&self.owner()))
            }
            ShellMethod::SettingsDetail => answer::<shell_methods::SettingsDetail>(params, |request| {
                let saved = settings::native::read_settings(
                    ibis_core::contract::settings::SettingsReadRequest::Read {},
                    &self.owner(),
                    self.opened().as_ref(),
                )?;
                let recent = self
                    .history()
                    .formats
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                settings::detail::read(request, saved, &recent, &self.engine, || {
                    let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                    self.ai_settings(crate::agent_apps::settings(&home))
                })
            }),
            ShellMethod::SettingsCatalogue => {
                answer::<shell_methods::SettingsCatalogue>(params, settings::native::settings_catalogue)
            }
            ShellMethod::SettingsLicences => answer::<shell_methods::SettingsLicences>(params, crate::about::licences),
            ShellMethod::SettingsImport => answer::<shell_methods::SettingsImport>(params, |request| {
                settings::native::settings_backup(request, &self.owner(), true)
            }),
            ShellMethod::SettingsExport => answer::<shell_methods::SettingsExport>(params, |request| {
                settings::native::settings_backup(request, &self.owner(), false)
            }),
            ShellMethod::WelcomeLookup => answer::<shell_methods::WelcomeLookup>(params, |request| {
                if !self
                    .owner()
                    .read()
                    .cites()
                    .is_ok_and(|saved| saved.portable.online_actions())
                {
                    return Err(crate::online::off());
                }
                let identifier = ibis_core::identifier::public_doi(&request.doi).ok_or(ErrorCode::BadInput)?;
                let answer = crate::online::lookup(
                    &self.engine,
                    crate::online::LookupRequest {
                        related: None,
                        identifier,
                        pdf: None,
                        cff: None,
                        style: None,
                    },
                    &Cancellation::default(),
                )?;
                Ok(ibis_core::contract::settings::WelcomeLookupResult {
                    citation: answer.data.found.ok_or_else(crate::online::not_found)?.citation,
                })
            }),
            ShellMethod::Diagnostics => {
                answer::<shell_methods::Diagnostics>(params, |request| self.diagnostics(request))
            }
            ShellMethod::Feedback => answer::<shell_methods::Feedback>(params, |request| {
                Ok(crate::about::feedback(
                    request.kind,
                    request.os_version.as_ref().map(|version| version.as_str()),
                ))
            }),
            ShellMethod::HomeModel => {
                answer::<shell_methods::HomeModel>(params, |request| Ok(crate::home::model(request)))
            }
            ShellMethod::HomeRecord => {
                answer::<shell_methods::HomeRecord>(params, |request| Ok(crate::home::record_form(request)))
            }
            ShellMethod::HomeBrowse => answer::<shell_methods::HomeBrowse>(params, |request| {
                let history = self.history();
                let beside = crate::home::Beside {
                    settings: &self.settings,
                    opening: history.opening_groups(&self.settings),
                };
                self.home.browse.read(request, beside)
            }),
            ShellMethod::HomeOverview => {
                answer::<shell_methods::HomeOverview>(params, |request| self.home_overview(request))
            }
            ShellMethod::HomeStart => answer::<shell_methods::HomeStart>(params, |request| {
                let changes = self.changes.as_ref().ok_or(ErrorCode::BadInput)?;
                let history = self.history();
                self.home.browse.shown = history.shown.clone();
                self.home.picked = history.picked.clone();
                self.home.owner = Some(self.owner());
                self.home.checked_documents = history.checked_documents.clone();
                self.home.cited = history.enabled(&self.settings).then(|| history.refs.clone());
                self.home
                    .start(request, self.services.engine, self.settings.clone(), changes.clone())
            }),
            ShellMethod::HomeSaveShare => answer::<shell_methods::HomeSaveShare>(params, |request| {
                Ok(self
                    .home
                    .save_share(request, &self.engine, self.services.engine, &self.settings, until))
            }),
            ShellMethod::HomeCancel => {
                answer::<shell_methods::HomeCancel>(params, |request| self.home.cancel(request.id))
            }
            ShellMethod::Deliver => return self.deliver(params, until, grant),
        };
        if let Err(error) = &result
            && !noted
        {
            self.services.problems.note(method.as_str(), *error);
            if matches!(method, ShellMethod::SettingsChange | ShellMethod::SettingsImport) {
                let enabled = self.check_history();
                if self.history().refs.lock().forget_failed {
                    return Ok(Turned::Reply(Err(ShellError {
                        text: crate::recents::clear_failure(!enabled),
                        ..self.refusal(*error)
                    })));
                }
            }
        }
        self.keep_bib();
        Ok(Turned::Reply(result.map_err(|error| self.refusal(error))))
    }

    fn owner(&self) -> Arc<Owner> {
        (self.services.settings)(self.settings.clone())
    }

    fn read_settings(
        &self,
        request: ibis_core::contract::settings::SettingsReadRequest,
    ) -> Result<ibis_core::contract::settings::SettingsResult, EngineError> {
        let mut saved = settings::native::read_settings(request, &self.owner(), self.opened().as_ref())?;
        if let Some(sheet) = &mut saved.library_sources
            && let Ok((_, health)) = self.engine.snapshot_with_health()
            && health.entries_to_check() > 0
        {
            if !sheet.hint.is_empty() {
                sheet.hint.push('\n');
            }
            sheet.hint.push_str(&crate::health::entries_to_check(
                self.language,
                health.entries_to_check(),
            ));
        }
        saved.recent_copies = self.history().recent_copies(&self.settings);
        saved.editor_endpoint = self.editors.status();
        Ok(saved)
    }

    fn watch(&self, changes: &watches::Generation, after: u64, method: ShellMethod) -> u64 {
        let draining = match self.access {
            Access::Warm { draining, .. } => Some(draining),
            Access::Private { .. } => None,
        };
        // Leave time in the transport deadline to read the snapshot and send it.
        changes.wait(
            after,
            method.deadline().duration() - std::time::Duration::from_secs(5),
            draining,
        )
    }

    fn watch_libraries(
        &mut self,
        after: u64,
    ) -> Result<ibis_core::contract::settings::LibraryWatchResult, EngineError> {
        use ibis_core::contract::settings::{LibraryWatchResult, SettingsReadRequest};
        let owner = self.owner();
        let changes = owner.changes().libraries.clone();
        let chosen = |view: &settings::Loaded| match &view.settings.portable.library {
            Some(settings::LibrarySetting::Bibtex(path)) => Some(path.clone()),
            _ => None,
        };
        let mut paths: Vec<_> = chosen(&owner.view()).into_iter().collect();
        if self.library_files.is_none() {
            let signal = changes.clone();
            self.library_files = watches::Files::libraries(move || signal.advance());
            if let Some(files) = &mut self.library_files {
                files.bind(paths.clone(), false);
            }
        }
        let generation = self.watch(&changes, after, ShellMethod::LibraryWatch);
        let snapshot = if generation != after {
            let snapshot = self.read_settings(SettingsReadRequest::Discover {})?;
            paths.extend(chosen(&owner.view()));
            paths.extend(
                snapshot
                    .found_libraries
                    .iter()
                    .flatten()
                    .map(|library| PathBuf::from(&library.file)),
            );
            if let Some(files) = &mut self.library_files {
                files.bind(paths, false);
            }
            Some(snapshot)
        } else {
            None
        };
        Ok(LibraryWatchResult { generation, snapshot })
    }

    fn refresh_additions(&mut self) {
        let Some(files) = &mut self.ai_files else {
            return;
        };
        let store = crate::write::Proposals::beside(&self.settings);
        files.bind([store.dir().to_owned()], true);
        self.read_additions();
    }

    fn read_additions(&self) {
        if let Ok((state, waiting)) = crate::write::state_with_pending(&self.settings, self.language, 0) {
            self.owner().additions.set_awaiting_confirmation(waiting);
            if self.ai_files.is_some()
                && let Some(changes) = &self.changes
            {
                changes.view(Event::AiAdditions { state: Arc::new(state) });
            }
        }
    }

    /// `asked` is a citation of the open Writer document, to be changed.
    fn open_on(
        &mut self,
        mut request: PickerOpenRequest,
        asked: Option<crate::Asked>,
    ) -> Result<PickerOpenResult, EngineError> {
        let saved = settings::load(&self.settings);
        let choice = saved.cites().ok();
        let foreground = document::foreground_document(&mut request, choice);
        let writer_binding = request.writer_token.take().map_or(WriterBinding::Ordinary, |token| {
            let fresh = request.summoned.unwrap_or(!request.resume);
            // Only the launch bearing this token can take the add-on's document.
            // A reload may continue it on this connection, never another summon.
            let document = if fresh {
                crate::libreoffice::opened(&self.settings, &token)
            } else if self.writer_binding.token() == Some(token.as_str()) {
                self.history_document.clone()
            } else {
                None
            };
            if request.editor.is_some() || request.presentation.as_ref().is_some_and(|shown| shown.word_pane) {
                return WriterBinding::Ordinary;
            }
            // Focus could have moved between the menu command and a cold
            // launch. Never send keys to whichever window replaced Writer.
            let captured = request.history_document.take();
            if !super::open_destination(&request)
                .as_ref()
                .is_some_and(delivery::is_writer)
            {
                return WriterBinding::Unverified;
            }
            request.history_document = document.filter(|doc| {
                asked.is_none()
                    && choice.is_some_and(|saved| saved.portable.recent_citations() && saved.portable.word_fields())
                    && captured.as_ref().is_none_or(|native| native.identity == doc.identity)
            });
            if request.history_document.is_some() {
                WriterBinding::Verified(token)
            } else {
                WriterBinding::Unverified
            }
        });
        let document_requested = self.pending_document.is_some() || request.reload && self.active_document.is_some();
        let document = self.reopen_document(&request, choice, asked.is_some());
        let mut document_notice = (document_requested && document.is_none())
            .then(|| crate::catalogue::say(request.language, "picker-manuscript-changed", &[]));
        let selection = if let Some((offer, _)) = &document {
            Some(Selection::file(offer.file.clone()))
        } else {
            super::open_library_setting(&request, choice)?.map(|source| {
                let mut selection = Selection::new(source, choice);
                selection.explicit = request.file.is_some();
                selection
            })
        };
        let join = self
            .loading
            .as_ref()
            .is_some_and(|loading| loading.can_join(selection.as_ref(), request.reload));
        let continuing_editor = self
            .editor
            .as_ref()
            .is_some_and(|editor| request.editor.as_ref() == Some(&editor.id));
        let editor = request
            .editor
            .as_deref()
            .map(|id| self.editors.claim(id, continuing_editor).ok_or(ErrorCode::NotFound))
            .transpose()?;
        if !continuing_editor {
            self.leave_editor();
            self.keep_editor_citation();
        }
        self.editor = editor.clone();
        self.session.clear_suggestion();
        let summoned = request.summoned.unwrap_or(!request.resume);
        if summoned {
            self.here = None;
        }
        let _speaking = self.speak_as(request.language)?;
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        (self.site, self.target, self.target_identity) = if editor.is_some() {
            (None, None, None)
        } else {
            (
                super::open_site(&request),
                super::open_destination(&request),
                request.identity,
            )
        };
        self.writer_binding = writer_binding;
        self.history_document = request.history_document;
        self.rows_first = request.rows_first;
        self.memory_only_draft |= request
            .presentation
            .as_ref()
            .is_some_and(|presentation| presentation.word_pane);
        let fresh = editor.is_none() && request.summoned.unwrap_or(!request.resume);
        // Asked in Writer. With another known app in front, that picker never opened.
        let elsewhere = |app: &AppId| !delivery::is_writer(app) && ibis_core::destination::lookup(app).is_some();
        let asked = asked.filter(|_| !self.target.as_ref().is_some_and(elsewhere));
        if asked.is_some() && !self.target.as_ref().is_some_and(delivery::is_writer) {
            (self.target, self.target_identity) = (Some(crate::libreoffice::app()), None);
        }
        // The library can be read again while a citation is being changed.
        let unread = (self.loading.as_ref())
            .and_then(|loading| loading.opening.as_ref()?.resume.as_ref())
            .is_some_and(|resume| resume.correcting.is_some());
        let still_correcting = asked.is_none() && editor.is_none() && !fresh && (unread || self.session.corrects());
        let corrects = asked.is_some() || still_correcting;
        let library = selection.as_ref().map(|selection| selection.source.clone());
        let switched = self.citing != library;
        if switched {
            self.switch_citation(library.clone());
            // A new summon might be over another document, even in the same
            // app. Say where the shelf went instead of choosing its file.
            if let Some(active) = &self.active_document
                && self.waiting.iter().any(|(source, ..)| {
                    matches!(source, Some(settings::LibrarySetting::Bibtex(path)) if path == &active.file)
                })
            {
                document_notice = Some(active.draft_notice(request.language));
            }
        } else if asked.is_some() || editor.is_some() && !continuing_editor {
            self.put_citation_away(library.clone());
        }
        let waiting = if editor.is_none() && !corrects {
            self.waiting_citation(library.as_ref(), fresh)
                .filter(|_| request.resume)
        } else {
            None
        };
        // The session owns the latest query. A pending draft follows a
        // continuing opening and is verified against the library it receives.
        let pending = self.loading.as_mut().filter(|_| {
            corrects == unread
                && asked.is_none()
                && request.resume
                && !switched
                && (continuing_editor || corrects || (editor.is_none() && self.session.keeps_draft()))
        });
        let continuing_pending = pending.is_some();
        let mut resume = if let Some(asked) = asked {
            Some(PickerResume {
                correcting: Some(Correcting::Asked(super::correction::Source::Field(asked))),
                ..PickerResume::default()
            })
        } else if let Some(loading) = pending {
            let mut current = self.session.take_resume(true).unwrap_or_default();
            if let Some(saved) = loading.opening.as_mut().and_then(|opening| opening.resume.take()) {
                current.citation = saved.citation;
                current.correcting = saved.correcting;
                current.dismissed_for = saved.dismissed_for;
                current.destination = saved.destination;
            }
            Some(current)
        } else if still_correcting {
            self.session.take_resume(true)
        } else if editor.is_some() {
            continuing_editor
                .then(|| self.session.take_resume(request.resume))
                .flatten()
        } else if waiting.is_some() {
            waiting
        } else if !switched && (self.selection.is_some() || self.session.has_library()) && self.session.keeps_draft() {
            self.session.take_resume(request.resume)
        } else if !self.memory_only_draft && request.resume && self.history().enabled(&self.settings) {
            let deliveries = crate::delivered::Deliveries::beside(&self.settings);
            self.drafts
                .unsent(library.as_ref(), &deliveries)
                .map(|(draft, age)| PickerResume {
                    citation: draft,
                    dismissed_for: fresh.then_some(age),
                    ..PickerResume::default()
                })
        } else {
            None
        };
        if !join {
            self.stop_loading();
        }
        if fresh
            && let Some(resumed) = &mut resume
            && resumed.highlight != resumed.chosen
        {
            resumed.highlight = None;
        }
        if fresh
            && !corrects
            && !continuing_pending
            && saved.cites().is_ok_and(|saved| saved.portable.remember_search())
            && let Some(query) = self.session.last_search()
        {
            let resumed = resume.get_or_insert_with(PickerResume::default);
            if resumed.query.is_empty() {
                resumed.query = query.to_owned();
                resumed.query_offered = true;
            }
        }
        if !self.memory_only_draft && editor.is_none() && resume.is_none() {
            let _ = self.drafts.save(library.as_ref(), &PickerDraft::default());
        }
        let owner = self.owner();
        // A desktop watches the journal. Without one, count once at opening, never while citing.
        if !owner.additions.has_desktop() {
            let entries = crate::write::Proposals::beside(&self.settings)
                .list()
                .unwrap_or_default();
            owner
                .additions
                .set_awaiting_confirmation(entries.iter().filter(|entry| entry.awaits_confirmation()).count());
        }
        self.session.additions = Some(owner.additions.clone());
        if fresh {
            if let Ok((_, prior)) = owner.change(|saved| {
                let show_tips = saved.portable.show_tips();
                let commands = saved.portable.commands_in_search();
                let memory = &mut saved.device.picker_notices;
                if show_tips {
                    memory.choose_daily_tip(super::session::today(SystemTime::now()), |tip| match tip {
                        NoticePrompt::CommandsTip => commands,
                        NoticePrompt::DragTip | NoticePrompt::VerifyTip | NoticePrompt::DetailsTip => {
                            cfg!(target_os = "macos")
                        }
                        _ => true,
                    });
                }
                let prior = memory.clone();
                memory.previous_opening_offered = false;
                Ok::<_, settings::SettingsError>(prior)
            }) {
                self.session.begin_notices(prior);
            } else {
                self.session.suppress_notices();
            }
        }
        let (active, prepared) = document.unzip();
        self.active_document = active;
        let library = if let (Some(read), Some(selection)) = (prepared.flatten(), selection.as_ref()) {
            self.stop_check();
            self.take_up(selection.clone(), Ok(read))
        } else if join {
            Library::Loading
        } else {
            self.read_library(selection.as_ref(), request.reload)?
        };
        let mut opening = Opening {
            foreground: foreground.filter(|_| !corrects && !self.memory_only_draft && !document_requested),
            document_notice: if self.memory_only_draft || editor.is_some() || corrects {
                None
            } else {
                document_notice
            },
            language: request.language,
            presentation: request.presentation,
            reload: request.reload
                || (join
                    && self
                        .loading
                        .as_ref()
                        .and_then(|loading| loading.opening.as_ref())
                        .is_some_and(|opening| opening.reload)),
            fresh,
            resume,
            app_run: request.app_run,
        };
        let loading = matches!(library, Library::Loading);
        let source = selection.as_ref().map(|selection| &selection.source);
        let result = self.finish_open(source, library, &mut opening, None);
        if summoned {
            self.asks_here = Some(result.revision);
        }
        if let Some(pending) = self.loading.as_mut().filter(|_| join) {
            pending.opening = Some(opening);
            pending.revision = result.revision;
        } else if loading && let Some(selection) = selection {
            self.start_loading(selection, Some(opening), result.revision)?;
        }
        Ok(result)
    }

    fn ai_settings(
        &self,
        mut result: ibis_core::contract::settings::SettingsAiResult,
    ) -> Result<ibis_core::contract::settings::SettingsAiResult, EngineError> {
        use ibis_core::contract::settings::SettingsAiLibrary;
        use settings::agent_access::{activity, attachment, attachment_override};
        let loaded = self.owner().read();
        let saved = loaded.cites().map_err(crate::settings::SettingsError::code)?;
        result.log_queries = saved.device.ai_log_queries;
        result.paused = saved.device.pause_ai;
        let names = |library: &crate::LibraryInfo| {
            self.engine
                .picker_library_name(&library.id)
                .unwrap_or_else(|| library.id.as_str().to_owned())
        };
        let library_grant = |id, name, app: Option<&str>| {
            let current = attachment(saved, app, &id);
            SettingsAiLibrary {
                override_grant: app
                    .and_then(|app| attachment_override(saved, app, &id))
                    .map(|rule| rule.grant),
                id,
                name,
                grant: current.grant,
                granted: current.granted,
            }
        };
        result.libraries = self
            .engine
            .libraries()?
            .libraries
            .into_iter()
            .filter(|library| {
                library
                    .capabilities
                    .contains(&ibis_sources::SourceCapability::AttachmentText)
            })
            .map(|library| {
                let name = names(&library);
                library_grant(library.id, name, None)
            })
            .collect();
        if let Some(settings::LibrarySetting::Bibtex(path)) = &saved.portable.library
            && let Ok(absolute) = std::path::absolute(path)
            && let Some(id) = ibis_sources::inspect_io(move || ibis_sources::named_library_id(&absolute))
            && !result.libraries.iter().any(|library| library.id == id)
        {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            result.libraries.push(library_grant(id, name, None));
        }
        let edit_library = settings::agent_access::edit_library(saved);
        result.manual_adding = settings::agent_access::adding_enabled(saved, settings::agent_access::MANUAL);
        result.manual_highlights = settings::agent_access::highlights_enabled(saved, None);
        for app in &mut result.apps {
            let id = if app.managed {
                app.id.as_str()
            } else {
                settings::agent_access::MANUAL
            };
            app.adding_enabled = app.connected && settings::agent_access::adding_enabled(saved, id);
            app.activity = activity(&self.settings, &app.id);
            app.search_enabled = app.connected && settings::agent_access::search_enabled(saved, id);
            app.edit_library = edit_library.clone();
            app.outputs_enabled = app.connected && settings::agent_access::outputs_enabled(saved, id);
            let highlights = app.managed.then_some(app.id.as_str());
            app.highlights_enabled = app.connected && settings::agent_access::highlights_enabled(saved, highlights);
            if let Some(grants) = saved.device.ai_grants.get(&app.id) {
                app.highlights_grant = grants.highlights.filter(|_| app.highlights_enabled);
                app.search_grant = grants.search.filter(|_| app.search_enabled);
                app.edit_grant = grants.edits.as_ref().and_then(|(library, grant)| {
                    (app.search_enabled && app.edit_library.as_ref() == Some(library)).then_some(*grant)
                });
                app.outputs_grant = grants.outputs.filter(|_| app.outputs_enabled);
            }
            app.libraries = result
                .libraries
                .iter()
                .map(|library| {
                    library_grant(
                        library.id.clone(),
                        library.name.clone(),
                        app.managed.then_some(app.id.as_str()),
                    )
                })
                .collect();
        }
        Ok(result)
    }

    fn diagnostics(
        &self,
        request: ibis_core::contract::diagnostics::DiagnosticsRequest,
    ) -> Result<ibis_core::contract::diagnostics::DiagnosticsReport, EngineError> {
        let cancel = Cancellation::default();
        let (_, libraries) = self.engine.health()?;
        Ok(diagnostics::report(diagnostics::Facts {
            engine: match &self.access {
                Access::Warm { .. } => AnsweringEngine::Daemon,
                Access::Private { .. } => AnsweringEngine::Private,
            },
            sources: libraries.iter().map(diagnostics::source).collect(),
            // Opening any library saves the key the same way; inspecting it
            // instead would fix an unsaved key for this whole process.
            checks: diagnostics::checks(Some(self.settings.clone()), Ok(crate::identity::ids_last()), &cancel),
            problems: self.services.problems.latest(),
            shell: request.shell,
        }))
    }
}

fn decode<M: ShellRow>(params: &Value) -> Result<M::Params, EngineError> {
    serde_json::from_value(params.clone()).map_err(|_| ErrorCode::BadInput.into())
}

fn answer<M: ShellRow>(
    params: &Value,
    handler: impl FnOnce(M::Params) -> Result<M::Result, EngineError>,
) -> Result<Value, EngineError> {
    let reply = handler(decode::<M>(params)?)?;
    serde_json::to_value(reply).map_err(|_| ErrorCode::Internal.into())
}

/// A refusal as a shell receives it, in words of its language.
pub fn refusal(language: Language, error: EngineError) -> ShellError {
    let problem = ibis_core::contract::Problem::from(error);
    ShellError {
        code: error.code,
        reason: error.reason,
        citation_error: error.citation_error,
        text: crate::catalogue::message_in(language, &problem.info.message, crate::catalogue::Audience::App),
    }
}

#[cfg(test)]
mod tests;
