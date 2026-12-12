//! Win32 source-locality, process and free-space checks. Cache files use core's creator.
use super::{ClosedError, Control, windows_drive_path};
use ibis_os::checked_file::{resident_windows_attributes, windows_needs_download};
use std::io;
use std::mem::size_of;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, GetDiskFreeSpaceExW,
    GetDriveTypeW, GetFileAttributesW, GetFileInformationByHandle, GetFinalPathNameByHandleW, INVALID_FILE_ATTRIBUTES,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
const PATH_CAPACITY: usize = 32_768;

struct Handle(HANDLE);
impl Handle {
    fn new(raw: HANDLE) -> Result<Self, ClosedError> {
        if raw.is_null() || raw == INVALID_HANDLE_VALUE {
            Err(ClosedError::PrivateStorage)
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this wrapper owns a valid, non-pseudo handle, closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Identity and link count of an already opened file.
pub(in crate::zotero_local::closed) fn file_identity(file: &std::fs::File) -> Option<([u64; 2], u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed file keeps its handle open and info is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Some((
        [u64::from(info.dwVolumeSerialNumber), index],
        u64::from(info.nNumberOfLinks),
    ))
}

fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut value: Vec<_> = path.as_os_str().encode_wide().collect();
    if value.is_empty() || value.len() >= PATH_CAPACITY || value.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    value.push(0);
    Ok(value)
}

// Check the raw spelling too: Path::components silently removes interior '.'.
pub(super) fn checked_path(path: &Path) -> Result<Vec<u16>, ClosedError> {
    let value = wide(path).map_err(|_| ClosedError::UnsafeSource)?;
    windows_drive_path(&value[..value.len() - 1]).ok_or(ClosedError::UnsafeSource)?;
    Ok(value)
}

fn attributes(path: &[u16]) -> io::Result<u32> {
    // SAFETY: all callers provide a live, NUL-terminated UTF-16 path.
    let attributes = unsafe { GetFileAttributesW(path.as_ptr()) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }
    Ok(attributes)
}

/// Read the directory entry's own attributes without a file handle.
pub(crate) fn path_attributes(path: &Path) -> io::Result<u32> {
    attributes(&wide(path)?)
}

/// Resolve a path for containment and for explicit open/reveal actions.
/// The handle requests no data access and asks the provider to leave data remote.
pub(crate) fn canonicalize_without_recall(path: &Path) -> io::Result<std::path::PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::{ffi::OsStringExt, fs::OpenOptionsExt};
    let handle = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL)
        .open(path)?;
    let mut buffer = vec![0; 260];
    loop {
        // SAFETY: the handle is live and the buffer is writable for its stated length.
        let len =
            unsafe { GetFinalPathNameByHandleW(handle.as_raw_handle(), buffer.as_mut_ptr(), buffer.len() as u32, 0) }
                as usize;
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        if len < buffer.len() {
            return Ok(OsString::from_wide(&buffer[..len]).into());
        }
        if len > PATH_CAPACITY {
            return Err(io::ErrorKind::InvalidData.into());
        }
        buffer.resize(len + 1, 0);
    }
}

pub(super) fn require_resident(attributes: u32) -> Result<(), ClosedError> {
    if windows_needs_download(attributes) {
        Err(ClosedError::CloudOnly)
    } else if !resident_windows_attributes(attributes) {
        Err(ClosedError::UnsafeSource)
    } else {
        Ok(())
    }
}

pub(super) fn preflight(path: &Path) -> Result<Option<()>, ClosedError> {
    match path_attributes(path) {
        Ok(attributes) => require_resident(attributes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ClosedError::Unreadable),
    }
}

