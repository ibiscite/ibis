//! Win32 checks that a path is local and its bytes are on this computer.
use super::{ClosedError, Control, windows_drive_path};
use ibis_os::checked_file::{resident_windows_attributes, windows_needs_download};
use std::io;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL,
    GetDriveTypeW, GetFileAttributesW, GetFileInformationByHandle, GetFinalPathNameByHandleW, INVALID_FILE_ATTRIBUTES,
};
const PATH_CAPACITY: usize = 32_768;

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

/// Set the protected ACL at creation. A shared temporary parent must not
/// grant anyone else access, including to side files created by SQLite.
pub(in crate::zotero_local::closed) fn create_directory(path: &Path) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::CreateDirectoryW;
    let path = wide(path)?;
    with_owner_access(|attributes| {
        // SAFETY: the terminated path and descriptor live through this call.
        if unsafe { CreateDirectoryW(path.as_ptr(), attributes) } == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    })
}

pub(in crate::zotero_local::closed) fn create_marker(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::{
        Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{
            CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        },
    };
    let path = wide(path)?;
    with_owner_access(|attributes| {
        // SAFETY: all inputs live through CreateFileW. Transfer the new
        // handle to File exactly once and only on success.
        unsafe {
            let handle = CreateFileW(
                path.as_ptr(),
                GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                Err(io::Error::last_os_error())
            } else {
                Ok(std::fs::File::from_raw_handle(handle))
            }
        }
    })
}

fn with_owner_access<T>(
    create: impl FnOnce(&windows_sys::Win32::Security::SECURITY_ATTRIBUTES) -> io::Result<T>,
) -> io::Result<T> {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
            SECURITY_ATTRIBUTES,
        },
    };
    let mut descriptor = null_mut();
    // SAFETY: the string is terminated. Keep the descriptor alive until creation returns.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::core::w!("D:P(A;OICI;FA;;;OW)"),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let result = create(&attributes);
        LocalFree(descriptor);
        result
    }
}

/// A receipt in a shared temporary directory must belong to this account.
/// A volume without ACLs cannot make the owner-only promise.
pub(in crate::zotero_local::closed) fn private(file: &std::fs::File, seen: &std::fs::Metadata) -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::{CloseHandle, LocalFree},
        Security::{
            ACCESS_ALLOWED_ACE,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, GetTokenInformation, IsWellKnownSid,
            OWNER_SECURITY_INFORMATION, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
            WinCreatorOwnerRightsSid,
        },
        Storage::FileSystem::GetVolumeInformationByHandleW,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut token = null_mut();
    let mut descriptor = null_mut();
    let mut owner = null_mut();
    let mut acl = null_mut();
    let mut ace = null_mut();
    let mut size = 0;
    let mut flags = 0;
    const FILE_PERSISTENT_ACLS: u32 = 8;
    const BYTES: usize = size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize;
    let mut buffer = [0usize; BYTES.div_ceil(size_of::<usize>())];
    // SAFETY: handle and aligned token buffer live past the SID comparison.
    // The owner SID is borrowed from the descriptor. Release both resources.
    unsafe {
        if seen.is_dir()
            && (GetVolumeInformationByHandleW(
                file.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                null_mut(),
                &mut flags,
                null_mut(),
                0,
            ) == 0
                || flags & FILE_PERSISTENT_ACLS == 0)
        {
            return false;
        }
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let user = buffer.as_mut_ptr().cast::<TOKEN_USER>();
        let ok = GetTokenInformation(token, TokenUser, user.cast(), BYTES as u32, &mut size);
        CloseHandle(token);
        if ok == 0
            || GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut acl,
                null_mut(),
                &mut descriptor,
            ) != 0
        {
            return false;
        }
        // The ACL and its single allowed entry belong to the descriptor.
        let ours = !owner.is_null()
            && EqualSid(owner, (*user).User.Sid) != 0
            && !acl.is_null()
            && (*acl).AceCount == 1
            && GetAce(acl, 0, &mut ace) != 0
            && u32::from((*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>()).AceType)
                == windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE
            && IsWellKnownSid(
                std::ptr::addr_of_mut!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast(),
                WinCreatorOwnerRightsSid,
            ) != 0;
        LocalFree(descriptor);
        ours
    }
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

/// Refuse anything but a folder, by the entry's own attributes.
pub(super) fn folder(path: &Path) -> Result<(), ClosedError> {
    match path_attributes(path) {
        Ok(attributes) if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 => Ok(()),
        _ => Err(ClosedError::UnsafeSource),
    }
}

