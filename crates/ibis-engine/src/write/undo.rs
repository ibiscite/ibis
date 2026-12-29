//! Take back a named change, whether the person asked from a review,
//! a window or the command line.
use super::*;

impl Engine {
    /// Take the change `offer` names back, and return the PDFs it leaves. What
    /// someone changed since stays. The next try is for what only something
    /// passing held up.
    pub(crate) fn undo_change(
        &self,
        settings: &Path,
        offer: &change::Offer,
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let store = Proposals::beside(settings);
        let result = if offer.stuck {
            change::let_go(&store, &offer.file).map(|_| change::Undone::default())
        } else if let change::Step::Zotero { ids, .. } = &offer.step {
            self.undo_zotero(settings, &store, ids, cancel)
        } else {
            store.lock().and_then(|store| {
                let undone = change::undo_locked(&store, &offer.file, &offer.change, cancel);
                match &undone {
                    Ok(undone) if undone.can_pass() => {}
                    Ok(undone) if undone.refused() => change::refused(&store, &offer.change),
                    Ok(_) => {
                        for added in store.list().unwrap_or_default() {
                            if added.change() == Some(&offer.change) {
                                let _ = store.decide(&added.id, Status::Undone);
                            }
                        }
                    }
                    Err(error) if error.kind().can_pass() => {}
                    Err(_) => change::refused(&store, &offer.change),
                }
                undone
            })
        };
        let _ = self.reload_libraries(None, &Cancellation::default());
        result
    }

    /// Undo by its name alone, as the windows do.
    #[cfg(test)]
    pub(crate) fn undo_named(
        &self,
        settings: &Path,
        named: Option<&Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let offer = named.and_then(|named| change::offer(&Proposals::beside(settings), named));
        self.undo_change(settings, &offer.ok_or(WriteProblem::Changed)?, cancel)
    }

    fn undo_zotero(
        &self,
        settings: &Path,
        store: &Proposals,
        ids: &[String],
        cancel: &Cancellation,
    ) -> Result<change::Undone, WriteError> {
        let mut why = None;
        for id in ids.iter().rev() {
            let gone = cancelled(cancel).map_err(WriteError::from).and_then(|()| {
                let store = store.lock()?;
                self.take_from_zotero(settings, &store, id, cancel)
            });
            if let Err(error) = gone {
                why.get_or_insert(error);
            }
        }
        why.map_or(Ok(change::Undone::default()), Err)
    }
    /// Undo one addition the person made, by its journal id.
    pub(crate) fn undo_addition(
        &self,
        settings: &Path,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        let store = Proposals::beside(settings);
        cancelled(cancel)?;
        let store = store.lock()?;
        self.remove_addition(settings, &store, id, cancel)
    }

    /// The one undo of an addition: take out exactly what its receipt names,
    /// while it is unchanged. The caller holds the store's writer lock.
    pub(super) fn remove_addition(
        &self,
        settings: &Path,
        store: &Locked,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        let undone = self.take_out(settings, store, id, cancel)?;
        let _ = self.reload_libraries(Some(undone.target.library()), &Cancellation::default());
        Ok(undone)
    }

    /// [`Engine::remove_addition`], for a caller that reads the library again itself.
    pub(super) fn take_out(
        &self,
        settings: &Path,
        store: &Locked,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<Proposal, WriteError> {
        let mut proposal = store.get(id)?;
        store.follow_change(&mut proposal, &change::known(store))?;
        if proposal.edit.is_some()
            || !matches!(proposal.status, Status::Applied | Status::Kept)
            || proposal.receipt.is_none()
            || !proposal.can_undo()
        {
            return Err(WriteProblem::Decided.into());
        }
        match (&proposal.target, proposal.receipt.as_ref()) {
            (
                Destination::Bibtex { file, .. },
                Some(Receipt::Bibtex {
                    change: Some(named), ..
                }),
            ) => {
                let result = change::undo_locked(store, &file.path, named, cancel)?;
                if result.refused() {
                    return Err(WriteProblem::Changed.into());
                }
                // It is out, also where that can't be noted now: its record is gone.
                return Ok(store.decide(id, Status::Undone).unwrap_or(Proposal {
                    status: Status::Undone,
                    ..proposal
                }));
            }
            (Destination::Zotero { .. }, Some(Receipt::Zotero { .. })) => {
                self.take_from_zotero(settings, store, id, cancel)?;
            }
            _ => return Err(WriteProblem::Invalid.into()),
        }
        store.get(id)
    }

    fn take_from_zotero(
        &self,
        settings: &Path,
        store: &Locked,
        id: &str,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        let book = store.logbook();
        let named = change::of_zotero(store, id).ok_or(WriteProblem::Changed)?;
        let record = book.record(&named).ok_or(WriteProblem::Changed)?;
        let added = record.added().ok_or(WriteProblem::Changed)?;
        let Destination::Zotero {
            library, zotero, route, ..
        } = added.target
        else {
            return Err(WriteProblem::Invalid.into());
        };
        let Receipt::Zotero {
            key,
            version,
            attachment,
            attachment_version,
        } = added.receipt
        else {
            return Err(WriteProblem::Invalid.into());
        };
        let client = zotero::connect(settings, &self.zotero_root(), &route, zotero)?;
        let _writer = zotero::DirectWriter::open(settings, &client, zotero)?;
        book.withdraw(&named, &record.change.steps[0], |permit| {
            cancelled(cancel)?;
            client.allowed(permit, &library, true)?.remove(
                zotero,
                &key,
                version,
                attachment.as_deref().zip(attachment_version),
            )
        })?;
        let _ = store.decide(id, Status::Undone);
        Ok(())
    }
}
