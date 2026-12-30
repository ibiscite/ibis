//! Zotero keeps its object key and version, but no Ibis mark. Only the
//! authorized client may send a request or look up a lost answer.
use super::*;
use crate::write::zotero::Collected;
use ibis_core::contract::LibraryId;

/// No client or grant is stored here. Undo asks for permission again.
#[derive(Serialize, Deserialize)]
pub(crate) struct Added {
    pub id: String,
    pub target: crate::write::Destination,
    pub receipt: crate::write::AddedTo,
}

pub(crate) fn addition(proposal: &crate::write::ReferenceRequest) -> Result<String, WriteError> {
    let held = Added {
        id: proposal.id.clone(),
        target: proposal.target.clone(),
        receipt: proposal.receipt.clone().ok_or(WriteProblem::Invalid)?,
    };
    serde_json::to_string(&held).map_err(|_| WriteProblem::Invalid.into())
}

impl Record {
    pub(crate) fn item(&self) -> Option<(usize, &Step)> {
        let Undo::Item { step } = self.change.undo else {
            return None;
        };
        Some((step, self.change.steps.get(step)?))
    }

    pub(crate) fn added(&self) -> Option<Added> {
        let (_, step) = self.item()?;
        let Document::Zotero { library } = &step.document else {
            return None;
        };
        let [edit] = step.edits.as_slice() else { return None };
        let held: Added = serde_json::from_str(edit.after.as_ref()?.text.as_deref()?).ok()?;
        let crate::write::AddedTo::Zotero { key, .. } = &held.receipt else {
            return None;
        };
        (held.target.library() == library
            && *key == edit.spot
            && self.change.answers.as_ref() == Some(&Fingerprint::of_bytes(held.id.as_bytes())))
        .then_some(held)
    }
}

pub(crate) fn step(
    library: &LibraryId,
    key: &str,
    mark: Fingerprint,
    request: Option<&str>,
    group: Option<&str>,
) -> Step {
    Step {
        created: None,
        staged: None,
        document: Document::Zotero {
            library: library.clone(),
        },
        edits: vec![Edit {
            spot: key.into(),
            before: None,
            after: Some(Text {
                print: mark.clone(),
                text: request.map(str::to_owned),
                around: None,
                bytes: None,
            }),
            at: group.map(str::to_owned),
            needs: vec![],
        }],
        relies: vec![],
        mark,
    }
}

impl Logbook {
    pub(crate) fn collection(
        &self,
        matches: impl Fn(&Collected) -> bool,
    ) -> Result<Option<(Fingerprint, Collected)>, WriteError> {
        let mut latest: Option<(u64, Fingerprint, Collected)> = None;
        for (id, ..) in self.places() {
            let record = self.record(&id).ok_or(WriteProblem::StoreUnreadable)?;
            let Some(made) = record.collection else { continue };
            let Some(states) = record.states.first() else {
                return Err(WriteProblem::StoreUnreadable.into());
            };
            if matches(&made)
                && matches!(
                    states.as_slice(),
                    [State::Done | State::Started | State::Unknown | State::Left(_)]
                )
                && latest.as_ref().is_none_or(|(at, ..)| *at < record.at)
            {
                latest = Some((record.at, id, made));
            }
        }
        Ok(latest.map(|(_, id, made)| (id, made)))
    }

