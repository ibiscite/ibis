//! A Reader link belongs to this device. Neither the path nor the file goes into a synced record.
use super::*;
use crate::library::{
    merge,
    store::{self, LocalLibrary, unavailable},
};
use crate::{picker::connection::Publication, service::verification::ConfirmedWork};
use ibis_core::contract::{Csl, ErrorCode, ErrorReason, Snapshot, SnapshotObject};
use rusqlite::{Connection, TransactionBehavior, params};
use std::path::Path;

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    write: String,
    item: ItemRef,
    work: ConfirmedWork,
}

/// A reference edited here can have become another work than its source lists.
pub(super) fn matches_provider(provider: &Snapshot, item: &ItemRef, work: &ConfirmedWork) -> bool {
    let row = provider.get(item).and_then(|row| row.object.as_record());
    row.is_some_and(|record| work.matches(record))
}

/// Every answer given for a PDF's contents, with the place it was given for.
pub(super) type Answers = Vec<(String, String)>;

fn answers(db: &Connection, revision: &Fingerprint) -> Result<Answers, EngineError> {
    let mut rows = db
        .prepare("SELECT attachment, item FROM reader_links WHERE revision=?1 ORDER BY attachment")
        .map_err(unavailable)?;
    let rows = rows.query_map([revision.as_str()], |row| Ok((row.get(0)?, row.get(1)?)));
    rows.and_then(Iterator::collect).map_err(unavailable)
}

pub(super) fn read(settings: &Path, revision: &Fingerprint) -> Result<Answers, EngineError> {
    match LocalLibrary::existing(&crate::settings::library_root(settings)?)? {
        // A library that no Reader has linked from yet may not have the table.
        Some(db) if db.table_exists(None, "reader_links").map_err(unavailable)? => answers(&db, revision),
        _ => Ok(Vec::new()),
    }
}

/// Why an answer no longer holds, and the title it was given for. Ask again,
/// and never take another reference in its place.
pub(crate) type Stale = (&'static str, String);

/// What a person said a PDF belongs to: about this file or, when every answer
/// given for its contents names one reference, about a copy of it elsewhere.
pub(super) fn answer(
    engine: &Engine,
    provider: Option<&Snapshot>,
    answers: &Answers,
    place: &Fingerprint,
) -> Result<Option<Result<SnapshotObject, Stale>>, EngineError> {
    if let Some((_, here)) = answers.iter().find(|(attachment, _)| attachment == place.as_str()) {
        return Ok(Some(resolve(engine, provider, here)?.1));
    }
    let mut agreed: Option<(ItemRef, Result<SnapshotObject, Stale>)> = None;
    for (_, json) in answers {
        let (item, row) = resolve(engine, provider, json)?;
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
    answer(engine, None, &read(settings, revision)?, &place)
}

/// Follow a local redirect or an exact, live provider binding only if it
/// still identifies the confirmed work. Also the reference it names today.
fn resolve(
    engine: &Engine,
    provider: Option<&Snapshot>,
    json: &str,
) -> Result<(ItemRef, Result<SnapshotObject, Stale>), EngineError> {
    let Saved { item, work, .. } = serde_json::from_str(json).map_err(unavailable)?;
    let linked = engine.linked_reference(&item);
    let snapshot = engine.snapshot()?;
    let row = snapshot.resolve_record(&linked);
    let named = row.map_or(&linked, |row| row.object.id()).clone();
    let same = |row: &SnapshotObject| row.object.as_record().is_some_and(|record| work.matches(record));
    let listed = match provider {
        _ if linked == item => true,
        Some(provider) => provider.get(&item).is_some_and(same),
        // The picker's engine holds the rows of an open file, and none of Zotero's.
        None => engine.source_row(&item).is_none_or(|row| same(&row)),
    };
    let row = match row {
        Some(row) if listed && same(row) => Ok(row.clone()),
        None if listed => Err(("preview-link-missing", work.title)),
        _ => Err(("preview-link-changed", work.title)),
    };
    Ok((named, row))
}

#[derive(Clone)]
pub(super) enum Choice {
    Existing {
        item: ItemRef,
        provider: ItemRef,
        cite: Fingerprint,
    },
    Create(Csl),
}

pub(super) fn changed() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

pub(super) fn save(
    publication: &Publication,
    settings: &Path,
    doc: &mut PreviewDocument,
    prior: &Answers,
    choice: Choice,
    stopped: impl Fn() -> bool,
) -> Result<(), EngineError> {
    // Reject a stale search result before even creating the device store.
    let snapshot = publication.engine.snapshot()?;
    if let Choice::Existing { item, cite, .. } = &choice
        && snapshot.get(item).map(|row| &row.fingerprints.cite) != Some(cite)
    {
        return Err(changed());
    }
    let root = crate::settings::library_root(settings)?;
    let mut local = LocalLibrary::connect(&root)?;
    let tx = local
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(unavailable)?;
    if answers(&tx, &doc.revision)? != *prior {
        return Err(changed());
    }
    let (item, provider, snapshot) = match choice {
        Choice::Existing { item, provider, cite } => {
            if item.library == local.id && provider == item {
                let now = merge::snapshot(&tx, store::read_objects(&tx, &local.id)?)?;
                if now.get(&item).map(|r| &r.fingerprints.cite) != Some(&cite) {
                    return Err(changed());
                }
            }
            (item, provider, snapshot)
        }
        Choice::Create(fields) => {
            let mut objects = store::read_objects(&tx, &local.id)?;
            let item = store::save_in(&tx, &local.id, &mut objects, None, fields, None, None)?;
            (item.clone(), item, Arc::new(merge::snapshot(&tx, objects)?))
        }
    };
    let mut source = doc.source.clone();
    let row = snapshot.get(&item).ok_or_else(changed)?;
    source.bind(row)?;
    let work = ConfirmedWork::read(row.object.as_record().ok_or_else(changed)?);
    if provider != item && !matches_provider(&publication.provider, &provider, &work) {
        return Err(changed());
    }
    let saved = serde_json::to_string(&Saved {
        write: crate::library::identity::random_id()?,
        item: provider,
        work,
    })
    .map_err(unavailable)?;
    tx.execute(
        "INSERT INTO reader_links VALUES (?,?,?)
             ON CONFLICT(attachment,revision) DO UPDATE SET item=excluded.item",
        params![source.identity.as_str(), doc.revision.as_str(), saved],
    )
    .map_err(unavailable)?;
    // Past this point the link is saved, and the answer has to say so.
    if stopped() {
        return Err(ErrorCode::Cancelled.into());
    }
    tx.commit().map_err(unavailable)?;
    doc.source = source;
    Ok(())
}
