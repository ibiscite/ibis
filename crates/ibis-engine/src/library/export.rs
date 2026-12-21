//! A backup is a portable ZIP, independent of settings and source links.
//! The journal is authoritative. Plain files can be edited separately and
//! offered for review, never silently applied by restore.
use super::{
    identity::random_id,
    merge::{self, History},
    store::{LocalLibrary, install_pdf, read_objects, read_pdf, unavailable},
};
use ibis_core::contract::{
    EngineError, ErrorCode, ErrorReason, Fingerprint, ItemRef, LibraryId, LibraryObject, Note, SnapshotObject,
};
use ibis_sources::pdf;
use rusqlite::TransactionBehavior;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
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
            version: 1,
            library: self.id.clone(),
            histories: self.histories()?,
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
        if backup.version != 1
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
