//! Claim every delivery before any effect, across shells and restarts.
//! A Word grant starts as unknown on disk. Only a matching final receipt
//! can replace that outcome, so even process death leaves an honest record.
//! No citation, document or app information is stored.

use ibis_core::contract::picker::{DeliveryEffect, DeliveryId, PasteUncertainty};
use ibis_os::atomic_file::{AtomicFile, lock_within, open_private};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Deliveries remembered at most; the oldest goes first.
pub const MAX_KEPT: usize = 64;
/// A shell that has not heard back by then has told the person already.
pub const KEPT_FOR: Duration = Duration::from_secs(60 * 60);
const MAX_BYTES: u64 = 64 * 1024;
/// A claim waits this long for another process's claim, then refuse the grant.
const LOCK_WAIT: Duration = Duration::from_secs(2);
const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: DeliveryId,
    at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    effect: Option<DeliveryEffect>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    entries: Vec<Entry>,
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

    pub fn contains(&self, id: &DeliveryId) -> bool {
        read(&self.path).is_ok_and(|file| file.entries.iter().any(|entry| entry.id == *id))
    }

    /// The lock makes the check and the durable claim indivisible even for
    /// two independent installations using the same settings folder.
    pub fn claim(&self, id: &DeliveryId, word: bool) -> io::Result<bool> {
        self.update(|file| {
            if file.entries.iter().any(|entry| entry.id == *id) {
                return false;
            }
            let now = now_ms();
            let oldest = now.saturating_sub(KEPT_FOR.as_millis() as u64);
            file.entries.retain(|entry| entry.at_ms >= oldest);
            file.entries.push(Entry {
                id: id.clone(),
                at_ms: now,
                effect: word.then_some(DeliveryEffect::Unknown {
                    uncertainty: PasteUncertainty::WordField,
                }),
            });
            let excess = file.entries.len().saturating_sub(MAX_KEPT);
            file.entries.drain(..excess);
            true
        })
    }

    pub fn finish(&self, id: &DeliveryId, effect: DeliveryEffect) -> io::Result<()> {
        if self.update(|file| {
            let Some(entry) = file.entries.iter_mut().find(|entry| entry.id == *id) else {
                return false;
            };
            entry.effect = Some(effect);
            true
        })? {
            Ok(())
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }

    fn update(&self, change: impl FnOnce(&mut File) -> bool) -> io::Result<bool> {
        if let Some(directory) = self.path.parent().filter(|directory| !directory.as_os_str().is_empty()) {
            fs::create_dir_all(directory)?;
        }
        let lock = open_private(&self.path.with_extension("json.lock"))?;
        lock_within(&lock, LOCK_WAIT)?;
        // Never erase unreadable claims and grant a later replay.
        let mut file = match read(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => File::default(),
            Err(error) => return Err(error),
        };
        if !change(&mut file) {
            return Ok(false);
        }
        let json = serde_json::to_string_pretty(&File {
            version: VERSION,
            entries: file.entries,
        })?;
        AtomicFile::new(&self.path, format!("{json}\n").as_bytes())?.replace()?;
        Ok(true)
    }
}

fn read(path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = String::new();
    fs::File::open(path)?.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let file: File = serde_json::from_str(&text).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
    if file.version != VERSION || file.entries.len() > MAX_KEPT {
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
