//! The shell's side of the picker connection: typed turns over the engine's
//! shell methods, relayed to the warm engine by `ibis __picker_daemon`.
use ibis_core::contract::diagnostics::{DiagnosticsRequest, ShellFacts};
use ibis_core::contract::events::{Change, Event, Subscribe};
use ibis_core::contract::home::{
    HomeJobRequest, HomeJobState, HomeLibraryOverview, HomeModel, HomeOverviewRequest, HomeReadRequest,
    HomeStartRequest, HomeWork,
};
use ibis_core::contract::picker::{
    DeliveryAck, DeliveryId, DeliveryIntent, DeliveryReceipt, NoticeFeedback, NoticePrompt, PickerAction,
    PickerActionId, PickerChangeFormatRequest, PickerDeliverRequest, PickerDeliveryReceiptRequest, PickerDragRequest,
    PickerDragResult, PickerEditorWaitRequest, PickerEditorWaitResult, PickerFormatMenu, PickerFormatMenuRequest,
    PickerFormatPreviewRequest, PickerFormatPreviewResult, PickerFormsRequest, PickerIntent, PickerOpenRequest,
    PickerOpenResult, PickerPeek, PickerPeekRequest, PickerPracticeOpenRequest, PickerPracticeRequest,
    PickerPracticeResult, PickerPresentation, PickerRow, PickerScreen, PickerState, PickerWhyFormat,
    PickerWhyFormatRequest, RecentCopy, ShellError,
};
use ibis_core::contract::preview::PreviewReply;
use ibis_core::contract::settings::{
    Preference, PreferenceValue, SettingsAiChangeRequest, SettingsAiRequest, SettingsAiResult, SettingsBackupRequest,
    SettingsBackupResult, SettingsChangeRequest, SettingsDetailRequest, SettingsFile, SettingsFileRequest,
    SettingsReadRequest, SettingsResult, ZoteroPresence,
};
use ibis_core::contract::system_actions::{
    AiAdditionState, CitationReview, IntegrationAction, IntegrationRequest, IntegrationResult, MaintenanceRequest,
    MaintenanceResult, SystemAction, SystemActionRequest, SystemActionResult, SystemCitation, SystemReferenceChange,
    SystemReferenceChanged,
};
use ibis_core::contract::{ErrorCode, ItemRef};
use ibis_core::destination::CopyReason;
use ibis_engine::settings::detail::SettingsDetailResult;
use ibis_engine::{ShellRow, catalogue, protocol, shell_methods};
use serde::Serialize;
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{broadcast, mpsc as events};

pub enum Notice {
    Library(Box<PickerOpenResult>),
    Picker(Box<Change>),
}
pub type Completion = Option<(u64, Arc<PreviewReply>)>;

/// Independent system actions must not block the picker's input and delivery queue.
pub async fn system_call<T: Send + 'static>(
    run: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    match gtk::gio::spawn_blocking(move || {
        let (_relay, mut stream) = Process::start()?;
        run(&mut stream)
    })
    .await
    {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) if error.get_ref().is_some_and(|cause| cause.is::<Refusal>()) => Err(error.to_string()),
        _ => Err(crate::word("picker-native-request-failed")),
    }
}

pub struct Process(Arc<Mutex<Child>>);

impl Process {
    pub fn start() -> io::Result<(Self, Stream)> {
        let binary = std::env::current_exe()?.with_file_name("ibis");
        let mut command = Command::new(binary);
        command
            .arg("__picker_daemon")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let child = Process(Arc::new(Mutex::new(command.spawn()?)));
        let (changed, changes) = events::unbounded_channel();
        let (done, _) = broadcast::channel::<Completion>(64);
        let completions = done.downgrade();
        let mut subscription = None;
        let pipe = protocol::PipeClient::observing(child.0.clone(), move |mut frame| {
            if frame.get("id").is_some() {
                let result = &frame["result"];
                if let (Some(epoch), Some(sequence), Some(session)) = (
                    result["epoch"].as_u64(),
                    result["sequence"].as_u64(),
                    result["session"].as_str(),
                ) {
                    subscription = Some((epoch, sequence, session.to_owned()));
                }
                return Some(frame);
            }
            if frame["jsonrpc"] != "2.0" {
                return Some(frame);
            }
            if frame["method"] == "ibis/changed" {
                let Some((epoch, sequence, session)) = &mut subscription else {
                    return None;
                };
                let Ok(change) = serde_json::from_value::<Change>(frame["params"].take()) else {
                    let _ = done.send(None);
                    return None;
                };
                if change.epoch != *epoch || change.sequence <= *sequence {
                    return None;
                }
                *sequence = change.sequence;
                if change.session.as_ref() != Some(session) {
                    return None;
                }
                match &change.event {
                    Event::Preview { job, reply } if change.revision == *job => {
                        let _ = done.send(Some((*job, reply.clone())));
                    }
                    Event::Peek { .. } | Event::Suggestion { .. } => {
                        let _ = changed.send(Notice::Picker(Box::new(change)));
                    }
                    _ => {}
                }
                return None;
            }
            if frame["method"] == "ibis/libraryChanged" {
                if let Ok(opened) = serde_json::from_value(frame["params"].take()) {
                    let _ = changed.send(Notice::Library(opened));
                }
                return None;
            }
            Some(frame)
        })?;
        let mut stream = Stream {
            pipe,
            changes: Some(changes),
            grant_until: None,
            id: 0,
            editor: None,
            zotero: None,
            previous_zotero: false,
            completions,
            subscribed: false,
            app: None,
        };
        // One engine serves shells in different languages, and a connection
        // speaks English until told otherwise: name any other first, so every
        // reply on the connection is in it.
        if catalogue::language() != ibis_core::contract::Language::default() {
            stream.call::<shell_methods::Hello>(&ibis_core::contract::picker::PickerHelloRequest {
                language: catalogue::language(),
            })?;
        }
        Ok((child, stream))
    }
    pub fn close(mut self) {
        self.stop();
        std::thread::spawn(move || {
            let _ = self.child().wait();
        });
    }

