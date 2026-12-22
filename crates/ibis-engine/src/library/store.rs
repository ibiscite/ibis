//! Committed Ibis records. A writer compares the revisions shown to the
//! person inside the same SQLite transaction that installs the whole edit.
use ibis_core::contract::{
    EngineError, ErrorCode, ItemRef, LibraryId, LibraryKind, LibraryObject, Record, Snapshot, hex,
};
use ibis_os::paths;
use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, EngineError>;
pub(crate) fn unavailable(_: impl std::fmt::Debug) -> EngineError {
    ErrorCode::SourceUnavailable.into()
}

fn random_id() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(unavailable)?;
    Ok(hex(&bytes))
}

pub(crate) fn directory(settings: &Path) -> Result<PathBuf> {
    // A caller-supplied profile (including tests) is self-contained.
    if paths::settings_file().as_deref() != Some(settings)
        || std::env::var_os("IBIS_CONFIG_DIR").is_some()
        || cfg!(target_os = "macos")
    {
        return Ok(settings.with_file_name("library"));
    }
    let root = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
    };
    Ok(root
        .filter(|p| p.is_absolute())
        .ok_or(ErrorCode::SourceUnavailable)?
        .join(paths::PROFILE))
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Item {
    pub record: Record,
    pub collection: String,
    pub origin: Option<ItemRef>,
    pub trash: bool,
    pub redirect: Option<String>,
    pub revision: u64,
}

pub(crate) struct Library {
    pub id: LibraryId,
    pub items: BTreeMap<String, Item>,
}

impl Library {
    pub fn new_id(&self) -> Result<ItemRef> {
        Ok(ItemRef {
            library: self.id.clone(),
            key: random_id()?,
        })
    }

    pub fn resolve(&self, id: &ItemRef) -> Option<&Record> {
        if self.id != id.library {
            return None;
        }
        let mut key = &id.key;
        for _ in 0..self.items.len() {
            let item = self.items.get(key)?;
            match &item.redirect {
                Some(next) => key = next,
                None => return (!item.trash).then_some(&item.record),
            }
        }
        None
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        Snapshot::new(
            self.items
                .values()
                .filter(|i| !i.trash && i.redirect.is_none())
                .map(|i| LibraryObject::Record(i.record.clone()))
                .collect(),
        )
        .map_err(unavailable)
    }

    pub fn publish(&self, engine: &crate::Engine) -> Result<()> {
        engine.publish_library(&ibis_sources::LoadedLibrary::new(
            self.id.clone(),
            LibraryKind::Snapshot,
            ibis_sources::SourceCapability::SNAPSHOT,
            self.snapshot()?,
        ))
    }
}

pub(crate) fn open(settings: &Path) -> Result<Connection> {
    let dir = directory(settings)?;
    paths::private_folder(&dir).map_err(unavailable)?;
    let db = Connection::open_with_flags(
        dir.join("library.sqlite"),
        OpenFlags::default() | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(unavailable)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS library(singleton INTEGER PRIMARY KEY CHECK(singleton=1), id TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS items(id TEXT PRIMARY KEY, data TEXT NOT NULL);
        CREATE TABLE IF NOT EXISTS searches(name TEXT PRIMARY KEY, data TEXT NOT NULL);",
    )
    .map_err(unavailable)?;
    db.execute("INSERT OR IGNORE INTO library VALUES(1,?1)", [random_id()?])
        .map_err(unavailable)?;
    Ok(db)
}

pub(crate) fn read(db: &Connection) -> Result<Library> {
    let id: String = db
        .query_row("SELECT id FROM library", [], |r| r.get(0))
        .map_err(unavailable)?;
    let id = LibraryId::new(&id).map_err(unavailable)?;
    let mut items = BTreeMap::new();
    let mut stmt = db.prepare("SELECT id,data FROM items").map_err(unavailable)?;
    let mut rows = stmt.query([]).map_err(unavailable)?;
    while let Some(row) = rows.next().map_err(unavailable)? {
        let key: String = row.get(0).map_err(unavailable)?;
        let data: String = row.get(1).map_err(unavailable)?;
        let item: Item = serde_json::from_str(&data).map_err(unavailable)?;
        if item.record.id.key != key || item.record.id.library != id {
            return Err(ErrorCode::BadInput.into());
        }
        items.insert(key, item);
    }
    Ok(Library { id, items })
}

/// A document that travels alone still has its embedded CSL. Never create
/// a database just to refresh such a document.
pub(crate) fn existing(settings: &Path) -> Result<Option<Library>> {
    let path = directory(settings)?.join("library.sqlite");
    if !path.try_exists().map_err(unavailable)? {
        return Ok(None);
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW)
        .map_err(unavailable)?;
    read(&db).map(Some)
}

pub(crate) fn load(settings: &Path) -> Result<Library> {
    match existing(settings)? {
        Some(library) => Ok(library),
        None => read(&open(settings)?),
    }
}

/// Compare every touched row, including aliases held in trash. A stale
/// preview or Undo never partially applies, even across private engines.
pub(crate) fn commit(db: &mut Connection, changes: &mut [Item]) -> Result<()> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(unavailable)?;
    let mut current = read(&tx)?;
    for item in changes {
        let key = &item.record.id.key;
        if item.record.id.library != current.id || current.items.get(key).map_or(0, |i| i.revision) != item.revision {
            return Err(ErrorCode::BadInput.into());
        }
        item.revision += 1;
        current.items.insert(key.clone(), item.clone());
        tx.execute(
            "INSERT OR REPLACE INTO items VALUES(?1,?2)",
            params![key, serde_json::to_string(item).map_err(unavailable)?],
        )
        .map_err(unavailable)?;
    }
    let mut claims = std::collections::HashMap::new();
    for i in current.items.values().filter(|i| i.redirect.is_none()) {
        for key in i.record.citation_keys.iter().map(|k| &k.value).chain(&i.record.aliases) {
            if claims
                .insert(key.to_lowercase(), &i.record.id)
                .is_some_and(|id| id != &i.record.id)
            {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ibis_core::contract::ErrorReason::AmbiguousKey,
                ));
            }
        }
    }
    current.snapshot()?;
    tx.commit().map_err(unavailable)
}
