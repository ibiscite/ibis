//! How `ibis toggle` knows the program it started is Ibis and took the request.
//!
//! The command line creates an empty file and sends it to the app. The native
//! Mac app receives a file-open event and answers after toggling the picker.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const RECEIPT: &[u8] = b"ibis toggle\n";
const REQUEST_PREFIX: &str = "ibis-toggle-";
static RECEIPT_SEQUENCE: AtomicU32 = AtomicU32::new(0);
// The shell and Launch Services can have different TMPDIR values. macOS's
// sticky temporary directory is shared; each request file is private.
#[cfg(target_os = "macos")]
const NATIVE_ROOT: &str = "/private/tmp";

/// The CLI's private, initially empty request file. Removed after the attempt.
pub struct Receipt(PathBuf);

impl Receipt {
    #[cfg(target_os = "macos")]
    pub fn create_native() -> io::Result<Self> {
        Self::create_in(Path::new(NATIVE_ROOT))
    }

    #[cfg(target_os = "macos")]
    pub fn create_writer(token: &str) -> io::Result<Self> {
        if !writer_token(token) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = Path::new(NATIVE_ROOT).join(format!("{REQUEST_PREFIX}{}-writer-{token}", std::process::id()));
        crate::atomic_file::create_private(&path)?;
        Ok(Self(path))
    }

    fn create_in(root: &Path) -> io::Result<Self> {
        Self::create_at(root, SystemTime::now())
    }

    fn create_at(root: &Path, now: SystemTime) -> io::Result<Self> {
        let elapsed = now.duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        // Several requests can read the same clock tick. Reserve the low bits for their sequence.
        let sequence = RECEIPT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let nonce = (elapsed.as_nanos() << u32::BITS) | u128::from(sequence);
        let path = root.join(format!("{REQUEST_PREFIX}{}-{nonce}", std::process::id()));
        crate::atomic_file::create_private(&path)?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn answered(&self) -> bool {
        let mut bytes = Vec::with_capacity(RECEIPT.len() + 1);
        File::open(self.path())
            .and_then(|file| file.take((RECEIPT.len() + 1) as u64).read_to_end(&mut bytes))
            .is_ok()
            && bytes == RECEIPT
    }
}

impl Drop for Receipt {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
    }
}

/// An opened and locked request. Keep the descriptor through the toggle so a
/// repeated delivery cannot toggle twice or redirect the answer to a new path.
pub struct PendingReceipt(File);

#[cfg(target_os = "macos")]
fn writer_token(token: &str) -> bool {
    token.len() == 32 && token.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl PendingReceipt {
    /// Admit only native request files. A document delivered through the same
    /// AppKit event must never trigger a toggle or be written to.
    #[cfg(target_os = "macos")]
    pub fn open_native(path: &Path) -> io::Result<Self> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
        let name = path.file_name().and_then(|name| name.to_str()).ok_or_else(invalid)?;
        let (pid, nonce) = name
            .strip_prefix(REQUEST_PREFIX)
            .and_then(|name| name.split_once('-'))
            .ok_or_else(invalid)?;
        let root = Path::new(NATIVE_ROOT);
        if pid.parse::<u32>().is_err()
            || (nonce.parse::<u128>().is_err() && !nonce.strip_prefix("writer-").is_some_and(writer_token))
            || !path.is_absolute()
            || path.parent().ok_or_else(invalid)?.canonicalize()? != root
        {
            return Err(invalid());
        }
        let pending = Self::open(&root.join(name))?;
        if !pending.is_current_native() {
            return Err(invalid());
        }
        Ok(pending)
    }

    /// A request waiting for launch is withdrawn when its CLI removes it.
    #[cfg(target_os = "macos")]
    pub fn is_current_native(&self) -> bool {
        use std::os::unix::fs::MetadataExt;

        self.0.metadata().is_ok_and(|metadata| {
            metadata.is_file()
                && metadata.len() == 0
                && metadata.nlink() == 1
                && metadata.uid() == nix::unistd::geteuid().as_raw()
                && metadata.mode() & 0o777 == 0o600
        })
    }

    fn open(path: &Path) -> io::Result<Self> {
        if !fs::symlink_metadata(path)?.is_file() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut options = OpenOptions::new();
        options.write(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK);
        let file = options.open(path)?;
        crate::atomic_file::lock_within(&file, std::time::Duration::ZERO)?;
        let pending = Self(file);
        let metadata = pending.0.metadata()?;
        if !metadata.is_file() || metadata.len() != 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        Ok(pending)
    }

    pub fn acknowledge(mut self) -> io::Result<()> {
        self.0.write_all(RECEIPT)?;
        self.0.sync_all()
    }
}

