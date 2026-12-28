//! A request changes one literal field. Reading the source again binds it to
//! the whole entry, so deciding a different row in the same file is safe.
use super::*;
use ibis_core::contract::{SnapshotObject, change::FieldChange};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub key: String,
    entry: Fingerprint,
    pub change: FieldChange,
}

fn permitted(saved: Option<&settings::Settings>, app: &str, file: &Target) -> Result<(), WriteError> {
    if saved.and_then(|s| agent_access::edit_grant(s, app)) != Some(&file.library) {
        return Err(WriteProblem::EditsDisabled.into());
    }
    if saved.and_then(agent_access::edit_library).as_ref() != Some(&file.library) {
        return Err(WriteProblem::NotOpen.into());
    }
    Ok(())
}

fn readable(value: &str) -> bool {
    value.len() <= 1024 && visible(value) == value && !value.contains(['\u{2028}', '\u{2029}'])
}

impl Edit {
    fn plan(file: &Target, before: &str, key: &str, field: &str, value: &str) -> Result<(Self, String), WriteError> {
        if !readable(key)
            || !readable(value)
            || value.trim().is_empty()
            || value.trim() != value
            || match field {
                "title" => value.contains(['{', '}', '\\', '%', '$', '#', '&', '_', '^', '~']),
                "year" => value.len() != 4 || !value.bytes().all(|c| c.is_ascii_digit()) || value.starts_with('0'),
                _ => true,
            }
        {
            return Err(WriteProblem::Invalid.into());
        }
        let bib = BibFile::read(before).map_err(bib::problem)?;
        let entry = bib.entry(key).map_err(bib::problem)?;
        if entry.fields().filter(|(name, _)| *name == field).count() != 1
            || field == "year" && entry.has("date")
            || !entry.written(field).is_some_and(readable)
            || !matches!(entry.literal(field), Some(Ok(old)) if old != value)
        {
            return Err(WriteProblem::Invalid.into());
        }
        let written = format!("{{{value}}}");
        let after = entry.edited(&[(field, Some(written.clone()))]);
        let next = BibFile::read(&after).map_err(bib::problem)?;
        let revised = next.entry(key).map_err(bib::problem)?;
        let mut changes = bibtools::field_changes(entry, revised);
        let change = changes
            .pop()
            .filter(|change| changes.is_empty() && change.field == field && change.after.as_ref() == Some(&written))
            .ok_or(WriteProblem::Invalid)?;
        bib::sound(file, &after)?;
        Ok((
            Self {
                key: key.into(),
                entry: Fingerprint::of_bytes(entry.text().as_bytes()),
                change,
            },
            after,
        ))
    }
}

impl Engine {
    fn edit_target(&self, library: &LibraryId) -> Result<Target, WriteError> {
        let path = self.proposal_path(library).ok_or(WriteProblem::NotOpen)?;
        let file = bib::target(Chosen::file(&path).map_err(|_| WriteProblem::LinkMoved)?)?;
        if &file.library != library {
            return Err(WriteProblem::LinkMoved.into());
        }
        if !std::fs::metadata(&file.path).is_ok_and(|m| !m.permissions().readonly()) {
            return Err(WriteProblem::NotWritten.into());
        }
        Ok(file)
    }

    /// Return only a journal id to the app, never a path, diff or approval.
    pub fn propose_edit(
        &self,
        settings: &Path,
        app: &str,
        item: &SnapshotObject,
        field: &str,
        value: &str,
        cancel: &Cancellation,
    ) -> Result<String, WriteError> {
        cancelled(cancel)?;
        let record = item.object.as_record().ok_or(WriteProblem::UnknownReference)?;
        let key = record
            .citation_key()
            .ok()
            .flatten()
            .ok_or(WriteProblem::UnknownReference)?;
        let file = self.edit_target(&record.id.library)?;
        permitted(settings::load(settings).cites().ok(), app, &file)?;
        let before = bib::read(&file.path)?;
        let loaded = bib::sound(&file, &before)?;
        if !loaded
            .snapshot
            .get(&record.id)
            .is_some_and(|now| now.fingerprints.cite == item.fingerprints.cite)
        {
            return Err(WriteProblem::Changed.into());
        }
        let (edit, _) = Edit::plan(&file, &before, key, field, value)?;
        let source = Source {
            app: app.into(),
            name: crate::agent_apps::label(app).ok_or(WriteProblem::EditsDisabled)?.into(),
        };
        let store = Proposals::beside(settings);
        let _lock = store.lock()?;
        let entries = store.list()?;
        settings::with_delivery_settings(settings, |saved| {
            permitted(saved, app, &file)?;
            bib::check_write(&file, &before, cancel)?;
            let target = Destination::Bibtex { file, project: None };
            if let Some(same) = entries.iter().find(|other| {
                other.status == Status::Pending
                    && other.source.as_ref() == Some(&source)
                    && other.target == target
                    && other.edit.as_ref() == Some(&edit)
            }) {
                return Ok(same.id.clone());
            }
            let mut proposal = Proposal::by_person(target, Map::new());
            proposal.edit = Some(edit);
            proposal.source = Some(source);
            Ok(store.create(proposal, entries)?.id)
        })
        .map_err(|_| WriteProblem::EditsDisabled)?
    }

