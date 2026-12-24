//! A backup is a portable ZIP, independent of settings and of what Zotero holds.
//! It holds every history and every row of a person's own work: `TABLES` says
//! which tables those are. The journal is authoritative. Plain files can be edited separately and
//! offered for review, never silently applied by restore.
use super::{
    identity::random_id,
    merge::{self, History},
    store::{Kept, LocalLibrary, TABLES, install_pdf, read_objects, read_pdf, unavailable},
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use ibis_core::contract::{
    EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, LibraryId, LibraryObject, Note, SnapshotObject,
};
use ibis_sources::pdf;
use rusqlite::{Connection, TransactionBehavior, params, types::ValueRef};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{Read, Seek, Write},
};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

type Result<T> = std::result::Result<T, EngineError>;
const MAX_HISTORY: u64 = 512 * 1024 * 1024;
const MAX_COPY: u64 = 16 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Backup {
    version: u8,
    library: LibraryId,
    histories: Vec<History>,
    /// The rows of every table that is a person's own work, by table name.
    rows: BTreeMap<String, Vec<Vec<Cell>>>,
    /// The references that came from a source, and whether it had lost them.
    borrowed: BTreeMap<String, bool>,
    links: Vec<Link>,
}

/// The entry of a source that a reference is recognized by when that source is
/// connected again.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    source: String,
    external: String,
    item: String,
    /// What the entry last said. Zotero supplies its own again.
    base: Option<String>,
}

fn read_links(db: &Connection) -> Result<Vec<Link>> {
    db.prepare(
        "SELECT source, external, item, iif(projection IS NULL, base, NULL) FROM source_links ORDER BY source, external",
    )
    .and_then(|mut rows| {
        rows.query_map([], |row| {
            Ok(Link {
                source: row.get(0)?,
                external: row.get(1)?,
                item: row.get(2)?,
                base: row.get(3)?,
            })
        })?
        .collect()
    })
    .map_err(unavailable)
}

fn read_borrowed(db: &Connection) -> Result<BTreeMap<String, bool>> {
    db.prepare("SELECT item, gone FROM source_items")
        .and_then(|mut rows| rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect())
        .map_err(unavailable)
}

/// No source is connected after a restore, so what came from one stays away
/// until it is connected again.
fn write_sources(db: &Connection, backup: &Backup) -> Result<()> {
    for link in &backup.links {
        let projection = match link.base {
            Some(_) => None,
            None => Some(
                db.query_row("SELECT data FROM objects WHERE id=?1", [&link.item], |row| {
                    row.get::<_, String>(0)
                })
                .map_err(|_| ErrorCode::BadInput)?,
            ),
        };
        let base = match &link.base {
            Some(base) => base.clone(),
            None => serde_json::to_string(&merge::Base::default()).map_err(unavailable)?,
        };
        db.execute(
            "INSERT INTO source_links(source, external, item, base, projection) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![link.source, link.external, link.item, base, projection],
        )
        .map_err(|_| ErrorCode::BadInput)?;
    }
    for (item, gone) in &backup.borrowed {
        // Zotero's own reference has nothing to show until Zotero is read.
        db.execute(
            "INSERT INTO source_items VALUES (?1, ?2 OR EXISTS(SELECT 1 FROM source_links WHERE item=?1 AND projection IS NOT NULL))",
            params![item, gone],
        )
        .map_err(|_| ErrorCode::BadInput)?;
    }
    Ok(())
}

/// One stored value, as SQLite holds it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Cell {
    Null,
    Number(i64),
    Text(String),
    Bytes(String),
}

impl Cell {
    fn read(value: ValueRef<'_>) -> Result<Self> {
        Ok(match value {
            ValueRef::Null => Self::Null,
            ValueRef::Integer(value) => Self::Number(value),
            ValueRef::Text(value) => Self::Text(String::from_utf8(value.to_vec()).map_err(unavailable)?),
            ValueRef::Blob(value) => Self::Bytes(BASE64.encode(value)),
            ValueRef::Real(_) => return Err(ErrorCode::BadInput.into()),
        })
    }

    fn stored(&self) -> Result<rusqlite::types::Value> {
        Ok(match self {
            Self::Null => rusqlite::types::Value::Null,
            Self::Number(value) => (*value).into(),
            Self::Text(value) => value.clone().into(),
            Self::Bytes(value) => BASE64.decode(value).map_err(|_| ErrorCode::BadInput)?.into(),
        })
    }
}

fn own_tables() -> impl Iterator<Item = &'static str> {
    TABLES
        .into_iter()
        .filter_map(|(name, kept, _)| (kept == Kept::Rows).then_some(name))
}