/// Whether the drive holding a checked path is on this computer. Only the
/// drive's kind is asked for: nothing on it is probed.
fn local_drive(letter: u16) -> bool {
    let root = [letter, 58, 92, 0];
    // SAFETY: root is a drive root with a trailing slash and NUL.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK. Numeric
    // constants avoid enabling System_WindowsProgramming just for names.
    matches!(kind, 2 | 3 | 5 | 6)
}

/// Whether `path` is a plain path on a drive of this computer.
pub(super) fn on_local_drive(path: &Path) -> bool {
    checked_path(path)
        .ok()
        .and_then(|value| Some(value[windows_drive_path(&value[..value.len() - 1])?]))
        .is_some_and(local_drive)
}

pub(super) fn local(path: &Path, control: &Control) -> Result<(), ClosedError> {
    control.check()?;
    let value = checked_path(path)?;
    let disk = windows_drive_path(&value[..value.len() - 1]).ok_or(ClosedError::UnsafeSource)?;
    let mut current = value[..disk + 3].to_vec();
    current.push(0);
    control.check()?;
    // This precedes every attribute probe, including the root.
    if !local_drive(value[disk]) {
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

#[cfg(test)]
pub(in crate::zotero_local::closed) mod tests {
    use super::*;
    use crate::zotero_local::closed::tests::control;
    use std::ffi::OsString;
    use std::ptr::null_mut;
    fn scratch() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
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
        let revision = crate::pdf::PdfRevision::read(&path, Arc::new(|| false)).unwrap();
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
            reader.page_image(&path, &revision, 1, 640, Arc::new(|| false)).err(),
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
    pub(in crate::zotero_local::closed) fn junction(path: &Path, target: &Path) {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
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
        let folder = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .unwrap_or_else(|_| panic!("synthetic junction handle"));
        let mut returned = 0;
        // SAFETY: handle opens our empty directory without following links;
        // the buffer encodes bounded mount-point offsets and UTF-16 names.
        // FSCTL_SET_REPARSE_POINT = 0x900a4; no output or async operation.
        assert_ne!(
            unsafe {
                DeviceIoControl(
                    folder.as_raw_handle(),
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
    fn a_file_chosen_through_a_junction_is_read_at_its_real_place() {
        use crate::zotero_local::closed::Chosen;
        let parent = scratch();
        // A scratch folder may be spelled with short names; junctions keep them.
        let target = parent.path().join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("draft.md"), "mine").unwrap();
        let link = parent.path().join("junction");
        junction(&link, &target);
        let read = |path: &Path| crate::document::read_text(path, 64, std::sync::Arc::new(|| false));
        let given = link.join("draft.md");
        assert_eq!(read(&given), Err(crate::document::Refusal::NotLocal));
        let chosen = Chosen::file(&given).unwrap();
        assert_eq!(*chosen, *target.join("draft.md"));
        assert_eq!(read(&chosen).as_deref(), Ok("mine"));
        std::fs::remove_dir(&link).unwrap();
        // A junction to a network share is refused, unprobed.
        junction(&link, Path::new(r"UNC\server.invalid\share"));
        assert_eq!(Chosen::file(&given), Err(ClosedError::UnsafeSource));
        std::fs::remove_dir(&link).unwrap();
    }

    #[test]
    fn a_place_saved_in_its_resolved_spelling_still_stands() {
        use crate::zotero_local::closed::Chosen;
        let parent = scratch();
        let file = parent.path().join("library.bib");
        std::fs::write(&file, "").unwrap();
        let resolved = std::fs::canonicalize(&file).unwrap();
        assert!(resolved.to_string_lossy().starts_with(r"\\?\"));
        assert!(Chosen::saved(&resolved).stands());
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
        let counted = Control {
            cancelled: std::sync::Arc::new(move || {
                observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                false
            }),
            ..control.clone()
        };
        assert_eq!(local(&link, &counted), Err(ClosedError::UnsafeSource));
        let at_ancestor = polls.swap(0, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(local(&below, &counted), Err(ClosedError::UnsafeSource));
        assert_eq!(polls.load(std::sync::atomic::Ordering::SeqCst), at_ancestor);
        assert_eq!(
            super::super::directory(&below, &control).err(),
            Some(ClosedError::UnsafeSource)
        );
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
