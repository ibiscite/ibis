//! An upload waits for the network, so it doesn't hold the lock that other
//! changes need. A lock of its own says that it still runs. The system lets
//! go of that one when the process stops, and recovery sees it.
use super::*;

pub(crate) struct Uploading {
    path: PathBuf,
    lock: Option<FileLock>,
}

impl Drop for Uploading {
    fn drop(&mut self) {
        // Windows removes no file that is still open.
        self.lock = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
impl Uploading {
    /// The process stops: the lock goes and the file stays.
    pub fn stop(mut self) {
        self.lock = None;
        std::mem::forget(self);
    }
}

impl Logbook {
    fn uploading_place(&self, id: &Fingerprint) -> PathBuf {
        self.dir.join(format!("uploading-{}", id.as_str()))
    }

    /// Say that the upload `id` runs, while the caller still has the lock that
    /// all changes need.
    pub fn uploading(&self, id: &Fingerprint) -> Result<Uploading, WriteError> {
        let failed = |_| WriteError::from(WriteProblem::NotSaved);
        let path = self.uploading_place(id);
        let file = open_private(&path).map_err(failed)?;
        let lock = FileLock::acquire(file, Duration::ZERO).map_err(failed)?;
        Ok(Uploading { path, lock: Some(lock) })
    }

    pub(super) fn is_uploading(&self, id: &Fingerprint) -> bool {
        let path = self.uploading_place(id);
        let Ok(file) = std::fs::OpenOptions::new().write(true).open(&path) else {
            return false;
        };
        match FileLock::acquire(file, Duration::ZERO) {
            // Whoever had it stopped.
            Ok(lock) => {
                drop(Uploading { path, lock: Some(lock) });
                false
            }
            Err(error) => error.kind() == std::io::ErrorKind::WouldBlock,
        }
    }
}
