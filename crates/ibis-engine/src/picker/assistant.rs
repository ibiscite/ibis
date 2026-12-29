//! Pending assistant output. The assistant can name references. Only a
//! picker confirmation can stage a citation or give an export a destination.

use crate::Engine;
use crate::settings::{agent_access, backup, load, read_regular_bytes, writer_lock};
use ibis_core::contract::picker::PickerOutputKind;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, ItemRef, LibraryObject};
use ibis_core::contract::{ErrorReason, picker::PickerOutputDecision};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

const MAX_PENDING: usize = 24;
pub const MAX_ITEMS: usize = 20;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Pending {
    pub id: Fingerprint,
    pub app: String,
    pub kind: PickerOutputKind,
    pub items: Vec<ItemRef>,
}

impl Pending {
    /// The proposal as the picker shows it. The new `id` names the references'
    /// details too, so a decision never covers later ones.
    fn shown(mut self, engine: &Engine) -> Option<Self> {
        let snapshot = engine.snapshot().ok()?;
        let mut records = Vec::new();
        for item in &self.items {
            records.push(&snapshot.get(item)?.object);
        }
        self.id = Fingerprint::of_bytes(&serde_json::to_vec(&(&self.id, records)).ok()?);
        Some(self)
    }
}

pub(super) fn describe(
    engine: &Engine,
    path: &Path,
    language: ibis_core::contract::Language,
) -> Option<(Fingerprint, PickerOutputKind, String)> {
    let proposal = next(engine, path)?;
    let snapshot = engine.snapshot().ok()?;
    let titles = proposal
        .items
        .iter()
        .map(|item| Some(super::row(snapshot.get(item)?, language, Default::default())?.title))
        .collect::<Option<Vec<_>>>()?;
    let app = crate::agent_apps::label(&proposal.app)?;
    let mut text = crate::catalogue::say(
        language,
        if titles.len() == 1 {
            "picker-assistant-output"
        } else {
            "picker-assistant-output-more"
        },
        &[
            ("app", app),
            ("title", titles.first()?),
            ("count", &(titles.len() - 1).to_string()),
        ],
    );
    for title in titles.iter().skip(1) {
        text.push('\n');
        text.push_str(title);
    }
    Some((proposal.id, proposal.kind, text))
}

fn file(path: &Path) -> PathBuf {
    path.with_file_name("assistant-outputs.json")
}

fn read(file: &Path) -> Result<Vec<Pending>, EngineError> {
    match read_regular_bytes(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| ErrorCode::SourceUnavailable.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(ErrorCode::SourceUnavailable.into()),
    }
}

fn save(file: &Path, pending: &[Pending]) -> Result<(), EngineError> {
    let text = serde_json::to_string(pending).map_err(|_| ErrorCode::Internal)?;
    backup::save(file, &text, true).map_err(|_| ErrorCode::SourceUnavailable.into())
}

/// Recheck the app's permission at both submission and confirmation.
pub fn permitted(path: &Path, app: &str) -> bool {
    load(path)
        .cites()
        .is_ok_and(|settings| agent_access::outputs_enabled(settings, app))
}

pub fn propose(
    engine: &Engine,
    path: &Path,
    app: &str,
    kind: PickerOutputKind,
    mut items: Vec<ItemRef>,
) -> Result<Fingerprint, EngineError> {
    let loaded = load(path);
    let saved = loaded.cites().map_err(|_| EngineError::new(ErrorCode::BadInput))?;
    if items.is_empty() || items.len() > MAX_ITEMS || !agent_access::outputs_enabled(saved, app) {
        return Err(ErrorCode::BadInput.into());
    }
    let snapshot = engine.snapshot()?;
    if items.iter().any(|item| {
        !snapshot
            .get(item)
            .is_some_and(|item| matches!(item.object, LibraryObject::Record(_)))
    }) {
        return Err(ErrorCode::NotFound.into());
    }
    let mut unique = std::collections::HashSet::new();
    items.retain(|item| unique.insert(item.clone()));
    let bytes = serde_json::to_vec(&(app, kind, &items)).map_err(|_| ErrorCode::Internal)?;
    let id = Fingerprint::of_bytes(&bytes);
    let file = file(path);
    let _lock = writer_lock(&file).map_err(|error| error.code())?;
    let mut pending = read(&file)?;
    if pending.len() >= MAX_PENDING {
        pending.retain(|proposal| {
            agent_access::outputs_enabled(saved, &proposal.app)
                && proposal.items.iter().all(|item| snapshot.get(item).is_some())
        });
    }
    if !pending.iter().any(|proposal| proposal.id == id) {
        if pending.len() >= MAX_PENDING {
            return Err(ErrorCode::ResourceLimit.into());
        }
        pending.push(Pending {
            app: app.to_owned(),
            kind,
            items,
            id: id.clone(),
        });
        save(&file, &pending)?;
    }
    Ok(id)
}

