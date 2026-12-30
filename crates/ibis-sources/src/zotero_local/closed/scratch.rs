//! SQLite reopens the database by name and creates siblings beside it.
//! Keep a locked receipt *outside* that directory from before mkdir until
//! after rmdir. An incomplete receipt can reclaim only an empty directory.
use super::platform;
use super::source::{DATABASE, JOURNAL, LOG};
use ibis_os::atomic_file::FileLock;
#[cfg(unix)]
use ibis_os::atomic_file::create_private as create_marker;
use ibis_os::checked_file::resident;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const PREFIX: &str = "ibis-zotero-";
const FILES: [&str; 4] = [DATABASE, LOG, JOURNAL, "zotero.sqlite-shm"];

/// Run even when Zotero is now live, absent or the last read is still current.
pub(crate) fn recover() {
    static START: std::sync::Once = std::sync::Once::new();
    START.call_once(|| remove_left_behind(&std::env::temp_dir()));
}

pub(super) fn remove_left_behind(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".owner")) else {
            continue;
        };
        if stem
            .strip_prefix(PREFIX)
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            let _ = reclaim(&entry.path(), stem);
        }
    }
}

fn reclaim(marker: &Path, stem: &str) -> io::Result<()> {
    let Some(file) = platform::open_regular(marker).map_err(|_| ErrorKind::InvalidData)? else {
        return Ok(());
    };
    let seen = file.metadata()?;
    if !private(&file, &seen) || !matches!(platform::file_identity(&file, &seen), Some((_, 1))) {
        return Ok(());
    }
    let owner = FileLock::acquire(file, Duration::ZERO)?;
    let mut record = Vec::new();
    owner.file().take(128).read_to_end(&mut record)?;
    let Some(id) = record.strip_prefix(stem.as_bytes()) else {
        return Ok(());
    };
    if id.len() <= 16 {
        drop(Scratch {
            path: marker.with_file_name(stem),
            owner,
            id: id.try_into().ok(),
        });
    }
    Ok(())
}

pub(super) struct Scratch {
    path: PathBuf,
    owner: FileLock,
    id: Option<[u8; 16]>,
}

impl Scratch {
    pub(super) fn new(root: &Path) -> io::Result<Self> {
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(io::Error::other)?;
        let name = format!("{PREFIX}{:032x}", u128::from_le_bytes(nonce));
        let path = root.join(&name);
        let marker = path.with_extension("owner");
        let owner = FileLock::acquire(create_marker(&marker)?, Duration::from_millis(100))?;
        let mut file = owner.file();
        file.write_all(name.as_bytes())?;
        file.sync_all()?;
        #[cfg(test)]
        stop("reserved");
        if let Err(error) = create_directory(&path) {
            let _ = fs::remove_file(marker);
            return Err(error);
        }
        #[cfg(test)]
        stop("folder");
        let mut scratch = Self { path, owner, id: None };
        let (_, id) = directory(&scratch.path)?;
        let mut file = scratch.owner.file();
        file.write_all(&id)?;
        file.sync_all()?;
        scratch.id = Some(id);
        #[cfg(test)]
        stop("marked");
        Ok(scratch)
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    fn clear(&self) -> io::Result<()> {
        let (folder, id) = match directory(&self.path) {
            Ok(open) => open,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if let Some(expected) = self.id {
            if expected != id {
                return Err(ErrorKind::InvalidData.into());
            }
            // Check the entire set before removing any entry. Never recurse.
            for name in checked_files(&folder, &self.path)? {
                #[cfg(unix)]
                nix::unistd::unlinkat(&folder, name, nix::unistd::UnlinkatFlags::NoRemoveDir)?;
                #[cfg(windows)]
                fs::remove_file(self.path.join(name))?;
                #[cfg(test)]
                stop("deleting");
            }
        }
        drop(folder);
        fs::remove_dir(&self.path)?;
        #[cfg(test)]
        stop("empty");
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Never give TempDir a second, unordered attempt. If even one byte
        // cannot be removed, the next reader must still find the receipt.
        let marker = self.path.with_extension("owner");
        #[cfg(windows)]
        let waits = [0, 10, 40, 100];
        #[cfg(not(windows))]
        let waits = [0];
        for ms in waits {
            if ms != 0 {
                std::thread::sleep(Duration::from_millis(ms));
            }
            match self.clear().and_then(|()| fs::remove_file(&marker)) {
                Ok(()) => return,
                Err(e) if e.kind() == ErrorKind::InvalidData => return,
                Err(_) => {}
            }
        }
    }
}

#[cfg(unix)]
pub(super) fn private(_: &File, seen: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    seen.uid() == nix::unistd::geteuid().as_raw() && seen.mode() & 0o077 == 0
}

#[cfg(unix)]
pub(super) fn create_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(windows)]
pub(super) use platform::windows::{create_directory, create_marker, private};

pub(super) fn directory(path: &Path) -> io::Result<(File, [u8; 16])> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_DIRECTORY | nix::libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        // No delete sharing. Pin this directory while inspecting its children.
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL);
    }
    let file = options.open(path)?;
    let seen = file.metadata()?;
    if !seen.is_dir() || !resident(&seen) || !private(&file, &seen) {
        return Err(ErrorKind::InvalidData.into());
    }
    let ([volume, index], _) = platform::file_identity(&file, &seen).ok_or(ErrorKind::InvalidData)?;
    Ok((file, ((u128::from(volume) << 64) | u128::from(index)).to_le_bytes()))
}

#[cfg(unix)]
fn checked_files(folder: &File, _: &Path) -> io::Result<Vec<&'static str>> {
    use nix::{
        dir::Dir,
        fcntl::AtFlags,
        sys::stat::{SFlag, fstatat},
    };
    let mut names = Vec::new();
    let mut dir = Dir::from_fd(folder.try_clone()?.into())?;
    for entry in dir.iter() {
        let entry = entry?;
        let bytes = entry.file_name().to_bytes();
        if matches!(bytes, b"." | b"..") {
            continue;
        }
        let name = FILES
            .into_iter()
            .find(|name| name.as_bytes() == bytes)
            .ok_or(ErrorKind::InvalidData)?;
        let seen = fstatat(folder, name, AtFlags::AT_SYMLINK_NOFOLLOW)?;
        if seen.st_nlink != 1 || SFlag::from_bits_truncate(seen.st_mode) != SFlag::S_IFREG {
            return Err(ErrorKind::InvalidData.into());
        }
        names.push(name);
    }
    Ok(names)
}

#[cfg(windows)]
fn checked_files(_: &File, path: &Path) -> io::Result<Vec<&'static str>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = FILES
            .into_iter()
            .find(|name| entry.file_name() == *name)
            .ok_or(ErrorKind::InvalidData)?;
        let file = platform::open_regular(&entry.path())
            .ok()
            .flatten()
            .ok_or(ErrorKind::PermissionDenied)?;
        if !matches!(platform::file_identity(&file, &file.metadata()?), Some((_, 1))) {
            return Err(ErrorKind::InvalidData.into());
        }
        names.push(name);
    }
    Ok(names)
}

#[cfg(test)]
pub(super) fn stop(stage: &str) {
    if std::env::var("IBIS_TEST_ZOTERO_STOP").as_deref() == Ok(stage) {
        std::process::exit(77);
    }
}
