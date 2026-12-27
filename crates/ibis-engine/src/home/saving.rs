//! Saving over a file the person agreed to replace, and never over what Ibis reads.
use super::document::absolute;
use super::{Session, Words, Work, library_source};
use crate::service::{destination_path, place_copy, replaceable_path, same_file, seen};
use crate::settings::{self, LibrarySetting};
use crate::write::not_created;
use crate::{Cancellation, Engine};
use ibis_core::contract::home::{HomeResult, HomeSaveShareRequest, HomeSaveShareResult};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::atomic_file::AtomicFile;
use ibis_os::sync::MutexExt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Kept beside the staged files, never inside a pack. A document may change
/// while the save dialog is open, so protect both the old and the new inputs.
#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Origin {
    document: PathBuf,
    files: Vec<PathBuf>,
    unread: bool,
}

impl Origin {
    pub(super) fn read(engine: &Engine, document: &Path, cancel: &Cancellation) -> Result<Self, EngineError> {
        let (files, unread) = engine.document_inputs(document, cancel)?;
        Ok(Self {
            document: document.to_owned(),
            files,
            unread,
        })
    }
}

/// Where a file may be replaced: no library, no project's file and not the document itself.
fn replaceable(
    engine: &Engine,
    library: Option<&LibrarySetting>,
    document: Option<&Path>,
    original: Option<&Origin>,
    destination: &Path,
    cancel: &Cancellation,
) -> Result<PathBuf, EngineError> {
    let path = replaceable_path(destination)?;
    let (own, unread) = match document {
        Some(document) => engine.document_inputs(document, cancel)?,
        None => Default::default(),
    };
    let library = match library {
        Some(LibrarySetting::Bibtex(file)) => Some(file.as_path()),
        _ => None,
    };
    let read = library
        .into_iter()
        .chain(document)
        .chain(own.iter().map(PathBuf::as_path))
        .chain(
            original
                .into_iter()
                .flat_map(|origin| origin.files.iter().map(PathBuf::as_path)),
        );
    let uncertain = (unread || original.is_some_and(|origin| origin.unread))
        && path.extension().is_some_and(|ext| {
            ["bib", "json", "yaml", "yml", "ris"]
                .iter()
                .any(|name| ext.eq_ignore_ascii_case(name))
        })
        && path.is_file();
    if uncertain || engine.chose(&path) || read.into_iter().any(|file| same_file(file, &path)) {
        return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::DestinationInUse));
    }
    Ok(path)
}

impl Work {
    /// Run a job that writes a new file. Over an existing one the job writes elsewhere first, so
    /// the old file stays until the new one is whole.
    pub(super) fn save(
        &self,
        destination: String,
        replace: bool,
        library: Option<&LibrarySetting>,
        document: Option<&Path>,
        write: impl FnOnce(String) -> Result<HomeResult, String>,
    ) -> Result<HomeResult, String> {
        if !replace {
            return write(destination);
        }
        let file_error = |error| self.words.error(not_created(error));
        let target = replaceable(
            &self.engine,
            library,
            document,
            None,
            absolute(&destination, self.words)?,
            &self.cancel,
        )
        .map_err(|error| self.words.error(error))?;
        let there = seen(&target);
        let folder = tempfile::tempdir().map_err(file_error)?;
        let staged = folder.path().join(target.file_name().unwrap_or_default());
        let mut result = write(staged.to_string_lossy().into_owned())?;
        // A job can end well without a file, when there was nothing to write.
        if staged.is_file() {
            let bytes = fs::read(&staged).map_err(file_error)?;
            self.cancel.check().map_err(|error| self.words.error(error))?;
            let stored = AtomicFile::export(&target, &bytes)
                .and_then(AtomicFile::stored)
                .map_err(file_error)?;
            place_copy(stored, &target, there).map_err(|error| self.words.error(error))?;
        }
        if let HomeResult::Report { report } = &mut result
            && report.saved.is_some()
        {
            report.saved = Some(destination);
        }
        Ok(result)
    }
}

impl Session {
    /// Bind Save and native delivery to the files actually released on this connection.
    /// Checking sources can read every PDF. Never hold the session lock during that work.
    pub(crate) fn save_share(
        &self,
        request: HomeSaveShareRequest,
        engine: &Engine,
        fresh: impl FnOnce() -> Result<Engine, EngineError>,
        settings: &Path,
        until: Instant,
    ) -> HomeSaveShareResult {
        let words = Words(request.language);
        let review = self.state.recover_lock().last.as_ref().and_then(|job| {
            (!job.state.running && job.released.contains(&request.path))
                .then(|| (job.reviewed.clone(), job.library_file.clone()))
        });
        let save = || -> Result<(), String> {
            let (doc, library_file) = review.ok_or_else(|| words.get("home-report-changed"))?;
            let error = |e| words.error(e);
            let bad = || error(ErrorCode::BadInput.into());
            let root = super::references::clear_old_packs()
                .and_then(fs::canonicalize)
                .map_err(|_| bad())?;
            let source = fs::canonicalize(&request.path).map_err(|_| bad())?;
            let staged = source.strip_prefix(&root).map_err(|_| bad())?;
            let origin = root
                .join(staged.iter().next().ok_or_else(bad)?)
                .join(super::references::ORIGIN);
            if same_file(&source, &origin) || !(source.is_file() || source.is_dir()) {
                return Err(bad());
            }
            // Remember what the person agreed to replace before checking the manuscript.
            let target = if let Some(destination) = request.destination.as_deref() {
                if !source.is_file() {
                    return Err(bad());
                }
                let destination = Path::new(destination);
                let path = if request.replace {
                    let loaded = settings::load(settings);
                    let defaults = settings::Settings::default();
                    let library = library_source(
                        library_file.clone().or(request.library_file),
                        loaded.cites().unwrap_or(&defaults),
                    )
                    .map_err(error)?;
                    let original: Option<Origin> =
                        serde_json::from_slice(&fs::read(origin).map_err(|_| bad())?).map_err(|_| bad())?;
                    let document = original
                        .as_ref()
                        .map(|origin| origin.document.as_path())
                        .or_else(|| doc.as_ref().map(|review| review.path.as_path()));
                    replaceable(
                        engine,
                        library.as_ref(),
                        document,
                        original.as_ref(),
                        destination,
                        &Cancellation::default(),
                    )
                    .map_err(error)?
                } else {
                    destination_path(destination).map_err(error)?
                };
                let there = request.replace.then(|| seen(&path)).flatten();
                Some((path, there))
            } else if request.replace {
                return Err(bad());
            } else {
                None
            };
            if let Some(doc) = doc {
                Work::local(settings, words, fresh().map_err(error)?.without_file_watches())
                    .recheck_pack(&doc, library_file)?;
            }
            let in_time = || {
                (Instant::now() < until)
                    .then_some(())
                    .ok_or_else(|| error(ErrorCode::TimedOut.into()))
            };
            in_time()?;
            if let Some((path, there)) = target {
                let file_error = |e| error(not_created(e));
                let bytes = fs::read(source).map_err(file_error)?;
                let stored = AtomicFile::export(&path, &bytes)
                    .and_then(AtomicFile::stored)
                    .map_err(file_error)?;
                in_time()?;
                place_copy(stored, &path, there).map_err(error)?;
            }
            Ok(())
        };
        HomeSaveShareResult { problem: save().err() }
    }
}
