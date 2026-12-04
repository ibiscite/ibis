//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends with the shell's acknowledgment, or with its
//! connection closing.
use super::{Endpoint, Framed, Stream, WRITE_TIMEOUT, decode as decode_frame};
use crate::rpc;
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::picker::{
    PickerIntent, PickerLibraryCondition, PickerOpenRequest, PickerOpenResult, PickerPracticeRequest,
    PickerPracticeResult,
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, ItemRef};
use ibis_core::destination::{AppId, PASTE_DEADLINE_MS};
use ibis_engine::citations::SessionId;
use ibis_engine::picker::{self, Drafts, PickerDraft, PickerPractice, PickerSession};
use ibis_engine::recents::{List, SessionReferences};
use ibis_engine::{Cancellation, Engine, PickerMethod, PickerRow, diagnostics, picker_methods, protocol, settings};
use serde_json::Value;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

// Delivery owns the wire until acknowledgment. Ordinary turns answer once.
macro_rules! dispatch_picker {
    ($method:expr, $params:expr; $($row:ident => $handler:expr,)* ; deliver => $deliver:block) => {
        match $method {
            $(PickerMethod::$row => answer::<picker_methods::$row>($params, $handler),)*
            PickerMethod::Deliver => $deliver,
        }
    };
}

// Allow for the native post and the acknowledgement after the last possible paste.
const ACK_GRACE: Duration = Duration::from_millis(500);

/// How picker turns travel: frames in and out, and the shell's word, within
/// the paste deadline, that its native write ended.
pub(crate) trait Wire {
    fn request(&mut self) -> io::Result<Option<Value>>;
    fn send(&mut self, message: &Value) -> io::Result<()>;
    fn acknowledgement(&mut self) -> io::Result<bool>;
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_millis(PASTE_DEADLINE_MS) + ACK_GRACE
}

impl Wire for Framed {
    fn request(&mut self) -> io::Result<Option<Value>> {
        Framed::request(self)
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        Framed::send(self, message)
    }

    fn acknowledgement(&mut self) -> io::Result<bool> {
        let framed = self;
        // A stalled or partial frame closes the turn. A deadline bounds the
        // entire frame even if the peer makes intermittent progress.
        struct Until<'a> {
            reader: &'a mut BufReader<Stream>,
            deadline: Instant,
        }
        impl Read for Until<'_> {
            fn read(&mut self, destination: &mut [u8]) -> io::Result<usize> {
                let n = self.fill_buf()?.read(destination)?;
                self.consume(n);
                Ok(n)
            }
        }
        impl BufRead for Until<'_> {
            fn fill_buf(&mut self) -> io::Result<&[u8]> {
                let left = self.deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                self.reader.get_mut().set_timeouts(Some(left), WRITE_TIMEOUT)?;
                self.reader.fill_buf()
            }
            fn consume(&mut self, n: usize) {
                self.reader.consume(n);
            }
        }
        let mut reader = Until {
            reader: &mut framed.reader,
            deadline: deadline(),
        };
        let copied = decode_frame(protocol::read_frame(&mut reader))?.ok_or(io::ErrorKind::UnexpectedEof)?;
        framed.session()?;
        Ok(copied)
    }
}

/// A private engine's standard streams. One thread reads frames so that the
/// acknowledgement can wait with a deadline, as the socket does.
pub(crate) struct Pipes {
    frames: mpsc::Receiver<io::Result<Option<Value>>>,
    out: io::Stdout,
}

impl Pipes {
    pub(crate) fn standard() -> Self {
        let (sender, frames) = mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut input = BufReader::new(io::stdin());
            loop {
                let frame = decode_frame(protocol::read_frame(&mut input));
                let end = !matches!(frame, Ok(Some(_)));
                if sender.send(frame).is_err() || end {
                    break;
                }
            }
        });
        Self {
            frames,
            out: io::stdout(),
        }
    }
}

impl Wire for Pipes {
    fn request(&mut self) -> io::Result<Option<Value>> {
        self.frames.recv().unwrap_or(Ok(None))
    }

    fn send(&mut self, message: &Value) -> io::Result<()> {
        protocol::write_frame(&mut self.out.lock(), message).map_err(super::frame_error)
    }

