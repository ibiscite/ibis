//! Window jobs publish progress and results on their owning connection.
//! Workers have no authority to publish after replacement or disconnect.

mod checked_documents;
mod cloud;
pub(crate) mod document;
#[path = "../online/grant_report/window.rs"]
mod grant_report;
mod library;
mod live;
mod marks;
mod offers;
mod pack_scope;
mod references;
mod review;
mod reviewer_reply;
mod saving;
mod share;
mod shown;
pub(crate) use shown::Shown;

pub(crate) use checked_documents::CheckedDocuments;
pub use library::record_form;
pub(crate) use library::{Beside, Last};
use offers::{Change, Memory, Offers};
pub(crate) use offers::{Mark, Rename, Target};

pub(crate) use references::clear_old_packs;

use crate::catalogue::{self, Audience};
use crate::events::Subscription;
use crate::recents::SessionReferences;
use crate::request::BibRequest;
use crate::service::verification::ConfirmedWork;
use crate::write::{WriteProblem, bibtools::BibResult};
use crate::{Cancellation, Engine, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, ItemRef, Language, Problem};
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

pub fn model(request: HomeReadRequest) -> HomeModel {
    let words = Words(request.language);
    use HomeSection::*;
    HomeModel {
        share: share::model(words),
        sections: [(Library, "home-library"), (ThisDocument, "home-document")]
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
        document_extensions: document::EXTENSIONS
            .iter()
            .chain(document::REPLY_ONLY)
            .map(|ext| (*ext).into())
            .collect(),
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
            export_rich_text: words.get(document::RICH_TEXT.0),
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
            references_filename: words.get("home-references-filename"),
            cancel: words.get("home-cancel"),
            documents: words.get("home-documents"),
            library: words.get("home-library"),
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
        let source = library_source(request.library_file, saved)?;
        let work = Work::local(&settings, Words(request.language), engine);
        let profile = saved.device.zotero_profile.as_deref();
        let read = work.engine.open_chosen(source.as_ref(), profile, &work.cancel);
        self.show(work, source.as_ref(), read.err())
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
        let mut overview = self.show(work, Some(source), problem)?;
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
    ) -> Result<HomeLibraryOverview, EngineError> {
        self.browse.shown.library(source);
        let mut overview = work.library_overview(source, problem);
        overview.actions = self
            .state
            .recover_lock()
            .memory
            .overview(work.words, work.library_tools(&overview))?;
        self.browse.reading = false;
        self.browse.libraries.clear();
        self.browse.problem = overview.problem.clone();
        self.browse.engine = Some(work.engine.clone());
        for info in work.engine.libraries()?.libraries {
            let library = library::Connected {
                name: work
                    .engine
                    .picker_library_name(&info.id)
                    .unwrap_or_else(|| overview.name.clone()),
                kind: info.kind,
                file: work.engine.file_path(&info.id)?,
            };
            self.browse.libraries.insert(info.id, library);
        }
        Ok(overview)
    }
}

#[derive(Default)]
pub(crate) struct Session {
    /// Keeps the last file format shared.
    pub(crate) owner: Option<Arc<settings::Owner>>,
    /// What the picker collected, to share from the window.
    pub(crate) picked: Shown,
    pub(crate) browse: library::Browse,
    pub(crate) checked_documents: CheckedDocuments,
    /// Where a citation copied here is noted as cited.
    pub(crate) cited: Option<SessionReferences>,
    intake: library::intake::Pending,
    merge: library::merge::Pending,
    next: u64,
    state: Arc<Mutex<State>>,
    watch: live::Watch,
}

#[derive(Default)]
struct State {
    last: Option<Job>,
    /// A report can stay visible while the window runs other jobs.
    memory: Memory,
}

