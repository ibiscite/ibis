//! Native boundaries used only by the closed reader. No source lock is acquired.
use super::{ClosedError, Control, FileLease};
use ibis_os::checked_file::resident;
use std::fs::{File, Metadata};
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(all(test, unix))]
use std::process::{Command, Stdio};

/// Refuse every running Zotero, even one using a different profile.
pub(super) fn closed(control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    #[cfg(unix)]
    if std::env::var_os("FLATPAK_ID").is_some() || Path::new("/.flatpak-info").try_exists().unwrap_or(true) {
        return Err(ClosedError::ProcessCheck);
    }
    rescan(|| closed_now(control))
}

/// A process may exit between the listing and its own lookup, so an incomplete
/// scan is taken again. Only a whole one establishes absence.
fn rescan(scan: impl Fn() -> Result<(), ClosedError>) -> Result<(), ClosedError> {
    for _ in 0..9 {
        match scan() {
            Err(ClosedError::ProcessCheck) => {}
            result => return result,
        }
    }
    scan()
}

fn closed_now(control: &Control) -> Result<(), ClosedError> {
    #[cfg(target_os = "linux")]
    {
        use nix::sys::statfs::{PROC_SUPER_MAGIC, statfs};
        if !statfs("/proc").is_ok_and(|fs| fs.filesystem_type() == PROC_SUPER_MAGIC) {
            return Err(ClosedError::ProcessCheck);
        }
        let entries = std::fs::read_dir("/proc").map_err(|_| ClosedError::ProcessCheck)?;
        let pids = entries.filter_map(|entry| match entry {
            Err(_) => Some(Err(ClosedError::ProcessCheck)),
            Ok(entry) => {
                let name = entry.file_name();
                let bytes = name.as_encoded_bytes();
                bytes.iter().all(u8::is_ascii_digit).then(|| {
                    name.to_str()
                        .and_then(|s| s.parse().ok())
                        .ok_or(ClosedError::ProcessCheck)
                })
            }
        });
        process_list(control, pids, |pid| {
            let mut name = Vec::with_capacity(32);
            File::open(format!("/proc/{pid}/comm"))
                .and_then(|file| file.take(65).read_to_end(&mut name))
                .map_err(|_| ClosedError::ProcessCheck)?;
            if name.len() > 64 || name.pop() != Some(b'\n') {
                return Err(ClosedError::ProcessCheck);
            }
            Ok(name)
        })
    }
    #[cfg(target_os = "macos")]
    {
        macos::closed(control)
    }
    #[cfg(windows)]
    {
        windows::closed(control)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(ClosedError::ProcessCheck)
}

#[cfg(unix)]
const MAX_PROCESSES: usize = 131_072;

/// Require both init and this process. A partial view, an unreadable entry
/// or a failed iteration cannot establish absence.
#[cfg(unix)]
fn process_list(
    control: &Control,
    pids: impl IntoIterator<Item = Result<u32, ClosedError>>,
    name: impl Fn(u32) -> Result<Vec<u8>, ClosedError>,
) -> Result<(), ClosedError> {
    let (mut init, mut own, mut complete) = (false, false, true);
    for (index, pid) in pids.into_iter().enumerate() {
        control.check()?;
        let pid = pid?;
        if index >= MAX_PROCESSES || pid == 0 {
            return Err(ClosedError::ProcessCheck);
        }
        // A process can exit between enumeration and reading its name.
        // Keep looking for positive evidence, but never infer absence from a gap.
        let name = match name(pid) {
            Err(ClosedError::ProcessCheck) => {
                complete = false;
                continue;
            }
            other => other?,
        };
        let name = name.trim_ascii();
        if name.is_empty() || name.contains(&0) {
            complete = false;
            continue;
        }
        if name.eq_ignore_ascii_case(b"zotero") || name.eq_ignore_ascii_case(b"zotero-bin") {
            return Err(ClosedError::Running);
        }
        init |= pid == 1;
        own |= pid == std::process::id();
    }
    control.check()?;
    if complete && init && own {
        Ok(())
    } else {
        Err(ClosedError::ProcessCheck)
    }
}

pub(super) fn directory(path: &Path, control: &Control) -> Result<PathBuf, ClosedError> {
    control.check()?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        super::mounts::resolved(path, control)
    }
    #[cfg(windows)]
    {
        windows::local(path, control).map_err(|e| e.context(ClosedError::UnsafeSource))?;
        Ok(path.to_owned())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        Err(ClosedError::UnsafeSource)
    }
}