    /// The caller holds the journal lock from the decision through publication.
    pub(super) fn decide_edit(
        &self,
        store: &Proposals,
        settings: &Path,
        id: &str,
        confirm: Option<Fingerprint>,
        cancel: &Cancellation,
    ) -> Result<(), WriteError> {
        let mut row = store.get(id)?;
        let (Some(source), Some(edit), Destination::Bibtex { file, project: None }) =
            (&row.source, &row.edit, &row.target)
        else {
            return Err(WriteProblem::Decided.into());
        };
        // A shell decision runs in a fresh engine. Match the saved library
        // and its real path again, independently of the proposing session.
        if bib::target(Chosen::saved(&file.path))? != *file
            || !std::fs::metadata(&file.path).is_ok_and(|m| !m.permissions().readonly())
        {
            return Err(WriteProblem::Changed.into());
        }
        let before = bib::read(&file.path)?;
        let status = if let Some(confirm) = confirm {
            if row.status != Status::Pending || row.edit_confirm().as_ref() != Some(&confirm) {
                return Err(WriteProblem::Decided.into());
            }
            bib::sound(file, &before)?;
            let value = edit
                .change
                .after
                .as_deref()
                .and_then(|s| s.strip_prefix('{')?.strip_suffix('}'))
                .ok_or(WriteProblem::Invalid)?;
            let (current, after) =
                Edit::plan(file, &before, &edit.key, &edit.change.field, value).map_err(|_| WriteProblem::Changed)?;
            if current != *edit {
                return Err(WriteProblem::Changed.into());
            }
            let mut writing = row.clone();
            writing.status = Status::Writing;
            let key = edit.key.clone();
            settings::with_delivery_settings(settings, |saved| {
                permitted(saved, &source.app, file)?;
                let noted = |change: &Fingerprint| {
                    writing.receipt = Some(Receipt::Bibtex {
                        key,
                        pdf: None,
                        change: Some(change.clone()),
                    });
                    store.save(&writing)
                };
                let plan = change::Plan::edit(file, &before, &after);
                change::write(store, plan, noted, || Ok(()), cancel).inspect_err(|_| {
                    // A failed replacement left the file untouched. Make the
                    // request immediately available for review or rejection.
                    if store.get(id).is_ok_and(|now| now.status == Status::Writing) {
                        let _ = store.save(&row);
                    }
                })
            })
            .map_err(|_| WriteProblem::EditsDisabled)??;
            row = writing;
            Status::Applied
        } else {
            // Undo is the person's own action, even after disconnecting the app.
            if row.status != Status::Applied {
                return Err(WriteProblem::Decided.into());
            }
            let change = row.change().ok_or(WriteProblem::Decided)?;
            settings::with_delivery_settings(settings, |saved| {
                if saved.and_then(agent_access::edit_library).as_ref() != Some(&file.library) {
                    return Err(WriteProblem::NotOpen.into());
                }
                change::undo_locked(store, &file.path, change, cancel)
            })
            .map_err(|_| WriteProblem::NotOpen)??;
            Status::Undone
        };
        row.status = status;
        row.decided_ms = Some(crate::service::now_ms());
        store.save(&row)?;
        let _ = self.reload_libraries(Some(row.target.library()), &Cancellation::default());
        Ok(())
    }
}

impl Proposal {
    pub(super) fn edit_confirm(&self) -> Option<Fingerprint> {
        Some(Fingerprint::of_bytes(&serde_json::to_vec(self).ok()?))
    }

    /// Whether the library has what an edit wrote, whatever changed around it.
    pub(super) fn edit_stands(&self, bib: &BibFile<'_>) -> Option<bool> {
        let edit = self.edit.as_ref()?;
        let written = |entry: &ibis_sources::bibtex_edit::Entry<'_>| {
            let now = entry.written(&edit.change.field);
            now.is_some() && now == edit.change.after.as_deref()
        };
        Some(bib.entry(&edit.key).is_ok_and(written))
    }
}
