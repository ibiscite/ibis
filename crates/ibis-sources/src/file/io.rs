#![allow(clippy::disallowed_methods)]
//! Filesystem calls may block inside a driver, including metadata queries.
//! Bound the caller's wait and the number of detached calls; never join one.
//! A load's calls share two seconds of waiting. Each step a read delivers
//! restores the full two seconds, so the read keeps going while it delivers a
//! step every two seconds, and the calls after it start with up to two again.
use super::*;
use ibis_core::contract::Availability;
use std::sync::OnceLock;

const DEADLINE: Duration = Duration::from_secs(2);
/// Read progress counts in whole steps, so a trickle of bytes cannot keep a
/// stalled read alive. At the size limit a read waits at most 65 deadlines.
const PROGRESS_STEP: u64 = 1024 * 1024;
const MAX_IN_FLIGHT: usize = 8;
const MAX_PROBE_BATCHES: usize = MAX_IN_FLIGHT / 2;
pub(super) const MAX_ATTACHMENT_PROBES: usize = 256;

use ibis_os::file_io::{Admission, Pool, Progress};

fn pool() -> &'static Pool {
    static POOL: OnceLock<Pool> = OnceLock::new();
    POOL.get_or_init(|| Pool::new(MAX_IN_FLIGHT, MAX_PROBE_BATCHES))
}
fn io_error(error: ibis_os::file_io::Error) -> SourceError {
    match error {
        ibis_os::file_io::Error::Cancelled => SourceError::Cancelled,
        ibis_os::file_io::Error::TimedOut => SourceError::TimedOut,
        _ => SourceError::Unavailable,
    }
}
pub(super) struct Scope<'a>(ibis_os::file_io::Scope<'a>);
impl<'a> Scope<'a> {
    pub(super) fn new(cancelled: &'a dyn Fn() -> bool) -> Self {
        Self(ibis_os::file_io::Scope::new(cancelled, DEADLINE))
    }
    /// A scope whose clock never moves, for tests that must not depend on speed.
    #[cfg(test)]
    pub(super) fn frozen() -> Scope<'static> {
        let now = std::time::Instant::now();
        Scope(ibis_os::file_io::Scope::with_clock(
            &|| false,
            DEADLINE,
            Arc::new(move || now),
        ))
    }

    fn check_cancelled(&self) -> Result<(), SourceError> {
        if (self.0.cancelled)() {
            Err(SourceError::Cancelled)
        } else {
            Ok(())
        }
    }
    #[cfg(test)]
    fn remaining(&self) -> Result<Duration, SourceError> {
        self.0.remaining().map_err(io_error)
    }
    pub(super) fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce() -> Result<T, SourceError> + Send + 'static,
    ) -> Result<T, SourceError> {
        pool().run(&self.0, Admission::Wait, operation).map_err(io_error)?
    }

    /// Read a library file, extending the wait while data keeps arriving.
    pub(super) fn read(&self, path: PathBuf) -> Result<String, SourceError> {
        self.read_with(move |progress| read_library_file_sync(&path, &|| progress.advance()))
    }

    fn read_with(
        &self,
        read: impl FnOnce(&Progress) -> Result<String, SourceError> + Send + 'static,
    ) -> Result<String, SourceError> {
        pool().run_reporting(&self.0, Admission::Wait, read).map_err(io_error)?
    }

    pub(super) fn attachments(
        &self,
        objects: &mut [LibraryObject],
        base: &Path,
        references: Vec<(usize, String)>,
    ) -> Result<(), SourceError> {
        let base = base.to_path_buf();
        self.attachments_with(objects, references, move |location| probe_at(&base, location))
    }

    /// Ask again what a load asked. A batch cut short counts as a change.
    pub(super) fn unchanged(&self, base: &Path, probed: &[(String, Availability)]) -> Result<bool, SourceError> {
        let base = base.to_path_buf();
        let references = probed
            .iter()
            .enumerate()
            .map(|(index, (location, _))| (index, location.clone()))
            .collect();
        let answers = self.availabilities(references, move |location| probe_at(&base, location))?;
        Ok(answers.len() == probed.len() && answers.iter().all(|(index, answer)| probed[*index].1 == *answer))
    }

    fn attachments_with(
        &self,
        objects: &mut [LibraryObject],
        references: Vec<(usize, String)>,
        probe: impl FnMut(&str) -> Availability + Send + 'static,
    ) -> Result<(), SourceError> {
        for (index, availability) in self.availabilities(references, probe)? {
            if let LibraryObject::Attachment(attachment) = &mut objects[index] {
                attachment.availability = availability;
            }
        }
        Ok(())
    }

    fn availabilities(
        &self,
        mut references: Vec<(usize, String)>,
        mut probe: impl FnMut(&str) -> Availability + Send + 'static,
    ) -> Result<Vec<(usize, Availability)>, SourceError> {
        if references.is_empty() {
            return self.check_cancelled().map(|()| Vec::new());
        }
        references.truncate(MAX_ATTACHMENT_PROBES);
        references.shrink_to_fit();
        let (send, results) = mpsc::channel();
        // Probes report no progress: the batch shares what the load has left.
        let outcome = pool().run_reporting(&self.0, Admission::Optional, move |call| {
            for (index, path) in references {
                if call.passed() {
                    break;
                }
                let availability = probe(&path);
                if call.passed() || send.send((index, availability)).is_err() {
                    break;
                }
            }
            Ok(())
        });
        // Only this caller owns the answers. A late OS result has no way to
        // reach them, and completed probes survive a later blocked mount.
        let answers = results.try_iter().collect();
        outcome
            .map_err(io_error)
            .and_then(|answer| answer)
            .or_else(|error| match error {
                SourceError::Cancelled => Err(error),
                _ => self.check_cancelled(),
            })?;
        self.check_cancelled()?;
        Ok(answers)
    }
}

