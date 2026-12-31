//! Whole-file writes, with private staging and permission-preserving replacement.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A staged write. Dropping it leaves the destination alone and removes only
/// its own temporary file. Callers may check a transaction before committing.
pub struct AtomicFile {
    ordinary: Option<Permissions>,
    temporary: Temporary,
    writing: Option<Temporary>,
    path: PathBuf,
}

impl AtomicFile {
    pub fn new(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        permissions(path)?;
        let (temporary, file) = create_numbered(path, ".tmp")?;
        Self::write(path, bytes, temporary, file, None)
    }

    /// Under the writer's lock, record which numbered file is being filled.
    /// It cannot take the trade name yet: a short write isn't another save.
    ///
    /// A new file is the person's own, so it gets an ordinary save's permissions.
    pub fn editing(path: &Path, bytes: &[u8], aside: &Path) -> io::Result<Self> {
        let ordinary = match permissions(path)? {
            Some(_) => None,
            None => Some(probe(path, false)?),
        };
        let (temporary, file) = create_numbered(path, ".tmp")?;
        let mut staged = Self::write(path, bytes, temporary, file, Some(aside))?;
        staged.ordinary = ordinary;
        Ok(staged)
    }

    fn write(path: &Path, bytes: &[u8], temporary: PathBuf, file: File, aside: Option<&Path>) -> io::Result<Self> {
        let mut staged = Self {
            ordinary: None,
            temporary: Temporary::new(temporary, file),
            writing: None,
            path: path.to_path_buf(),
        };
        staged.access()?;
        if let Some(aside) = aside {
            let id = stamp(&staged.temporary.file)?;
            let number = staged
                .temporary
                .path
                .extension()
                .and_then(|s| s.to_str()?.strip_prefix("tmp-"))
                .ok_or(io::ErrorKind::InvalidInput)?;
            let mut note = aside.as_os_str().to_owned();
            note.push(format!("{WRITING}{number}-{}-{id}", bytes.len()));
            let note = PathBuf::from(note);
            let file = create_private(&note)?;
            let mut marker = Temporary::new(note, file);
            marker.expected = Some(contents(b""));
            staged.writing = Some(marker);
        }
        staged.temporary.file.write_all(bytes)?;
        staged.temporary.expected = Some(contents(bytes));
        if let Some(note) = &mut staged.writing {
            // From here even a shorter text could be someone's edit in place.
            note.file.write_all(b"+")?;
            note.expected = Some(contents(b"+"));
        }
        Ok(staged)
    }

    /// Stage a file for someone to open or share, not Ibis's own state.
    /// A new file gets an ordinary save's permissions (the umask); replacing an
    /// existing file stages privately and keeps the target's permissions.
    pub fn shared(path: &Path) -> io::Result<Self> {
        permissions(path)?;
        let staged = Self::sibling(path, Some(probe(path, false)?))?;
        staged.access()?;
        Ok(staged)
    }

    fn sibling(path: &Path, ordinary: Option<Permissions>) -> io::Result<Self> {
        sweep(path, ".ibis-export");
        let (temporary, file) = numbered(path, ".ibis-export", create_private)?;
        Ok(Self {
            ordinary,
            temporary: Temporary::new(temporary, file),
            writing: None,
            path: path.to_path_buf(),
        })
    }

    /// Stage a private copy even when this save will also create its folder.
    pub fn private_copy(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        let beside = path.parent().filter(|parent| !parent.exists()).unwrap_or(path);
        let mut staged = Self::sibling(beside, None)?;
        staged.path = path.to_owned();
        staged.temporary.file.write_all(bytes)?;
        staged.temporary.expected = Some(contents(bytes));
        Ok(staged)
    }

    /// A complete file at a destination chosen by the person.
    pub fn export(path: &Path, bytes: &[u8]) -> io::Result<Self> {
        let mut staged = Self::shared(path)?;
        staged.temporary.file.write_all(bytes)?;
        Ok(staged)
    }

    /// The staged file, to stream bytes into before [`Self::stored`].
    pub fn file_mut(&mut self) -> &mut File {
        &mut self.temporary.file
    }

    /// Wait for the disk now, before the caller's last look at the destination.
    pub fn stored(self) -> io::Result<StoredFile> {
        slow_disk(&self.path);
        self.temporary.file.sync_all()?;
        Ok(StoredFile(self))
    }

    /// Refuse a read-only target with `PermissionDenied`, even if the folder
    /// permits renaming over it. Keep an existing target's permissions.
    pub fn replace(self) -> io::Result<()> {
        self.stored()?.replace()
    }

    /// `replace` for many files in one folder, waiting for the disk together.
    /// A stop leaves each one whole, as it was or as it is to be.
    pub fn replace_all(files: Vec<Self>) -> io::Result<()> {
        let Some(last) = files.last() else { return Ok(()) };
        let path = last.path.clone();
        std::thread::scope(|scope| {
            let parts = files.chunks(files.len().div_ceil(8));
            let waits: Vec<_> = parts
                .map(|part| scope.spawn(|| part.iter().try_for_each(|file| reach_disk(&file.temporary.file))))
                .collect();
            waits
                .into_iter()
                .try_for_each(|wait| wait.join().unwrap_or_else(|_| Err(io::ErrorKind::Other.into())))
        })?;
        // On a Mac this one empties the drive's own cache, for all of them.
        last.temporary.file.sync_all()?;
        files.into_iter().try_for_each(Self::place)?;
        sync_directory(&path);
        Ok(())
    }

    /// `replace` without waiting for the disk, which can take seconds when it
    /// is busy. The new file outlives this process, but a power cut soon after
    /// can leave it blank, zeroed or cut short: the reader must expect that.
    pub fn replace_unflushed(self) -> io::Result<()> {
        self.place()
    }

    fn place(self) -> io::Result<()> {
        self.place_with(File::set_permissions, rename)
    }

    fn place_with(
        mut self,
        set: impl FnOnce(&File, Permissions) -> io::Result<()>,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<()> {
        self.prepare(set)?;
        if !self.temporary.named(&self.temporary.path) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        rename(&self.temporary.path, &self.path)?;
        self.temporary.placed = true;
        Ok(())
    }

    fn access(&self) -> io::Result<()> {
        #[cfg(any(target_os = "macos", windows))]
        if permissions(&self.path)?.is_some() {
            copy_access(&self.path, &self.temporary.file)?;
        }
        Ok(())
    }

    fn prepare(&mut self, set: impl FnOnce(&File, Permissions) -> io::Result<()>) -> io::Result<()> {
        let file = &self.temporary.file;
        if let Some(old) = permissions(&self.path)? {
            #[cfg(any(target_os = "macos", windows))]
            copy_access(&self.path, file)?;
            #[cfg(unix)]
            let existing = keep_access(&self.path, file, &old)?;
            #[cfg(not(unix))]
            let existing = old.permissions();
            set(file, existing)?;
        } else if let Some(mode) = self.ordinary.take() {
            ordinary_mode(set(file, mode))?;
        }
        Ok(())
    }

    /// [`StoredFile::create`], after waiting for the disk.
    pub fn create(self) -> io::Result<()> {
        self.stored()?.create()
    }

    /// [`Self::create`], and what `know` says of the file that took the name.
    /// It looks while the file still has a name private to this write.
    pub fn create_known<T>(self, know: impl Fn(&Path) -> io::Result<T>) -> io::Result<T> {
        self.stored()?
            .create_known(know, rename_new, |from, to| fs::hard_link(from, to))
    }
}

/// A write the disk already holds whole. Publishing it is only a rename, so
/// a save by someone else has no time to fall between the caller's last look
/// at the destination and this.
pub struct StoredFile(AtomicFile);

impl StoredFile {
    /// Open the staged bytes for the logbook while they still have this name.
    pub fn reader(&self, destination: &Path) -> io::Result<File> {
        let stage = &self.0.temporary;
        if self.0.path != destination || !stage.named(&stage.path) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let file = File::open(&stage.path)?;
        if identity(&file).is_none() || identity(&file) != identity(&stage.file) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(file)
    }

    /// Like [`AtomicFile::replace`], without waiting for the disk again.
    pub fn replace(self) -> io::Result<()> {
        let path = self.0.path.clone();
        self.0.place()?;
        sync_directory(&path);
        Ok(())
    }

    /// Replace the file only while `seen` says it holds the text last looked at.
    /// Another program can save it even between a look and a rename, so the two
    /// files trade places, and whatever comes out is looked at too. Only the
    /// text that was `seen`, or `ours`, is ever deleted. What someone else saved
    /// goes back, or stays beside the file when a second save came by then.
    /// A disk that can't trade two names gives them one after the other.
    ///
    /// The write waits under the name `aside`, for [`settle_aside`] after a stop.
    pub fn replace_only(
        self,
        aside: &Path,
        seen: impl Fn(&Path) -> bool,
        ours: impl Fn(&Path) -> bool,
    ) -> io::Result<Replaced> {
        self.replace_only_with(aside, seen, ours, trade)
    }

