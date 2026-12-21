//! Ibis annotations belong to one attachment and one immutable PDF revision.
//! A shared render cache entry alone never grants access to another item's notes.
use super::{PreviewDocument, PreviewRect, contract::PreviewSelectionPage};
use crate::library::store;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint};
use rusqlite::{TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Passage {
    pub pages: Vec<PreviewSelectionPage>,
    pub quote: String,
    pub note: String,
    pub printed: Option<String>,
    pub scanned: bool,
}

impl Passage {
    fn valid(&self, count: u32) -> bool {
        !(self.quote.trim().is_empty() && self.note.trim().is_empty())
            && !self.pages.is_empty()
            && self
                .pages
                .iter()
                .all(|p| (1..=count).contains(&p.page) && !p.rects.is_empty() && p.rects.iter().all(|r| r.valid()))
    }
}

// Bound storage read per active document, including the geometry sent to native views.
const MAX_BYTES: usize = 1024 * 1024;

pub(super) fn passages(
    settings: &Path,
    doc: &PreviewDocument,
    add: Option<&Passage>,
) -> Result<Vec<Passage>, EngineError> {
    let Some(mark) = add else {
        return read(settings, &doc.source.identity, &doc.revision, doc.pages);
    };
    let mut db = store::open(settings)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS passages(
        attachment TEXT NOT NULL, revision TEXT NOT NULL, id TEXT NOT NULL, data BLOB NOT NULL,
        PRIMARY KEY(attachment,revision,id))",
    )
    .map_err(store::unavailable)?;
    let tx = db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(store::unavailable)?;
    let attachment = doc.source.identity.as_str();
    let revision = doc.revision.as_str();
    if !mark.valid(doc.pages) {
        return Err(ErrorCode::BadInput.into());
    }
    let data = serde_json::to_vec(mark).map_err(store::unavailable)?;
    if data.len() > MAX_BYTES {
        return Err(ErrorCode::ResourceLimit.into());
    }
    let id = Fingerprint::of_bytes(&data);
    tx.execute(
        "INSERT OR IGNORE INTO passages VALUES (?1,?2,?3,?4)",
        params![attachment, revision, id.as_str(), data],
    )
    .map_err(store::unavailable)?;
    let marks = list(&tx, attachment, revision, doc.pages)?;
    tx.commit().map_err(store::unavailable)?;
    Ok(marks)
}

pub(crate) fn read(
    settings: &Path,
    attachment: &Fingerprint,
    revision: &Fingerprint,
    count: u32,
) -> Result<Vec<Passage>, EngineError> {
    use rusqlite::OpenFlags;
    let path = store::directory(settings)?.join("library.sqlite");
    if !path.try_exists().map_err(store::unavailable)? {
        return Ok(Vec::new());
    }
    let db =
        rusqlite::Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW)
            .map_err(store::unavailable)?;
    if !db.table_exists(None, "passages").map_err(store::unavailable)? {
        return Ok(Vec::new());
    }
    list(&db, attachment.as_str(), revision.as_str(), count)
}

fn list(db: &rusqlite::Connection, attachment: &str, revision: &str, count: u32) -> Result<Vec<Passage>, EngineError> {
    let mut marks = Vec::new();
    {
        let mut stmt = db
            .prepare("SELECT data FROM passages WHERE attachment=?1 AND revision=?2 ORDER BY id")
            .map_err(store::unavailable)?;
        let mut rows = stmt.query([attachment, revision]).map_err(store::unavailable)?;
        let mut remaining = MAX_BYTES;
        while let Some(row) = rows.next().map_err(store::unavailable)? {
            let data = row
                .get_ref(0)
                .map_err(store::unavailable)?
                .as_blob()
                .map_err(store::unavailable)?;
            remaining = remaining.checked_sub(data.len()).ok_or(ErrorCode::ResourceLimit)?;
            let mark: Passage = serde_json::from_slice(data).map_err(store::unavailable)?;
            if !mark.valid(count) {
                return Err(ErrorCode::BadInput.into());
            }
            marks.push(mark);
        }
    }
    marks.sort_by_key(|mark| {
        let first = &mark.pages[0];
        let PreviewRect { top, left, .. } = first.rects[0];
        (first.page, top, left)
    });
    Ok(marks)
}
