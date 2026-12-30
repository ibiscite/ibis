//! Saving over a file the person agreed to replace, and never over what Ibis reads.
mod staged;
pub(super) use staged::Staged;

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

/// Keep the original inputs on the session, outside the files being shared.
pub(super) struct Origin {
    document: PathBuf,
    pub(super) files: Vec<PathBuf>,
    unread: bool,
}

impl Origin {
    pub(super) fn read(engine: &Engine, document: &Path, cancel: &Cancellation) -> Result<Self, EngineError> {
        let (mut files, mut unread) = engine.document_inputs(document, cancel)?;
        // Retain the old targets as well as the names. An enclosing directory
        // can point elsewhere by the time the Save dialog returns.
        let mut resolved = Vec::new();
        for file in files.iter().map(PathBuf::as_path).chain([document]) {
            cancel.check()?;
            match file.canonicalize() {
                Ok(path) if path != file => resolved.push(path),
                Ok(_) => (),
                Err(_) => unread = true,
            }
        }
        files.extend(resolved);
        Ok(Self {
            document: document.to_owned(),
            files,
            unread,
        })
    }
}

/// Match the source loader, including the bibliography inside a folder library.
pub(super) fn resolved_library(path: &Path) -> Result<PathBuf, EngineError> {
    let path = path.to_owned();
    ibis_sources::inspect_io(move || {
        let file = ibis_sources::folder::library_file(&path);
        file.canonicalize().unwrap_or(file)
    })
    .ok_or_else(|| ErrorCode::SourceUnavailable.into())
}

/// The file the person just agreed to replace. Look before the checks, which can
/// read a whole manuscript: another program may save there meanwhile.
fn agreed(destination: &Path) -> Option<crate::service::SeenFile> {
    seen(&replaceable_path(destination).ok()?)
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
        Some(LibrarySetting::Bibtex(file)) => Some(resolved_library(file)?),
        _ => None,
    };
    let read = library
        .as_deref()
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
        let chosen = absolute(&destination, self.words)?;
        let there = agreed(chosen);
        let target = replaceable(&self.engine, library, document, None, chosen, &self.cancel)
            .map_err(|error| self.words.error(error))?;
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
            place_copy(Some(&self.settings), "save-as", stored, &target, there, || {
                !self.cancel.is_cancelled()
            })
            .map_err(|error| self.words.error(error))?;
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
            if job.state.running || !job.released.contains(&request.path) {
                return None;
            }
            let staged = job.staged.get(&request.path)?.clone();
            Some((
                job.reviewed.clone(),
                job.library_file.clone(),
                job.original_library.clone(),
                job.origin.clone(),
                staged,
            ))
        });
        let save = || -> Result<Option<String>, String> {
            let changed = || words.get("home-report-changed");
            let (doc, library_file, original_library, original, staged) = review.ok_or_else(changed)?;
            let error = |e| words.error(e);
            let bad = || error(ErrorCode::BadInput.into());
            let root = super::references::clear_old_packs().map_err(|_| bad())?;
            let source = Path::new(&request.path);
            let stage = source
                .parent()
                .filter(|path| path.parent() == Some(&root))
                .ok_or_else(bad)?;
            staged::check_directory(stage).map_err(|_| changed())?;
            // Remember what the person agreed to replace before checking the manuscript.
            let target = if let Some(parent) = request.folder.as_deref() {
                if request.destination.is_some() || request.replace {
                    return Err(bad());
                }
                let name = source.file_name().and_then(|n| n.to_str()).ok_or_else(bad)?;
                let (stem, suffix) = if staged.is_folder() {
                    (name, "")
                } else {
                    name.split_at(name.rfind('.').unwrap_or(name.len()))
                };
                let mut path = Path::new(parent).join(name);
                for number in 2..=1000 {
                    if path.symlink_metadata().is_err() || Instant::now() >= until {
                        break;
                    }
                    path = Path::new(parent).join(format!("{stem} ({number}){suffix}"));
                }
                Some((destination_path(&path).map_err(error)?, None))
            } else if let Some(destination) = request.destination.as_deref() {
                if staged.is_folder() && request.replace {
                    return Err(bad());
                }
                let destination = Path::new(destination);
                let there = request.replace.then(|| agreed(destination)).flatten();
                let path = if request.replace {
                    let loaded = settings::load(settings);
                    let defaults = settings::Settings::default();
                    let library = library_source(
                        library_file.clone().or(request.library_file),
                        loaded.cites().unwrap_or(&defaults),
                    )
                    .map_err(error)?;
                    let current = match loaded.cites().unwrap_or(&defaults).chosen() {
                        Some(LibrarySetting::Bibtex(file)) => Some(resolved_library(file).map_err(error)?),
                        _ => None,
                    };
                    if original_library
                        .iter()
                        .chain(current.iter())
                        .any(|file| same_file(file, destination))
                    {
                        return Err(error(EngineError::because(
                            ErrorCode::BadInput,
                            ErrorReason::DestinationInUse,
                        )));
                    }
                    let document = original
                        .as_ref()
                        .map(|origin| origin.document.as_path())
                        .or_else(|| doc.as_ref().map(|review| review.path.as_path()));
                    replaceable(
                        engine,
                        library.as_ref(),
                        document,
                        original.as_deref(),
                        destination,
                        &Cancellation::default(),
                    )
                    .map_err(error)?
                } else {
                    destination_path(destination).map_err(error)?
                };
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
            if staged.is_folder()
                && let Some((path, _)) = &target
            {
                staged
                    .save_folder(source, path, || Instant::now() >= until)
                    .map_err(|e| error(not_created(e)))?;
                return Ok(Some(path.to_string_lossy().into_owned()));
            }
            // Only the bytes verified here can reach Save As. Native delivery checks
            // the same contents as late as possible before returning the path.
            let checked = staged.verify(source, target.is_some(), || Instant::now() >= until);
            in_time()?;
            let bytes = checked.map_err(|_| changed())?;
            if let Some((path, there)) = target {
                let file_error = |e| error(not_created(e));
                let stored = AtomicFile::export(&path, &bytes)
                    .and_then(AtomicFile::stored)
                    .map_err(file_error)?;
                in_time()?;
                place_copy(Some(settings), "save-share", stored, &path, there, || {
                    Instant::now() < until
                })
                .map_err(error)?;
                return Ok(Some(path.to_string_lossy().into_owned()));
            }
            Ok(None)
        };
        match save() {
            Ok(saved) => HomeSaveShareResult { saved, problem: None },
            Err(problem) => HomeSaveShareResult {
                saved: None,
                problem: Some(problem),
            },
        }
    }
}
