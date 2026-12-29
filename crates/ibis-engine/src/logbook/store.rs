//! Read the directory under the logbook turn. A broken record still
//! holds every document named on its first line.
use super::*;
use crate::write;
use std::fs;
use std::io;

#[derive(Default)]
pub(super) struct Inventory {
    pub open: Vec<(Fingerprint, Box<Record>)>,
    pub blocked: Vec<Blocked>,
}

pub(super) struct Blocked {
    pub id: Fingerprint,
    pub path: PathBuf,
    pub documents: Vec<Document>,
}

impl Blocked {
    pub fn place(&self) -> PathBuf {
        self.documents
            .iter()
            .find_map(Document::file)
            .map_or_else(|| self.path.clone(), Path::to_owned)
    }
}

impl Inventory {
    pub fn waiting(&self) -> Vec<(Fingerprint, PathBuf)> {
        let stuck = self.open.iter().filter_map(|(id, record)| {
            let steps = &record.change.steps;
            let list = steps
                .iter()
                .find(|step| matches!(step.document, Document::Bib { .. }))?;
            (record.under_way() && record.warned && steps.len() > 1)
                .then_some((id.clone(), list.document.file()?.into()))
        });
        stuck
            .chain(self.blocked.iter().map(|held| {
                let path = held.place();
                (held.id.clone(), path)
            }))
            .collect()
    }

    pub fn check(&self, steps: &[Step]) -> Result<(), WriteError> {
        for held in &self.blocked {
            if held.documents.is_empty() || held.documents.iter().any(|doc| overlaps(doc, steps)) {
                return Err(WriteError::naming(
                    WriteProblem::Busy,
                    std::iter::once(write::place(&held.place()).as_str()),
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn overlaps(document: &Document, steps: &[Step]) -> bool {
    steps.iter().any(|step| {
        *document == step.document || document.file().is_some_and(|path| step.document.file() == Some(path))
    })
}

impl Logbook {
    pub(super) fn place(&self, id: &Fingerprint) -> PathBuf {
        let open = self.dir.join(format!("{OPEN}{}", id.as_str()));
        if open.exists() {
            open
        } else {
            self.dir.join(id.as_str())
        }
    }

    /// Whether a change is under way, or was when Ibis stopped.
    pub fn is_open(&self) -> bool {
        self.places().iter().any(|(_, _, open)| *open)
    }

    pub fn record(&self, id: &Fingerprint) -> Option<Record> {
        let path = self.place(id);
        let open = path.file_name()?.to_str()?.starts_with(OPEN);
        match read(&std::fs::read(path).ok()?, open) {
            Read::Known(record) => Some(*record),
            Read::Newer | Read::Damaged => None,
        }
    }

    pub(super) fn places(&self) -> Vec<(Fingerprint, PathBuf, bool)> {
        let mut places = self.entries().unwrap_or_default();
        places.retain(|(_, path, _)| path.extension().is_none());
        places
    }

    fn entries(&self) -> io::Result<Vec<(Fingerprint, PathBuf, bool)>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
                return Ok(Vec::new());
            }
            Err(error) => return Err(error),
        };
        let mut places = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // Reporting a damaged record moves it aside. Only a person's
            // decision to leave the files as they stand releases the hold.
            let invalid = name.strip_suffix(".invalid");
            let name = invalid.unwrap_or(name);
            let open = name.strip_prefix(OPEN);
            let Ok(id) = serde_json::from_value(open.unwrap_or(name).into()) else {
                continue;
            };
            places.push((id, entry.path(), open.is_some()));
        }
        Ok(places)
    }

    pub(super) fn scan(&self) -> Result<Inventory, WriteError> {
        let mut inventory = Inventory::default();
        for (id, path, open) in self.entries().map_err(|_| WriteProblem::Busy)? {
            let bytes = if path.symlink_metadata().is_ok_and(|metadata| metadata.is_file()) {
                fs::read(&path).ok()
            } else {
                None
            };
            if let Some(bytes) = &bytes {
                match read(bytes, open) {
                    Read::Newer => return Err(WriteProblem::NewerIbis.into()),
                    Read::Known(record) if path.extension().is_none() => {
                        if open {
                            inventory.open.push((id, record));
                        }
                        continue;
                    }
                    _ => {}
                }
            }
            let documents = bytes
                .as_deref()
                .and_then(|data| data.split(|b| *b == b'\n').next())
                .and_then(|head| serde_json::from_slice::<Record>(head).ok())
                .into_iter()
                .flat_map(|record| record.change.steps.into_iter().map(|step| step.document))
                .collect();
            inventory.blocked.push(Blocked { id, path, documents });
        }
        Ok(inventory)
    }
}
