//! Pending assistant output. The assistant can name references. Only a
//! picker confirmation can stage a citation or give an export a destination.

use crate::Engine;
use crate::settings::{agent_access, backup, load, read_regular_bytes, writer_lock};
use ibis_core::contract::picker::{PickerOutputDecision, PickerOutputKind};
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, ItemRef, LibraryObject};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

const MAX_PENDING: usize = 24;
pub const MAX_ITEMS: usize = 20;

#[derive(Serialize, Deserialize)]
pub(super) struct Pending {
    pub id: Fingerprint,
    pub app: String,
    pub kind: PickerOutputKind,
    pub items: Vec<ItemRef>,
}

impl Pending {
    /// The assistant read the source itself; the picker cites Ibis's linked copy.
    fn linked(mut self, engine: &Engine) -> Self {
        for item in &mut self.items {
            *item = engine.linked_reference(item);
        }
        self
    }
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
    if items.is_empty() || items.len() > MAX_ITEMS || !permitted(path, app) {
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
    let snapshot = engine.snapshot().ok()?;
    pending
        .into_iter()
        .map(|proposal| proposal.linked(engine))
        .find(|proposal| {
            agent_access::outputs_enabled(saved, &proposal.app)
                && proposal.items.iter().all(|item| snapshot.get(item).is_some())
        })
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
    let position = pending
        .iter()
        .position(|proposal| &proposal.id == id)
        .ok_or(ErrorCode::NotFound)?;
    let proposal = pending.remove(position);
    let value = if decision == PickerOutputDecision::Review {
        if !permitted(path, &proposal.app) {
            return Err(ErrorCode::BadInput.into());
        }
        Some(accept(&proposal.linked(engine))?)
    } else {
        None
    };
    save(&file, &pending)?;
    Ok(value)
}
