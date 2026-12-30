use super::{Cancellation, stop};
use crate::service::{SeenFile, error};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use ibis_os::atomic_file::AtomicFile;
use ibis_sources::document::{self, Refusal};
use ibis_sources::zotero_local::closed::same_local_file;
use std::path::{Path, PathBuf};

pub(super) enum CopyError {
    Document(Refusal),
    Engine(EngineError),
    SameFile,
    OutputExists,
    OutputUnwritable,
}

pub(super) struct CopyPaths {
    pub(super) input: PathBuf,
    pub(super) output: PathBuf,
}

impl CopyPaths {
    pub(super) fn new(input: &Path, output: &Path) -> Result<Self, EngineError> {
        let absolute = |path| std::path::absolute(path).map_err(|_| error(ErrorCode::BadInput));
        Ok(Self {
            input: absolute(input)?,
            output: absolute(output)?,
        })
    }

    pub(super) fn read(self, cancel: &Cancellation) -> Result<(Vec<u8>, CheckedOutput), CopyError> {
        self.read_for_save(cancel, None)
    }

    pub(super) fn read_for_save(
        self,
        cancel: &Cancellation,
        there: Option<SeenFile>,
    ) -> Result<(Vec<u8>, CheckedOutput), CopyError> {
        let stopped = stop(cancel);
        let bytes =
            document::read(&self.input, document::MAX_OFFICE_BYTES, stopped.clone()).map_err(CopyError::Document)?;
        // Read under the local-file rules before comparing no-follow handle
        // identities. A hard link or case alias is also the original.
        match same_local_file(&self.input, &self.output, stopped, document::READ_BUDGET) {
            Ok(Some(true)) => Err(CopyError::SameFile),
            Ok(Some(false)) if there.is_none() => Err(CopyError::OutputExists),
            Ok(_) => Ok((bytes, CheckedOutput(self.output, there))),
            Err(_) => {
                cancel.check().map_err(CopyError::Engine)?;
                Err(CopyError::OutputUnwritable)
            }
        }
    }
}

pub(super) struct CheckedOutput(PathBuf, Option<SeenFile>);

impl CheckedOutput {
    pub(super) fn create(
        self,
        settings: Option<&Path>,
        action: &str,
        bytes: &[u8],
        cancel: &Cancellation,
    ) -> Result<(), CopyError> {
        cancel.check().map_err(CopyError::Engine)?;
        let failed = |error: EngineError| match error.reason {
            Some(ErrorReason::DestinationExists) => CopyError::OutputExists,
            _ if cancel.is_cancelled() => CopyError::Engine(error),
            _ => CopyError::OutputUnwritable,
        };
        let path = if self.1.is_some() {
            self.0
        } else {
            crate::service::destination_path(&self.0).map_err(failed)?
        };
        let staged = AtomicFile::export(&path, bytes)
            .and_then(AtomicFile::stored)
            .map_err(|_| CopyError::OutputUnwritable)?;
        #[cfg(test)]
        BEFORE_COMMIT.with(|hook| {
            if let Some(hook) = hook.take() {
                hook(&path);
            }
        });
        crate::service::place_copy(settings, action, staged, &path, self.1, || !cancel.is_cancelled()).map_err(failed)
    }
}

#[cfg(test)]
thread_local! {
    pub(in crate::service::document) static BEFORE_COMMIT: std::cell::Cell<Option<fn(&Path)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
#[test]
fn a_copy_needs_only_its_destination() {
    let dir = tempfile::tempdir().unwrap();
    let blocked = dir.path().join("profile");
    std::fs::write(&blocked, b"occupied").unwrap();
    let settings = blocked.join("settings.json");
    for (name, profile) in [("one", None), ("two", Some(settings.as_path()))] {
        let path = dir.path().join(name);
        assert!(
            CheckedOutput(path.clone(), None)
                .create(profile, "format-document", b"copy", &Cancellation::default())
                .is_ok()
        );
        assert_eq!(std::fs::read(path).unwrap(), b"copy");
    }
    assert_eq!(std::fs::read(blocked).unwrap(), b"occupied");
}

#[cfg(all(test, unix))]
#[test]
fn a_document_copy_never_replaces_a_private_file() {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("private");
    AtomicFile::new(&path, b"private").unwrap().create().unwrap();
    assert!(matches!(
        CheckedOutput(path.clone(), None).create(None, "format-document", b"copy", &Cancellation::default()),
        Err(CopyError::OutputExists)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"private");
    assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
}