struct Job {
    withheld: Option<HomeResult>,
    upload: Option<crate::service::UploadPlan>,
    reviewed: Option<Arc<crate::service::PackedDocument>>,
    /// Captured before review, even when exclusions delay the handoff.
    origin: Option<Arc<saving::Origin>>,
    original_library: Option<PathBuf>,
    staged: std::collections::BTreeMap<String, Arc<saving::Staged>>,
    /// A native handoff belongs to the sheet that released these paths.
    released: Vec<String>,
    library_file: Option<String>,
    state: Arc<HomeJobState>,
    words: Words,
    cancel: Cancellation,
    changes: Arc<Subscription>,
    replaceable: bool,
    /// Another choice in the Share sheet replaces this one, and never a document being read.
    share: bool,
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
            HomeLibraryChange::ReadIntake { .. }
                | HomeLibraryChange::LookUpIntake { .. }
                | HomeLibraryChange::DropFiles { .. }
                | HomeLibraryChange::ReadMerge { .. }
                | HomeLibraryChange::MergeDetails { .. }
                | HomeLibraryChange::ToggleMerge { .. }
                | HomeLibraryChange::PreviewMergeText { .. }
        ),
        UndoRename { .. }
        | ExportDocument { .. }
        | FinishDocument { .. }
        | SaveRevision { .. }
        | SaveCorrections { .. }
        | ExportReferences { .. }
        | Upload { .. }
        | Offered { .. } => true,
        ChooseDocument { .. }
        | OpenDocument { .. }
        | CheckDocument { .. }
        | CheckDocumentLocal { .. }
        | RecheckDocument { .. }
        | CompareReply { .. }
        | CheckDocumentForShortcut { .. }
        | CopyCitation { .. }
        | ReviewBibliography { .. }
        | OpenReference { .. }
        | Share { .. }
        | PrepareShare { .. }
        | AcknowledgeShare { .. }
        | AcknowledgePack { .. }
        | Answered { .. }
        | ReadingWeek {}
        | CheckLibrary {} => false,
    }
}

