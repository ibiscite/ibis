//! A Reader link belongs to this device. Neither the path nor the file goes into a synced record.
use super::*;
use crate::library::{
    merge,
    store::{self, LocalLibrary, unavailable},
};
use ibis_core::contract::{Csl, ErrorCode, ErrorReason, LibraryId};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::Path;

fn library_id(db: &Connection) -> Result<LibraryId, EngineError> {
    let id: String = db
        .query_row("SELECT id FROM library", [], |row| row.get(0))
        .map_err(unavailable)?;
    LibraryId::new(&id).map_err(unavailable)
}

pub(super) fn local_library(settings: &Path) -> Result<Option<Box<Engine>>, EngineError> {
    let Some(db) = LocalLibrary::existing(&crate::settings::library_root(settings)?)? else {
        return Ok(None);
    };
    let snapshot = merge::committed(&db, &library_id(&db)?)?;
    Ok(Some(Box::new(Engine::from_snapshot(Arc::new(snapshot)))))
}

fn lookup(db: &Connection, doc: &PreviewDocument) -> Result<Option<ItemRef>, EngineError> {
    let data: Option<String> = db
        .query_row(
            "SELECT item FROM reader_links WHERE attachment=? AND revision=?",
            params![doc.source.identity.as_str(), doc.revision.as_str()],
            |row| row.get(0),
        )
        .optional()
        .map_err(unavailable)?;
    data.map(|json| serde_json::from_str(&json).map_err(unavailable))
        .transpose()
}

pub(super) fn restore(
    doc: &mut PreviewDocument,
    settings: &Path,
    engine: &Engine,
    library: Option<&crate::settings::LibrarySetting>,
    profile: Option<&str>,
    cancel: &Cancellation,
) -> Result<(), EngineError> {
    let Some(db) = LocalLibrary::existing(&crate::settings::library_root(settings)?)? else {
        return Ok(());
    };
    if !db.table_exists(None, "reader_links").map_err(unavailable)? {
        return Ok(());
    }
    let Some(item) = lookup(&db, doc)? else {
        return Ok(());
    };
    if item.library == library_id(&db)? {
        let local = Engine::from_snapshot(Arc::new(merge::committed(&db, &item.library)?));
        doc.source.bind(&local, &item)?;
        doc.local = Some(Box::new(local));
    } else {
        if let Some(library) = library {
            crate::picker::open_library(engine, library, false, profile, cancel)?;
        }
        doc.source.bind(engine, &item)?;
    }
    Ok(())
}

pub(super) enum Choice<'a> {
    Existing(&'a ItemRef, &'a Fingerprint),
    Create(&'a Csl),
}

pub(super) fn changed() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

pub(super) fn save(
    settings: &Path,
    doc: &mut PreviewDocument,
    engine: &Engine,
    choice: Choice<'_>,
) -> Result<ItemRef, EngineError> {
    let mut local = LocalLibrary::connect(&crate::settings::library_root(settings)?)?;
    let tx = local
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(unavailable)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS reader_links(
        attachment TEXT NOT NULL, revision TEXT NOT NULL, item TEXT NOT NULL,
        PRIMARY KEY(attachment,revision))",
    )
    .map_err(unavailable)?;
    let prior = lookup(&tx, doc)?;
    let item = match choice {
        Choice::Existing(item, _) => item.clone(),
        Choice::Create(fields) => {
            if prior.is_some() {
                return Err(changed());
            }
            let mut objects = store::read_objects(&tx, &local.id)?;
            store::save_in(&tx, &local.id, &mut objects, None, fields.clone(), None, None)?
        }
    };
    if prior.as_ref().is_some_and(|old| old != &item) {
        return Err(changed());
    }
    let local = if item.library == local.id {
        let snapshot = merge::snapshot(&tx, store::read_objects(&tx, &local.id)?)?;
        Some(Engine::from_snapshot(Arc::new(snapshot)))
    } else {
        None
    };
    let mut source = doc.source.clone();
    source.bind(local.as_ref().unwrap_or(engine), &item)?;
    if let Choice::Existing(_, cite) = choice
        && source.cite.as_ref() != Some(cite)
    {
        return Err(changed());
    }
    if prior.is_none() {
        tx.execute(
            "INSERT INTO reader_links VALUES (?,?,?)",
            params![
                source.identity.as_str(),
                doc.revision.as_str(),
                serde_json::to_string(&item).map_err(unavailable)?
            ],
        )
        .map_err(unavailable)?;
    }
    tx.commit().map_err(unavailable)?;
    doc.source = source;
    doc.local = local.map(Box::new);
    Ok(item)
}
