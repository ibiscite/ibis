//! One native shell's picker connection: the engine answers each turn of the
//! shell method table. The runner orders scenes, tasks and their receipts.
mod acting;
mod citation;
mod delivering;

pub(super) mod document;
mod history;
mod library;
mod opening;
mod runner;

use super::LibraryRead as Library;
use super::editors::{self, Attached, Editors};
use super::watches;
use super::{Drafts, PdfPlaces, PickerDraft, WriterBinding, delivery};
use crate::citations::SessionId;
use crate::diagnostics::{self, Problems};
use crate::method::{ShellMethod, ShellRow, shell_methods};
use crate::recents::{CitationCapture, List, RecentGroup, SessionReferences};
use crate::settings::{self, Owner};
use crate::{Cancellation, Engine, PreparedFileReload};
use delivering::Delivered;

pub use history::Histories;
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::events::{Event, Subscribed};
use ibis_core::contract::picker::*;
use ibis_core::contract::system_actions::{RecentAction, SystemAction, SystemActionResult, SystemCitation};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, Language};
use ibis_core::destination::{AppId, CopyReason};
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
    /// The warm daemon serializes delivery with drain.
    Warm {
        turn: &'a Mutex<()>,
        draining: &'a AtomicBool,
        paste: bool,
        editors: &'a OnceLock<Arc<Editors>>,
    },
}

impl Access<'_> {
    fn permits_paste(&self) -> bool {
        match self {
            Self::Private { paste } => *paste,
            Self::Warm { paste, .. } => *paste,
        }
    }
}

/// How a turn ended.
pub enum Turned {
    /// The reply to send.
    Reply(Result<Value, ShellError>),
    /// The engine is draining: end the connection without a reply.
    Draining,
}

/// Welcome uses a separate library and search. An unfinished draft stays here.
struct BeforePractice {
    engine: Engine,
    selection: Option<Selection>,
    citing: Option<settings::LibrarySetting>,
    runner: Option<runner::Runner>,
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
    /// The style of the Writer document the picker was opened from.
    writer_style: Option<String>,
    /// Stable across writes, shared by copies. Never a delivery authority.
    writer_id: Option<Fingerprint>,
    _history_files: Option<watches::Files>,
    site: Option<AppId>,
    runner: Option<runner::Runner>,
    last_search: String,
    pub delivery_fence: Option<&'a (dyn Fn() -> io::Result<Option<ibis_os::atomic_file::FileLock>> + Sync)>,
    home: crate::home::Session,
    settings_window: settings::screen::Window,
    /// Whose last known references the Library window shows.
    last_known: Option<Selection>,
    /// What the window's rows come from changed since its last overview.
    rows_changed: bool,
    /// The last check read something out of date and has to read again.
    retired: bool,
    preview: crate::preview::reader::Readers,
    preview_picker_open: bool,
    spotlight: crate::system_actions::Spotlight,
    before_practice: Option<Box<BeforePractice>>,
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
    ai_files: Option<watches::Files>,
    ai_dirty: Arc<AtomicBool>,
}

