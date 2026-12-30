//! Typed requests on one ordered Ibis link.
mod changes;
mod requests;

pub use changes::{Completion, shutdown};
use ibis_core::contract::ErrorCode;
use ibis_core::contract::diagnostics::{DiagnosticsRequest, ShellFacts};
use ibis_core::contract::events::Subscribe;
use ibis_core::contract::home::{
    HomeBrowseRequest, HomeChange, HomeChangeResult, HomeJobRequest, HomeJobState, HomeLibraryOverview,
    HomeLibraryQuery, HomeLibraryView, HomeModel, HomeOverviewRequest, HomeReadRequest, HomeSaveShareRequest,
    HomeStartRequest, HomeWork,
};
use ibis_core::contract::picker::{PickerOpenRequest, PickerOpenResult, PickerPresentation, PickerRow, ShellError};
use ibis_core::contract::settings::{
    SettingsChangeRequest, SettingsFile, SettingsFileRequest, SettingsReadRequest, SettingsResult, ZoteroPresence,
};
use ibis_core::contract::system_actions::{
    AiAdditionState, IntegrationAction, IntegrationRequest, IntegrationResult, RecentAction, SystemAction,
    SystemActionRequest, SystemActionResult, SystemCitation, SystemReferenceChange, SystemReferenceChanged,
};
use ibis_core::destination::CopyReason;
use ibis_engine::{ShellRow, catalogue, shell_methods};
use serde_json::{Value, json};
use std::ffi::OsStr;
use std::io;
use std::rc::Rc;
use std::sync::Arc;

/// Independent system actions must not block the picker's input and delivery queue.
pub async fn system_call<T: Send + 'static>(
    run: impl FnOnce(&mut Stream) -> io::Result<T> + Send + 'static,
) -> Result<T, String> {
    match gtk::gio::spawn_blocking(move || {
        let (_session, mut stream) = Process::start()?;
        run(&mut stream)
    })
    .await
    {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) if error.get_ref().is_some_and(|cause| cause.is::<Refusal>()) => Err(error.to_string()),
        _ => Err(crate::word("picker-native-request-failed")),
    }
}

/// The owner of one session.
pub struct Process(Arc<changes::Session>);

impl Process {
    pub fn start() -> io::Result<(Self, Stream)> {
        Self::open(false)
    }

    pub fn start_picker() -> io::Result<(Self, Stream)> {
        Self::open(true)
    }

    fn open(picker: bool) -> io::Result<(Self, Stream)> {
        let process = Self(changes::Session::new());
        let stream = Stream {
            greeted: false,
            channel: process.0.clone(),
            changes: picker.then(|| process.0.changes()).transpose()?,
            saved: None,
            subscribed: !picker,
            id: 0,
            editor: None,
            writer_token: None,
            zotero: None,
            previous_zotero: false,
            app: None,
        };
        Ok((process, stream))
    }

    pub fn lost(&self) -> bool {
        self.0.lost()
    }

    pub fn live(&self) -> Rc<dyn Fn() -> bool> {
        let weak = Arc::downgrade(&self.0);
        Rc::new(move || weak.upgrade().is_some_and(|session| !session.lost()))
    }

    pub fn when_lost(&self) -> tokio::sync::oneshot::Receiver<()> {
        self.0.when_lost()
    }

    pub fn id(&self) -> u64 {
        self.0.id
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.0.close(false);
    }
}

pub struct Stream {
    greeted: bool,
    channel: Arc<changes::Session>,
    subscribed: bool,
    pub changes: Option<changes::Changes>,
    /// Taken once by the window that listens.
    pub saved: Option<tokio::sync::broadcast::Receiver<String>>,
    id: u64,
    editor: Option<String>,
    writer_token: Option<String>,
    zotero: Option<ZoteroPresence>,
    previous_zotero: bool,
    app: Option<crate::desktop_focus::App>,
}

pub enum Turn {
    /// Open the picker, continuing any unfinished citation.
    Open {
        foreground_document: Option<String>,
        writer_token: Option<String>,
        editor: Option<String>,
        file: Option<String>,
        reload: bool,
        summoned: bool,
        paste_ready: bool,
        /// The app the picker was summoned over, when Linux can name it.
        app: Option<crate::desktop_focus::App>,
    },
    Practice(ibis_core::contract::picker::PickerPracticeOpenRequest),
    ReadSettings,
    CopyRecent(RecentAction, Option<String>),
    ChangeSettings(SettingsChangeRequest),
    OpenSettingsFile,
    UndoReset(u64),
    PauseAi(bool),
    ChooseLibrary(String),
    ChooseZotero,
    /// Make an empty `.bib` here and choose it.
    StartLibrary(String),
    RestoreNightly,
    Discover,
    Diagnostics(ShellFacts),
}