pub(super) fn local(path: &Path, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    let value = checked_path(path)?;
    let disk = windows_drive_path(&value[..value.len() - 1]).ok_or(ClosedError::UnsafeSource)?;
    let root = [value[disk], 58, 92, 0];
    let mut current = value[..disk + 3].to_vec();
    current.push(0);
    control.check()?;
    // SAFETY: root is a drive root with a trailing slash and NUL. This
    // classification precedes every attribute probe, including the root.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK. Numeric
    // constants avoid enabling System_WindowsProgramming just for names.
    if !matches!(kind, 2 | 3 | 5 | 6) {
        return Err(ClosedError::UnsafeSource);
    }
    let check = |path: &[u16]| {
        control.check()?;
        require_resident(attributes(path).map_err(|_| ClosedError::UnsafeSource)?)
    };
    check(&current)?;
    for part in value[disk + 3..value.len() - 1]
        .split(|c| matches!(*c, 47 | 92))
        .filter(|p| !p.is_empty())
    {
        current.pop();
        if current.last() != Some(&92) {
            current.push(92);
        }
        current.extend_from_slice(part);
        current.push(0);
        // Reject an ancestor before attempting any probe beneath it.
        check(&current)?;
    }
    control.check()
}

fn zotero_image(name: &[u16]) -> bool {
    [b"zotero".as_slice(), b"zotero.exe".as_slice()].iter().any(|expected| {
        name.len() == expected.len()
            && name
                .iter()
                .zip(*expected)
                .all(|(a, b)| *a == u16::from(*b) || *a == u16::from(b.to_ascii_uppercase()))
    })
}

pub(super) fn closed(control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    // SAFETY: process snapshots require no pointers or process access rights.
    let snapshot = Handle::new(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) })
        .map_err(|_| ClosedError::ProcessCheck)?;
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    control.check()?;
    // SAFETY: entry is initialized and advertises the exact structure size.
    if unsafe { Process32FirstW(snapshot.0, &mut entry) } == 0 {
        return Err(ClosedError::ProcessCheck);
    }
    let mut seen_self = false;
    let mut running = false;
    loop {
        control.check()?;
        seen_self |= entry.th32ProcessID == std::process::id();
        let len = entry
            .szExeFile
            .iter()
            .position(|c| *c == 0)
            .ok_or(ClosedError::ProcessCheck)?;
        running |= zotero_image(&entry.szExeFile[..len]);
        control.check()?;
        // SAFETY: snapshot is live and entry still has its required size.
        if unsafe { Process32NextW(snapshot.0, &mut entry) } == 0 {
            // SAFETY: read immediately after the failed enumeration call.
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                return Err(ClosedError::ProcessCheck);
            }
            break;
        }
    }
    control.check()?;
    if !seen_self {
        Err(ClosedError::ProcessCheck)
    } else if running {
        Err(ClosedError::Running)
    } else {
        Ok(())
    }
}

pub(super) fn space(path: &Path, needed: u64, control: &Control) -> Result<(), ClosedError> {
    local(path, control)?;
    let value = wide(path).map_err(|_| ClosedError::UnsafeSource)?;
    let mut available = 0;
    control.check()?;
    // SAFETY: value is terminated; available is writable; unused outputs may be null.
    if unsafe { GetDiskFreeSpaceExW(value.as_ptr(), &mut available, null_mut(), null_mut()) } == 0 {
        return Err(ClosedError::NoSpace);
    }
    control.check()?;
    if available < needed {
        Err(ClosedError::NoSpace)
    } else {
        Ok(())
    }
}

