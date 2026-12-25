//! Bounded private write journal. Claim before handing anything to a host.
//! A missing acknowledgement stays unknown, even across a process restart.
//! Store no citation, path, app name, or session capability.
//!
//! Nothing here is flushed to disk: the person waits for the claim, and on a
//! busy disk a flush can outlast the whole delivery. The journal outlives the
//! engine and the app. A power cut ends every app that could ask about it.

use crate::private_list::PrivateList;
use ibis_core::contract::Fingerprint;
use ibis_core::contract::picker::{DeliveryEffect, DeliveryId, DestinationSend, PasteUncertainty};
use ibis_core::contract::write::{WriteLookup, WriteOutcome, WriteStatus, WriteTarget};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Deliveries remembered at most; the oldest goes first.
pub const MAX_KEPT: usize = 64;
/// A shell that has not heard back by then has told the person already.
pub const KEPT_FOR: Duration = Duration::from_secs(60 * 60);
const LIST: PrivateList = PrivateList {
    version: 2,
    max_bytes: 64 * 1024,
    max_entries: MAX_KEPT,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    owner: Option<Fingerprint>,
    at_ms: u64,
    settled: bool,
    /// The collected citation this handed to a document, by its fingerprint. A
    /// claim alone names none: nothing has left Ibis yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<Fingerprint>,
    outcome: WriteOutcome,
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
        LIST.read::<Entry>(&self.path)
            .is_ok_and(|entries| entries.iter().any(|entry| entry.outcome.operation == operation))
    }

    /// The native connection's random delivery ID is itself a capability.
    /// A subscriber must additionally present its original session.
    pub(crate) fn lookup(&self, request: &WriteLookup) -> io::Result<Option<WriteOutcome>> {
        let owner = owner(request.session.as_deref());
        let entries: Vec<Entry> = LIST.read(&self.path)?;
        Ok(entries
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
        self.update(|entries| {
            let owner = owner(session);
            // A retry that is refused cannot erase an earlier successful
            // write or Undo. A proposal may progress from unknown to known.
            for entry in entries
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
            entries.retain(|entry| {
                entry.at_ms >= oldest && !(entry.owner == owner && entry.outcome.operation == outcome.operation)
            });
            entries.push(Entry {
                owner,
                at_ms: now,
                settled,
                draft: None,
                outcome,
            });
            let excess = entries.len().saturating_sub(MAX_KEPT);
            entries.drain(..excess);
            true
        })
    }

    pub(crate) fn claim(&self, id: &DeliveryId, target: WriteTarget, session: Option<&str>) -> io::Result<bool> {
        self.record(
            WriteOutcome {
                operation: id.clone().into(),
                target,
                status: WriteStatus::Unknown,
                effect: None,
                undo: None,
            },
            session,
            false,
        )
    }

    /// The collected citation `draft` is about to leave for a document. From here
    /// on it may be in there, until the outcome says otherwise. `None` takes that
    /// back: nothing left.
    pub(crate) fn hand_over(&self, id: &DeliveryId, draft: Option<Fingerprint>) -> io::Result<()> {
        self.amend(id, false, |entry| entry.draft = draft).map(drop)
    }

    /// Ibis itself sends the citation into an app. Until the outcome is known,
    /// nobody can say whether it went in, not even the shell.
    pub(crate) fn send(&self, id: &DeliveryId, draft: Option<Fingerprint>) -> io::Result<()> {
        self.amend(id, false, |entry| {
            entry.draft = draft;
            entry.outcome.effect = Some(DeliveryEffect::Unknown {
                uncertainty: PasteUncertainty::NoAnswer,
            });
        })
        .map(drop)
    }

    /// The app never got it.
    pub(crate) fn not_sent(&self, id: &DeliveryId) -> io::Result<()> {
        self.amend(id, false, |entry| {
            entry.draft = None;
            entry.outcome.effect = None;
        })
        .map(drop)
    }

    /// Whether the citation collected as `draft` and saved at `since` is in a
    /// document since then, or may be.
    pub(crate) fn may_be_in_a_document(&self, draft: &Fingerprint, since: SystemTime) -> bool {
        let since = since.duration_since(UNIX_EPOCH).map_or(0, |at| at.as_millis() as u64);
        LIST.read::<Entry>(&self.path).is_ok_and(|entries| {
            entries.iter().any(|entry| {
                let elsewhere = matches!(
                    entry.outcome.effect,
                    Some(DeliveryEffect::Copied { .. } | DeliveryEffect::WriteFailed {})
                );
                entry.draft.as_ref() == Some(draft) && entry.at_ms >= since && !elsewhere
            })
        })
    }

    pub(crate) fn finish(&self, id: &DeliveryId, effect: DeliveryEffect) -> io::Result<WriteOutcome> {
        self.amend(id, true, |entry| {
            let outcome = &mut entry.outcome;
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

    fn amend(&self, id: &DeliveryId, settled: bool, change: impl FnOnce(&mut Entry)) -> io::Result<WriteOutcome> {
        let operation = String::from(id.clone());
        let mut result = None;
        self.update(|entries| {
            let Some(entry) = entries
                .iter_mut()
                .find(|entry| entry.outcome.operation == operation && !entry.settled)
            else {
                return false;
            };
            change(entry);
            entry.settled = settled;
            result = Some(entry.outcome.clone());
            true
        })?;
        result.ok_or(io::ErrorKind::NotFound.into())
    }

    fn update(&self, change: impl FnOnce(&mut Vec<Entry>) -> bool) -> io::Result<bool> {
        LIST.update(&self.path, change)
    }
}

fn owner(session: Option<&str>) -> Option<Fingerprint> {
    session.map(|id| Fingerprint::of_bytes(id.as_bytes()))
}

pub(crate) fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

#[cfg(test)]
mod tests;
