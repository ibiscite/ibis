//! Moving a whole folder. Windows refuses that while any program has a file in the folder open, and a virus
//! scanner or the search indexer opens new files for a moment as a matter of course.

use std::path::Path;
use std::time::{Duration, Instant};
use std::{fs, io, thread};

/// Longer than a scanner keeps a file, short enough to wait for with no window open.
const PATIENCE: Duration = Duration::from_secs(10);

/// The folder stayed where it was.
#[derive(Debug)]
pub struct Refused {
    pub error: io::Error,
    /// The app that has a file in the folder open, when Windows can name it. Never a program run from the folder.
    pub holder: Option<String>,
    /// A program has a file in the folder open, one run from the folder if `holder` names none.
    pub held: bool,
}

/// Move `from` to `to`, waiting out a program that has a file in it open.
pub fn rename(from: &Path, to: &Path) -> Result<(), Refused> {
    let began = Instant::now();
    let mut pause = Duration::from_millis(50);
    loop {
        let Err(error) = fs::rename(from, to) else {
            return Ok(());
        };
        if !held(&error) {
            return Err(Refused {
                error,
                holder: None,
                held: false,
            });
        }
        if began.elapsed() + pause > PATIENCE {
            let (holder, held) = holder(from);
            return Err(Refused { error, holder, held });
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_secs(1));
    }
}

#[cfg(not(windows))]
const fn held(_: &io::Error) -> bool {
    false
}

#[cfg(not(windows))]
const fn holder(_: &Path) -> (Option<String>, bool) {
    (None, false)
}

#[cfg(windows)]
fn held(error: &io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
    let code = error.raw_os_error().map(i32::cast_unsigned);
    matches!(code, Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION))
}

#[cfg(windows)]
fn files(folder: &Path, found: &mut Vec<Vec<u16>>) {
    use std::os::windows::ffi::OsStrExt;
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files(&entry.path(), found),
            Ok(kind) if kind.is_file() => found.push(entry.path().as_os_str().encode_wide().chain([0]).collect()),
            _ => {}
        }
    }
}

/// The app that has a file in the folder open, and whether any program has.
/// Ask Windows' Restart Manager, which installers use for the same question.
#[cfg(windows)]
#[allow(unsafe_code)]
fn holder(folder: &Path) -> (Option<String>, bool) {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::RestartManager::{
        CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RmEndSession, RmGetList, RmRegisterResources, RmStartSession,
    };
    let mut paths = Vec::new();
    files(folder, &mut paths);
    let names: Vec<_> = paths.iter().map(|path| path.as_ptr()).collect();
    let mut session = 0;
    let mut key = [0; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: both pointers are to live, writable buffers, and the key has the documented length.
    if unsafe { RmStartSession(&raw mut session, 0, key.as_mut_ptr()) } != ERROR_SUCCESS {
        return (None, false);
    }
    let mut apps = vec![RM_PROCESS_INFO::default(); 32];
    let mut count = 0;
    // SAFETY: every name ends in a zero and outlives the call; the other two lists are empty.
    let registered = unsafe {
        RmRegisterResources(
            session,
            u32::try_from(names.len()).unwrap_or(0),
            names.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    };
    if registered == ERROR_SUCCESS {
        let (mut needed, mut reasons) = (0, 0);
        let mut room = 32;
        // SAFETY: `room` is the length of `apps`; Windows writes at most that many and says how many it wrote.
        let listed = unsafe {
            RmGetList(
                session,
                &raw mut needed,
                &raw mut room,
                apps.as_mut_ptr(),
                &raw mut reasons,
            )
        };
        if listed == ERROR_SUCCESS {
            count = room as usize;
        }
    }
    // SAFETY: the session is the one started above, and nothing uses it afterwards.
    unsafe { RmEndSession(session) };
    let app = apps
        .iter()
        .take(count)
        .filter(|app| !runs_from(app.Process.dwProcessId, folder))
        .map(|app| {
            let name = app.strAppName.split(|unit| *unit == 0).next().unwrap_or_default();
            String::from_utf16_lossy(name)
        })
        .find(|name| !name.is_empty());
    (app, count > 0)
}

/// Whether the process is a program in `folder`: Ibis's own are leaving, and naming them would not help anyone.
#[cfg(windows)]
#[allow(unsafe_code)]
fn runs_from(process: u32, folder: &Path) -> bool {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    // SAFETY: takes no pointers; the result is checked.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process) };
    if raw.is_null() {
        return false;
    }
    // SAFETY: a new handle that nothing else owns.
    let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut path = [0; 1024];
    let mut length = 1024;
    // SAFETY: `length` is the buffer's size, and the handle is open.
    let named = unsafe {
        use std::os::windows::io::AsRawHandle;
        QueryFullProcessImageNameW(
            handle.as_raw_handle(),
            PROCESS_NAME_WIN32,
            path.as_mut_ptr(),
            &raw mut length,
        )
    };
    named != 0 && Path::new(&String::from_utf16_lossy(&path[..length as usize])).starts_with(folder)
}
