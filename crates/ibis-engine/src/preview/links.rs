//! Which reference a person said a loose PDF belongs to. The answer stays on
//! this device, in a small private file beside the settings: neither the path
//! nor the file goes into a reference.
use super::*;
use crate::private_list::PrivateList;
use crate::write::{AddOutcome, Proposal, Receipt, Review, WriteProblem};
use crate::{picker::connection::Publication, service::verification::ConfirmedWork};
use ibis_core::contract::{Csl, ErrorCode, ErrorReason, SnapshotObject};
use std::path::{Path, PathBuf};

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    write: String,
    item: ItemRef,
    work: ConfirmedWork,
}

/// One answer: the place of the PDF, its contents, and what was said.
#[derive(serde::Serialize, serde::Deserialize)]
struct Entry {
    attachment: String,
    revision: String,
    item: String,
}

const LIST: PrivateList = PrivateList {
    version: 1,
    max_bytes: 8 * 1024 * 1024,
    max_entries: 10_000,
};

fn file(settings: &Path) -> PathBuf {
    settings.with_file_name("reader-links.json")
}

fn unavailable(_: impl std::fmt::Debug) -> EngineError {
    ErrorCode::SourceUnavailable.into()
}

/// Every answer given for a PDF's contents, with the place it was given for.
pub(super) type Answers = Vec<(String, String)>;

fn answers(entries: &[Entry], revision: &Fingerprint) -> Answers {
    let mut found: Answers = entries
        .iter()
        .filter(|entry| entry.revision == revision.as_str())
        .map(|entry| (entry.attachment.clone(), entry.item.clone()))
        .collect();
    found.sort();
    found
}

pub(super) fn read(settings: &Path, revision: &Fingerprint) -> Result<Answers, EngineError> {
    Ok(answers(&LIST.read(&file(settings)).map_err(unavailable)?, revision))
}

/// Why an answer no longer holds, and the title it was given for. Ask again,
/// and never take another reference in its place.
pub(crate) type Stale = (&'static str, String);

/// What a person said a PDF belongs to: about this file or, when every answer
/// given for its contents names one reference, about a copy of it elsewhere.
pub(super) fn answer(
    engine: &Engine,
    answers: &Answers,
    place: &Fingerprint,
) -> Result<Option<Result<SnapshotObject, Stale>>, EngineError> {
    if let Some((_, here)) = answers.iter().find(|(attachment, _)| attachment == place.as_str()) {
        return Ok(Some(resolve(engine, here)?.1));
    }
    let mut agreed: Option<(ItemRef, Result<SnapshotObject, Stale>)> = None;
    for (_, json) in answers {
        let (item, row) = resolve(engine, json)?;
        match &agreed {
            Some((other, _)) if *other != item => return Ok(None),
            Some((_, Err(_))) => {}
            _ => agreed = Some((item, row)),
        }
    }
    Ok(agreed.map(|(_, row)| row))
}

/// The same answer for the picker, which reads the PDF by its path.
pub(crate) fn told(
    engine: &Engine,
    settings: &Path,
    path: &Path,
    revision: &Fingerprint,
) -> Result<Option<Result<SnapshotObject, Stale>>, EngineError> {
    let place = Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes());
    answer(engine, &read(settings, revision)?, &place)
}

/// The reference an answer names today, if it still is the confirmed work. A
/// key that was renamed is followed to the one reference that is that work; a
/// key that now names another work is not.
fn resolve(engine: &Engine, json: &str) -> Result<(ItemRef, Result<SnapshotObject, Stale>), EngineError> {
    let Saved { item, work, .. } = serde_json::from_str(json).map_err(unavailable)?;
    let snapshot = engine.snapshot()?;
    let same = |row: &SnapshotObject| row.object.as_record().is_some_and(|record| work.matches(record));
    let row = match snapshot.get(&item) {
        Some(row) if same(row) => Ok(row.clone()),
        Some(_) => Err(("preview-link-changed", work.title)),
        None => {
            let mut rows = snapshot.objects().iter().filter(|row| same(row));
            match (rows.next(), rows.next()) {
                (Some(row), None) => Ok(SnapshotObject::clone(row)),
                _ => Err(("preview-link-missing", work.title)),
            }
        }
    };
    let named = row.as_ref().map_or(item, |row| row.object.id().clone());
    Ok((named, row))
}

