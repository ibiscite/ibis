//! Metadata policy for checked local-file operations.

use std::fs::Metadata;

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

#[cfg(test)]
mod tests {
    use super::windows_needs_download;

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
