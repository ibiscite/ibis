//! Bounded private write journal. Claim before handing anything to a host.
//! A missing acknowledgement stays unknown, even across a process restart.
//! Store no citation, path, app name, or session capability.
//!
//! Nothing here is flushed to disk: the person waits for the claim, and on a
//! busy disk a flush can outlast the whole delivery. The journal outlives the
//! engine and the app. A power cut ends every app that could ask about it.

use ibis_core::contract::Fingerprint;
use ibis_core::contract::picker::{DeliveryEffect, DeliveryId, DestinationSend, PasteUncertainty};
use ibis_core::contract::write::{WriteLookup, WriteOutcome, WriteStatus, WriteTarget};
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
const VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    owner: Option<Fingerprint>,
    at_ms: u64,
    settled: bool,
    /// The collected citation this delivered, by its fingerprint. A saved copy
    /// of it is not offered again once it may be in a document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<Fingerprint>,
    outcome: WriteOutcome,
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
        let operation = String::from(id.clone());
        read(&self.path).is_ok_and(|file| file.entries.iter().any(|entry| entry.outcome.operation == operation))
    }

    /// The native connection's random delivery ID is itself a capability.
    /// A subscriber must additionally present its original session.
    pub(crate) fn lookup(&self, request: &WriteLookup) -> io::Result<Option<WriteOutcome>> {
        let owner = owner(request.session.as_deref());
        let file = match read(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(file
            .entries
            .into_iter()
            .rev()
            .find(|entry| entry.owner == owner && entry.outcome.operation == request.operation)
            .map(|entry| {
                // Readback may have settled a proposal since this session lost
                // its reply. Consult the local journal only after checking ownership.
                let outcome = entry.outcome;
                if matches!(
                    outcome.target,
                    WriteTarget::Zotero | WriteTarget::Bibtex | WriteTarget::Project
                ) && let Ok(proposal) = crate::write::Proposals::beside(&self.path).get(&outcome.operation)
                    && let Some(current) = proposal.outcome()
                    && current.target == outcome.target
                {
                    return current;
                }
                outcome
            }))
    }

    pub(crate) fn record(&self, outcome: WriteOutcome, session: Option<&str>, settled: bool) -> io::Result<bool> {
        self.enter(outcome, session, settled, None)
    }

    fn enter(
        &self,
        outcome: WriteOutcome,
        session: Option<&str>,
        settled: bool,
        draft: Option<Fingerprint>,
    ) -> io::Result<bool> {
        self.update(|file| {
            let owner = owner(session);
            // A retry that is refused cannot erase an earlier successful
            // write or Undo. A proposal may progress from unknown to known.
            for entry in file
                .entries
                .iter()
                .filter(|entry| entry.outcome.operation == outcome.operation)
            {
                if !settled
                    || (entry.owner == owner && (entry.outcome == outcome || outcome.status == WriteStatus::Refused))
                {
                    return false;
                }
            }
            let now = now_ms();
            let oldest = now.saturating_sub(KEPT_FOR.as_millis() as u64);
            file.entries.retain(|entry| {
                entry.at_ms >= oldest && !(entry.owner == owner && entry.outcome.operation == outcome.operation)
            });
            file.entries.push(Entry {
                owner,
                at_ms: now,
                settled,
                draft,
                outcome,
            });
            let excess = file.entries.len().saturating_sub(MAX_KEPT);
            file.entries.drain(..excess);
            true
        })
    }

    #[cfg(test)]
    pub(crate) fn claim(&self, id: &DeliveryId, target: WriteTarget, session: Option<&str>) -> io::Result<bool> {
        self.claim_collected(id, target, session, None)
    }

    /// Claim a delivery, of the collected citation `draft` if it is one.
    pub(crate) fn claim_collected(
        &self,
        id: &DeliveryId,
        target: WriteTarget,
        session: Option<&str>,
        draft: Option<Fingerprint>,
    ) -> io::Result<bool> {
        self.enter(
            WriteOutcome {
                operation: id.clone().into(),
                target,
                status: WriteStatus::Unknown,
                effect: None,
                undo: None,
            },
            session,
            false,
            draft,
        )
    }

    /// Save a project receipt before granting a second, independent effect.
    pub(crate) fn project(&self, id: &DeliveryId, undo: Option<String>) -> io::Result<()> {
        self.amend(id, false, |o| o.undo = undo).map(drop)
    }

    /// Whether an app may be taking the citation right now. Until the outcome
    /// is known, nobody can say whether it went in.
    pub(crate) fn sending(&self, id: &DeliveryId, sending: bool) -> io::Result<()> {
        let effect = sending.then_some(DeliveryEffect::Unknown {
            uncertainty: PasteUncertainty::NoAnswer,
        });
        self.amend(id, false, |outcome| outcome.effect = effect).map(drop)
    }

    /// Whether the citation collected as `draft` and saved at `since` is in a
    /// document since then, or may be.
    pub(crate) fn may_be_in_a_document(&self, draft: &Fingerprint, since: SystemTime) -> bool {
        let since = since.duration_since(UNIX_EPOCH).map_or(0, |at| at.as_millis() as u64);
        read(&self.path).is_ok_and(|file| {
            file.entries.iter().any(|entry| {
                let may_be_in = match entry.outcome.effect {
                    // Claimed for a document and never heard of again: the app
                    // or Word may have acted on the grant.
                    None => entry.outcome.target == WriteTarget::Document,
                    Some(effect) => !matches!(effect, DeliveryEffect::Copied { .. } | DeliveryEffect::WriteFailed {}),
                };
                entry.draft.as_ref() == Some(draft) && entry.at_ms >= since && may_be_in
            })
        })
    }

    pub(crate) fn finish(&self, id: &DeliveryId, effect: DeliveryEffect) -> io::Result<WriteOutcome> {
        self.amend(id, true, |outcome| {
            outcome.status = match effect {
                DeliveryEffect::Copied { .. } => {
                    outcome.target = WriteTarget::Clipboard;
                    WriteStatus::Committed
                }
                DeliveryEffect::WordInserted {}
                | DeliveryEffect::DestinationSent {
                    send: DestinationSend::Confirmed,
                    ..
                } => WriteStatus::Committed,
                DeliveryEffect::WriteFailed {} => WriteStatus::Refused,
                DeliveryEffect::PasteSent {}
                | DeliveryEffect::Unknown { .. }
                | DeliveryEffect::DestinationSent {
                    send: DestinationSend::Unconfirmed,
                    ..
                } => WriteStatus::Unknown,
            };
            outcome.effect = Some(effect);
        })
    }

    fn amend(
        &self,
        id: &DeliveryId,
        settled: bool,
        change: impl FnOnce(&mut WriteOutcome),
    ) -> io::Result<WriteOutcome> {
        let operation = String::from(id.clone());
        let mut result = None;
        self.update(|file| {
            let Some(entry) = file
                .entries
                .iter_mut()
                .find(|entry| entry.outcome.operation == operation && !entry.settled)
            else {
                return false;
            };
            change(&mut entry.outcome);
            entry.settled = settled;
            result = Some(entry.outcome.clone());
            true
        })?;
        result.ok_or(io::ErrorKind::NotFound.into())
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
        let json = serde_json::to_string(&File {
            version: VERSION,
            entries: file.entries,
        })?;
        AtomicFile::new(&self.path, format!("{json}\n").as_bytes())?.replace_unflushed()?;
        Ok(true)
    }
}

fn owner(session: Option<&str>) -> Option<Fingerprint> {
    session.map(|id| Fingerprint::of_bytes(id.as_bytes()))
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
    // A complete file ends its line. A power cut can leave it blank, zeroed or
    // cut short, and the next delivery then starts a new one.
    if !text.ends_with('\n') || text.contains('\0') {
        return Ok(File::default());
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
