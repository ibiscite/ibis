//! Bounded, scoped lines. The digest covers the exact preceding line, including
//! its newline. It detects corruption and forks in a trusted exchange folder.
use crate::library::merge::History;
use ibis_core::contract::{Fingerprint, LibraryId, events::SyncProblem};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io::BufRead};

pub(super) const VERSION: u32 = 1;
pub(super) const MAX_LINE: usize = 64 * 1024 * 1024;
pub(super) const MAX_DEVICES: usize = 64;
const MAX_COUNTER: i64 = (1 << 53) - 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Head {
    pub counter: i64,
    pub digest: Fingerprint,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Payload {
    History {
        history: History,
    },
    Acknowledgement {
        applied: BTreeMap<String, Head>,
    },
    Baseline {
        histories: Vec<History>,
        retired: Vec<String>,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Line {
    version: u32,
    library: LibraryId,
    device: String,
    pub counter: i64,
    pub previous: Option<Fingerprint>,
    pub payload: Payload,
}

impl Line {
    pub fn new(library: &LibraryId, device: &str, previous: Option<&Head>, payload: Payload) -> Self {
        Self {
            version: VERSION,
            library: library.clone(),
            device: device.into(),
            counter: previous.map_or(1, |head| head.counter + 1),
            previous: previous.map(|head| head.digest.clone()),
            payload,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, SyncProblem> {
        let mut bytes = serde_json::to_vec(self).map_err(|_| SyncProblem::Damaged)?;
        if bytes.len() >= MAX_LINE || self.counter > MAX_COUNTER {
            return Err(SyncProblem::Limit);
        }
        bytes.push(b'\n');
        Ok(bytes)
    }

    pub fn decode(bytes: &[u8], library: &LibraryId, device: &str) -> Result<Self, SyncProblem> {
        // Check the version before requiring this version's shape.
        #[derive(Deserialize)]
        struct Version {
            version: u32,
        }
        let Version { version } = serde_json::from_slice(bytes).map_err(|_| SyncProblem::Damaged)?;
        if version != VERSION {
            return Err(SyncProblem::Format);
        }
        let line: Self = serde_json::from_slice(bytes).map_err(|_| SyncProblem::Damaged)?;
        if &line.library != library
            || line.device != device
            || !(1..=MAX_COUNTER).contains(&line.counter)
            || line.previous.is_none() != (line.counter == 1)
        {
            return Err(SyncProblem::Damaged);
        }
        match &line.payload {
            Payload::Acknowledgement { applied } => {
                if applied.len() > MAX_DEVICES
                    || applied
                        .iter()
                        .any(|(id, head)| !valid_id(id) || id == device || !(1..=MAX_COUNTER).contains(&head.counter))
                {
                    return Err(SyncProblem::Damaged);
                }
            }
            Payload::Baseline { histories, retired } => {
                if retired.len() > MAX_DEVICES
                    || retired.iter().any(|id| !valid_id(id) || id == device)
                    || !retired.windows(2).all(|pair| pair[0] < pair[1])
                    || !histories.windows(2).all(|pair| pair[0].item() < pair[1].item())
                {
                    return Err(SyncProblem::Damaged);
                }
            }
            Payload::History { .. } => {}
        }
        Ok(line)
    }

    pub fn follows(&self, head: Option<&Head>) -> Result<(), SyncProblem> {
        let expected = head.map_or(1, |head| head.counter + 1);
        if self.counter != expected {
            return Err(if self.counter > expected {
                SyncProblem::Waiting
            } else {
                SyncProblem::Fork
            });
        }
        if self.previous.as_ref() != head.map(|head| &head.digest) {
            return Err(SyncProblem::Fork);
        }
        Ok(())
    }

    pub fn head(&self, bytes: &[u8]) -> Head {
        Head {
            counter: self.counter,
            digest: Fingerprint::of_bytes(bytes),
        }
    }
}

pub(super) fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A partial final line is a delivery in progress. It never supplies a cursor.
pub(super) fn read_line(reader: &mut impl BufRead, bytes: &mut Vec<u8>) -> Result<bool, SyncProblem> {
    use std::io::Read as _;
    bytes.clear();
    reader
        .take(MAX_LINE as u64)
        .read_until(b'\n', bytes)
        .map_err(|_| SyncProblem::Folder)?;
    if bytes.len() == MAX_LINE && !bytes.ends_with(b"\n") {
        return Err(SyncProblem::Limit);
    }
    Ok(bytes.ends_with(b"\n"))
}
