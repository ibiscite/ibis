//! Window jobs run off the ordered shell stream. Only that stream can poll
//! or cancel its job, and disconnecting signals cancellation.

mod cloud;
mod document;
mod library;
mod references;

use crate::catalogue::{self, Audience};
use crate::request::{BibRequest, ItemSelector};
use crate::{Cancellation, Engine, settings};
use ibis_core::contract::home::*;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, Language, Problem};
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};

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
        revision: 0,
        manuscript: Default::default(),
        engine: engine.with_online_settings(settings.clone()),
        settings,
        opening: None,
        words: Words(request.language),
        cancel: Cancellation::default(),
        progress: Arc::new(Mutex::new(Progress {
            phase: "home-opening",
            opened_document: None,
        })),
    };
    Ok(work.library_overview(source.as_ref(), saved.device.zotero_profile.as_deref()))
}

#[derive(Default)]
pub(crate) struct Session {
    last: Option<Job>,
    next: u64,
    /// The document report can stay visible while the window runs other jobs.
    document: Option<DocumentActions>,
}

struct DocumentActions {
    revision: u64,
    targets: Vec<HomeTarget>,
    original: Option<Fingerprint>,
    engine: Engine,
}

struct Job {
    id: u64,
    words: Words,
    cancel: Cancellation,
    progress: Arc<Mutex<Progress>>,
    result: mpsc::Receiver<Result<(HomeResult, Option<DocumentActions>), String>>,
    finished: Option<HomeJobState>,
}

struct Progress {
    phase: &'static str,
    opened_document: Option<HomeDocument>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Job {
    fn state(&mut self, document: &mut Option<DocumentActions>) -> HomeJobState {
        if let Some(finished) = &self.finished {
            return finished.clone();
        }
        let result = match self.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err(self.words.error(ErrorCode::Internal.into())),
            Err(mpsc::TryRecvError::Empty) => {
                let cancelling = self.cancel.is_cancelled();
                let progress = self.progress.recover_lock();
                return HomeJobState {
                    id: self.id,
                    status: self
                        .words
                        .get(if cancelling { "home-cancelling" } else { progress.phase }),
                    running: true,
                    cancellable: !cancelling,
                    opened_document: progress.opened_document.clone(),
                    result: None,
                };
            }
        };
        let (status, result) = match result {
            Ok((result, actions)) => {
                if actions.is_some() {
                    *document = actions;
                }
                (self.words.get("home-done"), Some(result))
            }
            Err(message) => (message, None),
        };
        let state = HomeJobState {
            id: self.id,
            status,
            running: false,
            cancellable: false,
            opened_document: self.progress.recover_lock().opened_document.clone(),
            result,
        };
        self.finished = Some(state.clone());
        state
    }
}

impl Session {
    /// A shell Add must be exactly one offered row or the whole ordered batch.
    /// Never fall back to the picker's (possibly newer) library.
    pub(crate) fn addition_engine(&self, request: &BibRequest) -> Result<Option<&Engine>, EngineError> {
        let BibRequest::Add {
            path,
            entries,
            revision,
            ..
        } = request
        else {
            return Ok(None);
        };
        if let Some(document) = &self.document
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
            return Ok(Some(&document.engine));
        }
        Err(EngineError::because(
            ErrorCode::BadInput,
            ibis_core::contract::ErrorReason::AdditionChanged,
        ))
    }

    fn offered(&self, work: &HomeWork) -> bool {
        let targets = |revision| {
            self.document
                .as_ref()
                .filter(|doc| doc.revision == revision)
                .into_iter()
                .flat_map(|doc| &doc.targets)
        };
        match work {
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
    ) -> Result<HomeJobState, EngineError> {
        if self
            .last
            .as_mut()
            .is_some_and(|job| job.state(&mut self.document).running)
        {
            return Err(ErrorCode::BadInput.into());
        }
        self.next = self.next.checked_add(1).ok_or(ErrorCode::ResourceLimit)?;
        let cancel = Cancellation::default();
        let progress = Arc::new(Mutex::new(Progress {
            phase: "home-opening",
            opened_document: None,
        }));
        let (send, result) = mpsc::sync_channel(1);
        let words = Words(request.language);
        let checks_document = matches!(
            request.work,
            HomeWork::CheckDocument { .. }
                | HomeWork::CheckDocumentLocal { .. }
                | HomeWork::OpenDocument { .. }
                | HomeWork::RenameKey { .. }
                | HomeWork::UndoRename { .. }
        );
        let offered = self.offered(&request.work);
        let original = self.document.as_ref().and_then(|doc| doc.original.clone());
        let engine = engine()?.with_online_settings(settings.clone());
        let work = Work {
            revision: self.next,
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
            cancel: cancel.clone(),
            progress: Arc::clone(&progress),
        };
        if offered && (checks_document || matches!(request.work, HomeWork::ChooseDocument { .. })) {
            self.document = None;
        }
        std::thread::Builder::new()
            .name("ibis-home-job".into())
            .spawn(move || {
                if !offered {
                    let _ = send.send(Err(words.get("home-report-changed")));
                    return;
                }
                let result = work.run(request, original.as_ref()).and_then(|result| {
                    let document = work.progress.recover_lock().opened_document.clone();
                    crate::wire::serialized_size(&(&result, document), crate::protocol::MAX_RESULT_BYTES - 8192)
                        .map_err(|_| words.error(ErrorCode::ResourceLimit.into()))?;
                    let actions = match &result {
                        HomeResult::Report { report } if checks_document => Some(work.bind(report)),
                        _ => None,
                    };
                    Ok((result, actions))
                });
                let _ = send.send(result);
            })
            .map_err(|_| EngineError::new(ErrorCode::ResourceLimit))?;
        self.last = Some(Job {
            id: self.next,
            words,
            cancel,
            progress,
            result,
            finished: None,
        });
        self.job(self.next, false)
    }

    pub(crate) fn job(&mut self, id: u64, cancel: bool) -> Result<HomeJobState, EngineError> {
        let job = self
            .last
            .as_mut()
            .filter(|job| job.id == id)
            .ok_or(ErrorCode::NotFound)?;
        if cancel {
            job.cancel.cancel();
        }
        Ok(job.state(&mut self.document))
    }
}

struct Work {
    // All rename previews use the same bytes. Only their fingerprint survives the job.
    manuscript: std::cell::OnceCell<Option<String>>,
    revision: u64,
    engine: Engine,
    settings: PathBuf,
    opening: Option<Vec<crate::recents::RecentGroup>>,
    words: Words,
    cancel: Cancellation,
    progress: Arc<Mutex<Progress>>,
}

impl Work {
    fn phase(&self, id: &'static str) -> Result<(), String> {
        self.cancel.check().map_err(|error| self.words.error(error))?;
        self.progress.recover_lock().phase = id;
        Ok(())
    }

    fn bind(self, report: &HomeReport) -> DocumentActions {
        let targets = report
            .findings
            .iter()
            .filter_map(|finding| finding.action.as_ref())
            .chain(report.batch.as_deref())
            .filter(|action| {
                matches!(
                    action.target,
                    HomeTarget::Add { .. } | HomeTarget::Archive { .. } | HomeTarget::Rename { .. }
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
            engine: self.engine,
            original,
        }
    }

    fn run(&self, request: HomeStartRequest, original: Option<&Fingerprint>) -> Result<HomeResult, String> {
        use HomeWork::*;
        if let OpenDocument { path } = &request.work {
            self.phase("home-opening")?;
            let document = self.document(path.clone())?;
            self.progress.recover_lock().opened_document = Some(document);
        }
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
