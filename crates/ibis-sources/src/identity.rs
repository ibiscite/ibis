//! Library ids: stable on this computer and meaningless anywhere else.
//!
//! An id is a digest of the source's identity and a private random key, so a
//! seen id cannot confirm a guessed path. The key is created once per person and
//! kept beside the app's settings, shared by the app and the `ibis` command, so
//! both name a library the same way across runs. Without a key file (a test, a
//! read-only home) ids hold for this process only; they are never guessable, and
//! an old id then finds nothing rather than something else.
use ibis_core::contract::LibraryId;
use ibis_core::contract::LibraryKind;
use ibis_os::atomic_file::AtomicFile;
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    sync::OnceLock,
};

const KEY_BYTES: usize = 32;
/// Kept in the app's original settings folder whichever build runs, so every
/// channel and the command agree with it.
const KEY_FILE: &str = "com.ibiscite.ibis/library-ids.key";

type Key = [u8; KEY_BYTES];

static FILE: OnceLock<(PathBuf, bool)> = OnceLock::new();
static KEY: OnceLock<(Key, bool)> = OnceLock::new();

/// The settings root for the current platform, with an explicit override.
pub fn config_dir() -> Option<PathBuf> {
    ibis_os::paths::config_dir()
}

/// Per-user cache shared by the desktop and CLI.
pub fn cache_dir() -> Option<PathBuf> {
    Some(ibis_os::paths::cache_dir()?.join("com.ibiscite.ibis"))
}

/// Use the person's saved key from the first library on, writing one if
/// `create` allows it. Nothing is read or written until a library needs an id.
pub fn use_saved_key(create: bool) -> Result<(), KeyAlreadyChosen> {
    match config_dir() {
        Some(directory) => use_key_file(directory.join(KEY_FILE), create),
        None => Ok(()),
    }
}

/// Choose the key file before the first id is made. Choosing the same file
/// again is fine; a different choice, or one after ids were made with this
/// process's own key, is refused, because ids already given out would no
/// longer match.
pub fn use_key_file(path: PathBuf, create: bool) -> Result<(), KeyAlreadyChosen> {
    let chosen = (path, create);
    if FILE.get().is_none() && KEY.get().is_some() {
        return Err(KeyAlreadyChosen);
    }
    match FILE.set(chosen.clone()) {
        Ok(()) => Ok(()),
        Err(_) if FILE.get() == Some(&chosen) => Ok(()),
        Err(_) => Err(KeyAlreadyChosen),
    }
}

/// Library ids were already made with another key, so this process keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyAlreadyChosen;
impl std::fmt::Display for KeyAlreadyChosen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("library ids were already made with another key")
    }
}
impl std::error::Error for KeyAlreadyChosen {}

/// Whether ids made in this process last beyond it.
pub fn ids_last() -> bool {
    key(true).1
}

/// Observe the process key without creating or repairing a saved file. This
/// must precede source inspection, even if the host normally permits writes.
pub fn inspect_saved_key() -> bool {
    key(false).1
}

/// The id of the source that `parts` identify. Parts are length-framed, so two
/// different identities can never concatenate to the same input.
pub(crate) fn library_id(kind: LibraryKind, parts: &[&[u8]]) -> LibraryId {
    let mut identity = Vec::with_capacity(KEY_BYTES + 64);
    identity.extend_from_slice(&key(true).0);
    identity.push(kind as u8);
    for part in parts {
        identity.extend_from_slice(&(part.len() as u64).to_le_bytes());
        identity.extend_from_slice(part);
    }
    LibraryId::digest(&identity)
}

fn key(allow_create: bool) -> &'static (Key, bool) {
    KEY.get_or_init(|| {
        match FILE.get() {
            Some((path, create)) => saved(path, allow_create && *create).ok(),
            None if !allow_create => config_dir().and_then(|dir| saved(&dir.join(KEY_FILE), false).ok()),
            None => None,
        }
        .map_or_else(|| (random(), false), |key| (key, true))
    })
}

fn random() -> Key {
    let mut key = [0; KEY_BYTES];
    if getrandom::fill(&mut key).is_err() {
        // Nothing else here can fail this way; still never a known key.
        use std::hash::{BuildHasher, Hasher};
        for chunk in key.chunks_mut(8) {
            let word = std::collections::hash_map::RandomState::new().build_hasher().finish();
            chunk.copy_from_slice(&word.to_le_bytes());
        }
    }
    key
}

