//! One native shell's picker connection: the engine answers each turn of the
//! shell method table. The transport frames requests and replies, holds the
//! delivery fence and bounds the acknowledgement; it knows nothing of turns.
use super::{Drafts, PickerDraft, PickerPractice, PickerSession};
use crate::citations::{SessionError, SessionId};
use crate::diagnostics::{self, Problems};
use crate::method::{ShellMethod, ShellRow, shell_methods};
use crate::recents::{List, SessionReferences};
use crate::settings::{self, Owner};
use crate::{Cancellation, Engine};
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::picker::*;
use ibis_core::contract::{CitationError, EngineError, ErrorCode, ItemRef, Language};
use ibis_core::destination::AppId;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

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
    },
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

/// The recent citations of each settings profile a process has opened.
#[derive(Default)]
pub struct Histories(Mutex<BTreeMap<PathBuf, Arc<History>>>);

impl Histories {
    fn of(&self, settings: &Path) -> Arc<History> {
        let mut histories = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        histories
            .entry(settings.to_path_buf())
            .or_insert_with(|| Arc::new(History::open(settings)))
            .clone()
    }
}

/// The recent citations of one settings profile.
struct History {
    refs: SessionReferences,
    enabled: Mutex<bool>,
}

impl History {
    fn open(path: &Path) -> Self {
        let enabled = Self::wanted(path);
        let refs = SessionReferences::default();
        *refs.lock() = List::open(path.with_file_name("recents.json"), enabled);
        if !enabled {
            let _ = crate::recents::clear_disabled(path);
        }
        Self {
            refs,
            enabled: Mutex::new(enabled),
        }
    }

    fn wanted(path: &Path) -> bool {
        settings::load(path)
            .cites()
            .is_ok_and(|settings| settings.portable.recent_citations())
    }

    fn enabled(&self, path: &Path) -> bool {
        let Ok(mut previous) = self.enabled.lock() else {
            return false;
        };
        let enabled = Self::wanted(path);
        if *previous != enabled {
            let _ = self.refs.set_enabled(enabled);
            *previous = enabled;
        }
        enabled
    }

    fn recent(&self, path: &Path, app: Option<&AppId>) -> Vec<ItemRef> {
        if self.enabled(path) {
            self.refs.lock().ids(app.map(AppId::normalized).as_deref()).to_vec()
        } else {
            Vec::new()
        }
    }

    /// Saved before the delivery turn ends, so an engine that exits next,
    /// drained or closed, keeps what was copied.
    fn record(&self, path: &Path, app: Option<&AppId>, items: &[ItemRef]) {
        if self.enabled(path) {
            let epoch = self.refs.lock().epoch();
            self.refs.record(&epoch, app.map(AppId::normalized).as_deref(), items);
            let _ = self.refs.flush();
        }
    }
}

/// One shell's picker session and the settings profile it reads.
pub struct Connection<'a> {
    services: Services<'a>,
    access: Access<'a>,
    settings: PathBuf,
    engine: Engine,
    source: Option<settings::LibrarySetting>,
    target: Option<AppId>,
    target_identity: Option<String>,
    site: Option<AppId>,
    session: PickerSession,
    practice: Option<PickerPractice>,
    paste_at_opening: bool,
    /// The language the shell last opened in, for the words of a refusal.
    language: Language,
    drafts: Drafts,
    /// The citation last saved to `picker-draft.json`, and when, so typing
    /// alone writes nothing until the saved copy nears its expiry. None
    /// writes at the next turn.
    saved: Option<(PickerDraft, Instant)>,
}

impl<'a> Connection<'a> {
    /// A connection reading that settings file, with its drafts and recent
    /// citations beside it.
    pub fn new(services: Services<'a>, access: Access<'a>, settings: PathBuf) -> Result<Self, EngineError> {
        Ok(Self {
            engine: (services.engine)()?,
            services,
            access,
            drafts: Drafts::beside(&settings),
            settings,
            source: None,
            target: None,
            target_identity: None,
            site: None,
            session: PickerSession::default(),
            practice: None,
            paste_at_opening: false,
            language: Language::default(),
            saved: None,
        })
    }

    /// A refusal as the shell receives it, in words of the picker's language.
    pub fn refusal(&self, error: EngineError) -> ShellError {
        let problem = ibis_core::contract::Problem::from(error);
        ShellError {
            code: error.code,
            reason: error.reason,
            citation_error: error.citation_error,
            text: crate::catalogue::message_in(self.language, &problem.info.message, crate::catalogue::Audience::App),
        }
    }