pub(super) fn open_source(path: &Path) -> Result<File, ClosedError> {
    let file = open_regular(path)?.ok_or(ClosedError::Unreadable)?;
    passive(&file)?;
    Ok(file)
}

/// Open each component through a no-follow handle. Directory handles stay
/// pinned until the file is opened; Windows also denies ancestor replacement.
pub(super) fn local_file(path: &Path, control: &Control) -> Result<Option<File>, ClosedError> {
    use std::path::Component;
    control.check()?;
    if !path.is_absolute() {
        return Err(ClosedError::UnsafeSource);
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    super::mounts::local(path, control)?;
    #[cfg(unix)]
    {
        use nix::fcntl::{OFlag, open, openat};
        use nix::sys::stat::Mode;
        let flags = OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC;
        let mut dir = File::from(
            open(Path::new("/"), flags | OFlag::O_DIRECTORY, Mode::empty()).map_err(|_| ClosedError::UnsafeSource)?,
        );
        let mut parts = path
            .components()
            .filter_map(|part| match part {
                Component::Normal(name) => Some(name),
                Component::ParentDir => Some(std::ffi::OsStr::new("..")),
                _ => None,
            })
            .peekable();
        while let Some(name) = parts.next() {
            control.check()?;
            let directory = parts.peek().is_some();
            let file = match openat(
                &dir,
                name,
                flags | if directory { OFlag::O_DIRECTORY } else { OFlag::empty() },
                Mode::empty(),
            ) {
                Ok(file) => File::from(file),
                Err(nix::errno::Errno::ENOENT) => return Ok(None),
                Err(_) => return Err(ClosedError::UnsafeSource),
            };
            if !directory {
                return regular(file).map(Some);
            }
            if !resident(&file.metadata().map_err(|_| ClosedError::Unreadable)?) {
                return Err(ClosedError::UnsafeSource);
            }
            dir = file;
        }
        Err(ClosedError::UnsafeSource)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(ClosedError::UnsafeSource);
        };
        // Classify the drive before probing it, then pin each ancestor before
        // opening the next one. Reparse points and placeholders fail closed.
        let mut current = PathBuf::new();
        let mut directories = Vec::new();
        windows::checked_path(path)?;
        for component in folder.components() {
            current.push(component);
            if matches!(component, Component::Prefix(_)) {
                continue;
            }
            control.check()?;
            if matches!(component, Component::RootDir) {
                windows::local(&current, control)?;
            } else if windows::preflight(&current)?.is_none() {
                return Ok(None);
            }
            let directory = match std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
                .open(&current)
            {
                Ok(directory) => directory,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(_) => return Err(ClosedError::Unreadable),
            };
            let metadata = directory.metadata().map_err(|_| ClosedError::Unreadable)?;
            if !metadata.is_dir() || !resident(&metadata) {
                return Err(ClosedError::UnsafeSource);
            }
            directories.push(directory);
        }
        open_regular(&current.join(name))
    }
    #[cfg(not(any(unix, windows)))]
    Err(ClosedError::UnsafeSource)
}

/// A regular, resident local file opened without following a final link, or
/// `None` when nothing is there.
pub(super) fn open_regular(path: &Path) -> Result<Option<File>, ClosedError> {
    #[cfg(target_os = "macos")]
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if !resident(&metadata) => return Err(ClosedError::CloudOnly),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ClosedError::Unreadable),
    }
    #[cfg(unix)]
    let file = {
        use nix::fcntl::{OFlag, open};
        use nix::sys::stat::Mode;
        match open(
            path,
            OFlag::O_RDONLY | OFlag::O_NOFOLLOW | OFlag::O_NONBLOCK | OFlag::O_CLOEXEC,
            Mode::empty(),
        ) {
            Ok(file) => File::from(file),
            Err(nix::errno::Errno::ENOENT) => return Ok(None),
            Err(_) => return Err(ClosedError::Unreadable),
        }
    };
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        if windows::preflight(path)?.is_none() {
            return Ok(None);
        }
        // Leave a placeholder remote if it replaced the file after the probe.
        match std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ClosedError::Unreadable),
        }
    };
    #[cfg(not(any(unix, windows)))]
    return Err(ClosedError::UnsafeSource);
    regular(file).map(Some)
}

