//! Disposable search text. The lock generation prevents an extraction started
//! before a purge from putting the words back afterwards.
use super::*;
use ibis_os::{
    atomic_file::{AtomicFile, FileLock, open_private},
    paths::{open_private_file, private_cache_folder, private_folder},
};
use ibis_sources::{identity::cache_dir, pdf::PdfReader};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

const LIMIT: u64 = 64 * 1024 * 1024;
const ENTRY: u64 = 20 * 1024 * 1024;
// Version 1 held joined PageWords text. Passage detection needs physical
// lines, so cache extractor output and reject entries without those lines.
const VERSION: &str = "page-lines-2";

pub(super) struct Session {
    root: PathBuf,
    generation: u64,
}

fn locked(root: &Path) -> io::Result<(FileLock, u64)> {
    // All processes keep the same lock inode. Its length is the purge counter.
    let file = open_private(&root.join("pdf-words.lock"))?;
    let lock = FileLock::acquire(file, Duration::from_secs(5))?;
    let generation = lock.file().metadata()?.len();
    Ok((lock, generation))
}

pub(super) fn open(libraries: &[(PathBuf, LibraryId)]) -> Option<Session> {
    let root = cache_dir()?;
    private_folder(&root).ok()?;
    let root = root.canonicalize().ok()?;
    for (path, _) in libraries {
        let file = path.canonicalize().ok()?;
        if root.starts_with(file.parent()?) || file.starts_with(root.join("pdf-words")) {
            return None;
        }
    }
    let (lock, mut generation) = locked(&root).ok()?;
    if generation % 2 != 0 {
        if !purge(&root, lock.file(), generation) {
            return None;
        }
        generation = lock.file().metadata().ok()?.len();
    }
    private_cache_folder(&root.join("pdf-words")).ok()?;
    Some(Session { root, generation })
}

fn owned(entry: &fs::DirEntry) -> bool {
    entry.file_name().to_str().is_some_and(|name| {
        let base = match name.split_once(".tmp-") {
            Some((name, n)) if n.parse::<u16>().is_ok() => name,
            _ => name,
        };
        base.len() == 64 && base.bytes().all(|b| b.is_ascii_hexdigit())
    })
}

pub(super) fn clear() {
    let Some(root) = cache_dir() else { return };
    if !fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok((lock, generation)) = locked(&root) else { return };
    purge(&root, lock.file(), generation);
}

// Remember only the fingerprint of the selected file. If settings changed
// outside Ibis, the next opening retires its words under the writers' lock.
pub(crate) fn observe_library(path: &Path, saved: &crate::settings::Loaded) {
    if ibis_os::paths::settings_file().as_deref() != Some(path) {
        return;
    }
    let Some(root) = cache_dir() else { return };
    let marker = root.join("pdf-words.library");
    let current = match saved.cites() {
        Ok(settings) => match &settings.portable.library {
            Some(crate::settings::LibrarySetting::Bibtex(file)) => {
                Some(Fingerprint::of_bytes(file.as_os_str().as_encoded_bytes()))
            }
            _ => None,
        },
        Err(_) if !path.exists() => None,
        Err(_) => return,
    };
    if current.is_none() && !marker.exists() {
        return;
    }
    if private_folder(&root).is_err() {
        return;
    }
    let Ok((lock, generation)) = locked(&root) else { return };
    if marker.exists() {
        let mut previous = String::new();
        if let Ok(file) = open_private_file(&marker) {
            let _ = file.take(65).read_to_string(&mut previous);
        }
        if current.as_ref().is_some_and(|id| id.as_str() == previous) {
            return;
        }
        SETTINGS.fetch_add(1, Ordering::Release);
        if !purge(&root, lock.file(), generation) {
            return;
        }
    }
    if let Some(id) = current {
        let _ = AtomicFile::new(&marker, id.as_str().as_bytes()).and_then(AtomicFile::replace);
    } else {
        let _ = fs::remove_file(marker);
    }
}

