//! Native command intents shared by the socket client and the in-process CLI.
//! Public RPC connections go straight to the engine's method dispatcher.
use crate::app_libraries::Selection;
use crate::{Failure, human, keys, settings_backup, sources, writings};
use ibis_core::contract::{
    CitationRequest, CitationResult, EngineError, ErrorCode, ErrorReason, LibraryId, Problem, SnapshotObject,
};
use ibis_engine::health::Checked;
use ibis_engine::request::{KeyCitationRequest, ShowRequest};
use ibis_engine::settings::{Owner, Watching, backup, writings::Writing};
use ibis_engine::{
    Cancellation, DispatchResult, Engine, FileLoads, Formatting, LibrariesResult, LibraryInfo, Method, RepeatedKey,
    Reply, SourceWarning, WritingCitation,
};
use ibis_link::transport::{Connection, Endpoint};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) fn engine() -> Result<Engine, EngineError> {
    engine_with_pdf(pdf_reader())
}

fn pdf_reader() -> Option<ibis_sources::pdf::PdfReader> {
    let program = std::env::current_exe().ok()?;
    let reader = ibis_sources::pdf::PdfReader::new(program.clone());
    let Some(root) = ibis_engine::identity::config_dir() else {
        return Some(reader);
    };
    // The page helper: Vision and PDFKit on the Mac, Windows' PDF and OCR on
    // Windows, Poppler and Tesseract on Linux once both are installed.
    let helper = Endpoint::installation(&program).join(if cfg!(windows) {
        "IbisOCR.exe"
    } else if cfg!(target_os = "macos") {
        "IbisMacOCR"
    } else {
        "IbisOCR"
    });
    let tools = cfg!(any(target_os = "macos", windows))
        || (cfg!(target_os = "linux") && ibis_os::tools::find("pdftoppm").is_some());
    let ocr = (tools && helper.is_file()).then_some(helper);
    #[cfg(target_os = "linux")]
    let reader = reader.with_ocr_language(
        settings_backup::settings_file()
            .ok()
            .and_then(|(_, path)| ibis_engine::settings::load(&path).interface_language())
            .unwrap_or_default(),
    );
    let reader = reader.with_index(root.join("pdf-text-index"), ocr);
    Some(match ibis_sources::identity::cache_dir() {
        Some(cache) => reader.with_page_images(cache.join("pdf-page-images")),
        None => reader,
    })
}

