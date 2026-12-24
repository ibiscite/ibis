//! Window jobs publish progress and results on their owning connection.
//! Workers have no authority to publish after replacement or disconnect.

mod checked_documents;
mod cloud;
pub(crate) mod document;
mod library;
mod offers;
mod pack_scope;
mod references;
mod review;

pub(crate) use checked_documents::CheckedDocuments;
use offers::{Change, Memory, Offers};
pub(crate) use offers::{Rename, Target};

pub(crate) use references::clear_old_packs;

use crate::catalogue::{self, Audience};
use crate::events::Subscription;
use crate::library::store::LocalLibrary;
use crate::write::WriteProblem;
use crate::{Cancellation, Engine, LibraryView, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, Language, Problem};
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

pub fn model(request: HomeReadRequest) -> HomeModel {
    let words = Words(request.language);
    use HomeSection::*;
    HomeModel {
        sections: [
            (Library, "home-my-library"),
            (ThisDocument, "home-document"),
            (Cited, "home-cited"),
            (AddedByAi, "home-added-by-ai"),
        ]
        .map(|(section, id)| HomeSectionRow {
            section,
            title: words.get(id),
        })
        .into(),
        pack_defaults: HomePackOptions::default(),
        exports: document::exports(words, None),
        styles: settings::native::settings_catalogue(
            ibis_core::contract::settings::SettingsCatalogueRequest::Formats { query: None },
        )
        .map(|catalogue| catalogue.options)
        .unwrap_or_default(),
        document_extensions: document::EXTENSIONS.iter().map(|ext| (*ext).into()).collect(),
        library_import_extensions: ibis_sources::library_file_extensions()
            .chain(["pdf"])
            .map(str::to_owned)
            .collect(),
        cloud_folders: cloud::folders(),
        words: HomeWords {
            choose_document: words.get("home-choose-document"),
            drop_document: words.get("home-drop-document"),
            finish_document: words.get("home-finish-document"),
            export_references: words.get("home-export-references"),
            export_text: words.get("home-export-text"),
            export_rich_text: words.get("home-export-rich-text"),
            save_bibliography: words.get("home-save-bibliography"),
            citation_style: words.get("home-citation-style"),
            default_style: words.get("settings-format-default"),
            search_styles: words.get("palette-search-formats"),
            review_pack: words.get("home-review-pack"),
            change_selection: words.get("home-change-selection"),
            continue_without_files: words.get("home-continue-without-files"),
            open_with: words.get("home-open-with"),
            pack_numbered: words.get("home-pack-numbered"),
            pack_format: words.get("home-pack-format"),
            pack_folder: words.get("home-pack-folder"),
            share_pack: words.get("home-share-pack"),
            open_upload: words.get("home-upload-open"),
            upload_unknown: words.get("home-upload-unknown"),
            open_document: words.get("home-open-document"),
            reveal_file: words.get("home-reveal-file"),
            file_copied: words.get("home-file-copied"),
            copy_pack: words.get("home-copy-pack"),
            share_link: words.get("home-share-link"),
            share_link_help: words.get("home-share-link-help"),
            list_copied: words.get("home-list-copied"),
            include_reference_files: words.get("home-include-reference-files"),
            copy_hint_text: words.get("home-copy-hint-text"),
            copy_hint_files: words.get("home-copy-hint-files"),
            edit_pack: words.get("home-edit-pack"),
            pack_zip: words.get("home-pack-zip"),
            recopy: words.get("home-recopy"),
            open_reference: words.get("home-open-reference"),
            refresh: words.get("home-refresh"),
            current_draft: words.get("home-current-draft"),
            chosen_references: words.get("home-chosen-references"),
            choose_references: words.get("home-choose-references"),
            include_pdfs: words.get("home-include-pdfs"),
            save_pack: words.get("home-save-pack"),
            start_references: words.get("home-start-references"),
            review_intake: words.get("intake-review"),
            choose_folder: words.get("intake-folder"),
            paste_to_add: words.get("home-paste-to-add"),
            reference_input: words.get("home-reference-input"),
            add_reference: words.get("home-add-reference"),
            history: words.get("home-history"),
            history_all: words.get("home-history-all"),
            history_since_opening: words.get("home-history-since-opening"),
            references_filename: words.get("home-references-filename"),
            cancel: words.get("home-cancel"),
            documents: words.get("home-documents"),
            library: words.get("home-my-library"),
            needs_attention: words.get("home-needs-attention"),
            citations: words.get("home-citations"),
            bibliography: words.get("settings-project-bibliography"),
            copy_bibliography: words.get("session-copy"),
            share: words.get("home-share-action"),
            no_citations: words.get("home-document-no-citations"),
            review_changes: words.get("home-review-changes"),
            show_diff: words.get("home-show-diff"),
            change_added: words.get("home-change-added"),
            change_removed: words.get("home-change-removed"),
            change_changed: words.get("home-change-changed"),
            change_moved: words.get("home-change-moved"),
            applied: words.get("home-applied"),
            undo: words.get("picker-undo"),
        },
    }
}

