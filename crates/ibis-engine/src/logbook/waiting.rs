//! Changes an AI app planned. Each is kept whole until a person says yes to what
//! was shown, or no. A yes needs nothing but the change itself.
use super::now;
use super::{Change, Logbook, Record, State};
use crate::write::{WriteError, WriteProblem};
use ibis_core::contract::Fingerprint;
use ibis_os::atomic_file::AtomicFile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Undecided ones at a time, and decided ones an app can still ask about.
const MAX_WAITING: usize = 50;
/// One app leaves room for the others.
const MAX_OF_ONE: usize = 25;
const MAX_DECIDED: usize = 100;
const MAX_BYTES: u64 = 256 * 1024;
pub(super) const NAME: &str = "waiting-";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Waiting<C = Change> {
    pub at: u64,
    /// The app's name as a person reads it.
    pub app: String,
    pub change: C,
    /// What the change leaves out, and why.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notices: Vec<String>,
    pub became: Became,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Became {
    Undecided,
    /// The change in the logbook, and whether the person looked at it since.
    Made {
        change: Fingerprint,
        seen: bool,
    },
    Declined,
}

/// Read the answers at most once for a page of undecided questions.
type Latest = std::collections::BTreeMap<Fingerprint, (u64, Fingerprint)>;
#[derive(Default)]
pub(super) struct Answers(std::cell::OnceCell<Latest>);

impl Answers {
    pub fn find(&self, book: &Logbook, id: &Fingerprint) -> Option<Fingerprint> {
        let answers = self.0.get_or_init(|| {
            let mut all = Latest::new();
            for (made, ..) in book.places() {
                let Some(record) = book.record(&made) else { continue };
                let Some(question) = record.change.answers else {
                    continue;
                };
                if record.states.iter().flatten().any(|state| *state != State::NotDone)
                    && all.get(&question).is_none_or(|(at, _)| *at < record.at)
                {
                    all.insert(question, (record.at, made));
                }
            }
            all
        });
        answers.get(id).map(|(_, made)| made.clone())
    }
}

impl Logbook {
    fn waiting_place(&self, id: &Fingerprint) -> PathBuf {
        self.dir.join(format!("{NAME}{}.json", id.as_str()))
    }

    pub fn propose(&self, app: String, change: Change, notices: Vec<String>) -> Result<Fingerprint, WriteError> {
        let _turn = self.turn()?;
        let mut kept = self.waiting();
        let same = |(_, held): &&(Fingerprint, Waiting)| {
            held.became == Became::Undecided
                && held.change.proposed_by == change.proposed_by
                && held.change.yes == change.yes
        };
        // Asked twice, it is one question.
        if let Some((id, _)) = kept.iter().find(same) {
            return Ok(id.clone());
        }
        let open = || kept.iter().filter(|(_, held)| held.became == Became::Undecided);
        let own = open().filter(|(_, held)| held.change.proposed_by == change.proposed_by);
        if open().count() >= MAX_WAITING || own.count() >= MAX_OF_ONE {
            return Err(WriteProblem::TooMany.into());
        }
        kept.retain(|(_, held)| held.became != Became::Undecided);
        for (id, _) in kept.iter().rev().skip(MAX_DECIDED) {
            let _ = std::fs::remove_file(self.waiting_place(id));
        }
        let id = Fingerprint::of_bytes(format!("waiting {}", crate::write::Proposals::new_id()).as_bytes());
        let waiting = Waiting {
            at: now(),
            app,
            change,
            notices,
            became: Became::Undecided,
        };
        self.keep_waiting(&id, &waiting)?;
        Ok(id)
    }

    fn keep_waiting(&self, id: &Fingerprint, waiting: &Waiting) -> Result<(), WriteError> {
        let bytes = serde_json::to_vec(waiting).map_err(|_| WriteProblem::NotSaved)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        AtomicFile::new(&self.waiting_place(id), &bytes)
            .and_then(AtomicFile::replace)
            .map_err(|_| WriteProblem::NotSaved.into())
    }

    /// Every change an app asked for, the oldest first.
    pub fn waiting(&self) -> Vec<(Fingerprint, Waiting)> {
        let entries = std::fs::read_dir(&self.dir).into_iter().flatten().flatten();
        let answers = Answers::default();
        let mut all: Vec<_> = entries
            .filter_map(|entry| {
                let name = entry.file_name();
                let id =
                    serde_json::from_value(name.to_str()?.strip_prefix(NAME)?.strip_suffix(".json")?.into()).ok()?;
                Some((self.question(&id, &answers)?, id))
            })
            .map(|(waiting, id)| (id, waiting))
            .collect();
        all.sort_by_key(|(_, waiting)| waiting.at);
        all
    }

    /// One of them. A stop between the change and the note that it was made
    /// leaves the change in the logbook, and that decides.
    pub fn asked(&self, id: &Fingerprint) -> Option<Waiting> {
        self.question(id, &Answers::default())
    }

    fn question(&self, id: &Fingerprint, answers: &Answers) -> Option<Waiting> {
        let path = self.waiting_place(id);
        if std::fs::metadata(&path).ok()?.len() > MAX_BYTES {
            return None;
        }
        let mut waiting: Waiting = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        if waiting.became == Became::Undecided
            && let Some(change) = answers.find(self, id)
        {
            waiting.became = Became::Made { change, seen: false };
        }
        Some(waiting)
    }

    pub(super) fn answered(&self, request: &Fingerprint, change: &Fingerprint) -> Result<(), WriteError> {
        if self.waiting_place(request).exists() {
            self.decide_locked(
                request,
                Became::Made {
                    change: change.clone(),
                    seen: false,
                },
            )?;
        }
        Ok(())
    }

    pub fn decide(&self, id: &Fingerprint, became: Became) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        self.decide_locked(id, became)
    }

    fn decide_locked(&self, id: &Fingerprint, became: Became) -> Result<(), WriteError> {
        let mut waiting = self.asked(id).ok_or(WriteProblem::UnknownProposal)?;
        let follows = match (&waiting.became, &became) {
            (Became::Undecided, _) => true,
            (Became::Made { change, .. }, Became::Made { change: same, .. }) => change == same,
            _ => false,
        };
        if !follows {
            return Err(WriteProblem::Decided.into());
        }
        if became != Became::Undecided {
            waiting.change.steps.clear();
            waiting.change.renamed.clear();
            waiting.change.title.clear();
        }
        waiting.became = became;
        self.keep_waiting(id, &waiting)
    }

    pub fn made(&self, waiting: &Waiting) -> Option<Record> {
        match &waiting.became {
            Became::Made { change, .. } => self.record(change),
            _ => None,
        }
    }
}