pub enum Reply {
    Opened(Box<PickerOpenResult>, Option<Box<SettingsResult>>),
    Settings(Box<SettingsResult>),
    /// The settings file is there for its editor, even when it cannot be read.
    SettingsFile(SettingsFile),
    /// The diagnostics report as plain text: codes and counts, never library data.
    Diagnostics(String),
    Recent(SystemCitation),
}

pub type Row = PickerRow;

/// The byline date; the engine leaves `date_text` out when the row hides its year.
pub fn row_date(row: &PickerRow) -> Option<&str> {
    date(row.date_text.as_deref())
}

fn date(date_text: Option<&str>) -> Option<&str> {
    date_text.map(str::trim).filter(|date| !date.is_empty())
}

impl Stream {
    pub fn integration(&mut self, action: IntegrationAction) -> io::Result<IntegrationResult> {
        self.request_system_integration(&IntegrationRequest {
            language: catalogue::language(),
            action,
            server_ready: None,
            placement_blocked: None,
        })
    }

    pub fn turn(&mut self, turn: Turn) -> io::Result<Reply> {
        match turn {
            Turn::Open {
                foreground_document,
                writer_token,
                editor,
                file,
                reload,
                summoned,
                paste_ready,
                app,
            } => {
                self.app = app;
                self.writer_token = writer_token;
                self.open(editor, file, reload, summoned, paste_ready, foreground_document)
                    .map(|opened| Reply::Opened(Box::new(opened), None))
            }
            Turn::Practice(practice) => {
                if !self.subscribed {
                    self.subscribe()?;
                }
                let opened = self.request_library_open(&PickerOpenRequest {
                    vault: None,
                    language: practice.language,
                    practice: Some(practice),
                    choose: None,
                    app: None,
                    app_run: None,
                    history_document: None,
                    writer_token: None,
                    editor: None,
                    file: None,
                    identity: None,
                    site: None,
                    presentation: None,
                    reload: false,
                    resume: false,
                    summoned: Some(true),
                })?;
                Ok(Reply::Opened(Box::new(opened), None))
            }
            Turn::CopyRecent(copy, file) => {
                let action = SystemAction::Recent { copy };
                match self.request_system_action(&SystemActionRequest {
                    file,
                    action,
                    language: catalogue::language(),
                })? {
                    SystemActionResult::Citation { citation } => Ok(Reply::Recent(citation)),
                    _ => Err(io::ErrorKind::InvalidData.into()),
                }
            }
            Turn::ReadSettings => self
                .request_settings_read(&SettingsReadRequest::Read {})
                .map(Box::new)
                .map(Reply::Settings),
            Turn::ChangeSettings(request) => self
                .request_settings_change(&request)
                .map(Box::new)
                .map(Reply::Settings),
            Turn::OpenSettingsFile => self
                .request_settings_file(&SettingsFileRequest {})
                .map(Reply::SettingsFile),
            Turn::PauseAi(paused) => self
                .request_settings_change(&SettingsChangeRequest::PauseAi { paused })
                .map(Box::new)
                .map(Reply::Settings),
            Turn::Discover => {
                let result = self.request_settings_read(&SettingsReadRequest::Discover {})?;
                self.zotero = result.zotero_presence;
                self.previous_zotero = result.previous_nightly_zotero.is_some();
                Ok(Reply::Settings(Box::new(result)))
            }
            // Undo can bring back another library, so the picker opens it here too.
            Turn::ChooseLibrary(_)
            | Turn::ChooseZotero
            | Turn::StartLibrary(_)
            | Turn::RestoreNightly
            | Turn::UndoReset(_) => {
                let request = match turn {
                    Turn::ChooseLibrary(file) => SettingsChangeRequest::ChooseFile { file },
                    Turn::ChooseZotero => SettingsChangeRequest::ChooseZotero {},
                    Turn::StartLibrary(file) => SettingsChangeRequest::StartFile { file },
                    Turn::RestoreNightly => SettingsChangeRequest::RestoreNightly {},
                    Turn::UndoReset(token) => SettingsChangeRequest::UndoReset { token },
                    _ => unreachable!(),
                };
                let saved = self.request_settings_change(&request)?;
                self.open(self.editor.clone(), None, false, false, false, None)
                    .map(|opened| Reply::Opened(Box::new(opened), Some(Box::new(saved))))
            }
            Turn::Diagnostics(facts) => self
                .request_diagnostics_report(&DiagnosticsRequest { shell: Some(facts) })
                .map(|report| Reply::Diagnostics(report.text)),
        }
    }