/// The library a window request names, else the one in settings.
fn library_source(
    library_file: Option<String>,
    saved: &settings::Settings,
) -> Result<Option<settings::LibrarySetting>, EngineError> {
    match library_file {
        Some(path) if !Path::new(&path).is_absolute() => Err(ErrorCode::BadInput.into()),
        Some(path) => Ok(Some(settings::LibrarySetting::Bibtex(path.into()))),
        None => Ok(saved.chosen().cloned()),
    }
}

/// The Library destination (`home/overview`).
impl Session {
    pub(crate) fn overview(
        &mut self,
        request: HomeOverviewRequest,
        engine: Engine,
        settings: PathBuf,
    ) -> Result<HomeLibraryOverview, EngineError> {
        let loaded = settings::load(&settings);
        let defaults = settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let explicit = request.library_file.is_some();
        let source = library_source(request.library_file, saved)?;
        let work = Work::local(&settings, Words(request.language), engine);
        let profile = saved.device.zotero_profile.as_deref();
        let view = LibraryView::app(explicit);
        let read = work
            .engine
            .open_chosen(&settings, source.as_ref(), profile, view, &work.cancel);
        self.show(work, source.as_ref(), read.unwrap_or_else(Some), explicit)
    }

    /// The overview of a library that is open in `engine`, or still `reading`.
    pub(crate) fn opened(
        &mut self,
        language: Language,
        engine: Engine,
        settings: &Path,
        source: &settings::LibrarySetting,
        problem: Option<EngineError>,
        reading: bool,
    ) -> Result<HomeLibraryOverview, EngineError> {
        let unread = reading && engine.snapshot()?.objects().is_empty();
        let work = Work::local(settings, Words(language), engine);
        let mut overview = self.show(work, Some(source), problem, false)?;
        if unread {
            // The rows say how many are known. The source's own count follows.
            overview.references = None;
        }
        self.browse.reading = reading;
        Ok(overview)
    }

    fn show(
        &mut self,
        work: Work,
        source: Option<&settings::LibrarySetting>,
        problem: Option<EngineError>,
        explicit: bool,
    ) -> Result<HomeLibraryOverview, EngineError> {
        let mut overview = work.library_overview(source, problem);
        overview.actions = self
            .state
            .recover_lock()
            .memory
            .overview(work.words, work.library_tools(&overview))?;
        self.browse.reading = false;
        self.browse.connected.clear();
        self.browse.zotero = None;
        self.browse.listed.clear();
        self.browse.problem = overview.problem.clone();
        self.browse.engine = Some(work.engine.clone());
        if !explicit && source.is_some() && overview.problem.is_none() {
            for info in work.engine.libraries()?.libraries {
                if info.kind == ibis_core::contract::LibraryKind::Snapshot {
                    continue;
                }
                if info.kind == ibis_core::contract::LibraryKind::Zotero {
                    self.browse.zotero = Some(work.engine.clone());
                }
                let name = work
                    .engine
                    .picker_library_name(&info.id)
                    .unwrap_or_else(|| overview.name.clone());
                self.browse.connected.insert(info.id.as_str().to_owned(), name);
            }
            self.browse.listed = work.engine.listed_attachments();
        }
        Ok(overview)
    }
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) browse: library::Browse,
    pub(crate) checked_documents: CheckedDocuments,
    intake: library::intake::Pending,
    next: u64,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    last: Option<Job>,
    /// A report can stay visible while the window runs other jobs.
    memory: Memory,
}

struct Job {
    withheld: Option<HomeHandoff>,
    upload: Option<crate::service::UploadPlan>,
    state: Arc<HomeJobState>,
    words: Words,
    cancel: Cancellation,
    changes: Arc<Subscription>,
    replaceable: bool,
    /// [`writes`]: what the work says happened stands, even after Cancel.
    writes: bool,
}

