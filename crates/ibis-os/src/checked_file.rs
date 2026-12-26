//! Metadata policy for checked local-file operations.

use std::fs::Metadata;
#[cfg(windows)]
use std::os::windows::io::AsRawHandle;
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_ID_INFO, FILE_SHARE_READ, FileDispositionInfo, FileIdInfo,
    GetFileInformationByHandle, GetFileInformationByHandleEx, SetFileInformationByHandle,
};

/// Check for a placeholder or reparse point in metadata already obtained by
/// the caller. The caller still checks file type and locality.
pub fn resident(metadata: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        metadata.st_flags() & SF_DATALESS == 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        resident_windows_attributes(metadata.file_attributes())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = metadata;
        true
    }
}

/// Apply the same Windows check to path attributes or handle metadata.
#[cfg(windows)]
pub fn resident_windows_attributes(attributes: u32) -> bool {
    const REPARSE_POINT: u32 = 0x400;
    const RECALL_ON_OPEN: u32 = 0x40000;
    !windows_needs_download(attributes) && attributes & (REPARSE_POINT | RECALL_ON_OPEN) == 0
}

/// Whether Windows says this file's data is still remote.
#[cfg(any(windows, test))]
pub fn windows_needs_download(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    // RECALL_ON_OPEN shares its bit with FILE_ATTRIBUTE_EA.
    attributes & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0
}

/// Open a staged file for identification or hold a created file through Undo.
#[cfg(windows)]
pub fn windows_file(path: &std::path::Path, removing: bool) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let mut options = std::fs::File::options();
    options.access_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    if removing {
        options
            .access_mode(FILE_GENERIC_READ | DELETE)
            .share_mode(FILE_SHARE_READ);
    }
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Keep all 128 bits on ReFS. Only a failed query permits the older index
/// used by FAT, exFAT and some network shares.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn windows_identity(file: &std::fs::File) -> Option<(u64, u128)> {
    let mut info = FILE_ID_INFO::default();
    let buffer = std::ptr::from_mut(&mut info).cast();
    let size = size_of::<FILE_ID_INFO>() as u32;
    // SAFETY: the handle is borrowed for this call and the buffer matches FileIdInfo.
    let ok = unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), FileIdInfo, buffer, size) };
    let id = u128::from_le_bytes(info.FileId.Identifier);
    file_id((ok != 0).then_some((info.VolumeSerialNumber, id)), || {
        let mut old = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the same borrowed handle and the output buffer outlive this call.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut old) };
        (ok != 0).then_some((old.dwVolumeSerialNumber, old.nFileIndexHigh, old.nFileIndexLow))
    })
}

#[cfg(any(windows, test))]
fn file_id(full: Option<(u64, u128)>, older: impl FnOnce() -> Option<(u32, u32, u32)>) -> Option<(u64, u128)> {
    full.or_else(|| {
        let (volume, high, low) = older()?;
        Some((volume.into(), u128::from(high) << 32 | u128::from(low)))
    })
    .filter(|&(_, id)| id != 0)
}

/// Mark the same file we checked for deletion when its handle closes.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn remove_opened(file: std::fs::File) -> std::io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let buffer = std::ptr::from_ref(&info).cast();
    let size = size_of::<FILE_DISPOSITION_INFO>() as u32;
    // SAFETY: the handle and matching disposition buffer live through the call.
    let ok = unsafe { SetFileInformationByHandle(file.as_raw_handle(), FileDispositionInfo, buffer, size) };
    (ok != 0).then_some(()).ok_or_else(std::io::Error::last_os_error)
}

#[cfg(test)]
mod tests {
    use super::{file_id, windows_needs_download};

    #[test]
    fn only_a_failed_file_id_query_uses_the_older_index() {
        let full = Some((7, 1_u128 << 100));
        assert_eq!(file_id(full, || unreachable!()), full);
        assert_eq!(file_id(Some((7, 0)), || unreachable!()), None);
        assert_eq!(file_id(None, || Some((9, 2, 3))), Some((9, 0x2_0000_0003)));
        assert_eq!(file_id(None, || Some((9, 0, 0))), None);
        assert_eq!(file_id(None, || None), None);
    }

    #[test]
    fn windows_cloud_placeholder_needs_either_offline_or_recall_on_data_access() {
        const REPARSE_POINT: u32 = 0x400;
        const UNPINNED: u32 = 0x100000;
        const EA: u32 = 0x40000;
        for attributes in [0, EA, REPARSE_POINT, REPARSE_POINT | UNPINNED] {
            assert!(!windows_needs_download(attributes));
        }
        for attributes in [0x1000, 0x400000, REPARSE_POINT | UNPINNED | 0x1000 | 0x400000] {
            assert!(windows_needs_download(attributes));
        }
    }
}
