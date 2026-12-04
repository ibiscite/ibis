//! What each app may receive: the per-app paste choices (decision 0031,
//! docs/decisions/0031-what-ibis-remembers-per-app.md), shared by every Ibis
//! process that delivers.
//!
//! `apps.json`, beside `settings.json`, holds at most [`MAX_APPS`] app IDs,
//! each with its paste/copy-only choice. Never a window title, document name or
//! citation text. The file is the only copy: every answer reads it and every
//! change rewrites it under a lock that other Ibis processes share, so a
//! desktop app and the daemon never undo each other's choices. An unreadable
//! file grants nothing and keeps a durable delivery-recovery refusal until
//! each app gets an explicit delivery choice. So does a missing file once
//! the store has been written: `apps.json.lock` stays behind, and a store
//! that is gone may have held a Copy only choice.

use ibis_core::contract::picker::PasteChoice;
use ibis_core::destination::{AppId, CopyReason, allows_copy_rule, has_citation_plugins};
use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Apps remembered; the least recently chosen goes first.
pub const MAX_APPS: usize = 200;
/// A file this large was not written by Ibis.
const MAX_BYTES: u64 = 256 * 1024;
/// One lock wait. Writers may retry the delivery lock after a save.
const LOCK_WAIT: Duration = Duration::from_secs(2);
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Remembered {
    app: AppId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy_only: Option<bool>,
    /// The one-time note about reference manager plugins has been shown.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    noted: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    apps: Vec<Remembered>,
    /// Lost delivery choices remain refused until deliberately resolved.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    recovery: bool,
}

fn normalized(app: &AppId) -> AppId {
    AppId {
        system: app.system,
        id: app.normalized(),
    }
}

/// The per-app choices in one file. Holds no state of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grants {
    path: PathBuf,
}

/// Keeps the checked choice stable while the native client writes and posts.
pub(crate) struct PasteLease {
    _lock: fs::File,
    pub(crate) copy_only: bool,
}

/// Read the profile's saved grant and primary Paste setting together. A
/// refused store or settings recovery supplies no consent.
pub fn paste_choice(settings: &Path, app: &AppId) -> Option<PasteChoice> {
    let copy_only = Grants::beside(settings).copy_only(app).ok()?;
    let enabled = paste_consent(&crate::settings::load(settings))?;
    Some(PasteChoice { enabled, copy_only })
}

/// Only settings that can govern native effects may authorize Paste.
pub fn paste_consent(loaded: &crate::settings::Loaded) -> Option<bool> {
    Some(loaded.cites().ok()?.portable.paste())
}

impl Grants {
    pub fn open(path: PathBuf) -> Self {
        Self { path }
    }

    /// The file beside a profile's `settings.json`.
    pub fn beside(settings: &Path) -> Self {
        Self::open(settings.with_file_name("apps.json"))
    }

    /// A lost store has no answer until the person sets or clears this rule.
    pub fn copy_only(&self, app: &AppId) -> Result<bool, CopyReason> {
        let app = normalized(app);
        let file = self.current().map_err(|_| CopyReason::PasteUnavailable)?;
        match file
            .apps
            .iter()
            .find(|entry| entry.app == app)
            .and_then(|entry| entry.copy_only)
        {
            Some(copy_only) => Ok(copy_only),
            None if file.recovery => Err(CopyReason::PasteUnavailable),
            None => Ok(false),
        }
    }

    pub(crate) fn copy_only_apps(&self, system: ibis_core::destination::System) -> io::Result<Vec<String>> {
        let mut apps: Vec<_> = self
            .current()?
            .apps
            .into_iter()
            .filter(|entry| entry.copy_only == Some(true) && entry.app.system == system && allows_copy_rule(&entry.app))
            .map(|entry| entry.app.id)
            .collect();
        apps.sort_unstable();
        Ok(apps)
    }

    pub(crate) fn paste_lease(&self, app: &AppId) -> Result<PasteLease, CopyReason> {
        let lock = self
            .delivery_lock(Duration::ZERO)
            .map_err(|_| CopyReason::PasteUnavailable)?;
        let copy_only = self.copy_only(app)?;
        Ok(PasteLease { _lock: lock, copy_only })
    }

    fn delivery_lock(&self, wait: Duration) -> io::Result<fs::File> {
        // A read can lease a new profile. Only the writer's lock marks a
        // grant store that was written before and subsequently went missing.
        let lock = open_private(&self.path.with_extension("json.delivery.lock"))?;
        lock_within(&lock, wait)?;
        Ok(lock)
    }