/// Whether `work` changes anything that lasts. Cancelling can come too late
/// for such work, and the person must then hear that it was done.
fn writes(work: &HomeWork) -> bool {
    use HomeWork::*;
    match work {
        LibraryChange { change } => !matches!(
            change,
            HomeLibraryChange::ReadIntake { .. } | HomeLibraryChange::LookUpIntake { .. }
        ),
        UndoRename { .. }
        | ExportDocument { .. }
        | FinishDocument { .. }
        | ExportReferences { .. }
        | Upload { .. }
        | Offered { .. }
        | StartReferences { .. } => true,
        ChooseDocument { .. }
        | OpenDocument { .. }
        | CheckDocument { .. }
        | CheckDocumentLocal { .. }
        | Cited {}
        | CitedSinceOpening {}
        | CopyCitation { .. }
        | ReviewBibliography { .. }
        | OpenReference { .. }
        | Share { .. }
        | AcknowledgePack { .. }
        | CheckLibrary {} => false,
    }
}

impl Job {
    fn new(id: u64, words: Words, changes: Arc<Subscription>, replaceable: bool, writes: bool) -> Self {
        Self {
            withheld: None,
            upload: None,
            state: Arc::new(HomeJobState {
                id,
                status: words.get("home-opening"),
                running: true,
                cancellable: true,
                opened_document: None,
                result: None,
            }),
            words,
            changes,
            cancel: Cancellation::default(),
            replaceable,
            writes,
        }
    }

    fn publish(&self) {
        self.changes.job(self.state.clone());
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Clone, Default)]
struct Progress {
    id: u64,
    session: Weak<Mutex<State>>,
}

impl Progress {
    // Commit the visible state and its offered fixes together. The worker
    // cannot keep a closed window or its subscription alive.
    fn update(&self, edit: impl FnOnce(&mut Job, &mut Memory)) {
        let Some(session) = self.session.upgrade() else { return };
        let mut state = session.recover_lock();
        let State { last, memory } = &mut *state;
        let Some(job) = last.as_mut().filter(|job| job.state.id == self.id && job.state.running) else {
            return;
        };
        edit(job, memory);
    }

    fn phase(&self, edit: impl FnOnce(&mut HomeJobState)) {
        self.update(|job, _| {
            if job.state.cancellable {
                edit(Arc::make_mut(&mut job.state));
                job.publish();
            }
        });
    }

    fn finish(&self, result: Result<HomeResult, String>, before_publish: impl FnOnce(&HomeResult, &mut Memory)) {
        self.update(|job, memory| {
            let state = Arc::make_mut(&mut job.state);
            state.running = false;
            match result {
                _ if job.cancel.is_cancelled() && !(job.writes && result.is_ok()) => {
                    state.status = job.words.get("home-cancelled")
                }
                Ok(result) => {
                    before_publish(&result, memory);
                    state.status = job.words.get("home-done");
                    state.result = Some(result);
                }
                Err(message) => state.status = message,
            }
            state.cancellable = false;
            job.publish();
        });
    }
}

impl Session {
    /// The bibliography change the window asks for, if it is still offered.
    pub(crate) fn change(&self, request: HomeChange) -> Result<Change, EngineError> {
        self.state.recover_lock().memory.change(request)
    }

