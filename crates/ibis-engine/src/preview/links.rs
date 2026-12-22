//! A Reader link belongs to this device. Neither the path nor the file goes into a synced record.
use super::*;
use crate::library::{
    merge,
    store::{self, LocalLibrary, unavailable},
};
use crate::settings::LibrarySetting;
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
    committed(&db).map(Some)
}

fn committed(db: &Connection) -> Result<Box<Engine>, EngineError> {
    let snapshot = merge::committed(db, &library_id(db)?)?;
    Ok(Box::new(Engine::from_snapshot(Arc::new(snapshot))))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Saved {
    write: String,
    item: ItemRef,
    work: crate::service::verification::ConfirmedWork,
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

fn open(
    engine: &Engine,
    library: Option<&LibrarySetting>,
    profile: Option<&str>,
    cancel: &Cancellation,
) -> Result<Vec<LibraryId>, EngineError> {
    let Some(library) = library else { return Ok(Vec::new()) };
    if let LibrarySetting::Bibtex(path) = library {
        return engine.open_file_id(path, cancel).map(|id| vec![id]);
    }
    crate::picker::open_library(engine, library, false, profile, cancel)?;
    Ok(engine
        .libraries()?
        .libraries
        .into_iter()
        .filter(|info| match library {
            LibrarySetting::Zotero(set) => info.zotero.as_ref().is_some_and(|id| set.libraries().contains(id)),
            LibrarySetting::ZoteroWeb(set) => info.zotero_web.as_ref().is_some_and(|id| set.libraries().contains(id)),
            LibrarySetting::Bibtex(_) => false,
        })
        .map(|info| info.id)
        .collect())
}

pub(super) fn prepare(
    mut doc: Arc<PreviewDocument>,
    settings: &Path,
    engine: &Engine,
    selection: (Option<&LibrarySetting>, Option<&str>),
    cancel: &Cancellation,
    restore_only: bool,
    details: impl FnOnce() -> Option<ibis_sources::pdf::PdfDetails>,
) -> Result<PreviewResult, EngineError> {
    let (library, profile) = selection;
    let root = crate::settings::library_root(settings)?;
    let db = LocalLibrary::existing(&root)?;
    let prior = match db.as_ref() {
        Some(db) if db.table_exists(None, "reader_links").map_err(unavailable)? => lookup(db, &doc)?,
        _ => None,
    };
    if prior.is_none() && restore_only {
        return Ok(PreviewResult::NoLink);
    }
    let selected = std::cell::LazyCell::new(|| open(engine, library, profile, cancel).ok());
    let mut notice = None;
    if let (Some(db), Some(json)) = (&db, &prior) {
        let Saved { item, work, .. } = serde_json::from_str(json).map_err(unavailable)?;
        let local_id = library_id(db)?;
        let external = item.library != local_id && selected.as_ref().is_some_and(|ids| ids.contains(&item.library));
        cancel.check()?;
        let item = if external { engine.linked_reference(&item) } else { item };
        let local = item.library == local_id;
        let snapshot = if local {
            Some(Arc::new(merge::committed(db, &local_id)?))
        } else if external {
            Some(engine.snapshot()?)
        } else {
            None
        };
        let row = snapshot.as_ref().and_then(|s| s.resolve_record(&item));
        let reason = match row.and_then(|r| r.object.as_record().map(|record| (r, record))) {
            Some((row, record)) if work.matches(record) => {
                let info = Arc::make_mut(&mut doc);
                info.source.bind(row)?;
                info.local = local;
                return Ok(PreviewResult::Restored { doc, labels: None });
            }
            Some(_) => "preview-link-changed",
            None => "preview-link-missing",
        };
        notice = Some((reason, work.title));
    }
    let source = (*selected).clone();
    let saved_at = LocalLibrary::saved_at(&root);
    let local = local_library(settings)?;
    cancel.check()?;
    Ok(PreviewResult::Link {
        prior,
        notice,
        source,
        details: details().map(Box::new),
        local,
        saved_at,
    })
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
    prior: Option<&str>,
    choice: Choice<'_>,
) -> Result<(), EngineError> {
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
    if lookup(&tx, doc)?.as_deref() != prior {
        return Err(changed());
    }
    let item = match choice {
        Choice::Existing(item, _) => item.clone(),
        Choice::Create(fields) => {
            let mut objects = store::read_objects(&tx, &local.id)?;
            store::save_in(&tx, &local.id, &mut objects, None, fields.clone(), None, None)?
        }
    };
    let is_local = item.library == local.id;
    let snapshot = if is_local {
        Arc::new(merge::snapshot(&tx, store::read_objects(&tx, &local.id)?)?)
    } else {
        engine.snapshot()?
    };
    let mut source = doc.source.clone();
    let row = snapshot.get(&item).ok_or_else(changed)?;
    source.bind(row)?;
    if let Choice::Existing(_, cite) = choice
        && source.cite.as_ref() != Some(cite)
    {
        return Err(changed());
    }
    tx.execute(
        "INSERT INTO reader_links VALUES (?,?,?)
             ON CONFLICT(attachment,revision) DO UPDATE SET item=excluded.item",
        params![
            source.identity.as_str(),
            doc.revision.as_str(),
            serde_json::to_string(&Saved {
                write: crate::library::identity::random_id()?,
                item,
                work: crate::service::verification::ConfirmedWork::read(row.object.as_record().ok_or_else(changed)?),
            })
            .map_err(unavailable)?
        ],
    )
    .map_err(unavailable)?;
    tx.commit().map_err(unavailable)?;
    doc.source = source;
    doc.local = is_local;
    Ok(())
}