impl Job {
    fn new(id: u64, words: Words, changes: Arc<Subscription>, replaceable: bool, writes: bool) -> Self {
        Self {
            withheld: None,
            upload: None,
            reviewed: None,
            origin: None,
            original_library: None,
            staged: Default::default(),
            released: Vec::new(),
            library_file: None,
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
            share: false,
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
            // The held merge selection already has this revision. A late Cancel
            // must still deliver it so the next press can name that selection.
            match result {
                _ if job.cancel.is_cancelled()
                    && !(job.writes && result.is_ok())
                    && !matches!(result, Ok(HomeResult::Merge { .. })) =>
                {
                    state.status = job.words.get("home-cancelled")
                }
                Ok(result) => {
                    // Changing the format or leaving out PDFs never forgets what was shown.
                    if let Some(doc) = &job.reviewed
                        && let Some(checked) = memory.document.as_mut().and_then(|d| d.checked.as_mut())
                        && doc.path == Path::new(&checked.path)
                        && (checked.pack.is_none() || doc.includes_files())
                    {
                        checked.pack = Some(doc.clone());
                    }
                    if let HomeResult::Share { share } = &result
                        && let Some(handoff) = &share.handoff
                    {
                        job.released = handoff.files.iter().map(|file| file.path.clone()).collect();
                    }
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

    /// Answer the window, and keep the change that Undo takes back.
    pub(crate) fn changed(&self, change: Change, result: BibResult) -> HomeChangeResult {
        let (words, last) = (Words(crate::catalogue::language()), &self.browse.last);
        if let (BibResult::Undone { .. }, BibRequest::Undo { token, .. }) = (&result, &change.request) {
            library::taken_back(last, token);
        }
        let reply = change.reply(words, result);
        if let HomeChangeResult::Applied {
            undo: Some(HomeChange::Undo { path, token }),
            ..
        } = &reply
        {
            library::changed_file(last, words, Path::new(path), token, false);
        }
        reply
    }

    pub(crate) fn start(
        &mut self,
        mut request: HomeStartRequest,
        engine: impl FnOnce() -> Result<Engine, EngineError>,
        settings: PathBuf,
        changes: Arc<Subscription>,
    ) -> Result<HomeJobState, EngineError> {
        // A new document can supersede a read, never an in-flight write.
        use HomeWork::*;
        let mut state = self.state.recover_lock();
        if let RecheckDocument { path } = &request.work {
            let path = path.clone();
            request.work = if state.memory.online.as_ref() == Some(&path) {
                CheckDocument { path }
            } else {
                CheckDocumentLocal { path }
            };
        }
        let read = matches!(
            request.work,
            CheckDocument { .. }
                | CheckDocumentLocal { .. }
                | CheckDocumentForShortcut { .. }
                | OpenDocument { .. }
                | CompareReply { .. }
        );
        let replaceable = read || matches!(request.work, ChooseDocument { .. } | PrepareShare { .. });
        let share = matches!(request.work, PrepareShare { .. });
        let checks_document = read || matches!(request.work, UndoRename { .. } | Offered { .. } | Answered { .. });
        let checks_library = matches!(request.work, CheckLibrary {});
        if state
            .last
            .as_ref()
            .is_some_and(|job| job.state.running && !(replaceable && job.replaceable && (job.share || !share)))
        {
            return Err(ErrorCode::BadInput.into());
        }
        let id = self.next.checked_add(1).ok_or(ErrorCode::ResourceLimit)?;
        match &request.work {
            CheckDocument { path } => state.memory.online = Some(path.clone()),
            CheckDocumentLocal { .. } | OpenDocument { .. } => state.memory.online = None,
            _ => {}
        }
        let words = Words(request.language);
        let target = match &request.work {
            Offered { offer } | Answered { offer, .. } | SaveRevision { offer, .. } | SaveCorrections { offer, .. } => {
                state.memory.find(*offer).map(|(_, target)| target.clone())
            }
            _ => None,
        };
        let saves = state.memory.document.as_ref().and_then(|doc| doc.saves.as_ref());
        let offered = match &request.work {
            Offered { .. } => target.is_some(),
            // Only a form on screen can be answered, so nothing leaves that the person hasn't seen.
            Answered { .. } => matches!(
                target,
                Some(
                    Target::NewWorks { shown: true, .. }
                        | Target::GrantReport { .. }
                        | Target::FreeQuote { confirm: Some(_), .. }
                        | Target::ChooseMark(_)
                )
            ),
            SaveRevision { .. } => matches!(target, Some(Target::SaveRevision { .. })),
            // Only a review on screen has rows to tick.
            SaveCorrections { .. } => matches!(target, Some(Target::PageCorrections { .. })),
            ExportDocument { path, .. } => saves.is_some_and(|(checked, _)| checked == path),
            FinishDocument { path, .. } => saves.is_some_and(|(checked, finish)| checked == path && *finish),
            _ => true,
        };
        let mut job = Job::new(id, words, changes, replaceable, writes(&request.work));
        job.share = share;
        let acknowledged = if let AcknowledgePack { revision } | AcknowledgeShare { revision } = &request.work {
            state.last.as_mut().and_then(|prior| {
                prior.acknowledge(*revision, &mut job, matches!(request.work, AcknowledgeShare { .. }))
            })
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
                        Some(HomeResult::Share {
                            share: HomeShare { handoff: Some(_), .. }
                        }) | Some(HomeResult::Pack {
                            pack: HomePack { handoff: Some(_), .. }
                        })
                    )
                })
                .and_then(|prior| prior.upload.take())
        } else {
            None
        };
        // Consume the approval under the lock, then check its sources on the worker.
        job.library_file = request.library_file.clone();
        if (acknowledged.is_some() || upload.is_some())
            && let Some(prior) = state.last.as_mut()
        {
            // The sheet stays open after an upload. Save still refers to the
            // same reviewed files, even though the upload confirmation is spent.
            job.origin = prior.origin.take();
            job.original_library = prior.original_library.take();
            job.staged = std::mem::take(&mut prior.staged);
            job.released = std::mem::take(&mut prior.released);
            job.reviewed = prior.reviewed.take();
            job.library_file = prior.library_file.take();
        }
        let reviewed = job.reviewed.clone();
        let reviewed_library = job.library_file.clone();
        if matches!(target, Some(Target::ZoteroCollection { confirm: Some(_), .. })) {
            Arc::make_mut(&mut job.state).cancellable = false;
        }
        let engine = engine()?.with_online_settings(settings.clone());
        let mut work = Work {
            list: self.browse.list(&request.work),
            owner: self.owner.clone(),
            shown: self.browse.shown.clone(),
            picked: self.picked.clone(),
            checked: state.memory.document.as_ref().and_then(|d| d.checked.clone()),
            compared: false,
            fingerprint: Default::default(),
            works: Default::default(),
            intake: self.intake.clone(),
            merge: self.merge.clone(),
            last: self.browse.last.clone(),
            revision: id,
            offers: offers::revision()?,
            targets: Default::default(),
            checked_path: Default::default(),
            sources: Default::default(),
            manuscript: Default::default(),
            // Verification and output must read one publication.
            engine: engine.without_file_watches(),
            settings,
            words,
            cancel: job.cancel.clone(),
            progress: Progress {
                id,
                session: Arc::downgrade(&self.state),
            },
        };
        let clears_document = match &target {
            Some(target) => target.ends_report(),
            None => offered && (checks_document || matches!(request.work, ChooseDocument { .. })),
        };
        let progress = work.progress.clone();
        let checked_documents = self.checked_documents.clone();
        let copied = match (&request.work, &self.cited) {
            (CopyCitation { items, app }, Some(cited)) => {
                // Copied for no app in particular, it counts as cited in Ibis.
                let id = app.clone().unwrap_or_else(|| "ibis".into());
                let app = ibis_core::destination::AppId {
                    system: crate::SYSTEM,
                    id,
                }
                .normalized();
                Some((cited.clone(), cited.lock().epoch(), app, items.clone()))
            }
            _ => None,
        };
        std::thread::Builder::new()
            .name("ibis-home-job".into())
            .spawn(crate::catalogue::carried(move || {
                let mut checked_path = None;
                let mut offers = None;
                let mut sources = None;
                let keep_format = share::keeps_format(&work);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if let Some(doc) = reviewed {
                        work.recheck_pack(&doc, reviewed_library)?;
                    }
                    if !offered {
                        return Err(words.get("home-report-changed"));
                    }
                    if let AcknowledgePack { .. } | AcknowledgeShare { .. } = request.work {
                        return acknowledged.ok_or_else(|| words.get("home-upload-changed"));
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
                            sources = work.sources.take();
                            offers = Some(work.bind(report, checks_library));
                        }
                    })
                }))
                .unwrap_or_else(|_| Err(words.error(ErrorCode::Internal.into())));
                if let (Ok(HomeResult::Copied { .. }), Some((cited, epoch, app, items))) = (&result, copied) {
                    cited.record(&epoch, Some(&app), None, &items, None);
                    let _ = cited.flush();
                }
                let chosen = match &result {
                    Ok(HomeResult::Share { share }) => share.choice.format,
                    _ => None,
                };
                progress.finish(result, |result, memory| {
                    if checks_library {
                        memory.library = offers;
                    } else if checks_document && offers.is_some() {
                        memory.document = offers;
                        memory.sources = sources;
                    }
                    if let HomeResult::Report { report } = result
                        && let Some(path) = checked_path
                    {
                        checked_documents.observe(path, &report.citations);
                    }
                });
                if let Some(format) = chosen {
                    keep_format(format);
                }
            }))
            .map_err(|_| EngineError::new(ErrorCode::ResourceLimit))?;
        self.next = id;
        if clears_document {
            state.memory.document = None;
            state.memory.sources = None;
        }
        let job = state.last.insert(job);
        job.publish();
        Ok((*job.state).clone())
    }

    /// The document whose report is out of date, because it or a bibliography
    /// behind it was saved again. While a job runs this waits: the job may be
    /// the very check that is needed.
    pub(crate) fn outdated(&mut self, changes: &Arc<Subscription>) -> Option<String> {
        let sources = {
            let state = self.state.recover_lock();
            if state.last.as_ref().is_some_and(|job| job.state.running) {
                return None;
            }
            state.memory.sources.clone()
        };
        let changes = Arc::downgrade(changes);
        // Outside the lock: a watcher may finish its last call before it ends.
        let wake = move || {
            if let Some(changes) = changes.upgrade() {
                changes.wake();
            }
        };
        if !self.watch.stirred(sources.as_ref(), wake) {
            return None;
        }
        let mut state = self.state.recover_lock();
        let sources = state.memory.sources.as_mut()?;
        sources.saved_again().then(|| sources.document.clone())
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
        self.merge = Default::default();
    }
}