// An odd generation means cleanup was interrupted. No session can use it.
fn purge(root: &Path, lock: &File, generation: u64) -> bool {
    let pending = generation | 1;
    if lock.set_len(pending).is_err() {
        return false;
    }
    let dir = root.join("pdf-words");
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => {
            let Ok(entries) = fs::read_dir(&dir) else { return false };
            let mut clean = true;
            for entry in entries {
                let Ok(entry) = entry else {
                    clean = false;
                    continue;
                };
                if owned(&entry) && fs::remove_file(entry.path()).is_err() {
                    clean = false;
                }
            }
            if !clean {
                return false;
            }
            let _ = fs::remove_dir(dir);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return false,
    }
    lock.set_len(pending + 1).is_ok()
}

impl Session {
    fn lock(&self) -> Option<FileLock> {
        let (lock, generation) = locked(&self.root).ok()?;
        (generation == self.generation && fs::symlink_metadata(self.root.join("pdf-words")).ok()?.is_dir())
            .then_some(lock)
    }

    fn read(&self, path: &Path, revision: &str) -> Option<Vec<String>> {
        let _lock = self.lock()?;
        let meta = fs::symlink_metadata(path).ok()?;
        if !meta.is_file() || meta.len() > ENTRY {
            return None;
        }
        let mut data = String::new();
        open_private_file(path)
            .ok()?
            .take(ENTRY + 1)
            .read_to_string(&mut data)
            .ok()?;
        let (header, body) = data.split_once('\n')?;
        if header
            != format!(
                "{VERSION} {revision} {}",
                Fingerprint::of_bytes(body.as_bytes()).as_str()
            )
        {
            return None;
        }
        serde_json::from_str(body).ok()
    }

    fn write(&self, path: &Path, revision: &str, pages: &[String], permitted: &dyn Fn() -> bool) -> Option<()> {
        let body = serde_json::to_string(pages).ok()?;
        let data = format!(
            "{VERSION} {revision} {}\n{body}",
            Fingerprint::of_bytes(body.as_bytes()).as_str()
        );
        let mut total = data.len() as u64;
        if total > ENTRY {
            return None;
        }
        let _lock = self.lock()?;
        if !permitted() {
            return None;
        }
        let mut entries = Vec::new();
        let mut temporary = Vec::new();
        for entry in fs::read_dir(path.parent()?).ok()? {
            let entry = entry.ok()?;
            if !owned(&entry) {
                continue;
            }
            let meta = entry.metadata().ok()?;
            if entry.path() == path {
                continue;
            }
            if entry.file_name().to_str()?.contains(".tmp") {
                temporary.push(entry.path());
                continue;
            }
            total = total.checked_add(meta.len())?;
            entries.push((meta.modified().ok()?, entry.path(), meta.len()));
        }
        if total > LIMIT {
            entries.sort_unstable();
        }
        let staged = AtomicFile::new(path, data.as_bytes()).ok()?;
        if !permitted() {
            return None;
        }
        staged.replace_unflushed().ok()?;
        for file in temporary {
            let _ = fs::remove_file(file);
        }
        for (_, file, len) in entries {
            if total <= LIMIT {
                break;
            }
            fs::remove_file(file).ok()?;
            total -= len;
        }
        Some(())
    }
}