fn engine_with_pdf(pdf: Option<ibis_sources::pdf::PdfReader>) -> Result<Engine, EngineError> {
    let mut engine = Engine::new()?;
    if let Ok((_, path)) = settings_backup::settings_file() {
        engine = engine.with_online_settings(path);
    }
    if let Some(pdf) = pdf {
        engine = engine.with_pdf_reader(pdf);
    }
    Ok(match std::env::current_exe() {
        Ok(program) => engine
            .with_document_reader(program.clone())
            .with_built_in_sources(program),
        Err(_) => engine,
    })
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Lifetime {
    Shared,
    Session,
    Transient,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub(super) enum Intent {
    Select {
        selection: Selection,
        lifetime: Lifetime,
    },
    Search {
        request: ibis_engine::request::SearchRequest,
    },
    Method {
        method: Method,
        params: Value,
    },
    OpenFile {
        path: PathBuf,
    },
    OpenSource {
        name: String,
        library: Option<String>,
    },
    KeepFolder {
        folder: PathBuf,
        skip: BTreeSet<String>,
    },
    CiteKeys {
        request: KeyCitationRequest,
        writing: Option<Writing>,
    },
    CiteWriting {
        request: CitationRequest,
        writing: Writing,
    },
    KeyAdvice {
        key: String,
        reason: Option<ErrorReason>,
    },
    Repeated {
        keys: Vec<String>,
        words: Option<String>,
    },
    Edit {
        edit: writings::Edit,
    },
    Restore {
        plan: Box<backup::Plan>,
    },
    StartMcp(McpOptions),
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct McpOptions {
    pub client: Option<String>,
    pub library_problem: Option<EngineError>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Citation {
    Plain(Box<Checked<CitationResult>>),
    Project(Box<WritingCitation>),
}

#[derive(Serialize, Deserialize)]
struct MethodReply<T = Value> {
    result: DispatchResult<T>,
    citation_text: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left_out_labels: Vec<String>,
    #[serde(default)]
    more_matches: bool,
}

impl MethodReply<Reply> {
    fn new(mut result: DispatchResult<Reply>) -> Self {
        // One-shot CLI output has never described the ability to watch a file.
        // The stdio and socket servers still publish that status to clients.
        if let Reply::Libraries(libraries) = &mut result.data {
            for library in &mut libraries.value.libraries {
                library.watch_warning = None;
            }
        }
        let citation_text =
            matches!(&result.data, Reply::Citation(citation) if result.text.as_ref() == Some(&citation.value.text));
        if citation_text {
            result.text = None;
        }
        let left_out_labels = match &mut result.data {
            Reply::ExportBib(export) => std::mem::take(&mut export.value.left_out_labels),
            _ => Vec::new(),
        };
        let more_matches = matches!(&result.data, Reply::Search(search) if search.more_matches);
        Self {
            result,
            citation_text,
            left_out_labels,
            more_matches,
        }
    }
}

impl MethodReply {
    fn into_result(mut self, method: Method) -> Result<DispatchResult<Reply>, EngineError> {
        let data = method.decode_reply(self.result.data.take())?;
        let mut result = self.result.map_data(|_| data);
        if self.citation_text
            && let Reply::Citation(citation) = &result.data
        {
            result.text = Some(citation.value.text.clone());
        }
        if let Reply::ExportBib(export) = &mut result.data {
            export.value.left_out_labels = self.left_out_labels;
        }
        if let Reply::Search(search) = &mut result.data {
            search.more_matches = self.more_matches;
        }
        Ok(result)
    }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct KeyAdvice {
    pub warnings: Vec<SourceWarning>,
    pub suggestions: Vec<String>,
    /// The libraries whose different references share an ambiguous key.
    pub libraries: Vec<String>,
}

fn key_advice(engine: &Engine, key: &str, reason: Option<ErrorReason>) -> KeyAdvice {
    let libraries = engine.libraries().map(|result| result.libraries).unwrap_or_default();
    let warnings = match reason {
        Some(ErrorReason::DuplicateKey) => libraries
            .iter()
            .filter_map(|library| library.duplicate_keys.get(key))
            .flatten()
            .cloned()
            .collect(),
        Some(ErrorReason::DamagedEntry) => libraries
            .iter()
            .filter_map(|library| library.damaged_keys.get(key))
            .cloned()
            .collect(),
        _ => vec![],
    };
    let suggestions = if reason.is_none() {
        keys::suggestions(engine, key)
    } else {
        Vec::new()
    };
    let libraries = if reason == Some(ErrorReason::AmbiguousKey) {
        engine.key_sources(key).unwrap_or_default()
    } else {
        Vec::new()
    };
    KeyAdvice {
        warnings,
        suggestions,
        libraries,
    }
}

/// Of `keys`, those several entries share, and any whose left-out entries hold `words`.
fn repeated(engine: &Engine, keys: &[String], words: Option<&str>) -> Vec<RepeatedKey> {
    let mut found: Vec<RepeatedKey> = vec![];
    for library in engine.libraries().map(|result| result.libraries).unwrap_or_default() {
        let named = keys.iter().filter_map(|key| library.repeated(key));
        let left_out = words.into_iter().flat_map(|words| library.repeated_with(words));
        for repeated in named.chain(left_out) {
            if !found.contains(&repeated) {
                found.push(repeated);
            }
        }
    }
    found
}

fn cite_keys(
    engine: &Engine,
    request: &KeyCitationRequest,
    writing: Option<&Writing>,
    cancel: &Cancellation,
) -> Result<Citation, EngineError> {
    match writing {
        Some(writing) => engine
            .cite_writing_keys(writing, request, cancel)
            .map(|result| Citation::Project(Box::new(result))),
        None => engine
            .cite_keys_checked(request, cancel)
            .map(|result| Citation::Plain(Box::new(result))),
    }
}

pub(super) struct Host {
    pdf: Option<ibis_sources::pdf::PdfReader>,
    formatting: Formatting,
    files: Arc<FileLoads>,
    scopes: Mutex<Vec<(Selection, Engine)>>,
    settings: Mutex<BTreeMap<PathBuf, Profile>>,
    adapter_open: Mutex<()>,
    pub(crate) picker_histories: ibis_engine::picker::connection::Histories,
    pub(crate) picker_checks: ibis_engine::picker::connection::Checks,
    pub(crate) editors: std::sync::OnceLock<Arc<ibis_engine::picker::editors::Editors>>,
    /// The latest refusals this engine gave shells, for their diagnostics report.
    pub(crate) problems: ibis_engine::diagnostics::Problems,
}

struct Profile {
    owner: Arc<Owner>,
    _watch: Option<Watching>,
}

impl Host {
    pub fn new() -> Result<Self, EngineError> {
        let formatting = Formatting::default();
        let files = Arc::new(FileLoads::default());
        let pdf = pdf_reader();
        let host = Self {
            pdf,
            formatting,
            files,
            scopes: Mutex::default(),
            settings: Mutex::default(),
            adapter_open: Mutex::default(),
            picker_histories: ibis_engine::picker::connection::Histories::default(),
            picker_checks: ibis_engine::picker::connection::Checks::default(),
            editors: std::sync::OnceLock::new(),
            problems: ibis_engine::diagnostics::Problems::default(),
        };
        if let Ok((_, path)) = settings_backup::settings_file()
            && crate::bounded(move || path.is_file() || path.with_extension("json.bak").is_file()) == Some(true)
            && let Ok(settings) = host.settings()
        {
            host.picker_checks
                .preload_zotero(host.cli_engine()?, settings.path().to_owned());
        }
        Ok(host)
    }

    pub fn rpc_engine(&self) -> Result<Engine, EngineError> {
        Ok(self
            .cli_engine()?
            .with_external_sources(sources::configuration().unwrap_or_default()))
    }

    pub fn cli_engine(&self) -> Result<Engine, EngineError> {
        Ok(engine_with_pdf(self.pdf.clone())?
            .with_formatting(self.formatting.clone())
            .with_file_loads(self.files.clone()))
    }

    pub fn library_loads(&self) -> u64 {
        self.files.parses()
    }

    /// Commands with the same selection reuse the index. Different selections
    /// have independent lookup and health state and share parsed files.
    fn scope(&self, selection: Selection) -> Result<Engine, EngineError> {
        let mut scopes = locked(&self.scopes);
        let engine = if let Some(index) = scopes.iter().position(|(key, _)| *key == selection) {
            scopes.remove(index).1
        } else {
            self.cli_engine()?
        };
        if scopes.len() >= 4 {
            scopes.remove(0);
        }
        scopes.push((selection, engine.clone()));
        drop(scopes);
        Ok(engine)
    }

    fn settings(&self) -> Result<Arc<Owner>, EngineError> {
        let (_, path) = settings_backup::settings_file().map_err(|failure| EngineError::new(failure.code()))?;
        Ok(self.settings_for(path))
    }

    pub(super) fn settings_for(&self, path: PathBuf) -> Arc<Owner> {
        locked(&self.settings)
            .entry(path.clone())
            .or_insert_with(|| {
                let owner = Arc::new(Owner::open(path.clone()));
                ibis_engine::write::Proposals::beside(&path).watch_replaced();
                let clear = move |loaded: &ibis_engine::settings::Loaded| {
                    if loaded.cites().is_ok_and(|settings| {
                        !settings.portable.recent_citations() || !settings.portable.learn_search()
                    }) && ibis_engine::recents::clear_disabled(&path).is_err()
                    {
                        let off = loaded
                            .cites()
                            .is_ok_and(|settings| !settings.portable.recent_citations());
                        eprintln!("{}", ibis_engine::recents::clear_failure(off));
                    }
                };
                clear(&owner.view());
                owner.on_publish(clear);
                let watch = owner.watch(|_, _| {});
                Profile { owner, _watch: watch }
            })
            .owner
            .clone()
    }

    pub fn answer(&self, engine: &mut Engine, intent: Intent, cancel: &Cancellation) -> Result<Value, EngineError> {
        cancel.check()?;
        match intent {
            Intent::Select { selection, lifetime } => {
                let mut selected = match lifetime {
                    Lifetime::Shared => self.scope(selection.clone())?,
                    Lifetime::Session => self.cli_engine()?,
                    Lifetime::Transient => self.cli_engine()?.without_file_watches(),
                };
                if let Some(enabled) = selection.better_bibtex {
                    selected = selected.with_zotero_better_bibtex(enabled);
                }
                if !selection.adapters.is_empty() || matches!(lifetime, Lifetime::Transient) {
                    selected = selected
                        .with_external_sources(sources::configuration().unwrap_or_default())
                        .with_source_directory(selection.adapter_directory.clone());
                }
                *engine = selected;
                encode(selection.open(engine, cancel)?)
            }
            Intent::OpenSource { .. } => {
                let _open = locked(&self.adapter_open);
                answer_here(engine, &intent, cancel)
            }
            Intent::Search { .. }
            | Intent::Method { .. }
            | Intent::OpenFile { .. }
            | Intent::CiteKeys { .. }
            | Intent::CiteWriting { .. }
            | Intent::KeyAdvice { .. }
            | Intent::Repeated { .. } => answer_here(engine, &intent, cancel),
            Intent::KeepFolder { folder, skip } => {
                let (_, settings) =
                    settings_backup::settings_file().map_err(|failure| EngineError::new(failure.code()))?;
                encode(keep_folder(engine, &settings, &folder, &skip, cancel))
            }
            Intent::Edit { edit } => encode(
                edit.save(self.settings()?.as_ref())
                    .map_err(writings::SaveProblem::from),
            ),
            Intent::Restore { plan } => encode(
                self.settings()?
                    .restore(&plan)
                    .map_err(settings_backup::RestoreProblem::from),
            ),
            Intent::StartMcp(_) => Err(EngineError::new(ErrorCode::Usage)),
        }
    }
}

fn keep_folder(
    engine: &Engine,
    settings: &Path,
    folder: &Path,
    skip: &BTreeSet<String>,
    cancel: &Cancellation,
) -> Result<ibis_engine::write::Kept, Problem> {
    let (_, keep) = ibis_engine::abilities::bib::folder().ok_or(EngineError::new(ErrorCode::Usage))?;
    keep(
        engine,
        &ibis_engine::write::Proposals::beside(settings),
        folder,
        skip,
        cancel,
    )
    .map_err(|error| error.problem().clone())
}

fn encode(value: impl Serialize) -> Result<Value, EngineError> {
    serde_json::to_value(value).map_err(|_| EngineError::new(ErrorCode::Internal))
}

/// Answer what any engine can, without the daemon's shared settings.
fn answer_here(engine: &Engine, intent: &Intent, cancel: &Cancellation) -> Result<Value, EngineError> {
    match intent {
        Intent::Search { request } => encode(MethodReply::new(engine.one_shot_search(request.clone(), cancel)?)),
        Intent::Method { method, params } => encode(MethodReply::new(engine.reply(*method, params, cancel)?)),
        Intent::OpenFile { path } => encode(engine.open_file_id(path, cancel)?),
        Intent::OpenSource { name, library } => encode(engine.open_source(name, library.as_deref(), cancel)?),
        Intent::CiteKeys { request, writing } => encode(cite_keys(engine, request, writing.as_ref(), cancel)?),
        Intent::CiteWriting { request, writing } => encode(engine.cite_writing(writing, request, cancel)?),
        Intent::KeyAdvice { key, reason } => encode(key_advice(engine, key, *reason)),
        Intent::Repeated { keys, words } => encode(repeated(engine, keys, words.as_deref())),
        Intent::Select { selection, .. } => encode(selection.open(engine, cancel)?),
        Intent::KeepFolder { .. } | Intent::Edit { .. } | Intent::Restore { .. } | Intent::StartMcp(_) => {
            Err(offline())
        }
    }
}

pub(super) enum Backend<'a> {
    Local(&'a Engine),
    Remote(Box<Mutex<Remote>>),
}

pub(super) struct Remote {
    pub connection: Option<Connection>,
    pub setup: Vec<Intent>,
    /// This process's own engine, which answers a request that can be asked
    /// again once the shared engine cannot.
    pub fallback: Option<Box<dyn FnOnce() -> Option<Engine> + Send + 'static>>,
    better_bibtex: Option<bool>,
    /// The sentence for a request whose outcome is unknown.
    pub lost: Option<&'static str>,
    /// This process's engine answers from now on.
    own: Option<Box<Engine>>,
}

fn locked<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn offline() -> EngineError {
    EngineError::new(ErrorCode::SourceUnavailable)
}

impl Remote {
    pub fn connect(&mut self) -> Result<&mut Connection, EngineError> {
        if self.connection.is_none() {
            let mut connection = Endpoint::client().map_err(|_| offline())?;
            for intent in &self.setup {
                request::<Value>(&mut connection, intent).map_err(|_| offline())??;
            }
            self.connection = Some(connection);
        }
        self.connection.as_mut().ok_or_else(offline)
    }

    fn call<T: DeserializeOwned>(&mut self, intent: &Intent, repeat: bool) -> Result<T, EngineError> {
        if self.own.is_some() {
            return self.here_instead(intent);
        }
        if let Err(error) = self.connect() {
            // Nothing was sent, so any request can be answered here.
            return if self.fall_back() {
                self.here_instead(intent)
            } else {
                Err(error)
            };
        }
        let first = request(self.connect()?, intent);
        match first {
            Ok(result) => result,
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                self.connection = None;
                // A read that took too long changed nothing.
                let read = repeat
                    || matches!(intent, Intent::Method { method, params } if method.requested(params).changes_nothing());
                self.lost = (!read).then_some("cli-engine-late");
                Err(ErrorCode::TimedOut.into())
            }
            Err(_) => {
                self.connection = None;
                self.lost = Some("cli-engine-stopped");
                if !repeat {
                    return Err(offline());
                }
                if let Ok(Ok(result)) = self.connect().map(|connection| request(connection, intent)) {
                    self.lost = None;
                    return result;
                }
                if !self.fall_back() {
                    return Err(offline());
                }
                self.lost = None;
                self.here_instead(intent)
            }
        }
    }

    /// Set this process's engine up as the shared one was, and answer every
    /// later request with it. False when there is no engine of its own.
    fn fall_back(&mut self) -> bool {
        let Some(mut engine) = self.fallback.take().and_then(|start| start()) else {
            return false;
        };
        if let Some(enabled) = self.better_bibtex {
            engine = engine.with_zotero_better_bibtex(enabled);
        }
        let cancel = Cancellation::default();
        let ready = self
            .setup
            .iter()
            .all(|setup| answer_here(&engine, setup, &cancel).is_ok());
        if ready {
            self.setup.clear();
            self.own = Some(Box::new(engine));
        }
        ready
    }

    fn here_instead<T: DeserializeOwned>(&mut self, intent: &Intent) -> Result<T, EngineError> {
        let engine = self.own.as_ref().ok_or_else(offline)?;
        let value = answer_here(engine, intent, &Cancellation::default())?;
        serde_json::from_value(value).map_err(|_| EngineError::new(ErrorCode::Internal))
    }

    fn setup<T: DeserializeOwned>(&mut self, intent: Intent, repeat: bool) -> Result<T, EngineError> {
        if let Intent::Select { selection, .. } = &intent
            && let Some(enabled) = selection.better_bibtex
        {
            self.better_bibtex = Some(enabled);
            if let Some(engine) = self.own.as_mut() {
                **engine = (**engine).clone().with_zotero_better_bibtex(enabled);
            }
        }
        let selected = self.call(&intent, repeat)?;
        self.setup.push(intent);
        Ok(selected)
    }
}

fn request<T: DeserializeOwned>(
    connection: &mut Connection,
    intent: &Intent,
) -> std::io::Result<Result<T, EngineError>> {
    let budget = match intent {
        Intent::Method { method, params } => method.requested(params).deadline(),
        Intent::Search { .. } => Method::Search.deadline(),
        Intent::OpenFile { .. } | Intent::OpenSource { .. } | Intent::Select { .. } => Method::Libraries.deadline(),
        Intent::CiteKeys { .. } | Intent::CiteWriting { .. } | Intent::KeyAdvice { .. } | Intent::Repeated { .. } => {
            Method::Cite.deadline()
        }
        Intent::KeepFolder { .. } | Intent::Edit { .. } | Intent::Restore { .. } => ibis_engine::Deadline::Change,
        Intent::StartMcp(_) => ibis_engine::Deadline::Startup,
    };
    #[cfg(unix)]
    let _operation = {
        let control = connection.framed.writer.try_clone()?;
        ibis_sources::adapter::ClientOperation::start(move || control.stop_writing())
    };
    connection.exchange(intent, budget)
}

impl<'a> Backend<'a> {
    pub fn new(engine: &'a Engine, daemon: bool) -> Self {
        if daemon
            && let Some(remote) = Self::shared({
                let local = engine.clone();
                move || Some(local)
            })
        {
            return remote;
        }
        Self::Local(engine)
    }

    pub fn shared(fallback: impl FnOnce() -> Option<Engine> + Send + 'static) -> Option<Self> {
        Some(Self::Remote(Box::new(Mutex::new(Remote {
            connection: Some(Endpoint::client().ok()?),
            setup: Vec::new(),
            fallback: Some(Box::new(fallback)),
            better_bibtex: None,
            lost: None,
            own: None,
        }))))
    }

    /// The shared engine stopped while it answered a request that changes
    /// something, so whether the change was made is unknown.
    pub fn lost(&self) -> Option<&'static str> {
        let Self::Remote(remote) = self else { return None };
        locked(remote).lost
    }

    pub fn select(&self, selection: Selection, lifetime: Lifetime) -> Result<(), EngineError> {
        match self {
            Self::Local(engine) => selection.open(engine, &Cancellation::default()),
            Self::Remote(remote) => locked(remote).setup(Intent::Select { selection, lifetime }, true),
        }
    }

    pub fn search(
        &self,
        request: ibis_engine::request::SearchRequest,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        match self {
            Self::Local(engine) => engine.one_shot_search(request, cancel),
            Self::Remote(remote) => locked(remote)
                .call::<MethodReply>(&Intent::Search { request }, true)?
                .into_result(Method::Search),
        }
    }

    pub fn reply(
        &self,
        method: Method,
        params: &Value,
        cancel: &Cancellation,
    ) -> Result<DispatchResult<Reply>, EngineError> {
        match self {
            Self::Local(engine) => engine.reply(method, params, cancel),
            Self::Remote(remote) => {
                let mut params = params.clone();
                absolute_params(method, &mut params)?;
                let requested = method.requested(&params);
                let setup = method == Method::Libraries
                    && (params["action"] == "open-zotero" || params["action"] == "open-zotero-web");
                // A document ability can send a request before the connection is lost.
                let repeatable = method.repeatable()
                    && !(method == Method::Ability && (params["document"].is_string() || params["url"].is_string()));
                let intent = Intent::Method { method, params };
                let reply: MethodReply = if setup {
                    locked(remote).setup(intent, true)?
                } else {
                    // Only reads, and an export that writes the same bytes again, may be asked twice.
                    locked(remote).call(&intent, repeatable)?
                };
                reply.into_result(requested)
            }
        }
    }

    pub fn libraries(&self) -> Result<LibrariesResult, EngineError> {
        match self {
            Self::Local(engine) => engine.libraries(),
            Self::Remote(_) => match self
                .reply(Method::Libraries, &Value::Null, &Cancellation::default())?
                .data
            {
                Reply::Libraries(result) => Ok(result.value),
                _ => Err(EngineError::new(ErrorCode::Internal)),
            },
        }
    }

    pub fn show(&self, request: &ShowRequest) -> Result<SnapshotObject, EngineError> {
        match self {
            Self::Local(engine) => engine.show(request),
            Self::Remote(_) => match self
                .reply(Method::Show, &encode(request)?, &Cancellation::default())?
                .data
            {
                Reply::Show(result) => Ok(result.value.item),
                _ => Err(EngineError::new(ErrorCode::Internal)),
            },
        }
    }

    pub fn open_file(&self, path: &Path, cancel: &Cancellation) -> Result<LibraryId, EngineError> {
        match self {
            Self::Local(engine) => engine.open_file_id(path, cancel),
            Self::Remote(remote) => locked(remote).setup(Intent::OpenFile { path: absolute(path)? }, true),
        }
    }

    pub fn open_source(
        &self,
        name: &str,
        library: Option<&str>,
        cancel: &Cancellation,
    ) -> Result<(LibraryInfo, String), EngineError> {
        match self {
            Self::Local(engine) => engine.open_source(name, library, cancel),
            Self::Remote(remote) => locked(remote).setup(
                Intent::OpenSource {
                    name: name.to_owned(),
                    library: library.map(str::to_owned),
                },
                false,
            ),
        }
    }

    pub fn keep_folder(
        &self,
        settings: &Path,
        folder: &Path,
        skip: &BTreeSet<String>,
        cancel: &Cancellation,
    ) -> Result<ibis_engine::write::Kept, Failure> {
        let result = match self {
            Self::Local(engine) => keep_folder(engine, settings, folder, skip, cancel),
            Self::Remote(remote) => locked(remote).call(
                &Intent::KeepFolder {
                    folder: absolute(folder)?,
                    skip: skip.clone(),
                },
                false,
            )?,
        };
        result.map_err(|problem| {
            Failure::new(
                ErrorCode::SourceUnavailable,
                ibis_engine::catalogue::problem(&problem, ibis_engine::catalogue::Audience::Cli),
            )
        })
    }

    pub fn cite_keys(
        &self,
        request: &KeyCitationRequest,
        writing: Option<&Writing>,
        cancel: &Cancellation,
    ) -> Result<Citation, EngineError> {
        match self {
            Self::Local(engine) => cite_keys(engine, request, writing, cancel),
            Self::Remote(remote) => locked(remote).call(
                &Intent::CiteKeys {
                    request: request.clone(),
                    writing: writing.cloned(),
                },
                true,
            ),
        }
    }

    pub fn cite_writing(
        &self,
        request: &CitationRequest,
        writing: &Writing,
        cancel: &Cancellation,
    ) -> Result<WritingCitation, EngineError> {
        match self {
            Self::Local(engine) => engine.cite_writing(writing, request, cancel),
            Self::Remote(remote) => locked(remote).call(
                &Intent::CiteWriting {
                    request: request.clone(),
                    writing: writing.clone(),
                },
                true,
            ),
        }
    }

    pub fn key_advice(&self, key: &str, reason: Option<ErrorReason>) -> KeyAdvice {
        match self {
            Self::Local(engine) => key_advice(engine, key, reason),
            Self::Remote(remote) => locked(remote)
                .call(
                    &Intent::KeyAdvice {
                        key: key.to_owned(),
                        reason,
                    },
                    true,
                )
                .unwrap_or_default(),
        }
    }

    /// What to say of the repeated keys an answer used, or whose left-out entries
    /// hold the words of a search.
    pub fn repeated(&self, keys: Vec<String>, words: Option<&str>) -> Vec<String> {
        let found = match self {
            Self::Local(engine) => repeated(engine, &keys, words),
            Self::Remote(remote) => {
                let words = words.map(str::to_owned);
                let ask = Intent::Repeated { keys, words };
                locked(remote).call(&ask, true).unwrap_or_default()
            }
        };
        // A few are a warning; a whole library of them is what `ibis libraries` lists.
        found.iter().take(5).map(human::repeated_key).collect()
    }

    pub fn edit(&self, path: PathBuf, edit: writings::Edit) -> Result<Writing, Failure> {
        match self {
            Self::Local(_) => edit.save(&Owner::open(path)).map_err(writings::failure),
            Self::Remote(remote) => locked(remote)
                .call::<Result<Writing, writings::SaveProblem>>(&Intent::Edit { edit }, false)?
                .map_err(|error| writings::failure(error.into())),
        }
    }

    pub fn restore(&self, path: PathBuf, plan: &backup::Plan) -> Result<bool, Failure> {
        match self {
            Self::Local(_) => Owner::open(path)
                .restore(plan)
                .map_err(|error| settings_backup::backup_failure(&error)),
            Self::Remote(remote) => locked(remote)
                .call::<Result<bool, settings_backup::RestoreProblem>>(
                    &Intent::Restore {
                        plan: Box::new(plan.clone()),
                    },
                    false,
                )?
                .map_err(|error| settings_backup::backup_failure(&error.into())),
        }
    }
}

fn absolute(path: &Path) -> Result<PathBuf, EngineError> {
    std::path::absolute(path).map_err(|_| EngineError::new(ErrorCode::BadInput))
}

pub(super) fn selection_paths(files: &[PathBuf]) -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(files.len());
    for file in files {
        let path = absolute(file).unwrap_or_else(|_| file.clone());
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

fn absolute_params(method: Method, params: &mut Value) -> Result<(), EngineError> {
    let fields: &[&str] = match method {
        Method::Call => {
            let method = method.requested(params);
            if method != Method::Call
                && let Some(params) = params.get_mut("params")
            {
                absolute_params(method, params)?;
            }
            return Ok(());
        }
        Method::Libraries if params["action"] == "open-file" => &["path"],
        Method::Project => &["path"],
        Method::Bib => {
            if let Some(documents) = params.get_mut("documents").and_then(Value::as_array_mut) {
                for document in documents {
                    if let Some(path) = document.as_str() {
                        *document = encode(absolute(Path::new(path))?)?;
                    }
                }
            }
            &["path", "other", "document", "to"]
        }
        Method::Check => &["document", "set"],
        Method::ReferenceSet => {
            if let Some(edit) = params.get_mut("edit") {
                absolute_fields(edit, &["bibliography"])?;
            }
            &["path"]
        }
        Method::Share | Method::ExportBib => &["destination", "document"],
        Method::Ability if params["send"].is_object() => {
            return absolute_fields(&mut params["send"]["pack"], &["document"]);
        }
        Method::Ability => &["document"],
        method if method.online_check().is_some() => match params["target"]["scope"].as_str() {
            Some("manuscript")
                if !matches!(
                    method.online_check(),
                    Some((ibis_engine::actions::CheckInput::Library, _))
                ) =>
            {
                return absolute_fields(&mut params["target"], &["document"]);
            }
            Some("bib") => return absolute_fields(&mut params["target"], &["path"]),
            _ => &[],
        },
        Method::AddLookup => {
            if params["destination"]["kind"] == "bibtex" {
                absolute_fields(&mut params["destination"], &["path"])?;
            }
            &["pdf"]
        }
        Method::Lookup => &["pdf", "cff"],
        _ => {
            for field in crate::commands::file_fields(method) {
                absolute_fields(params, &[field])?;
            }
            return Ok(());
        }
    };
    absolute_fields(params, fields)
}

fn absolute_fields(params: &mut Value, fields: &[&str]) -> Result<(), EngineError> {
    for &field in fields {
        if let Some(path) = params[field].as_str().filter(|path| !path.is_empty()) {
            params[field] = encode(absolute(Path::new(path))?)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_engine_keeps_export_omissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("books.json");
        std::fs::write(&path,r#"[{"id":"one","type":"book","title":"Lamps","citation-key":"same"},{"id":"two","type":"book","title":"Tides","citation-key":"same"}]"#).unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        answer_here(&engine, &Intent::OpenFile { path }, &cancel).unwrap();
        let reply = answer_here(
            &engine,
            &Intent::Method {
                method: Method::ExportBib,
                params: serde_json::json!({"library":true}),
            },
            &cancel,
        )
        .unwrap();
        let reply: MethodReply = serde_json::from_value(reply).unwrap();
        let Reply::ExportBib(export) = reply.into_result(Method::ExportBib).unwrap().data else {
            panic!("expected export")
        };
        assert!(!export.value.left_out.is_empty());
        assert_eq!(export.value.left_out_labels, ["Lamps (same)", "Tides (same)"]);
    }

    #[test]
    fn shared_engine_keeps_whether_more_works_match() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{one, title={Harbour Lamps}}\n@book{two, title={Harbour Tides}}\n",
        )
        .unwrap();
        let engine = Engine::new().unwrap().without_file_watches();
        let cancel = Cancellation::default();
        answer_here(&engine, &Intent::OpenFile { path }, &cancel).unwrap();
        for (limit, more) in [(1, true), (2, false)] {
            let params = serde_json::json!({"query": "harbour", "limit": limit});
            let search = Intent::Method {
                method: Method::Search,
                params,
            };
            let reply: MethodReply = serde_json::from_value(answer_here(&engine, &search, &cancel).unwrap()).unwrap();
            let Reply::Search(found) = reply.into_result(Method::Search).unwrap().data else {
                panic!("not a search");
            };
            assert_eq!((found.hits.len(), found.more_matches), (limit, more));
        }
    }

    #[test]
    fn a_lost_shared_engine_is_replaced_by_this_process_set_up_the_same_way() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invented.bib");
        std::fs::write(
            &path,
            "@book{lantern, title={Invented Lantern}, author={Vale, Ada}, year={2026}}\n",
        )
        .unwrap();
        let mut remote = Remote {
            connection: None,
            setup: vec![Intent::OpenFile { path }],
            fallback: Some(Box::new(|| Some(Engine::new().unwrap().without_file_watches()))),
            better_bibtex: None,
            lost: Some("cli-engine-stopped"),
            own: None,
        };
        // As after a request the shared engine never answered.
        assert!(remote.fall_back());
        let search = Intent::Method {
            method: Method::Search,
            params: serde_json::json!({"query": "lantern"}),
        };
        let reply: MethodReply = remote.call(&search, true).unwrap();
        let Reply::Search(found) = reply.into_result(Method::Search).unwrap().data else {
            panic!("not a search");
        };
        assert_eq!(found.hits.len(), 1);
        assert!(remote.connection.is_none());
    }
}