    fn acknowledgement(&mut self) -> io::Result<bool> {
        let left = deadline().saturating_duration_since(Instant::now());
        match self.frames.recv_timeout(left) {
            Ok(frame) => serde_json::from_value(frame?.ok_or(io::ErrorKind::UnexpectedEof)?).map_err(io::Error::other),
            Err(mpsc::RecvTimeoutError::Timeout) => Err(io::ErrorKind::TimedOut.into()),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

pub(crate) struct History {
    refs: SessionReferences,
    enabled: Mutex<bool>,
}

impl History {
    fn open(path: &Path) -> Self {
        let enabled = Self::wanted(path);
        let refs = SessionReferences::default();
        *refs.lock() = List::open(path.with_file_name("recents.json"), enabled);
        if !enabled {
            let _ = ibis_engine::recents::clear_disabled(path);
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

struct Picker<'a> {
    host: &'a crate::headless::Host,
    settings: PathBuf,
    engine: Engine,
    source: Option<settings::LibrarySetting>,
    /// For Settings: the last library read apart from the one open here, as
    /// a reference count or the reason the read failed. A failed open or a
    /// replacement Settings validated sets it; a successful open clears it.
    checked: Option<(settings::LibrarySetting, Result<usize, Option<ErrorReason>>)>,
    target: Option<AppId>,
    target_identity: Option<String>,
    site: Option<AppId>,
    session: PickerSession,
    practice: Option<PickerPractice>,
    paste_at_opening: bool,
    drafts: Drafts,
    /// The citation last saved to `picker-draft.json`, and when, so typing
    /// alone writes nothing until the saved copy nears its expiry. None
    /// writes at the next turn.
    saved: Option<(PickerDraft, Instant)>,
}

impl Picker<'_> {
    /// What Settings may say about the library this daemon read last.
    fn opened(&self) -> Option<settings::native::Opened<'_>> {
        use settings::native::Opened;
        // The open library's live count outlasts an earlier check of the same library.
        let checked = self
            .checked
            .as_ref()
            .filter(|(library, _)| Some(library) != self.source.as_ref());
        match checked {
            Some((library, Ok(references))) => Some(Opened::Ready {
                library,
                references: *references,
            }),
            Some((library, Err(reason))) => Some(Opened::Failed {
                library,
                reason: *reason,
            }),
            None => {
                let library = self.source.as_ref()?;
                let (snapshot, _) = self.engine.health().ok()?;
                let references = ibis_engine::health::counts(&snapshot).values().sum();
                Some(Opened::Ready { library, references })
            }
        }
    }

    fn open(&mut self, request: PickerOpenRequest) -> Result<PickerOpenResult, EngineError> {
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.paste_at_opening = false;
        self.site = picker::open_site(&request);
        self.target = picker::open_destination(&request);
        self.target_identity = request.identity.clone();
        let source = picker::open_library_setting(&request, &self.settings)?;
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
            // and formatting still use the daemon's shared caches.
            self.engine = self.host.cli_engine()?;
            self.source = None;
            let cancel = Cancellation::default();
            let opened = source.as_ref().map_or(Ok(()), |source| {
                picker::open_library(&self.engine, source, request.reload, &cancel)
            });
            self.checked = None;
            match opened {
                Ok(()) => self.source = source.clone(),
                Err(failure) => {
                    self.checked = source.clone().map(|library| (library, Err(failure.reason)));
                    error = Some(failure);
                }
            }
        }
        let recent = self.history().recent(&self.settings, self.target.as_ref());
        // Each opening reads what settings choose for the picker.
        if let Ok(saved) = settings::load(&self.settings).cites() {
            self.session.set_choices(saved.portable.picker_choices());
        }
        if resume.is_none() {
            let _ = self.drafts.save(&PickerDraft::default());
        }
        if !request.resume {
            let owner = self.host.settings_for(self.settings.clone(), |_| {});
            if let Ok((_, prior)) = owner.change(|saved| {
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
        let result = picker::open_result(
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
            *saved == draft && (draft.is_empty() || at.elapsed() < picker::DRAFT_KEPT_FOR / 2)
        });
        if !current {
            let _ = self.drafts.save(&draft);
            self.saved = Some((draft, Instant::now()));
        }
    }

    fn history(&self) -> &History {
        self.host.picker_history.get_or_init(|| History::open(&self.settings))
    }

    fn practice(&mut self, request: PickerPracticeRequest) -> Result<PickerPracticeResult, EngineError> {
        match request {
            PickerPracticeRequest::Open { language } => {
                let choices = settings::load(&self.settings)
                    .cites()
                    .map(|saved| saved.portable.picker_choices())
                    .unwrap_or_default();
                let (practice, result) = PickerPractice::open(language, choices)?;
                self.engine.citations().invalidate(SessionId::PICKER);
                self.practice = Some(practice);
                Ok(result)
            }
            request => self.practice.as_mut().ok_or(ErrorCode::BadInput)?.act(request),
        }
    }
}

/// Who answers a picker connection, and whether its delivery may paste.
pub(crate) enum Access<'a> {
    /// The shell's own engine on its standard streams.
    Private { paste: bool },
    /// The warm daemon. A delivery turn holds its connection's `turn` lock,
    /// so a drain waits for the shell's acknowledgement. Only a shell that
    /// holds the endpoint's `delivery` fence through the turn may be granted
    /// a paste; with no fence the connection copies only.
    Warm {
        turn: &'a Mutex<()>,
        paste: Option<&'a Endpoint>,
    },
}

pub(super) const PRIVATE_PROFILE: &str = "com.ibiscite.ibis.native";

pub(crate) fn serve(
    wire: &mut impl Wire,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: Access<'_>,
    profile: &str,
) -> io::Result<()> {
    let config = ibis_engine::identity::config_dir().ok_or(io::ErrorKind::NotFound)?;
    let settings = config.join(profile).join("settings.json");
    let mut picker = Picker {
        host,
        drafts: Drafts::beside(&settings),
        settings,
        engine: host.cli_engine().map_err(|_| io::Error::other("engine unavailable"))?,
        source: None,
        checked: None,
        target: None,
        target_identity: None,
        site: None,
        session: PickerSession::default(),
        practice: None,
        paste_at_opening: false,
        saved: None,
    };
    while !draining.load(Ordering::Acquire) {
        let Some(frame) = wire.request()? else {
            break;
        };
        let request = match rpc::parse_message_for(&frame, PickerMethod::parse) {
            rpc::Message::Request(request) => request,
            rpc::Message::Reply(reply) => {
                wire.send(&reply)?;
                continue;
            }
            _ => continue,
        };
        let Some(id) = request.id else { continue };
        if picker.practice.is_some() && !matches!(request.method, PickerMethod::Open | PickerMethod::Practice) {
            wire.send(&rpc::failure(Some(&id), ErrorCode::Usage.into()))?;
            continue;
        }
        let params = request.params;
        // A refusal is kept for diagnostics once, before an arm flattens it.
        let mut noted = false;
        let result = dispatch_picker!(request.method, params;
            CapturePolicy => |request| picker::capture_policy(&request, &picker.settings),
            Open => |params| picker.open(params),
            Practice => |params| picker.practice(params),
            ChangeFormat => |request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                let scope = picker::change_format(request, &owner, picker.target.as_ref(), picker.site.as_ref())?;
                if picker.session.scope() != Some(&scope) {
                    picker.engine.citations().invalidate(SessionId::PICKER);
                }
                let state = picker.session.set_scope(&picker.engine, scope);
                picker.keep();
                Ok(state)
            },
            Act => |intent| {
                if let PickerIntent::NoticeFeedback {
                    opening,
                    prompt,
                    feedback,
                } = &intent
                    && picker.session.accepts_notice_feedback(*opening, *prompt, *feedback)
                {
                    let owner = host.settings_for(picker.settings.clone(), |_| {});
                    if owner
                        .change(|saved| {
                            saved.device.picker_notices.record(*prompt, *feedback);
                            Ok::<_, settings::SettingsError>(())
                        })
                        .is_err()
                    {
                        picker.session.suppress_notices();
                        return Err(ErrorCode::SourceUnavailable.into());
                    }
                }
                if let PickerIntent::NoticeContext { offers, .. } = &intent
                    && picker.session.notice_memory().clone().offered(offers)
                {
                    // Saved for the next opening; this one forgets the answer either way.
                    let owner = host.settings_for(picker.settings.clone(), |_| {});
                    let _ = owner.change(|saved| {
                        saved.device.picker_notices.offered(offers);
                        Ok::<_, settings::SettingsError>(())
                    });
                }
                let state = picker.session.act(&picker.engine, intent)?;
                picker.keep();
                Ok(state)
            },
            SettingsRead => |request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                settings::native::read_settings(request, &owner, picker.opened().as_ref())
            },
            SettingsChange => |request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                let mut checked = None;
                let saved = {
                    let opened = picker.opened();
                    settings::native::change_settings(request, &owner, opened.as_ref(), |library| {
                        // Validate a replacement off to the side so the current picker ticket stays usable.
                        let engine = host.cli_engine()?;
                        picker::open_library(&engine, library, false, &Cancellation::default())?;
                        let (snapshot, _) = engine.health()?;
                        let references = ibis_engine::health::counts(&snapshot).values().sum();
                        checked = Some((library.clone(), Ok(references)));
                        Ok(references)
                    })?
                };
                if checked.is_some() {
                    picker.checked = checked;
                }
                // A changed key, size or row detail reaches the open picker's next reply,
                // and a reset format takes over the open citation.
                if let Ok(settings) = owner.read().cites() {
                    let rows_changed = picker.session.set_choices(settings.portable.picker_choices());
                    let scope = picker.session.scope().map(|_| {
                        picker::for_destination(&settings, picker.target.as_ref(), picker.site.as_ref())
                    });
                    match scope {
                        Some(scope) if picker.session.scope() != Some(&scope) => {
                            picker.engine.citations().invalidate(SessionId::PICKER);
                            picker.session.set_scope(&picker.engine, scope);
                        }
                        Some(_) if rows_changed => {
                            picker.session.refresh(&picker.engine);
                        }
                        _ => (),
                    }
                }
                Ok(saved)
            },
            SettingsSearch => |request| Ok(settings::declaration::search(&request)),
            SettingsFile => |_request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                Ok(settings::native::settings_file(&owner))
            },
            Forms => |params| {
                picker::forms(&picker.engine, params, Cancellation::default()).map_err(|error| {
                    host.problems.note(request.method.as_str(), error.problem());
                    noted = true;
                    ErrorCode::Cancelled.into()
                })
            },
            Diagnostics => |request| {
                let cancel = Cancellation::default();
                let (_, libraries) = picker.engine.health()?;
                Ok(diagnostics::report(diagnostics::Facts {
                    engine: match &access {
                        Access::Warm { .. } => AnsweringEngine::Daemon,
                        Access::Private { .. } => AnsweringEngine::Private,
                    },
                    sources: libraries.iter().map(diagnostics::source).collect(),
                    // Opening any library saves the key the same way; inspecting it
                    // instead would fix an unsaved key for this whole process.
                    checks: diagnostics::checks(
                        Some(picker.settings.clone()),
                        Ok(ibis_engine::identity::ids_last()),
                        &cancel,
                    ),
                    problems: host.problems.latest(),
                    shell: request.shell,
                }))
            },
            ; deliver => {
                let (_turn, fence, may_paste) = match &access {
                    Access::Warm { turn, paste } => (
                        Some(turn.lock().map_err(|_| io::Error::other("delivery unavailable"))?),
                        *paste,
                        paste.is_some(),
                    ),
                    Access::Private { paste } => (None, None, *paste),
                };
                if draining.load(Ordering::Acquire) {
                    return Ok(());
                }
                // A pasting shell holds the endpoint fence for the whole turn.
                let unfenced = match fence {
                    Some(endpoint) => endpoint.0.lock("delivery")?.is_some(),
                    None => false,
                };
                if unfenced {
                    Err(ErrorCode::BadInput.into())
                } else if let Ok(params) = decode::<picker_methods::Deliver>(params) {
                    let mut pasting = false;
                    match picker::deliver(
                        &picker.engine,
                        &picker.settings,
                        params,
                        // A copy-only connection is never granted a paste, whatever it asks.
                        picker.paste_at_opening && may_paste,
                        picker
                            .target
                            .as_ref()
                            .map(|app| (app, picker.target_identity.as_deref())),
                        |saved| {
                            picker.session.scope().is_some_and(|scope| {
                                picker::scope_is_current(scope, saved, picker.target.as_ref(), picker.site.as_ref())
                            })
                        },
                        |grant: <picker_methods::Deliver as PickerRow>::Result| {
                            pasting = grant.paste;
                            wire.send(&rpc::success(&id, serde_json::to_value(grant)?))?;
                            // The client keeps the restart fence until its last native effect.
                            wire.acknowledgement()
                        },
                    ) {
                        Ok((copied, items)) => {
                            // A paste granted but never acknowledged may have
                            // happened: it is not offered again after a restart.
                            if pasting && copied.as_ref().is_err() {
                                picker.session.delivered();
                                picker.keep();
                            }
                            if copied? {
                                picker
                                    .history()
                                    .record(&picker.settings, picker.target.as_ref(), &items);
                                picker.session.delivered();
                                picker.keep();
                            } else {
                                // The write failed after its ticket was spent: render again.
                                picker.session.forget_preview();
                            }
                            continue;
                        }
                        Err(error) => {
                            host.problems.note(request.method.as_str(), error.problem());
                            noted = true;
                            Err(ErrorCode::Cancelled.into())
                        }
                    }
                } else {
                    Err(ErrorCode::BadInput.into())
                }
            }
        );
        wire.send(&match result {
            Ok(value) => rpc::success(&id, value),
            Err(error) => {
                if !noted {
                    host.problems.note(request.method.as_str(), error);
                }
                rpc::failure(Some(&id), error)
            }
        })?;
    }
    Ok(())
}

fn decode<M: PickerRow>(params: &Value) -> Result<M::Params, EngineError> {
    serde_json::from_value(params.clone()).map_err(|_| ErrorCode::BadInput.into())
}

fn answer<M: PickerRow>(
    params: &Value,
    handler: impl FnOnce(M::Params) -> Result<M::Result, EngineError>,
) -> Result<Value, EngineError> {
    let reply = handler(decode::<M>(params)?)?;
    serde_json::to_value(reply).map_err(|_| ErrorCode::Internal.into())
}