fn regular(file: File) -> Result<File, ClosedError> {
    let m = file.metadata().map_err(|_| ClosedError::Unreadable)?;
    if !m.is_file() || m.file_type().is_symlink() {
        return Err(ClosedError::UnsafeSource);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        windows::require_resident(m.file_attributes())?;
    }
    #[cfg(not(windows))]
    if !resident(&m) {
        return Err(ClosedError::CloudOnly);
    }
    Ok(file)
}

/// Identity and link count from an opened file, without resolving its path again.
pub(super) fn file_identity(file: &File, metadata: &Metadata) -> Option<([u64; 2], u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = file;
        Some(([metadata.dev(), metadata.ino()], metadata.nlink()))
    }
    #[cfg(windows)]
    {
        let _ = metadata;
        windows::file_identity(file)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (file, metadata);
        None
    }
}

/// Query existing SQLite byte-range locks; F_GETLK never obtains a lock.
pub(super) fn passive(file: &File) -> Result<(), ClosedError> {
    #[cfg(unix)]
    {
        use nix::fcntl::{FcntlArg, fcntl};
        let mut lock = nix::libc::flock {
            l_start: 0,
            l_len: 0,
            l_pid: 0,
            l_type: nix::libc::F_WRLCK as _,
            l_whence: nix::libc::SEEK_SET as _,
        };
        fcntl(file, FcntlArg::F_GETLK(&mut lock)).map_err(|_| ClosedError::ProcessCheck)?;
        if lock.l_type != nix::libc::F_UNLCK as nix::libc::c_short {
            return Err(ClosedError::Running);
        }
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

pub(super) fn same(a: &Metadata, b: &Metadata) -> bool {
    if !a.is_file() || !b.is_file() || !resident(a) || !resident(b) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if a.dev() != b.dev() || a.ino() != b.ino() {
            return false;
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if a.creation_time() != b.creation_time() || a.file_attributes() != b.file_attributes() {
            return false;
        }
    }
    a.len() == b.len() && a.modified().ok().is_some() && a.modified().ok() == b.modified().ok()
}

pub(super) fn create_private(path: &Path, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        use std::os::unix::fs::MetadataExt;
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .map_err(|_| ClosedError::PrivateStorage)?;
        let created = std::fs::symlink_metadata(path).map_err(|_| ClosedError::PrivateStorage)?;
        #[cfg(target_os = "macos")]
        let result = control
            .check()
            .and_then(|()| macos::check_acl(path, &created, true))
            .and_then(|()| secure(path, control));
        #[cfg(not(target_os = "macos"))]
        let result = secure(path, control);
        if result.is_err()
            && std::fs::symlink_metadata(path).is_ok_and(|current| {
                current.is_dir() && current.dev() == created.dev() && current.ino() == created.ino()
            })
        {
            // Nothing has been written yet. Never recurse or repair an existing
            // root; a cancelled fresh hardening must leave a retry possible.
            let _ = std::fs::remove_dir(path);
        }
        result?;
    }
    #[cfg(windows)]
    {
        // Per-user cache security is inherited; no reader-specific ACL policy.
        directory(path.parent().ok_or(ClosedError::PrivateStorage)?, control)
            .map_err(|e| e.context(ClosedError::PrivateStorage))?;
        std::fs::create_dir(path).map_err(|_| ClosedError::PrivateStorage)?;
        secure(path, control)?;
    }
    #[cfg(not(any(unix, windows)))]
    return Err(ClosedError::PrivateStorage);
    Ok(())
}

/// Acquire the reusable lock, retaining the same file and lease through validation.
pub(super) fn private_lock(path: &Path, control: &Control) -> Result<FileLease, ClosedError> {
    control.check()?;
    let failure = if cfg!(windows) {
        ClosedError::LockPermissions
    } else {
        ClosedError::PrivateStorage
    };
    #[cfg(not(windows))]
    let file = ibis_os::atomic_file::open_private(path).map_err(|_| failure)?;
    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        match ibis_os::atomic_file::create_private(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(path)
                .map_err(|_| failure)?,
            Err(_) => return Err(failure),
        }
    };
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && resident(&m) && super::unlinked_file_identity(&file, &m).is_some())
    {
        return Err(failure);
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|_| failure)?;
    if !metadata.is_file() || metadata.file_type().is_symlink() || !resident(&metadata) {
        return Err(failure);
    }
    FileLease::acquire(file).map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => ClosedError::StorageInUse,
        _ if cfg!(windows) => failure,
        _ => ClosedError::StorageInUse,
    })
}