/// Check a named file under the same deadline as opening it.
pub fn is_file(path: &Path, cancelled: &impl Fn() -> bool) -> Result<bool, SourceError> {
    let path = path.to_owned();
    Scope::new(cancelled).run(move || Ok(path.is_file()))
}

pub(super) fn bounded<T: Send + 'static>(
    operation: impl FnOnce() -> Result<T, SourceError> + Send + 'static,
) -> Result<T, SourceError> {
    Scope::new(&|| false).run(operation)
}

/// A reader that reports each whole [`PROGRESS_STEP`] it has delivered.
pub(super) struct Reporting<'a, R> {
    inner: R,
    unreported: u64,
    advance: &'a dyn Fn(),
}

impl<'a, R> Reporting<'a, R> {
    pub(super) fn new(inner: R, advance: &'a dyn Fn()) -> Self {
        Self {
            inner,
            unreported: 0,
            advance,
        }
    }
}

impl<R: std::io::Read> std::io::Read for Reporting<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.unreported += read as u64;
        while self.unreported >= PROGRESS_STEP {
            self.unreported -= PROGRESS_STEP;
            (self.advance)();
        }
        Ok(read)
    }
}

fn probe_at(base: &Path, location: &str) -> Availability {
    let path = base.join(location);
    if path.as_os_str().as_encoded_bytes().len() > crate::attachments::MAX_PATH_BYTES {
        Availability::Unknown
    } else {
        availability(&path)
    }
}

fn availability(path: &Path) -> Availability {
    fn failed(error: std::io::Error) -> Availability {
        match error.kind() {
            std::io::ErrorKind::NotFound => Availability::BrokenLink,
            std::io::ErrorKind::PermissionDenied => Availability::Unreadable,
            _ => Availability::Unknown,
        }
    }
    #[cfg(windows)]
    {
        use crate::zotero_local::closed::{canonicalize_without_recall, path_attributes};
        use ibis_os::checked_file::windows_needs_download;
        use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT};
        match path_attributes(path).and_then(|attributes| {
            if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && !windows_needs_download(attributes) {
                path_attributes(&canonicalize_without_recall(path)?)
            } else {
                Ok(attributes)
            }
        }) {
            Ok(attributes) if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 => Availability::Unknown,
            Ok(attributes) if windows_needs_download(attributes) => Availability::CloudPlaceholder,
            Ok(_) => Availability::OnDisk,
            Err(error) => failed(error),
        }
    }
    #[cfg(not(windows))]
    {
        availability_from_metadata(std::fs::metadata(path).map_err(failed))
    }
}

