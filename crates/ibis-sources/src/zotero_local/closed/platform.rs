//! Opening a local file whose bytes are on this computer, without following a link.
use super::{ClosedError, Control};
use ibis_os::checked_file::resident;
use std::fs::{File, Metadata};
use std::path::{Path, PathBuf};

pub(super) fn directory(path: &Path, control: &Control) -> Result<PathBuf, ClosedError> {
    control.check()?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        super::mounts::resolved(path, super::links::Last::Folder, control)
    }
    #[cfg(windows)]
    {
        windows::local(path, control)?;
        windows::folder(path)?;
        Ok(path.to_owned())
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        Err(ClosedError::UnsafeSource)
    }
}

/// The one spelling of a place on a drive, without looking at the disk:
/// `C:\x`, never the `\\?\C:\x` that Windows gives for a resolved path. A name
/// that only the long form can say, such as one ending in a dot, keeps it.
pub fn disk_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<_> = path.as_os_str().encode_wide().collect();
        if windows_drive_path(&wide).is_some() {
            return crate::file::plain_disk(path).components().collect();
        }
    }
    path.to_owned()
}

/// `canonicalize` in the one spelling, so that two paths to one file are equal.
pub fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    path.canonicalize().map(|real| disk_path(&real))
}

/// Where a file a person chose really is, with every link in its path followed.
pub(super) fn chosen(path: &Path, control: &Control) -> Result<PathBuf, ClosedError> {
    use super::links::Last;
    control.check()?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        super::mounts::resolved(path, Last::File, control)
    }
    #[cfg(windows)]
    {
        let real = super::links::walk(path, Last::File, windows::on_local_drive, |path| {
            std::fs::symlink_metadata(path)
        })?;
        control.check()?;
        Ok(disk_path(&real))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (path, Last::File);
        Err(ClosedError::UnsafeSource)
    }
}

/// Open each component through a no-follow handle. Directory handles stay
/// pinned until the file is opened; Windows also denies ancestor replacement.
pub(super) fn local_file(path: &Path, control: &Control) -> Result<Option<File>, ClosedError> {
    use std::path::Component;
    control.check()?;
    if !path.is_absolute() || test_keys(path) {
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

// Includes private staging files, even when a library permits outside attachments.
fn test_keys(path: &Path) -> bool {
    path.iter()
        .any(|part| part.eq_ignore_ascii_case(ibis_os::secrets::TEST_KEYS))
}

/// A regular, resident local file opened without following a final link, or
/// `None` when nothing is there.
pub(super) fn open_regular(path: &Path) -> Result<Option<File>, ClosedError> {
    if test_keys(path) {
        return Err(ClosedError::UnsafeSource);
    }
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

    #[cfg(windows)]
    #[test]
    fn both_spellings_of_a_chosen_document_reach_the_same_record() {
        use std::path::Path;
        let path = Path::new(r"C:\Invented\refs.bib");
        for given in [
            r"C:\Invented\refs.bib",
            "C:/Invented/refs.bib",
            r"\\?\C:\Invented\refs.bib",
        ] {
            assert_eq!(super::disk_path(Path::new(given)), path);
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