    pub fn id(&self) -> u32 {
        self.child().id()
    }

    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn stop(&mut self) {
        // Ibis handles SIGTERM by stopping and reaping its parser children.
        let mut child = self.child();
        if let Ok(None) = child.try_wait()
            && let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32)
        {
            let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
        let _ = self.child().wait();
    }
}

/// Stop an engine process that a blocked worker thread still holds, as Ibis quits.
pub fn terminate(id: u32) {
    if let Some(pid) = rustix::process::Pid::from_raw(id as i32) {
        let _ = rustix::process::kill_process(pid, rustix::process::Signal::TERM);
    }
}

pub struct Stream {
    pipe: protocol::PipeClient,
    grant_until: Option<Instant>,
    pub changes: Option<events::UnboundedReceiver<Notice>>,
    id: u64,
    editor: Option<String>,
    zotero: Option<ZoteroPresence>,
    previous_zotero: bool,
    app: Option<crate::desktop_focus::App>,
    completions: broadcast::WeakSender<Completion>,
    subscribed: bool,
}

pub enum Turn {
    /// Open the picker, continuing any unfinished citation.
    Open {
        editor: Option<String>,
        file: Option<String>,
        reload: bool,
        summoned: bool,
        paste_ready: bool,
        /// The app the picker was summoned over, when Linux can name it.
        app: Option<crate::desktop_focus::App>,
    },
    ReadSettings,
    ReadAiAdditions,
    CopyRecent(RecentCopy, Option<String>),
    SetPreference(Preference, PreferenceValue),
    SetEditorEndpoint(bool),
    /// Where the person writes, from Welcome; the first that takes keys sets the key format.
    ChooseWritingPlaces(Vec<ibis_core::contract::settings::WritingPlace>),
    UseRecommended(bool),
    SetUnpaywallEmail(Option<String>),
    SetKey(PickerActionId, Option<String>),
    OpenSettingsFile,
    ResetSettings,
    ClearHistory,
    UndoReset(u64),
    PauseAi(bool),
    InputUsed(Option<PickerActionId>, bool),
    NoticeShown(u64, NoticePrompt),
    ChooseLibrary(String),
    CreateLibrary(String),
    ChooseZotero,
    RestoreNightly,
    Discover,
    Edit(PickerIntent),
    Forms(PickerFormsRequest),
    PracticeOpen,
    Practice(PickerPracticeRequest),
    Search(String),
    Move(i32),
    Highlight(ItemRef),
    UseFormat(String),
    FormatMenu(u64, PickerFormatMenuRequest),
    FormatPreview(u64, PickerFormatPreviewRequest),
    WhyFormat(PickerWhyFormatRequest),
    Peek(PickerPeekRequest),
    Diagnostics(ShellFacts),
    ChangeFormat(PickerChangeFormatRequest),
    RunPalette(Option<ItemRef>),
    Online(PickerActionId),
    Copy(Preview, String, DeliveryIntent),
}

pub enum Reply {
    Opened(Box<PickerOpenResult>, Option<Box<SettingsResult>>),
    Settings(Box<SettingsResult>),
    /// The settings file is there for its editor, even when it cannot be read.
    SettingsFile(SettingsFile),
    State(Box<PickerState>),
    Copy(ibis_core::contract::picker::PickerDeliverResult, DeliveryId),
    Forms(ibis_core::contract::FormDetails),
    FormatMenu(u64, PickerFormatMenuRequest, PickerFormatMenu),
    FormatPreview(u64, PickerFormatPreviewRequest, PickerFormatPreviewResult),
    WhyFormat(PickerWhyFormatRequest, PickerWhyFormat),
    Peek(PickerPeekRequest, PickerPeek),
    /// The diagnostics report as plain text: codes and counts, never library data.
    Diagnostics(String),
    Practice(Box<PickerPracticeResult>),
    AiAdditions(Box<AiAdditionState>),
    Recent(SystemCitation),
}

