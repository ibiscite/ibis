//! Claim a delivery and the references it owes together, before the host
//! can receive it. A lost answer remains unknown, also after a restart.
use super::{Logbook, citations::Row};
use crate::service::now_ms;
use ibis_core::contract::Fingerprint;
use ibis_core::contract::picker::{DeliveryEffect, DeliveryId, DestinationSend, PasteUncertainty};
use ibis_core::contract::write::{WriteLookup, WriteOutcome, WriteStatus, WriteTarget};
use serde::{Deserialize, Serialize};
use std::io;

use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Whereabouts {
    NotSent,
    Sent,
    Unknown,
}

/// Deliveries remembered at most; the oldest goes first.
pub const MAX_KEPT: usize = 64;
/// A shell that has not heard back by then has told the person already.
pub const KEPT_FOR: Duration = Duration::from_secs(60 * 60);

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Deliveries {
    entries: Vec<Entry>,
    /// Drafts collected before a damaged record need a look in the document.
    lost: Option<u64>,
    pub rows: Vec<Row>,
    /// A later citation may rely on the entry even when the file needed no edit.
    pub latest: Vec<(Fingerprint, DeliveryId)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    at_ms: u64,
    settled: bool,
    /// The collected citation this handed to a document, by its fingerprint. A
    /// claim alone names none: nothing has left Ibis yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<Fingerprint>,
    outcome: WriteOutcome,
}

impl Logbook {
    pub(super) fn deliveries(&self) -> io::Result<Deliveries> {
        let deliveries: Deliveries = self.read_data("deliveries", 16 * 1024 * 1024)?;
        if deliveries.entries.len() > MAX_KEPT || deliveries.latest.len() > MAX_KEPT {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(deliveries)
    }

    pub(super) fn dispatch(&self, change: impl FnOnce(&mut Deliveries) -> bool) -> io::Result<bool> {
        let _turn = self.turn().map_err(|_| io::ErrorKind::WouldBlock)?;
        self.known().map_err(|_| io::ErrorKind::InvalidData)?;
        let mut held = match self.deliveries() {
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Deliveries {
                lost: Some(now_ms()),
                ..Deliveries::default()
            },
            result => result?,
        };
        if !change(&mut held) {
            return Ok(false);
        }
        self.put_data("deliveries", &held, 16 * 1024 * 1024)?;
        Ok(true)
    }

    #[cfg(test)]
    pub fn contains(&self, id: &DeliveryId) -> bool {
        let operation = String::from(id.clone());
        self.deliveries()
            .map(|d| d.entries)
            .is_ok_and(|entries| entries.iter().any(|entry| entry.outcome.operation == operation))
    }

    /// The window's random delivery ID is the capability to ask about it.
    pub(crate) fn lookup(&self, request: &WriteLookup) -> io::Result<Option<WriteOutcome>> {
        let entries = self.deliveries()?.entries;
        Ok(entries
            .into_iter()
            .rev()
            .find(|entry| entry.outcome.operation == request.operation)
            .map(|entry| {
                // Readback may have settled a proposal since this session lost
                // its reply.
                let outcome = entry.outcome;
                if matches!(
                    outcome.target,
                    WriteTarget::Zotero | WriteTarget::Bibtex | WriteTarget::Project
                ) && let Ok(proposal) = crate::write::Proposals::beside(self.dir()).get(&outcome.operation)
                    && let Some(current) = proposal.outcome()
                    && current.target == outcome.target
                {
                    return current;
                }
                outcome
            }))
    }

    pub(crate) fn record_outcome(&self, outcome: WriteOutcome, settled: bool) -> io::Result<bool> {
        self.dispatch(|held| held.note(outcome, settled))
    }

    pub(crate) fn claim(&self, id: &DeliveryId, target: WriteTarget) -> io::Result<bool> {
        self.dispatch(|held| held.reserve(id, target))
    }

    /// The collected citation `draft` is about to leave for a document. From here
    /// on it may be in there, until the outcome says otherwise. `None` takes that
    /// back: nothing left.
    pub(crate) fn hand_over(&self, id: &DeliveryId, draft: Option<Fingerprint>) -> io::Result<()> {
        self.amend(id, false, |entry| entry.draft = draft).map(drop)
    }

    /// Ibis itself sends the citation into an app. Until the outcome is known,
    /// nobody can say whether it went in, not even the shell.
    pub(crate) fn sending(&self, id: &DeliveryId, draft: Option<Fingerprint>) -> io::Result<()> {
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

    /// What became of the citation collected as `draft` and saved at `since`.
    pub(crate) fn whereabouts(&self, draft: &Fingerprint, since: SystemTime) -> Whereabouts {
        let since = since.duration_since(UNIX_EPOCH).map_or(0, |at| at.as_millis() as u64);
        let Ok(held) = self.deliveries() else {
            return Whereabouts::Unknown;
        };

        if held.entries.iter().filter(|entry| entry.at_ms >= since).any(|entry| {
            let elsewhere = matches!(
                entry.outcome.effect,
                Some(DeliveryEffect::Copied { .. } | DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {})
            );
            entry.draft.as_ref() == Some(draft) && !elsewhere
        }) {
            Whereabouts::Sent
        } else if held.lost.is_some_and(|at| at >= since) {
            Whereabouts::Unknown
        } else {
            Whereabouts::NotSent
        }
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
                DeliveryEffect::Stopped {} | DeliveryEffect::WriteFailed {} => WriteStatus::Refused,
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
        self.dispatch(|held| {
            let entries = &mut held.entries;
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
}

impl Deliveries {
    pub fn reserve(&mut self, id: &DeliveryId, target: WriteTarget) -> bool {
        self.note(
            WriteOutcome {
                operation: id.clone().into(),
                target,
                status: WriteStatus::Unknown,
                effect: None,
                undo: None,
            },
            false,
        )
    }

    fn note(&mut self, outcome: WriteOutcome, settled: bool) -> bool {
        let entries = &mut self.entries;
        // A retry that is refused cannot erase an earlier successful
        // write or Undo. A proposal may progress from unknown to known.
        for entry in entries
            .iter()
            .filter(|entry| entry.outcome.operation == outcome.operation)
        {
            if !settled || entry.outcome == outcome || outcome.status == WriteStatus::Refused {
                return false;
            }
        }
        let now = now_ms();
        let oldest = now.saturating_sub(KEPT_FOR.as_millis() as u64);
        entries.retain(|entry| entry.at_ms >= oldest && entry.outcome.operation != outcome.operation);
        entries.push(Entry {
            at_ms: now,
            settled,
            draft: None,
            outcome,
        });
        let excess = entries.len().saturating_sub(MAX_KEPT);
        entries.drain(..excess);
        true
    }
}

#[cfg(test)]
mod tests;