#[cfg(test)]
fn open(path: &Path, access: u32, control: &Control) -> Result<Handle, ClosedError> {
    use std::ptr::null;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let value = wide(path).map_err(|_| ClosedError::UnsafeSource)?;
    control.check()?;
    // SAFETY: value is terminated. No inherited handle/security descriptor;
    // open the reparse point itself, including directories, with full sharing.
    Handle::new(unsafe {
        CreateFileW(
            value.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            null_mut(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zotero_local::closed::tests::control;
    use std::ffi::OsString;
    fn scratch() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn only_exact_zotero_image_names_are_running() {
        for name in ["zotero", "ZOTERO.EXE", "ZoTeRo.exe"] {
            assert!(zotero_image(&name.encode_utf16().collect::<Vec<_>>()));
        }
        for name in [
            "zotero-bin",
            "zotero-mcp.exe",
            "ibis_sources-test.exe",
            "Zotero.Beta.exe",
        ] {
            assert!(!zotero_image(&name.encode_utf16().collect::<Vec<_>>()));
        }
    }

    #[test]
    fn an_offline_attachment_is_reported_before_pdf_extraction() {
        use crate::file::attachment_path;
        use crate::pdf::{PdfReader, Refusal};
        use ibis_core::contract::{Availability, LibraryObject};
        use std::os::windows::fs::OpenOptionsExt;
        use std::sync::Arc;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};

        let directory = scratch();
        let path = directory.path().join("invented.pdf");
        std::fs::write(&path, b"%PDF-1.7\n").unwrap();
        let name = wide(&path).unwrap();
        // SAFETY: the path points to our own fixture and is NUL-terminated.
        assert_ne!(unsafe { SetFileAttributesW(name.as_ptr(), FILE_ATTRIBUTE_OFFLINE) }, 0);
        // A data open now fails with a sharing violation. A metadata probe can
        // still identify the file as offline.
        let _exclusive = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        assert!(std::fs::File::open(&path).is_err());
        let bib = directory.path().join("invented.bib");
        std::fs::write(&bib, "@misc{invented, title={Invented PDF}, file={invented.pdf}}").unwrap();
        let library = crate::reload_file(&bib).unwrap();
        assert!(library.snapshot.objects().iter().any(|entry| matches!(
            &entry.object,
            LibraryObject::Attachment(file) if file.availability == Availability::CloudPlaceholder
        )));
        let located = attachment_path(directory.path(), Path::new("invented.pdf"), false).unwrap();
        assert_eq!(located.as_deref(), Some(path.as_path()));
        let helper = directory.path().join("unused-extractor.exe");
        let reader = PdfReader::new(helper.clone());
        assert_eq!(reader.read(&path, false, Arc::new(|| false)), Err(Refusal::CloudOnly));
        assert_eq!(reader.read(&path, true, Arc::new(|| false)), Err(Refusal::CloudOnly));
        assert_eq!(
            crate::document::read_attachment(&path, 1024, Arc::new(|| false)),
            Err(Refusal::CloudOnly)
        );
        let cache = directory.path().join("cache");
        std::fs::create_dir(&cache).unwrap();
        let reader = reader.with_index(cache, Some(helper));
        assert_eq!(reader.read(&path, false, Arc::new(|| false)), Err(Refusal::CloudOnly));
        assert_eq!(
            reader.page_image(&path, 1, 640, Arc::new(|| false)).err(),
            Some(Refusal::CloudOnly)
        );
        assert_eq!(
            path_attributes(&path).unwrap() & FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_OFFLINE
        );
    }

    #[test]
    fn ambiguous_paths_and_remote_roots_are_refused() {
        for path in [
            r"C:relative",
            r"\\server\share\data",
            r"\\?\UNC\server\share\data",
            r"C:\a\..\b",
            r"C:\a\.\b",
            r"C:\a:stream",
            r"C:\a.\b",
            r"C:\a \b",
            "C:\\a\u{1f}\\b",
        ] {
            assert_eq!(
                super::super::directory(Path::new(path), &control()).err(),
                Some(ClosedError::UnsafeSource)
            );
        }
    }

    // Native NTFS junctions need no symlink privilege or developer mode.
    // This keeps the reparse regression active on ordinary Windows CI users.
    fn junction(path: &Path, target: &Path) {
        use windows_sys::Win32::Foundation::GENERIC_WRITE;
        use windows_sys::Win32::System::IO::DeviceIoControl;
        let substitute: Vec<_> = OsString::from(r"\??\")
            .as_os_str()
            .encode_wide()
            .chain(target.as_os_str().encode_wide())
            .collect();
        let print: Vec<_> = target.as_os_str().encode_wide().collect();
        let mut data = Vec::new();
        data.extend_from_slice(&0xa000_0003u32.to_le_bytes()); // IO_REPARSE_TAG_MOUNT_POINT
        let data_len = 8 + (substitute.len() + print.len() + 2) * 2;
        data.extend_from_slice(&(data_len as u16).to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes()); // reserved
        for field in [0, substitute.len() * 2, (substitute.len() + 1) * 2, print.len() * 2] {
            data.extend_from_slice(&(field as u16).to_le_bytes());
        }
        for c in substitute.into_iter().chain([0]).chain(print).chain([0]) {
            data.extend_from_slice(&c.to_le_bytes());
        }
        // DWORD storage aligns the REPARSE_DATA_BUFFER header for the API.
        let aligned: Vec<u32> = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .chain((!data.len().is_multiple_of(4)).then(|| {
                let mut tail = [0; 4];
                let rest = &data[data.len() / 4 * 4..];
                tail[..rest.len()].copy_from_slice(rest);
                u32::from_le_bytes(tail)
            }))
            .collect();
        std::fs::create_dir(path).unwrap_or_else(|_| panic!("synthetic junction directory"));
        let handle = open(path, GENERIC_WRITE, &control()).unwrap_or_else(|_| panic!("synthetic junction handle"));
        let mut returned = 0;
        // SAFETY: handle opens our empty directory without following links;
        // the buffer encodes bounded mount-point offsets and UTF-16 names.
        // FSCTL_SET_REPARSE_POINT = 0x900a4; no output or async operation.
        assert_ne!(
            unsafe {
                DeviceIoControl(
                    handle.0,
                    0x900a4,
                    aligned.as_ptr().cast(),
                    data.len() as u32,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                )
            },
            0
        );
    }

    #[test]
    fn a_reparse_ancestor_is_refused_before_probing_beneath_it() {
        let parent = scratch();
        let target = parent.path().join("target");
        std::fs::create_dir(&target).unwrap_or_else(|_| panic!("synthetic junction target"));
        let link = parent.path().join("junction");
        junction(&link, &target);
        let below = link.join("does-not-exist");
        let control = control();
        // The first call must reject the junction attributes; a second
        // (child) probe would call the cancellation callback once more.
        let polls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let observed = polls.clone();
        let counted = Control::new(std::sync::Arc::new(move || {
            observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            false
        }));
        assert_eq!(local(&link, &counted), Err(ClosedError::UnsafeSource));
        let at_ancestor = polls.swap(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(local(&below, &counted), Err(ClosedError::UnsafeSource));
        assert_eq!(polls.load(std::sync::atomic::Ordering::SeqCst), at_ancestor);
        assert_eq!(
            super::super::directory(&below, &control).err(),
            Some(ClosedError::UnsafeSource)
        );
        assert_eq!(
            super::super::create_private(&below, &control),
            Err(ClosedError::PrivateStorage)
        );
        assert_eq!(super::super::secure(&link, &control), Err(ClosedError::PrivateStorage));
        // Remove only the junction, leaving its target intact.
        std::fs::remove_dir(&link).unwrap_or_else(|_| panic!("synthetic junction removal"));
        assert!(target.is_dir());
    }

    #[test]
    fn text_cache_refuses_a_junction_to_another_attachment() {
        let data = scratch();
        let storage = data.path().join("storage");
        let secret = storage.join("SECRET01");
        std::fs::create_dir_all(&secret).unwrap();
        std::fs::write(secret.join(".zotero-ft-cache"), "Invented secret text").unwrap();
        let link = storage.join("ALLOW001");
        junction(&link, &secret);
        assert!(
            crate::zotero_local::closed::read_text_cache(data.path(), "ALLOW001", std::sync::Arc::new(|| false))
                .is_err()
        );
        std::fs::remove_dir(&link).unwrap();
    }
}