// Darwin libproc and extended ACLs. Keep the directory pinned while
// clearing a newly inherited ACL or validating an existing private root.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod macos {
    use super::*;
    use nix::libc::{self, c_int, c_void};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::MetadataExt;

    pub(super) fn closed(control: &Control) -> Result<(), ClosedError> {
        let mut pids = vec![0i32; MAX_PROCESSES + 1];
        // SAFETY: libproc receives the exact writable size in bytes, and returns a PID count.
        let count = unsafe {
            libc::proc_listallpids(
                pids.as_mut_ptr().cast(),
                std::mem::size_of_val(pids.as_slice()) as c_int,
            )
        };
        control.check()?;
        if count <= 0 || count as usize >= pids.len() {
            return Err(ClosedError::ProcessCheck);
        }
        // PID zero is kernel_task, not a user process.
        let pids = pids
            .into_iter()
            .take(count as usize)
            .filter(|pid| *pid != 0)
            .map(|pid| u32::try_from(pid).map_err(|_| ClosedError::ProcessCheck));
        process_list(control, pids, |pid| {
            // Unlike proc_name, the short form also names other users' processes;
            // argument 1 includes one that has exited but isn't collected yet.
            // SAFETY: proc_bsdshortinfo is plain old data; all zeroes is a valid value.
            let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of_val(&info) as c_int;
            // SAFETY: the PID came from libproc and info is writable for the stated size.
            let read = unsafe {
                libc::proc_pidinfo(
                    pid as c_int,
                    libc::PROC_PIDT_SHORTBSDINFO,
                    1,
                    (&raw mut info).cast(),
                    size,
                )
            };
            if read != size {
                return Err(ClosedError::ProcessCheck);
            }
            Ok(info
                .pbsi_comm
                .iter()
                .map(|byte| *byte as u8)
                .take_while(|byte| *byte != 0)
                .collect())
        })
    }

    unsafe extern "C" {
        fn filesec_init() -> *mut c_void;
        fn filesec_set_property(sec: *mut c_void, property: c_int, value: *const c_void) -> c_int;
        fn filesec_free(sec: *mut c_void);
        fn fchmodx_np(fd: c_int, sec: *mut c_void) -> c_int;
        fn acl_get_fd(fd: c_int) -> *mut c_void;
        fn acl_free(acl: *mut c_void) -> c_int;
    }

    pub(super) fn check_acl(path: &Path, expected: &Metadata, fresh: bool) -> Result<(), ClosedError> {
        use nix::fcntl::{OFlag, open};
        use nix::sys::stat::Mode;
        let flags = OFlag::O_DIRECTORY | OFlag::O_NOFOLLOW | OFlag::O_CLOEXEC;
        let dir = open(path, flags, Mode::empty())
            .map(File::from)
            .map_err(|_| ClosedError::PrivateStorage)?;
        let current = dir.metadata().map_err(|_| ClosedError::PrivateStorage)?;
        if (expected.dev(), expected.ino()) != (current.dev(), current.ino()) {
            return Err(ClosedError::PrivateStorage);
        }
        let fd = dir.as_raw_fd();
        if fresh {
            // sys/fcntl.h FILESEC_ACL and _FILESEC_REMOVE_ACL.
            const FILESEC_ACL: c_int = 5;
            const REMOVE_ACL: *const c_void = std::ptr::without_provenance(1);
            // SAFETY: the filesec is owned until freed, and the descriptor
            // stays live throughout. The sentinel is interpreted by Darwin.
            unsafe {
                let sec = filesec_init();
                if sec.is_null() {
                    return Err(ClosedError::PrivateStorage);
                }
                let ok = filesec_set_property(sec, FILESEC_ACL, REMOVE_ACL) == 0 && fchmodx_np(fd, sec) == 0;
                filesec_free(sec);
                if !ok {
                    return Err(ClosedError::PrivateStorage);
                }
            }
        }
        // SAFETY: the descriptor remains open. A returned ACL is owned and
        // freed once. ENOENT on a pinned fd means no extended ACL property.
        unsafe {
            let acl = acl_get_fd(fd);
            if acl.is_null() {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT) {
                    return Ok(());
                }
            } else {
                acl_free(acl);
            }
        }
        Err(ClosedError::PrivateStorage)
    }
}