#[cfg(not(windows))]
fn availability_from_metadata(metadata: Result<std::fs::Metadata, Availability>) -> Availability {
    let metadata = match metadata {
        Ok(metadata) => metadata,
        Err(availability) => return availability,
    };
    if !metadata.is_file() {
        return Availability::Unknown;
    }
    if needs_download(&metadata) {
        return Availability::CloudPlaceholder;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o444 == 0 {
            return Availability::Unreadable;
        }
    }
    Availability::OnDisk
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod probe_tests;

/// `advance` is told each whole [`PROGRESS_STEP`] read.
pub(crate) fn read_library_file_sync(path: &Path, advance: &dyn Fn()) -> Result<String, SourceError> {
    let pause = || std::thread::sleep(Duration::from_millis(50));
    if path_needs_download(path)? {
        return Err(SourceError::OnlineOnly);
    }
    let metadata = retry_io(|| std::fs::metadata(path), pause).map_err(file_io_error)?;
    if !metadata.is_file() {
        return Err(SourceError::NotRegular);
    }
    if metadata.len() > MAX_LIBRARY_BYTES {
        return Err(SourceError::TooLarge);
    }
    read_if_downloaded(needs_download(&metadata), || {
        let file = retry_io(|| open_readonly(path), pause).map_err(file_io_error)?;
        read_open_file(file, advance)
    })
}

// Keep Darwin's SF_DATALESS flag testable without a real cloud account.
#[cfg(any(target_os = "macos", test))]
fn darwin_needs_download(flags: u32) -> bool {
    flags & 0x40000000 != 0
}

pub(super) fn needs_download(metadata: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ibis_os::checked_file::windows_needs_download(metadata.file_attributes())
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        darwin_needs_download(metadata.st_flags())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = metadata;
        false
    }
}

pub(super) fn path_needs_download(path: &Path) -> Result<bool, SourceError> {
    #[cfg(windows)]
    {
        crate::zotero_local::closed::path_attributes(path)
            .map(ibis_os::checked_file::windows_needs_download)
            .map_err(file_io_error)
    }
    #[cfg(target_os = "macos")]
    {
        Ok(icloud_placeholder_name(path) || needs_download(&std::fs::metadata(path).map_err(file_io_error)?))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = path;
        Ok(false)
    }
}

#[cfg(any(target_os = "macos", test))]
pub(super) fn icloud_placeholder_name(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.') && name.ends_with(".icloud"))
}

pub(super) fn read_if_downloaded<T>(
    download: bool,
    read: impl FnOnce() -> Result<T, SourceError>,
) -> Result<T, SourceError> {
    if download { Err(SourceError::OnlineOnly) } else { read() }
}

// Unknown and userspace filesystems are manual too: successful registration is
// not evidence that a remote client's writes will generate notifications.
#[cfg(any(target_os = "macos", test))]
fn local_darwin_filesystem(name: &str) -> bool {
    matches!(name, "apfs" | "hfs" | "msdos" | "exfat" | "udf" | "cd9660")
}

#[cfg(any(target_os = "linux", test))]
fn local_linux_filesystem(magic: u64) -> bool {
    matches!(
        magic,
        0xef53 | 0x58465342 | 0x9123683e | 0x01021994 | 0x858458f6 | 0x794c7630 | 0x2fc12fc1 | 0x4d44 | 0x2011bab0
    )
}