/// The text, its fingerprint, and the places of the keys it cites.
type Manuscript = (String, Fingerprint, crate::write::manuscript::Keys);

struct Work {
    /// The whole list a query showed, when that is what is shared.
    list: Option<library::List>,
    owner: Option<Arc<settings::Owner>>,
    shown: Shown,
    picked: Shown,
    checked: Option<shown::Checked>,
    /// The engine holds the bibliography whose entries were just compared.
    compared: bool,
    /// Of the document's text, with how many of its citations the library lacks.
    fingerprint: std::cell::OnceCell<(Fingerprint, usize)>,
    /// The works the document cites, as this check read them.
    works: std::cell::RefCell<Vec<(ItemRef, ConfirmedWork)>>,
    intake: library::intake::Pending,
    merge: library::merge::Pending,
    last: Last,
    checked_path: std::cell::Cell<Option<String>>,
    sources: std::cell::Cell<Option<live::Sources>>,
    // All rename previews use the same bytes. Only the fingerprint survives the job.
    manuscript: std::cell::OnceCell<Option<Manuscript>>,
    revision: u64,
    /// The revision and, by number, the targets of what this work offers.
    offers: u64,
    targets: std::cell::RefCell<Vec<Target>>,
    engine: Engine,
    settings: PathBuf,
    words: Words,
    cancel: Cancellation,
    progress: Progress,
}

