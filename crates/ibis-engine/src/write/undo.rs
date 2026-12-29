//! Take back a named change, whether the person asked from a review,
//! a window or the command line.
use super::*;
use crate::logbook::Document;
use ibis_core::contract::write::{Became, Claim};
use std::collections::BTreeMap;

impl Engine {
    /// Take the change `offer` names back, and return the PDFs it leaves. What
    /// someone changed since stays. The next try is for what only something
    /// passing held up.
    pub(crate) fn undo_change(
        &self,
        settings: &Path,
        offer: &Offer,
        cancel: &Cancellation,
    ) -> Result<Undone, WriteError> {
        let store = Proposals::beside(settings);
        let result = if offer.stuck {
            store
                .lock()?
                .logbook()
                .let_go(&offer.file, Some(&offer.change))
                .map(|_| Undone::default())
        } else if matches!(offer.step, Step::Collection { .. }) {
            cancelled(cancel)?;
            self.undo_collection(&offer.change)?.ok_or(WriteProblem::Changed)?;
            Ok(Undone::default())
        } else if let Step::Zotero { ids, .. } = &offer.step {
            self.undo_zotero(settings, &store, ids, cancel)
        } else {
            store.lock().and_then(|store| {
                let undone = undo_locked(&store, &offer.file, &offer.change, cancel);
                match &undone {
                    Ok(undone) if undone.can_pass() => {}
                    Ok(undone) if undone.refused() => store.logbook().refused(&offer.change),
                    Ok(_) => {
                        for added in store.list().unwrap_or_default() {
                            if added.change() == Some(&offer.change) {
                                let _ = store.decide(&added.id, Status::Undone);
                            }
                        }
                    }
                    Err(error) if error.kind().can_pass() => {}
                    Err(_) => store.logbook().refused(&offer.change),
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
    ) -> Result<Undone, WriteError> {
        let offer = named.and_then(|named| offer(&Proposals::beside(settings), named));
        self.undo_change(settings, &offer.ok_or(WriteProblem::Changed)?, cancel)
    }

    fn undo_zotero(
        &self,
        settings: &Path,
        store: &Proposals,
        ids: &[String],
        cancel: &Cancellation,
    ) -> Result<Undone, WriteError> {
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
        why.map_or(Ok(Undone::default()), Err)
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
        store.follow_change(&mut proposal, &known(store))?;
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
                let result = undo_locked(store, &file.path, named, cancel)?;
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
        let named = of_zotero(store, id).ok_or(WriteProblem::Changed)?;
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

#[derive(Debug, Clone)]
pub(crate) enum Step {
    Waiting,
    /// One of the logbook, by the words the person agreed to.
    Named {
        document: Option<PathBuf>,
        action: String,
        title: String,
    },
    Collection {
        library: LibraryId,
        title: String,
    },
    /// References added to Zotero, which has their changes, by journal ID.
    Zotero {
        library: LibraryId,
        ids: Vec<String>,
        title: String,
    },
}

pub(crate) fn known(store: &Proposals) -> BTreeMap<Fingerprint, bool> {
    store
        .logbook()
        .undoable()
        .into_iter()
        .map(|(id, _)| (id, true))
        .collect()
}

pub(crate) fn let_go(store: &Proposals, path: &Path) -> Result<Vec<PathBuf>, WriteError> {
    let files = store.lock()?;
    files.logbook().let_go(path, None)
}

/// A change with an Undo, as the windows offer it.
#[derive(Debug, Clone)]
pub(crate) struct Offer {
    pub change: Fingerprint,
    pub file: PathBuf,
    pub step: Step,
    /// It can't end, and all it takes back is its hold on the files.
    pub stuck: bool,
}

/// What Undo is offered for, the newest last. A change that was refused twice
/// for what someone changed since no longer hides the one before.
pub(crate) fn offers(store: &Proposals) -> Vec<Offer> {
    all(store, None)
}

fn all(store: &Proposals, named: Option<&Fingerprint>) -> Vec<Offer> {
    let stuck = store.logbook().waiting_files().into_iter().map(|(change, file)| {
        (
            u64::MAX,
            Offer {
                change,
                file,
                step: Step::Waiting,
                stuck: true,
            },
        )
    });
    let mut groups = BTreeMap::new();
    let mut written = Vec::new();
    for (change, record) in store.logbook().undoable() {
        if let Some(made) = record.collection {
            written.push((
                record.at,
                Offer {
                    change: made.receipt.operation,
                    file: PathBuf::new(),
                    step: Step::Collection {
                        library: made.library,
                        title: record.change.title,
                    },
                    stuck: false,
                },
            ));
            continue;
        }
        if let [step] = record.change.steps.as_slice()
            && let Document::Zotero { library } = &step.document
            && let Some(edit) = step.edits.first()
            && let Some(added) = record.added()
        {
            let id = added.id;
            let group = edit.at.as_deref().unwrap_or(&id).to_owned();
            let (at, offer) = groups.entry(group).or_insert_with(|| {
                (
                    record.at,
                    Offer {
                        change: change.clone(),
                        file: PathBuf::new(),
                        stuck: false,
                        step: Step::Zotero {
                            library: library.clone(),
                            ids: vec![],
                            title: record.change.title.clone(),
                        },
                    },
                )
            });
            *at = record.at;
            offer.change = change;
            if let Step::Zotero { ids, .. } = &mut offer.step {
                ids.push(id.clone());
            }
            continue;
        }
        let Some(step) = record
            .change
            .steps
            .iter()
            .find(|step| !matches!(step.document, Document::Output { .. }))
        else {
            continue;
        };
        let list = || {
            step.relies.iter().find_map(|input| match &input.document {
                Document::Bib { path } => Some(path.as_path()),
                _ => None,
            })
        };
        let file = match record.change.action.as_str() {
            "merge" | "carry" => list(),
            _ => step.document.file(),
        };
        let Some(file) = file.map(Path::to_owned) else {
            continue;
        };
        let document = match record.change.action.as_str() {
            "rename-key" | "fill-mark" => Some(file.clone()),
            "carry" => step.relies.iter().find_map(|input| match &input.document {
                Document::Text { path } => Some(path.clone()),
                _ => None,
            }),
            _ => None,
        };
        let offer = Offer {
            change,
            file,
            step: Step::Named {
                document,
                action: record.change.action,
                title: record.change.title,
            },
            stuck: false,
        };
        if record.refused < 2 || named == Some(&offer.change) {
            written.push((record.at, offer));
        }
    }
    let mut offers: Vec<_> = written.into_iter().chain(groups.into_values()).chain(stuck).collect();
    offers.sort_by_key(|(made, _)| *made);
    offers.into_iter().map(|(_, offer)| offer).collect()
}

pub(crate) fn offer(store: &Proposals, named: &Fingerprint) -> Option<Offer> {
    all(store, Some(named)).into_iter().find(|offer| offer.change == *named)
}

pub(super) fn of_zotero(store: &Proposals, id: &str) -> Option<Fingerprint> {
    store
        .logbook()
        .undoable()
        .into_iter()
        .rev()
        .find_map(|(name, record)| (record.added()?.id == id).then_some(name))
}

/// What an Undo leaves.
#[derive(Debug, Default)]
pub(crate) struct Undone {
    /// PDFs the change attached, from the list's folder.
    pub pdfs: Vec<String>,
    /// What became of each spot. Empty when the change is taken back whole.
    pub claims: Vec<Claim>,
}

impl Undone {
    /// Whether nothing was taken back only because nobody can tell who needs it
    /// now. A draft that is away comes back.
    pub fn can_pass(&self) -> bool {
        let standing = self.claims.iter().filter(|claim| claim.is != Became::Gone);
        self.refused() && standing.into_iter().all(|claim| claim.is == Became::CantTell)
    }

    /// Whether nothing was taken back, although something still stands.
    pub fn refused(&self) -> bool {
        self.claims.iter().any(|claim| claim.is != Became::Gone) && Claim::none_back(&self.claims)
    }
}

/// The one Undo: put back what the change `named` replaced, or remove the file
/// it created.
pub(crate) fn undo(
    store: &Proposals,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Undone, WriteError> {
    undo_locked(&store.lock()?, path, named, cancel)
}

fn belongs(step: &crate::logbook::Step, action: &str, path: &Path) -> bool {
    step.document.file() == Some(path)
        || matches!(action, "merge" | "carry") && step.relies.first().and_then(|r| r.document.file()) == Some(path)
        || action == "carry"
            && step.relies.iter().find_map(|r| match &r.document {
                Document::Text { path } => Some(path.as_path()),
                _ => None,
            }) == Some(path)
}

/// [`undo`], for a caller that holds the writer lock.
pub(super) fn undo_locked(
    store: &Locked,
    path: &Path,
    named: &Fingerprint,
    cancel: &Cancellation,
) -> Result<Undone, WriteError> {
    let logbook = store.logbook();
    if let Some(record) = logbook.record(named) {
        let real = std::fs::canonicalize(path).map_err(|_| WriteProblem::Unreadable)?;
        if !record
            .change
            .steps
            .iter()
            .any(|step| belongs(step, &record.change.action, &real))
        {
            return Err(WriteProblem::Changed.into());
        }
        // A later sort can only be undone against the complete file.
        let whole = |step: &crate::logbook::Step| {
            matches!(step.document, Document::Bib { .. })
                && step.document.file() == Some(real.as_path())
                && step.edits.iter().any(|edit| edit.spot.is_empty())
        };
        let stands = |step: &crate::logbook::Step| {
            step.document
                .carrier()
                .and_then(|carrier| carrier.look(step))
                .is_ok_and(|seen| seen.now.contains(&crate::logbook::Now::After))
        };
        if record.change.steps.iter().any(|step| whole(step) && !stands(step))
            || logbook.undoable().iter().any(|(_, later)| {
                later.at > record.at && later.change.steps.iter().any(|step| whole(step) && stands(step))
            })
        {
            return Err(WriteProblem::Changed.into());
        }
        if record.change.answers.is_some() {
            for step in &record.change.steps {
                if matches!(step.document, Document::Bib { .. }) && !reviewed(step, &record.change.action)? {
                    return Err(WriteProblem::Changed.into());
                }
            }
        }
        let claims = logbook.undo(store, named, cancel)?;
        let base = real.parent().ok_or(WriteProblem::Invalid)?;
        let pdfs = record
            .change
            .steps
            .iter()
            .flat_map(|step| &step.relies)
            .filter_map(|input| {
                let Document::Output { path } = &input.document else {
                    return None;
                };
                let name = path.strip_prefix(base).ok()?.to_str()?;
                saved::beside(&real, name).then(|| name.to_owned())
            })
            .collect();
        return Ok(Undone { claims, pdfs });
    }
    Err(WriteProblem::Changed.into())
}

fn print(text: &str) -> Fingerprint {
    Fingerprint::of_bytes(text.as_bytes())
}

/// A request's Undo covers exactly the reviewed file. Later entries may
/// follow an append, but the same words pasted elsewhere are not that append.
fn reviewed(step: &crate::logbook::Step, action: &str) -> Result<bool, WriteError> {
    let list = bib::read(step.document.file().ok_or(WriteProblem::Invalid)?)?;
    if print(&list) == step.mark {
        return Ok(true);
    }
    if action != "add-reference" {
        return Ok(false);
    }
    let [edit] = step.edits.as_slice() else {
        return Ok(false);
    };
    let Some(added) = edit.after.as_ref().and_then(|after| after.text.as_ref()) else {
        return Ok(false);
    };
    let file = BibFile::for_adding(&list).map_err(bib::problem)?;
    let Ok(entry) = file.entry(&edit.spot) else {
        return Ok(false);
    };
    let end = entry.place().end + added.len() - added.trim_end().len();
    Ok(list
        .get(..end)
        .is_some_and(|prefix| prefix.ends_with(added) && print(prefix) == step.mark))
}

/// Whether the earlier file change can still be taken back.
pub(crate) fn still_undoes(store: &Proposals, path: &Path, named: &Fingerprint) -> bool {
    if let Some(record) = store.logbook().record(named) {
        let Ok(real) = path.canonicalize() else { return false };
        return record.undoable()
            && record.change.steps.iter().any(|step| {
                belongs(step, &record.change.action, &real)
                    && (record.change.answers.is_none() || reviewed(step, &record.change.action).unwrap_or(false))
                    && step
                        .document
                        .carrier()
                        .and_then(|carrier| carrier.look(step))
                        .is_ok_and(|seen| seen.now.contains(&crate::logbook::Now::After))
            });
    }
    false
}