impl Drop for Connection<'_> {
    fn drop(&mut self) {
        if let Some((changes, owner)) = self.quote_desktop() {
            owner.quotes.recover_lock().detach(changes);
        }
        self.stop_check();
        self.stop_loading();
        self.leave_editor();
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
            writer_style: None,
            writer_id: None,
            _history_files: None,
            site: None,
            runner: None,
            last_search: String::new(),
            delivery_fence: None,
            home: crate::home::Session::default(),
            settings_window: Default::default(),
            last_known: None,
            rows_changed: false,
            retired: false,
            preview: Default::default(),
            preview_picker_open: false,
            spotlight: crate::system_actions::Spotlight::default(),
            before_practice: None,
            samples: None,
            language: Language::default(),
            greeted: false,
            check: None,
            next_full: None,
            found: Arc::default(),
            loading: None,
            editor: None,
            editor_listener: None,
            asked: None,
            ai_files: None,
            ai_dirty: Arc::default(),
        })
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
        quote
            .into_iter()
            .chain(self.runner.as_ref().and_then(runner::Runner::deadline))
            .min()
    }

    pub fn drain_changes(&mut self) -> std::collections::VecDeque<ibis_core::contract::events::Event> {
        use ibis_core::contract::{events::Event, preview::PreviewReply};
        if self.changes.is_none() {
            return Default::default();
        }
        let _speaking = crate::catalogue::speak(self.language);
        self.check_history();
        let mut events = Vec::new();
        if let Some(changes) = &self.changes
            && let Some(path) = self.home.outdated(changes)
        {
            events.push(Event::Document { path });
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
            events.push(Event::Preview {
                job,
                reply: Arc::new(reply),
            });
        }
        if let Some((changes, owner)) = self.quote_desktop()
            && let Some(event) = owner.quotes.recover_lock().change(changes, owner)
        {
            events.push(event);
        }
        let mut pending = self.changes.as_ref().map(|changes| changes.drain()).unwrap_or_default();
        pending.extend(events);
        self.drain_picker(&mut pending);
        if self.ai_files.is_some() {
            let settings = pending.iter().any(|c| matches!(c, Event::Settings { .. }));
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
            &mut crate::preview::reader::Readers,
            crate::preview::reader::Context<'_>,
        ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError>,
    ) -> Result<ibis_core::contract::preview::PreviewReply, EngineError> {
        use ibis_core::contract::preview::{PreviewEffect, PreviewReply};
        self.lend_files();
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
        let cx = crate::preview::reader::Context {
            links: self.services.checks.session(link_source),
            settings: &self.settings,
            engine: &self.engine,
            picker: self.runner.as_mut().map(|r| &mut r.session),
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
            self.reader_changed();
        }
        result
    }

    /// A refusal as the shell receives it, in words of the picker's language.
    pub fn refusal(&self, error: EngineError) -> ShellError {
        refusal(self.language, error)
    }

    pub fn answer(&mut self, method: ShellMethod, params: &Value, until: Instant) -> io::Result<Turned> {
        // Every word in this turn is in the shell's language, whatever the
        // process's: Settings, notices and refusals included.
        let _speaking = crate::catalogue::speak(self.language);
        self.check_history();
        // A refusal is kept for diagnostics once, where it is made.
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
                if self.changes.is_some() {
                    return Err(ErrorCode::BadInput.into());
                }
                let owner = self.owner();
                let changes = Arc::new(owner.subscribe(self.services.wake_changes.clone())?);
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

                if matches!(self.access, Access::Warm { .. }) {
                    self.preview.quote_owner = Some(owner);
                }
                self.preview.subscribe(self.services.wake_changes.clone());
                self.changes = Some(changes);
                self.refresh_additions();
                Ok(Subscribed {})
            }),
            ShellMethod::CapturePolicy => answer::<shell_methods::CapturePolicy>(params, |request| {
                super::capture_policy(&request, &self.settings)
            }),
            ShellMethod::Pick => answer::<shell_methods::Pick>(params, |request| Ok(self.pick(&request))),
            ShellMethod::WriteLookup => {
                answer::<shell_methods::WriteLookup>(params, |request| delivery::resolve_write(&self.settings, request))
            }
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
                let offer = crate::write::undo::offer(&store, &request.undo).filter(|_| project.is_some());
                // The Library may have taken it back already.
                let gone = offer.is_none();
                let result = match offer {
                    Some(offer) => self
                        .engine
                        .undo_change(&self.settings, &offer, &Cancellation::default()),
                    None => Err(crate::write::WriteProblem::Changed.into()),
                };
                let changed = result.as_ref().is_ok_and(|undone| !undone.refused());
                if changed || gone || !self.owner().additions.still_undoes(&request.undo) {
                    self.owner().additions.undone(&request.undo);
                }
                let mutation = match &result {
                    Ok(undone) => crate::ProjectMutation::Undone {
                        claims: undone.claims.clone(),
                    },
                    Err(error) => crate::ProjectMutation::Refused {
                        problem: error.problem().clone(),
                    },
                };
                if let Some(outcome) = mutation.outcome(request.undo.as_str()) {
                    self.record_write(outcome)?;
                }
                let message = match result {
                    Ok(undone) => {
                        crate::catalogue::left(Some(request.language), &undone.pdfs, &undone.claims).unwrap_or_default()
                    }
                    Err(error) => {
                        let problem: ibis_core::contract::Problem = error.into();
                        crate::catalogue::message_in(
                            request.language,
                            &problem.info.message,
                            crate::catalogue::Audience::App,
                        )
                    }
                };
                // A notification can appear on a lock screen. Only a complete Undo
                // can be reported there without naming the references left behind.
                let undone = matches!(&mutation, crate::ProjectMutation::Undone { claims }
                    if ibis_core::contract::write::Claim::all_back(claims));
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
            ShellMethod::WelcomeStep => {
                answer::<shell_methods::WelcomeStep>(params, |request| Ok(settings::welcome::step(request)))
            }
            ShellMethod::PracticePaper => answer::<shell_methods::PracticePaper>(params, |request| {
                let samples = match &self.samples {
                    Some(samples) => samples,
                    None => self.samples.insert(super::practice::samples()?),
                };
                super::practice::paper(samples, request)
            }),
            ShellMethod::Type => answer::<shell_methods::Type>(params, |typed| self.typed(typed)),
            ShellMethod::Press => answer::<shell_methods::Press>(params, |press| self.pressed(press)),
            ShellMethod::Done => answer::<shell_methods::Done>(params, |done| self.done(done)),
            ShellMethod::Place => answer::<shell_methods::Place>(params, |request| Ok(super::layout::place(&request))),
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
            ShellMethod::SettingsRead => answer::<shell_methods::SettingsRead>(params, |request| {
                use ibis_core::contract::settings::SettingsReadRequest;
                let SettingsReadRequest::Act { input } = request else {
                    return self.read_settings(request);
                };
                let mut saved = self.read_settings(SettingsReadRequest::Read {})?;
                use ibis_core::contract::settings::{SettingsAct, SettingsPageId, UpdatesRequest};
                // Read the local update cache on entry, including reconnects directly into a detail.
                if cfg!(target_os = "linux")
                    && (self.settings_window.updates.is_none()
                        || matches!(
                            input,
                            SettingsAct::Show {
                                page: SettingsPageId::General,
                                detail: None
                            }
                        ))
                    && let Ok(status) = crate::updates::answer(UpdatesRequest::Read {}, &self.owner())
                {
                    self.settings_window.updates = Some(status);
                }
                let mut window = std::mem::take(&mut self.settings_window);
                let recent = self
                    .history()
                    .formats
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone();
                let screen = window.act(input, &saved, |request| {
                    settings::detail::from_snapshot(request, &saved, &recent, &self.engine, || {
                        let home = crate::agent_apps::Home::here().ok_or(ErrorCode::SourceUnavailable)?;
                        self.ai_settings(crate::agent_apps::settings(&home))
                    })
                });
                self.settings_window = window;
                saved.screen = Some(screen?);
                Ok(saved)
            }),
            ShellMethod::SettingsChange => answer::<shell_methods::SettingsChange>(params, |request| {
                use ibis_core::contract::settings::{SettingsChangeRequest, SettingsEntry};
                // Secret entry and removal never reach the settings owner or its history.
                if let SettingsChangeRequest::Enter {
                    entry: SettingsEntry::Account { account },
                    text,
                } = &request
                {
                    self.engine.change_account(account, text.as_deref())?;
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
                let recording = match &request {
                    SettingsChangeRequest::SetKey { row, .. } => Some(*row),
                    _ => None,
                };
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
                self.settings_window.key_refusal = recording.zip(saved.key_refusal.clone());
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
                if let Ok(settings) = self.owner().read().cites()
                    && let Some(runner) = &mut self.runner
                {
                    runner.session.controls = settings.portable.picker_choices();
                    runner.draw();
                }
                saved.recent_copies = history.recent_copies(&self.settings);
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
            ShellMethod::Updates => answer::<shell_methods::Updates>(params, |request| {
                let result = crate::updates::answer(request, &self.owner());
                if self.settings_window.updates.is_some() {
                    // Recover the saved switches after a refusal. Never repeat the request.
                    if let Some(saved) = result.as_ref().ok().cloned().or_else(|| {
                        crate::updates::answer(ibis_core::contract::settings::UpdatesRequest::Read {}, &self.owner())
                            .ok()
                    }) {
                        self.settings_window.updates = Some(saved);
                    }
                }
                result
            }),
            ShellMethod::SettingsFile => answer::<shell_methods::SettingsFile>(params, |_request| {
                let file = settings::native::settings_file(&self.owner())?;
                self.settings_window.opening(&file);
                Ok(file)
            }),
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
        };
        if let Err(error) = &result {
            self.services.problems.note(method.as_str(), *error);
            if matches!(method, ShellMethod::Open) && error.code == ErrorCode::Usage && params["editor"].is_null() {
                return Ok(Turned::Reply(Err(ShellError {
                    text: crate::catalogue::say(self.language, "picker-opening-refused", &[]),
                    ..self.refusal(*error)
                })));
            }
            if matches!(method, ShellMethod::SettingsChange) {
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

    fn refresh_additions(&mut self) {
        let Some(files) = &mut self.ai_files else {
            return;
        };
        let store = crate::write::Proposals::beside(&self.settings);
        files.bind([store.dir().to_owned(), store.logbook().dir().to_owned()], true);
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

    pub(super) fn open(&mut self, mut request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        // Warm connections have passed the same-user handshake, including
        // when the link selected a private listener. Test pipes have not.
        let vault = if let Some(vault) = request.vault.take() {
            if !matches!(self.access, Access::Warm { .. })
                || request.file.is_some()
                || request.practice.is_some()
                || request.editor.is_some()
                || request.writer_token.is_some()
                || !request.presentation.as_ref().is_some_and(|p| p.word_pane)
            {
                return Err(ErrorCode::BadInput.into());
            }
            Some(Selection::vault(vault)?)
        } else {
            None
        };
        if let Some(practice) = request.practice.take() {
            let samples = super::practice::samples()?;
            let _speaking = self.speak_as(request.language)?;
            self.stop_loading();
            self.stop_check();
            self.home.clear();
            self.leave_editor();
            if self.before_practice.is_none() {
                self.before_practice = Some(Box::new(BeforePractice {
                    engine: self.engine.clone(),
                    selection: self.selection.take(),
                    citing: self.citing.take(),
                    runner: self.runner.take(),
                }));
            }
            self.engine = samples;
            self.target = None;
            self.site = None;
            self.writer_style = None;
            self.writer_id = None;
            self.runner = None;
            let mut result = super::open_result(
                &self.settings,
                super::Destination::App { app: None, site: None },
                None,
                Library::Read(None),
                request.language,
                super::next_offer(),
            );
            result.status.clear();
            result.format_scope.format = Some(practice.output.unwrap_or_else(|| "apa".into()));
            self.start_picker(
                &Opening {
                    language: request.language,
                    practice_words: Some(
                        practice
                            .words
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| crate::settings::declaration::FIRST_PRACTICE_WORDS.to_owned()),
                    ),
                    ..Default::default()
                },
                &result,
            );
            self.library_for_picker(true);
            return Ok(result);
        }
        // A reload is still the same opening. Losing or changing its Writer
        // token must not turn an edit into a paste or retarget its field.
        if (request.reload || request.summoned == Some(false))
            && self.writer_binding.token() != request.writer_token.as_deref()
        {
            return Err(ErrorCode::Usage.into());
        }
        // Refuse unsupported openings before touching the current target or its orders.
        if request.editor.is_some()
            && (request.presentation.is_some()
                || request.choose.is_some()
                || request.file.is_some()
                || request.app.is_some()
                || request.writer_token.is_some()
                || request.site.is_some())
        {
            return Err(ErrorCode::Usage.into());
        }
        let saved = settings::load(&self.settings);
        let choice = saved.cites().ok();
        let manuscript = choice.and_then(|saved| self.accepted_manuscript(&request, saved));
        let suggested = choice.and_then(|saved| document::Manuscript::offer(&request, saved));
        let mut writer_style = None;
        let mut writer_id = None;
        let writer_binding = request.writer_token.take().map_or(WriterBinding::Ordinary, |token| {
            let fresh = !request.reload && request.summoned.unwrap_or(!request.resume);
            // Only the launch bearing this token can take the add-on's document.
            // A reload may continue it on this connection, never another summon.
            // The opening token binds a live model. The optional file only scopes history.
            let (document, correction) = if fresh {
                let Some(opening) = crate::libreoffice::opened(&self.settings, &token) else {
                    return WriterBinding::Unverified;
                };
                (writer_style, writer_id) = opening.style_and_id();
                (opening.document, opening.correction.map(Box::new))
            } else if let WriterBinding::Verified {
                token: original,
                correction,
            } = &self.writer_binding
                && *original == token
            {
                writer_style = self.writer_style.clone();
                writer_id = self.writer_id.clone();
                (self.history_document.clone(), correction.clone())
            } else {
                return WriterBinding::Unverified;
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
            if !choice.is_some_and(|saved| saved.portable.word_fields())
                || captured
                    .as_ref()
                    .zip(document.as_ref())
                    .is_some_and(|(native, doc)| native.identity != doc.identity)
            {
                return WriterBinding::Unverified;
            }
            if choice.is_some_and(|saved| saved.portable.recent_citations()) {
                request.history_document = document.and_then(|mut place| {
                    if cfg!(target_os = "linux") && fresh {
                        // The add-on hashes the saved path. Bind it to this ID
                        // once, never hash the already scoped result on reload.
                        let pair = format!("writer:{}:{}", writer_id.as_ref()?.as_str(), place.identity);
                        place.identity = Fingerprint::of_bytes(pair.as_bytes()).as_str().to_owned();
                    }
                    Some(place)
                });
            } else {
                writer_id = None;
            }
            WriterBinding::Verified { token, correction }
        });
        let selection = if vault.is_some() {
            vault
        } else if let Some(file) = manuscript.as_ref().and_then(document::Manuscript::file) {
            Some(Selection::file(file.to_owned()))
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
        if let Some(id) = request.editor.as_deref() {
            let continuing = self.editor.as_ref().is_some_and(|old| old.id == id);
            let editor = self.editors.claim(id, continuing).ok_or(ErrorCode::NotFound)?;
            if !continuing {
                self.leave_editor();
            }
            self.editor = Some(editor);
        } else {
            self.leave_editor();
        }

        let _speaking = self.speak_as(request.language)?;

        let returning = self.before_practice.is_some();
        if let Some(prior) = self.before_practice.take() {
            self.engine = prior.engine;
            self.selection = prior.selection;
            self.citing = prior.citing;
            self.runner = prior.runner;
        }
        self.engine.citations().invalidate(SessionId::PICKER);
        (self.site, self.target, self.target_identity) = (
            super::open_site(&request),
            super::open_destination(&request),
            request.identity,
        );
        self.writer_id = writer_id.filter(|_| cfg!(target_os = "linux") && writer_binding.token().is_some());
        if cfg!(target_os = "linux")
            && self.target.as_ref().is_some_and(delivery::is_writer)
            && self.writer_id.is_none()
        {
            // A plain shortcut has no verified preferences. Never substitute
            // a path supplied by the window or another document in Writer.
            request.history_document = None;
        }
        self.writer_style = writer_style.filter(|_| writer_binding.token().is_some());
        // A settings refresh can reopen the same window without reloading the library.
        // A new Writer command always has a different one-use token.
        let same_document = match &writer_binding {
            WriterBinding::Verified { token, .. } => self.writer_binding.token() == Some(token),
            WriterBinding::Ordinary => request.reload,
            WriterBinding::Unverified => false,
        };
        self.writer_binding = writer_binding;
        self.history_document = request.history_document;

        if !join {
            self.stop_loading();
        }
        let library = selection.as_ref().map(|selection| selection.source.clone());
        let continuing = library == self.citing
            && (join || self.selection.as_ref() == selection.as_ref())
            && (request.resume || request.reload)
            && self
                .runner
                .as_ref()
                .is_none_or(|r| r.session.refused.is_none() || r.session.correction.is_some());
        self.citing = library;
        let library = if join {
            Library::Loading
        } else {
            self.read_library(selection.as_ref(), request.reload)?
        };
        let mut opening = Opening {
            practice_words: None,
            choose: request.choose,
            returning,
            suggested,
            manuscript,
            same_document,
            language: request.language,
            presentation: request.presentation,
            reload: request.reload
                || (join
                    && self
                        .loading
                        .as_ref()
                        .and_then(|loading| loading.opening.as_ref())
                        .is_some_and(|opening| opening.reload)),
            restore: request.resume,
            summoned: !request.reload && request.summoned.unwrap_or(!request.resume),
            continuing,
            app_run: request.app_run,
        };
        let loading = matches!(library, Library::Loading);
        let source = selection.as_ref().map(|selection| &selection.source);
        let result = self.finish_open(source, library, &mut opening, None);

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
