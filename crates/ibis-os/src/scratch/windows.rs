//! Create private directories and receipts even under a shared temporary root.
#![allow(unsafe_code)]
use std::io;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use std::path::Path;
use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

/// Identity and link count of an already opened file.
pub fn file_identity(file: &std::fs::File, _: &std::fs::Metadata) -> Option<([u64; 2], u64)> {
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
pub fn create_directory(path: &Path) -> io::Result<()> {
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

pub fn create_marker(path: &Path) -> io::Result<std::fs::File> {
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
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SECURITY_ATTRIBUTES, TokenUser,
        },
    };
    let account = Account::current(TokenUser)?;
    let mut descriptor = null_mut();
    // SAFETY: the SID lives in account and both strings are terminated. Copy
    // the SID's words before freeing them, and keep the descriptor alive until
    // creation returns.
    unsafe {
        let mut words = null_mut();
        if ConvertSidToStringSidW(account.sid(), &mut words) == 0 {
            return Err(io::Error::last_os_error());
        }
        let length = (0..).take_while(|&at| *words.add(at) != 0).count();
        // Run as administrator, Windows would give the folder and what SQLite
        // adds to it to every administrator. So the account itself is named.
        let sid = std::slice::from_raw_parts(words, length);
        let mut access: Vec<u16> = "O:".encode_utf16().collect();
        access.extend_from_slice(sid);
        access.extend("D:P(A;OICI;FA;;;".encode_utf16());
        access.extend_from_slice(sid);
        access.extend(")\0".encode_utf16());
        LocalFree(words.cast());
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            access.as_ptr(),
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

/// TokenUser is the account this process runs as, TokenOwner who gets the
/// files it makes: the same, or every administrator when run as one. Both
/// answers start with a pointer to a SID in the same buffer, which never moves.
struct Account(Box<[usize]>);

impl Account {
    fn current(kind: windows_sys::Win32::Security::TOKEN_INFORMATION_CLASS) -> io::Result<Self> {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            Security::{GetTokenInformation, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER},
            System::Threading::{GetCurrentProcess, OpenProcessToken},
        };
        const BYTES: usize = size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize;
        let mut buffer = vec![0usize; BYTES.div_ceil(size_of::<usize>())].into_boxed_slice();
        let mut token = std::ptr::null_mut();
        let mut size = 0;
        // SAFETY: the aligned buffer is writable for BYTES, and the token is closed once.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let read = match GetTokenInformation(token, kind, buffer.as_mut_ptr().cast(), BYTES as u32, &mut size) {
                0 => Err(io::Error::last_os_error()),
                _ => Ok(()),
            };
            CloseHandle(token);
            read?;
        }
        Ok(Self(buffer))
    }

    fn sid(&self) -> windows_sys::Win32::Security::PSID {
        // SAFETY: current() filled the aligned buffer, which starts with the pointer.
        unsafe { *self.0.as_ptr().cast() }
    }
}

/// A receipt in a shared temporary directory must belong to this account.
/// A volume without ACLs cannot make the owner-only promise.
pub fn private(file: &std::fs::File, seen: &std::fs::Metadata) -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            ACCESS_ALLOWED_ACE,
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, EqualSid, GetAce, OWNER_SECURITY_INFORMATION, TokenOwner, TokenUser,
        },
        Storage::FileSystem::GetVolumeInformationByHandleW,
    };
    let (Ok(account), Ok(maker)) = (Account::current(TokenUser), Account::current(TokenOwner)) else {
        return false;
    };
    let mut descriptor = null_mut();
    let mut owner = null_mut();
    let mut acl = null_mut();
    let mut ace = null_mut();
    let mut flags = 0;
    const FILE_PERSISTENT_ACLS: u32 = 8;
    // SAFETY: the handle and the account live past the SID comparison. The
    // owner SID is borrowed from the descriptor, which is released once.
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
        if GetSecurityInfo(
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
            && (EqualSid(owner, account.sid()) != 0 || EqualSid(owner, maker.sid()) != 0)
            && !acl.is_null()
            && (*acl).AceCount == 1
            && GetAce(acl, 0, &mut ace) != 0
            && u32::from((*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>()).AceType)
                == windows_sys::Win32::System::SystemServices::ACCESS_ALLOWED_ACE_TYPE
            && EqualSid(
                std::ptr::addr_of_mut!((*ace.cast::<ACCESS_ALLOWED_ACE>()).SidStart).cast(),
                account.sid(),
            ) != 0;
        LocalFree(descriptor);
        ours
    }
}

fn wide(path: &Path) -> io::Result<Vec<u16>> {
    let mut value: Vec<_> = path.as_os_str().encode_wide().collect();
    if value.is_empty() || value.len() >= 32_768 || value.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    value.push(0);
    Ok(value)
}