pub type Row = PickerRow;

/// One of the actions the engine offers on this screen.
pub fn action(screen: &PickerScreen, id: PickerActionId) -> Option<&PickerAction> {
    screen.actions.iter().find(|action| action.id == id)
}
pub type Preview = ibis_core::contract::picker::PickerPreviewResult;

/// The byline date; the engine leaves `date_text` out when the row hides its year.
pub fn row_date(row: &PickerRow) -> Option<&str> {
    date(row.date_text.as_deref())
}

fn date(date_text: Option<&str>) -> Option<&str> {
    date_text.map(str::trim).filter(|date| !date.is_empty())
}

impl Stream {
    pub fn drag(&mut self, request: &PickerDragRequest) -> io::Result<PickerDragResult> {
        self.call::<shell_methods::Drag>(request)
    }

    pub fn settings_detail(&mut self, request: &SettingsDetailRequest) -> io::Result<SettingsDetailResult> {
        self.call::<shell_methods::SettingsDetail>(request)
    }

    pub fn updates(
        &mut self,
        request: &ibis_core::contract::settings::UpdatesRequest,
    ) -> io::Result<ibis_core::contract::settings::UpdatesResult> {
        self.call::<shell_methods::Updates>(request)
    }

    pub fn change_settings(&mut self, request: &SettingsChangeRequest) -> io::Result<SettingsResult> {
        self.call::<shell_methods::SettingsChange>(request)
    }

    pub fn backup_settings(&mut self, file: String, importing: bool) -> io::Result<SettingsBackupResult> {
        let request = SettingsBackupRequest { file };
        if importing {
            self.call::<shell_methods::SettingsImport>(&request)
        } else {
            self.call::<shell_methods::SettingsExport>(&request)
        }
    }

    pub fn integration(&mut self, action: IntegrationAction) -> io::Result<IntegrationResult> {
        self.call::<shell_methods::Integration>(&IntegrationRequest {
            language: catalogue::language(),
            action,
            server_ready: None,
            placement_blocked: None,
        })
    }

    pub fn maintain(&mut self, request: &MaintenanceRequest) -> io::Result<MaintenanceResult> {
        self.call::<shell_methods::Maintenance>(request)
    }

    pub fn ai_settings(&mut self, request: Option<&SettingsAiChangeRequest>) -> io::Result<SettingsAiResult> {
        match request {
            Some(request) => self.call::<shell_methods::SettingsAiChange>(request),
            None => self.call::<shell_methods::SettingsAi>(&SettingsAiRequest {}),
        }
    }

