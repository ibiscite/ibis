//! What the sheet rendered, kept in the session and never in the share itself.
use super::Work;
use crate::service::{PDF_FOLDER, PackFile};
use ibis_os::checked_file::resident;
use ibis_sources::zotero_local::closed::{unlinked_file_identity, with_local_file};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub(in crate::home) struct Staged {
    layout: Layout,
    digest: [u8; 32],
}

enum Layout {
    File(u64),
    Folder(BTreeMap<PathBuf, u64>),
}

impl Work {
    fn remember_staged(&self, path: &Path, staged: Staged) {
        let name = path.to_string_lossy().into_owned();
        let staged = Arc::new(staged);
        self.progress.update(|job, _| {
            job.staged.insert(name, staged);
        });
    }

    pub(in crate::home) fn remember_file(&self, path: &Path, bytes: &[u8]) {
        self.remember_staged(
            path,
            Staged {
                layout: Layout::File(bytes.len() as u64),
                digest: Sha256::digest(bytes).into(),
            },
        );
    }

    pub(in crate::home) fn remember_pack(&self, path: &Path, folder: bool, files: &[PackFile]) -> Result<(), String> {
        let staged = Staged::pack(path, folder, files, || self.cancel.is_cancelled())
            .map_err(|_| self.words.get("home-report-changed"))?;
        self.remember_staged(path, staged);
        Ok(())
    }
}

impl Staged {
    fn pack(path: &Path, folder: bool, files: &[PackFile], stopped: impl Fn() -> bool) -> io::Result<Self> {
        let layout = if folder {
            // Only the renderer can name a member. A disk listing cannot add one.
            Layout::Folder(files.iter().map(|f| (PathBuf::from(&f.path), f.bytes)).collect())
        } else {
            Layout::File(path.symlink_metadata()?.len())
        };
        let digest = layout.read(path, None, None, stopped)?;
        Ok(Self { layout, digest })
    }

    pub(super) fn save_folder(&self, source: &Path, destination: &Path, stopped: impl Fn() -> bool) -> io::Result<()> {
        let stage = ibis_os::atomic_file::StagedDir::new(destination)?;
        if self.layout.read(source, None, Some(stage.path()), &stopped)? != self.digest || stopped() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        stage.create()
    }

    pub(super) fn is_folder(&self) -> bool {
        matches!(self.layout, Layout::Folder(_))
    }

    pub(super) fn verify(&self, path: &Path, save: bool, stopped: impl Fn() -> bool) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        let digest = self.layout.read(path, save.then_some(&mut bytes), None, stopped)?;
        if digest != self.digest {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(bytes)
    }
}