pub(super) fn supports_notifications(path: &Path) -> bool {
    let path = path.to_path_buf();
    bounded(move || {
        #[cfg(target_os = "macos")]
        let local = mount_at_or_above(&path).is_some_and(|mount| local_darwin_filesystem(mount.filesystem_type_name()));
        #[cfg(target_os = "linux")]
        let local =
            mount_at_or_above(&path).is_some_and(|mount| local_linux_filesystem(mount.filesystem_type().0 as u64));
        #[cfg(windows)]
        let local = path.to_str().is_some_and(|path| {
            winsafe::GetVolumePathName(path).is_ok_and(|volume| {
                matches!(
                    winsafe::GetDriveType(Some(&volume)),
                    winsafe::co::DRIVE::FIXED
                        | winsafe::co::DRIVE::REMOVABLE
                        | winsafe::co::DRIVE::RAMDISK
                        | winsafe::co::DRIVE::CDROM
                )
            })
        });
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        let local = {
            let _ = path;
            false
        };
        Ok(local)
    })
    .unwrap_or(false)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn mount_at_or_above(path: &Path) -> Option<nix::sys::statfs::Statfs> {
    for ancestor in path.ancestors() {
        match nix::sys::statfs::statfs(ancestor) {
            Ok(mount) => return Some(mount),
            Err(nix::errno::Errno::ENOENT | nix::errno::Errno::ENOTDIR) => continue,
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;
    fn test_scope(duration: Duration) -> Scope<'static> {
        Scope(ibis_os::file_io::Scope::new(&|| false, duration))
    }

    #[test]
    fn network_and_unknown_filesystems_are_manual_even_without_events() {
        for name in ["nfs", "smbfs", "webdav", "osxfuse", "unknown"] {
            assert!(!local_darwin_filesystem(name));
        }
        for magic in [0x6969, 0xff534d42, 0xfe534d42, 0x65735546, 0] {
            assert!(!local_linux_filesystem(magic));
        }
        assert!(local_darwin_filesystem("apfs"));
        assert!(local_linux_filesystem(0xef53));
    }

    #[test]
    fn placeholders_are_deferred_before_reading_any_data() {
        let result = read_if_downloaded(darwin_needs_download(0x40000000), || -> Result<(), SourceError> {
            panic!("cloud data was opened before asking the person to download it")
        });
        assert_eq!(result, Err(SourceError::OnlineOnly));
        assert_eq!(
            read_if_downloaded(darwin_needs_download(0), || Ok("local references")),
            Ok("local references")
        );
        assert_eq!(
            read_if_downloaded(false, || Err::<(), _>(SourceError::Unreadable)),
            Err(SourceError::Unreadable)
        );
        assert!(icloud_placeholder_name(Path::new(".synthetic.bib.icloud")));
        assert!(!icloud_placeholder_name(Path::new("synthetic.bib")));
    }

    /// A clock only the test moves, shared with the reading worker.
    fn fake_clock() -> (Arc<Mutex<Instant>>, Scope<'static>) {
        let time = Arc::new(Mutex::new(Instant::now()));
        let read = time.clone();
        let now: ibis_os::file_io::Clock = Arc::new(move || *read.lock().unwrap_or_else(|e| e.into_inner()));
        (
            time,
            Scope(ibis_os::file_io::Scope::with_clock(&|| false, DEADLINE, now)),
        )
    }

    /// Each step of the read costs `per_step` on the fake clock.
    struct Slow {
        left: u64,
        time: Arc<Mutex<Instant>>,
        per_step: Duration,
    }
    impl std::io::Read for Slow {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let size = buffer
                .len()
                .min(64 * 1024)
                .min(usize::try_from(self.left).unwrap_or(usize::MAX));
            buffer[..size].fill(b' ');
            let delivered = MAX_LIBRARY_BYTES - self.left;
            self.left -= size as u64;
            // Each step's time passes before the read that completes it returns.
            if delivered / PROGRESS_STEP != (delivered + size as u64) / PROGRESS_STEP {
                *self.time.lock().unwrap_or_else(|e| e.into_inner()) += self.per_step;
            }
            Ok(size)
        }
    }

    fn slow_read(scope: &Scope<'_>, time: &Arc<Mutex<Instant>>, per_step: Duration) -> Result<usize, SourceError> {
        let time = time.clone();
        scope
            .read_with(move |progress| {
                let slow = Slow {
                    left: MAX_LIBRARY_BYTES,
                    time,
                    per_step,
                };
                read_text(slow, MAX_LIBRARY_BYTES, &|| progress.advance())
            })
            .map(|text| text.len())
    }

    #[test]
    fn a_library_read_that_keeps_delivering_data_is_never_cut_short() {
        let (time, scope) = fake_clock();
        // 64 MiB at 1.5 s per MiB: 96 s, long past the two-second budget.
        assert_eq!(
            slow_read(&scope, &time, Duration::from_millis(1500)),
            Ok(MAX_LIBRARY_BYTES as usize)
        );
        // The caller's own work between reads, such as the settle wait
        // and comparing the two reads of a reload, costs no budget.
        *time.lock().unwrap_or_else(|e| e.into_inner()) += Duration::from_secs(30);
        assert_eq!(
            slow_read(&scope, &time, Duration::from_millis(1500)),
            Ok(MAX_LIBRARY_BYTES as usize)
        );
    }

    #[test]
    fn a_stalled_library_read_says_it_ran_out_of_time() {
        let (time, scope) = fake_clock();
        assert_eq!(
            slow_read(&scope, &time, Duration::from_millis(2500)),
            Err(SourceError::TimedOut)
        );
        // The load's budget is spent; nothing in it waits again.
        assert_eq!(scope.run(|| Ok(())), Err(SourceError::TimedOut));
        assert!(!SourceError::TimedOut.to_string().contains("online-only"));
    }

    #[test]
    fn stuck_calls_have_a_fixed_resource_limit() {
        let pool = Pool::new(MAX_IN_FLIGHT, MAX_PROBE_BATCHES);
        let mut releases = Vec::new();
        for _ in 0..MAX_IN_FLIGHT {
            let (release, stuck) = mpsc::channel::<()>();
            releases.push(release);
            assert_eq!(
                pool.run(&test_scope(Duration::from_millis(10)).0, Admission::Wait, move || {
                    stuck.recv().map_err(|_| SourceError::Unavailable)
                }),
                Err(ibis_os::file_io::Error::TimedOut)
            );
        }
        assert_eq!(
            pool.run(
                &test_scope(Duration::from_secs(1)).0,
                Admission::Wait,
                || -> Result<(), SourceError> { panic!("the detached I/O limit was exceeded") }
            ),
            Err(ibis_os::file_io::Error::TimedOut)
        );
        drop(releases);
    }
}