    fn open(
        &mut self,
        editor: Option<String>,
        file: Option<String>,
        reload: bool,
        summoned: bool,
        paste_ready: bool,
        foreground_document: Option<String>,
    ) -> io::Result<PickerOpenResult> {
        let presentation = editor.is_none().then_some(PickerPresentation {
            document: None,
            foreground_document,
            copy: (!paste_ready).then_some(CopyReason::PasteUnavailable),
            paste_ready,
            target_name: self.app.as_ref().and_then(|app| app.name.clone()),
            zotero_presence: self.zotero,
            has_previous_zotero: self.previous_zotero,
            word_pane: false,
            ..Default::default()
        });
        if !self.subscribed {
            self.subscribe()?;
        }
        let opened = self.request_library_open(&PickerOpenRequest {
            vault: None,
            choose: None,
            practice: None,
            app_run: editor.is_none().then(|| app_run().to_owned()),
            history_document: None,
            writer_token: self.writer_token.clone(),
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
            summoned: Some(summoned),
        })?;
        self.editor = editor;
        Ok(opened)
    }

    pub fn home_model(&mut self) -> io::Result<HomeModel> {
        self.request_home_model(&HomeReadRequest {
            language: catalogue::language(),
        })
    }

    pub fn home_browse(
        &mut self,
        query: HomeLibraryQuery,
        select_all: bool,
        selection: Option<Vec<ibis_core::contract::ItemRef>>,
    ) -> io::Result<HomeLibraryView> {
        self.request_home_browse(&HomeBrowseRequest {
            selection,
            select_all: Some(select_all),
            language: catalogue::language(),
            query,
        })
    }

    /// The Library page the window starts on with no document. `again` asks
    /// what a read the last one spoke of has found.
    pub fn home_overview(&mut self, library_file: Option<String>, again: bool) -> io::Result<HomeLibraryOverview> {
        self.request_home_overview(&HomeOverviewRequest {
            language: catalogue::language(),
            library_file,
            again,
        })
    }

    pub fn undo_project(
        &mut self,
        undo: ibis_core::contract::Fingerprint,
    ) -> io::Result<ibis_core::contract::picker::ProjectUndoResult> {
        self.request_picker_project_undo(&ibis_core::contract::picker::ProjectUndoRequest {
            undo,
            language: catalogue::language(),
        })
    }

    /// Returns a search for the picker. Any other outcome comes as a desktop change.
    pub fn decide_project(
        &mut self,
        request: &ibis_core::contract::picker::ProjectDecideRequest,
    ) -> io::Result<Option<String>> {
        Ok(self.request_picker_project_decide(request)?.query)
    }