    fn replace_only_with(
        mut self,
        aside: &Path,
        seen: impl Fn(&Path) -> bool,
        ours: impl Fn(&Path) -> bool,
        trade: impl Fn(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<Replaced> {
        let path = self.0.path.clone();
        if has_other_name(&path)? || !self.0.temporary.matches(&self.0.temporary.path) {
            return Ok(Replaced::No);
        }
        self.0.prepare(File::set_permissions)?;
        let stage = &mut self.0.temporary;
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        keep_attributes(&path, &stage.file);
        if stage.path != aside {
            folder_after(rename_new(&stage.path, aside), &stage.path, aside)?;
            stage.path = aside.to_path_buf();
        }
        #[cfg(windows)]
        {
            // ReplaceFile needs the writer closed. Keep a handle with no access rights.
            let handle = crate::checked_file::windows_file(aside, false)?;
            if identity(&handle) != identity(&stage.file) {
                return Ok(Replaced::No);
            }
            stage.file = handle;
        }
        let ready = || -> io::Result<bool> {
            Ok(seen(&path)
                && !has_other_name(&path)?
                && stage.matches(aside)
                && (stage.expected.is_some() || ours(aside)))
        };
        if !ready()? {
            return Ok(Replaced::No);
        }
        match trade(aside, &path) {
            Err(error) if unsupported(&error) => {
                if !ready()? {
                    return Ok(Replaced::No);
                }
                trade_with(aside, &path, one_by_one)?;
            }
            result => result?,
        }
        stage.placed = true;
        end_trade(aside, &path, seen, ours, Some(stage), or_one_by_one(trade), let_go)
    }

    /// The name it is for.
    pub fn target(&self) -> &Path {
        &self.0.path
    }

    /// Where the file can be identified before it takes its final name.
    pub fn staged_path(&self) -> &Path {
        &self.0.temporary.path
    }

    /// Publish this very file or fail. A copy would have another identity.
    pub fn create_original(self) -> io::Result<()> {
        self.publish_with(
            rename_new,
            |from, to| fs::hard_link(from, to),
            |_, _| Err(io::ErrorKind::Unsupported.into()),
        )
        .map(|_| ())
    }

    /// Take a free name without replacing a file that appears during the write.
    /// The file appears whole or not at all: a no-replace rename where the
    /// system has one, else a hard link. Many USB sticks have neither: there
    /// the name is taken first, empty, and then filled.
    pub fn create(self) -> io::Result<()> {
        self.create_with(rename_new, |from, to| fs::hard_link(from, to))
            .map(|_| ())
    }

    fn create_known<T>(
        self,
        know: impl Fn(&Path) -> io::Result<T>,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
        link: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<T> {
        let path = self.0.path.clone();
        let known = know(&self.0.temporary.path)?;
        if self.create_with(rename, link)? {
            return Ok(known);
        }
        know(&path).inspect_err(|_| drop(fs::remove_file(&path)))
    }

    fn create_with(
        self,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
        link: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<bool> {
        self.publish_with(rename, link, copy_new)
    }

    /// Whether the staged file itself took the name, and not a copy of it.
    fn publish_with(
        self,
        rename: impl FnOnce(&Path, &Path) -> io::Result<()>,
        link: impl FnOnce(&Path, &Path) -> io::Result<()>,
        copy: impl FnOnce(&Path, &Path) -> io::Result<()>,
    ) -> io::Result<bool> {
        let AtomicFile {
            ordinary,
            mut temporary,
            writing: _writing,
            path,
        } = self.0;
        if let Some(mode) = ordinary {
            ordinary_mode(temporary.file.set_permissions(mode))?;
        }
        let (from, to) = (temporary.path.as_path(), path.as_path());
        if !temporary.named(from) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut itself = true;
        match rename(from, to) {
            Ok(()) => temporary.placed = true,
            Err(error) if !unsupported(&error) => return Err(error),
            // The temporary name drops after the link succeeds.
            Err(_) => match link(from, to) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(error),
                Err(_) => {
                    copy(from, to)?;
                    itself = false;
                }
            },
        }
        sync_directory(&path);
        Ok(itself)
    }
}

/// What became of [`StoredFile::replace_only`].
#[derive(Debug, PartialEq, Eq)]
pub enum Replaced {
    Yes,
    /// The new text has the name. The old file is still under `aside`: the system
    /// didn't say in time whether a program has it open and could save into it.
    Unsure,
    /// The trade was reversed because another program still has the original open.
    Open,
    /// Someone saved the file, and it is as they left it.
    No,
    /// Two saves came at once. One has the name, and the other this one.
    Kept(PathBuf),
}

/// The trade name followed by this records a write still at a numbered name.
pub const WRITING: &str = ".writing-";

fn stamp(file: &File) -> io::Result<String> {
    let (volume, index) = identity(file).ok_or(io::ErrorKind::Unsupported)?;
    // A deleted file's number can be used again.
    let born = file
        .metadata()?
        .created()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |age| age.as_nanos());
    Ok(format!("{volume:x}-{index:x}-{born:x}"))
}

/// Only the next writer may put away an interrupted stage. A different file
/// under that name belongs to someone else, even if its text is the same.
pub fn settle_writing(note: &Path, path: &Path, ours: impl Fn(&Path) -> bool) -> io::Result<()> {
    let Some((number, rest)) = note
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|name| name.split_once(WRITING)?.1.split_once('-'))
    else {
        return Ok(());
    };
    let Some((size, id)) = rest.split_once('-') else {
        return Ok(());
    };
    let (Ok(number @ 1..=1000), Ok(size)) = (number.parse::<u16>(), size.parse::<u64>()) else {
        return Ok(());
    };
    let metadata = fs::symlink_metadata(note)?;
    if !metadata.is_file() || metadata.len() > 1 {
        return Ok(());
    }
    let mut marker = Temporary::new(note.to_owned(), File::open(note)?);
    // Keep the record if the drive disappears during cleanup.
    marker.placed = true;
    marker.expected = Some(contents(if metadata.len() == 0 { b"" } else { b"+" }));
    if !marker.matches(note) {
        return Ok(());
    }
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".tmp-{number}"));
    let name = PathBuf::from(name);
    match fs::symlink_metadata(&name) {
        Ok(m) if m.is_file() => {
            let file = File::open(&name)?;
            if stamp(&file)? == id && (ours(&name) || (metadata.len() == 0 && file.metadata()?.len() < size)) {
                Temporary::new(name, file).discard()?;
            }
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    marker.discard()
}

/// What the end of a name beside `aside` can be, see [`settle_aside`].
pub const OLD: &str = ".old";

/// After a stop: end what a [`StoredFile::replace_only`] of `path` left under
/// the name `aside`, or that name with [`OLD`]. `No` when it left nothing.
pub fn settle_aside(
    aside: &Path,
    path: &Path,
    seen: impl Fn(&Path) -> bool,
    ours: impl Fn(&Path) -> bool,
) -> io::Result<Replaced> {
    if let Some(kept) = end_half_trade(aside, path)? {
        if ours(aside) {
            fs::remove_file(aside)?;
        }
        return Ok(Replaced::Kept(kept));
    }
    if !aside.try_exists()? {
        return Ok(Replaced::No);
    }
    fs::metadata(path)?;
    if ours(aside) {
        // It never got the name.
        fs::remove_file(aside)?;
        return Ok(Replaced::No);
    }
    end_trade(aside, path, seen, ours, None, or_one_by_one(trade), let_go)
}

/// Whether another program can still write to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InUse {
    No,
    Yes,
    /// The system didn't answer in time.
    Unknown,
}

/// How long a save waits for the system's answer. Without one it still goes
/// ahead, so nobody has to wait long.
#[cfg(all(target_os = "macos", not(test)))]
const ANSWER: Duration = Duration::from_millis(300);
/// The tests here ask what the answer leads to, on a Mac that is busy too.
#[cfg(test)]
const ANSWER: Duration = Duration::from_secs(60);

/// macOS looks through every open file of every program: a second and more with
/// many programs open, and a minute while one of them waits for a slow network
/// drive. It has no question about one file alone (a lease is refused to all but
/// Apple's programs). Nobody waits that long, and while one question hangs the
/// next gets no thread of its own.
#[cfg(any(target_os = "macos", test))]
fn in_time(limit: Duration, ask: impl FnOnce() -> bool + Send + 'static) -> InUse {
    use std::sync::{Mutex, PoisonError, mpsc};
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let asked = || ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    let until = Instant::now() + limit;
    loop {
        let mut running = asked();
        match *running {
            None => {
                *running = Some(Instant::now());
                break;
            }
            Some(since) if since.elapsed() >= limit || Instant::now() >= until => return InUse::Unknown,
            Some(_) => {}
        }
        drop(running);
        std::thread::sleep(Duration::from_millis(5));
    }
    struct Answered;
    impl Drop for Answered {
        fn drop(&mut self) {
            *ASKED.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }
    let (tell, answer) = mpsc::sync_channel(1);
    let done = Answered;
    let asking = std::thread::Builder::new().name("file-in-use".into()).spawn(move || {
        let done = done;
        let idle = ask();
        drop(done);
        let _ = tell.send(idle);
    });
    if asking.is_err() {
        return InUse::Unknown;
    }
    match answer.recv_timeout(until.saturating_duration_since(Instant::now())) {
        Ok(true) => InUse::No,
        Ok(false) => InUse::Yes,
        Err(_) => InUse::Unknown,
    }
}

/// Whether another program holds the file at `path`, so that `error` ends once
/// it lets go. Windows answers a rename over such a file with "access denied",
/// as for a file one may not write, so the file itself is asked.
pub fn held_elsewhere(path: &Path, error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
        use windows_sys::Win32::Storage::FileSystem::{DELETE, FILE_GENERIC_READ};
        let says = |error: &io::Error| {
            let code = error.raw_os_error().map(i32::cast_unsigned);
            matches!(code, Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION))
        };
        let mut open = File::options();
        // Everything is shared, so only another program's own limits can refuse.
        open.access_mode(DELETE | FILE_GENERIC_READ).share_mode(7);
        says(error) || open.open(path).is_err_and(|error| says(&error))
    }
    #[cfg(not(windows))]
    {
        let _ = (path, error);
        false
    }
}

/// Once the old file has lost its public name, an earlier writer may
/// still hold it open. Never unlink its last name under that writer.
pub fn open_elsewhere(path: &Path) -> InUse {
    #[cfg(target_os = "macos")]
    {
        let path = path.to_owned();
        in_time(ANSWER, move || idle(&path))
    }
    // Linux and Windows are asked about this one file only.
    #[cfg(not(target_os = "macos"))]
    if idle(path) { InUse::No } else { InUse::Yes }
}

/// macOS counts a reader as a possible writer too, so a brief read gets time to end.
fn let_go(path: &Path) -> InUse {
    let until = Instant::now() + Duration::from_millis(300);
    let mut answer = open_elsewhere(path);
    while cfg!(target_os = "macos") && answer == InUse::Yes && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
        // Once a handle is known to be open, only an explicit all-clear
        // can supersede that answer. A timed-out retry proves nothing.
        let next = open_elsewhere(path);
        if next == InUse::Unknown {
            break;
        }
        answer = next;
    }
    answer
}

/// `ibis` started with this and a path answers for that file, and ends.
pub const ASK_ARGUMENT: &str = "__file_idle";

