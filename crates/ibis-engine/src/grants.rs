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
use ibis_core::contract::settings::AppDelivery;
use ibis_core::destination::{
    AppId, AppPaste, CopyReason, PasteSafety, System, finds_in_app, has_citation_plugins, lookup,
};
use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Apps remembered; the oldest entry without a delivery choice goes first.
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
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    paste: Option<AppPaste>,
    /// Only unlisted apps need a location binding to offer Paste in Settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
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
    pub(crate) preference: Option<AppPaste>,
}

/// Read the profile's saved grant and primary Paste setting together. A
/// refused store or settings recovery supplies no consent.
pub fn paste_choice(settings: &Path, app: &AppId, identity: Option<&str>) -> Option<PasteChoice> {
    let preference = Grants::beside(settings).paste_for(app, identity).ok()?;
    let enabled = paste_consent(&crate::settings::load(settings))?;
    Some(PasteChoice { enabled, preference })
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

    pub(crate) fn delivery_apps(&self, system: System) -> io::Result<Vec<AppDelivery>> {
        let file = self.current()?;
        let mut apps: Vec<_> = file
            .apps
            .into_iter()
            .filter(|entry| entry.app.system == system)
            .map(|entry| {
                let known = lookup(&entry.app);
                let can_paste = can_approve(&entry.app, entry.identity.as_deref());
                AppDelivery {
                    name: known.map_or_else(
                        || entry.name.unwrap_or_else(|| unlisted_name(&entry.app)),
                        |app| app.name.to_owned(),
                    ),
                    app: entry.app.id,
                    choice: if can_paste {
                        entry.paste.unwrap_or(if known.is_some() && !file.recovery {
                            AppPaste::Paste
                        } else {
                            AppPaste::CopyOnly
                        })
                    } else {
                        AppPaste::CopyOnly
                    },
                    can_paste,
                }
            })
            .collect();
        apps.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.app.cmp(&b.app)));
        Ok(apps)
    }

    /// A successful native copy makes this app available in Settings. Learning
    /// an app never authorizes it or displaces a saved rule.
    pub(crate) fn remember(&self, app: &AppId, identity: Option<&str>, name: Option<&str>) {
        let app = normalized(app);
        if !valid_app(&app) || !supports_app_choice(&app) {
            return;
        }
        let unlisted = lookup(&app).is_none();
        let identity = identity.filter(|digest| unlisted && valid_identity(digest));
        let name = name
            .map(str::trim)
            .filter(|name| unlisted && valid_name(name) && !name.eq_ignore_ascii_case(&app.id));
        let needs_identity = |entry: &Remembered| {
            identity.is_some() && entry.paste != Some(AppPaste::Paste) && entry.identity.as_deref() != identity
        };
        let needs_name = |entry: &Remembered| name.is_some() && entry.name.as_deref() != name;
        let Ok(current) = self.current() else { return };
        if current
            .apps
            .iter()
            .find(|entry| entry.app == app)
            .is_some_and(|entry| !needs_identity(entry) && !needs_name(entry))
        {
            return;
        }
        let _ = self.change(|file| {
            if let Some(found) = file.apps.iter_mut().find(|entry| entry.app == app) {
                if needs_identity(found) {
                    found.identity = identity.map(str::to_owned);
                }
                if needs_name(found) {
                    found.name = name.map(str::to_owned);
                }
            } else {
                file.apps.push(Remembered {
                    app,
                    name: name.map(str::to_owned),
                    paste: None,
                    identity: identity.map(str::to_owned),
                    noted: false,
                });
            }
            Ok(())
        });
    }

    /// Set a choice using the remembered binding, or remove this app and its
    /// rule in the same locked write. A stale editor cannot recreate a row.
    pub(crate) fn edit_delivery(&self, app: &AppId, choice: Option<AppPaste>) -> io::Result<()> {
        let app = normalized(app);
        if !valid_app(&app) || app.system == System::Web {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.change(|file| {
            let Some(index) = file.apps.iter().position(|entry| entry.app == app) else {
                return if choice.is_none() {
                    Ok(())
                } else {
                    Err(io::ErrorKind::NotFound.into())
                };
            };
            let Some(choice) = choice else {
                file.apps.remove(index);
                return Ok(());
            };
            let entry = &mut file.apps[index];
            if choice == AppPaste::Paste && !can_approve(&app, entry.identity.as_deref()) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            entry.paste = Some(choice);
            Ok(())
        })
    }

    /// The remembered delivery for `app`. An approval to paste into an app
    /// Ibis does not list holds only for the program it was given to, named by
    /// `identity`. While the file needs recovery, an app with no choice is
    /// refused rather than asked.
    pub fn paste_for(&self, app: &AppId, identity: Option<&str>) -> Result<Option<AppPaste>, CopyReason> {
        let app = normalized(app);
        let file = self.current().map_err(|_| CopyReason::PasteUnavailable)?;
        let entry = file.apps.iter().find(|entry| entry.app == app);
        let paste = entry.and_then(|entry| entry.paste).filter(|paste| {
            *paste != AppPaste::Paste
                || lookup(&app).is_some()
                || identity.is_some() && entry.and_then(|entry| entry.identity.as_deref()) == identity
        });
        if file.recovery && paste.is_none() {
            return Err(CopyReason::PasteUnavailable);
        }
        Ok(paste)
    }

    pub(crate) fn paste_lease(&self, app: &AppId, identity: Option<&str>) -> Result<PasteLease, CopyReason> {
        let lock = self
            .delivery_lock(Duration::ZERO)
            .map_err(|_| CopyReason::PasteUnavailable)?;
        let preference = self.paste_for(app, identity)?;
        Ok(PasteLease {
            _lock: lock,
            preference,
        })
    }

    fn delivery_lock(&self, wait: Duration) -> io::Result<fs::File> {
        // A read can lease a new profile. Only the writer's lock marks a
        // grant store that was written before and subsequently went missing.
        let lock = open_private(&self.path.with_extension("json.delivery.lock"))?;
        lock_within(&lock, wait)?;
        Ok(lock)
    }

    /// Remember how to deliver into `app`. An unlisted app approved for Paste
    /// must name the program, and an app Ibis refuses cannot be approved.
    pub fn set_choice(&self, app: &AppId, paste: AppPaste, identity: Option<String>) -> io::Result<()> {
        let app = normalized(app);
        if paste == AppPaste::Paste && !can_approve(&app, identity.as_deref()) {
            return Err(io::Error::other("this app cannot be approved for automatic paste"));
        }
        let identity = (paste == AppPaste::Paste && lookup(&app).is_none())
            .then_some(identity)
            .flatten();
        if !valid_app(&app) || !identity.as_deref().is_none_or(valid_identity) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not an app Ibis can remember",
            ));
        }
        self.change(|file| {
            let apps = &mut file.apps;
            let previous = apps
                .iter()
                .position(|entry| entry.app == app)
                .map(|index| apps.remove(index));
            let noted = previous.as_ref().is_some_and(|entry| entry.noted);
            apps.push(Remembered {
                app,
                name: previous.and_then(|entry| entry.name),
                paste: Some(paste),
                identity,
                noted,
            });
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
                    name: None,
                    paste: None,
                    identity: None,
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
            // Each change can append one row. Keep it only if an older
            // observation can make room without dropping a saved choice.
            let disposable = file.apps[..MAX_APPS]
                .iter()
                .position(|entry| entry.paste.is_none())
                .ok_or(io::ErrorKind::StorageFull)?;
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

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 256 && !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

/// The label for an app whose capture did not provide a display name.
fn unlisted_name(app: &AppId) -> String {
    let stem = match app.system {
        System::Macos => app.id.rsplit('.').next().unwrap_or(&app.id),
        System::Windows => app.id.strip_suffix(".exe").unwrap_or(&app.id),
        _ => &app.id,
    };
    let name = stem
        .split(|ch: char| !ch.is_alphanumeric())
        .filter_map(|part| {
            let mut letters = part.chars();
            Some(format!("{}{}", letters.next()?.to_uppercase(), letters.as_str()))
        })
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() || name == app.id {
        crate::catalogue::text("settings-app-delivery-unknown", None, &[]).unwrap_or_else(|| "Unknown app".into())
    } else {
        name
    }
}

fn supports_app_choice(app: &AppId) -> bool {
    matches!(app.system, System::Macos | System::Windows)
        && !finds_in_app(app)
        && lookup(app).is_none_or(|entry| entry.safety == PasteSafety::Normal)
}

fn can_approve(app: &AppId, identity: Option<&str>) -> bool {
    supports_app_choice(app) && (lookup(app).is_some() || identity.is_some())
}

/// A program location digest, as the desktop's capture makes one.
fn valid_identity(identity: &str) -> bool {
    identity.len() == 64 && identity.bytes().all(|byte| byte.is_ascii_hexdigit())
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
        entry.name = entry
            .name
            .take()
            .filter(|name| valid_name(name) && !name.eq_ignore_ascii_case(&entry.app.id));
        if !valid_app(&entry.app)
            || !ids.insert(entry.app.clone())
            || !entry.identity.as_deref().is_none_or(valid_identity)
        {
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