fn read_rows(db: &Connection, table: &str) -> Result<Vec<Vec<Cell>>> {
    let mut statement = db.prepare(&format!("SELECT * FROM {table}")).map_err(unavailable)?;
    let columns = statement.column_count();
    let mut rows = statement.query([]).map_err(unavailable)?;
    let mut read = Vec::new();
    while let Some(row) = rows.next().map_err(unavailable)? {
        read.push(
            (0..columns)
                .map(|column| Cell::read(row.get_ref(column).map_err(unavailable)?))
                .collect::<Result<_>>()?,
        );
    }
    Ok(read)
}

fn write_rows(db: &Connection, table: &str, rows: &[Vec<Cell>]) -> Result<()> {
    for row in rows {
        let values = row.iter().map(Cell::stored).collect::<Result<Vec<_>>>()?;
        let marks = vec!["?"; values.len()].join(",");
        db.execute(
            &format!("INSERT INTO {table} VALUES ({marks})"),
            rusqlite::params_from_iter(values),
        )
        .map_err(|_| ErrorCode::BadInput)?;
    }
    Ok(())
}

fn entry<R: Read + Seek>(zip: &mut ZipArchive<R>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let file = zip.by_name(name).map_err(|_| ErrorCode::BadInput)?;
    if file.size() > limit {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let mut data = Vec::new();
    file.take(limit + 1).read_to_end(&mut data).map_err(unavailable)?;
    if data.len() as u64 > limit {
        return Err(ErrorCode::ResourceLimit.into());
    }
    Ok(data)
}

fn put<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str, bytes: &[u8], limit: u64) -> Result<()> {
    if bytes.len() as u64 > limit {
        return Err(ErrorCode::ResourceLimit.into());
    }
    zip.start_file(name, SimpleFileOptions::default())
        .map_err(unavailable)?;
    zip.write_all(bytes).map_err(unavailable)
}

impl Backup {
    fn pdfs(&self) -> Result<BTreeMap<String, Fingerprint>> {
        let mut files = BTreeMap::new();
        for history in &self.histories {
            if history.item.library != self.library {
                return Err(ErrorCode::BadInput.into());
            }
            for hash in history.pdf_hashes()? {
                files.insert(format!("pdf/{}.pdf", hash.as_str()), hash);
            }
        }
        Ok(files)
    }
}

impl LocalLibrary {
    pub fn backup<W: Write + Seek>(&self, output: W) -> Result<W> {
        let backup = Backup {
            version: 3,
            library: self.id.clone(),
            histories: self.histories()?,
            rows: own_tables()
                .map(|table| Ok((table.to_owned(), read_rows(&self.db, table)?)))
                .collect::<Result<_>>()?,
            borrowed: read_borrowed(&self.db)?,
            links: read_links(&self.db)?,
        };
        let mut zip = ZipWriter::new(output);
        let history = serde_json::to_vec(&backup).map_err(unavailable)?;
        put(&mut zip, "history.json", &history, MAX_HISTORY)?;
        put(
            &mut zip,
            "history.sha256",
            Fingerprint::of_bytes(&history).as_str().as_bytes(),
            64,
        )?;
        for h in &backup.histories {
            let object = h.current()?;
            let name = &h.item.key;
            let json = serde_json::to_vec_pretty(&object).map_err(unavailable)?;
            put(&mut zip, &format!("items/{name}.json"), &json, MAX_COPY)?;
            if let LibraryObject::Note(note) = object {
                put(&mut zip, &format!("notes/{name}.md"), note.text.as_bytes(), MAX_COPY)?;
            }
        }
        for (name, hash) in backup.pdfs()? {
            put(&mut zip, &name, &read_pdf(&self.root, &hash)?, pdf::MAX_FILE_BYTES)?;
        }
        zip.finish().map_err(unavailable)
    }