impl Drop for PendingReceipt {
    fn drop(&mut self) {
        // A concurrent subprocess launch can retain this open file description
        // until exec, even with close-on-exec set. Release the lock here.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_explicit_receipt_fills_only_an_existing_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let receipt = Receipt::create_in(dir.path()).unwrap();
        assert!(!receipt.answered());
        PendingReceipt::open(receipt.path())
            .and_then(PendingReceipt::acknowledge)
            .unwrap();
        assert!(receipt.answered());
        assert!(
            PendingReceipt::open(receipt.path())
                .and_then(PendingReceipt::acknowledge)
                .is_err()
        );
        assert!(receipt.answered());
        let missing = dir.path().join("missing");
        assert!(
            PendingReceipt::open(&missing)
                .and_then(PendingReceipt::acknowledge)
                .is_err()
        );
        assert!(!missing.exists());
        assert!(
            PendingReceipt::open(dir.path())
                .and_then(PendingReceipt::acknowledge)
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn dropping_a_pending_receipt_releases_its_lock_before_an_inherited_descriptor_closes() {
        let dir = tempfile::tempdir().unwrap();
        let receipt = Receipt::create_in(dir.path()).unwrap();
        let pending = PendingReceipt::open(receipt.path()).unwrap();
        // Model a child keeping the same open file description before exec.
        let inherited = pending.0.try_clone().unwrap();

        drop(pending);
        PendingReceipt::open(receipt.path())
            .and_then(PendingReceipt::acknowledge)
            .unwrap();
        assert!(receipt.answered());
        drop(inherited);
    }

    #[test]
    fn receipts_created_in_the_same_clock_tick_are_independent() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        let first = Receipt::create_at(dir.path(), now).unwrap();
        let second = Receipt::create_at(dir.path(), now).unwrap();

        assert_ne!(first.path(), second.path());
        PendingReceipt::open(first.path())
            .and_then(PendingReceipt::acknowledge)
            .unwrap();
        assert!(first.answered());
        assert!(!second.answered());
        PendingReceipt::open(second.path())
            .and_then(PendingReceipt::acknowledge)
            .unwrap();
        assert!(second.answered());

        let first_path = first.path().to_owned();
        drop(first);
        assert!(!first_path.exists());
        assert!(second.answered());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_native_file_open_answers_only_a_private_request_once() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let document = tempfile::NamedTempFile::new_in(NATIVE_ROOT).unwrap();
        let outside = tempfile::tempdir_in(NATIVE_ROOT).unwrap();
        let outside_request = Receipt::create_in(outside.path()).unwrap();
        assert!(PendingReceipt::open_native(document.path()).is_err());
        assert!(PendingReceipt::open_native(outside_request.path()).is_err());

        let request = Receipt::create_native().unwrap();
        let link = Receipt::create_native().unwrap();
        fs::remove_file(link.path()).unwrap();
        symlink(request.path(), link.path()).unwrap();
        assert!(PendingReceipt::open_native(link.path()).is_err());
        fs::remove_file(link.path()).unwrap();
        fs::hard_link(request.path(), link.path()).unwrap();
        assert!(PendingReceipt::open_native(link.path()).is_err());
        drop(link);
        fs::set_permissions(request.path(), fs::Permissions::from_mode(0o644)).unwrap();
        assert!(PendingReceipt::open_native(request.path()).is_err());
        fs::set_permissions(request.path(), fs::Permissions::from_mode(0o600)).unwrap();

        let pending = PendingReceipt::open_native(request.path()).unwrap();
        assert!(!request.answered());
        assert!(PendingReceipt::open_native(request.path()).is_err());
        pending.acknowledge().unwrap();
        assert!(request.answered());
        assert!(PendingReceipt::open_native(request.path()).is_err());
        assert_eq!(document.as_file().metadata().unwrap().len(), 0);
        assert_eq!(fs::metadata(outside_request.path()).unwrap().len(), 0);

        let writer = Receipt::create_writer(&"c".repeat(32)).unwrap();
        PendingReceipt::open_native(writer.path())
            .unwrap()
            .acknowledge()
            .unwrap();
        assert!(writer.answered());
        assert!(Receipt::create_writer("../Invented.odt").is_err());

        let withdrawn = Receipt::create_native().unwrap();
        let pending = PendingReceipt::open_native(withdrawn.path()).unwrap();
        drop(withdrawn);
        assert!(!pending.is_current_native());
    }
}
