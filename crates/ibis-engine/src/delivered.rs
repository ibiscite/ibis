//! Each delivery the person asked for pastes at most once, whichever process
//! answers it and however often a lost reply makes a shell ask again.
//!
//! A shell names every Return with a new [`DeliveryId`] and keeps it when it
//! asks again. Before Ibis grants a clipboard write it claims that id in
//! `deliveries.json`, beside `settings.json`, under a lock every Ibis process
//! shares; the claim is on disk before the answer leaves. Only the first claim
//! of an id may paste. Keep claims for the life of the profile: another
//! process cannot tell when the shell is done with an ID.

use ibis_core::contract::picker::{DeliveryAction, DeliveryId};
use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A claim waits this long for another process's claim, then this delivery copies.
const LOCK_WAIT: Duration = Duration::from_secs(2);
const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: DeliveryId,
    at_ms: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    entries: Vec<Entry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    copies: Option<Vec<DeliveryId>>,
}

/// The deliveries of one profile. Holds no state of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliveries {
    path: PathBuf,
}

impl Deliveries {
    pub fn open(path: PathBuf) -> Self {
        Self { path }
    }

    /// The file beside a profile's `settings.json`.
    pub fn beside(settings: &Path) -> Self {
        Self::open(settings.with_file_name("deliveries.json"))
    }

    /// Read a past claim, or record the requested action before giving a grant.
    /// A missing or unreadable ledger that may have held claims fails closed.
    pub fn claim(&self, id: &DeliveryId, action: Option<DeliveryAction>) -> io::Result<Claim> {
        if let Some(directory) = self.path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        let lock_path = self.path.with_extension("json.lock");
        let lock = open_private(&lock_path)?;
        lock_within(&lock, LOCK_WAIT)?;
        let mut marker = &lock;
        let mut ever_delivered = [0];
        let marked = marker.read(&mut ever_delivered)? == 1;
        let mut file = match read(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound && !marked => File::default(),
            Err(error) => return Err(error),
        };
        if file.entries.iter().any(|entry| entry.id == *id) {
            return Ok(Claim::AlreadyGranted);
        }
        if file.copies.as_ref().is_some_and(|copies| copies.contains(id)) {
            return Ok(Claim::NotGranted);
        }
        let claim = match action {
            None => return Ok(Claim::NotGranted),
            Some(DeliveryAction::Copy) => {
                file.copies.get_or_insert_with(Vec::new).push(id.clone());
                Claim::NotGranted
            }
            Some(DeliveryAction::Paste) => {
                file.entries.push(Entry {
                    id: id.clone(),
                    at_ms: now_ms(),
                });
                Claim::Granted
            }
        };
        file.version = VERSION;
        AtomicFile::new(&self.path, &serde_json::to_vec(&file)?)?.replace()?;
        if !marked {
            use std::io::Write;
            marker.write_all(b"1")?;
            marker.sync_all()?;
        }
        Ok(claim)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    Granted,
    AlreadyGranted,
    NotGranted,
}

fn read(path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = String::new();
    fs::File::open(path)?.read_to_string(&mut text)?;
    let file: File = serde_json::from_str(&text).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    if file.version != VERSION {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[cfg(test)]
mod tests;