    pub fn turn(&mut self, turn: Turn) -> io::Result<Reply> {
        match turn {
            Turn::Open {
                editor,
                file,
                reload,
                summoned,
                paste_ready,
                app,
            } => {
                self.app = app;
                self.open(editor, file, reload, summoned, paste_ready)
                    .map(|opened| Reply::Opened(Box::new(opened), None))
            }
            Turn::CopyRecent(copy, file) => {
                let action = SystemAction::Recent {
                    id: copy.id,
                    bibliography: copy.bibliography,
                };
                match self.call::<shell_methods::SystemAction>(&SystemActionRequest {
                    file,
                    action,
                    language: catalogue::language(),
                })? {
                    SystemActionResult::Citation { citation } => Ok(Reply::Recent(citation)),
                    _ => Err(io::ErrorKind::InvalidData.into()),
                }
            }
            Turn::ReadAiAdditions => self.ai_additions(0).map(Box::new).map(Reply::AiAdditions),
            Turn::ReadSettings => self
                .call::<shell_methods::SettingsRead>(&SettingsReadRequest::Read {})
                .map(Box::new)
                .map(Reply::Settings),
            Turn::SetPreference(key, value) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::Set { key, value })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::SetEditorEndpoint(on) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::SetEditorEndpoint { on })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::ChooseWritingPlaces(places) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::ChooseWritingPlaces { places })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::UseRecommended(on) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::UseRecommended { on })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::SetUnpaywallEmail(email) => self
                .change_settings(&SettingsChangeRequest::SetUnpaywallEmail { email })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::SetKey(command, binding) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::SetKey { command, binding })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::OpenSettingsFile => self
                .call::<shell_methods::SettingsFile>(&SettingsFileRequest {})
                .map(Reply::SettingsFile),
            Turn::ResetSettings => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::ResetAll {})
                .map(Box::new)
                .map(Reply::Settings),
            Turn::ClearHistory => self
                .change_settings(&SettingsChangeRequest::ClearHistory {})
                .map(Box::new)
                .map(Reply::Settings),
            Turn::PauseAi(paused) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::PauseAi { paused })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::UndoReset(token) => self
                .call::<shell_methods::SettingsChange>(&SettingsChangeRequest::UndoReset { token })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::InputUsed(action, mouse) => self.act(&PickerIntent::InputUsed { action, mouse }),
            Turn::NoticeShown(opening, prompt) => self.act(&PickerIntent::NoticeFeedback {
                opening,
                prompt,
                feedback: NoticeFeedback::Shown,
            }),
            Turn::Discover => {
                let result = self.call::<shell_methods::SettingsRead>(&SettingsReadRequest::Discover {})?;
                self.zotero = result.zotero_presence;
                self.previous_zotero = result.previous_nightly_zotero.is_some();
                Ok(Reply::Settings(Box::new(result)))
            }
            Turn::ChooseLibrary(_) | Turn::CreateLibrary(_) | Turn::ChooseZotero | Turn::RestoreNightly => {
                let request = match turn {
                    Turn::ChooseLibrary(file) => SettingsChangeRequest::ChooseFile { file },
                    Turn::CreateLibrary(file) => SettingsChangeRequest::CreateFile { file },
                    Turn::ChooseZotero => SettingsChangeRequest::ChooseZotero {},
                    Turn::RestoreNightly => SettingsChangeRequest::RestoreNightly {},
                    _ => unreachable!(),
                };
                let saved = self.call::<shell_methods::SettingsChange>(&request)?;
                self.open(self.editor.clone(), None, false, false, false)
                    .map(|opened| Reply::Opened(Box::new(opened), Some(Box::new(saved))))
            }
            Turn::Edit(intent) => self.act(&intent),
            Turn::Forms(request) => self.call::<shell_methods::Forms>(&request).map(Reply::Forms),
            Turn::PracticeOpen => self
                .call::<shell_methods::PracticeOpen>(&PickerPracticeOpenRequest {
                    language: catalogue::language(),
                })
                .map(Box::new)
                .map(Reply::Practice),
            Turn::Practice(request) => self
                .call::<shell_methods::Practice>(&request)
                .map(Box::new)
                .map(Reply::Practice),
            Turn::Search(query) => self.act(&PickerIntent::Type { query }),
            Turn::Move(step) => self.act(&PickerIntent::Move { step }),
            Turn::Highlight(item) => self.act(&PickerIntent::Highlight { item }),
            Turn::RunPalette(item) => self.act(&PickerIntent::RunPalette { item }),
            Turn::Online(command) => self.act(&PickerIntent::Online { command }),
            Turn::UseFormat(id) => self.act(&PickerIntent::UseFormat { id: Some(id) }),
            Turn::FormatMenu(generation, request) => self
                .call::<shell_methods::FormatMenu>(&request)
                .map(|result| Reply::FormatMenu(generation, request, result)),
            Turn::FormatPreview(generation, request) => self
                .call::<shell_methods::FormatPreview>(&request)
                .map(|result| Reply::FormatPreview(generation, request, result)),
            Turn::WhyFormat(request) => self
                .call::<shell_methods::WhyFormat>(&request)
                .map(|result| Reply::WhyFormat(request, result)),
            Turn::Peek(request) => self
                .call::<shell_methods::Peek>(&request)
                .map(|result| Reply::Peek(request, result)),
            Turn::Diagnostics(facts) => self
                .call::<shell_methods::Diagnostics>(&DiagnosticsRequest { shell: Some(facts) })
                .map(|report| Reply::Diagnostics(report.text)),
            Turn::ChangeFormat(request) => self
                .call::<shell_methods::ChangeFormat>(&request)
                .map(Box::new)
                .map(Reply::State),
            Turn::Copy(preview, delivery, intent) => {
                let delivery = DeliveryId::try_from(delivery).map_err(|_| io::ErrorKind::InvalidData)?;
                let grant = self.call::<shell_methods::Deliver>(&PickerDeliverRequest {
                    ticket: preview.ticket,
                    content_hash: preview.content_hash,
                    intent,
                    delivery: delivery.clone(),
                })?;
                Ok(Reply::Copy(grant, delivery))
            }
        }
    }

    fn open(
        &mut self,
        editor: Option<String>,
        file: Option<String>,
        reload: bool,
        summoned: bool,
        paste_ready: bool,
    ) -> io::Result<PickerOpenResult> {
        let presentation = editor.is_none().then_some(PickerPresentation {
            copy: (!paste_ready).then_some(CopyReason::PasteUnavailable),
            paste_ready,
            target_name: self.app.as_ref().and_then(|app| app.name.clone()),
            zotero_presence: self.zotero,
            has_previous_zotero: self.previous_zotero,
            word_pane: false,
        });
        self.subscribe()?;
        let opened = self.call::<shell_methods::Open>(&PickerOpenRequest {
            app_run: editor.is_none().then(|| app_run().to_owned()),
            history_document: None,
            editor: editor.clone(),
            file,
            app: editor
                .is_none()
                .then(|| self.app.as_ref().map(|app| app.id.clone()))
                .flatten(),
            identity: None,
            site: None,
            language: catalogue::language(),
            presentation: presentation.clone(),
            reload,
            resume: true,
            rows_first: true,
            summoned: Some(summoned),
        })?;
        self.editor = editor;
        Ok(opened)
    }

    fn act(&mut self, intent: &PickerIntent) -> io::Result<Reply> {
        if matches!(intent, PickerIntent::Dismiss) {
            self.editor = None;
        }
        self.call::<shell_methods::Act>(intent)
            .map(|state| Reply::State(Box::new(state)))
    }

    /// The Ibis window's sections and words.
    pub fn home_model(&mut self) -> io::Result<HomeModel> {
        self.call::<shell_methods::HomeModel>(&HomeReadRequest {
            language: catalogue::language(),
        })
    }

    /// The Library page the window starts on with no document.
    pub fn home_overview(&mut self, library_file: Option<String>) -> io::Result<HomeLibraryOverview> {
        self.call::<shell_methods::HomeOverview>(&HomeOverviewRequest {
            language: catalogue::language(),
            library_file,
        })
    }

    pub fn undo_project(
        &mut self,
        append: &ibis_core::contract::picker::ProjectAppendUndo,
    ) -> io::Result<ibis_core::contract::picker::ProjectUndoResult> {
        self.call::<shell_methods::ProjectUndo>(&ibis_core::contract::picker::ProjectUndoRequest {
            project: append.project.clone(),
            token: append.token.clone(),
            language: catalogue::language(),
        })
    }

    pub fn ai_additions(&mut self, offset: usize) -> io::Result<AiAdditionState> {
        let reply = self.call::<shell_methods::SystemAction>(&SystemActionRequest {
            action: SystemAction::AiAdditions { offset },
            file: None,
            language: catalogue::language(),
        })?;
        match reply {
            SystemActionResult::AiAdditions { state } => Ok(state),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub fn citation_review(&mut self, file: Option<String>, action: SystemAction) -> io::Result<CitationReview> {
        match self.call::<shell_methods::SystemAction>(&SystemActionRequest {
            file,
            action,
            language: catalogue::language(),
        })? {
            SystemActionResult::CitationReview { review } => Ok(review),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub fn change_reference(&mut self, change: &SystemReferenceChange) -> io::Result<SystemReferenceChanged> {
        self.call::<shell_methods::SystemReferenceChange>(change)
    }

    /// Check, preview, make or undo a change to a `.bib` file.
    pub fn bib(
        &mut self,
        request: &ibis_engine::request::BibRequest,
    ) -> io::Result<ibis_engine::write::bibtools::BibResult> {
        self.call::<shell_methods::Bib>(request)
    }

    /// Start an Ibis window job on this connection.
    pub fn home_start(&mut self, library_file: Option<String>, work: HomeWork) -> io::Result<HomeJobState> {
        self.call::<shell_methods::HomeStart>(&HomeStartRequest {
            language: catalogue::language(),
            library_file,
            work,
        })
    }

    /// The job's progress or result; with cancel, ask it to stop first.
    pub fn home_job(&mut self, id: u64, cancel: bool) -> io::Result<HomeJobState> {
        let request = HomeJobRequest { id };
        if cancel {
            self.call::<shell_methods::HomeCancel>(&request)
        } else {
            self.call::<shell_methods::HomePoll>(&request)
        }
    }

    fn call<M: ShellRow>(&mut self, params: &impl Serialize) -> io::Result<M::Result> {
        let until = Instant::now() + M::METHOD.deadline().duration();
        self.id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": self.id, "method": M::METHOD.as_str(), "params": params });
        let reply = self.exchange(request, until)?;
        if M::METHOD.turn() == ibis_engine::Turn::Held {
            self.grant_until = Some(until);
        }
        Ok(reply)
    }

    fn subscribe(&mut self) -> io::Result<()> {
        if !self.subscribed {
            self.call::<shell_methods::ChangesSubscribe>(&Subscribe::default())?;
            self.subscribed = true;
        }
        Ok(())
    }

    pub fn preview_turn(&mut self, method: &'static str, params: Value) -> crate::preview_client::Result {
        self.subscribe()?;
        // Register before writing so even a cached result cannot outrun us.
        let replies = self.completions.upgrade().ok_or(io::ErrorKind::BrokenPipe)?.subscribe();
        debug_assert!(method.starts_with("preview/"));
        let until = Instant::now() + std::time::Duration::from_secs(5);
        self.id += 1;
        let reply = self.exchange(
            json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }),
            until,
        )?;
        Ok((reply, replies))
    }

    fn exchange<T: serde::de::DeserializeOwned>(&mut self, frame: Value, until: Instant) -> io::Result<T> {
        let reply = self.pipe.turn(frame, true, until).map_err(transport_error)?;
        let result = decode(reply, self.id);
        if result
            .as_ref()
            .is_err_and(|error| error.kind() != io::ErrorKind::InvalidInput)
        {
            self.pipe.close();
        }
        result
    }

    pub fn wait_for_editor(&mut self, after: u64) -> io::Result<PickerEditorWaitResult> {
        self.call::<shell_methods::EditorWait>(&PickerEditorWaitRequest { after })
    }

    pub fn acknowledge(
        &mut self,
        wrote: bool,
        receipt: Option<PickerDeliveryReceiptRequest>,
    ) -> io::Result<Option<DeliveryReceipt>> {
        let until = self.grant_until.take().ok_or(io::ErrorKind::InvalidData)?;
        let ack = json!(if wrote {
            DeliveryAck::Written
        } else {
            DeliveryAck::Declined
        });
        if let Some(request) = receipt {
            self.pipe.turn(ack, false, until).map_err(transport_error)?;
            return self.call::<shell_methods::DeliveryReceipt>(&request).map(Some);
        }
        self.editor = None;
        if self.exchange::<bool>(ack, until)? {
            Ok(None)
        } else {
            Err(io::ErrorKind::InvalidData.into())
        }
    }
}

/// A refusal retains every part of the engine error across the I/O boundary.
#[derive(Debug)]
pub struct Refusal(pub ShellError);

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.text)
    }
}
impl std::error::Error for Refusal {}

