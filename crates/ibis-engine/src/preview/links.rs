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

/// One loose opening and its worker share this publication. A selected file
/// is a read-only source, never an instruction to import into the Library.
#[derive(Default)]
pub struct LinkLibrary {
    source: Option<(LibrarySetting, Option<String>)>,
    publication: Mutex<Option<Publication>>,
}

type Stamp = std::time::SystemTime;

#[derive(Clone)]
pub(super) struct Publication {
    pub engine: Engine,
    pub local: Option<LibraryId>,
    saved: Option<Stamp>,
    file: Option<(Stamp, u64)>,
    available: bool,
}

impl LinkLibrary {
    pub(super) fn new(source: Option<(LibrarySetting, Option<String>)>) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }

    pub(super) fn key(&self) -> Option<Fingerprint> {
        let source = self.source.as_ref()?;
        Some(Fingerprint::of_bytes(&serde_json::to_vec(source).ok()?))
    }

    pub(super) fn current(&self, settings: &Path, cancel: &Cancellation) -> Result<Publication, EngineError> {
        let root = crate::settings::library_root(settings)?;
        let file = match &self.source {
            Some((LibrarySetting::Bibtex(path), _)) => std::fs::metadata(ibis_sources::folder::library_file(path))
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len()))),
            _ => None,
        };
        let mut cache = self.publication.recover_lock();
        cancel.check()?;
        let saved = LocalLibrary::saved_at(&root);
        if cache
            .as_ref()
            .is_none_or(|p| p.file != file || (p.saved.is_some() && saved.is_none()))
        {
            let engine = Engine::new()?
                .without_file_watches()
                .with_online_settings(settings.to_owned());
            let available = self.source.as_ref().is_none_or(|(source, profile)| {
                crate::picker::open_library(&engine, source, false, profile.as_deref(), cancel).is_ok()
            });
            cancel.check()?;
            *cache = Some(Publication {
                engine,
                available,
                file,
                saved: None,
                local: None,
            });
        }
        let publication = cache.as_mut().ok_or(ErrorCode::Internal)?;
        if publication.saved != saved {
            let db = LocalLibrary::existing(&root)?.ok_or_else(changed)?;
            let id = library_id(&db)?;
            let snapshot = merge::committed(&db, &id)?;
            cancel.check()?;
            publication
                .engine
                .publish_committed(&id, &snapshot, publication.local.clone(), None)?;
            publication.local = Some(id);
            publication.saved = saved;
        }
        Ok(publication.clone())
    }

    pub(super) fn can_reveal(&self, source: &PreviewSource) -> bool {
        self.publication
            .recover_lock()
            .as_ref()
            .is_some_and(|p| shell::can_reveal(&p.engine, source))
    }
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

impl LinkLibrary {
    pub(super) fn prepare(
        &self,
        mut doc: Arc<PreviewDocument>,
        settings: &Path,
        cancel: &Cancellation,
        restore_only: bool,
        details: impl FnOnce() -> Option<ibis_sources::pdf::PdfDetails>,
    ) -> Result<PreviewResult, EngineError> {
        let root = crate::settings::library_root(settings)?;
        let db = LocalLibrary::existing(&root)?;
        let prior = match db.as_ref() {
            Some(db) if db.table_exists(None, "reader_links").map_err(unavailable)? => lookup(db, &doc)?,
            _ => None,
        };
        if prior.is_none() && restore_only {
            return Ok(PreviewResult::NoLink);
        }
        let publication = self.current(settings, cancel)?;
        let mut notice = None;
        if let (Some(db), Some(json)) = (&db, &prior) {
            let Saved { item, work, .. } = serde_json::from_str(json).map_err(unavailable)?;
            let snapshot = publication.engine.snapshot()?;
            let row = snapshot.resolve_record(&item);
            let reason = match row.and_then(|r| r.object.as_record().map(|record| (r, record))) {
                Some((row, record)) if work.matches(record) => {
                    // Only follow a committed projection of this exact provider
                    // record, after verifying the provider still names this work.
                    let projected = if let Some(local) = &publication.local
                        && item.library != *local
                    {
                        db.query_row(
                            "SELECT item FROM source_links WHERE source=? AND external=?",
                            params![item.library.as_str(), item.key],
                            |r| r.get::<_, String>(0),
                        )
                        .optional()
                        .map_err(unavailable)?
                        .and_then(|key| {
                            snapshot.resolve_record(&ItemRef {
                                library: local.clone(),
                                key,
                            })
                        })
                        .filter(|r| r.object.as_record().is_some_and(|r| work.matches(r)))
                    } else {
                        None
                    };
                    Arc::make_mut(&mut doc).source.bind(projected.unwrap_or(row))?;
                    return Ok(PreviewResult::Restored { doc, labels: None });
                }
                Some(_) => "preview-link-changed",
                None => "preview-link-missing",
            };
            notice = Some((reason, work.title));
        }
        cancel.check()?;
        Ok(PreviewResult::Link {
            prior,
            notice,
            available: publication.available,
            details: details().map(Box::new),
        })
    }
}

pub(super) enum Choice<'a> {
    Existing(&'a ItemRef, &'a Fingerprint),
    Create(&'a Csl),
}

pub(super) fn changed() -> EngineError {
    EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged)
}

impl LinkLibrary {
    pub(super) fn save(
        &self,
        settings: &Path,
        doc: &mut PreviewDocument,
        prior: Option<&str>,
        choice: Choice<'_>,
    ) -> Result<(), EngineError> {
        // Reject a stale search result before even creating the device store.
        let publication = self.current(settings, &Cancellation::default())?;
        let snapshot = publication.engine.snapshot()?;
        if let Choice::Existing(item, cite) = choice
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
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS reader_links(
                attachment TEXT NOT NULL, revision TEXT NOT NULL, item TEXT NOT NULL,
                PRIMARY KEY(attachment,revision))",
        )
        .map_err(unavailable)?;
        if lookup(&tx, doc)?.as_deref() != prior {
            return Err(changed());
        }
        let (item, snapshot) = match choice {
            Choice::Existing(item, _) => {
                // The writer lock now keeps the checked publication current.
                if publication.local.as_ref() == Some(&item.library)
                    && (local.id != item.library || LocalLibrary::saved_at(&root) != publication.saved)
                {
                    return Err(changed());
                }
                (item.clone(), snapshot)
            }
            Choice::Create(fields) => {
                let mut objects = store::read_objects(&tx, &local.id)?;
                let item = store::save_in(&tx, &local.id, &mut objects, None, fields.clone(), None, None)?;
                (item, Arc::new(merge::snapshot(&tx, objects)?))
            }
        };
        let mut source = doc.source.clone();
        let row = snapshot.get(&item).ok_or_else(changed)?;
        source.bind(row)?;
        tx.execute(
            "INSERT INTO reader_links VALUES (?,?,?)
             ON CONFLICT(attachment,revision) DO UPDATE SET item=excluded.item",
            params![
                source.identity.as_str(),
                doc.revision.as_str(),
                serde_json::to_string(&Saved {
                    write: crate::library::identity::random_id()?,
                    item,
                    work: crate::service::verification::ConfirmedWork::read(
                        row.object.as_record().ok_or_else(changed)?
                    ),
                })
                .map_err(unavailable)?
            ],
        )
        .map_err(unavailable)?;
        tx.commit().map_err(unavailable)?;
        doc.source = source;
        Ok(())
    }
}