    pub(crate) fn start(
        &mut self,
        request: HomeStartRequest,
        engine: impl FnOnce() -> Result<Engine, EngineError>,
        settings: PathBuf,
        opening: Option<Vec<crate::recents::RecentGroup>>,
        changes: Arc<Subscription>,
    ) -> Result<HomeJobState, EngineError> {
        // A new document can supersede a read, never an in-flight write.
        use HomeWork::*;
        let read = matches!(
            request.work,
            CheckDocument { .. } | CheckDocumentLocal { .. } | OpenDocument { .. }
        );
        let replaceable = read || matches!(request.work, ChooseDocument { .. });
        let checks_document = read || matches!(request.work, UndoRename { .. } | Offered { .. });
        let checks_library = matches!(request.work, CheckLibrary {});
        let mut state = self.state.recover_lock();
        if state
            .last
            .as_ref()
            .is_some_and(|job| job.state.running && !(replaceable && job.replaceable))
        {
            return Err(ErrorCode::BadInput.into());
        }
        let id = self.next.checked_add(1).ok_or(ErrorCode::ResourceLimit)?;
        let words = Words(request.language);
        let target = match &request.work {
            Offered { offer } => state.memory.find(*offer).map(|(_, target)| target.clone()),
            _ => None,
        };
        let saves = state.memory.document.as_ref().and_then(|doc| doc.saves.as_ref());
        let offered = match &request.work {
            Offered { .. } => target.is_some(),
            ExportDocument { path, .. } => saves.is_some_and(|(checked, _)| checked == path),
            FinishDocument { path, .. } => saves.is_some_and(|(checked, finish)| checked == path && *finish),
            _ => true,
        };
        let mut job = Job::new(id, words, changes, replaceable, writes(&request.work));
        let acknowledged = if let AcknowledgePack { revision } = &request.work {
            state
                .last
                .as_mut()
                .and_then(|prior| prior.acknowledge(*revision, &mut job))
        } else {
            None
        };
        // Consume the previous review under the session lock. A replay,
        // reconnect or superseding job has no authority to send the pack.
        let upload = if matches!(request.work, Upload { .. }) {
            let current = Arc::make_mut(&mut job.state);
            current.cancellable = false;
            current.status = words.get("home-uploading");
            state
                .last
                .as_mut()
                .filter(|prior| {
                    matches!(
                        prior.state.result,
                        Some(HomeResult::Pack {
                            pack: HomePack { handoff: Some(_), .. }
                        })
                    )
                })
                .and_then(|prior| prior.upload.take())
        } else {
            None
        };
        if matches!(target, Some(Target::ZoteroCollection { confirm: Some(_), .. })) {
            Arc::make_mut(&mut job.state).cancellable = false;
        }
        let engine = engine()?.with_online_settings(settings.clone());
        let work = Work {
            intake: self.intake.clone(),
            revision: id,
            offers: offers::revision()?,
            targets: Default::default(),
            checked_path: Default::default(),
            manuscript: Default::default(),
            // A finding, its preview and its apply use the same library snapshot.
            engine: if checks_document {
                engine.without_file_watches()
            } else {
                engine
            },
            settings,
            opening,
            words,
            cancel: job.cancel.clone(),
            progress: Progress {
                id,
                session: Arc::downgrade(&self.state),
            },
        };
        let clears_document = match &target {
            Some(target) => target.ends_report(),
            None => offered && (checks_document || replaceable),
        };
        let progress = work.progress.clone();
        let checked_documents = self.checked_documents.clone();
        std::thread::Builder::new()
            .name("ibis-home-job".into())
            .spawn(move || {
                let mut checked_path = None;
                let mut offers = None;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !offered {
                        return Err(words.get("home-report-changed"));
                    }
                    if let AcknowledgePack { .. } = request.work {
                        return acknowledged
                            .map(|pack| HomeResult::Pack { pack })
                            .ok_or_else(|| words.get("home-upload-changed"));
                    }
                    if let Upload { confirmation } = &request.work {
                        return work.upload(upload, confirmation);
                    }
                    work.run(request, target).inspect(|result| {
                        if let Some(path) = work.checked_path.take()
                            && settings::load(&work.settings)
                                .cites()
                                .is_ok_and(|saved| saved.portable.recent_citations())
                        {
                            checked_path = Some(path);
                        }
                        if let HomeResult::Report { report } = result {
                            offers = Some(work.bind(report, checks_library));
                        }
                    })
                }))
                .unwrap_or_else(|_| Err(words.error(ErrorCode::Internal.into())));
                progress.finish(result, |result, memory| {
                    if checks_library {
                        memory.library = offers;
                    } else if checks_document && offers.is_some() {
                        memory.document = offers;
                    }
                    if let HomeResult::Report { report } = result
                        && let Some(path) = checked_path
                    {
                        checked_documents.observe(path, &report.citations);
                    }
                });
            })
            .map_err(|_| EngineError::new(ErrorCode::ResourceLimit))?;
        self.next = id;
        if clears_document {
            state.memory.document = None;
        }
        let job = state.last.insert(job);
        job.publish();
        Ok((*job.state).clone())
    }

    pub(crate) fn cancel(&mut self, id: u64) -> Result<HomeJobState, EngineError> {
        let mut state = self.state.recover_lock();
        let job = state
            .last
            .as_mut()
            .filter(|job| job.state.id == id)
            .ok_or(ErrorCode::NotFound)?;
        if job.state.cancellable {
            let current = Arc::make_mut(&mut job.state);
            current.cancellable = false;
            current.status = job.words.get("home-cancelling");
            job.cancel.cancel();
            job.publish();
        }
        Ok((*job.state).clone())
    }

    pub(crate) fn clear(&mut self) {
        let mut state = self.state.recover_lock();
        if let Some(job) = state.last.take() {
            job.changes.clear_job();
        }
        state.memory = Memory::default();
        self.intake = Default::default();
    }
}

