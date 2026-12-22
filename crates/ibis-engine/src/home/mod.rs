//! Window jobs publish progress and results on their owning connection.
//! Workers have no authority to publish after replacement or disconnect.

mod checked_documents;
mod cloud;
mod document;
mod library;
mod pack_scope;
mod references;
mod review;

pub(crate) use checked_documents::CheckedDocuments;

pub(crate) use references::clear_old_packs;

use crate::catalogue::{self, Audience};
use crate::events::Subscription;
use crate::request::{BibRequest, ItemSelector};
use crate::{Cancellation, Engine, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint, Language, Problem};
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
            reading_list: words.get("app-share-page-title"),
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
        None => Ok(saved.portable.library.clone()),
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
        let overview = work.library_overview(source.as_ref(), saved);
        self.browse.connected.clear();
        self.browse.problem = overview.problem.clone();
        if let Some(source) = source
            && Some(&source) == saved.portable.library.as_ref()
            && overview.problem.is_none()
        {
            let libraries = work.engine.libraries()?.libraries;
            // The window can be opened before a picker has observed this source.
            // Only the configured source may publish, never a one-off file.
            let accepted = match source {
                settings::LibrarySetting::Bibtex(_) => work.engine.accept_import(&settings),
                _ => work.engine.accept_manager(&settings),
            };
            if let Err(error) = accepted {
                self.browse.problem = Some(work.words.error(error));
            }
            for info in libraries {
                let name = work
                    .engine
                    .picker_library_name(&info.id)
                    .unwrap_or_else(|| overview.name.clone());
                self.browse.connected.insert(info.id.as_str().to_owned(), name);
            }
        }
        Ok(overview)
    }
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) browse: library::Browse,
    pub(crate) checked_documents: CheckedDocuments,
    next: u64,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    last: Option<Job>,
    /// The document report can stay visible while the window runs other jobs.
    document: Option<DocumentActions>,
}

struct DocumentActions {
    revision: u64,
    targets: Vec<HomeTarget>,
    saves: Option<(String, bool)>,
    original: Option<Fingerprint>,
    engine: Engine,
}

struct Job {
    withheld: Option<HomeHandoff>,
    upload: Option<crate::service::UploadPlan>,
    state: Arc<HomeJobState>,
    words: Words,
    cancel: Cancellation,
    changes: Arc<Subscription>,
    replaceable: bool,
}