    /// Install only in an empty local profile. No ZIP path is ever extracted.
    /// Uncommitted, hash-addressed bytes confer no right to open a PDF.
    pub fn restore<R: Read + Seek>(&mut self, input: R) -> Result<()> {
        let mut zip = ZipArchive::new(input).map_err(|_| ErrorCode::BadInput)?;
        let raw = entry(&mut zip, "history.json", MAX_HISTORY)?;
        if entry(&mut zip, "history.sha256", 64)? != Fingerprint::of_bytes(&raw).as_str().as_bytes() {
            return Err(ErrorCode::BadInput.into());
        }
        let backup: Backup = serde_json::from_slice(&raw).map_err(|_| ErrorCode::BadInput)?;
        if backup.version != 3
            || !backup
                .rows
                .keys()
                .map(String::as_str)
                .eq(BTreeSet::from_iter(own_tables()))
            || !merge::valid_id(backup.library.as_str())
            || !backup.histories.windows(2).all(|pair| pair[0].item < pair[1].item)
        {
            return Err(ErrorCode::BadInput.into());
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let installed = tx
            .execute(
                "UPDATE library SET id=?1,device=?2 WHERE id=?3 AND NOT EXISTS(SELECT 1 FROM objects)",
                [backup.library.as_str(), &random_id()?, self.id.as_str()],
            )
            .map_err(unavailable)?;
        if installed != 1 {
            return Err(ErrorCode::BadInput.into());
        }
        for h in &backup.histories {
            merge::persist(&tx, h)?;
        }
        for (table, rows) in &backup.rows {
            write_rows(&tx, table, rows)?;
        }
        write_sources(&tx, &backup)?;
        let view = merge::snapshot(&tx, read_objects(&tx, &backup.library)?)?;
        for (name, hash) in backup.pdfs()? {
            let data = entry(&mut zip, &name, pdf::MAX_FILE_BYTES)?;
            if Fingerprint::of_bytes(&data) != hash {
                return Err(ErrorCode::BadInput.into());
            }
            install_pdf(&self.root, &data)?;
        }
        tx.commit().map_err(unavailable)?;
        self.id = backup.library;
        self.publish(view)
    }

    pub fn add_note(&mut self, parent: &ItemRef, text: String) -> Result<ItemRef> {
        let id = ItemRef {
            library: self.id.clone(),
            key: random_id()?,
        };
        let object = LibraryObject::Note(Note {
            id: id.clone(),
            parent: Some(parent.clone()),
            text,
        });
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut objects = read_objects(&tx, &self.id)?;
        if !objects.iter().any(|o| o.id() == parent && o.as_record().is_some()) {
            return Err(ErrorCode::NotFound.into());
        }
        merge::save(&tx, &object)?;
        objects.push(object);
        let view = merge::snapshot(&tx, objects)?;
        tx.commit().map_err(unavailable)?;
        self.publish(view)?;
        Ok(id)
    }

    pub fn preview_copy(&self, item: &ItemRef, input: &[u8]) -> Result<CopyReview> {
        if input.len() as u64 > MAX_COPY {
            return Err(ErrorCode::ResourceLimit.into());
        }
        let before = self.engine().snapshot()?.get(item).ok_or(ErrorCode::NotFound)?.clone();
        let after = match &before.object {
            LibraryObject::Record(record) => {
                let LibraryObject::Record(mut edited) =
                    serde_json::from_slice(input).map_err(|_| ErrorCode::BadInput)?
                else {
                    return Err(ErrorCode::BadInput.into());
                };
                let mut checked = record.clone();
                checked.csl = std::mem::take(&mut edited.csl);
                edited.csl = record.csl.clone();
                if edited != *record
                    || ["id", "file", "citation-key"]
                        .iter()
                        .any(|k| checked.csl.contains_key(k))
                {
                    return Err(ErrorCode::BadInput.into());
                }
                LibraryObject::Record(checked)
            }
            LibraryObject::Note(note) => {
                let mut edited = note.clone();
                edited.text = std::str::from_utf8(input).map_err(|_| ErrorCode::BadInput)?.to_owned();
                LibraryObject::Note(edited)
            }
            _ => return Err(ErrorCode::BadInput.into()),
        };
        Ok(CopyReview { before, after })
    }

    pub fn accept_copy(&mut self, review: CopyReview) -> Result<()> {
        let item = review.before.object.id();
        if let LibraryObject::Record(record) = review.after {
            return self
                .edit(item, &review.before.fingerprints.full, record.csl, None)?
                .published;
        }
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let mut objects = read_objects(&tx, &self.id)?;
        let old = objects.iter_mut().find(|o| o.id() == item).ok_or(ErrorCode::NotFound)?;
        if old != &review.before.object {
            return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged));
        }
        *old = review.after;
        merge::save(&tx, old)?;
        let view = merge::snapshot(&tx, objects)?;
        tx.commit().map_err(unavailable)?;
        self.publish(view)
    }
}

pub struct CopyReview {
    before: SnapshotObject,
    after: LibraryObject,
}

impl CopyReview {
    pub fn changes(&self) -> (&LibraryObject, &LibraryObject) {
        (&self.before.object, &self.after)
    }
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
