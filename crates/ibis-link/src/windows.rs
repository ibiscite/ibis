//! Overlapped local named pipes and detached daemon launch.
#![allow(unsafe_code)]

use super::same_user as same_sid;
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::open_private;
use std::fs::{self, File};
use std::future::{Future, poll_fn};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, OnceLock};
use std::task::Poll;
use std::time::Duration;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::watch;
use windows_sys::Win32::{
    Foundation::{
        ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_NOT_CONNECTED, GENERIC_WRITE, HANDLE,
        INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL, SECURITY_IDENTIFICATION},
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::{
            CREATE_NEW_PROCESS_GROUP, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, GetCurrentProcess,
            OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
            WaitForSingleObject,
        },
    },
};

fn runtime() -> io::Result<&'static Runtime> {
    static RUNTIME: OnceLock<io::Result<Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            Builder::new_multi_thread()
                .worker_threads(1)
                .enable_io()
                .enable_time()
                .build()
        })
        .as_ref()
        .map_err(|error| io::Error::from(error.kind()))
}

#[derive(Clone)]
pub(super) struct Address {
    name: String,
    sid: String,
    locks: PathBuf,
}

impl Address {
    pub fn new(namespace: &str, cache: Option<&Path>) -> io::Result<Self> {
        let cache = cache.filter(|path| path.is_absolute()).ok_or(io::ErrorKind::NotFound)?;
        // SAFETY: GetCurrentProcess returns a borrowed pseudohandle valid for this process.
        let sid = sid(unsafe { GetCurrentProcess() })?;
        let user = Fingerprint::of_bytes(sid.as_bytes());
        let name = format!(r"\\.\pipe\ibis-{}-{namespace}", user.as_str());
        Ok(Self {
            name,
            sid,
            locks: cache.join("ibis").join(namespace),
        })
    }

    pub fn runtime_dir(&self) -> &Path {
        &self.locks
    }

    pub fn prepare(&self) -> io::Result<()> {
        fs::create_dir_all(self.runtime_dir())
    }

    pub fn lock(&self, kind: &str) -> io::Result<Option<super::FileLock>> {
        let lock = open_private(&self.locks.join(kind))?;
        super::try_lock(lock)
    }

    pub fn connect(&self) -> io::Result<Stream> {
        let _entered = runtime()?.enter();
        let pipe = ClientOptions::new()
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(&self.name)
            .map_err(|error| match error.raw_os_error() {
                Some(code) if code == ERROR_PIPE_BUSY as i32 => io::Error::from(io::ErrorKind::WouldBlock),
                _ => error,
            })?;
        same_sid(&self.sid, &peer(pipe.as_raw_handle(), false)?)?;
        Ok(Stream::new(Pipe::Client(pipe)))
    }

    pub fn listen(&self) -> io::Result<Listener> {
        Ok(Listener {
            address: self.clone(),
            pending: self.instance(true)?,
        })
    }

    fn instance(&self, first: bool) -> io::Result<NamedPipeServer> {
        let _entered = runtime()?.enter();
        user_only(&self.sid, |attributes| unsafe {
            // SAFETY: user_only keeps the attributes and descriptor valid through creation.
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(&self.name, attributes.cast())
        })
    }
}

fn user_only<T>(sid: &str, create: impl FnOnce(*mut SECURITY_ATTRIBUTES) -> io::Result<T>) -> io::Result<T> {
    // A protected DACL with exactly one ACE for the process token's SID.
    let descriptor = wide(&format!("D:P(A;;GA;;;{sid})"));
    let mut security = ptr::null_mut();
    // SAFETY: the descriptor is NUL-terminated and the out pointer is writable.
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut security,
            ptr::null_mut(),
        )
    })?;
    let security = Local(security);
    create(&mut SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0,
        bInheritHandle: 0,
    })
}

/// Exclusively create a file readable only by the current user, from its first byte.
pub fn create_user_file(path: &Path) -> io::Result<File> {
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: GetCurrentProcess returns a borrowed pseudohandle valid for this process.
    let user = sid(unsafe { GetCurrentProcess() })?;
    user_only(&user, |attributes| {
        // SAFETY: the path and security attributes remain valid through creation.
        let file = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_WRITE,
                0,
                attributes,
                CREATE_NEW,
                FILE_ATTRIBUTE_NORMAL,
                ptr::null_mut(),
            )
        };
        if file == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: CreateFileW returned a new owned file handle.
        Ok(unsafe { File::from_raw_handle(file) })
    })
}

pub struct Listener {
    address: Address,
    pending: NamedPipeServer,
}

