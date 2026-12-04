//! A native picker's ordered RPC turns, over the daemon's socket or, with no
//! daemon, over the standard streams of an engine the shell started for
//! itself. A delivery turn ends with the shell's acknowledgment, or with its
//! connection closing.
use super::{Endpoint, Framed, Stream, WRITE_TIMEOUT, decode as decode_frame};
use crate::rpc;
use ibis_core::contract::diagnostics::AnsweringEngine;
use ibis_core::contract::picker::{
    PickerChangeFormatRequest, PickerEditorAnswer, PickerEditorWaitRequest, PickerIntent, PickerLibraryCondition,
    PickerOpenRequest, PickerOpenResult, PickerPracticeRequest, PickerPracticeResult,
};
use ibis_core::contract::{EngineError, ErrorCode, ItemRef};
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
    /// The editor request this opening answers.
    editor: Option<u64>,
    /// This connection waits for editor requests: the endpoint may listen.
    waiting: Option<super::editors::Attached>,
}

impl Picker<'_> {
    /// The daemon's editor endpoint; a shell's own engine has none.
    fn editors(&self, access: &Access<'_>) -> Option<std::sync::Arc<super::editors::Editors>> {
        matches!(access, Access::Warm { .. }).then(|| {
            self.host
                .editors
                .get_or_init(|| super::editors::Editors::new(self.host.settings_for(self.settings.clone(), |_| {})))
                .clone()
        })
    }

    /// Leave the editor request this opening answered, ending it.
    fn leave_editor(&mut self) {
        if let Some(id) = self.editor.take()
            && let Some(editors) = self.host.editors.get()
        {
            editors.cancel(id);
        }
    }

    fn open(&mut self, request: PickerOpenRequest, access: &Access<'_>) -> Result<PickerOpenResult, EngineError> {
        // A new opening answers only the request it names; any other ends.
        let editor = match request.editor {
            Some(id) => {
                let waiting = self
                    .editors(access)
                    .and_then(|editors| editors.request(id))
                    .ok_or(ErrorCode::NotFound)?;
                if self.editor != Some(id) {
                    self.leave_editor();
                }
                self.editor = Some(id);
                Some(waiting)
            }
            None => {
                self.leave_editor();
                None
            }
        };
        self.practice = None;
        self.engine.citations().invalidate(SessionId::PICKER);
        self.paste_at_opening = false;
        self.site = picker::open_site(&request);
        self.target = picker::open_destination(&request);
        self.target_identity = request.identity.clone();
        let source = picker::open_library_setting(&request, &self.settings)?;
        let resume = if editor.is_some() {
            None
        } else if self.session.scope().is_some() {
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
            editor.as_ref().map_or(
                picker::Opening::Destination {
                    app: self.target.as_ref(),
                    site: self.site.as_ref(),
                },
                picker::Opening::Editor,
            ),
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
                let (practice, result) = PickerPractice::open(language)?;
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
        target: None,
        target_identity: None,
        site: None,
        session: PickerSession::default(),
        practice: None,
        paste_at_opening: false,
        saved: None,
        editor: None,
        waiting: None,
    };
    let served = serve_turns(wire, &mut picker, host, draining, &access);
    // A closed picker answers nobody: its editor hears that it was cancelled.
    picker.leave_editor();
    served
}

fn serve_turns(
    wire: &mut impl Wire,
    picker: &mut Picker<'_>,
    host: &crate::headless::Host,
    draining: &AtomicBool,
    access: &Access<'_>,
) -> io::Result<()> {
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
            Open => |params| picker.open(params, access),
            EditorWait => |request: PickerEditorWaitRequest| {
                let editors = picker.editors(access).ok_or(ErrorCode::Usage)?;
                if picker.waiting.is_none() {
                    picker.waiting = Some(editors.attach());
                }
                Ok(editors.wait(request.after))
            },
            Practice => |params| picker.practice(params),
            ChangeFormat => |request: PickerChangeFormatRequest| {
                if picker.editor.is_some() {
                    // An editor's format stays the one it asked for: a read leaves it.
                    let reading = request.expected.is_none() && request.remember.is_none() && request.forget.is_none();
                    if reading {
                        Ok(picker.session.refresh(&picker.engine))
                    } else {
                        Err(ErrorCode::Usage.into())
                    }
                } else {
                    let owner = host.settings_for(picker.settings.clone(), |_| {});
                    let scope = picker::change_format(request, &owner, picker.target.as_ref(), picker.site.as_ref())?;
                    if picker.session.scope() != Some(&scope) {
                        picker.engine.citations().invalidate(SessionId::PICKER);
                    }
                    let state = picker.session.set_scope(&picker.engine, scope);
                    picker.keep();
                    Ok(state)
                }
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
                let dismissed = matches!(intent, PickerIntent::Dismiss);
                let state = picker.session.act(&picker.engine, intent)?;
                // Closing the picker is how a person says no to an editor.
                if dismissed {
                    picker.leave_editor();
                }
                picker.keep();
                Ok(state)
            },
            SettingsRead => |request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                let mut saved = settings::native::read_settings(request, &owner)?;
                if let Some(editors) = picker.editors(access) {
                    saved.editor_endpoint = editors.status(saved.editor_endpoint);
                }
                Ok(saved)
            },
            SettingsChange => |request| {
                let owner = host.settings_for(picker.settings.clone(), |_| {});
                let saved = settings::native::change_settings(request, &owner, |library| {
                    // Validate a replacement off to the side so the current picker ticket stays usable.
                    picker::open_library(&host.cli_engine()?, library, false, &Cancellation::default())
                })?;
                let mut saved = saved;
                if let Some(editors) = picker.editors(access) {
                    // The listener follows the switch before Settings hears back.
                    editors.apply();
                    saved.editor_endpoint = editors.status(saved.editor_endpoint);
                }
                Ok(saved)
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
                    // An editor's opening sends the citation there, never pastes.
                    let editor = picker
                        .editor
                        .and_then(|id| Some((id, host.editors.get()?.clone())));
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
                        |saved| match &editor {
                            Some((request, editors)) => editors
                                .request(*request)
                                .is_some_and(|waiting| picker.session.answers_editor(&waiting)),
                            None => picker.session.scope().is_some_and(|scope| {
                                picker::scope_is_current(scope, saved, picker.target.as_ref(), picker.site.as_ref())
                            }),
                        },
                        |mut grant: <picker_methods::Deliver as PickerRow>::Result| {
                            if let Some((request, editors)) = &editor {
                                let Some(waiting) = editors.request(*request) else {
                                    // It ended as the person chose: nothing is sent or written.
                                    wire.send(&rpc::failure(Some(&id), ErrorCode::Cancelled.into()))?;
                                    return Ok(false);
                                };
                                grant.paste = false;
                                grant.give_back = false;
                                grant.editor = Some(PickerEditorAnswer {
                                    copy: waiting.clipboard,
                                });
                                let text = grant.text.clone();
                                // The editor hears once the shell's own copy is done, so
                                // nothing the answer sets off can interrupt that copy. The
                                // person chose: it hears even when the shell has gone.
                                let written = serde_json::to_value(grant)
                                    .map_err(io::Error::from)
                                    .and_then(|grant| wire.send(&rpc::success(&id, grant)))
                                    .and_then(|()| wire.acknowledgement());
                                editors.answer(*request, &text);
                                return written;
                            }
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
                            if editor.is_some() {
                                picker.editor = None;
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
