//! The person whose account Ibis runs in, as the system knows them.
use std::{path::PathBuf, sync::OnceLock};

/// Their home folder, whatever `HOME` or `USERPROFILE` say.
pub(crate) fn home() -> Option<PathBuf> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(recorded).clone()
}

#[cfg(unix)]
fn recorded() -> Option<PathBuf> {
    let person = nix::unistd::User::from_uid(nix::unistd::geteuid()).ok()??;
    Some(person.dir)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn recorded() -> Option<PathBuf> {
    use std::os::windows::{
        ffi::OsStringExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::{
        Security::TOKEN_QUERY,
        System::Threading::{GetCurrentProcess, OpenProcessToken},
        UI::Shell::GetUserProfileDirectoryW,
    };
    let mut token = std::ptr::null_mut();
    // SAFETY: The pseudo handle needs no closing, and `token` outlives the call that fills it.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return None;
    }
    // SAFETY: The call above succeeded, so this handle is open and nothing else closes it.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut folder = [0_u16; 1024];
    let mut length = folder.len() as u32;
    // SAFETY: `folder` holds `length` characters, and the token stays open during the call.
    if unsafe { GetUserProfileDirectoryW(token.as_raw_handle(), folder.as_mut_ptr(), &raw mut length) } == 0 {
        return None;
    }
    let folder = folder.split(|unit| *unit == 0).next()?;
    Some(std::ffi::OsString::from_wide(folder).into())
}