#[derive(Clone)]
pub(super) enum Choice {
    Existing { item: ItemRef, cite: Fingerprint },
    Create(Csl),
}

pub(super) fn changed() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

/// Add the reference where the library keeps its references, through the same
/// checks and undo as every addition. One that is there already is taken.
fn create(engine: &Engine, settings: &Path, fields: Csl, cancel: &Cancellation) -> Result<ItemRef, EngineError> {
    let library = engine.add_library().ok_or(WriteProblem::NoTarget)?;
    let target = engine.add_destination(settings, Some(&library))?;
    let proposal = Proposal::by_person(target, fields.to_map());
    Ok(match engine.add(settings, proposal, Review::None, None, cancel)? {
        AddOutcome::Existing(record) => record.id,
        AddOutcome::Added { proposal, record, .. } => match (record, proposal.receipt) {
            (Some(record), _) => record.id,
            (None, Some(Receipt::Zotero { key, .. })) => ItemRef { library, key },
            _ => return Err(ErrorCode::SourceUnavailable.into()),
        },
        AddOutcome::Preview(_) => return Err(changed()),
    })
}

pub(super) fn save(
    publication: &Publication,
    settings: &Path,
    doc: &mut PreviewDocument,
    prior: &Answers,
    choice: Choice,
    cancel: &Cancellation,
    stopped: impl Fn() -> bool,
) -> Result<(), EngineError> {
    let engine = &publication.engine;
    // Reject a stale search result before anything is written.
    if let Choice::Existing { item, cite } = &choice
        && engine.snapshot()?.get(item).map(|row| &row.fingerprints.cite) != Some(cite)
    {
        return Err(changed());
    }
    if read(settings, &doc.revision)? != *prior {
        return Err(changed());
    }
    let (item, created) = match choice {
        Choice::Existing { item, .. } => (item, None),
        Choice::Create(fields) => {
            let work = ConfirmedWork::of(&fields);
            (create(engine, settings, fields, cancel)?, Some(work))
        }
    };
    let snapshot = engine.snapshot()?;
    let row = snapshot.get(&item);
    let work = match (row.and_then(|row| row.object.as_record()), created) {
        (Some(record), _) => ConfirmedWork::read(record),
        // Zotero has it, though it could not be read back yet. The link is
        // kept, so asking again never adds the reference a second time.
        (None, Some(work)) => work,
        (None, None) => return Err(changed()),
    };
    let mut source = doc.source.clone();
    if let Some(row) = row {
        source.bind(row)?;
    }
    let entry = Entry {
        attachment: source.identity.as_str().to_owned(),
        revision: doc.revision.as_str().to_owned(),
        item: serde_json::to_string(&Saved {
            write: crate::library::identity::random_id()?,
            item,
            work,
        })
        .map_err(unavailable)?,
    };
    let mut refused = Some(changed());
    LIST.update(&file(settings), |entries: &mut Vec<Entry>| {
        if answers(entries, &doc.revision) != *prior {
            return false;
        }
        // Past this point the link is saved, and the answer has to say so.
        if stopped() {
            refused = Some(ErrorCode::Cancelled.into());
            return false;
        }
        refused = None;
        entries.retain(|old| (&old.attachment, &old.revision) != (&entry.attachment, &entry.revision));
        if entries.len() >= LIST.max_entries {
            entries.remove(0);
        }
        entries.push(entry);
        true
    })
    .map_err(unavailable)?;
    if let Some(refused) = refused {
        return Err(refused);
    }
    if row.is_none() {
        return Err(ErrorCode::SourceUnavailable.into());
    }
    doc.source = source;
    Ok(())
}