pub(super) fn secure(path: &Path, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = std::fs::symlink_metadata(path).map_err(|_| ClosedError::PrivateStorage)?;
        if !m.is_dir()
            || m.file_type().is_symlink()
            || m.uid() != nix::unistd::geteuid().as_raw()
            || m.mode() & 0o777 != 0o700
        {
            return Err(ClosedError::PrivateStorage);
        }
        #[cfg(target_os = "macos")]
        macos::check_acl(path, &m, false)?;
    }
    #[cfg(windows)]
    {
        directory(path, control).map_err(|e| e.context(ClosedError::PrivateStorage))?;
        if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && resident(&m)) {
            return Err(ClosedError::PrivateStorage);
        }
    }
    Ok(())
}

pub(super) fn exclude_backups(path: &Path, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    // Standard cachedir signature: recognized by Unix backup tools. macOS also
    // gets Time Machine's native exclusion; Windows uses the per-user app cache.
    use std::io::Write;
    const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55\n# Disposable Ibis Zotero copies.\n";
    let tag = path.join("CACHEDIR.TAG");
    match std::fs::symlink_metadata(&tag) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut file = ibis_os::atomic_file::create_private(&tag).map_err(|_| ClosedError::PrivateStorage)?;
            file.write_all(TAG)
                .and_then(|_| file.sync_all())
                .map_err(|_| ClosedError::PrivateStorage)?;
        }
        Ok(_) => {
            // Never overwrite or follow a pre-existing tag, including a link
            // inserted before inherited ACLs were removed from a new directory.
            let file = open_source(&tag).map_err(|_| ClosedError::PrivateStorage)?;
            let mut bytes = Vec::new();
            file.take(TAG.len() as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| ClosedError::PrivateStorage)?;
            if bytes != TAG {
                return Err(ClosedError::PrivateStorage);
            }
        }
        Err(_) => return Err(ClosedError::PrivateStorage),
    }
    #[cfg(target_os = "macos")]
    xattr::set(
        path,
        "com.apple.metadata:com_apple_backup_excludeItem",
        b"com.apple.backupd",
    )
    .map_err(|_| ClosedError::PrivateStorage)?;
    Ok(())
}

pub(super) fn space(path: &Path, needed: u64, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    #[cfg(unix)]
    {
        let fs = nix::sys::statvfs::statvfs(path).map_err(|_| ClosedError::NoSpace)?;
        // These counts are u64 on Linux but narrower on macOS.
        #[allow(clippy::useless_conversion)]
        let available = u64::from(fs.blocks_available()).saturating_mul(u64::from(fs.fragment_size()));
        if available < needed {
            return Err(ClosedError::NoSpace);
        }
    }
    #[cfg(windows)]
    {
        windows::space(path, needed, control).map_err(|e| e.context(ClosedError::NoSpace))?;
    }
    Ok(())
}

