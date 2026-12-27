//! File transfers are private copies. A drop target may open its copy after
//! the picker or Reader closes, so completed handoffs have a short lifetime
//! independent of the window.
use crate::{
    Cancellation, Engine, error,
    preview::{PreviewSource, PreviewTarget},
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::atomic_file::{FileLock, create_private, open_private};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const PREFIX: &str = "ibis-share-";
const KEEP: Duration = Duration::from_secs(15 * 60);
const GRACE: Duration = Duration::from_secs(2 * 60);
const TARGET_FILES: usize = 8;

pub(crate) fn stage_share(
    engine: &Engine,
    source: &PreviewSource,
    revision: &Fingerprint,
) -> Result<PathBuf, EngineError> {
    let stale = super::preview::pdf_changed;
    // Asked again after the copy, because a grant can end meanwhile.
    let authorize = || engine.current_source(source).map(drop);
    authorize()?;
    let (resolved, resolved_revision, bytes) = engine
        .preview_snapshot(PreviewTarget::File(source.path.clone()), &Cancellation::default())
        .map_err(|_| stale())?;
    if source.stamp != resolved.stamp || *revision != resolved_revision {
        return Err(stale());
    }
    let name = source.path.file_name().ok_or_else(stale)?;
    let (stage, path) = stage_in_cache(name, |file| file.write_all(&bytes))?;
    authorize()?;
    let _ = stage.keep();
    Ok(path)
}

pub(crate) fn stage_export(
    name: &str,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<PathBuf, EngineError> {
    let (stage, path) = stage_in_cache(name.as_ref(), save)?;
    let _ = stage.keep();
    Ok(path)
}

fn stage_in_cache(
    name: &std::ffi::OsStr,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(tempfile::TempDir, PathBuf), EngineError> {
    let root = crate::identity::cache_dir().ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
    stage(&root.join("preview-shares"), name, SystemTime::now(), save).map_err(|failure| match failure.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::DestinationUnwritable)
        }
        _ => error(ErrorCode::SourceUnavailable),
    })
}

fn stage(
    root: &Path,
    name: &std::ffi::OsStr,
    now: SystemTime,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<(tempfile::TempDir, PathBuf)> {
    ibis_os::paths::private_folder(root)?;
    let lock = open_private(&root.join("shares.lock"))?;
    let _lock = FileLock::acquire(lock, Duration::from_millis(100))?;
    let mut copies = Vec::new();
    for entry in fs::read_dir(root)?.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) {
            continue;
        }
        if let Ok(metadata) = entry.metadata()
            && metadata.is_dir()
            && let Ok(modified) = metadata.modified()
        {
            copies.push((modified, entry.path()));
        }
    }
    copies.sort_unstable_by_key(|&(modified, _)| modified);
    let mut count = copies.len() + 1; // Include the incoming copy.
    for (modified, path) in copies {
        let age = now.duration_since(modified).unwrap_or_default();
        if age < GRACE || (age < KEEP && count <= TARGET_FILES) {
            break;
        }
        // Windows may still have a copy open. Try it again on the next share.
        if fs::remove_dir_all(path).is_ok() {
            count -= 1;
        }
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix(PREFIX);
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let directory = builder.tempdir_in(root)?;
    let path = directory.path().join(name);
    save(&mut create_private(&path)?)?;
    Ok((directory, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_twentieth_share_in_a_minute_keeps_the_first_copy_available() {
        let root = tempfile::tempdir().unwrap();
        let share = |now| {
            let (dir, path) = stage(root.path(), "Selection.txt".as_ref(), now, |file| {
                file.write_all(b"An invented passage")
            })
            .unwrap();
            let _ = dir.keep();
            path
        };
        let copies: Vec<_> = (0..20).map(|_| share(SystemTime::now())).collect();
        assert_eq!(fs::read(&copies[0]).unwrap(), b"An invented passage");
        assert!(copies[19].exists());

        let latest = share(SystemTime::now() + Duration::from_secs(121));
        assert!(latest.exists());
        assert_eq!(copies.iter().filter(|path| path.exists()).count(), 7);
    }

    #[test]
    fn a_delayed_reader_gets_the_staged_copy_and_abandoned_transfers_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("source.pdf");
        let transfers = root.path().join("shares");
        let bytes = b"%PDF-invented original";
        fs::write(&original, bytes).unwrap();
        let once = |now| {
            stage(&transfers, original.file_name().unwrap(), now, |file| {
                file.write_all(bytes)
            })
            .unwrap()
        };
        let partial = stage(&transfers, original.file_name().unwrap(), SystemTime::now(), |file| {
            file.write_all(b"%PDF-")?;
            Err(io::ErrorKind::Interrupted.into())
        });
        assert_eq!(partial.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read_dir(&transfers).unwrap().count(), 1);
        let (cancelled, path) = once(SystemTime::now());
        drop(cancelled);
        assert!(!path.exists());

        let (shared, copy) = once(SystemTime::now());
        let _ = shared.keep();
        fs::write(&original, b"%PDF-invented replacement").unwrap();
        assert_eq!(fs::read(&copy).unwrap(), bytes);
        assert_eq!(fs::read(&original).unwrap(), b"%PDF-invented replacement");
        let _ = once(SystemTime::now() + KEEP);
        assert!(!copy.exists());
    }
}
