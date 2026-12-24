//! Append a citation's entries as one guarded write, with one exact undo.
use super::{Proposals, Target, WriteError, WriteProblem, bib};
use crate::chosen::Chosen;
use crate::{Cancellation, Doubt, KeyCheck, ProjectRead, settings};
use ibis_core::contract::{Fingerprint, Language, Record, picker::ProjectAppendUndo};
use ibis_sources::bibtex_edit::BibFile;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) struct Appended {
    pub keys: Vec<String>,
    pub undo: Fingerprint,
}

pub(crate) fn saved_target(store: &Proposals, name: &str) -> Result<Target, WriteError> {
    let loaded = settings::load(&store.dir().with_file_name("settings.json"));
    let settings = loaded.cites().map_err(|_| WriteProblem::NotOpen)?;
    let writing = settings::writings::find(settings, name).map_err(|_| WriteProblem::NotOpen)?;
    let path = writing.bibliography.as_deref().ok_or(WriteProblem::NoTarget)?;
    bib::target(Chosen::saved(path))
}

pub(crate) fn undo_notice(project: String, token: Fingerprint, language: Language) -> ProjectAppendUndo {
    let title =
        crate::catalogue::text_in(language, "picker-project-undo", None, &[("project", &project)]).unwrap_or_default();
    ProjectAppendUndo { project, token, title }
}

pub(crate) fn append(
    store: &Proposals,
    path: &Path,
    records: &[&Record],
    cancel: &Cancellation,
) -> Result<Option<Appended>, WriteError> {
    let _lock = store.lock()?;
    let target = bib::target(Chosen::saved(path))?;
    let before = bib::read(path)?;
    let file = BibFile::read(&before).map_err(bib::problem)?;
    let read = ProjectRead::read(path, None);
    if read.fingerprint() != Some(&Fingerprint::of_bytes(before.as_bytes())) || !read.current_complete() {
        return Err(WriteProblem::Changed.into());
    }
    let mut entries = Vec::new();
    let mut keys = Vec::new();
    let mut taken: BTreeMap<String, &Record> = BTreeMap::new();
    for record in records {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        let key = record.citation_key().ok().flatten().ok_or(WriteProblem::Invalid)?;
        match read.check(key, Some(record)) {
            KeyCheck::In { .. } => continue,
            KeyCheck::MayNameAnother {
                doubt: Doubt::Fields, ..
            } if !read.conflicts(key, record) => continue,
            KeyCheck::Missing if !file.key_taken(key) => {}
            _ => return Err(WriteProblem::KeyTaken.into()),
        }
        if let Some(previous) = taken.insert(key.to_lowercase(), record) {
            if previous.id != record.id && !previous.same_work_as(record, key) {
                return Err(WriteProblem::KeyTaken.into());
            }
            continue;
        }
        entries.push(bib::entry(&file, key, &record.csl.to_map())?);
        keys.push(key.to_owned());
    }
    if entries.is_empty() {
        return Ok(None);
    }
    let after = file.append(&entries.join("\n\n"));
    let undo = bib::replace(store, &target, &before, &after, cancel)?;
    Ok(Some(Appended { keys, undo }))
}
