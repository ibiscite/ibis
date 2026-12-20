//! Window jobs publish progress and results on their owning connection.
//! Workers have no authority to publish after replacement or disconnect.

mod cloud;
mod document;
mod library;
mod references;

use crate::catalogue::{self, Audience};
use crate::events::Subscription;
use crate::request::{BibRequest, ItemSelector};
use crate::{Cancellation, Engine, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, Language, Problem};
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

pub fn model(request: HomeReadRequest) -> HomeModel {
    let words = Words(request.language);
    use HomeSection::*;
    HomeModel {
        sections: [
            (ThisDocument, "home-document"),
            (Cited, "home-cited"),
            (AddedByAi, "home-added-by-ai"),
            (Share, "home-share"),
        ]
        .map(|(section, id)| HomeSectionRow {
            section,
            title: words.get(id),
        })
        .into(),
        document_extensions: document::EXTENSIONS.iter().map(|ext| (*ext).into()).collect(),
        cloud_folders: cloud::folders(),
        words: HomeWords {
            choose_document: words.get("home-choose-document"),
            drop_document: words.get("home-drop-document"),
            check_document: words.get("home-check-document"),
            check_library: words.get("home-check-library"),
            finish_document: words.get("home-finish-document"),
            export_references: words.get("home-export-references"),
            export_bibtex: words.get("home-export-bibtex"),
            export_ris: words.get("home-export-ris"),
            export_csl_json: words.get("home-export-csl-json"),
            export_csv: words.get("home-export-csv"),
            export_cff: words.get("home-export-cff"),
            reading_list: words.get("app-share-page-title"),
            export_html: words.get("home-export-html"),
            export_markdown: words.get("home-export-markdown"),
            export_text: words.get("home-export-text"),
            export_rich_text: words.get("home-export-rich-text"),
            save_bibliography: words.get("home-save-bibliography"),
            citation_style: words.get("home-citation-style"),
            default_style: words.get("settings-format-default"),
            search_styles: words.get("palette-search-formats"),
            pack_format: words.get("home-pack-format"),
            pack_folder: words.get("home-pack-folder"),
            share_pack: words.get("home-share-pack"),
            open_document: words.get("home-open-document"),
            reveal_file: words.get("home-reveal-file"),
            copy_file: words.get("home-copy-file"),
            file_copied: words.get("home-file-copied"),
            copy_pack: words.get("home-copy-pack"),
            share_link: words.get("home-share-link"),
            share_link_help: words.get("home-share-link-help"),
            list_copied: words.get("home-list-copied"),
            include_reference_files: words.get("home-include-reference-files"),
            copy_hint_text: words.get("home-copy-hint-text"),
            copy_hint_files: words.get("home-copy-hint-files"),
            pack_references: words.get("home-pack-references"),
            pack_zip: words.get("home-pack-zip"),
            archive_snapshot: words.get("home-archive-snapshot"),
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
            finished_suffix: words.get("home-finished-suffix"),
            cancel: words.get("home-cancel"),
            documents: words.get("home-documents"),
            library: words.get("picker-library-region"),
            needs_attention: words.get("home-needs-attention"),
            citations: words.get("home-citations"),
            bibliography: words.get("settings-project-bibliography"),
            copy_bibliography: words.get("session-copy"),
            share: words.get("home-share-action"),
            no_citations: words.get("home-document-no-citations"),
            review_changes: words.get("home-review-changes"),
            tidy_file: words.get("home-tidy-file"),
            rename_files: words.get("home-rename-files"),
            free_pdfs: words.get("home-free-pdfs"),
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

/// The Library page the window starts on with no document (`home/overview`).
pub fn overview(
    request: HomeOverviewRequest,
    engine: Engine,
    settings: PathBuf,
) -> Result<HomeLibraryOverview, EngineError> {
    let loaded = settings::load(&settings);
    let defaults = settings::Settings::default();
    let saved = loaded.cites().unwrap_or(&defaults);
    let source = library_source(request.library_file, saved)?;
    let work = Work {
        engine: engine.with_online_settings(settings.clone()),
        settings,
        opening: None,
        words: Words(request.language),
        cancel: Cancellation::default(),
        progress: Progress::default(),
    };
    Ok(work.library_overview(source.as_ref(), saved.device.zotero_profile.as_deref()))
}

#[derive(Default)]
pub(crate) struct Session {
    next: u64,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    last: Option<Job>,
    /// The document report can stay visible while the window runs other jobs.
    additions: Option<DocumentAdditions>,
}

struct DocumentAdditions {
    offered: Box<HomeAdditions>,
    engine: Engine,
}

struct Job {
    state: Arc<HomeJobState>,
    words: Words,
    cancel: Cancellation,
    changes: Arc<Subscription>,
    replaceable: bool,
}

impl Job {
    fn new(id: u64, words: Words, changes: Arc<Subscription>, replaceable: bool) -> Self {
        Self {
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

#[derive(Default)]
struct Progress {
    id: u64,
    session: Weak<Mutex<State>>,
}

impl Progress {
    // Commit the visible state and its offered fixes together. The worker
    // cannot keep a closed window or its subscription alive.
    fn update(&self, edit: impl FnOnce(&mut Job, &mut Option<DocumentAdditions>)) {
        let Some(session) = self.session.upgrade() else { return };
        let mut state = session.recover_lock();
        let State { last, additions } = &mut *state;
        let Some(job) = last.as_mut().filter(|job| job.state.id == self.id && job.state.running) else {
            return;
        };
        edit(job, additions);
    }

    fn phase(&self, edit: impl FnOnce(&mut HomeJobState)) {
        self.update(|job, _| {
            if job.state.cancellable {
                edit(Arc::make_mut(&mut job.state));
                job.publish();
            }
        });
    }

    fn finish(&self, result: Result<HomeResult, String>, engine: Option<Engine>) {
        self.update(|job, additions| {
            let state = Arc::make_mut(&mut job.state);
            state.running = false;
            match result {
                _ if !state.cancellable => state.status = job.words.get("home-cancelled"),
                Ok(result) => {
                    if let (HomeResult::Report { report }, Some(engine)) = (&result, engine) {
                        *additions = report
                            .additions
                            .clone()
                            .map(|offered| DocumentAdditions { offered, engine });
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
    pub(crate) fn addition_engine(&self, request: &BibRequest) -> Option<Engine> {
        let BibRequest::Add { path, entries, .. } = request else {
            return None;
        };
        let state = self.state.recover_lock();
        let additions = state.additions.as_ref()?;
        let offered = &additions.offered;
        (path == Path::new(&offered.file)
            && entries.iter().all(|entry| {
                offered.entries.iter().any(|fix| {
                    entry.key == fix.key && matches!(&entry.item, ItemSelector::Id(item) if *item == fix.item)
                })
            }))
        .then(|| additions.engine.clone())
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
        let checks_document = read || matches!(request.work, RenameKey { .. } | UndoRename { .. });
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
        let job = Job::new(id, words, changes, replaceable);
        let engine = engine()?.with_online_settings(settings.clone());
        let work = Work {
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
        std::thread::Builder::new()
            .name("ibis-home-job".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work.run(request)))
                    .unwrap_or_else(|_| Err(words.error(ErrorCode::Internal.into())));
                work.progress.finish(result, checks_document.then_some(work.engine));
            })
            .map_err(|_| EngineError::new(ErrorCode::ResourceLimit))?;
        self.next = id;
        if replaceable {
            state.additions = None;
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
        state.additions = None;
    }
}

struct Work {
    engine: Engine,
    settings: PathBuf,
    opening: Option<Vec<crate::recents::RecentGroup>>,
    words: Words,
    cancel: Cancellation,
    progress: Progress,
}

impl Work {
    fn phase(&self, id: &'static str) -> Result<(), String> {
        self.cancel.check().map_err(|error| self.words.error(error))?;
        self.progress.phase(|job| job.status = self.words.get(id));
        Ok(())
    }

    fn run(&self, request: HomeStartRequest) -> Result<HomeResult, String> {
        let opened = if let HomeWork::OpenDocument { path } = &request.work {
            let document = self.document(path.clone())?;
            self.progress.phase(|job| job.opened_document = Some(document.clone()));
            Some(document)
        } else {
            None
        };
        let result = self.execute(request)?;
        crate::wire::serialized_size(&(&result, opened), crate::protocol::MAX_RESULT_BYTES - 8192)
            .map_err(|_| self.words.error(ErrorCode::ResourceLimit.into()))?;
        Ok(result)
    }

    fn execute(&self, request: HomeStartRequest) -> Result<HomeResult, String> {
        use HomeWork::*;
        let loaded = settings::load(&self.settings);
        if matches!(request.work, Cited {} | CitedSinceOpening {})
            && !loaded.cites().is_ok_and(|saved| saved.portable.recent_citations())
        {
            return Ok(self.history_off());
        }
        let defaults = settings::Settings::default();
        let saved = loaded.cites().unwrap_or(&defaults);
        let source = library_source(request.library_file, saved).map_err(|error| self.words.error(error))?;
        let work = request.work;
        if !matches!(
            work,
            ChooseDocument { .. } | StartReferences { .. } | ArchiveLink { .. }
        ) && let Some(source) = &source
        {
            self.phase("home-loading-library")?;
            crate::picker::open_library(
                &self.engine,
                source,
                false,
                saved.device.zotero_profile.as_deref(),
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?;
        }
        match work {
            ChooseDocument { path } => Ok(HomeResult::Document {
                document: self.document(path)?,
            }),
            CheckDocument { path } => self.check(path, true),
            CheckDocumentLocal { path } | OpenDocument { path } => self.check(path, false),
            RenameKey { path, line, from, to } => self.rename_key(path, line, &from, &to),
            UndoRename { path, token } => self.undo_rename(path, &token),
            ExportDocument {
                path,
                format,
                destination,
            } => self.export_document(path, format, destination, saved),
            FinishDocument {
                path,
                destination,
                style,
            } => self.finish(path, destination, style, saved),
            Cited {} | CitedSinceOpening {} => self.cited(),
            CopyCitation { items, app } => self.copy(items, app, saved),
            ReviewBibliography { items, style } => self.bibliography(items, style, saved),
            OpenReference { item } => self.open_reference(&item),
            ExportReferences {
                items,
                format,
                destination,
            } => self.export_references(items, format, destination, saved),
            Share {
                source,
                pdfs,
                reference_files,
                destination,
                style,
                folder,
                numbered,
            } => self.share(
                source,
                references::ShareChoice {
                    pdfs,
                    reference_files,
                    destination,
                    style,
                    folder,
                    numbered,
                },
                saved,
            ),
            Upload {
                source,
                pdfs,
                reference_files,
                style,
                numbered,
                title,
                to,
            } => self.upload(
                source,
                references::ShareChoice {
                    pdfs,
                    reference_files,
                    destination: None,
                    style,
                    folder: true,
                    numbered,
                },
                title,
                to,
                saved,
            ),
            ArchiveLink { url } => self.archive(url),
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
    fn get(self, id: &str) -> String {
        self.with(id, &[])
    }

    fn with(self, id: &str, args: &[(&str, &str)]) -> String {
        catalogue::text_in(self.0, id, None, args).unwrap_or_else(|| id.to_owned())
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