    /// The receipt can grow between batches. The permit still names exactly
    /// the collection and members the person approved.
    pub(crate) fn keep_collection(&self, id: &Fingerprint, made: Option<Collected>) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        self.known()?;
        let mut record = self.record(id).ok_or(WriteProblem::Changed)?;
        let Some(step) = record.change.steps.first() else {
            return Err(WriteProblem::Invalid.into());
        };
        if record.change.undo != Undo::Collection
            || step.edits.len() != 1
            || made.as_ref().is_some_and(|made| {
                step.document
                    != (Document::Zotero {
                        library: made.library.clone(),
                    })
                    || step.mark != made.receipt.operation
                    || step.edits.first().is_none_or(|edit| edit.spot != made.receipt.key)
            })
        {
            return Err(WriteProblem::Changed.into());
        }
        if made.is_none() {
            if record.states[0][0].stands() {
                record.states[0][0] = State::Gone;
            }
            record.drop_text(|_, _| false);
        }
        record.collection = made;
        write(&self.place(id), &record)
    }

    pub(crate) fn requests<T>(
        &self,
        change: Change,
        send: impl FnOnce(&mut Requests<'_>) -> Result<T, WriteError>,
    ) -> Result<T, WriteError> {
        let count = change.steps.len();
        if count == 0
            || change
                .steps
                .iter()
                .any(|s| !matches!(s.document, Document::Zotero { .. }) || s.edits.len() != 1)
        {
            return Err(WriteProblem::Invalid.into());
        }
        let id = self.begin(change)?;
        let mut requests = Requests {
            book: self,
            id,
            next: 0,
            stopped: false,
        };
        let result = send(&mut requests);
        // An earlier refusal, or a PDF already present on the server.
        if requests.next < count {
            let _turn = self.turn().map_err(|_| WriteProblem::ZoteroWrite)?;
            for at in requests.next..count {
                self.add(&requests.id, &said(at, vec![State::NotDone]), false)
                    .map_err(|_| WriteProblem::ZoteroWrite)?;
            }
            self.close(&requests.id);
        }
        result
    }

    pub(crate) fn send_each(
        &self,
        change: Change,
        send: impl Fn(&Permit) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let count = change.steps.len();
        self.requests(change, |requests| {
            for _ in 0..count {
                requests.next(&send)?;
            }
            Ok(())
        })
    }

    fn sent<T>(&self, permit: &Permit, send: impl FnOnce(&Permit) -> Result<T, WriteError>) -> Result<T, WriteError> {
        let result = permit.check().and_then(|()| send(permit));
        if result.is_ok() && permit.check().is_err() {
            self.ended(permit, State::Unknown)?;
            return Err(WriteProblem::ZoteroWrite.into());
        }
        let state = match &result {
            Ok(_) => State::Done,
            Err(error) if error.kind() == WriteProblem::ZoteroWrite => State::Unknown,
            Err(error) if permit.back && error.kind() == WriteProblem::Changed => {
                self.became(permit, |_| State::Left(Why::Changed))?;
                let _turn = self.turn()?;
                if let Some(mut record) = self.record(&permit.change) {
                    // A version in Zotero never comes back.
                    record.drop_text(|_, _| false);
                    write(&self.place(&permit.change), &record)?;
                }
                return result;
            }
            Err(error) if permit.back && error.kind() == WriteProblem::UnknownReference => {
                self.became(permit, |_| State::Gone)?;
                return result;
            }
            Err(_) => State::NotDone,
        };
        // The server may already have it. Never retry on a local disk error.
        self.ended(permit, state).map_err(|_| WriteProblem::ZoteroWrite)?;
        result
    }

    pub(crate) fn withdraw(
        &self,
        id: &Fingerprint,
        expected: &Step,
        remove: impl FnOnce(&Permit) -> Result<(), WriteError>,
    ) -> Result<Became, WriteError> {
        let permit = {
            let _turn = self.turn()?;
            self.known()?;
            let record = self.record(id).ok_or(WriteProblem::Changed)?;
            self.available(&record.change)?;
            let at = match record.change.undo {
                Undo::Item { step } => step,
                Undo::Collection => 0,
                _ => return Err(WriteProblem::Changed.into()),
            };
            if !matches!(expected.document, Document::Zotero { .. })
                || record.change.steps.get(at) != Some(expected)
                || !record.states[at][0].stands()
                || !record.undoable()
            {
                return Err(WriteProblem::Changed.into());
            }
            disk::rename(&self.place(id), &self.dir.join(format!("{OPEN}{}", id.as_str())))
                .map_err(|_| WriteProblem::NotSaved)?;
            self.add(id, &said(at, vec![State::TakingBack]), true)?;
            let mut record = record;
            record.states[at].fill(State::TakingBack);
            permit(id, &record, at, true)?
        };
        match self.sent(&permit, remove) {
            Err(error) if error.kind() == WriteProblem::UnknownReference => Ok(Became::Gone),
            other => other.map(|()| Became::TakenBack),
        }
    }

    /// Only a successful response supplies a PDF version. A later read
    /// could include someone else's work.
    pub(crate) fn confirmed(
        &self,
        id: &Fingerprint,
        proposal: &crate::write::ReferenceRequest,
    ) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let mut record = self.record(id).ok_or(WriteProblem::Changed)?;
        if record.added().is_none_or(|one| one.id != proposal.id) || !record.undoable() {
            return Err(WriteProblem::Changed.into());
        }
        let (at, _) = record.item().ok_or(WriteProblem::Changed)?;
        let after = record.change.steps[at].edits[0]
            .after
            .as_mut()
            .ok_or(WriteProblem::Invalid)?;
        after.text = Some(addition(proposal)?);
        write(&self.place(id), &record)
    }

    pub(crate) fn received(&self, request: &Fingerprint, library: &LibraryId, key: &str) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let latest = self
            .places()
            .into_iter()
            .filter_map(|(id, ..)| {
                let record = self.record(&id)?;
                let (at, step) = record.item()?;
                (record.change.answers.as_ref() == Some(request)
                    && step.document
                        == (Document::Zotero {
                            library: library.clone(),
                        })
                    && step.edits.first()?.spot == key
                    && record.states[at] == [State::Unknown])
                .then_some((record.at, id, at))
            })
            .max_by_key(|(when, ..)| *when);
        if let Some((_, id, at)) = latest {
            self.add(&id, &said(at, vec![State::Done]), true)?;
        }
        Ok(())
    }
}

/// Only the next request can leave, under its own permit. A lost
/// response never authorizes the next one.
pub(crate) struct Requests<'a> {
    book: &'a Logbook,
    pub id: Fingerprint,
    next: usize,
    stopped: bool,
}

impl Requests<'_> {
    pub(crate) fn next<T>(&mut self, send: impl FnOnce(&Permit) -> Result<T, WriteError>) -> Result<T, WriteError> {
        if self.stopped {
            return Err(WriteProblem::Changed.into());
        }
        self.stopped = true;
        let permit = self.book.start(&self.id, self.next)?;
        self.next += 1;
        let result = self.book.sent(&permit, send);
        self.stopped = result.is_err();
        result
    }
}