/// The text, its fingerprint, and the places of the keys it cites.
type Manuscript = (String, Fingerprint, Vec<std::ops::Range<usize>>);

struct Work {
    intake: library::intake::Pending,
    checked_path: std::cell::Cell<Option<String>>,
    // All rename previews use the same bytes. Only the fingerprint survives the job.
    manuscript: std::cell::OnceCell<Option<Manuscript>>,
    revision: u64,
    /// The revision and, by number, the targets of what this work offers.
    offers: u64,
    targets: std::cell::RefCell<Vec<Target>>,
    engine: Engine,
    settings: PathBuf,
    opening: Option<Vec<crate::recents::RecentGroup>>,
    words: Words,
    cancel: Cancellation,
    progress: Progress,
}

impl Work {
    fn local(settings: &Path, words: Words, engine: Engine) -> Self {
        Self {
            intake: Default::default(),
            revision: 0,
            offers: 0,
            targets: Default::default(),
            checked_path: Default::default(),
            manuscript: Default::default(),
            engine: engine.with_online_settings(settings.to_owned()),
            settings: settings.to_owned(),
            opening: None,
            words,
            cancel: Cancellation::default(),
            progress: Progress::default(),
        }
    }

    fn phase(&self, id: &'static str) -> Result<(), String> {
        self.cancel.check().map_err(|error| self.words.error(error))?;
        self.progress.phase(|job| job.status = self.words.get(id));
        Ok(())
    }

    /// Remember a target and give the action that names it.
    fn action(&self, target: Target) -> HomeAction {
        let action = self.words.action(self.next_offer(), &target);
        self.targets.borrow_mut().push(target);
        action
    }

    fn offer(&self, target: Target) -> HomeOffer {
        let offer = self.next_offer();
        self.targets.borrow_mut().push(target);
        offer
    }

    fn next_offer(&self) -> HomeOffer {
        HomeOffer {
            revision: self.offers,
            number: self.targets.borrow().len(),
        }
    }

    fn bind(self, report: &HomeReport, library: bool) -> Offers {
        Offers {
            revision: self.offers,
            targets: self.targets.into_inner(),
            saves: report
                .tools
                .as_ref()
                .filter(|tools| !tools.exports.is_empty())
                .map(|tools| (tools.path.clone(), tools.finish.is_some())),
            engine: (!library).then_some(self.engine),
        }
    }

    fn run(&self, request: HomeStartRequest, target: Option<Target>) -> Result<HomeResult, String> {
        let opened = if let HomeWork::OpenDocument { path } = &request.work {
            let document = self.document(path.clone())?;
            self.progress.phase(|job| job.opened_document = Some(document.clone()));
            Some(document)
        } else {
            None
        };
        let result = self.execute(request, target, opened.clone())?;
        crate::wire::serialized_size(&(&result, opened), crate::protocol::MAX_RESULT_BYTES - 8192)
            .map_err(|_| self.words.error(ErrorCode::ResourceLimit.into()))?;
        Ok(result)
    }

    /// Whether the work names references, all of Ibis's own library.
    fn all_own(&self, work: &HomeWork) -> bool {
        use HomeWork::*;
        let items = match work {
            CopyCitation { items, .. } | ReviewBibliography { items, .. } | ExportReferences { items, .. } => items,
            Share {
                source: HomePackSource::Draft { items } | HomePackSource::Selection { items },
                ..
            } => items,
            OpenReference { item } => std::slice::from_ref(item),
            _ => return false,
        };
        let own = settings::library_root(&self.settings).and_then(|root| LocalLibrary::own_id(&root));
        matches!(own, Ok(Some(own)) if !items.is_empty() && items.iter().all(|item| item.library == own))
    }