fn saved(path: &Path, create: bool) -> io::Result<Key> {
    match read(path) {
        Ok(Some(key)) => return Ok(key),
        // Never repaired: another process may be relying on what is there,
        // and a key that cannot be read costs only lasting ids. Doctor says so.
        Ok(None) => return Err(io::ErrorKind::InvalidData.into()),
        Err(error) if create && error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let directory = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(directory)?;
    publish(path, AtomicFile::new(path, hex(&random()).as_bytes()))
}

fn publish(path: &Path, staged: io::Result<AtomicFile>) -> io::Result<Key> {
    // Windows can deny reuse of a temporary name while another writer's
    // sibling is being deleted. Accept only a readable key that won the race.
    #[cfg(windows)]
    if let Err(error) = &staged
        && error.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED.cast_signed())
        && let Ok(Some(key)) = read(path)
    {
        return Ok(key);
    }
    match staged?.create() {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
        _ => read(path)?.ok_or(io::ErrorKind::InvalidData.into()),
    }
}

/// `None` when the file holds no usable key.
#[allow(clippy::disallowed_methods)]
fn read(path: &Path) -> io::Result<Option<Key>> {
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = String::new();
    let limit = KEY_BYTES as u64 * 2 + 1;
    if std::fs::File::open(path)?
        .take(limit)
        .read_to_string(&mut text)
        .is_err()
    {
        return Ok(None);
    }
    Ok(parse(&text))
}

fn parse(text: &str) -> Option<Key> {
    let mut key = [0; KEY_BYTES];
    if text.len() != KEY_BYTES * 2 || !text.is_ascii() {
        return None;
    }
    for (byte, pair) in key.iter_mut().zip(text.as_bytes().chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(key)
}

fn hex(key: &Key) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_key_is_made_once_and_kept_and_a_damaged_one_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep/library-ids.key");
        assert_eq!(saved(&path, false).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!path.exists(), "a read-only caller writes nothing");
        let first = saved(&path, true).unwrap();
        assert_eq!(saved(&path, true).unwrap(), first);
        assert_eq!(saved(&path, false).unwrap(), first);
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        for damage in ["", "short", &"z".repeat(64), &"a".repeat(200)] {
            std::fs::write(&path, damage).unwrap();
            assert_eq!(saved(&path, true).unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), damage);
        }
    }

    #[test]
    fn an_unusable_location_fails_instead_of_blocking_or_replacing_it() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("library-ids.key");
        std::fs::create_dir(&folder).unwrap();
        assert!(saved(&folder, true).is_err());
        assert!(folder.is_dir());
        let blocked = dir.path().join("file");
        std::fs::write(&blocked, "").unwrap();
        assert!(saved(&blocked.join("library-ids.key"), true).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn denied_staging_accepts_only_a_readable_winner() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Foundation::ERROR_ACCESS_DENIED;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library-ids.key");
        let code = ERROR_ACCESS_DENIED.cast_signed();
        let denied = || publish(&path, Err(io::Error::from_raw_os_error(code)));
        assert_eq!(denied().unwrap_err().raw_os_error(), Some(code));
        assert!(!path.exists());
        std::fs::write(&path, "broken").unwrap();
        assert_eq!(denied().unwrap_err().raw_os_error(), Some(code));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "broken");

        let winner = [42; KEY_BYTES];
        std::fs::write(&path, hex(&winner)).unwrap();
        let locked = std::fs::File::options().read(true).share_mode(0).open(&path).unwrap();
        assert_eq!(denied().unwrap_err().raw_os_error(), Some(code));
        drop(locked);
        assert_eq!(denied().unwrap(), winner);
        assert_eq!(saved(&path, false).unwrap(), winner);
        assert!(publish(&path, Err(io::ErrorKind::Other.into())).is_err());
    }

    #[test]
    fn two_processes_saving_at_once_agree_on_one_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library-ids.key");
        let workers: Vec<_> = (0..8)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || saved(&path, true).unwrap())
            })
            .collect();
        let keys: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        assert!(keys.iter().all(|key| *key == keys[0]));
    }
}
