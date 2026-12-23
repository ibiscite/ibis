//! A Reader link belongs to this device. Neither the path nor the file goes into a synced record.
use super::*;
use crate::library::{
    merge,
    store::{self, LocalLibrary, unavailable},
};
use crate::{picker::connection::Publication, service::verification::ConfirmedWork};
use ibis_core::contract::{Csl, ErrorCode, ErrorReason};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    write: String,
    item: ItemRef,
    work: ConfirmedWork,
}

fn matches_provider(publication: &Publication, item: &ItemRef, work: &ConfirmedWork) -> bool {
    publication
        .provider
        .get(item)
        .and_then(|row| row.object.as_record())
        .is_some_and(|record| work.matches(record))
}

fn lookup(db: &Connection, doc: &PreviewDocument) -> Result<Option<String>, EngineError> {
    db.query_row(
        "SELECT item FROM reader_links WHERE attachment=? AND revision=?",
        params![doc.source.identity.as_str(), doc.revision.as_str()],
        |row| row.get(0),
    )
    .optional()
    .map_err(unavailable)
}

pub(super) fn prior(settings: &Path, doc: &PreviewDocument) -> Result<Option<String>, EngineError> {
    match LocalLibrary::existing(&crate::settings::library_root(settings)?)? {
        // A library that no Reader has linked from yet may not have the table.
        Some(db) if db.table_exists(None, "reader_links").map_err(unavailable)? => lookup(&db, doc),
        _ => Ok(None),
    }
}

/// Follow a local redirect or an exact, live provider binding only if it
/// still identifies the confirmed work.
pub(super) fn restore(
    publication: &Publication,
    doc: &mut PreviewDocument,
    json: &str,
) -> Result<Option<(&'static str, String)>, EngineError> {
    let Saved { item, work, .. } = serde_json::from_str(json).map_err(unavailable)?;
    let snapshot = publication.engine.snapshot()?;
    let linked = publication.engine.linked_reference(&item);
    if linked != item && !matches_provider(publication, &item, &work) {
        return Ok(Some(("preview-link-changed", work.title)));
    }
    let reason = match snapshot.resolve_record(&linked) {
        Some(row) if row.object.as_record().is_some_and(|record| work.matches(record)) => {
            doc.source.bind(row)?;
            return Ok(None);
        }
        Some(_) => "preview-link-changed",
        None => "preview-link-missing",
    };
    Ok(Some((reason, work.title)))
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
    prior: Option<&str>,
    choice: Choice,
    stopped: impl Fn() -> bool,
) -> Result<String, EngineError> {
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
    if lookup(&tx, doc)?.as_deref() != prior {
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
    if provider != item && !matches_provider(publication, &provider, &work) {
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
    Ok(saved)
}