    /// Answer one turn. A held delivery calls `grant` with its grant, which
    /// sends it and returns the shell's word that its native write ended.
    pub fn answer(
        &mut self,
        method: ShellMethod,
        params: &Value,
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<bool>,
    ) -> io::Result<Turned> {
        // Practice holds the session apart from any library until an opening.
        if self.practice.is_some()
            && !matches!(
                method,
                ShellMethod::Open | ShellMethod::PracticeOpen | ShellMethod::Practice
            )
        {
            return Ok(Turned::Reply(Err(self.refusal(ErrorCode::Usage.into()))));
        }
        // A refusal is kept for diagnostics once, where it is made.
        let mut noted = false;
        let result = match method {
            ShellMethod::CapturePolicy => answer::<shell_methods::CapturePolicy>(params, |request| {
                super::capture_policy(&request, &self.settings)
            }),
            ShellMethod::Open => answer::<shell_methods::Open>(params, |request| self.open(request)),
            ShellMethod::PracticeOpen => {
                answer::<shell_methods::PracticeOpen>(params, |request| self.open_practice(request))
            }
            ShellMethod::Practice => answer::<shell_methods::Practice>(params, |request| {
                self.practice.as_mut().ok_or(ErrorCode::BadInput)?.act(request)
            }),
            ShellMethod::Act => answer::<shell_methods::Act>(params, |intent| self.act(intent)),
            ShellMethod::Format => answer::<shell_methods::Format>(params, |_| self.read_format()),
            ShellMethod::ChangeFormat => {
                answer::<shell_methods::ChangeFormat>(params, |request| self.change_format(request))
            }
            ShellMethod::Forms => answer::<shell_methods::Forms>(params, |request| {
                super::forms(&self.engine, request, Cancellation::default()).map_err(|error| {
                    self.services.problems.note(method.as_str(), error.problem());
                    noted = true;
                    ErrorCode::Cancelled.into()
                })
            }),
            ShellMethod::SettingsRead => answer::<shell_methods::SettingsRead>(params, |request| {
                settings::native::read_settings(request, &self.owner())
            }),
            ShellMethod::SettingsChange => answer::<shell_methods::SettingsChange>(params, |request| {
                let engine = self.services.engine;
                settings::native::change_settings(request, &self.owner(), |library| {
                    // Validate a replacement off to the side so the current picker ticket stays usable.
                    super::open_library(&engine()?, library, false, &Cancellation::default())
                })
            }),
            ShellMethod::Diagnostics => {
                answer::<shell_methods::Diagnostics>(params, |request| self.diagnostics(request))
            }
            ShellMethod::Deliver => return self.deliver(params, grant),
        };
        if let Err(error) = &result
            && !noted
        {
            self.services.problems.note(method.as_str(), *error);
        }
        Ok(Turned::Reply(result.map_err(|error| self.refusal(error))))
    }

    fn owner(&self) -> Arc<Owner> {
        (self.services.settings)(self.settings.clone())
    }

    fn history(&self) -> Arc<History> {
        self.services.histories.of(&self.settings)
    }

    fn open(&mut self, request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        self.language = request.language;
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.paste_at_opening = false;
        self.site = super::open_site(&request);
        self.target = super::open_destination(&request);
        self.target_identity = request.identity.clone();
        let source = super::open_library_setting(&request, &self.settings)?;
        let resume = if self.session.scope().is_some() {
            self.session.take_resume(request.resume)
        } else if request.resume && self.history().enabled(&self.settings) {
            self.drafts.load().map(Into::into)
        } else {
            None
        };
        let mut error = None;
        if request.reload || source != self.source {
            // Each picker connection has its own library selection; file reads
            // and formatting still use the process's shared caches.
            self.engine = (self.services.engine)()?;
            self.source = None;
            let cancel = Cancellation::default();
            let opened = source.as_ref().map_or(Ok(()), |source| {
                super::open_library(&self.engine, source, request.reload, &cancel)
            });
            match opened {
                Ok(()) => self.source = source.clone(),
                Err(failure) => error = Some(failure),
            }
        }
        let recent = self.history().recent(&self.settings, self.target.as_ref());
        if resume.is_none() {
            let _ = self.drafts.save(&PickerDraft::default());
        }
        if !request.resume {
            if let Ok((_, prior)) = self.owner().change(|saved| {
                let prior = saved.device.picker_notices.clone();
                saved.device.picker_notices.previous_opening_offered = false;
                Ok::<_, settings::SettingsError>(prior)
            }) {
                self.session.begin_notices(prior);
            } else {
                self.session.suppress_notices();
            }
        }
        let (session, engine) = (&mut self.session, &self.engine);
        let result = super::open_result(
            &self.settings,
            self.target.as_ref(),
            self.site.as_ref(),
            source.as_ref(),
            error,
            request.language,
            |scope, opening| {
                let ready = opening.ready();
                session.open(
                    engine,
                    opening,
                    scope.clone(),
                    recent,
                    request.language,
                    resume.filter(|_| ready),
                )
            },
        );
        let ready = result
            .libraries
            .iter()
            .any(|library| library.condition == PickerLibraryCondition::Ready);
        // A ready opening writes what it holds, so a restored citation is as
        // fresh as its opening; one still loading leaves the file alone.
        self.saved = (!ready).then(|| (PickerDraft::default(), Instant::now()));
        if ready {
            self.keep();
        }
        self.paste_at_opening = result.paste_enabled && ready;
        Ok(result)
    }

    fn open_practice(&mut self, request: PickerPracticeOpenRequest) -> Result<PickerPracticeResult, EngineError> {
        self.language = request.language;
        let (practice, result) = PickerPractice::open(request.language)?;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.practice = Some(practice);
        Ok(result)
    }