/// Set by `ibis` itself, the only program that knows [`ASK_ARGUMENT`].
#[cfg(target_os = "macos")]
static ASKS_IN_CHILD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From now on another process asks macOS about open files. A process can't end,
/// not even when killed, while macOS holds its question back for a slow drive.
#[cfg(target_os = "macos")]
pub fn ask_in_child() {
    ASKS_IN_CHILD.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The exit codes of the child: no other program ends with them by accident.
pub const IDLE: u8 = 86;
const OPEN: u8 = 87;

/// What `ibis` with [`ASK_ARGUMENT`] ends with.
pub fn answer_idle(path: &Path) -> u8 {
    if idle_here(path) { IDLE } else { OPEN }
}

/// Whether nobody can still write to the file, however long the answer takes.
pub fn idle(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    if ASKS_IN_CHILD.load(std::sync::atomic::Ordering::Relaxed)
        && let Ok(ibis) = std::env::current_exe()
    {
        use std::process::{Command, Stdio};
        let mut child = Command::new(ibis);
        child.arg(ASK_ARGUMENT).arg(path);
        child.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let code = child.status().ok().and_then(|status| status.code());
        if code == Some(IDLE.into()) || code == Some(OPEN.into()) {
            return code == Some(IDLE.into());
        }
    }
    idle_here(path)
}

fn idle_here(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
        File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .open(path)
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CString, c_char, c_void};
        use std::os::unix::ffi::OsStrExt;
        const ALL: u32 = 1;
        const EXCLUDE_EVTONLY: u32 = 2;
        #[allow(unsafe_code)]
        unsafe extern "C" {
            fn proc_listpidspath(
                kind: u32,
                info: u32,
                path: *const c_char,
                flags: u32,
                buffer: *mut c_void,
                size: i32,
            ) -> i32;
        }
        let Ok(name) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let mut pid = 0i32;
        // SAFETY: the name is terminated. Ask only whether there is one
        // ordinary open handle at this path and discard the number.
        #[allow(unsafe_code)]
        unsafe {
            proc_listpidspath(
                ALL,
                0,
                name.as_ptr(),
                EXCLUDE_EVTONLY,
                std::ptr::from_mut(&mut pid).cast(),
                4,
            ) == 0
        }
    }
    #[cfg(target_os = "linux")]
    {
        use nix::libc::{F_RDLCK, F_SETLEASE, SIGURG, fcntl};
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;
        let Ok(file) = File::options()
            .read(true)
            .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
            .open(path)
        else {
            return false;
        };
        // SAFETY: the lease belongs to this descriptor until it closes
        // here. A break request must not send SIGIO to the app.
        #[allow(unsafe_code)]
        unsafe {
            const SET_SIGNAL: i32 = 10;
            if fcntl(file.as_raw_fd(), SET_SIGNAL, SIGURG) == 0 && fcntl(file.as_raw_fd(), F_SETLEASE, F_RDLCK) == 0 {
                return true;
            }
        }
        // Linux says who writes only of one's own files, and many network
        // drives never do. A colleague's file must still be editable: there a
        // save still under way shows by its size or time.
        let refused = io::Error::last_os_error().raw_os_error();
        let written = || file.metadata().and_then(|m| Ok((m.len(), m.modified()?))).ok();
        let before = written();
        refused != Some(nix::libc::EAGAIN) && {
            std::thread::sleep(std::time::Duration::from_millis(100));
            before.is_some() && before == written()
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = path;
        false
    }
}

/// Look at what came `out` of the trade with `path`.
fn end_trade(
    out: &Path,
    path: &Path,
    seen: impl Fn(&Path) -> bool,
    ours: impl Fn(&Path) -> bool,
    stage: Option<&Temporary>,
    trade: impl Fn(&Path, &Path) -> io::Result<()>,
    ask: impl FnOnce(&Path) -> InUse,
) -> io::Result<Replaced> {
    let installed = ours(path);
    let open = ask(out);
    let old = open != InUse::Yes && seen(out);
    let named = |name: &Path| stage.is_none_or(|stage| stage.named(name));
    // After a stop, another text at `path` is a save made since, and stays.
    let replaced = if old && (stage.is_none() || installed && named(path)) {
        if open == InUse::Unknown {
            Replaced::Unsure
        } else {
            fs::remove_file(out)?;
            Replaced::Yes
        }
    } else {
        // Even the staged name can have changed just before the trade.
        let back = stage.is_some() || installed;
        if back {
            trade(out, path)?;
        }
        if back && ours(out) && named(out) {
            fs::remove_file(out)?;
            if open == InUse::Yes {
                Replaced::Open
            } else {
                Replaced::No
            }
        } else {
            Replaced::Kept(keep_beside(out, path)?)
        }
    };
    sync_directory(path);
    Ok(replaced)
}

/// Give a save of `path` that lost its name another one beside it.
pub fn keep_beside(save: &Path, path: &Path) -> io::Result<PathBuf> {
    let stem = path.file_stem().ok_or(io::ErrorKind::InvalidInput)?;
    for number in 1..=1000 {
        let mut name = stem.to_owned();
        name.push(format!(" (other save {number})"));
        if let Some(extension) = path.extension() {
            name.push(".");
            name.push(extension);
        }
        let to = path.with_file_name(name);
        match folder_after(rename_new(save, &to), save, &to) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            done => {
                done?;
                sync_directory(path);
                return Ok(to);
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// A staged directory beside `destination`, with an ordinary folder's
/// permissions (the umask). Dropping it before publication removes it.
pub struct StagedDir {
    staged: PathBuf,
    destination: PathBuf,
    ordinary: Permissions,
    placed: bool,
}

impl StagedDir {
    pub fn new(destination: &Path) -> io::Result<Self> {
        let ordinary = probe(destination, true)?;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(false); // An existing directory must never count as our new stage.
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        sweep(destination, ".ibis-stage");
        let (staged, ()) = numbered(destination, ".ibis-stage", |path| builder.create(path))?;
        Ok(Self {
            ordinary,
            staged,
            destination: destination.to_owned(),
            placed: false,
        })
    }

    pub fn path(&self) -> &Path {
        &self.staged
    }

    /// Publish the staged directory without replacing an existing entry.
    pub fn create(mut self) -> io::Result<()> {
        ordinary_mode(fs::set_permissions(&self.staged, self.ordinary.clone()))?;
        let place = || {
            folder_after(
                rename_new(&self.staged, &self.destination),
                &self.staged,
                &self.destination,
            )
        };
        while_held(HELD_BRIEFLY, place)?;
        self.placed = true;
        sync_directory(&self.destination);
        Ok(())
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        if self.placed {
            return;
        }
        let staged = std::mem::take(&mut self.staged);
        if fs::remove_dir_all(&staged).as_ref().is_err_and(held) {
            // Whoever holds a file may take longer than a person should wait for the answer.
            std::thread::spawn(move || while_held(HELD_LONG, || fs::remove_dir_all(&staged)));
        }
    }
}

const HELD_BRIEFLY: Duration = Duration::from_secs(3);
const HELD_LONG: Duration = Duration::from_secs(120);

/// Whether another program has a file open here. On Windows that keeps a
/// folder from moving or going, and a cloud service or a virus scanner opens
/// every new file for a moment.
fn held(error: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION, ERROR_DIR_NOT_EMPTY
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33 | 145))
}

/// Tries `step` again while another program holds a file, for at most `patience`.
fn while_held<T>(patience: Duration, mut step: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let since = Instant::now();
    loop {
        match step() {
            Err(error) if held(&error) && since.elapsed() < patience => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Give the file `from` the name `to` in the same file system, unless
/// something has that name: then it stays, with `AlreadyExists`. A disk that
/// has no such rename, as some USB sticks and network drives, refuses with
/// `Unsupported`: an ordinary one could take the place of a file that came
/// since the last look.
pub fn rename_free(from: &Path, to: &Path) -> io::Result<()> {
    exclusive_only(rename_new(from, to))
}

fn exclusive_only(renamed: io::Result<()>) -> io::Result<()> {
    renamed.map_err(|error| {
        if unsupported(&error) {
            io::ErrorKind::Unsupported.into()
        } else {
            error
        }
    })
}

/// A folder on a disk without that rename gets a last look and an ordinary
/// one, which never replaces a file nor a folder with something in it.
fn folder_after(renamed: io::Result<()>, from: &Path, to: &Path) -> io::Result<()> {
    match renamed {
        Err(error) if unsupported(&error) => match fs::symlink_metadata(to) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
            Err(error) => Err(error),
            Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        },
        done => done,
    }
}

/// Copy `from` to the name `to`, which only this call can have made: a taken
/// name refuses. A copy that fails gives the name back.
fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = File::open(from)?;
    // Keep private stages private even while filling the fallback copy.
    let mut copy = create_private(to)?;
    let filled = io::copy(&mut source, &mut copy)
        .and_then(|_| ordinary_mode(copy.set_permissions(source.metadata()?.permissions())))
        .and_then(|()| copy.sync_all());
    drop(copy);
    filled.inspect_err(|_| drop(fs::remove_file(to)))
}

/// Without the flag to replace, Windows refuses a name that is taken.
#[cfg(windows)]
#[allow(unsafe_code)]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let [from, to] = [from, to].map(|path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>());
    // SAFETY: both paths are NUL-terminated and outlive the call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A rename that refuses an existing destination, through the system call
/// that guarantees it.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

fn rename(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)
}

/// Two files take each other's name in one step.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn trade(one: &Path, other: &Path) -> io::Result<()> {
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    Ok(renameat_with(CWD, one, CWD, other, RenameFlags::EXCHANGE)?)
}

/// Windows trades no names, but it gives what it replaces a name.
#[cfg(windows)]
fn trade(one: &Path, other: &Path) -> io::Result<()> {
    trade_with(one, other, replace_keeping)
}

/// `to` gets the file `from`, and what was there the name `old`.
#[cfg(windows)]
#[allow(unsafe_code)]
fn replace_keeping(from: &Path, to: &Path, old: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED};
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let flags = if has_lists(to)? {
        0
    } else {
        windows_sys::Win32::Storage::FileSystem::REPLACEFILE_IGNORE_ACL_ERRORS
    };
    let [from, to, old] = [from, to, old].map(|path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>());
    let none = std::ptr::null();
    // SAFETY: the paths are NUL-terminated and outlive the call, and the last two must be null.
    if unsafe { ReplaceFileW(to.as_ptr(), from.as_ptr(), old.as_ptr(), flags, none, none) } != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    let lacks = [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED].map(|code| Some(code.cast_signed()));
    Err(match lacks.contains(&error.raw_os_error()) {
        true => io::ErrorKind::Unsupported.into(),
        false => error,
    })
}

/// The same where a disk can't: what was at `to` keeps a name all the time.
fn one_by_one(from: &Path, to: &Path, old: &Path) -> io::Result<()> {
    folder_after(rename_new(to, old), to, old)?;
    folder_after(rename_new(from, to), from, to)
}

fn or_one_by_one(trade: impl Fn(&Path, &Path) -> io::Result<()>) -> impl Fn(&Path, &Path) -> io::Result<()> {
    move |one, other| match trade(one, other) {
        // Windows won't put a file in place while a program still writes to it,
        // but it can be renamed. Without this its later saves miss the name.
        Err(error) if unsupported(&error) || in_use(&error) => trade_with(one, other, one_by_one),
        done => done,
    }
}

