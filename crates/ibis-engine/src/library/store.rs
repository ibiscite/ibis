//! The SQLite commit is the local save. N1 is a transient view of it. Each
//! owner publishes in order to its own engine and reloads on open or refresh.
//! No writer uses a previously published snapshot as the basis for a write.
use super::identity::{random_id, saved_record};
use super::merge;
use crate::{Engine, error};
use ibis_core::contract::{
    Attachment, Availability, Csl, EngineError, ErrorCode, Fingerprint, ItemRef, LibraryId, LibraryObject, Snapshot,
};
use ibis_os::{
    atomic_file::{AtomicFile, create_private},
    paths,
};
use ibis_sources::pdf;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, EngineError>;

pub struct LocalLibrary {
    pub(crate) db: Connection,
    pub(crate) id: LibraryId,
    pub(crate) root: PathBuf,
    engine: Engine,
}

/// Even if publication fails the item is durable. Refresh the view, never
/// replay the addition in response to a missed notification.
#[must_use]
pub struct Saved {
    pub item: ItemRef,
    pub published: Result<()>,
}

pub(crate) fn unavailable(_: impl std::fmt::Debug) -> EngineError {
    error(ErrorCode::SourceUnavailable)
}

/// The end of every change to the library. The journal goes last, which is when
/// the change is made; only then is its folder flushed. When just that fails, on
/// a full disk or a drive that went away, the change is there, so it is not
/// called a failure: the person would make it twice.
pub(crate) fn commit(tx: rusqlite::Transaction<'_>) -> Result<()> {
    match tx.commit() {
        Err(rusqlite::Error::SqliteFailure(why, _)) if why.extended_code == rusqlite::ffi::SQLITE_IOERR_DIR_FSYNC => {
            Ok(())
        }
        done => done.map_err(unavailable),
    }
}

/// What a backup does with a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kept {
    /// Rebuilt from the histories, which the backup holds whole.
    History,
    /// A person's own work: every row goes in the backup and comes back.
    Rows,
    /// Where references came from. The backup keeps it without Zotero's data.
    Sources,
    /// Belongs to this computer, to a connection or to one undo.
    Here,
}

/// What `create` adds beside the tables.
const TRIGGERS: [&str; 2] = ["highlights_go", "anchors_go"];

/// Every table in the library. Nothing else creates one, so a new table has to
/// say here whether a backup keeps it.
pub(super) const TABLES: [(&str, Kept, &str); 15] = [
    (
        "preferred_pdfs",
        Kept::Rows,
        "parent TEXT PRIMARY KEY, attachment TEXT NOT NULL",
    ),
    (
        "library",
        Kept::History,
        "singleton INTEGER PRIMARY KEY CHECK(singleton=1), id TEXT NOT NULL, device TEXT NOT NULL",
    ),
    (
        "objects",
        Kept::History,
        "id TEXT PRIMARY KEY NOT NULL, data TEXT NOT NULL, history BLOB NOT NULL, unusual INTEGER NOT NULL",
    ),
    (
        "saved_searches",
        Kept::Rows,
        "id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL, version INTEGER NOT NULL, query TEXT NOT NULL",
    ),
    // What a person marked, on the reference it was made on. Null before the
    // PDF has one. `slot` is where the PDF was, so a changed one is noticed.
    (
        "highlights",
        Kept::Rows,
        "id TEXT PRIMARY KEY NOT NULL, library TEXT, item TEXT, slot TEXT NOT NULL, data BLOB NOT NULL",
    ),
    // Where a highlight is in one exact PDF, by its contents.
    (
        "anchors",
        Kept::Rows,
        "highlight TEXT NOT NULL, revision TEXT NOT NULL, data BLOB NOT NULL, PRIMARY KEY(highlight, revision)",
    ),
    (
        "library_undo",
        Kept::Here,
        "singleton INTEGER PRIMARY KEY CHECK(singleton=1), data TEXT NOT NULL",
    ),
    (
        "source_links",
        Kept::Sources,
        "source TEXT NOT NULL, external TEXT NOT NULL, item TEXT NOT NULL REFERENCES objects(id),
         base TEXT NOT NULL, projection TEXT, PRIMARY KEY(source, external), UNIQUE(source, item)",
    ),
    // The references that came from a source, and whether it still has them.
    // One a person made or claimed has no row, so no source can take it away.
    (
        "source_items",
        Kept::Sources,
        "item TEXT PRIMARY KEY NOT NULL REFERENCES objects(id) ON DELETE CASCADE, gone INTEGER NOT NULL",
    ),
    // The entry of a file that a person's own reference was added from, with what
    // it said and the key Ibis gave it. The file may be chosen as the library later.
    (
        "imported",
        Kept::Here,
        "source TEXT NOT NULL, external TEXT NOT NULL, item TEXT NOT NULL REFERENCES objects(id) ON DELETE CASCADE,
         base TEXT NOT NULL, named TEXT NOT NULL, PRIMARY KEY(source, external)",
    ),
    // The one source whose references show beside the person's own.
    (
        "connected",
        Kept::Here,
        "singleton INTEGER PRIMARY KEY CHECK(singleton=1), source TEXT NOT NULL",
    ),
    (
        "zotero_collections",
        Kept::Here,
        "target TEXT NOT NULL, name_hash TEXT NOT NULL, receipt TEXT NOT NULL, pending INTEGER NOT NULL,
         PRIMARY KEY(target,name_hash)",
    ),
    (
        "reader_links",
        Kept::Here,
        "attachment TEXT NOT NULL, revision TEXT NOT NULL, item TEXT NOT NULL,
         PRIMARY KEY(attachment,revision)",
    ),
    (
        "sync_state",
        Kept::Here,
        "singleton INTEGER PRIMARY KEY CHECK(singleton=1), folder TEXT NOT NULL, state BLOB NOT NULL",
    ),
    (
        "sync_out",
        Kept::Here,
        "counter INTEGER PRIMARY KEY, line BLOB NOT NULL",
    ),
];