fn transport_error(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::TimedOut {
        let reason = ibis_engine::picker::connection::refusal(catalogue::language(), ErrorCode::TimedOut.into());
        io::Error::new(io::ErrorKind::TimedOut, Refusal(reason))
    } else {
        error
    }
}

/// The result of the reply to request `id`. A refusal is `InvalidInput`
/// carrying the engine's finished words.
fn decode<T: serde::de::DeserializeOwned>(mut reply: Value, id: u64) -> io::Result<T> {
    if reply["jsonrpc"] != "2.0" || reply["id"] != id {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if let Some(error) = reply.get_mut("error") {
        let refusal: ShellError = serde_json::from_value(error["data"].take()).map_err(io::Error::other)?;
        let kind = if refusal.code == ErrorCode::TimedOut {
            io::ErrorKind::TimedOut
        } else {
            io::ErrorKind::InvalidInput
        };
        return Err(io::Error::new(kind, Refusal(refusal)));
    }
    serde_json::from_value(reply["result"].take()).map_err(io::Error::other)
}

pub fn absolute_filename(path: &OsStr) -> io::Result<String> {
    std::path::absolute(path)?
        .into_os_string()
        .into_string()
        .map_err(|_| io::ErrorKind::InvalidInput.into())
}

/// This run of the app, as 32 hex digits, so the engine keeps what was cited
/// since it started (Reference List), as the Mac and Windows pickers do.
fn app_run() -> &'static str {
    static RUN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    RUN.get_or_init(|| {
        use std::hash::BuildHasher;
        let state = std::collections::hash_map::RandomState::new();
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        format!(
            "{:016x}{:016x}",
            state.hash_one(std::process::id()),
            state.hash_one(started)
        )
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::diagnostics::DiagnosticsReport;
    use ibis_core::contract::picker::{PickerDeliverResult, PickerLibraryCondition};

    #[test]
    fn refusal_keeps_the_code_and_words() {
        let reply = json!({"jsonrpc":"2.0","id":7,"error":{"data":{"code":"already-delivered","text":"Check Word."}}});
        let error = decode::<PreviewReply>(reply, 7).err().unwrap();
        assert!(matches!(
            decode::<PreviewReply>(json!({"jsonrpc":"2.0","id":7,"result":{"kind":"empty"}}), 7),
            Ok(PreviewReply::Empty {})
        ));
        assert!(
            decode::<PreviewReply>(
                json!({"jsonrpc":"2.0","id":7,"result":{"kind":"tile","value":{"lease":1}}}),
                7
            )
            .is_err()
        );
        let refused = error.get_ref().unwrap().downcast_ref::<Refusal>().unwrap();
        assert_eq!(refused.0.code, ibis_core::contract::ErrorCode::AlreadyDelivered);
        assert_eq!(error.to_string(), "Check Word.");
    }

    #[test]
    fn a_stopped_engine_times_out_and_cannot_answer_a_later_turn() {
        let child = Command::new("sleep")
            .arg("60")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let child = Arc::new(Mutex::new(child));
        let mut pipe = protocol::PipeClient::new(child.clone()).unwrap();
        let until = Instant::now() + std::time::Duration::from_millis(50);
        let result = pipe.turn(json!({"data":"x".repeat(512 * 1024)}), true, until);
        let error = transport_error(result.unwrap_err());
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let refused = error.get_ref().unwrap().downcast_ref::<Refusal>().unwrap();
        assert_eq!(refused.0.code, ErrorCode::TimedOut);
        assert_eq!(
            pipe.turn(Value::Null, true, until).unwrap_err().kind(),
            io::ErrorKind::BrokenPipe
        );
        child.lock().unwrap().wait().unwrap();
    }

    #[test]
    fn library_warning_stays_visible_with_a_copyable_match() {
        use ibis_core::contract::picker::PickerLibrary;
        use ibis_core::contract::{Language, LibraryKind};
        use ibis_engine::picker::{PickerOpening, PickerSession, read_format};
        use ibis_engine::settings::Owner;
        use ibis_engine::{Cancellation, Engine};

        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bibtex/picker-library-warning.bib");
        let engine = Engine::new().unwrap().without_file_watches();
        engine.open_file_observed(&path, &Cancellation::default()).unwrap();
        let mut picker = PickerSession::default();
        let scope = read_format(&Owner::open(path.with_extension("json")), None, None).unwrap();
        let mut opening = PickerOpening::default();
        opening.library = Some(PickerLibrary {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            kind: LibraryKind::File,
            condition: PickerLibraryCondition::Ready,
            file: Some(absolute_filename(path.as_os_str()).unwrap()),
        });
        picker.open(&engine, opening, scope, Vec::new(), Language::English, None);
        picker
            .act(
                &engine,
                PickerIntent::Presentation {
                    presentation: PickerPresentation {
                        copy: Some(CopyReason::CopyOnly),
                        ..PickerPresentation::default()
                    },
                },
            )
            .unwrap();
        picker
            .act(
                &engine,
                PickerIntent::UseFormat {
                    id: Some("pandoc".into()),
                },
            )
            .unwrap();
        let reply = picker
            .act(
                &engine,
                PickerIntent::Type {
                    query: "lantern".into(),
                },
            )
            .unwrap();
        let reply = serde_json::to_value(reply).unwrap();
        assert_eq!(reply["screen"]["notice"]["kind"], "problem");
        let state: PickerState = serde_json::from_value(reply).unwrap();

        assert_eq!(
            state.screen.sections.iter().flat_map(|section| &section.rows).count(),
            1
        );
        assert_eq!(state.screen.notice.as_ref().unwrap().text, "1 entry to check");
        assert!(action(&state.screen, PickerActionId::Copy).unwrap().enabled);
        assert_eq!(state.screen.preview.unwrap().text, "[@lantern]");
    }

    /// The shell turns `ibis`'s daemon tests capture into `target/shell-replies`
    /// (`cargo test -p ibis --locked --test daemon shell_replies`) decode into
    /// this picker's own types, and refusals reach it as refusals.
    #[test]
    fn captured_shell_replies_decode_into_the_picker_types() {
        use ibis_core::contract::picker::ProjectUndoResult;
        use ibis_core::contract::settings::{
            SettingsBackupResult, SettingsCatalogueResult, SettingsLicencesResult, WelcomeLookupResult,
        };
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shell-replies");
        let files = std::fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("no captured shell replies in {}: {error}", folder.display()));
        let mut turns = std::collections::BTreeMap::new();
        for file in files {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let transcript: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            // Requests and replies in wire order; the shell's acknowledgement of a grant is a DeliveryAck.
            let frames: Vec<&Value> = transcript["transcript"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|frame| !frame["shell"].is_string())
                .collect();
            for (index, pair) in frames.chunks(2).enumerate() {
                let request = &pair[0]["shell"];
                let reply = pair[1]["engine"].clone();
                let id = request["id"].as_u64().unwrap();
                turns.insert(
                    (name.clone(), index),
                    (request["method"].as_str().unwrap().to_owned(), id, reply),
                );
            }
        }
        assert!(!turns.is_empty(), "no captured shell replies in {}", folder.display());

        // Every reply to a method this picker sends decodes, or is refused as a refusal.
        for ((name, index), (method, id, reply)) in &turns {
            let decoded = match method.as_str() {
                "settings/read" | "settings/change" => decode::<SettingsResult>(reply.clone(), *id).map(drop),
                "settings/ai" | "settings/ai-change" => decode::<SettingsAiResult>(reply.clone(), *id).map(drop),
                "settings/file" => decode::<SettingsFile>(reply.clone(), *id).map(drop),
                "app/updates" => decode::<ibis_core::contract::settings::UpdatesResult>(reply.clone(), *id).map(drop),
                "settings/catalogue" => decode::<SettingsCatalogueResult>(reply.clone(), *id).map(drop),
                "settings/detail" => decode::<SettingsDetailResult>(reply.clone(), *id).map(drop),
                "settings/licences" => decode::<SettingsLicencesResult>(reply.clone(), *id).map(drop),
                "settings/import" | "settings/export" => decode::<SettingsBackupResult>(reply.clone(), *id).map(drop),
                "welcome/lookup" => decode::<WelcomeLookupResult>(reply.clone(), *id).map(drop),
                "library/open" => decode::<PickerOpenResult>(reply.clone(), *id).map(drop),
                "picker/editor-wait" => decode::<PickerEditorWaitResult>(reply.clone(), *id).map(drop),
                "picker/act" => decode::<PickerState>(reply.clone(), *id).map(drop),
                "picker/format-menu" => decode::<PickerFormatMenu>(reply.clone(), *id).map(drop),
                "picker/format-preview" => decode::<PickerFormatPreviewResult>(reply.clone(), *id).map(drop),
                "picker/why-format" => decode::<PickerWhyFormat>(reply.clone(), *id).map(drop),
                "picker/drag" => decode::<PickerDragResult>(reply.clone(), *id).map(drop),
                "picker/peek" => decode::<PickerPeek>(reply.clone(), *id).map(drop),
                method if method.starts_with("preview/") => decode::<PreviewReply>(reply.clone(), *id).map(drop),
                "diagnostics/report" => decode::<DiagnosticsReport>(reply.clone(), *id).map(drop),
                "picker/change-format" => decode::<PickerState>(reply.clone(), *id).map(drop),
                "picker/deliver" => decode::<PickerDeliverResult>(reply.clone(), *id).map(drop),
                "picker/project-undo" => decode::<ProjectUndoResult>(reply.clone(), *id).map(drop),
                "system/action" => decode::<SystemActionResult>(reply.clone(), *id).map(drop),
                "system/reference-change" => decode::<SystemReferenceChanged>(reply.clone(), *id).map(drop),
                "system/integration" => decode::<IntegrationResult>(reply.clone(), *id).map(drop),
                "system/maintenance" => decode::<MaintenanceResult>(reply.clone(), *id).map(drop),
                _ => continue,
            };
            match decoded {
                Err(error) if reply.get("error").is_some() => {
                    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name} turn {index}");
                }
                decoded => decoded.unwrap_or_else(|error| panic!("{name} turn {index}: {error}")),
            }
        }

        let turn = |name: &str, index: usize| {
            let (_, id, reply) = &turns[&(name.to_owned(), index)];
            (reply.clone(), *id)
        };
        for (index, undone) in [(3, true), (4, false)] {
            let (reply, id) = turn("picker-open.project-append", index);
            assert_eq!(decode::<ProjectUndoResult>(reply, id).unwrap().undone, undone);
        }
        let (reply, id) = turn("settings-change.choose-file", 0);
        let settings: SettingsResult = decode(reply, id).unwrap();
        assert_eq!(settings.libraries[0].name, "invented.bib");
        assert!(!settings.libraries[0].missing);
        let (reply, id) = turn("library-open", 0);
        let opened: PickerOpenResult = decode(reply, id).unwrap();
        assert!(opened.libraries[0].condition == PickerLibraryCondition::Ready);
        assert!(!opened.formats.is_empty());
        let (reply, id) = turn("picker-act.suggestions", 0);
        let suggestions: PickerState = decode(reply, id).unwrap();
        assert!(suggestions.reads_as.as_deref().unwrap().contains("Vale"));
        let (reply, id) = turn("picker-act.palette", 0);
        let palette: PickerState = decode(reply, id).unwrap();
        assert_eq!(palette.palette.unwrap().action, Some(PickerActionId::ClearSearch));
        assert!(
            action(&palette.screen, PickerActionId::Deliver)
                .unwrap()
                .keys
                .iter()
                .any(|key| key.key == "Return" && key.modifiers.is_empty())
        );
        let (reply, id) = turn("picker-act.palette", 1);
        let cleared: PickerState = decode(reply, id).unwrap();
        assert!(cleared.query.is_empty() && cleared.palette.is_none());
        let (reply, id) = turn("picker-act", 0);
        let lantern: PickerState = decode(reply, id).unwrap();
        let titles: Vec<_> = lantern
            .screen
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| row.title.as_str())
            .collect();
        assert!(titles.contains(&"Invented Lantern"), "{titles:?}");
        // Linux lists no apps yet, so the capture's unlisted app keeps documents.
        assert_eq!(lantern.screen.preview.unwrap().text, "(Vale, 2026)");
        let (reply, id) = turn("picker-deliver", 0);
        let grant: PickerDeliverResult = decode(reply, id).unwrap();
        assert_eq!(grant.text, "(Fen & Oro, 2024; Vale, 2026)");
        let (reply, id) = turn("picker-deliver", 1);
        let after: PickerState = decode(reply, id).unwrap();
        assert_eq!(after.screen.preview.unwrap().text, "(Vale, 2026)");
        for refused in [
            "settings-change.refused",
            "picker-deliver.refused",
            "picker-act.refused-in-practice",
        ] {
            let (reply, id) = turn(refused, 0);
            let error = decode::<Value>(reply, id).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{refused}");
            // The engine's finished words, never a shell's own.
            assert!(!error.to_string().is_empty(), "{refused}");
        }
        // A reply to another request is never taken for this one.
        let (reply, id) = turn("library-open", 0);
        assert_eq!(
            decode::<Value>(reply, id + 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn row_date_shows_only_the_engine_date_text() {
        // The raw year stays in the reply for search; a row with its year hidden shows none.
        for (date_text, expected) in [
            (Some("2026-03-04"), Some("2026-03-04")),
            (Some("read 2026-03-04"), Some("read 2026-03-04")),
            (Some(" "), None),
            (None, None),
        ] {
            assert_eq!(date(date_text), expected);
        }
    }
}