impl Listener {
    pub fn accept(&mut self, timeout: Duration) -> io::Result<Option<Stream>> {
        let accepted = runtime()?.block_on(async { tokio::time::timeout(timeout, self.pending.connect()).await });
        match accepted {
            Err(_) => return Ok(None),
            Ok(Err(error))
                if error
                    .raw_os_error()
                    .is_some_and(|code| code == ERROR_NO_DATA as i32 || code == ERROR_PIPE_NOT_CONNECTED as i32) =>
            {
                self.pending = self.address.instance(false)?;
                return Ok(None);
            }
            Ok(result) => result?,
        }
        // Keep one instance open at all times, including while refusing a peer.
        let socket = std::mem::replace(&mut self.pending, self.address.instance(false)?);
        Ok(peer(socket.as_raw_handle(), true)
            .and_then(|sid| same_sid(&self.address.sid, &sid))
            .ok()
            .map(|()| Stream::new(Pipe::Server(socket))))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: this pointer was allocated by the corresponding Win32 conversion call.
        let _ = unsafe { LocalFree(self.0) };
    }
}

fn check(success: i32) -> io::Result<()> {
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn peer(pipe: HANDLE, server_end: bool) -> io::Result<String> {
    let mut pid = 0;
    // SAFETY: the caller holds the pipe open and PID points to writable storage.
    check(unsafe {
        if server_end {
            GetNamedPipeClientProcessId(pipe, &mut pid)
        } else {
            GetNamedPipeServerProcessId(pipe, &mut pid)
        }
    })?;
    // SAFETY: the PID came from the kernel and only limited query access is requested.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful OpenProcess returned a fresh, noninheritable handle.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    sid(process.as_raw_handle())
}

fn sid(process: HANDLE) -> io::Result<String> {
    let mut token = ptr::null_mut();
    // SAFETY: process is valid and token points to writable storage.
    check(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
    // SAFETY: the successful call gave ownership of a new token handle.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut length = 0;
    // SAFETY: the zero-size probe writes only the required length.
    let _ = unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, ptr::null_mut(), 0, &mut length) };
    if !(size_of::<TOKEN_USER>() as u32..=4096).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buffer = vec![0_usize; (length as usize).div_ceil(size_of::<usize>())];
    let mut written = 0;
    // SAFETY: the buffer is aligned for TOKEN_USER and holds at least length bytes.
    check(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut written,
        )
    })?;
    if written < size_of::<TOKEN_USER>() as u32 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut string = ptr::null_mut();
    // SAFETY: success initialized TOKEN_USER and its SID is backed by this live buffer.
    check(unsafe { ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut string) })?;
    let _allocation = Local(string.cast());
    let mut count = 0;
    // SAFETY: the SDK returns a NUL-terminated UTF-16 string on success.
    unsafe {
        while *string.add(count) != 0 {
            count += 1;
        }
        String::from_utf16(std::slice::from_raw_parts(string, count)).map_err(io::Error::other)
    }
}

enum Pipe {
    Server(NamedPipeServer),
    Client(NamedPipeClient),
}

impl Pipe {
    async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let result = match self {
                Self::Server(pipe) => {
                    pipe.readable().await?;
                    pipe.try_read(buffer)
                }
                Self::Client(pipe) => {
                    pipe.readable().await?;
                    pipe.try_read(buffer)
                }
            };
            if !result
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
            {
                return result;
            }
        }
    }

    async fn write(&self, buffer: &[u8]) -> io::Result<usize> {
        loop {
            let result = match self {
                Self::Server(pipe) => {
                    pipe.writable().await?;
                    pipe.try_write(buffer)
                }
                Self::Client(pipe) => {
                    pipe.writable().await?;
                    pipe.try_write(buffer)
                }
            };
            if !result
                .as_ref()
                .is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock)
            {
                return result;
            }
        }
    }
}

#[derive(Clone)]
pub struct Stream {
    pipe: Arc<Pipe>,
    stop: watch::Sender<bool>,
    cancel_write: watch::Sender<bool>,
    read: Option<Duration>,
    write: Duration,
}

impl Stream {
    fn new(pipe: Pipe) -> Self {
        Self {
            pipe: Arc::new(pipe),
            stop: watch::channel(false).0,
            cancel_write: watch::channel(false).0,
            read: None,
            write: super::WRITE_TIMEOUT,
        }
    }
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(self.clone())
    }
    pub fn stop_reading(&self) {
        self.stop.send_replace(true);
    }
    pub fn stop_writing(&self) {
        self.cancel_write.send_replace(true);
    }
    pub fn set_timeouts(&mut self, read: Option<Duration>, write: Duration) -> io::Result<()> {
        self.set_read_timeout(read)?;
        self.set_write_timeout(write)
    }
    pub fn set_read_timeout(&mut self, read: Option<Duration>) -> io::Result<()> {
        self.read = read;
        Ok(())
    }
    pub fn set_write_timeout(&mut self, write: Duration) -> io::Result<()> {
        self.write = write;
        Ok(())
    }
}

