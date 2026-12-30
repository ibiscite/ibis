//! File transfers are private copies. A drop target may open its copy after
//! the picker or Reader closes, so completed handoffs have a short lifetime
//! independent of the window.
use crate::{
    Cancellation, Engine, error,
    preview::{PreviewSource, PreviewTarget},
};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, Fingerprint};
use ibis_os::atomic_file::create_private;
use ibis_os::scratch::{Area, Scratch};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const SHARES: Area = Area::files("ibis-share-", |_| true);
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
    stage.hand_off().map_err(|_| error(ErrorCode::SourceUnavailable))?;
    Ok(path)
}

pub(crate) fn stage_export(
    name: &str,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<PathBuf, EngineError> {
    let (stage, path) = stage_in_cache(name.as_ref(), save)?;
    stage.hand_off().map_err(|_| error(ErrorCode::SourceUnavailable))?;
    Ok(path)
}

fn stage_in_cache(
    name: &std::ffi::OsStr,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> Result<(Scratch, PathBuf), EngineError> {
    let root = crate::identity::cache_dir().ok_or_else(|| error(ErrorCode::SourceUnavailable))?;
    stage(&root.join("preview-shares"), name, SystemTime::now(), save).map_err(|failure| match failure.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            EngineError::because(ErrorCode::SourceUnavailable, ErrorReason::DestinationUnwritable)
        }
        _ => error(ErrorCode::SourceUnavailable),
    })
}

pub(crate) fn recover_shares() {
    if let Some(root) = crate::identity::cache_dir() {
        sweep(&root.join("preview-shares"), SystemTime::now(), 0);
    }
}

fn sweep(root: &Path, now: SystemTime, incoming: usize) {
    SHARES.sweep(root, now, |age, index| {
        age < GRACE || (age < KEEP && index + incoming < TARGET_FILES)
    });
}

fn stage(
    root: &Path,
    name: &std::ffi::OsStr,
    now: SystemTime,
    save: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<(Scratch, PathBuf)> {
    if Path::new(name).file_name() != Some(name) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    ibis_os::paths::private_folder(root)?;
    sweep(root, now, 1);
    let directory = SHARES.create(root)?;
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
            dir.hand_off().unwrap();
            path
        };
        let copies: Vec<_> = (0..20).map(|_| share(SystemTime::now())).collect();
        assert_eq!(fs::read(&copies[0]).unwrap(), b"An invented passage");
        assert!(copies[19].exists());

        let latest = share(SystemTime::now() + Duration::from_secs(121));
        assert!(latest.exists());
        assert_eq!(copies.iter().filter(|path| path.exists()).count(), 7);
        sweep(root.path(), SystemTime::now() + KEEP, 0);
        assert!(!latest.exists());
        assert!(fs::read_dir(root.path()).unwrap().next().is_none());
    }
}
