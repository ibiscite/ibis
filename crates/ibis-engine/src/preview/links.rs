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

// A proposal also checks for an existing link. The user can ask to link
// before the optional restore job has even started.
pub(super) fn prepare(
    mut doc: Arc<PreviewDocument>,
    settings: &Path,
    engine: &Engine,
    library: Option<&LibrarySetting>,
    profile: Option<&str>,
    cancel: &Cancellation,
    details: Option<impl FnOnce() -> Option<ibis_sources::pdf::PdfDetails>>,
) -> Result<PreviewResult, EngineError> {
    let root = crate::settings::library_root(settings)?;
    let saved_at = LocalLibrary::saved_at(&root);
    let db = LocalLibrary::existing(&root)?;
    let prior = match db.as_ref() {
        Some(db) if db.table_exists(None, "reader_links").map_err(unavailable)? => lookup(db, &doc)?,
        _ => None,
    };
    if prior.is_none() && details.is_none() {
        return Ok(PreviewResult::NoLink);
    }
    let local_id = db.as_ref().map(library_id).transpose()?;
    let is_local = prior
        .as_ref()
        .is_some_and(|item| Some(&item.library) == local_id.as_ref());
    let local = db.as_ref().filter(|_| is_local).map(committed).transpose()?;
    if is_local && let (Some(item), Some(local)) = (&prior, &local) {
        if local.snapshot()?.get(item).is_some() {
            let info = Arc::make_mut(&mut doc);
            info.source.bind(local, item)?;
            info.local = true;
            return Ok(PreviewResult::Restored { doc, labels: None });
        }
        if details.is_none() {
            return Ok(PreviewResult::NoLink);
        }
    }
    let opened = match library {
        Some(LibrarySetting::Bibtex(path)) => engine.open_file_id(path, cancel).map(Some),
        Some(other) => crate::picker::open_library(engine, other, false, profile, cancel).map(|()| None),
        // An open picker already owns its selected libraries.
        None => Ok(None),
    };
    cancel.check()?;
    // ItemRef includes the library ID. Only a successful read of that library
    // can establish that a previously linked record has disappeared.
    let mut source = match opened {
        Err(_) => LinkSource::Unavailable,
        Ok(file) => LinkSource::Libraries(
            engine
                .libraries()?
                .libraries
                .into_iter()
                .filter(|info| Some(&info.id) != local_id.as_ref())
                .filter(|info| match library {
                    Some(LibrarySetting::Bibtex(_)) => file.as_ref() == Some(&info.id),
                    Some(LibrarySetting::Zotero(set)) => {
                        info.zotero.as_ref().is_some_and(|id| set.libraries().contains(id))
                    }
                    Some(LibrarySetting::ZoteroWeb(set)) => {
                        info.zotero_web.as_ref().is_some_and(|id| set.libraries().contains(id))
                    }
                    None => true,
                })
                .map(|info| info.id)
                .collect(),
        ),
    };
    if !is_local && let Some(item) = &prior {
        if !matches!(&source, LinkSource::Libraries(ids) if ids.contains(&item.library)) {
            source = LinkSource::Unchecked;
        } else if engine.snapshot()?.get(item).is_some() {
            Arc::make_mut(&mut doc).source.bind(engine, item)?;
            return Ok(PreviewResult::Restored { doc, labels: None });
        } else if !can_verify_missing(engine, item)? {
            source = LinkSource::Unchecked;
        }
    }
    let Some(details) = details else {
        return Ok(PreviewResult::NoLink);
    };
    let (details, local) = match source {
        LinkSource::Unchecked => (None, None),
        _ => {
            let local = match local {
                Some(local) => Some(local),
                None => db.as_ref().map(committed).transpose()?,
            };
            (details().map(Box::new), local)
        }
    };
    cancel.check()?;
    Ok(PreviewResult::Link {
        prior,
        source,
        details,
        local,
        saved_at,
    })
}

fn can_verify_missing(engine: &Engine, item: &ItemRef) -> Result<bool, EngineError> {
    Ok(engine.libraries()?.libraries.iter().any(|info| {
        info.id == item.library
            && info.refresh_error.is_none()
            && !info.cut_short
            && !info.duplicate_keys.contains_key(&item.key)
            && !info.damaged_keys.contains_key(&item.key)
    }))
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
    prior: Option<&ItemRef>,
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
    if lookup(&tx, doc)?.as_ref() != prior {
        return Err(changed());
    }
    if let Some(old) = prior {
        let current = if old.library == local.id {
            merge::snapshot(&tx, store::read_objects(&tx, &local.id)?)?
                .get(old)
                .is_some()
        } else {
            !can_verify_missing(engine, old)? || engine.snapshot()?.get(old).is_some()
        };
        if current {
            return Err(changed());
        }
    }
    let item = match choice {
        Choice::Existing(item, _) => item.clone(),
        Choice::Create(fields) => {
            let mut objects = store::read_objects(&tx, &local.id)?;
            store::save_in(&tx, &local.id, &mut objects, None, fields.clone(), None, None)?
        }
    };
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
    tx.execute(
        "INSERT INTO reader_links VALUES (?,?,?)
             ON CONFLICT(attachment,revision) DO UPDATE SET item=excluded.item",
        params![
            source.identity.as_str(),
            doc.revision.as_str(),
            serde_json::to_string(&item).map_err(unavailable)?
        ],
    )
    .map_err(unavailable)?;
    tx.commit().map_err(unavailable)?;
    doc.source = source;
    doc.local = local.is_some();
    Ok(())
}
