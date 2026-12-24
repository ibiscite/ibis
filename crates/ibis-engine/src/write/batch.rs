//! Several new references added together, where the library keeps them.
use super::*;
use ibis_core::contract::SnapshotObject;
use std::collections::HashSet;
use std::io::Write as _;
use std::sync::Arc;

/// Zotero takes one reference at a time, and the journal that undoes them keeps
/// the last 200. Zotero's own import is made for whole libraries.
pub(crate) const MAX_ZOTERO: usize = 100;

/// One new reference as it will be written.
pub(crate) struct NewWork {
    pub fields: Map<String, Value>,
    /// The key it states. It gets another where this one is taken.
    pub key: Option<String>,
    /// The person wants it beside a work it looks like.
    pub apart: bool,
    /// Zotero gets the first, a library file all of them.
    pub pdfs: Vec<Pdf>,
}

/// How to take a batch back.
#[derive(Debug)]
pub(crate) enum BatchUndo {
    File {
        path: PathBuf,
        token: Fingerprint,
    },
    /// By their journal IDs.
    Each(Vec<String>),
}

pub(crate) struct Batch {
    pub added: usize,
    /// The last one, to show.
    pub item: Option<ItemRef>,
    pub undo: BatchUndo,
    /// Why the rest was not added.
    pub stopped: Option<WriteError>,
    /// PDFs that did not follow their reference.
    pub without_pdf: usize,
}

impl Engine {
    /// Add one reference as the person typed it, under the key they chose.
    pub(crate) fn add_new(
        &self,
        settings: &Path,
        destination: Destination,
        fields: Map<String, Value>,
        key: Option<String>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        let library = destination.library().clone();
        let snapshot = self.snapshot().map_err(|_| WriteProblem::NotOpen)?;
        let mut records = snapshot.objects().iter().filter_map(|row| row.object.as_record());
        if let Some(key) = &key
            && records.any(|record| record.id.library == library && record.answers_to(key))
        {
            return Err(WriteProblem::KeyTaken.into());
        }
        let mut proposal = Proposal::by_person(destination, fields);
        proposal.preferred_key = key;
        let AddOutcome::Added { proposal, record, .. } = self.add(settings, proposal, Review::None, None, cancel)?
        else {
            return Err(WriteProblem::AlreadyInLibrary.into());
        };
        let item = match &proposal.receipt {
            Some(Receipt::Zotero { key, .. }) => Some(ItemRef {
                library,
                key: key.clone(),
            }),
            _ => record.map(|record| record.id),
        };
        Ok(Batch {
            added: 1,
            item,
            undo: BatchUndo::Each(vec![proposal.id.clone()]),
            stopped: None,
            without_pdf: 0,
        })
    }

    /// Add what `choose` picks after it has seen the references that are there
    /// now. A library file gets them in one change, which nothing can come
    /// between; Zotero one by one, and what it took before a failure stays.
    pub(crate) fn add_works(
        &self,
        settings: &Path,
        destination: &Destination,
        choose: impl FnOnce(&[Arc<SnapshotObject>]) -> Result<Vec<NewWork>, WriteError>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        match destination {
            Destination::Bibtex { file, .. } => self.add_to_file(settings, file, choose, cancel),
            Destination::Zotero { library, .. } => {
                let snapshot = self.snapshot().map_err(|_| WriteProblem::NotOpen)?;
                let rows = snapshot.objects().iter();
                let there: Vec<_> = rows
                    .filter(|row| row.object.id().library == *library)
                    .cloned()
                    .collect();
                self.add_to_zotero(settings, destination, &there, choose(&there)?, cancel)
            }
        }
    }

    fn add_to_file(
        &self,
        settings: &Path,
        file: &Target,
        choose: impl FnOnce(&[Arc<SnapshotObject>]) -> Result<Vec<NewWork>, WriteError>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        let store = Proposals::beside(settings);
        let _lock = store.lock()?;
        let before = bib::read(&file.path)?;
        let bibliography = BibFile::read(&before).map_err(bib::problem)?;
        let current = bib::sound(file, &before)?;
        let objects = current.snapshot.objects();
        let works = choose(objects)?;
        if works.is_empty() {
            return Err(WriteProblem::AlreadyInLibrary.into());
        }
        let keys = keys(&works, KeyStyle::infer(objects), |key| bibliography.key_taken(key));
        let mut entries = Vec::with_capacity(works.len());
        for (work, key) in works.iter().zip(&keys) {
            cancelled(cancel)?;
            entries.push(bib::entry(&bibliography, key, &work.fields)?);
        }
        let mut after = bibliography.append(&entries.join("\n\n"));
        let mut pdfs = saved::Copies::new(&file.path, &bibliography)?;
        for (work, key) in works.into_iter().zip(&keys) {
            for pdf in work.pdfs {
                cancelled(cancel)?;
                pdfs.add(key, &work.fields, &pdf)?;
            }
        }
        if !pdfs.is_empty() {
            after = saved::attach(&BibFile::read(&after).map_err(bib::problem)?, &pdfs.places());
        }
        bib::check_write(file, &before, cancel)?;
        let done = saved::save(&file.path, pdfs.staged())?;
        let token = bib::replace(&store, file, &before, &after, cancel).inspect_err(|_| saved::remove(&done))?;
        let token = if done.is_empty() {
            token
        } else {
            saved::token(&token, &done)
        };
        let _ = self.reload_libraries(Some(&file.library), &Cancellation::default());
        let item = (self.snapshot().ok())
            .zip(keys.last())
            .and_then(|(snapshot, key)| snapshot.unique_key_owner(key).cloned());
        Ok(Batch {
            added: keys.len(),
            item,
            undo: BatchUndo::File {
                path: file.path.clone(),
                token,
            },
            stopped: None,
            without_pdf: 0,
        })
    }