impl Work {
    fn local(settings: &Path, words: Words, engine: Engine) -> Self {
        Self {
            list: None,
            owner: None,
            shown: Default::default(),
            picked: Default::default(),
            checked: None,
            compared: false,
            fingerprint: Default::default(),
            works: Default::default(),
            intake: Default::default(),
            merge: Default::default(),
            last: Default::default(),
            revision: 0,
            offers: 0,
            targets: Default::default(),
            checked_path: Default::default(),
            sources: Default::default(),
            manuscript: Default::default(),
            engine: engine.with_online_settings(settings.to_owned()),
            settings: settings.to_owned(),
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
            checked: report.tools.as_ref().and_then(|tools| {
                let (fingerprint, unresolved) = self.fingerprint.into_inner()?;
                let works = self.works.into_inner();
                // A library that changed during the check has no answer to share.
                if works.len() != tools.items.len() {
                    return None;
                }
                Some(shown::Checked {
                    pack: None,
                    path: tools.path.clone(),
                    fingerprint,
                    unresolved,
                    works,
                })
            }),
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

    fn run(&mut self, request: HomeStartRequest, target: Option<Target>) -> Result<HomeResult, String> {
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

    fn execute(
        &mut self,
        request: HomeStartRequest,
        target: Option<Target>,
        opened: Option<HomeDocument>,
    ) -> Result<HomeResult, String> {
        use HomeWork::*;
        if let Some(doc) = &opened
            && document::reply_only(Path::new(&doc.path))
        {
            return Ok(document::report(self.words.get("reply-choose"), Vec::new(), None));
        }
        let loaded = settings::load(&self.settings);
        let defaults = settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let mut work = request.work;
        if let CheckDocumentForShortcut { path } = work {
            self.phase("home-loading-library")?;
            self.engine = crate::system_actions::shortcuts_engine(&self.engine, saved, &self.cancel)
                .map_err(|error| self.words.error(error))?;
            return self.check(self.document(path)?, false);
        }
        let source = library_source(request.library_file, saved).map_err(|error| self.words.error(error))?;
        // A library switch must never turn a local highlights request into an online read.
        if matches!(work, ReadingWeek {}) && !matches!(source, Some(settings::LibrarySetting::Zotero(_))) {
            return Err(self.words.get("home-report-changed"));
        }
        // Save must protect the library used for this preview even if Settings changes.
        if matches!(work, PrepareShare { .. } | Share { .. })
            && let Some(settings::LibrarySetting::Bibtex(file)) = &source
        {
            let original = saving::resolved_library(file).map_err(|error| self.words.error(error))?;
            self.progress.update(|job, _| job.original_library = Some(original));
        }
        if let LibraryChange {
            change: HomeLibraryChange::ToggleMerge { revision, id },
        } = &work
            && let Some(settings::LibrarySetting::Bibtex(path)) = &source
            && let Ok(file) = crate::chosen::file(path)
            && let Some(answer) = self.tick_held(&file, *revision, *id)
        {
            return Ok(answer);
        }
        if !matches!(work, ChooseDocument { .. } | CompareReply { .. })
            && !matches!(
                target,
                Some(Target::Archive { .. } | Target::NewWorks { .. } | Target::FreeQuote { .. })
            )
        {
            self.phase("home-loading-library")?;
            let profile = saved.device.zotero_profile.as_deref();
            // A document that names its own bibliography can be checked without the library.
            let names_own = |path: &str| {
                crate::chosen::file(Path::new(path))
                    .ok()
                    .and_then(|file| crate::bibliography_files(&file, &self.cancel).ok())
                    .is_some_and(|(files, _)| !files.is_empty())
            };
            let optional = match &work {
                CheckDocument { path }
                | CheckDocumentLocal { path }
                | OpenDocument { path }
                | ExportDocument { path, .. }
                | UndoRename { path, .. }
                | PrepareShare {
                    source: HomePackSource::CheckedDocument { path } | HomePackSource::Document { path },
                    ..
                }
                | Share {
                    source: HomePackSource::CheckedDocument { path } | HomePackSource::Document { path },
                    ..
                } => names_own(path),
                Offered { .. } | Answered { .. } | SaveCorrections { .. } => matches!(
                    &target,
                    Some(
                        Target::CompareSet { path, .. }
                            | Target::BackToCheck { path }
                            | Target::PageReview { path }
                            | Target::PageCorrections { path }
                            | Target::GrantReport { path }
                            | Target::ChooseMark(Mark { path, .. })
                            | Target::FillMark(Mark { path, .. }, _)
                    ) if names_own(path)
                ),
                _ => false,
            };
            if let Err(error) = self.engine.open_chosen(source.as_ref(), profile, &self.cancel)
                && (error.code == ErrorCode::Cancelled || !optional)
            {
                return Err(self.words.error(error));
            }
        }
        if matches!(
            work,
            CheckDocument { .. } | CheckDocumentLocal { .. } | OpenDocument { .. }
        ) || matches!(target, Some(Target::CompareSet { .. } | Target::BackToCheck { .. }))
        {
            self.shown.library(source.as_ref());
        }
        self.verify(&mut work, source.as_ref())?;
        if let ReviewBibliography {
            items, view: Some(_), ..
        }
        | ExportReferences {
            items, view: Some(_), ..
        } = &mut work
            && items.is_empty()
        {
            *items = self.listed()?;
        }
        match work {
            ReadingWeek {} => self.reading_week(),
            LibraryChange { change } => self.change_library(change),
            ChooseDocument { path } => Ok(HomeResult::Document {
                document: self.document(path)?,
            }),
            Offered { .. } => match target {
                Some(Target::ZoteroCollection {
                    path, library, confirm, ..
                }) => self.collection(path, library, confirm),
                Some(Target::CompareSet { path, set }) => self.check_against(self.standing(&path)?, false, Some(&set)),
                Some(Target::PageReview { path }) => self.review_pages(path),
                Some(Target::Rename(rename)) => self.rename_key(rename),
                Some(Target::ChooseMark(mark)) => self.choose_mark(mark),
                Some(Target::FillMark(mark, shown)) => self.fill_mark(&mark, &shown),
                Some(Target::FreeQuote {
                    path,
                    doi,
                    quote,
                    confirm: None,
                }) => self.free_quote(path, doi, quote, None),
                Some(Target::BackToCheck { path }) => self.check(self.standing(&path)?, false),
                Some(Target::Archive { url }) => self.archive(url),
                Some(Target::NewWorks {
                    path, dois, unresolved, ..
                }) => self.ask_new_works(path, dois, unresolved, None),
                Some(Target::GrantReport { path }) => self.ask_grant(path, None),
                _ => Err(self.words.get("home-report-changed")),
            },
            Answered { values, .. } => match target {
                Some(Target::FreeQuote {
                    path,
                    doi,
                    quote,
                    confirm: Some(confirm),
                }) if values.is_empty() => self.free_quote(path, doi, quote, Some(confirm)),
                Some(Target::NewWorks {
                    path,
                    dois,
                    unresolved,
                    shown: true,
                }) => self.new_works(path, dois, unresolved, &values),
                Some(Target::GrantReport { path }) => self.compare_grant(path, &values),
                Some(Target::ChooseMark(mark)) => self.search_mark(mark, &values),
                _ => Err(self.words.get("home-report-changed")),
            },
            CompareReply { path, reply } => self.compare_reply(&path, &reply),
            CheckDocument { path } => self.check(self.document(path)?, true),
            CheckDocumentForShortcut { .. } | RecheckDocument { .. } => Err(self.words.error(ErrorCode::Usage.into())),
            CheckDocumentLocal { path } | OpenDocument { path } => {
                self.check(opened.map_or_else(|| self.document(path), Ok)?, false)
            }
            UndoRename { path, token } => self.undo_rename(path, &token),
            ExportDocument {
                path,
                format,
                destination,
                style,
                replace,
            } => self.save(destination, replace, source.as_ref(), Some(Path::new(&path)), |to| {
                self.export_document(path.clone(), format, to, style, saved)
            }),
            FinishDocument {
                path,
                destination,
                style,
                replace,
            } => self.save(destination, replace, source.as_ref(), Some(Path::new(&path)), |to| {
                self.finish(path.clone(), to, style, saved)
            }),
            // Corrections always create a new copy, even if the save dialog approved replacement.
            SaveCorrections {
                chosen, destination, ..
            } => match target {
                Some(Target::PageCorrections { path }) => self.save_pages(path, chosen, destination),
                _ => Err(self.words.get("home-report-changed")),
            },
            CopyCitation { items, app } => self.copy(items, app, saved),
            ReviewBibliography { items, style, .. } => self.bibliography(items, style, saved),
            OpenReference { item } => self.open_reference(item),
            ExportReferences {
                items,
                format,
                destination,
                style,
                replace,
                ..
            } => self.save(destination, replace, source.as_ref(), None, |to| {
                self.export_references(items, format, to, style, saved)
            }),
            Share { source, options } => {
                let (pack, handoff, _, _) = self.stage_pack(source, options, saved)?;
                Ok(self.review(HomeResult::Pack {
                    pack: HomePack {
                        handoff: Some(handoff),
                        ..pack
                    },
                }))
            }
            PrepareShare { source, choice } => self.prepare_share(source, choice, saved),
            AcknowledgePack { .. } | AcknowledgeShare { .. } | Upload { .. } => {
                Err(self.words.get("home-upload-changed"))
            }
            SaveRevision { destination, .. } => {
                let Some(Target::SaveRevision { key, confirm, .. }) = target else {
                    return Err(self.words.get("revision-unavailable-now"));
                };
                let request = crate::ReferenceSetRequest {
                    path: self.destination(&destination)?,
                    edit: crate::ReferenceSetEdit::Cited {
                        key,
                        confirm: Some(confirm),
                    },
                };
                match self
                    .engine
                    .edit_reference_set(&request, &self.cancel)
                    .map_err(|error| self.words.error(error))?
                {
                    crate::ReferenceSetResult::Saved { .. } => Ok(document::report(
                        self.words.get("revision-saved-new"),
                        Vec::new(),
                        Some(destination),
                    )),
                    _ => Err(self.words.get("revision-unavailable-now")),
                }
            }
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
    fn refused(self, refusal: WriteProblem, line: Option<usize>, files: &[String], pdfs: &[String]) -> String {
        match (refusal, line) {
            (_, Some(line)) => self.with("home-bib-damaged-at", &[("line", &line.to_string())]),
            _ => self.problem(refusal.told(files, pdfs)),
        }
    }

    fn pdfs_stay(self, pdfs: &[String]) -> Option<String> {
        catalogue::pdfs_stay(Some(self.0), pdfs)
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