impl Job {
    fn new(id: u64, words: Words, changes: Arc<Subscription>, replaceable: bool) -> Self {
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
    fn update(&self, edit: impl FnOnce(&mut Job, &mut Option<DocumentActions>)) {
        let Some(session) = self.session.upgrade() else { return };
        let mut state = session.recover_lock();
        let State { last, document } = &mut *state;
        let Some(job) = last.as_mut().filter(|job| job.state.id == self.id && job.state.running) else {
            return;
        };
        edit(job, document);
    }

    fn phase(&self, edit: impl FnOnce(&mut HomeJobState)) {
        self.update(|job, _| {
            if job.state.cancellable {
                edit(Arc::make_mut(&mut job.state));
                job.publish();
            }
        });
    }

    fn finish(
        &self,
        result: Result<(HomeResult, Option<DocumentActions>), String>,
        before_publish: impl FnOnce(&HomeResult),
    ) {
        self.update(|job, document| {
            let state = Arc::make_mut(&mut job.state);
            state.running = false;
            match result {
                _ if job.cancel.is_cancelled() => state.status = job.words.get("home-cancelled"),
                Ok((result, actions)) => {
                    before_publish(&result);
                    if actions.is_some() {
                        *document = actions;
                    }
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
    /// A shell Add must be exactly one offered row or the whole ordered batch.
    /// Never fall back to the picker's (possibly newer) library.
    pub(crate) fn addition_engine(&self, request: &BibRequest) -> Result<Option<Engine>, EngineError> {
        let BibRequest::Add {
            path,
            entries,
            revision,
            ..
        } = request
        else {
            return Ok(None);
        };
        let state = self.state.recover_lock();
        if let Some(document) = &state.document
            && Some(document.revision) == *revision
            && document.targets.iter().any(|target| {
                let HomeTarget::Add {
                    file, entries: offered, ..
                } = target
                else {
                    return false;
                };
                path == Path::new(file)
                    && entries.len() == offered.len()
                    && entries.iter().zip(offered).all(|(entry, fix)| {
                        entry.key == fix.key && matches!(&entry.item, ItemSelector::Id(item) if *item == fix.item)
                    })
            })
        {
            return Ok(Some(document.engine.clone()));
        }
        Err(EngineError::because(
            ErrorCode::BadInput,
            ibis_core::contract::ErrorReason::AdditionChanged,
        ))
    }

    fn offered(document: Option<&DocumentActions>, work: &HomeWork) -> bool {
        let targets = |revision| {
            document
                .filter(|doc| doc.revision == revision)
                .into_iter()
                .flat_map(|doc| &doc.targets)
        };
        match work {
            HomeWork::ExportDocument { path, .. } | HomeWork::FinishDocument { path, .. } => document
                .and_then(|doc| doc.saves.as_ref())
                .is_some_and(|(checked, finish)| {
                    checked == path && (*finish || matches!(work, HomeWork::ExportDocument { .. }))
                }),
            HomeWork::RenameKey {
                revision,
                path,
                line,
                from,
                to,
            } => targets(*revision).any(|target| {
                let HomeTarget::Rename {
                    path: document,
                    line: row,
                    from: old,
                    to: new,
                    ..
                } = target
                else {
                    return false;
                };
                path == document && line == row && from == old && to == new
            }),
            HomeWork::ZoteroCollection {
                revision,
                path,
                library,
                confirm,
            } => targets(*revision).any(|target| {
                matches!(target, HomeTarget::ZoteroCollection {
                    path: document, library: offered, confirm: token, ..
                } if path == document && library == offered && confirm == token)
            }),
            HomeWork::ArchiveLink { revision, url } => targets(*revision)
                .any(|target| matches!(target, HomeTarget::Archive { url: offered } if url == offered)),
            _ => true,
        }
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
        let checks_document = read
            || matches!(
                request.work,
                RenameKey { .. } | UndoRename { .. } | ZoteroCollection { .. }
            );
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
        let offered = Self::offered(state.document.as_ref(), &request.work);
        let original = state.document.as_ref().and_then(|doc| doc.original.clone());
        let mut job = Job::new(id, words, changes, replaceable);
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
        if matches!(request.work, ZoteroCollection { confirm: Some(_), .. }) {
            Arc::make_mut(&mut job.state).cancellable = false;
        }
        let engine = engine()?.with_online_settings(settings.clone());
        let work = Work {
            revision: id,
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
        let clears_document = offered && (checks_document || replaceable);
        let progress = work.progress.clone();
        let checked_documents = self.checked_documents.clone();
        std::thread::Builder::new()
            .name("ibis-home-job".into())
            .spawn(move || {
                let mut checked_path = None;
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !offered {
                        return Err(words.get("home-report-changed"));
                    }
                    if let AcknowledgePack { .. } = request.work {
                        return acknowledged
                            .map(|pack| (HomeResult::Pack { pack }, None))
                            .ok_or_else(|| words.get("home-upload-changed"));
                    }
                    if let Upload { confirmation } = &request.work {
                        return work.upload(upload, confirmation).map(|result| (result, None));
                    }
                    work.run(request, original.as_ref()).map(|result| {
                        if let Some(path) = work.checked_path.take()
                            && settings::load(&work.settings)
                                .cites()
                                .is_ok_and(|saved| saved.portable.recent_citations())
                        {
                            checked_path = Some(path);
                        }
                        let actions = match &result {
                            HomeResult::Report { report } if checks_document => Some(work.bind(report)),
                            _ => None,
                        };
                        (result, actions)
                    })
                }))
                .unwrap_or_else(|_| Err(words.error(ErrorCode::Internal.into())));
                progress.finish(result, |result| {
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
            state.document = None;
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
        state.document = None;
    }
}

struct Work {
    checked_path: std::cell::Cell<Option<String>>,
    // All rename previews use the same bytes. Only their fingerprint survives the job.
    manuscript: std::cell::OnceCell<Option<String>>,
    revision: u64,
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
            revision: 0,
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

    fn bind(self, report: &HomeReport) -> DocumentActions {
        let targets = report
            .findings
            .iter()
            .filter_map(|finding| finding.action.as_ref())
            .chain(report.batch.as_deref())
            .chain(&report.actions)
            .filter(|action| {
                matches!(
                    action.target,
                    HomeTarget::ZoteroCollection { .. }
                        | HomeTarget::Add { .. }
                        | HomeTarget::Archive { .. }
                        | HomeTarget::Rename { .. }
                )
            })
            .map(|action| action.target.clone())
            .collect();
        let original = self
            .manuscript
            .into_inner()
            .flatten()
            .map(|text| Fingerprint::of_bytes(text.as_bytes()));
        DocumentActions {
            revision: self.revision,
            targets,
            saves: report
                .tools
                .as_ref()
                .filter(|tools| !tools.exports.is_empty())
                .map(|tools| (tools.path.clone(), tools.finish.is_some())),
            engine: self.engine,
            original,
        }
    }

    fn run(&self, request: HomeStartRequest, original: Option<&Fingerprint>) -> Result<HomeResult, String> {
        let opened = if let HomeWork::OpenDocument { path } = &request.work {
            let document = self.document(path.clone())?;
            self.progress.phase(|job| job.opened_document = Some(document.clone()));
            Some(document)
        } else {
            None
        };
        let result = self.execute(request, original)?;
        crate::wire::serialized_size(&(&result, opened), crate::protocol::MAX_RESULT_BYTES - 8192)
            .map_err(|_| self.words.error(ErrorCode::ResourceLimit.into()))?;
        Ok(result)
    }

    fn execute(&self, request: HomeStartRequest, original: Option<&Fingerprint>) -> Result<HomeResult, String> {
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
            let (item, message) = self.change_library(change).map_err(|error| self.words.error(error))?;
            return Ok(HomeResult::LibraryChanged { item, message });
        }
        let explicit = request.library_file.is_some();
        let source = library_source(request.library_file, saved).map_err(|error| self.words.error(error))?;
        let local = matches!(
            work,
            OpenDocument { .. }
                | CheckDocument { .. }
                | CheckDocumentLocal { .. }
                | CopyCitation { .. }
                | ReviewBibliography { .. }
                | OpenReference { .. }
                | ExportReferences { .. }
                | FinishDocument { .. }
                | ExportDocument { .. }
                | RenameKey { .. }
                | UndoRename { .. }
                | Share { .. }
                | Upload { .. }
                | Cited {}
                | CitedSinceOpening {}
                | CheckLibrary {}
        );
        let picked = match &work {
            CopyCitation { items, .. }
            | ReviewBibliography { items, .. }
            | ExportReferences { items, .. }
            | Share {
                source: HomePackSource::Selection { items } | HomePackSource::Draft { items },
                ..
            } => items.as_slice(),
            OpenReference { item } => std::slice::from_ref(item),
            _ => &[],
        };
        // Actions on My Library rows work offline. Document jobs and actions on
        // references from configured sources still need the selected source.
        // A file named for one job is read alone: beside the Library's copy,
        // each of its citation keys would name two references.
        let committed_only = local
            && !picked.is_empty()
            && crate::library::store::LocalLibrary::connect(
                &settings::library_root(&self.settings).map_err(|error| self.words.error(error))?,
            )
            .map(|library| picked.iter().all(|item| item.library == library.id))
            .map_err(|error| self.words.error(error))?;
        let open_committed = || self.engine.open_committed(&self.settings);
        let source = source.filter(|_| !committed_only);
        if local && source.is_none() {
            open_committed().map_err(|error| self.words.error(error))?;
        }
        if !matches!(
            work,
            ChooseDocument { .. } | StartReferences { .. } | ArchiveLink { .. }
        ) && let Some(source) = &source
        {
            self.phase("home-loading-library")?;
            let read = crate::picker::open_library(
                &self.engine,
                source,
                false,
                saved.device.zotero_profile.as_deref(),
                &self.cancel,
            );
            match read {
                // The saved source joins the Library, as it does in the picker.
                // One the Library cannot take, such as a file with duplicate
                // keys, is still read alone, so its problems can be checked.
                Ok(()) if local && !explicit => {
                    let _ = match source {
                        settings::LibrarySetting::Bibtex(_) => self.engine.accept_import(&self.settings),
                        _ => self.engine.accept_manager(&self.settings),
                    };
                }
                Ok(()) => {}
                // A missing default file must not block opening a manuscript
                // against the committed references still available offline.
                Err(error) => {
                    let can_read_locally = !explicit
                        && matches!(work, OpenDocument { .. } | CheckDocumentLocal { .. })
                        && error.reason == Some(ErrorReason::MissingFile)
                        && open_committed().is_ok()
                        && self.engine.snapshot().is_ok_and(|snapshot| {
                            snapshot.objects().iter().any(|row| row.object.as_record().is_some())
                        });
                    if !can_read_locally {
                        return Err(self.words.error(error));
                    }
                }
            }
        }
        match work {
            LibraryChange { .. } => unreachable!("handled before loading sources"),
            ChooseDocument { path } => Ok(HomeResult::Document {
                document: self.document(path)?,
            }),
            ZoteroCollection {
                path, library, confirm, ..
            } => self.collection(path, library, confirm),
            CheckDocument { path } => self.check(path, true),
            CheckDocumentLocal { path } | OpenDocument { path } => self.check(path, false),
            RenameKey {
                path, line, from, to, ..
            } => self.rename_key(
                path,
                line,
                &from,
                &to,
                original.ok_or_else(|| self.words.get("home-report-changed"))?,
            ),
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
            OpenReference { item } => match self.library_pdf(&item).map_err(|error| self.words.error(error))? {
                Some(uri) => Ok(HomeResult::Open { uri }),
                None => self.open_reference(&item),
            },
            ExportReferences {
                items,
                format,
                destination,
                style,
            } => self.export_references(items, format, destination, style, saved),
            Share { source, options } => self.share(source, options, saved),
            AcknowledgePack { .. } | Upload { .. } => Err(self.words.get("home-upload-changed")),
            ArchiveLink { url, .. } => self.archive(url),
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
