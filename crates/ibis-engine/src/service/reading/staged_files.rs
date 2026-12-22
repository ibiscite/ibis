//! File transfers are private copies. A drop target may open its copy after
//! the picker or Reader closes, so completed handoffs have a short lifetime
//! independent of the window.
use crate::{
    Cancellation, Engine, error,
    preview::{PreviewSource, PreviewTarget},
    request::ItemSelector,
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::atomic_file::{create_private, lock_within, open_private};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const PREFIX: &str = "ibis-share-";
const KEEP: Duration = Duration::from_secs(15 * 60);
const MAX_FILES: usize = 8;

pub(crate) fn stage_share(
    engine: &Engine,
    source: &PreviewSource,
    revision: &Fingerprint,
) -> Result<PathBuf, EngineError> {
    let stale = || EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::FileChanging);
    let outside = engine.outside_library();
    let authorize = || {
        if source.selected.is_some()
            && let Some(item) = &source.reference
            && (source.library_revision.as_ref() != Some(&engine.reader_generation(&item.library)?)
                || outside && !engine.outside_library())
        {
            return Err(stale());
        }
        Ok(())
    };
    authorize()?;
    let target = match &source.selected {
        Some(slot) => PreviewTarget::Item {
            item: ItemSelector::Id(source.reference.clone().ok_or_else(stale)?),
            attachment: Some(slot.clone()),
        },
        None => PreviewTarget::File(source.path.clone()),
    };
    let (resolved, resolved_revision, bytes) = engine
        .preview_snapshot(target, &Cancellation::default())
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
    stage(&root.join("preview-shares"), name, SystemTime::now(), save).map_err(|failure| {
        error(if failure.kind() == io::ErrorKind::StorageFull {
            ErrorCode::ResourceLimit
        } else {
            ErrorCode::SourceUnavailable
        })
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
    lock_within(&lock, Duration::from_millis(100))?;
    let mut count = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(PREFIX) || !entry.file_type()?.is_dir() {
            continue;
        }
        let elapsed = entry
            .metadata()?
            .modified()
            .ok()
            .and_then(|then| now.duration_since(then).ok());
        if elapsed.is_some_and(|age| age >= KEEP) {
            fs::remove_dir_all(entry.path())?;
        } else {
            count += 1;
        }
    }
    if count >= MAX_FILES {
        return Err(io::ErrorKind::StorageFull.into());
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