    pub fn ai_additions(&mut self, offset: usize) -> io::Result<AiAdditionState> {
        let reply = self.request_system_action(&SystemActionRequest {
            action: SystemAction::AiAdditions { offset },
            file: None,
            language: catalogue::language(),
        })?;
        match reply {
            SystemActionResult::AiAdditions { state } => Ok(state),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub fn ai_status(&mut self) -> io::Result<SystemActionResult> {
        self.request_system_action(&SystemActionRequest {
            action: SystemAction::AiStatus {},
            file: None,
            language: catalogue::language(),
        })
    }

    pub fn change_reference(&mut self, change: &SystemReferenceChange) -> io::Result<SystemReferenceChanged> {
        self.request_system_reference_change(change)
    }

    /// Preview, make or undo a change the window offers to a `.bib` file.
    pub fn bib(&mut self, request: &HomeChange) -> io::Result<HomeChangeResult> {
        self.request_bib_run(request)
    }

    /// Listen before the first job can finish, also after a restart.
    pub fn follow_home(&mut self) -> io::Result<()> {
        if self.changes.is_none() {
            let changes = self.channel.changes()?;
            self.saved = Some(self.channel.saved_documents()?);
            self.subscribe()?;
            self.changes = Some(changes);
        }
        Ok(())
    }

    pub fn home_start(&mut self, library_file: Option<String>, work: HomeWork) -> io::Result<HomeJobState> {
        self.follow_home()?;
        self.request_home_start(&HomeStartRequest {
            language: catalogue::language(),
            library_file,
            work,
        })
    }

    /// Check a staged handoff and, when given a destination, save it there.
    pub fn home_save_share(
        &mut self,
        library_file: Option<String>,
        path: String,
        destination: Option<String>,
        replace: bool,
    ) -> io::Result<Option<String>> {
        let saved = self.request_home_save_share(&HomeSaveShareRequest {
            language: catalogue::language(),
            library_file,
            path,
            destination,
            replace,
        })?;
        Ok(saved.problem)
    }

    pub fn home_cancel(&mut self, id: u64) -> io::Result<HomeJobState> {
        if self.changes.is_none() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        self.request_home_cancel(&HomeJobRequest { id })
    }

    pub(crate) fn call<M: ShellRow>(&mut self, params: &M::Params) -> io::Result<M::Result> {
        self.id += 1;
        let request = json!({ "jsonrpc": "2.0", "id": self.id, "method": M::METHOD.as_str(), "params": params });
        self.exchange(request)
    }

    pub fn subscribe_desktop(&mut self) -> io::Result<()> {
        self.request_changes_subscribe(&Subscribe { desktop: true })?;
        self.subscribed = true;
        Ok(())
    }

    pub fn preview_turn(&mut self, method: &'static str, params: Value) -> crate::preview_client::Result {
        if !self.subscribed {
            self.subscribe()?;
        }
        // Register before writing so even a cached result cannot outrun us.
        let replies = self.channel.completions()?;
        debug_assert!(method.starts_with("preview/"));
        self.id += 1;
        let reply = self.exchange(json!({ "jsonrpc": "2.0", "id": self.id, "method": method, "params": params }))?;
        Ok((reply, replies))
    }

    pub fn subscribe(&mut self) -> io::Result<()> {
        self.request_changes_subscribe(&Subscribe::default())?;
        self.subscribed = true;
        Ok(())
    }

    fn exchange<T: serde::de::DeserializeOwned>(&mut self, frame: Value) -> io::Result<T> {
        if !self.greeted {
            self.greeted = true;
            if catalogue::language() != ibis_core::contract::Language::default() {
                self.request_picker_hello(&ibis_core::contract::picker::PickerHelloRequest {
                    language: catalogue::language(),
                })?;
            }
        }
        let result = self
            .channel
            .link()
            .and_then(|link| link.send(&serde_json::to_vec(&frame)?))
            .inspect(|_| changes::answered())
            .map_err(transport_error)
            .and_then(|reply| {
                decode(
                    serde_json::from_slice(&reply)?,
                    frame["id"].as_u64().ok_or(io::ErrorKind::InvalidInput)?,
                )
            });
        if result.is_ok() && frame["method"] == shell_methods::Done::METHOD.as_str() {
            self.channel.received(&frame["params"]["id"]);
        }
        if result
            .as_ref()
            .is_err_and(|error| error.kind() != io::ErrorKind::InvalidInput)
        {
            self.channel.close(true);
        }
        result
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
    RUN.get_or_init(|| gtk::glib::uuid_string_random().replace('-', ""))
}
#[cfg(test)]
mod tests {
    use super::*;
    use ibis_core::contract::preview::PreviewReply;

    #[test]
    fn refusal_keeps_the_code_and_words() {
        let reply = json!({"jsonrpc":"2.0","id":7,"error":{"data":{"code":"already-delivered","text":"Check Word."}}});
        let error = decode::<PreviewReply>(reply, 7).err().unwrap();
        let refused = error.get_ref().unwrap().downcast_ref::<Refusal>().unwrap();
        assert_eq!(refused.0.code, ibis_core::contract::ErrorCode::AlreadyDelivered);
        assert_eq!(error.to_string(), "Check Word.");
    }

    #[test]
    fn captured_shell_replies_decode_into_the_picker_types() {
        struct Captured(Value, u64);
        impl ibis_engine::ShellVisitor for Captured {
            type Output = io::Result<()>;
            fn visit<M: ShellRow>(self) -> Self::Output {
                decode::<M::Result>(self.0, self.1).map(drop)
            }
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/shell-replies");
        let files = std::fs::read_dir(&folder)
            .unwrap_or_else(|error| panic!("no captured shell replies in {}: {error}", folder.display()));
        let mut turns = std::collections::BTreeMap::new();
        for file in files {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let transcript: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            // Requests and replies in wire order.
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
            let decoded = ibis_engine::ShellMethod::parse(method)
                .unwrap_or_else(|| panic!("unknown shell method {method}"))
                .visit(Captured(reply.clone(), *id));
            match decoded {
                Err(error) if reply.get("error").is_some() => {
                    assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name} turn {index}");
                    assert!(!error.to_string().is_empty(), "{name} turn {index}");
                }
                decoded => decoded.unwrap_or_else(|error| panic!("{name} turn {index}: {error}")),
            }
        }

        let turn = |name: &str, index: usize| {
            let (_, id, reply) = &turns[&(name.to_owned(), index)];
            (reply.clone(), *id)
        };
        let (reply, id) = turn("settings-change.refused", 0);
        let error = decode::<Value>(reply, id).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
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
