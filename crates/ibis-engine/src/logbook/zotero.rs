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
    pub receipt: crate::write::Receipt,
}

pub(crate) fn addition(proposal: &crate::write::Proposal) -> Result<String, WriteError> {
    let held = Added {
        id: proposal.id.clone(),
        target: proposal.target.clone(),
        receipt: proposal.receipt.clone().ok_or(WriteProblem::Invalid)?,
    };
    serde_json::to_string(&held).map_err(|_| WriteProblem::Invalid.into())
}

impl Record {
    pub(crate) fn added(&self) -> Option<Added> {
        let [step] = self.change.steps.as_slice() else {
            return None;
        };
        let Document::Zotero { library } = &step.document else {
            return None;
        };
        let [edit] = step.edits.as_slice() else { return None };
        let held: Added = serde_json::from_str(edit.after.as_ref()?.text.as_deref()?).ok()?;
        let crate::write::Receipt::Zotero { key, .. } = &held.receipt else {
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
            let [states] = record.states.as_slice() else {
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
        let [step] = record.change.steps.as_slice() else {
            return Err(WriteProblem::Invalid.into());
        };
        if record.change.action != "zotero-collection"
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
            record.drop_text(|_| false);
        }
        record.collection = made;
        write(&self.place(id), &record)
    }

    /// The caller holds the writer and has checked every version. A lost
    /// response leaves the request under its original key.
    pub(crate) fn send<T>(
        &self,
        change: Change,
        send: impl FnOnce(&Permit) -> Result<T, WriteError>,
    ) -> Result<T, WriteError> {
        let [step] = change.steps.as_slice() else {
            return Err(WriteProblem::Invalid.into());
        };
        if !matches!(step.document, Document::Zotero { .. }) {
            return Err(WriteProblem::Invalid.into());
        }
        let id = self.begin(change)?;
        let permit = self.start(&id, 0)?;
        self.sent(&permit, send)
    }

    pub(crate) fn send_each(
        &self,
        change: Change,
        send: impl Fn(&Permit) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        if change.steps.is_empty()
            || change
                .steps
                .iter()
                .any(|s| !matches!(s.document, Document::Zotero { .. }))
        {
            return Err(WriteProblem::Invalid.into());
        }
        let count = change.steps.len();
        let id = self.begin(change)?;
        for at in 0..count {
            let permit = self.start(&id, at)?;
            if let Err(error) = self.sent(&permit, &send) {
                let _turn = self.turn()?;
                for other in at + 1..count {
                    self.add(&id, &said(other, vec![State::NotDone]), false)?;
                }
                self.close(&id);
                return Err(error);
            }
        }
        Ok(())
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
                    record.drop_text(|_| false);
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
        let _ = self.ended(permit, state);
        result
    }

    pub(crate) fn withdraw(
        &self,
        id: &Fingerprint,
        expected: &Step,
        remove: impl FnOnce(&Permit) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let permit = {
            let _turn = self.turn()?;
            self.known()?;
            let record = self.record(id).ok_or(WriteProblem::Changed)?;
            self.available(&record.change)?;
            if !matches!(expected.document, Document::Zotero { .. })
                || record.change.steps.as_slice() != std::slice::from_ref(expected)
                || !record.undoable()
            {
                return Err(WriteProblem::Changed.into());
            }
            disk::rename(&self.place(id), &self.dir.join(format!("{OPEN}{}", id.as_str())))
                .map_err(|_| WriteProblem::NotSaved)?;
            self.add(id, &said(0, vec![State::TakingBack]), true)?;
            let mut record = record;
            record.states[0].fill(State::TakingBack);
            permit(id, &record, 0, true)?
        };
        match self.sent(&permit, remove) {
            Err(error) if error.kind() == WriteProblem::UnknownReference => Ok(()),
            other => other,
        }
    }

    /// Only a successful response supplies a PDF version. A later read
    /// could include someone else's work.
    pub(crate) fn confirmed(&self, id: &Fingerprint, proposal: &crate::write::Proposal) -> Result<(), WriteError> {
        let _turn = self.turn()?;
        let mut record = self.record(id).ok_or(WriteProblem::Changed)?;
        if record.added().is_none_or(|one| one.id != proposal.id) || !record.undoable() {
            return Err(WriteProblem::Changed.into());
        }
        let after = record.change.steps[0].edits[0]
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
                let [step] = record.change.steps.as_slice() else {
                    return None;
                };
                (record.change.answers.as_ref() == Some(request)
                    && step.document
                        == (Document::Zotero {
                            library: library.clone(),
                        })
                    && step.edits.first()?.spot == key
                    && record.states[0] == [State::Unknown])
                .then_some((record.at, id))
            })
            .max_by_key(|(when, _)| *when);
        if let Some((_, id)) = latest {
            self.add(&id, &said(0, vec![State::Done]), true)?;
        }
        Ok(())
    }
}