pub(super) fn pages(
    cache: Option<&Session>,
    id: &ItemRef,
    reader: &PdfReader,
    path: &Path,
    stop: Arc<dyn Fn() -> bool + Send + Sync>,
    grant: &Revision,
    observed: &mut Option<ibis_sources::pdf::PdfStamp>,
) -> Result<(FileText, Vec<String>), Refusal> {
    if !grant.permitted() {
        return Err(Refusal::Unavailable);
    }
    let (stamp, bytes) = PdfReader::attachment_snapshot(path, stop.clone())?;
    *observed = Some(stamp);
    let revision = Fingerprint::of_bytes(&bytes);
    let read = FileText {
        path: path.into(),
        digest: revision.clone(),
    };
    let file = cache.map(|cache| {
        let name = Fingerprint::of_bytes(format!("{}:{}", id.library.as_str(), id.key).as_bytes());
        (cache, cache.root.join("pdf-words").join(name.as_str()))
    });
    if let Some((cache, file)) = &file
        && let Some(pages) = cache.read(file, revision.as_str())
    {
        return Ok((read, pages));
    }
    if !grant.permitted() {
        return Err(Refusal::Unavailable);
    }
    let pages = reader.snapshot_text(Arc::new(bytes), &*stop)?;
    if stop() || !grant.permitted() {
        return Err(Refusal::Unavailable);
    }
    if let Some((cache, file)) = file {
        let _ = cache.write(&file, revision.as_str(), &pages, &|| !stop() && grant.permitted());
    }
    Ok((read, pages))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn processes_share_the_bound_and_purge_invalidates_old_writers() {
        let dir = tempfile::tempdir().unwrap();
        if std::env::var_os("IBIS_CACHE_CHILD").is_none() {
            crate::test_support::mark_test_profile(dir.path()).unwrap();
            let start = |child: &str| {
                let test = concat!(
                    "service::search_content::cache::tests::",
                    "processes_share_the_bound_and_purge_invalidates_old_writers"
                );
                std::process::Command::new(std::env::current_exe().unwrap())
                    .env("IBIS_CONFIG_DIR", dir.path())
                    .env("IBIS_CACHE_CHILD", child)
                    .args(["--exact", test])
                    .spawn()
                    .unwrap()
            };
            for mut child in ["checks", "writes"].map(start) {
                assert!(child.wait().unwrap().success());
            }
            let words = dir.path().join("cache/com.ibiscite.ibis/pdf-words");
            assert!(words.read_dir().unwrap().count() > 0);
            // Alone: nobody can open the cache while its folder takes no changes.
            #[cfg(unix)]
            assert!(start("read-only").wait().unwrap().success());
            return;
        }
        let session = open(&[]).unwrap();
        let words = session.root.join("pdf-words");
        let file = words.join("a".repeat(64));
        let child = std::env::var("IBIS_CACHE_CHILD").unwrap();
        if child == "writes" {
            for _ in 0..12 {
                let _ = session.write(&file, "v", &["words".into()], &|| true);
            }
            return;
        }
        #[cfg(unix)]
        if child == "read-only" {
            session.write(&file, "v", &["words".into()], &|| true).unwrap();
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&words, fs::Permissions::from_mode(0o500)).unwrap();
            // Permissions stop no one who runs as root.
            if File::create(words.join("probe")).is_err() {
                clear();
                assert!(file.exists());
                assert!(session.read(&file, "v").is_none());
                assert!(open(&[]).is_none());
                fs::set_permissions(&words, fs::Permissions::from_mode(0o700)).unwrap();
                assert!(open(&[]).is_some());
                assert!(!file.exists());
            }
            fs::set_permissions(&words, fs::Permissions::from_mode(0o700)).unwrap();
            return;
        }
        let library = session.root.join("library.bib");
        fs::write(&library, []).unwrap();
        assert!(open(&[(library, LibraryId::new("sample").unwrap())]).is_none());
        let large = words.join("b".repeat(64));
        {
            let _lock = session.lock().unwrap();
            File::create(&large).unwrap().set_len(LIMIT).unwrap();
        }
        session.write(&file, "v", &["words".into()], &|| true).unwrap();
        assert!(!large.exists());
        assert!(session.write(&file, "next", &["denied".into()], &|| false).is_none());
        assert!(file.exists(), "a denied write removed cached words");
        let first = std::cell::Cell::new(true);
        assert!(
            session
                .write(&file, "next", &["denied".into()], &|| first.replace(false))
                .is_none()
        );
        assert_eq!(session.read(&file, "v").unwrap(), ["words"]);
        clear();
        assert!(session.write(&file, "v", &["stale".into()], &|| true).is_none());
        let fresh = open(&[]).unwrap();
        fresh.write(&file, "v", &["words".into()], &|| true).unwrap();
    }
}