    fn execute(
        &self,
        request: HomeStartRequest,
        target: Option<Target>,
        opened: Option<HomeDocument>,
    ) -> Result<HomeResult, String> {
        use HomeWork::*;
        let loaded = settings::load(&self.settings);
        if matches!(request.work, Cited {} | CitedSinceOpening {})
            && !loaded.cites().is_ok_and(|saved| saved.portable.recent_citations())
        {
            return Ok(self.history_off());
        }
        let defaults = settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let work = request.work;
        if let LibraryChange { change } = work {
            return self.change_library(change).map_err(|error| self.words.error(error));
        }
        // References of Ibis's own library are read there, whatever file is open beside it.
        let file = (request.library_file).filter(|_| !self.all_own(&work));
        let explicit = file.is_some();
        let source = library_source(file, saved).map_err(|error| self.words.error(error))?;
        if !matches!(work, ChooseDocument { .. } | StartReferences { .. })
            && !matches!(target, Some(Target::Archive { .. }))
        {
            self.phase("home-loading-library")?;
            let explicit = explicit || matches!(target, Some(Target::ZoteroCollection { .. }));
            let profile = saved.device.zotero_profile.as_deref();
            self.engine
                .open_chosen(
                    &self.settings,
                    source.as_ref(),
                    profile,
                    LibraryView::app(explicit),
                    &self.cancel,
                )
                .map_err(|error| self.words.error(error))?;
        }
        match work {
            LibraryChange { .. } => unreachable!("handled before loading sources"),
            ChooseDocument { path } => Ok(HomeResult::Document {
                document: self.document(path)?,
            }),
            Offered { .. } => match target {
                Some(Target::ZoteroCollection {
                    path, library, confirm, ..
                }) => self.collection(path, library, confirm),
                Some(Target::Rename(rename)) => self.rename_key(rename),
                Some(Target::Archive { url }) => self.archive(url),
                _ => Err(self.words.get("home-report-changed")),
            },
            CheckDocument { path } => self.check(self.document(path)?, true),
            CheckDocumentLocal { path } | OpenDocument { path } => {
                self.check(opened.map_or_else(|| self.document(path), Ok)?, false)
            }
            UndoRename { path, token } => self.undo_rename(path, &token),
            ExportDocument {
                path,
                format,
                destination,
                style,
            } => self.export_document(path, format, destination, style, saved),
            FinishDocument {
                path,
                destination,
                style,
            } => self.finish(path, destination, style, saved),
            Cited {} | CitedSinceOpening {} => self.cited(),
            CopyCitation { items, app } => self.copy(items, app, saved),
            ReviewBibliography { items, style } => self.bibliography(items, style, saved),
            OpenReference { item } => self.open_reference(item),
            ExportReferences {
                items,
                format,
                destination,
                style,
            } => self.export_references(items, format, destination, style, saved),
            Share { source, options } => self.share(source, options, saved),
            AcknowledgePack { .. } | Upload { .. } => Err(self.words.get("home-upload-changed")),
            StartReferences { destination } => self.start_references(destination),
            CheckLibrary {} => {
                let result = self.check_library(match &source {
                    Some(settings::LibrarySetting::Bibtex(path)) => Some(path.as_path()),
                    _ => None,
                });
                if result.is_ok() {
                    self.checked_now(source.as_ref());
                }
                result
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Words(pub(crate) Language);

impl Words {
    pub(crate) fn get(self, id: &str) -> String {
        self.with(id, &[])
    }

    pub(crate) fn with(self, id: &str, args: &[(&str, &str)]) -> String {
        catalogue::say(self.0, id, args)
    }

    fn counted(self, id: &str, counts: &[(&str, usize)]) -> String {
        catalogue::counted_in(self.0, id, &[], counts).unwrap_or_else(|| id.to_owned())
    }

    fn problem(self, problem: Problem) -> String {
        catalogue::message_in(self.0, &problem.info.message, Audience::App)
    }

    /// Why a `.bib` was left alone, with the line to mend in a damaged one.
    fn refused(self, refusal: WriteProblem, line: Option<usize>) -> String {
        match (refusal, line) {
            (_, Some(line)) => self.with("home-bib-damaged-at", &[("line", &line.to_string())]),
            // Their advice is for a change an AI app proposed.
            (WriteProblem::Changed | WriteProblem::KeyTaken, None) => self.get(&refusal.problem().info.message.id),
            _ => self.problem(refusal.problem()),
        }
    }

    fn error(self, error: EngineError) -> String {
        if error.code == ErrorCode::Cancelled {
            self.get("home-cancelled")
        } else {
            self.problem(error.into())
        }
    }
}

#[cfg(test)]
mod tests;