/// The drive-letter offset in a plain or verbatim absolute Windows disk path.
/// Raw UTF-16 keeps this locality gate testable on every host, without letting
/// host-specific Path parsing accept UNC, device or ambiguous components.
#[cfg(any(windows, test))]
fn windows_drive_path(path: &[u16]) -> Option<usize> {
    let disk = if path.starts_with(&[92, 92, 63, 92]) { 4 } else { 0 };
    let plain = path.get(disk..)?;
    if !matches!(plain.first(), Some(65..=90 | 97..=122))
        || plain.get(1) != Some(&58)
        || !matches!(plain.get(2), Some(47 | 92))
        || (disk != 0 && plain.contains(&47))
    {
        return None;
    }
    for part in plain[3..].split(|c| matches!(*c, 47 | 92)).filter(|p| !p.is_empty()) {
        if part == [46]
            || part == [46, 46]
            || part.iter().any(|c| *c == 58 || *c < 32 || (127..=159).contains(c))
            || matches!(part.last(), Some(46 | 32))
        {
            return None;
        }
    }
    Some(disk)
}

#[cfg(test)]
mod path_tests {
    use super::windows_drive_path;

    #[test]
    fn document_windows_disk_paths_accept_plain_verbatim_and_short_names() {
        for (path, disk) in [
            (r"C:\Users\Example\draft.md", 0),
            (r"C:/Users/Example/draft.md", 0),
            (r"\\?\C:\Users\Example\draft.md", 4),
            (r"C:\Users\EXAMPL~1\draft.md", 0),
            (r"\\?\C:\Users\EXAMPL~1\draft.md", 4),
            (r"\\?\C:\", 4),
        ] {
            assert_eq!(windows_drive_path(&path.encode_utf16().collect::<Vec<_>>()), Some(disk));
        }
    }

    #[test]
    fn document_windows_unc_device_and_ambiguous_paths_are_refused() {
        for path in [
            r"\\server\share\draft.md",
            r"\\?\UNC\server\share\draft.md",
            r"\\.\C:\draft.md",
            r"\\?\Volume{invented}\draft.md",
            r"\??\C:\draft.md",
            r"C:relative.md",
            r"\draft.md",
            r"\\?\C:/draft.md",
            r"C:\a\..\draft.md",
            r"\\?\C:\a\..\draft.md",
            r"C:\a\.\draft.md",
            r"\\?\C:\a\.\draft.md",
            r"C:\draft.md:stream",
            r"\\?\C:\draft.md:stream",
            r"C:\a.\draft.md",
            r"C:\a \draft.md",
            "C:\\a\u{1f}\\draft.md",
            "C:\\draft\0.md",
        ] {
            assert_eq!(windows_drive_path(&path.encode_utf16().collect::<Vec<_>>()), None);
        }
    }
}

// SAFETY: Win32 owns the handles and buffers in this boundary. Unsafe calls are
// confined here, with checked lengths, explicit ownership and fixed errors.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(super) mod windows;

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::zotero_local::closed::tests::control;
    use std::sync::Arc;

    #[test]
    fn incomplete_or_malformed_process_lists_are_not_closed() {
        let me = Ok(std::process::id());
        let init = Ok(1);
        let refused = Err(ClosedError::ProcessCheck);
        let scan = |pids: &[Result<u32, ClosedError>], name: &[u8]| {
            process_list(&control(), pids.iter().copied(), |_| Ok(name.to_vec()))
        };
        for pids in [
            &[][..],
            &[me],
            &[init],
            &[me, init, Err(ClosedError::ProcessCheck)],
            &[me, init, Ok(0)],
        ] {
            assert_eq!(scan(pids, b"ibis"), refused);
        }
        for name in [b"".as_slice(), b" ", b"bad\0name"] {
            assert_eq!(scan(&[me, init], name), refused);
        }
        assert_eq!(
            process_list(&control(), [me, init], |_| Err(ClosedError::ProcessCheck)),
            refused
        );
        for name in [b"Zotero".as_slice(), b"zotero-BIN"] {
            assert_eq!(scan(&[me, init], name), Err(ClosedError::Running));
        }
        assert_eq!(scan(&[me, init], b"zotero-mcp"), Ok(()));
    }

    #[test]
    fn a_disappearing_process_cannot_mask_a_running_zotero() {
        let scan = |last: &[u8]| {
            process_list(
                &control(),
                [Ok(1), Ok(std::process::id()), Ok(42), Ok(43)],
                |pid| match pid {
                    42 => Err(ClosedError::ProcessCheck),
                    43 => Ok(last.to_vec()),
                    _ => Ok(b"ibis".to_vec()),
                },
            )
        };
        assert_eq!(scan(b"zotero"), Err(ClosedError::Running));
        assert_eq!(scan(b"other"), Err(ClosedError::ProcessCheck));
    }