pub(super) fn next(engine: &Engine, path: &Path) -> Option<Pending> {
    let pending = read(&file(path)).ok()?;
    if pending.is_empty() {
        return None;
    }
    let loaded = load(path);
    let saved = loaded.cites().ok()?;
    pending
        .into_iter()
        .filter(|proposal| agent_access::outputs_enabled(saved, &proposal.app))
        .find_map(|proposal| proposal.shown(engine))
}

pub(super) fn decide<T>(
    engine: &Engine,
    path: &Path,
    id: &Fingerprint,
    decision: PickerOutputDecision,
    accept: impl FnOnce(&Pending) -> Result<T, EngineError>,
) -> Result<Option<T>, EngineError> {
    let file = file(path);
    let _lock = writer_lock(&file).map_err(|error| error.code())?;
    let mut pending = read(&file)?;
    let (position, proposal) = pending
        .iter()
        .enumerate()
        .find_map(|(at, proposal)| Some((at, proposal.clone().shown(engine).filter(|shown| &shown.id == id)?)))
        .ok_or_else(|| EngineError::because(ErrorCode::BadInput, ErrorReason::AdditionChanged))?;
    pending.remove(position);
    let value = if decision == PickerOutputDecision::Review {
        if !permitted(path, &proposal.app) {
            return Err(ErrorCode::BadInput.into());
        }
        Some(accept(&proposal)?)
    } else {
        None
    };
    save(&file, &pending)?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_queue_keeps_every_visible_proposal() {
        let home = crate::test_support::TestHome::new().unwrap();
        let path = home.path().join("settings.json");
        let library = home.path().join("invented.bib");
        std::fs::write(&library, "@book{one,title={Invented Tides}}").unwrap();
        let engine = Engine::new().unwrap();
        engine
            .open_file(&library, &crate::service::formatting::Cancellation::default())
            .unwrap();
        let item = engine.snapshot().unwrap().objects()[0].object.id().clone();
        let mut pending: Vec<_> = (0..MAX_PENDING)
            .map(|i| Pending {
                id: Fingerprint::of_bytes(&i.to_le_bytes()),
                app: "codex".into(),
                kind: PickerOutputKind::Export,
                items: vec![item.clone()],
            })
            .collect();
        pending[0].app = "cursor".into();
        pending[1].items[0].key = "removed".into();
        save(&file(&path), &pending).unwrap();
        agent_access::restore_grants(
            &path,
            "cursor",
            Some(agent_access::AppGrants {
                outputs_denied: true,
                ..Default::default()
            }),
        )
        .unwrap();
        let first = next(&engine, &path).unwrap();
        let added = propose(&engine, &path, "codex", PickerOutputKind::Export, vec![item]).unwrap();
        let after = read(&file(&path)).unwrap();
        assert_eq!(after.len(), MAX_PENDING - 1);
        assert!(
            after
                .iter()
                .take(MAX_PENDING - 2)
                .zip(&pending[2..])
                .all(|(a, b)| a.id == b.id)
        );
        assert_eq!(after.last().unwrap().id, added);
        assert_eq!(next(&engine, &path).unwrap().id, first.id);
    }

    #[test]
    fn a_decision_never_covers_details_that_changed_after_the_notice() {
        let home = crate::test_support::TestHome::new().unwrap();
        let settings = home.path().join("settings.json");
        let library = home.path().join("invented.bib");
        let open = |title: &str| {
            std::fs::write(&library, format!("@book{{one,title={{{title}}}}}")).unwrap();
            let engine = Engine::new().unwrap();
            engine
                .open_file(&library, &crate::service::formatting::Cancellation::default())
                .unwrap();
            engine
        };
        let engine = open("Invented Tides");
        let item = engine.snapshot().unwrap().objects()[0].object.id().clone();
        let proposal = Pending {
            id: Fingerprint::of_bytes(b"invented"),
            app: "codex".into(),
            kind: PickerOutputKind::Export,
            items: vec![item],
        };
        save(&file(&settings), std::slice::from_ref(&proposal)).unwrap();
        let seen = proposal.shown(&engine).unwrap().id;
        let reject =
            |engine: &Engine| decide(engine, &settings, &seen, PickerOutputDecision::Reject, |_| Ok(())).map(|_| ());
        assert_eq!(
            reject(&open("Another Work")).unwrap_err().reason,
            Some(ErrorReason::AdditionChanged)
        );
        assert_eq!(read(&file(&settings)).unwrap().len(), 1);
        reject(&engine).unwrap();
        assert!(read(&file(&settings)).unwrap().is_empty());
    }
}