    /// Set or remove the one per-app delivery rule.
    pub fn set_copy_only(&self, app: &AppId, copy_only: bool) -> io::Result<()> {
        let app = normalized(app);
        if !valid_app(&app) || !allows_copy_rule(&app) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "this app needs no delivery rule",
            ));
        }
        self.change(|file| {
            let noted = file.apps.iter().any(|entry| entry.app == app && entry.noted);
            file.apps.retain(|entry| entry.app != app);
            // In recovery, an explicit removal also resolves the lost choice for this app.
            let rule = (copy_only || file.recovery).then_some(copy_only);
            if rule.is_some() || noted {
                file.apps.push(Remembered {
                    app,
                    copy_only: rule,
                    noted,
                });
            }
            Ok(())
        })
    }

    /// Whether a paste into `app` should show the one-time plugin note. It
    /// depends only on the app ID. Saying yes records it, so it shows once; a
    /// failed save says no, and the next paste tries again.
    pub fn take_plugin_note(&self, app: &AppId) -> bool {
        if !has_citation_plugins(app) || self.current().is_ok_and(|file| file.recovery) {
            return false;
        }
        let app = normalized(app);
        if !valid_app(&app) {
            return false;
        }
        self.change(|file| match file.apps.iter_mut().find(|entry| entry.app == app) {
            Some(entry) if entry.noted => Err(io::ErrorKind::AlreadyExists.into()),
            Some(entry) => {
                entry.noted = true;
                Ok(())
            }
            None => {
                file.apps.push(Remembered {
                    app,
                    copy_only: None,
                    noted: true,
                });
                Ok(())
            }
        })
        .is_ok()
    }

    /// The saved file, or an empty one that needs recovery when what is saved
    /// is not a file Ibis wrote, or was written once and is gone. A read that
    /// fails for another reason, such as a moment's sharing violation on
    /// Windows, is an error and changes nothing.
    fn current(&self) -> io::Result<File> {
        self.current_after(self.lock_path().exists())
    }

    /// `written` says whether this store has been written before: its lock
    /// file outlives every change, so only a new profile has neither.
    fn current_after(&self, written: bool) -> io::Result<File> {
        match read(&self.path) {
            Ok(file) => Ok(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound && !written => Ok(File::default()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(File {
                recovery: true,
                ..File::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Ok(File {
                recovery: true,
                ..File::default()
            }),
            Err(error) => Err(error),
        }
    }

    /// Read, change and replace the file while holding its lock, so two
    /// processes changing different apps both keep their change.
    fn change(&self, change: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        if let Some(directory) = self.path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        let saved_before = self.saved_at();
        let _delivery = self.delivery_lock(LOCK_WAIT).or_else(|error| {
            // Several slow saves can use up one wait even as writers make progress.
            if error.kind() == io::ErrorKind::WouldBlock
                && self
                    .saved_at()
                    .is_some_and(|saved_after| Some(saved_after) != saved_before)
            {
                self.delivery_lock(LOCK_WAIT)
            } else {
                Err(error)
            }
        })?;
        let written = self.lock_path().exists();
        let lock = open_private(&self.lock_path())?;
        lock_within(&lock, LOCK_WAIT)?;
        let mut file = self.current_after(written)?;
        change(&mut file)?;
        if file.apps.len() > MAX_APPS {
            let disposable = file
                .apps
                .iter()
                .position(|entry| entry.copy_only.is_none())
                .ok_or_else(|| io::Error::other("too many app rules"))?;
            if disposable == file.apps.len() - 1 {
                return Err(io::Error::other("the app rule store is full"));
            }
            file.apps.remove(disposable);
        }
        write(&self.path, &file)
    }

    fn saved_at(&self) -> Option<SystemTime> {
        fs::metadata(&self.path).and_then(|metadata| metadata.modified()).ok()
    }

    fn lock_path(&self) -> PathBuf {
        self.path.with_extension("json.lock")
    }
}

/// An app ID Ibis can store: what the reader accepts, checked before writing.
fn valid_app(app: &AppId) -> bool {
    !app.id.is_empty() && !app.id.chars().any(char::is_control)
}

fn read(path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut text = String::new();
    fs::File::open(path)?.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too large"));
    }
    let mut file: File = serde_json::from_str(&text).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    if file.version != VERSION || file.apps.len() > MAX_APPS {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    let mut ids = std::collections::HashSet::new();
    for entry in &mut file.apps {
        entry.app = normalized(&entry.app);
        if !valid_app(&entry.app) || !ids.insert(entry.app.clone()) {
            return Err(io::Error::from(io::ErrorKind::InvalidData));
        }
    }
    Ok(file)
}

/// Write the whole file beside the old one, then swap it in, so a crash
/// leaves either file whole.
fn write(path: &Path, file: &File) -> io::Result<()> {
    let json = serde_json::to_string_pretty(&File {
        version: VERSION,
        apps: file.apps.clone(),
        recovery: file.recovery,
    })?;
    if json.len() as u64 + 1 > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "too large"));
    }
    AtomicFile::new(path, format!("{json}\n").as_bytes())?.replace()
}

#[cfg(test)]
mod tests;