fn trade_with(one: &Path, other: &Path, replace: impl FnOnce(&Path, &Path, &Path) -> io::Result<()>) -> io::Result<()> {
    let old = between(one);
    // The replacement would delete a file of that name.
    if old.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let replaced = replace(one, other, &old);
    // It can fail or stop halfway, with no file under the name.
    end_half_trade(one, other)?;
    replaced
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn trade(_one: &Path, _other: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// What the file that `aside` replaces is called until it is `aside` itself.
fn between(aside: &Path) -> PathBuf {
    let mut name = aside.as_os_str().to_owned();
    name.push(OLD);
    name.into()
}

/// Give the old file the name that is free: its own, or else `aside`. When
/// neither is, someone saved meanwhile, and it gets one beside theirs.
fn end_half_trade(aside: &Path, path: &Path) -> io::Result<Option<PathBuf>> {
    let old = between(aside);
    if !old.try_exists()? {
        return Ok(None);
    }
    for free in [path, aside] {
        match folder_after(rename_new(&old, free), &old, free) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            done => return done.map(|()| None),
        }
    }
    keep_beside(&old, path).map(Some)
}

/// std has no no-replace rename here; a hard link stands in.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn rename_new(_from: &Path, _to: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn in_use(error: &io::Error) -> bool {
    #[cfg(windows)]
    let code = Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION.cast_signed());
    #[cfg(not(windows))]
    let code = None;
    code.is_some() && error.raw_os_error() == code
}

/// The kernel or file system lacks the no-replace flag: Linux gives `EINVAL`
/// or `ENOSYS`, macOS `ENOTSUP`.
fn unsupported(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput)
}

struct Temporary {
    path: PathBuf,
    file: File,
    expected: Option<(u64, u64)>,
    placed: bool,
}

fn contents(bytes: &[u8]) -> (u64, u64) {
    use std::hash::{DefaultHasher, Hasher};
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    (bytes.len() as u64, hash.finish())
}

#[cfg(unix)]
fn identity(file: &File) -> Option<(u64, u128)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    Some((metadata.dev(), metadata.ino().into()))
}

#[cfg(windows)]
use crate::checked_file::windows_identity as identity;

impl Temporary {
    fn new(path: PathBuf, file: File) -> Self {
        Self {
            path,
            file,
            expected: None,
            placed: false,
        }
    }

    fn named(&self, path: &Path) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            fs::symlink_metadata(path)
                .is_ok_and(|m| m.is_file() && identity(&self.file) == Some((m.dev(), m.ino().into())))
        }
        #[cfg(windows)]
        {
            let other = crate::checked_file::windows_file(path, false);
            identity(&self.file).is_some_and(|id| other.is_ok_and(|file| identity(&file) == Some(id)))
        }
    }

    fn matches(&self, path: &Path) -> bool {
        use std::io::Read;
        self.named(path)
            && self.expected.is_none_or(|expected| {
                let mut bytes = Vec::new();
                File::open(path)
                    .and_then(|file| file.take(expected.0 + 1).read_to_end(&mut bytes))
                    .is_ok()
                    && contents(&bytes) == expected
                    && self.named(path)
            })
    }

    fn discard(&mut self) -> io::Result<()> {
        self.placed = true;
        if self.matches(&self.path) {
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.placed {
            let _ = self.discard();
        }
    }
}

/// Replacing just one name would leave the others showing an older text.
pub fn has_other_name(path: &Path) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(fs::metadata(path)?.nlink() > 1)
    }
    #[cfg(windows)]
    {
        crate::paths::one_link(path).map(|one| !one)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn keep_attributes(path: &Path, file: &File) {
    use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, flistxattr, flistxattr_query, fsetxattr};
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(old) = File::options()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
    else {
        return;
    };
    let Ok(size) = flistxattr_query(&old) else { return };
    let mut names = vec![0; size.max(1)];
    let Ok(count) = flistxattr(&old, &mut names) else {
        return;
    };
    for name in names[..count].split(|&b| b == 0).filter(|name| !name.is_empty()) {
        #[cfg(target_os = "linux")]
        if !name.starts_with(b"user.") || matches!(name, b"user.xdg.origin.url" | b"user.xdg.referrer.url") {
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(
            name,
            b"com.apple.quarantine"
                | b"com.apple.provenance"
                | b"com.apple.ResourceFork"
                | b"com.apple.decmpfs"
                | b"com.apple.macl"
                | b"com.apple.metadata:kMDItemWhereFroms"
                | b"com.apple.metadata:kMDItemDownloadedDate"
        ) || name.starts_with(b"com.apple.lastuseddate")
            || name.starts_with(b"com.apple.cs.")
        {
            continue;
        }
        let Ok(size) = fgetxattr_query(&old, name) else {
            continue;
        };
        let mut value = vec![0; size.max(1)];
        if let Ok(count) = fgetxattr(&old, name, &mut value) {
            let _ = fsetxattr(file, name, &value[..count], XattrFlags::empty());
        }
    }
}

fn permissions(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.permissions().readonly() => Err(io::ErrorKind::PermissionDenied.into()),
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => Err(io::ErrorKind::InvalidInput.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Give a replacement the old file's group and access list, and say its mode.
#[cfg(unix)]
fn keep_access(path: &Path, file: &File, old: &fs::Metadata) -> io::Result<Permissions> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, fchown};
    let new = file.metadata()?;
    let grouped = new.gid() == old.gid() || fchown(file, None, Some(old.gid())).is_ok();
    let owner = (new.uid() != old.uid()).then_some(old.uid());
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    if owner.is_some() {
        fchown(file, owner, None)?;
    }
    let mode = old.permissions().mode();
    #[cfg(target_os = "macos")]
    if owner.is_some() {
        return Ok(Permissions::from_mode(access(0o600 | mode & 0o077, grouped)));
    }
    #[cfg(target_os = "linux")]
    if let Some(mode) = keep_access_list(path, file, mode, grouped, owner)? {
        return Ok(Permissions::from_mode(mode));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = path;
    Ok(Permissions::from_mode(access(mode, grouped)))
}

/// Where the group could not be kept, everyone outside the new one,
/// the old one's members too, gets what both had.
#[cfg(unix)]
fn access(mode: u32, grouped: bool) -> u32 {
    if grouped {
        return mode;
    }
    let both = mode & (mode >> 3) & 0o007;
    mode & !0o077 | both << 3 | both
}

/// The mode's group bits are the mask for everyone named in the list.
#[cfg(target_os = "linux")]
fn keep_access_list(path: &Path, file: &File, mode: u32, grouped: bool, owner: Option<u32>) -> io::Result<Option<u32>> {
    use rustix::fs::{XattrFlags, fremovexattr, fsetxattr, getxattr};
    use rustix::io::Errno;
    const LIST: &str = "system.posix_acl_access";
    let mut list = vec![0; 64 * 1024];
    match getxattr(path, LIST, &mut list) {
        Ok(size) => list.truncate(size),
        Err(Errno::NODATA | Errno::OPNOTSUPP) if owner.is_none() => {
            return match fremovexattr(file, LIST) {
                Ok(()) | Err(Errno::NODATA | Errno::OPNOTSUPP) => Ok(None),
                Err(error) => Err(error.into()),
            };
        }
        Err(Errno::OPNOTSUPP) => {
            // No lists on this drive. Keep the owner if their access would shrink.
            let kept = access(mode, grouped);
            let rights = kept >> 6 & 7;
            if rights & (kept >> 3) & kept != rights {
                std::os::unix::fs::fchown(file, owner, None)?;
            }
            return Ok(None);
        }
        Err(Errno::NODATA) => {
            let group = (mode >> 3 & 7) as u16;
            list = access_list(&[
                (1, (mode >> 6 & 7) as u16, u32::MAX),
                (4, group, u32::MAX),
                (16, group, u32::MAX),
                (32, (mode & 7) as u16, u32::MAX),
            ]);
        }
        Err(error) => return Err(error.into()),
    }
    let mut mode = mode;
    let mask = (mode >> 3 & 7) as u16;
    let mut entries: Vec<_> = list
        .get(4..)
        .ok_or(io::ErrorKind::InvalidData)?
        .as_chunks::<8>()
        .0
        .iter()
        .map(|e| {
            let tag = u16::from_le_bytes([e[0], e[1]]);
            let may = u16::from_le_bytes([e[2], e[3]]);
            let id = u32::from_le_bytes([e[4], e[5], e[6], e[7]]);
            (tag, may, id)
        })
        .collect();
    let rights = (mode >> 6 & 7) as u16;
    let mut others = (mode & 7) as u16;
    for (tag, may, _) in &mut entries {
        if owner.is_some() {
            // Widening the mask must not revive an old grant.
            match *tag {
                1 => *may = 6,
                2 | 4 | 8 => *may &= mask,
                16 => *may |= rights,
                _ => {}
            }
        }
        if !grouped {
            if *tag == 4 {
                others &= *may & mask;
                *may = 0;
            } else if *tag == 32 {
                *may = others;
            }
        }
    }
    mode = mode & !7 | u32::from(others);
    if let Some(uid) = owner {
        entries.retain(|&(tag, _, id)| tag != 2 || id != uid);
        entries.push((2, rights, uid));
        entries.sort_unstable_by_key(|&(tag, _, id)| (tag, id));
        mode = 0o600 | (u32::from(mask | rights) << 3) | u32::from(others);
    }
    fsetxattr(file, LIST, &access_list(&entries), XattrFlags::empty())?;
    Ok(Some(mode))
}

/// A list is a version, then a tag, what it may do and an id for each entry.
#[cfg(target_os = "linux")]
fn access_list(entries: &[(u16, u16, u32)]) -> Vec<u8> {
    let mut list = 2u32.to_le_bytes().to_vec();
    for (tag, may, id) in entries {
        list.extend([tag.to_le_bytes(), may.to_le_bytes()].concat());
        list.extend(id.to_le_bytes());
    }
    list
}

/// Copy the complete list, including inherited entries. An empty one
/// clears grants made by the staging directory.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn copy_access(path: &Path, file: &File) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    unsafe extern "C" {
        fn mbr_uid_to_uuid(uid: u32, uuid: *mut u8) -> i32;
    }
    let old = File::options()
        .read(true)
        .custom_flags(nix::libc::O_NONBLOCK)
        .open(path)?;
    let meta = old.metadata()?;
    let owner = if meta.uid() == file.metadata()?.uid() {
        None
    } else {
        let mut uuid = [0; 16];
        // SAFETY: uuid has room for all sixteen bytes.
        let error = unsafe { mbr_uid_to_uuid(meta.uid(), uuid.as_mut_ptr()) };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error));
        }
        Some((uuid, meta.mode()))
    };
    mac_access(&old, file, owner)
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn mac_access(old: &File, file: &File, owner: Option<([u8; 16], u32)>) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::fd::AsRawFd;
    type Acl = *mut c_void;
    unsafe extern "C" {
        fn acl_get_fd(fd: i32) -> Acl;
        fn acl_init(count: i32) -> Acl;
        fn acl_set_fd(fd: i32, acl: Acl) -> i32;
        fn acl_free(acl: Acl) -> i32;
        fn acl_create_entry(acl: *mut Acl, entry: *mut Acl) -> i32;
        fn acl_set_tag_type(entry: Acl, tag: i32) -> i32;
        fn acl_set_qualifier(entry: Acl, qualifier: *const u8) -> i32;
        fn acl_set_permset_mask_np(entry: Acl, mask: u64) -> i32;
    }
    let get = |file: &File| {
        // SAFETY: the descriptor stays open through this call.
        let list = unsafe { acl_get_fd(file.as_raw_fd()) };
        if list.is_null() {
            let error = io::Error::last_os_error();
            if !matches!(error.raw_os_error(), Some(nix::libc::ENOENT | nix::libc::ENOTSUP)) {
                return Err(error);
            }
        }
        Ok(list)
    };
    let mut list = get(old)?;
    // SAFETY: both descriptors stay open. Each allocated list is freed
    // once and the entry belongs to its list throughout.
    unsafe {
        if list.is_null() {
            if owner.is_none() {
                let inherited = get(file)?;
                if inherited.is_null() {
                    // No list to set or to clear, also on exFAT.
                    return Ok(());
                }
                acl_free(inherited);
            }
            list = acl_init(1);
            if list.is_null() {
                return Err(io::Error::last_os_error());
            }
        }
        let result = (|| {
            if let Some((uuid, mode)) = owner {
                const ALLOW: i32 = 1;
                let mut entry = std::ptr::null_mut();
                let mut rights = 0;
                if mode & 0o400 != 0 {
                    rights |= 1 << 1;
                }
                if mode & 0o200 != 0 {
                    rights |= (1 << 2) | (1 << 5);
                }
                if mode & 0o100 != 0 {
                    rights |= 1 << 3;
                }
                // Append after the original denials so they still take precedence.
                if acl_create_entry(&mut list, &mut entry) != 0
                    || acl_set_tag_type(entry, ALLOW) != 0
                    || acl_set_qualifier(entry, uuid.as_ptr()) != 0
                    || acl_set_permset_mask_np(entry, rights) != 0
                {
                    return Err(io::Error::last_os_error());
                }
            }
            if acl_set_fd(file.as_raw_fd(), list) != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })();
        acl_free(list);
        result
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn has_lists(path: &Path) -> io::Result<bool> {
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    const FILE_PERSISTENT_ACLS: u32 = 8;
    let file = File::open(path)?;
    let mut flags = 0;
    // SAFETY: flags is the only requested output and the handle stays open.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(flags & FILE_PERSISTENT_ACLS != 0)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn copy_access(path: &Path, file: &File) -> io::Result<()> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use std::ptr::null_mut;
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, PROTECTED_DACL_SECURITY_INFORMATION,
            SE_DACL_PROTECTED, SetKernelObjectSecurity, UNPROTECTED_DACL_SECURITY_INFORMATION,
        },
        Storage::FileSystem::READ_CONTROL,
    };
    if !has_lists(path)? {
        return Ok(());
    }
    let old = File::options().access_mode(READ_CONTROL).open(path)?;
    let mut descriptor = null_mut();
    // SAFETY: both handles stay open and the list lives in the descriptor
    // returned by GetSecurityInfo until LocalFree below.
    unsafe {
        let error = GetSecurityInfo(
            old.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        );
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error.cast_signed()));
        }
        // Copy the descriptor directly. Rebuilding the list as protected
        // would turn inherited grants into permanent ones.
        let mut control = 0;
        let mut revision = 0;
        let result = if GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) == 0 {
            Err(io::Error::last_os_error())
        } else {
            let inheritance = if control & SE_DACL_PROTECTED == 0 {
                UNPROTECTED_DACL_SECURITY_INFORMATION
            } else {
                PROTECTED_DACL_SECURITY_INFORMATION
            };
            if SetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION | inheritance,
                descriptor,
            ) == 0
            {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        LocalFree(descriptor);
        result
    }
}