impl io::Read for Stream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let mut stopped = self.stop.subscribe();
        let result = runtime()?.block_on(async {
            if *stopped.borrow() {
                return Ok(0);
            }
            let read = async {
                let mut stopped = std::pin::pin!(stopped.changed());
                let mut reading = std::pin::pin!(self.pipe.read(bytes));
                poll_fn(|context| {
                    if stopped.as_mut().poll(context).is_ready() {
                        Poll::Ready(Ok(0))
                    } else {
                        reading.as_mut().poll(context)
                    }
                })
                .await
            };
            match self.read {
                Some(timeout) => tokio::time::timeout(timeout, read)
                    .await
                    .map_err(|_| io::ErrorKind::TimedOut)?,
                None => read.await,
            }
        });
        match result {
            Err(error) if disconnected(&error) => Ok(0),
            result => result,
        }
    }
}

impl io::Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = runtime()?.block_on(async {
            let mut stopped = self.cancel_write.subscribe();
            if *stopped.borrow() {
                return Err(io::ErrorKind::BrokenPipe.into());
            }
            let mut cancelled = std::pin::pin!(stopped.changed());
            let mut writing = std::pin::pin!(self.pipe.write(bytes));
            let write = poll_fn(|context| {
                if cancelled.as_mut().poll(context).is_ready() {
                    Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()))
                } else {
                    writing.as_mut().poll(context)
                }
            });
            tokio::time::timeout(self.write, write)
                .await
                .map_err(|_| io::ErrorKind::TimedOut)?
        });
        match result {
            Err(error) if disconnected(&error) => Err(io::ErrorKind::BrokenPipe.into()),
            result => result,
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn disconnected(error: &io::Error) -> bool {
    error
        .raw_os_error()
        .is_some_and(|code| [ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_NOT_CONNECTED].contains(&(code as u32)))
}

pub(super) struct Process(OwnedHandle);

impl Process {
    pub(super) fn spawn(endpoint: &super::Endpoint, mode: &str) -> io::Result<Self> {
        // The current executable path is absolute and cannot contain a quote.
        let path = endpoint.program.as_os_str().encode_wide();
        let application: Vec<u16> = path.clone().chain([0]).collect();
        let mut command: Vec<u16> = "\""
            .encode_utf16()
            .chain(path)
            .chain(format!("\" {mode}\0").encode_utf16())
            .collect();
        let environment = endpoint.explicit.then(|| {
            let mut entries: Vec<_> = std::env::vars_os()
                .filter(|(key, _)| !key.eq_ignore_ascii_case(std::ffi::OsStr::new("IBIS_CONFIG_DIR")))
                .collect();
            entries.push(("IBIS_CONFIG_DIR".into(), endpoint.config.as_os_str().to_owned()));
            entries.sort_by_cached_key(|(name, _)| name.to_string_lossy().to_uppercase());
            let mut block = Vec::new();
            for (name, value) in entries {
                block.extend(
                    name.encode_wide()
                        .chain([b'=' as u16])
                        .chain(value.encode_wide())
                        .chain([0]),
                );
            }
            block.push(0);
            block
        });
        let startup = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        // Command redirects the three standard streams but still inherits other
        // handles, including the client's original captured stdout and stderr.
        // Disable inheritance so those streams reach EOF when the client exits.
        // SAFETY: both strings are NUL-terminated and command/process are writable.
        check(unsafe {
            CreateProcessW(
                application.as_ptr(),
                command.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0,
                DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_UNICODE_ENVIRONMENT,
                environment.as_ref().map_or(ptr::null(), |block| block.as_ptr().cast()),
                ptr::null(),
                &startup,
                &mut process,
            )
        })?;
        // SAFETY: CreateProcessW returned ownership of two distinct handles.
        unsafe {
            let _thread = OwnedHandle::from_raw_handle(process.hThread);
            Ok(Self(OwnedHandle::from_raw_handle(process.hProcess)))
        }
    }

    pub(super) fn has_exited(&self) -> io::Result<bool> {
        // SAFETY: the owned process handle stays live throughout the wait.
        match unsafe { WaitForSingleObject(self.0.as_raw_handle(), 0) } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub(super) fn reap(self) {
        // Windows releases the process object after exit and the last handle closes.
        drop(self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_different_peer_sid_is_refused() {
        assert!(same_sid("S-1-5-21-1", "S-1-5-21-1").is_ok());
        assert_eq!(
            same_sid("S-1-5-21-1", "S-1-5-21-2").unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn the_pipe_accepts_the_current_sid_and_refuses_a_second_first_instance() {
        let root = tempfile::tempdir().unwrap();
        let name = Fingerprint::of_bytes(root.path().as_os_str().as_encoded_bytes());
        let address = Address::new(name.as_str(), Some(root.path())).unwrap();
        let mut listener = address.listen().unwrap();
        assert!(address.listen().is_err());
        let _client = address.connect().unwrap();
        assert!(listener.accept(Duration::from_secs(2)).unwrap().is_some());
    }
}
