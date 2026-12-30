//! Private working directories. Reserve the name before mkdir, then bind
//! the external receipt to the directory before writing any payload. Never
//! discard the locked receipt until the last file and directory are gone.
#[cfg(windows)]
mod windows;
use crate::atomic_file::FileLock;
#[cfg(unix)]
use crate::atomic_file::create_private as create_marker;
use crate::checked_file::resident;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Each caller owns a distinct prefix. Only a tree may contain subdirectories.
#[derive(Clone, Copy)]
pub struct Area {
    prefix: &'static str,
    flat: Option<fn(&OsStr) -> bool>,
    step: fn(&str),
}

impl Area {
    pub const fn tree(prefix: &'static str) -> Self {
        Self {
            prefix,
            flat: None,
            step: |_| {},
        }
    }

    pub const fn files(prefix: &'static str, accepts: fn(&OsStr) -> bool) -> Self {
        Self {
            flat: Some(accepts),
            ..Self::tree(prefix)
        }
    }

    /// Let process-exit tests interrupt the actual owner at each transition.
    pub const fn on_step(self, step: fn(&str)) -> Self {
        Self { step, ..self }
    }

    pub fn create(self, root: &Path) -> io::Result<Scratch> {
        let _root = open_folder(root, false)?;
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce).map_err(io::Error::other)?;
        let name = format!("{}{:032x}", self.prefix, u128::from_le_bytes(nonce));
        let path = root.join(&name);
        let marker = path.with_extension("owner");
        let owner = FileLock::acquire(create_marker(&marker)?, Duration::from_millis(100))?;
        let mut file = owner.file();
        file.write_all(name.as_bytes())?;
        file.sync_all()?;
        (self.step)("reserved");
        if let Err(error) = create_directory(&path) {
            let _ = fs::remove_file(marker);
            return Err(error);
        }
        (self.step)("folder");
        let mut scratch = Scratch {
            path,
            owner,
            id: None,
            area: self,
            keep: false,
        };
        let (_, id) = directory(&scratch.path)?;
        let mut file = scratch.owner.file();
        file.write_all(&id)?;
        file.sync_all()?;
        scratch.id = Some(id);
        (self.step)("marked");
        Ok(scratch)
    }

    fn owns_name(self, stem: &str) -> bool {
        stem.strip_prefix(self.prefix)
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    }

    /// A separate reader can outlive the creating process. On Windows
    /// open_folder denies delete sharing. On Unix lock the directory itself.
    pub fn pin(self, path: &Path) -> io::Result<Option<File>> {
        if !path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|s| self.owns_name(s))
        {
            return Ok(None);
        }
        let (folder, _) = directory(path)?;
        #[cfg(unix)]
        folder.try_lock_shared()?;
        let marker = regular(&path.with_extension("owner"))?;
        if !private(&marker, &marker.metadata()?) {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(Some(folder))
    }

    pub fn recover(self, root: &Path) {
        self.sweep(root, SystemTime::now(), |_, _| false);
    }

    /// Unfinished transfers go immediately. For completed ones, keep the
    /// newest copies first. A live owner is never considered for eviction.
    pub fn sweep(self, root: &Path, now: SystemTime, keep: impl Fn(Duration, usize) -> bool) {
        let Ok(_root) = open_folder(root, false) else { return };
        let Ok(entries) = fs::read_dir(root) else { return };
        let mut transfers = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(stem) = name.to_str().and_then(|s| s.strip_suffix(".owner")) else {
                continue;
            };
            if self.owns_name(stem)
                && let Ok(Some(transfer)) = self.reclaim(&entry.path(), stem)
            {
                transfers.push(transfer);
            }
        }
        transfers.sort_unstable_by_key(|(time, _)| std::cmp::Reverse(*time));
        for (index, (time, mut transfer)) in transfers.into_iter().enumerate() {
            transfer.keep = keep(now.duration_since(time).unwrap_or_default(), index);
            drop(transfer);
        }
    }

    fn reclaim(self, marker: &Path, stem: &str) -> io::Result<Option<(SystemTime, Scratch)>> {
        let file = regular(marker)?;
        if !private(&file, &file.metadata()?) {
            return Ok(None);
        }
        let owner = FileLock::acquire(file, Duration::ZERO)?;
        let mut record = Vec::new();
        owner.file().take(128).read_to_end(&mut record)?;
        let Some(id) = record.strip_prefix(stem.as_bytes()) else {
            return Ok(None);
        };
        let (id, keep) = match id {
            // Before the full identity is durable we can only remove an empty folder.
            id if id.len() <= 16 => (id.try_into().ok(), false),
            [id @ .., b'+'] if id.len() == 16 => (id.try_into().ok(), true),
            _ => return Ok(None),
        };
        let scratch = Scratch {
            path: marker.with_file_name(stem),
            owner,
            id,
            area: self,
            keep,
        };
        if keep {
            Ok(Some((scratch.owner.file().metadata()?.modified()?, scratch)))
        } else {
            Ok(None)
        }
    }
}

pub struct Scratch {
    path: PathBuf,
    owner: FileLock,
    id: Option<[u8; 16]>,
    area: Area,
    keep: bool,
}

impl Scratch {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Publish only after the payload is ready. The receipt's modification
    /// time starts the receiving app's grace period, independent of the writer.
    pub fn hand_off(mut self) -> io::Result<()> {
        let mut file = self.owner.file();
        file.write_all(b"+")?;
        file.sync_all()?;
        self.keep = true;
        Ok(())
    }