/// Create a new file with Unix mode 0600 and otherwise default security.
/// Refuse every existing entry.
pub fn create_private(path: &Path) -> io::Result<File> {
    let mut options = private_options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{Foundation::GENERIC_WRITE, Storage::FileSystem::WRITE_DAC};
        options.access_mode(GENERIC_WRITE | WRITE_DAC);
    }
    options.create_new(true).open(path)
}

fn create_shared(path: &Path) -> io::Result<File> {
    fs::OpenOptions::new().write(true).create_new(true).open(path)
}

/// Open a reusable private lock without changing existing bytes or permissions.
/// Refuse Unix symlinks.
pub fn open_private(path: &Path) -> io::Result<File> {
    let mut options = private_options();
    options.read(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
    options.open(path)
}

/// An exclusive lock held until the end of the operation, including early returns.
#[must_use]
#[derive(Debug)]
pub struct FileLock(File);

impl FileLock {
    pub fn acquire(file: File, limit: std::time::Duration) -> io::Result<Self> {
        lock_within(&file, limit)?;
        Ok(Self(file))
    }

    pub fn file(&self) -> &File {
        &self.0
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // Closing our handle alone leaves the lock held by a forked helper until exec.
        while matches!(self.0.unlock(), Err(error) if error.kind() == io::ErrorKind::Interrupted) {}
    }
}

/// Take `lock` exclusively, waiting at most `limit`. A holder that stays
/// longer, such as a suspended process, gives `WouldBlock`: the caller fails
/// that one change and can try again, instead of waiting forever.
pub fn lock_within(lock: &File, limit: std::time::Duration) -> io::Result<()> {
    let deadline = std::time::Instant::now() + limit;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::WouldBlock) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(fs::TryLockError::WouldBlock) => return Err(io::ErrorKind::WouldBlock.into()),
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
    }
}

fn private_options() -> fs::OpenOptions {
    let mut options = fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// Exclusively create `path{suffix}-N`, trying 1 through 1000 in order.
pub fn create_numbered(path: &Path, suffix: &str) -> io::Result<(PathBuf, File)> {
    let mut name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?.to_owned();
    name.push(suffix);
    numbered(path, name, create_private)
}

/// No save takes this long. What still waits after it was left by an Ibis that
/// was stopped, and a cloud folder would go on sharing it.
const LEFT_OVER: Duration = Duration::from_secs(24 * 60 * 60);

/// Remove what earlier writes beside `destination` left in the middle.
fn sweep(destination: &Path, prefix: &str) {
    for number in 1..=16 {
        let path = destination.with_file_name(format!("{prefix}-{number}"));
        let Ok(found) = fs::symlink_metadata(&path) else {
            continue;
        };
        let old = found
            .modified()
            .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > LEFT_OVER));
        if old && path != destination {
            let _ = if found.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
        }
    }
}