    fn act(&mut self, intent: PickerIntent) -> Result<PickerState, EngineError> {
        if let PickerIntent::NoticeFeedback {
            opening,
            prompt,
            feedback,
        } = &intent
            && self.session.accepts_notice_feedback(*opening, *prompt, *feedback)
            && self
                .owner()
                .change(|saved| {
                    saved.device.picker_notices.record(*prompt, *feedback);
                    Ok::<_, settings::SettingsError>(())
                })
                .is_err()
        {
            self.session.suppress_notices();
            return Err(ErrorCode::SourceUnavailable.into());
        }
        let state = self.session.act(&self.engine, intent)?;
        self.keep();
        Ok(state)
    }

    fn read_format(&mut self) -> Result<PickerState, EngineError> {
        let owner = self.owner();
        let scope = super::read_format(&owner, self.target.as_ref(), self.site.as_ref())?;
        self.set_scope(&owner, scope)
    }

    fn change_format(&mut self, request: PickerChangeFormatRequest) -> Result<PickerState, EngineError> {
        let owner = self.owner();
        let scope = super::change_format(request, &owner, self.target.as_ref(), self.site.as_ref())?;
        self.set_scope(&owner, scope)
    }

    fn set_scope(&mut self, owner: &Owner, scope: PickerFormatScope) -> Result<PickerState, EngineError> {
        let read = owner.read();
        let saved = read.cites().map_err(crate::settings_backup::settings_code)?;
        let state = self.session.set_scope(&self.engine, scope, saved);
        self.keep();
        Ok(state)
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

    /// The held turn: the grant goes out through `grant`, and the turn ends
    /// with the shell's word on its native write.
    fn deliver(
        &mut self,
        params: &Value,
        grant: impl FnOnce(&PickerDeliverResult) -> io::Result<bool>,
    ) -> io::Result<Turned> {
        let method = ShellMethod::Deliver.as_str();
        let refuse = |connection: &Self, error: EngineError| {
            connection.services.problems.note(method, error);
            Ok(Turned::Reply(Err(connection.refusal(error))))
        };
        let (_turn, may_paste) = match &self.access {
            Access::Warm {
                turn,
                draining,
                unfenced,
            } => {
                let held = turn.lock().map_err(|_| io::Error::other("delivery unavailable"))?;
                if draining.load(Ordering::Acquire) {
                    return Ok(Turned::Draining);
                }
                // A pasting shell holds the endpoint fence for the whole turn.
                if let Some(unfenced) = unfenced
                    && unfenced()?
                {
                    return refuse(self, ErrorCode::BadInput.into());
                }
                (Some(held), unfenced.is_some())
            }
            Access::Private { paste } => (None, *paste),
        };
        let Ok(request) = decode::<shell_methods::Deliver>(params) else {
            return refuse(self, ErrorCode::BadInput.into());
        };
        let mut pasting = false;
        let (session, target, site) = (&self.session, self.target.as_ref(), self.site.as_ref());
        let delivered = super::deliver(
            &self.engine,
            &self.settings,
            request,
            // A copy-only connection is never granted a paste, whatever it asks.
            self.paste_at_opening && may_paste,
            target.map(|app| (app, self.target_identity.as_deref())),
            |saved| session.context_is_current(saved, target, site),
            |result: PickerDeliverResult| {
                pasting = result.paste;
                // The shell keeps the restart fence until its last native effect.
                grant(&result)
            },
        );
        match delivered {
            Ok((copied, items)) => {
                // A paste granted but never acknowledged may have happened:
                // it is not offered again after a restart.
                if pasting && copied.is_err() {
                    self.session.delivered();
                    self.keep();
                }
                if copied? {
                    let (settings, target) = (self.settings.clone(), self.target.clone());
                    self.history().record(&settings, target.as_ref(), &items);
                    self.session.delivered();
                    self.keep();
                } else {
                    // The write failed after its ticket was spent: render again.
                    self.session.forget_preview();
                }
                Ok(Turned::Delivered)
            }
            Err(error) if error == SessionError::from(CitationError::ChangedItem) => {
                self.session.forget_preview();
                Ok(Turned::Reply(Err(
                    self.refusal(EngineError::citation(CitationError::ChangedItem))
                )))
            }
            Err(error) => {
                self.services.problems.note(method, error.problem());
                Ok(Turned::Reply(Err(self.refusal(ErrorCode::Cancelled.into()))))
            }
        }
    }

    /// Save the citation when it changed, for an engine that takes over
    /// (decision 0065). Nothing is kept while recent citations are off, and a
    /// file that cannot be written costs only that.
    fn keep(&mut self) {
        let draft = if self.history().enabled(&self.settings) {
            self.session.draft()
        } else {
            PickerDraft::default()
        };
        let current = self.saved.as_ref().is_some_and(|(saved, at)| {
            *saved == draft && (draft.is_empty() || at.elapsed() < super::DRAFT_KEPT_FOR / 2)
        });
        if !current {
            let _ = self.drafts.save(&draft);
            self.saved = Some((draft, Instant::now()));
        }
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