impl LocalLibrary {
    /// Device-local app data, independent of cache, sync and source choices.
    pub fn open() -> Result<Self> {
        Self::open_in(&Self::data_root()?)
    }

    pub(crate) fn data_root() -> Result<PathBuf> {
        paths::data_dir().ok_or_else(|| ErrorCode::SourceUnavailable.into())
    }

    /// Welcome only needs to know whether this profile already holds a record.
    /// Reading settings must not create a store or take the writer lock.
    pub(crate) fn has_records(base: &Path) -> Result<bool> {
        let Some(db) = Self::existing(base)? else {
            return Ok(false);
        };
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM objects WHERE json_extract(data, '$.kind')='record')",
            [],
            |row| row.get(0),
        )
        .map_err(unavailable)
    }

    pub fn last_save() -> Option<std::time::SystemTime> {
        Self::saved_at(&Self::data_root().ok()?)
    }

    /// When any process last saved here. SQLite writes the file itself on every
    /// commit, and asking needs no lock.
    pub(crate) fn saved_at(base: &Path) -> Option<std::time::SystemTime> {
        let file = base.join(paths::PROFILE).join("library.sqlite");
        fs::metadata(file).ok()?.modified().ok()
    }

    pub(crate) fn existing(base: &Path) -> Result<Option<Connection>> {
        // SQLite refuses a path through a link, and a home folder can be one.
        let root = match base.join(paths::PROFILE).canonicalize() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            root => root.map_err(unavailable)?,
        };
        let path = root.join("library.sqlite");
        match private_database(&path, &root) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result.map_err(unavailable)?,
        }
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW)
            .map_err(unavailable)?;
        db.execute_batch("PRAGMA trusted_schema=OFF;").map_err(unavailable)?;
        Ok(Some(db))
    }

    /// Its id, without making one.
    pub(crate) fn own_id(base: &Path) -> Result<Option<LibraryId>> {
        let Some(db) = Self::existing(base)? else {
            return Ok(None);
        };
        let id = db.query_row("SELECT id FROM library", [], |r| r.get::<_, String>(0));
        let id = id.optional().map_err(unavailable)?;
        id.map(|id| LibraryId::new(&id).map_err(unavailable)).transpose()
    }

    pub(crate) fn open_in(base: &Path) -> Result<Self> {
        let mut library = Self::connect(base)?;
        library.refresh()?;
        Ok(library)
    }

    pub(crate) fn connect(base: &Path) -> Result<Self> {
        if !base.is_absolute() {
            return Err(ErrorCode::BadInput.into());
        }
        let root = base.join(paths::PROFILE);
        paths::private_folder(&root).map_err(unavailable)?;
        let root = root.canonicalize().map_err(unavailable)?;
        let path = root.join("library.sqlite");
        // SQLite inherits the database's mode for its journal. Don't open
        // and close an existing database outside SQLite: that would release
        // another connection's POSIX locks in this process.
        if let Err(e) = create_private(&path)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(unavailable(e));
        }
        private_database(&path, &root).map_err(unavailable)?;
        let mut db = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(unavailable)?;
        // A large save must not keep readers out before it commits, as SQLite
        // would once its cache is full.
        db.execute_batch("PRAGMA synchronous=EXTRA; PRAGMA cache_spill=OFF; PRAGMA trusted_schema=OFF;")
            .map_err(unavailable)?;
        let id = match standing(&db)? {
            Some(id) => id,
            None => create(&mut db)?,
        };
        let id = LibraryId::new(&id).map_err(unavailable)?;
        Ok(Self {
            db,
            id,
            root,
            engine: Engine::new()?,
        })
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn refresh(&mut self) -> Result<()> {
        self.publish(merge::committed(&self.db, &self.id)?)
    }

    pub(crate) fn publish(&self, snapshot: Snapshot) -> Result<()> {
        self.publish_replacing(snapshot, None, crate::sync::folder::health(&self.db)?)
    }

    pub(crate) fn publish_replacing(
        &self,
        snapshot: Snapshot,
        prior: Option<LibraryId>,
        sync: Option<ibis_core::contract::events::SyncHealth>,
    ) -> Result<()> {
        self.engine.publish_committed(&self.id, &snapshot, prior, sync)
    }

    /// Manual entry or a reviewed copy. A provider's identity is never an
    /// input. A key is a suggestion only when the caller explicitly supplies it.
    pub fn add(&mut self, fields: Csl, key: Option<&str>, pdf: Option<&[u8]>) -> Result<Saved> {
        let hash = pdf.map(|bytes| install_pdf(&self.root, bytes)).transpose()?;
        self.save(None, fields, key, hash)
    }

    /// The full fingerprint protects against stale edits by a second writer.
    /// Omitting the key retains the previously assigned one.
    pub fn edit(&mut self, item: &ItemRef, expected: &Fingerprint, fields: Csl, key: Option<&str>) -> Result<Saved> {
        self.save(Some((item, expected)), fields, key, None)
    }

    fn save(
        &mut self,
        edit: Option<(&ItemRef, &Fingerprint)>,
        fields: Csl,
        key: Option<&str>,
        pdf: Option<Fingerprint>,
    ) -> Result<Saved> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut objects = read_objects(&tx, &self.id)?;
        let item = save_in(&tx, &self.id, &mut objects, edit, fields, key, pdf)?;
        let snapshot = merge::snapshot(&tx, objects)?;
        commit(tx)?;
        Ok(Saved {
            item,
            published: self.publish(snapshot),
        })
    }

    pub(crate) fn preferred_pdf(db: &Connection, item: &ItemRef) -> Result<Option<String>> {
        db.query_row(
            "SELECT attachment FROM preferred_pdfs WHERE parent=?",
            [&item.key],
            |row| row.get(0),
        )
        .optional()
        .map_err(unavailable)
    }

    /// Home opens the first readable PDF. Reader and Peek must also match
    /// the specific attachment they listed, even if the source changed since.
    /// The PDF the Reader opens for a reference: the preferred one, or the first.
    pub fn saved_pdf(
        settings: &Path,
        item: &ItemRef,
        listed: Option<&ibis_sources::reading::SourceAttachment>,
        cancel: &crate::Cancellation,
    ) -> Result<Option<(PathBuf, Fingerprint)>> {
        let root = crate::settings::library_root(settings)?;
        if Self::saved_at(&root).is_none() {
            return Ok(None);
        }
        let local = Self::connect(&root)?;
        if item.library != local.id {
            return Ok(None);
        }
        let snapshot = merge::committed(&local.db, &local.id)?;
        if snapshot.get(item).and_then(|row| row.object.as_record()).is_none() {
            return Ok(None);
        }
        let preferred = Self::preferred_pdf(&local.db, item)?;
        let mut files = snapshot
            .objects()
            .iter()
            .filter(|o| matches!(&o.object,LibraryObject::Attachment(a) if a.parent.as_ref()==Some(item)))
            .collect::<Vec<_>>();
        files.sort_by_key(|o| Some(&o.object.id().key) != preferred.as_ref());
        for object in files {
            cancel.check()?;
            if let LibraryObject::Attachment(file) = &object.object
                && file.parent.as_ref() == Some(item)
                && file.media_type == "application/pdf"
                && listed.is_none_or(|a| a.key == file.id.key && a.revision == object.fingerprints.full)
                && let Some(hash) = &file.content_hash
                && read_pdf(&local.root, hash).is_ok()
            {
                return Ok(Some((pdf_path(&local.root, hash)?, hash.clone())));
            }
        }
        Ok(None)
    }

    /// Resolve only a committed attachment in this library. A hash alone
    /// does not grant access to bytes.
    pub fn pdf(&self, attachment: &ItemRef) -> Result<Vec<u8>> {
        // A second writer can detach the file before our next resnapshot.
        if attachment.library != self.id {
            return Err(ErrorCode::NotFound.into());
        }
        let data: String = self
            .db
            .query_row("SELECT data FROM objects WHERE id=?", [&attachment.key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(unavailable)?
            .ok_or(ErrorCode::NotFound)?;
        let LibraryObject::Attachment(file) = serde_json::from_str(&data).map_err(unavailable)? else {
            return Err(ErrorCode::NotFound.into());
        };
        if file.id != *attachment {
            return Err(ErrorCode::NotFound.into());
        }
        read_pdf(&self.root, file.content_hash.as_ref().ok_or(ErrorCode::NotFound)?)
    }
}

/// The only Ibis-owned fields for a linked manager item.
pub(crate) fn link_data(object: &LibraryObject) -> Result<LibraryObject> {
    let record = object.as_record().ok_or(ErrorCode::Internal)?;
    Ok(LibraryObject::Record(ibis_core::contract::Record {
        id: record.id.clone(),
        citation_keys: record.citation_keys.clone(),
        aliases: Vec::new(),
        warnings: Vec::new(),
        identifiers: Vec::new(),
        added_at: None,
        csl: Csl::new(),
    }))
}

pub(crate) fn read_objects(db: &Connection, library: &LibraryId) -> Result<Vec<LibraryObject>> {
    let mut stmt = db
        .prepare(
            "SELECT id, CASE WHEN projection IS NULL THEN data ELSE
            json_set(projection, '$.data.citation_keys', json_extract(data, '$.data.citation_keys')) END FROM objects
        LEFT JOIN source_links ON item=id AND projection IS NOT NULL",
        )
        .map_err(unavailable)?;
    let mut rows = stmt.query([]).map_err(unavailable)?;
    let mut objects = Vec::new();
    while let Some(row) = rows.next().map_err(unavailable)? {
        let object: LibraryObject =
            serde_json::from_str(row.get_ref(1).map_err(unavailable)?.as_str().map_err(unavailable)?)
                .map_err(unavailable)?;
        if &object.id().library != library || object.id().key != row.get::<_, String>(0).map_err(unavailable)? {
            return Err(ErrorCode::SourceUnavailable.into());
        }
        objects.push(object);
    }
    Ok(objects)
}

/// The Library's id once all its tables stand. Reading them never waits for
/// a save in another window.
fn standing(db: &Connection) -> Result<Option<String>> {
    let mut names = db.prepare("SELECT name FROM sqlite_schema").map_err(unavailable)?;
    let names = names
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(unavailable)?;
    let names: std::collections::BTreeSet<String> = names.collect::<rusqlite::Result<_>>().map_err(unavailable)?;
    let mut wanted = TABLES.iter().map(|(name, ..)| *name).chain(TRIGGERS);
    if !wanted.all(|name| names.contains(name)) {
        return Ok(None);
    }
    db.query_row("SELECT id FROM library", [], |row| row.get(0))
        .optional()
        .map_err(unavailable)
}

fn create(db: &mut Connection) -> Result<String> {
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(unavailable)?;
    for (name, _, columns) in TABLES {
        tx.execute_batch(&format!("CREATE TABLE IF NOT EXISTS {name} ({columns})"))
            .map_err(unavailable)?;
    }
    // A highlight can also belong to a reference that only a source has,
    // so its row can't point at `objects` and cascade, and a restore
    // writes the tables in any order.
    tx.execute_batch(
        "CREATE TRIGGER IF NOT EXISTS highlights_go AFTER DELETE ON objects
         BEGIN DELETE FROM highlights WHERE item=old.id; END;
         CREATE TRIGGER IF NOT EXISTS anchors_go AFTER DELETE ON highlights
         BEGIN DELETE FROM anchors WHERE highlight=old.id; END",
    )
    .map_err(unavailable)?;
    let id = match tx
        .query_row("SELECT id FROM library", [], |r| r.get::<_, String>(0))
        .optional()
        .map_err(unavailable)?
    {
        Some(id) => id,
        None => {
            let id = random_id()?;
            tx.execute("INSERT INTO library VALUES (1, ?, ?)", [&id, &random_id()?])
                .map_err(unavailable)?;
            id
        }
    };
    commit(tx)?;
    Ok(id)
}

fn private_database(path: &Path, _root: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.mode() & 0o077 != 0 || meta.nlink() != 1 || meta.uid() != fs::metadata(_root)?.uid() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(())
}

pub(crate) fn pdf_path(root: &Path, hash: &Fingerprint) -> Result<PathBuf> {
    let dir = root.join("pdf");
    paths::private_folder(&dir).map_err(unavailable)?;
    Ok(dir.join(format!("{}.pdf", hash.as_str())))
}

/// Writes the bytes before the row that gives a right to open them. A save
/// that fails afterwards leaves only a private file the next attempt reuses.
pub(crate) fn install_pdf(root: &Path, bytes: &[u8]) -> Result<Fingerprint> {
    if bytes.len() as u64 > pdf::MAX_FILE_BYTES || !pdf::has_mark(bytes) {
        return Err(ErrorCode::BadInput.into());
    }
    let hash = Fingerprint::of_bytes(bytes);
    let path = pdf_path(root, &hash)?;
    match AtomicFile::new(&path, bytes).and_then(AtomicFile::create) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            read_pdf(root, &hash)?;
        }
        Err(e) => return Err(unavailable(e)),
    }
    Ok(hash)
}