impl Layout {
    fn read(
        &self,
        path: &Path,
        mut save: Option<&mut Vec<u8>>,
        folder: Option<&Path>,
        stopped: impl Fn() -> bool,
    ) -> io::Result<[u8; 32]> {
        // Resolve the cache's own ancestors (e.g. /var on macOS), never a
        // stage, the offered file or anything inside an offered folder.
        let stage = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let root = stage.parent().ok_or(io::ErrorKind::InvalidInput)?;
        check_directory(root)?;
        let relative = path.strip_prefix(root).map_err(io::Error::other)?;
        let path = ibis_sources::plain_disk(&ibis_sources::real_path(root)?).join(relative);
        let mut digest = Sha256::new();
        let mut buffer = vec![0; 64 * 1024];
        let mut read = |path: &Path, size: u64, mut output: Option<fs::File>| -> io::Result<()> {
            if stopped() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let mut file = with_local_file(path, Arc::new(|| false), Duration::from_secs(10), |file| file)
                .map_err(|_| io::ErrorKind::InvalidData)?
                .ok_or(io::ErrorKind::NotFound)?;
            let check = |file: &fs::File| -> io::Result<()> {
                let info = file.metadata()?;
                if info.len() != size || unlinked_file_identity(file, &info).is_none() {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                Ok(())
            };
            check(&file)?;
            if let Some(bytes) = &mut save {
                let capacity = usize::try_from(size).map_err(io::Error::other)?;
                bytes.try_reserve_exact(capacity).map_err(io::Error::other)?;
            }
            let mut remaining = size;
            while remaining > 0 {
                if stopped() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                let n = remaining.min(buffer.len() as u64) as usize;
                file.read_exact(&mut buffer[..n])?;
                digest.update(&buffer[..n]);
                if let Some(out) = &mut output {
                    std::io::Write::write_all(out, &buffer[..n])?;
                }
                if let Some(bytes) = &mut save {
                    bytes.extend_from_slice(&buffer[..n]);
                }
                remaining -= n as u64;
            }
            if let Some(out) = output {
                out.sync_all()?;
            }
            check(&file)
        };
        match self {
            Self::File(size) => read(&path, *size, None)?,
            Self::Folder(files) => {
                // Check the names before reading, and again in case an entry
                // appeared while a large attachment was being checked.
                check_members(&path, files)?;
                // Fixed names, order and lengths make each byte belong to exactly one file.
                for (name, size) in files {
                    let output = folder
                        .map(|dir| {
                            let target = dir.join(name);
                            if name.starts_with(PDF_FOLDER) {
                                fs::create_dir_all(dir.join(PDF_FOLDER))?;
                            }
                            fs::File::create_new(target)
                        })
                        .transpose()?;
                    read(&path.join(name), *size, output)?;
                }
                check_members(&path, files)?;
            }
        }
        Ok(digest.finalize().into())
    }
}

pub(super) fn check_directory(path: &Path) -> io::Result<()> {
    let info = path.symlink_metadata()?;
    if !info.is_dir() || !resident(&info) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

/// A pack has just one possible subfolder. Never descend into an added folder
/// or accept a link, even to an unchanged member of the same pack.
fn check_members(path: &Path, files: &BTreeMap<PathBuf, u64>) -> io::Result<()> {
    let attachments = files.keys().any(|name| name.starts_with(PDF_FOLDER));
    let mut count = 0;
    let mut visit = |dir: &Path| -> io::Result<()> {
        check_directory(dir)?;
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let member = entry.path();
            let name = member.strip_prefix(path).map_err(io::Error::other)?;
            if attachments && name == Path::new(PDF_FOLDER) {
                continue;
            }
            let info = entry.metadata()?;
            if !info.is_file() || !resident(&info) || files.get(name) != Some(&info.len()) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            count += 1;
        }
        Ok(())
    };
    visit(path)?;
    if attachments {
        visit(&path.join(PDF_FOLDER))?;
    }
    if count != files.len() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Engine;
    use crate::home::{Job, Progress, Session, Words};
    use ibis_core::contract::{Language, home::HomeSaveShareRequest};
    use ibis_os::sync::MutexExt;
    use std::time::Instant;

    #[test]
    fn share_saves_and_hands_off_only_the_rendered_bytes() {
        let session = Session::default();
        let changes = crate::events::Feed::default().subscribe(|| {}).unwrap();
        let words = Words(Language::English);
        let job = Job::new(1, words, Arc::new(changes), true, false);
        session.state.recover_lock().last = Some(job);
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.json");
        let mut work = Work::local(&settings, words, Engine::new().unwrap());
        work.progress = Progress {
            id: 1,
            session: Arc::downgrade(&session.state),
        };
        let stage = work.stage(None).unwrap();
        let path = stage.path().join("List.txt");
        fs::write(&path, "Light").unwrap();
        work.remember_file(&path, b"Light");
        // Exclusions can delay release until after the file has changed.
        fs::write(&path, "Night").unwrap();
        work.progress.update(|job, _| {
            job.released.push(path.to_string_lossy().into_owned());
            Arc::make_mut(&mut job.state).running = false;
        });
        let save = |destination: Option<&Path>| {
            session
                .save_share(
                    HomeSaveShareRequest {
                        language: Language::English,
                        library_file: None,
                        path: path.to_string_lossy().into_owned(),
                        folder: None,
                        destination: destination.map(|p| p.to_string_lossy().into_owned()),
                        replace: false,
                    },
                    &work.engine,
                    Engine::new,
                    &settings,
                    Instant::now() + Duration::from_secs(10),
                )
                .problem
        };
        let target = dir.path().join("Saved.txt");
        assert!(save(None).is_some());
        assert!(save(Some(&target)).is_some());
        assert!(!target.exists());
        fs::write(&path, "Light").unwrap();
        assert_eq!(save(None), None);
        assert_eq!(save(Some(&target)), None);
        assert_eq!(fs::read(target).unwrap(), b"Light");
    }

    #[test]
    fn a_zip_is_checked_as_one_file_and_never_through_a_link() {
        let stage = tempfile::tempdir().unwrap();
        let path = stage.path().join("Pack.zip");
        fs::write(&path, "first").unwrap();
        let staged = Staged::pack(&path, false, &[], || false).unwrap();
        assert_eq!(staged.verify(&path, true, || false).unwrap(), b"first");
        fs::write(&path, "other").unwrap();
        assert!(staged.verify(&path, false, || false).is_err());
        #[cfg(unix)]
        {
            let other = stage.path().join("Other.zip");
            fs::write(&other, "first").unwrap();
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(&other, &path).unwrap();
            assert!(staged.verify(&path, true, || false).is_err());
        }
    }

    #[test]
    fn folder_share_requires_exact_members_and_contents() {
        let stage = tempfile::tempdir().unwrap();
        let path = stage.path().join("Pack");
        let attachments = path.join(PDF_FOLDER);
        fs::create_dir_all(&attachments).unwrap();
        let list = path.join("List.txt");
        let pdf = attachments.join("Light.pdf");
        fs::write(&list, "Light").unwrap();
        fs::write(&pdf, "pages").unwrap();
        let files = [
            PackFile {
                path: "List.txt".into(),
                bytes: 5,
            },
            PackFile {
                path: format!("{PDF_FOLDER}/Light.pdf"),
                bytes: 5,
            },
        ];
        let capture = || Staged::pack(&path, true, &files, || false);
        let staged = capture().unwrap();
        let approved = || staged.verify(&path, false, || false).is_ok();
        assert!(approved());
        fs::write(&pdf, "other").unwrap();
        assert!(!approved());
        fs::write(&pdf, "pages").unwrap();
        let extra = attachments.join(".hidden");
        fs::write(&extra, "private").unwrap();
        assert!(!approved());
        assert!(capture().is_err());
        fs::remove_file(&extra).unwrap();
        fs::create_dir(&extra).unwrap();
        assert!(!approved());
        fs::remove_dir(&extra).unwrap();
        fs::hard_link(&pdf, stage.path().join("alias")).unwrap();
        assert!(!approved());
        fs::remove_file(stage.path().join("alias")).unwrap();
        fs::remove_file(&list).unwrap();
        assert!(!approved());
        #[cfg(unix)]
        {
            let other = stage.path().join("same.txt");
            fs::write(&other, "Light").unwrap();
            std::os::unix::fs::symlink(&other, &list).unwrap();
            assert!(!approved());
            fs::remove_file(&list).unwrap();
            fs::write(&list, "Light").unwrap();
            assert!(approved());
            let moved = stage.path().join("Moved");
            fs::rename(&attachments, &moved).unwrap();
            std::os::unix::fs::symlink(&moved, &attachments).unwrap();
            assert!(!approved());
        }
    }
}