    fn add_to_zotero(
        &self,
        settings: &Path,
        destination: &Destination,
        there: &[Arc<SnapshotObject>],
        works: Vec<NewWork>,
        cancel: &Cancellation,
    ) -> Result<Batch, WriteError> {
        if works.len() > MAX_ZOTERO {
            return Err(WriteProblem::TooMany.into());
        }
        let used: HashSet<String> = there
            .iter()
            .filter_map(|row| row.object.as_record())
            .flat_map(Record::lookup_keys)
            .map(str::to_lowercase)
            .collect();
        let mut given = HashSet::new();
        let mut batch = Batch {
            added: 0,
            item: None,
            undo: BatchUndo::Each(vec![]),
            stopped: None,
            without_pdf: 0,
        };
        let mut ids = vec![];
        for work in works {
            // Zotero gives a key of its own to a reference that brings none.
            let key = work.key.filter(|key| {
                let key = key.to_lowercase();
                !used.contains(&key) && given.insert(key)
            });
            let mut proposal = Proposal::by_person(destination.clone(), work.fields);
            proposal.preferred_key = key;
            let mut pdfs = work.pdfs.into_iter();
            let pdf = pdfs.next();
            match self.add_unread(settings, proposal, work.apart, Review::None, pdf, cancel) {
                Ok(AddOutcome::Added {
                    proposal,
                    attachment_saved,
                    ..
                }) => {
                    batch.added += 1;
                    batch.without_pdf += pdfs.len() + usize::from(attachment_saved == Some(false));
                    if let Some(Receipt::Zotero { key, .. }) = &proposal.receipt {
                        batch.item = Some(ItemRef {
                            library: destination.library().clone(),
                            key: key.clone(),
                        });
                    }
                    ids.push(proposal.id.clone());
                }
                // Someone added it to Zotero since the review.
                Ok(AddOutcome::Existing(_)) => {}
                Ok(AddOutcome::Preview(_)) => return Err(WriteProblem::Invalid.into()),
                Err(error) => {
                    batch.stopped = Some(error);
                    break;
                }
            }
        }
        if ids.is_empty() {
            return Err(batch.stopped.unwrap_or_else(|| WriteProblem::AlreadyInLibrary.into()));
        }
        batch.undo = BatchUndo::Each(ids);
        let _ = self.reload_libraries(Some(destination.library()), &Cancellation::default());
        Ok(batch)
    }

    /// Take a batch back. What someone changed since stays, and is what the
    /// next try is for.
    pub(crate) fn undo_works(
        &self,
        settings: &Path,
        undo: BatchUndo,
        cancel: &Cancellation,
    ) -> Result<(), (WriteError, BatchUndo)> {
        let store = Proposals::beside(settings);
        let ids = match undo {
            BatchUndo::File { path, token } => {
                let result = bib::undo(&store, &path, &token, cancel);
                let _ = self.reload_libraries(None, &Cancellation::default());
                return result.map_err(|error| (error, BatchUndo::File { path, token }));
            }
            BatchUndo::Each(ids) => ids,
        };
        let mut left = vec![];
        let mut why = None;
        for id in ids.into_iter().rev() {
            let gone = cancelled(cancel).map_err(WriteError::from).and_then(|()| {
                let _lock = store.lock()?;
                self.take_out(settings, &store, &id, cancel)
            });
            if let Err(error) = gone {
                why.get_or_insert(error);
                left.push(id);
            }
        }
        let _ = self.reload_libraries(None, &Cancellation::default());
        left.reverse();
        why.map_or(Ok(()), |error| Err((error, BatchUndo::Each(left))))
    }
}

/// The key of each: its own where that is free, the first to state it first,
/// and else one in the file's style that none of them states.
fn keys(works: &[NewWork], style: KeyStyle, taken: impl Fn(&str) -> bool) -> Vec<String> {
    let mut used = HashSet::new();
    let stated: Vec<Option<&String>> = works
        .iter()
        .map(|work| {
            let own = work.key.as_ref();
            own.filter(|key| usable_citation_key(key) && !taken(key) && used.insert(key.to_lowercase()))
        })
        .collect();
    works
        .iter()
        .zip(stated)
        .map(|(work, stated)| {
            stated.cloned().unwrap_or_else(|| {
                let fields = CitableFields::new(work.fields.clone());
                let key = style.key(&fields, |key| taken(key) || used.contains(&key.to_lowercase()));
                used.insert(key.to_lowercase());
                key
            })
        })
        .collect()
}

/// `bytes` in a new file in `directory`, to be put in place later.
pub(super) fn staged(directory: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile, WriteError> {
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(|_| WriteProblem::NotWritten)?;
    file.write_all(bytes).map_err(|_| WriteProblem::NotWritten)?;
    file.as_file().sync_all().map_err(|_| WriteProblem::NotWritten)?;
    Ok(file)
}