    #[test]
    fn process_enumeration_honors_cancellation_and_deadline() {
        let pids = [Ok(1), Ok(std::process::id())];
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let signal = stop.clone();
        let token = Control::new(Arc::new(move || signal.load(std::sync::atomic::Ordering::Relaxed)));
        let result = process_list(&token, pids, |_| {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            Ok(b"init".to_vec())
        });
        assert_eq!(result, Err(ClosedError::Cancelled));
        let mut expired = control();
        expired.deadline = std::time::Instant::now();
        assert_eq!(
            process_list(&expired, pids, |_| unreachable!()),
            Err(ClosedError::TimedOut)
        );
    }

    #[test]
    #[ignore = "subprocess helper for the process guard"]
    fn synthetic_native_helper() {
        if std::env::var_os("IBIS_TEST_CLOSED_NATIVE_ROOT").is_some() {
            // Parent closes stdin or terminates the child after enumeration.
            let _ = std::io::stdin().read_exact(&mut [0]);
        }
    }

    #[test]
    fn native_process_guard_refuses_a_synthetic_zotero_named_process() {
        let source = std::env::current_exe().unwrap();
        let root = tempfile::tempdir_in(source.parent().unwrap()).unwrap();
        let executable = root.path().join("zotero");
        std::fs::hard_link(source, &executable).unwrap();
        let mut child = Command::new(executable)
            .args([
                "--exact",
                "zotero_local::closed::platform::tests::synthetic_native_helper",
                "--ignored",
            ])
            .env("IBIS_TEST_CLOSED_NATIVE_ROOT", root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // A running instance blocks every profile, even when a caller
        // explicitly selected another data directory.
        let cache = tempfile::tempdir().unwrap();
        let reader = crate::zotero_local::closed::ClosedReader::new(cache.path());
        for profile in ["Lab", "Field"] {
            let data = root.path().join(profile);
            std::fs::create_dir(&data).unwrap();
            assert_eq!(reader.read(&data).err(), Some(ClosedError::Running));
        }
        assert!(child.wait().unwrap().success());
    }
}

#[cfg(test)]
#[cfg(target_os = "macos")]
mod macos_acl_tests {
    use super::*;

    #[test]
    fn owner_only_creation_drops_inherited_extended_acl() {
        let parent = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic ACL parent"));
        let status = Command::new("/bin/chmod")
            .args(["+a", "everyone allow list,search,directory_inherit,file_inherit"])
            .arg(parent.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap_or_else(|_| panic!("synthetic inherited ACL"));
        assert!(status.success());
        let child = parent.path().join("private");
        create_private(&child, &crate::zotero_local::closed::tests::control()).unwrap_or_else(|e| panic!("{e}"));
        // Existing roots with an unexpected ACL are refused, never repaired.
        let status = Command::new("/bin/chmod")
            .args(["+a", "everyone allow list,search"])
            .arg(&child)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap_or_else(|_| panic!("synthetic existing ACL"));
        assert!(status.success());
        assert_eq!(
            secure(&child, &crate::zotero_local::closed::tests::control()),
            Err(ClosedError::PrivateStorage)
        );
    }
}

#[cfg(test)]
#[cfg(unix)]
mod cache_tag_tests {
    use super::*;
    #[test]
    fn backup_tag_never_overwrites_an_existing_link_target() {
        let root = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic tag root"));
        let outside = tempfile::tempdir().unwrap_or_else(|_| panic!("synthetic sentinel root"));
        let target = outside.path().join("sentinel");
        std::fs::write(&target, b"synthetic sentinel").unwrap_or_else(|_| panic!("synthetic sentinel"));
        std::os::unix::fs::symlink(&target, root.path().join("CACHEDIR.TAG"))
            .unwrap_or_else(|_| panic!("synthetic tag link"));
        assert_eq!(
            exclude_backups(root.path(), &crate::zotero_local::closed::tests::control()),
            Err(ClosedError::PrivateStorage)
        );
        assert_eq!(std::fs::read(target).unwrap_or_default(), b"synthetic sentinel");
    }
}