pub(crate) fn read_pdf(root: &Path, hash: &Fingerprint) -> Result<Vec<u8>> {
    let file = paths::open_private_file(&pdf_path(root, hash)?).map_err(unavailable)?;
    let mut bytes = Vec::new();
    file.take(pdf::MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unavailable)?;
    if bytes.len() as u64 > pdf::MAX_FILE_BYTES || &Fingerprint::of_bytes(&bytes) != hash {
        return Err(ErrorCode::SourceUnavailable.into());
    }
    Ok(bytes)
}

pub(crate) fn save_in(
    tx: &Connection,
    library: &LibraryId,
    objects: &mut Vec<LibraryObject>,
    edit: Option<(&ItemRef, &Fingerprint)>,
    fields: Csl,
    key: Option<&str>,
    pdf: Option<Fingerprint>,
) -> Result<ItemRef> {
    // Edits may rename the Ibis key, never copy provider metadata into
    // the saved record. Keep aliases with the device-local projection.
    let projected = if let Some((item, _)) = edit {
        tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM source_links WHERE item=? AND projection IS NOT NULL)",
            [&item.key],
            |row| row.get::<_, bool>(0),
        )
        .map_err(unavailable)?
    } else {
        false
    };
    let record = saved_record(library, objects, edit, fields, key, projected)?;
    let item = record.id.clone();
    let start = objects.len();
    objects.push(LibraryObject::Record(record));
    if let Some(hash) = pdf {
        objects.push(LibraryObject::Attachment(Attachment {
            id: ItemRef {
                library: library.clone(),
                key: random_id()?,
            },
            parent: Some(item.clone()),
            title: String::new(),
            media_type: "application/pdf".into(),
            availability: Availability::OnDisk,
            content_hash: Some(hash),
        }));
    }
    for object in &objects[start..] {
        if projected {
            save_projection(tx, object)?;
        } else {
            merge::save(tx, object)?;
        }
    }
    Ok(item)
}

/// A key edit and its undo both keep provider fields out of local history.
pub(crate) fn save_projection(tx: &Connection, object: &LibraryObject) -> Result<()> {
    let projected = tx
        .execute(
            "UPDATE source_links SET projection=?2 WHERE item=?1 AND projection IS NOT NULL",
            params![object.id().key, serde_json::to_string(object).map_err(unavailable)?],
        )
        .map_err(unavailable)?;
    if projected == 0 {
        return Err(ErrorCode::BadInput.into());
    }
    merge::save(tx, &link_data(object)?)
}
#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