    fn clear(&self) -> io::Result<()> {
        // Never unlink an unrelated file substituted for a still-open receipt.
        let marker = regular(&self.path.with_extension("owner"))?;
        let owner = self.owner.file();
        if file_identity(&marker, &marker.metadata()?) != file_identity(owner, &owner.metadata()?) {
            return Err(ErrorKind::InvalidData.into());
        }
        let (folder, id) = match checked_directory(&self.path, true) {
            Ok(open) => open,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        if let Some(expected) = self.id {
            if expected != id {
                return Err(ErrorKind::InvalidData.into());
            }
            self.area.clear_files(&folder, &self.path, 0)?;
        }
        drop(folder);
        fs::remove_dir(&self.path)?;
        (self.area.step)("empty");
        Ok(())
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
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
pub fn private(_: &File, seen: &fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    seen.uid() == nix::unistd::geteuid().as_raw() && seen.mode() & 0o077 == 0
}

#[cfg(unix)]
pub fn create_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
}

#[cfg(windows)]
use windows::create_marker;
#[cfg(windows)]
pub use windows::{create_directory, file_identity, private};

pub fn directory(path: &Path) -> io::Result<(File, [u8; 16])> {
    checked_directory(path, false)
}

fn checked_directory(path: &Path, removing: bool) -> io::Result<(File, [u8; 16])> {
    let file = open_folder(path, removing)?;
    #[cfg(unix)]
    if removing {
        file.try_lock()?;
    }
    let seen = file.metadata()?;
    if !private(&file, &seen) {
        return Err(ErrorKind::InvalidData.into());
    }
    let ([volume, index], _) = file_identity(&file, &seen).ok_or(ErrorKind::InvalidData)?;
    Ok((file, ((u128::from(volume) << 64) | u128::from(index)).to_le_bytes()))
}

fn open_folder(path: &Path, removing: bool) -> io::Result<File> {
    #[cfg(unix)]
    let _ = removing;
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
        // Before touching any children, fail if a reader still pins this directory.
        if removing {
            options.access_mode(FILE_GENERIC_READ | DELETE);
        }
        // No delete sharing. Pin this directory while inspecting its children.
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL);
    }
    let file = options.open(path)?;
    let seen = file.metadata()?;
    if !seen.is_dir() || !resident(&seen) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(file)
}

#[cfg(unix)]
pub fn file_identity(_: &File, seen: &fs::Metadata) -> Option<([u64; 2], u64)> {
    use std::os::unix::fs::MetadataExt;
    Some(([seen.dev(), seen.ino()], seen.nlink()))
}

fn regular(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT};
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL);
    }
    let file = options.open(path)?;
    let seen = file.metadata()?;
    if !seen.is_file() || !resident(&seen) || !matches!(file_identity(&file, &seen), Some((_, 1))) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(file)
}

impl Area {
    fn check(self, name: &OsStr, folder: bool, depth: usize) -> io::Result<()> {
        if depth > 64 || self.flat.is_some_and(|accepts| folder || !accepts(name)) {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    #[cfg(windows)]
    fn clear_files(self, _pin: &File, path: &Path, depth: usize) -> io::Result<()> {
        let mut names = Vec::new();
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let seen = entry.metadata()?;
            if !resident(&seen) {
                return Err(ErrorKind::InvalidData.into());
            }
            self.check(&entry.file_name(), seen.is_dir(), depth)?;
            if !seen.is_dir() {
                regular(&entry.path())?;
            }
            names.push((entry.path(), seen.is_dir()));
        }
        for (name, folder) in names {
            if folder {
                self.clear_files(&open_folder(&name, true)?, &name, depth + 1)?;
                fs::remove_dir(name)?;
            } else {
                fs::remove_file(name)?;
            }
            (self.step)("deleting");
        }
        Ok(())
    }

    #[cfg(unix)]
    fn clear_files(self, folder: &File, _: &Path, depth: usize) -> io::Result<()> {
        use nix::{
            dir::Dir,
            fcntl::{AtFlags, OFlag, openat},
            sys::stat::{Mode, SFlag, fstatat},
            unistd::{UnlinkatFlags, unlinkat},
        };
        use std::os::unix::ffi::OsStrExt;
        let mut names = Vec::new();
        let mut dir = Dir::from_fd(folder.try_clone()?.into())?;
        let device = std::os::unix::fs::MetadataExt::dev(&folder.metadata()?);
        for entry in dir.iter() {
            let entry = entry?;
            let name = entry.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            let seen = fstatat(folder, name, AtFlags::AT_SYMLINK_NOFOLLOW)?;
            let child = match SFlag::from_bits_truncate(seen.st_mode) {
                SFlag::S_IFDIR if seen.st_dev as u64 == device => true,
                SFlag::S_IFREG if seen.st_nlink == 1 => false,
                _ => return Err(ErrorKind::InvalidData.into()),
            };
            self.check(OsStr::from_bytes(name.to_bytes()), child, depth)?;
            names.push((name.to_owned(), child));
        }
        for (name, child) in names {
            let name = name.as_c_str();
            if child {
                let flags = OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
                let sub = File::from(openat(folder, name, flags, Mode::empty())?);
                self.clear_files(&sub, Path::new(""), depth + 1)?;
                unlinkat(folder, name, UnlinkatFlags::RemoveDir)?;
            } else {
                unlinkat(folder, name, UnlinkatFlags::NoRemoveDir)?;
            }
            (self.step)("deleting");
        }
        Ok(())
    }
}