fn numbered<T>(
    destination: &Path,
    prefix: impl AsRef<std::ffi::OsStr>,
    create: impl Fn(&Path) -> io::Result<T>,
) -> io::Result<(PathBuf, T)> {
    destination.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    for number in 1..=1000 {
        let mut name = prefix.as_ref().to_owned();
        name.push(format!("-{number}"));
        let path = destination.with_file_name(name);
        if path == destination {
            continue;
        }
        match create(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return Ok((path, result?)),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

// Only this empty sibling ever opens with ordinary permissions.
fn probe(destination: &Path, directory: bool) -> io::Result<Permissions> {
    if directory {
        let (path, ()) = numbered(destination, ".ibis-mode", |path| fs::create_dir(path))?;
        let metadata = fs::metadata(&path);
        fs::remove_dir(path)?;
        Ok(metadata?.permissions())
    } else {
        let (path, file) = numbered(destination, ".ibis-mode", create_shared)?;
        let metadata = file.metadata();
        drop(file);
        fs::remove_file(path)?;
        Ok(metadata?.permissions())
    }
}

fn ordinary_mode(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported) => Ok(()),
        other => other,
    }
}

/// Tests name a file in `IBIS_TEST_SLOW_DISK`; flushing it, or reading it as a
/// project's bibliography, then takes as long as on a busy disk or in a cloud
/// folder. Release builds have no such switch.
pub fn slow_disk(path: &Path) {
    if cfg!(debug_assertions) && std::env::var_os("IBIS_TEST_SLOW_DISK").is_some_and(|name| path.ends_with(name)) {
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

/// Wait until the disk holds the file as it is now, for a writer that used
/// [`AtomicFile::replace_unflushed`]. Others may read and replace it meanwhile.
pub fn store(path: &Path) -> io::Result<()> {
    slow_disk(path);
    fs::OpenOptions::new().write(true).open(path)?.sync_all()?;
    sync_directory(path);
    Ok(())
}

/// On a Mac as far as the drive, which can still have it in its cache.
fn reach_disk(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    return Ok(rustix::fs::fsync(file)?);
    #[cfg(not(target_os = "macos"))]
    file.sync_all()
}

/// Best effort directory flush: the file is already committed. Windows journals
/// the rename and cannot open a directory as a file.
pub fn sync_directory(path: &Path) {
    #[cfg(unix)]
    if let Some(directory) = path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
        let _ = File::open(directory).and_then(|directory| directory.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cloud service opens every new file for a moment, without letting it move.
    #[cfg(windows)]
    #[test]
    fn a_folder_whose_files_are_held_arrives_once_they_are_free_and_leaves_no_stage() -> io::Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let hold = |path: &Path| fs::OpenOptions::new().read(true).share_mode(1).open(path);
        let directory = tempfile::tempdir()?;
        let folder = directory.path().join("Pack");
        let stage = StagedDir::new(&folder)?;
        fs::write(stage.path().join("list.md"), "invented")?;
        let file = hold(&stage.path().join("list.md"))?;
        let reader = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(file);
        });
        stage.create()?;
        reader.join().expect("the reader ends");
        assert_eq!(fs::read(folder.join("list.md"))?, b"invented");

        let stage = StagedDir::new(&directory.path().join("Other"))?;
        let staged = stage.path().to_owned();
        fs::write(staged.join("list.md"), "invented")?;
        let file = hold(&staged.join("list.md"))?;
        drop(stage);
        assert!(staged.exists());
        drop(file);
        let since = Instant::now();
        while staged.exists() && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!staged.exists());
        Ok(())
    }

    #[test]
    fn a_question_that_hangs_holds_nobody_up_and_gets_no_second_thread() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::sync::{Arc, mpsc};
        let limit = Duration::from_millis(100);
        let asked = Arc::new(AtomicUsize::new(0));
        let (answer, hangs) = mpsc::channel::<()>();
        let count = asked.clone();
        let slow = move || {
            count.fetch_add(1, SeqCst);
            hangs.recv().is_ok()
        };
        assert_eq!(in_time(limit, slow), InUse::Unknown);
        for _ in 0..20 {
            let count = asked.clone();
            let next = move || count.fetch_add(1, SeqCst) == 0;
            assert_eq!(in_time(limit, next), InUse::Unknown);
        }
        assert_eq!(asked.load(SeqCst), 1);
        answer.send(()).unwrap();
        while in_time(limit, || true) != InUse::No {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(in_time(ANSWER, || false), InUse::Yes);
        // A question that ends badly leaves the way free.
        assert_eq!(in_time(ANSWER, || panic!("invented")), InUse::Unknown);
        assert_eq!(in_time(ANSWER, || true), InUse::No);
    }

    /// Run by root this proves nothing: root may ask about every file.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_of_someone_else_counts_as_idle_while_nobody_saves_it() {
        assert!(idle(Path::new("/etc/passwd")));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_previous_owner_keeps_access_without_widening_another_grant() -> io::Result<()> {
        use rustix::fs::{XattrFlags, fgetxattr, setxattr};
        const LIST: &str = "system.posix_acl_access";
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        fs::write(&path, "seen")?;
        let file = create_private(&directory.path().join("new"))?;
        let none = u32::MAX;
        let list = access_list(&[(1, 6, none), (2, 6, 12346), (4, 6, none), (16, 4, none), (32, 0, none)]);
        setxattr(&path, LIST, &list, XattrFlags::empty())?;
        assert_eq!(keep_access_list(&path, &file, 0o640, true, Some(12345))?, Some(0o660));
        let mut kept = vec![0; 1024];
        let size = fgetxattr(&file, LIST, &mut kept)?;
        let expected = access_list(&[
            (1, 6, none),
            (2, 6, 12345),
            (2, 4, 12346),
            (4, 4, none),
            (16, 6, none),
            (32, 0, none),
        ]);
        assert_eq!(kept[..size], expected);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn another_owner_keeps_read_and_write_on_the_mac() -> io::Result<()> {
        use std::process::Command;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        let staged = directory.path().join("new");
        fs::write(&path, "seen")?;
        mac_access(&File::open(path)?, &create_private(&staged)?, Some(([7; 16], 0o600)))?;
        let shown = Command::new("/bin/ls").arg("-le").arg(&staged).output()?.stdout;
        let list = String::from_utf8_lossy(&shown);
        assert!(list.contains("allow read,write,append"), "{list}");
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_folder_grant_never_reaches_a_private_replacement() -> io::Result<()> {
        use std::process::Command;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        fs::write(&path, "seen")?;
        assert!(
            Command::new("/bin/chmod")
                .args(["+a", "everyone allow read,file_inherit"])
                .arg(directory.path())
                .status()?
                .success()
        );
        let private = |path: &Path| -> io::Result<()> {
            let shown = Command::new("/bin/ls").arg("-le").arg(path).output()?.stdout;
            assert!(!String::from_utf8_lossy(&shown).contains("allow read"));
            Ok(())
        };
        let staged = AtomicFile::export(&path, b"ours")?;
        private(&staged.temporary.path)?;
        staged.replace()?;
        private(&path)
    }

    #[cfg(windows)]
    #[test]
    fn a_replacement_keeps_a_deny_of_its_own() -> io::Result<()> {
        use std::process::Command;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        fs::write(&path, "seen")?;
        let acl = |path: &Path| -> io::Result<Vec<String>> {
            let output = Command::new("icacls").arg(path).output()?;
            assert!(output.status.success());
            let text = String::from_utf8_lossy(&output.stdout);
            let entries: Vec<_> = text
                .lines()
                .take_while(|line| !line.trim().is_empty())
                .map(|line| {
                    line.strip_prefix(path.to_string_lossy().as_ref())
                        .unwrap_or(line)
                        .trim()
                        .to_owned()
                })
                .collect();
            assert!(entries.iter().any(|line| line.contains("(DENY)")), "{text}");
            Ok(entries)
        };
        assert!(
            Command::new("icacls")
                .arg(&path)
                .args(["/deny", "*S-1-1-0:(X)"])
                .status()?
                .success()
        );
        for protected in [false, true] {
            if protected {
                assert!(
                    Command::new("icacls")
                        .arg(&path)
                        .arg("/inheritance:d")
                        .status()?
                        .success()
                );
            }
            let before = acl(&path)?;
            let staged = AtomicFile::export(&path, b"ours")?;
            assert_eq!(acl(&staged.temporary.path)?, before);
            staged.replace()?;
            assert_eq!(acl(&path)?, before);
        }
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn a_group_that_cannot_be_kept_gives_nobody_more() -> io::Result<()> {
        for (old, new) in [
            (0o640, 0o600),
            (0o604, 0o600),
            (0o664, 0o644),
            (0o646, 0o644),
            (0o600, 0o600),
        ] {
            assert_eq!(access(old, false), new, "{old:o}");
            assert_eq!(access(old, true), old);
        }
        Ok(())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_list_without_its_group_still_refuses_whom_it_refused() -> io::Result<()> {
        use rustix::fs::{XattrFlags, fgetxattr, setxattr};
        const NOBODY: u32 = u32::MAX;
        const LIST: &str = "system.posix_acl_access";
        // Everyone reads but account 12345 and the group.
        let list = |group, mask, others| {
            let entries = [
                (1, 6, NOBODY),
                (2, 0, 12345),
                (4, group, NOBODY),
                (16, mask, NOBODY),
                (32, others, NOBODY),
            ];
            access_list(&entries)
        };
        let directory = tempfile::tempdir()?;
        let [path, new] = ["invented.bib", "new"].map(|name| directory.path().join(name));
        fs::write(&path, "seen")?;
        let file = create_private(&new)?;
        for (group, mask, others, old, new) in [
            (4, 4, 4, 0o644, 0o644),
            (0, 4, 0, 0o644, 0o640),
            (4, 0, 0, 0o604, 0o600),
        ] {
            setxattr(&path, LIST, &list(group, mask, 4), XattrFlags::empty())?;
            assert_eq!(keep_access_list(&path, &file, old, false, None)?, Some(new));
            let mut kept = vec![0; 1024];
            let size = fgetxattr(&file, LIST, &mut kept)?;
            assert_eq!(kept[..size], list(0, mask, others));
        }
        // A new file that can't have the list must not replace the old one.
        let fixed = File::open("/proc/self/status")?;
        assert!(keep_access_list(&path, &fixed, 0o644, true, None).is_err());
        Ok(())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_link_that_is_replaced_keeps_the_list_of_its_file() -> io::Result<()> {
        use rustix::fs::{XattrFlags, getxattr, setxattr};
        const NOBODY: u32 = u32::MAX;
        const LIST: &str = "system.posix_acl_access";
        let list = access_list(&[
            (1, 6, NOBODY),
            (2, 4, 12345),
            (4, 0, NOBODY),
            (16, 4, NOBODY),
            (32, 0, NOBODY),
        ]);
        let directory = tempfile::tempdir()?;
        let [path, link] = ["invented.bib", "link.bib"].map(|name| directory.path().join(name));
        fs::write(&path, "seen")?;
        setxattr(&path, LIST, &list, XattrFlags::empty())?;
        std::os::unix::fs::symlink(&path, &link)?;
        AtomicFile::export(&link, b"ours")?.replace()?;
        let mut kept = vec![0; 1024];
        let size = getxattr(&link, LIST, &mut kept)?;
        assert_eq!(kept[..size], list);
        Ok(())
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_plain_replacement_keeps_the_access_list() -> io::Result<()> {
        use std::process::Command;
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        fs::write(&path, "seen")?;
        let refuse = Command::new("/bin/chmod")
            .args(["+a", "everyone deny execute"])
            .arg(&path)
            .status()?;
        assert!(refuse.success());
        AtomicFile::new(&path, b"ours")?.replace()?;
        let shown = Command::new("/bin/ls").arg("-le").arg(&path).output()?.stdout;
        assert!(String::from_utf8_lossy(&shown).contains("deny execute"));
        Ok(())
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn a_replacement_lets_nobody_new_read_the_file() -> io::Result<()> {
        use rustix::fs::{XattrFlags, lgetxattr, setxattr};
        use std::os::unix::fs::PermissionsExt;
        const NOBODY: u32 = u32::MAX;
        let read = |path: &Path| {
            let mut list = vec![0; 1024];
            lgetxattr(path, "system.posix_acl_access", &mut list).map(|size| list[..size].to_vec())
        };
        // The owner writes, account 12345 reads, the group gets nothing.
        let list = access_list(&[
            (1, 6, NOBODY),
            (2, 4, 12345),
            (4, 0, NOBODY),
            (16, 4, NOBODY),
            (32, 0, NOBODY),
        ]);
        for listed in [true, false] {
            for trade in [true, false] {
                let directory = tempfile::tempdir()?;
                let path = directory.path().join("invented.bib");
                fs::write(&path, "seen")?;
                fs::set_permissions(&path, Permissions::from_mode(0o640))?;
                let (file, name) = if listed {
                    (path.as_path(), "system.posix_acl_access")
                } else {
                    // The folder hands its list to every new file in it.
                    (directory.path(), "system.posix_acl_default")
                };
                setxattr(file, name, &list, XattrFlags::empty())?;
                let staged = AtomicFile::new(&path, b"ours")?.stored()?;
                if trade {
                    let holds =
                        |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
                    let aside = directory.path().join("aside");
                    assert!(matches!(
                        staged.replace_only(&aside, holds("seen"), holds("ours"))?,
                        Replaced::Yes
                    ));
                } else {
                    staged.replace()?;
                }
                assert_eq!(fs::read(&path)?, b"ours");
                assert_eq!(
                    read(&path).ok(),
                    listed.then(|| list.clone()),
                    "listed {listed}, trade {trade}"
                );
                assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o640);
            }
        }
        Ok(())
    }

    #[test]
    fn an_append_through_an_older_handle_still_has_a_name() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.bib");
        fs::write(&path, "seen")?;
        let mut editor = File::options().append(true).open(&path)?;
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        let staged = AtomicFile::new(&path, b"ours")?.stored()?;
        let aside = directory.path().join("aside");
        let result = staged.replace_only(&aside, holds("seen"), holds("ours"));
        assert!(!matches!(result, Ok(Replaced::Yes)));
        editor.write_all(b" and saved")?;
        drop(editor);
        assert_eq!(fs::read_to_string(path)?, "seen and saved");
        Ok(())
    }

    #[test]
    fn a_different_stage_never_takes_the_name() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        for (in_place, text) in [(false, "ours"), (false, "theirs"), (true, "theirs")] {
            for during_trade in [false, true] {
                let directory = tempfile::tempdir()?;
                let [path, aside, incoming] = ["invented.bib", "aside", "incoming"].map(|n| directory.path().join(n));
                fs::write(&path, "seen")?;
                let staged = AtomicFile::editing(&path, b"ours", &aside)?.stored()?;
                let name = staged.0.temporary.path.clone();
                let save = |file: &Path| {
                    if in_place {
                        return fs::write(file, text);
                    }
                    fs::write(&incoming, text)?;
                    fs::rename(&incoming, file)
                };
                if !during_trade {
                    save(&name)?;
                }
                let first = std::cell::Cell::new(true);
                let result = staged.replace_only_with(&aside, holds("seen"), holds("ours"), |from, to| {
                    if first.replace(false) && during_trade {
                        save(from)?;
                    }
                    trade(from, to)
                })?;
                assert_eq!(fs::read_to_string(&path)?, "seen");
                if during_trade {
                    let other = directory.path().join("invented (other save 1).bib");
                    assert_eq!(result, Replaced::Kept(other.clone()));
                    assert_eq!(fs::read_to_string(other)?, text);
                } else {
                    assert_eq!(result, Replaced::No);
                    assert_eq!(fs::read_to_string(name)?, text);
                }
                assert_eq!(fs::read_dir(directory.path())?.count(), 2);
            }
        }
        Ok(())
    }

    #[test]
    fn a_drive_without_trades_checks_both_names_again() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let [path, aside] = ["invented.bib", "aside"].map(|n| directory.path().join(n));
        fs::write(&path, "seen")?;
        let result = AtomicFile::new(&path, b"ours")?.stored()?.replace_only_with(
            &aside,
            |p| fs::read(p).is_ok_and(|bytes| bytes == b"seen"),
            |_| true,
            |from, to| {
                fs::write(from, "theirs")?;
                refused(from, to)
            },
        )?;
        assert_eq!(result, Replaced::No);
        assert_eq!(fs::read(&path)?, b"seen");
        assert_eq!(fs::read(&aside)?, b"theirs");
        Ok(())
    }

    #[test]
    fn a_stopped_writer_leaves_only_its_own_stage_to_remove() -> io::Result<()> {
        for (finished, replaced, edited) in [
            (false, false, false),
            (true, false, false),
            (false, true, false),
            (true, true, false),
            (true, false, true),
        ] {
            let directory = tempfile::tempdir()?;
            let [path, aside] = ["invented.bib", "aside"].map(|n| directory.path().join(n));
            fs::write(&path, "seen")?;
            let mut staged = AtomicFile::editing(&path, b"ours", &aside)?;
            let note = staged.writing.as_mut().unwrap();
            if !finished {
                note.file.set_len(0)?;
                staged.temporary.file.set_len(2)?;
            }
            let name = staged.temporary.path.clone();
            let marker = note.path.clone();
            note.placed = true;
            staged.temporary.placed = true;
            if replaced {
                let other = directory.path().join("incoming");
                fs::write(&other, "x")?;
                fs::rename(other, &name)?;
            } else if edited {
                fs::write(&name, "x")?;
            }
            drop(staged);
            settle_writing(&marker, &path, |p| fs::read(p).is_ok_and(|b| b == b"ours"))?;
            assert!(!marker.exists());
            if replaced || edited {
                assert_eq!(fs::read(&name)?, b"x");
            } else {
                assert!(!name.exists());
            }
            assert_eq!(fs::read(&path)?, b"seen");
        }
        Ok(())
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_replacement_keeps_binary_and_empty_user_attributes() -> io::Result<()> {
        use rustix::fs::{XattrFlags, fgetxattr, fsetxattr};
        let directory = tempfile::tempdir()?;
        let [path, aside] = ["invented.bib", "aside"].map(|n| directory.path().join(n));
        fs::write(&path, "seen")?;
        let attrs = [("user.invented", &[0, 255, 1][..]), ("user.empty", &[][..])];
        let file = File::open(&path)?;
        fsetxattr(
            &file,
            "user.xdg.origin.url",
            b"https://example.org",
            XattrFlags::empty(),
        )?;
        for (name, value) in attrs {
            fsetxattr(&file, name, value, XattrFlags::empty())?;
        }
        let result = AtomicFile::new(&path, b"ours")?.stored()?.replace_only(
            &aside,
            |p| fs::read(p).is_ok_and(|b| b == b"seen"),
            |p| fs::read(p).is_ok_and(|b| b == b"ours"),
        )?;
        assert_eq!(result, Replaced::Yes);
        let file = File::open(path)?;
        assert!(rustix::fs::fgetxattr_query(&file, "user.xdg.origin.url").is_err());
        for (name, value) in attrs {
            let mut bytes = [0; 8];
            let count = fgetxattr(&file, name, &mut bytes)?;
            assert_eq!(&bytes[..count], value);
        }
        Ok(())
    }

    /// Other programs save right before the files trade places, and again right
    /// before what came out goes back. No save may ever be gone.
    #[test]
    fn saves_by_other_programs_in_those_moments_stay() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        for (saves, name, beside) in [
            (vec![], "ours", None),
            (vec!["one"], "one", None),
            (vec!["one", "two"], "one", Some("two")),
        ] {
            let directory = tempfile::tempdir()?;
            let path = directory.path().join("invented.bib");
            fs::write(&path, "seen")?;
            let saves = std::cell::RefCell::new(saves.into_iter());
            let replaced = AtomicFile::new(&path, b"ours")?.stored()?.replace_only_with(
                &directory.path().join("aside"),
                holds("seen"),
                holds("ours"),
                |from, to| {
                    if let Some(save) = saves.borrow_mut().next() {
                        let theirs = directory.path().join("theirs");
                        fs::write(&theirs, save)?;
                        fs::rename(theirs, to)?;
                    }
                    trade(from, to)
                },
            )?;
            assert_eq!(fs::read_to_string(&path)?, name);
            let other = directory.path().join("invented (other save 1).bib");
            let expected = match (name, beside) {
                ("ours", _) => Replaced::Yes,
                (_, None) => Replaced::No,
                _ => Replaced::Kept(other.clone()),
            };
            assert_eq!(replaced, expected);
            assert_eq!(fs::read_to_string(other).ok().as_deref(), beside);
            let files = 1 + usize::from(beside.is_some());
            assert_eq!(fs::read_dir(directory.path())?.count(), files);
        }
        Ok(())
    }

    /// The same on a disk that can't trade, where the look comes just before.
    #[test]
    fn a_drive_without_trades_keeps_a_save_that_comes_after_the_last_look() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        for (save, name, replaced) in [(None, "ours", Replaced::Yes), (Some("theirs"), "theirs", Replaced::No)] {
            let directory = tempfile::tempdir()?;
            let [path, aside, theirs] = ["invented.bib", "aside", "incoming"].map(|n| directory.path().join(n));
            fs::write(&path, "seen")?;
            let looks = std::cell::Cell::new(0);
            let seen = |file: &Path| {
                let is = holds("seen")(file);
                looks.set(looks.get() + 1);
                // The first look is before the trade, the second after it failed.
                if let (2, Some(save)) = (looks.get(), save) {
                    fs::write(&theirs, save).unwrap();
                    fs::rename(&theirs, file).unwrap();
                }
                is
            };
            let staged = AtomicFile::new(&path, b"ours")?.stored()?;
            assert_eq!(
                staged.replace_only_with(&aside, seen, holds("ours"), refused)?,
                replaced
            );
            assert_eq!(fs::read_to_string(&path)?, name);
            assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        }
        Ok(())
    }

    /// The same when Ibis stops between the trade and the look.
    #[test]
    fn after_a_stop_only_a_known_text_is_deleted() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        let directory = tempfile::tempdir()?;
        let [path, aside] = ["invented.bib", "aside"].map(|name| directory.path().join(name));
        let other = directory.path().join("invented (other save 1).bib");
        for (left, now, stays, replaced) in [
            ("seen", "ours", "ours", Replaced::Yes),
            ("ours", "seen", "seen", Replaced::No),
            ("one", "ours", "one", Replaced::No),
            ("one", "two", "two", Replaced::Kept(other.clone())),
        ] {
            fs::write(&aside, left)?;
            fs::write(&path, now)?;
            assert_eq!(settle_aside(&aside, &path, holds("seen"), holds("ours"))?, replaced);
            assert_eq!(fs::read_to_string(&path)?, stays);
            assert!(!aside.exists());
        }
        assert_eq!(fs::read_to_string(other)?, "one");
        assert_eq!(fs::read_dir(directory.path())?.count(), 2);
        Ok(())
    }

    #[test]
    fn without_an_answer_the_change_stands_and_no_old_file_is_deleted() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        let directory = tempfile::tempdir()?;
        let [path, aside] = ["invented.bib", "aside"].map(|name| directory.path().join(name));
        for (open, old, stays, replaced) in [
            (InUse::Unknown, "seen", "ours", Replaced::Unsure),
            (InUse::Unknown, "a late save", "a late save", Replaced::No),
            (InUse::Yes, "seen", "seen", Replaced::Open),
            (InUse::No, "seen", "ours", Replaced::Yes),
        ] {
            fs::write(&aside, old)?;
            fs::write(&path, "ours")?;
            let unsure = replaced == Replaced::Unsure;
            let ended = end_trade(&aside, &path, holds("seen"), holds("ours"), None, trade, |_| open)?;
            assert_eq!(ended, replaced);
            assert_eq!(fs::read_to_string(&path)?, stays);
            assert_eq!(aside.exists(), unsure);
        }
        Ok(())
    }

    /// Windows can fail or stop with the file under neither name, and someone can
    /// save in that moment.
    #[test]
    fn a_replacement_that_ends_halfway_loses_no_file() -> io::Result<()> {
        let holds = |text: &'static str| move |file: &Path| fs::read(file).is_ok_and(|now| now == text.as_bytes());
        for (whole, save, stops, name, kept) in [
            (true, None, false, "ours", None),
            (true, None, true, "ours", None),
            (false, None, false, "seen", None),
            (false, None, true, "seen", None),
            (false, Some("theirs"), false, "theirs", Some("seen")),
            (false, Some("theirs"), true, "theirs", Some("seen")),
        ] {
            let directory = tempfile::tempdir()?;
            let [path, aside] = ["invented.bib", "aside"].map(|name| directory.path().join(name));
            fs::write(&path, "seen")?;
            fs::write(&aside, "ours")?;
            let replace = |from: &Path, to: &Path, old: &Path| {
                fs::rename(to, old)?;
                if whole {
                    return fs::rename(from, to);
                }
                save.map_or(Ok(()), |save| fs::write(to, save))?;
                Err(io::ErrorKind::PermissionDenied.into())
            };
            let done = match stops {
                true => replace(&aside, &path, &between(&aside)),
                false => trade_with(&aside, &path, replace),
            };
            assert_eq!(done.is_ok(), whole);
            settle_aside(&aside, &path, holds("seen"), holds("ours"))?;
            let other = directory.path().join("invented (other save 1).bib");
            assert_eq!(fs::read_to_string(&path)?, name);
            assert_eq!(fs::read_to_string(other).ok().as_deref(), kept);
            assert_eq!(fs::read_dir(directory.path())?.count(), 1 + usize::from(kept.is_some()));
        }
        Ok(())
    }

    fn refused(_: &Path, _: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    #[test]
    fn a_drive_like_a_usb_stick_takes_a_new_file_and_never_replaces_one() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.json");
        let create = |bytes| {
            AtomicFile::new(&path, bytes)?
                .stored()?
                .create_with(refused, |_, _| Err(io::ErrorKind::PermissionDenied.into()))
        };
        create(b"invented")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(path.metadata()?.permissions().mode() & 0o077, 0);
        }
        let failure = create(b"other").err();
        assert_eq!(failure.map(|error| error.kind()), Some(io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&path)?, b"invented");
        assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_new_file_is_known_by_the_one_that_took_the_name() -> io::Result<()> {
        use std::os::unix::fs::MetadataExt;
        let directory = tempfile::tempdir()?;
        let inode = |path: &Path| Ok(fs::metadata(path)?.ino());
        let no_link = |_: &Path, _: &Path| Err(io::ErrorKind::PermissionDenied.into());
        let copied = directory.path().join("copied.bib");
        let stored = AtomicFile::new(&copied, b"invented")?.stored()?;
        assert_eq!(stored.create_known(inode, refused, no_link)?, inode(&copied)?);
        let renamed = directory.path().join("renamed.bib");
        let known = AtomicFile::new(&renamed, b"invented")?.create_known(inode)?;
        assert_eq!(known, inode(&renamed)?);
        Ok(())
    }

    #[test]
    fn of_two_files_for_one_name_on_such_a_drive_one_stays() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        for round in 0..100 {
            let path = directory.path().join(format!("{round}.pdf"));
            let ready = std::sync::Barrier::new(2);
            let create = |bytes: &'static [u8]| {
                AtomicFile::new(&path, bytes)?
                    .stored()?
                    .create_with(refused, |_, _| {
                        ready.wait();
                        Err(io::ErrorKind::PermissionDenied.into())
                    })
                    .map(|_| bytes)
            };
            let [one, other] = std::thread::scope(|scope| {
                let tries = [&b"one"[..], b"other"].map(|bytes| scope.spawn(move || create(bytes)));
                tries.map(|one| one.join().unwrap())
            });
            let (stayed, refused) = if one.is_ok() { (one, other) } else { (other, one) };
            assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(&path)?, stayed?);
        }
        assert_eq!(fs::read_dir(directory.path())?.count(), 100);
        Ok(())
    }

    #[test]
    fn a_disk_that_cannot_keep_a_name_free_renames_no_file() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let [old, new] = ["old.pdf", "new.pdf"].map(|name| folder.path().join(name));
        fs::write(&old, b"mine")?;
        let error = exclusive_only(refused(&old, &new)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(old.exists() && !new.exists());
        Ok(())
    }

    #[test]
    fn a_file_takes_a_new_name_and_never_the_place_of_another() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let [old, new, other] = ["old.pdf", "new.pdf", "other.pdf"].map(|name| folder.path().join(name));
        for native in [true, false] {
            fs::write(&old, b"mine")?;
            fs::write(&other, b"theirs")?;
            let go = |to: &Path| {
                if native {
                    rename_free(&old, to)
                } else {
                    folder_after(refused(&old, to), &old, to)
                }
            };
            assert_eq!(go(&other).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
            assert_eq!(
                (fs::read(&old)?, fs::read(&other)?),
                (b"mine".to_vec(), b"theirs".to_vec())
            );
            go(&new)?;
            assert!(!old.exists());
            assert_eq!(fs::read(&new)?, b"mine");
            fs::remove_file(&new)?;
        }
        Ok(())
    }

    #[test]
    fn a_hard_link_stands_in_for_the_rename_and_its_staging_is_removed() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("invented.json");
        let link = |from: &Path, to: &Path| fs::hard_link(from, to);
        AtomicFile::new(&path, b"invented")?
            .stored()?
            .create_with(refused, link)?;
        assert_eq!(fs::read(&path)?, b"invented");
        assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        let failure = AtomicFile::new(&path, b"other")?
            .stored()?
            .create_with(refused, link)
            .err();
        assert_eq!(failure.map(|error| error.kind()), Some(io::ErrorKind::AlreadyExists));
        assert_eq!(fs::read(&path)?, b"invented");
        assert_eq!(fs::read_dir(directory.path())?.count(), 1);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_file_keeps_its_group() -> io::Result<()> {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("invented.pdf");
        fs::write(&path, b"first")?;
        fs::set_permissions(&path, Permissions::from_mode(0o640))?;
        let ours = fs::metadata(&path)?.gid();
        // Any other group this account is in; an account may have only one.
        let Some(other) = [12, 20, 61, 80, 100, 1000]
            .into_iter()
            .find(|&gid| gid != ours && chown(&path, None, Some(gid)).is_ok())
        else {
            return Ok(());
        };
        AtomicFile::export(&path, b"second")?.place()?;
        let after = fs::metadata(&path)?;
        assert_eq!((after.gid(), after.mode() & 0o777), (other, 0o640));
        Ok(())
    }

    #[test]
    fn what_a_stopped_share_left_goes_with_the_next_one() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        let at = |name: &str| folder.path().join(name);
        let old = std::time::SystemTime::now() - 2 * LEFT_OVER;
        for name in [".ibis-export-2", ".ibis-export-3", ".ibis-export-mine"] {
            fs::write(at(name), b"invented")?;
        }
        for name in [".ibis-export-2", ".ibis-export-mine"] {
            File::options().write(true).open(at(name))?.set_modified(old)?;
        }
        AtomicFile::export(&at("shared.bib"), b"shared")?.create()?;
        assert!(!at(".ibis-export-2").exists());
        // Another Ibis can still be writing this one, and the last isn't Ibis's name.
        assert!(at(".ibis-export-3").exists() && at(".ibis-export-mine").exists());
        #[cfg(unix)]
        {
            fs::create_dir(at(".ibis-stage-1"))?;
            fs::write(at(".ibis-stage-1").join("list.md"), b"invented")?;
            File::open(at(".ibis-stage-1"))?.set_modified(old)?;
            StagedDir::new(&at("Pack"))?.create()?;
            assert!(!at(".ibis-stage-1").exists() && at("Pack").exists());
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn only_new_exports_tolerate_missing_permission_support() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir()?;
        for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::Unsupported] {
            let path = dir.path().join(format!("{kind:?}"));
            let refuse = |_: &File, _: Permissions| Err(io::Error::from(kind));
            AtomicFile::export(&path, b"first")?.place_with(refuse, rename)?;
            let pending = AtomicFile::export(&path, b"second")?;
            let refused = pending.place_with(refuse, rename).err().unwrap();
            assert_eq!(refused.kind(), kind);
            assert_eq!(fs::read(&path)?, b"first");
            assert_eq!(fs::metadata(path)?.permissions().mode() & 0o777, 0o600);
        }
        let path = dir.path().join("absent");
        assert!(
            AtomicFile::export(&path, b"never")?
                .place_with(|_, _| Err(io::ErrorKind::Other.into()), rename)
                .is_err()
        );
        assert!(!path.exists());
        assert_eq!(dir.path().read_dir()?.count(), 2);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn shared_writes_follow_the_umask_keep_replaced_permissions_and_keep_private_writes_private() -> io::Result<()> {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir()?;
        let mode = |path: &Path| -> io::Result<u32> { Ok(fs::metadata(path)?.permissions().mode() & 0o777) };

        let plain_file = directory.path().join("ordinary.txt");
        fs::write(&plain_file, b"ordinary")?;
        let plain_dir = directory.path().join("ordinary-dir");
        fs::create_dir(&plain_dir)?;

        let exported = directory.path().join("references.bib");
        AtomicFile::export(&exported, b"exported")?.create()?;
        assert_eq!(mode(&exported)?, mode(&plain_file)?);

        let shared = directory.path().join("shared.txt");
        let mut staged = AtomicFile::shared(&shared)?;
        assert_eq!(directory.path().read_dir()?.count(), 4); // No mode probe remains.
        assert_eq!(mode(&staged.temporary.path)?, 0o600);
        staged.file_mut().write_all(b"shared")?;
        let stored = staged.stored()?;
        assert_eq!(mode(&stored.0.temporary.path)?, 0o600);
        stored.create()?;
        let long = directory.path().join("x".repeat(250));
        let export = AtomicFile::export(&long, b"content")?;
        let pending = export.temporary.path.clone();
        assert_eq!(mode(&pending)?, 0o600);
        drop(export);
        assert!(!pending.exists());
        AtomicFile::export(&long, b"content")?.replace()?;
        assert_eq!(mode(&long)?, mode(&plain_file)?);
        assert_eq!(mode(&shared)?, mode(&plain_file)?);

        fs::set_permissions(&shared, Permissions::from_mode(0o640))?;
        let mut replacement = AtomicFile::shared(&shared)?;
        replacement.file_mut().write_all(b"replaced")?;
        assert_eq!(mode(&replacement.temporary.path)?, 0o600);
        replacement.stored()?.replace()?;
        assert_eq!(mode(&shared)?, 0o640);

        let folder = directory.path().join("shared-dir");
        let dir = StagedDir::new(&folder)?;
        assert_eq!(mode(dir.path())?, 0o700);
        fs::write(dir.path().join("inside.txt"), b"inside")?;
        assert_eq!(mode(dir.path())?, 0o700);
        dir.create()?;
        assert_eq!(mode(&folder)?, mode(&plain_dir)?);

        let private = directory.path().join("private.json");
        AtomicFile::new(&private, b"secret")?.replace()?;
        assert_eq!(mode(&private)?, 0o600);
        Ok(())
    }
}
