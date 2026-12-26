//! Saving over a file the person agreed to replace, and never over what Ibis reads.
use super::document::absolute;
use super::{Words, Work, library_source};
use crate::service::{destination_path, place_copy, replaceable_path, same_file, seen};
use crate::settings::{self, LibrarySetting};
use crate::write::not_created;
use crate::{Cancellation, Engine};
use ibis_core::contract::home::{HomeResult, HomeSaveShareRequest, HomeSaveShareResult};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::atomic_file::AtomicFile;
use std::fs;
use std::path::{Path, PathBuf};

/// Where a file may be replaced: no library, no project's file and not the document itself.
fn replaceable(
    engine: &Engine,
    library: Option<&LibrarySetting>,
    document: Option<&Path>,
    destination: &Path,
    cancel: &Cancellation,
) -> Result<PathBuf, EngineError> {
    let path = replaceable_path(destination)?;
    let (mut own, failed) = match document {
        Some(document) => crate::bibliography_files(document, cancel)?,
        None => Default::default(),
    };
    own.extend(failed.into_iter().flatten());
    let library = match library {
        Some(LibrarySetting::Bibtex(file)) => Some(file.as_path()),
        _ => None,
    };
    let read = library
        .into_iter()
        .chain(document)
        .chain(own.iter().map(PathBuf::as_path));
    if engine.chose(&path) || read.into_iter().any(|file| same_file(file, &path)) {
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

/// Save a file the Share sheet has ready where the person chose.
pub(crate) fn save_share(request: HomeSaveShareRequest, engine: &Engine, settings: &Path) -> HomeSaveShareResult {
    let words = Words(request.language);
    let saved = || -> Result<(), EngineError> {
        let bad = || EngineError::from(ErrorCode::BadInput);
        let root = super::references::clear_old_packs().map_err(|_| bad())?;
        let source = fs::canonicalize(&request.path).map_err(|_| bad())?;
        if !source.is_file() || !source.starts_with(root.canonicalize().map_err(|_| bad())?) {
            return Err(bad());
        }
        let destination = Path::new(&request.destination);
        let bytes = fs::read(&source).map_err(not_created)?;
        let path = if request.replace {
            let loaded = settings::load(settings);
            let defaults = settings::Settings::default();
            let library = library_source(request.library_file.clone(), loaded.cites().unwrap_or(&defaults))?;
            replaceable(engine, library.as_ref(), None, destination, &Cancellation::default())?
        } else {
            destination_path(destination)?
        };
        let there = request.replace.then(|| seen(&path)).flatten();
        let stored = AtomicFile::export(&path, &bytes)
            .and_then(AtomicFile::stored)
            .map_err(not_created)?;
        place_copy(stored, &path, there)
    };
    HomeSaveShareResult {
        problem: saved().err().map(|error| words.error(error)),
    }
}
