//! Resolving a reference against one published snapshot.
use super::{Engine, LibraryInfo, State, ensure_budget, error, health, library_name};
use crate::request::{ItemSelector, ShowRequest};
use ibis_core::contract::*;
use ibis_os::sync::MutexExt;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// One reference with its title as every front end shows it.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Shown {
    #[serde(flatten)]
    pub item: SnapshotObject,
    /// The title without formatting marks, for a card that shows plain text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}
pub const REFERENCE_CHECK: usize = 8;

/// A unique key, or an opaque identity, checked against the work originally shown.
pub fn checked_reference(snapshot: &Snapshot, object: &SnapshotObject) -> String {
    let id = object.object.id();
    let base = object
        .object
        .as_record()
        .and_then(|r| r.citation_key().ok().flatten())
        .filter(|key| snapshot.unique_key_owner(key) == Some(id))
        .filter(|key| {
            !key.starts_with("id:")
                && key.chars().count() <= 1000
                && !key.chars().any(ibis_core::model::is_hidden)
                && *key
                    == ibis_core::model::strip_markup(key)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
        })
        .map_or_else(|| id.opaque_reference(), str::to_owned);
    let check = object.fingerprints.cite.as_str();
    format!("{base}#{}", &check[..REFERENCE_CHECK.min(check.len())])
}

pub(crate) fn plain_title(item: &SnapshotObject) -> Option<String> {
    item.object.as_record()?.summary().title
}

impl Engine {
    /// One reference from the open libraries; anything else is not found.
    pub(crate) fn library_record(&self, item: &ItemSelector) -> Result<Record, EngineError> {
        let state = self.state()?;
        match &select(state.index.snapshot(), &state.libraries, item)?.object {
            LibraryObject::Record(record) => Ok(record.clone()),
            _ => Err(error(ErrorCode::NotFound)),
        }
    }
    pub(crate) fn page_reference(&self, page: &ibis_core::identifier::BrowserPage) -> Option<Arc<SnapshotObject>> {
        let state = self.state().ok()?;
        if state
            .libraries
            .values()
            .any(|library| library.cut_short || library.refresh_error.is_some())
        {
            return None;
        }
        state.index.unique_page(page).cloned()
    }

    /// The libraries, by name, whose references answer to this key.
    pub fn key_sources(&self, key: &str) -> Result<Vec<String>, EngineError> {
        let state = self.state()?;
        let sources = self.shared.sources.recover_lock();
        let mut names = Vec::new();
        for item in state.index.snapshot().objects() {
            if let LibraryObject::Record(record) = &item.object
                && record.answers_to(key)
                && let Some(info) = state.libraries.get(&record.id.library)
            {
                let name = library_name(info, sources.file_path(&record.id.library).as_deref());
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        names.sort();
        Ok(names)
    }
    /// The source's display name, with no parent folder or private URL.
    pub fn picker_library_name(&self, id: &LibraryId) -> Option<String> {
        let state = self.state().ok()?;
        let info = state.libraries.get(id)?;
        let sources = self.shared.sources.recover_lock();
        let name = library_name(info, sources.file_path(id).as_deref());
        Some(crate::picker::library_display_name(info.kind, &name))
    }

    pub fn show(&self, request: &ShowRequest) -> Result<SnapshotObject, EngineError> {
        Ok(self.show_checked(request)?.value)
    }
    /// The object, with the health of the libraries the lookup read.
    pub fn show_checked(&self, request: &ShowRequest) -> Result<health::Checked<SnapshotObject>, EngineError> {
        let state = self.state()?;
        let selected = select(state.index.snapshot(), &state.libraries, &request.item)?;
        ensure_budget(selected)?;
        Ok(health::Checked {
            source_health: consulted(&state, &request.item, &selected.object.id().library),
            value: selected.clone(),
        })
    }
}

impl State {
    /// Count health in the same scope even when search runs out of time.
    pub(super) fn health(&self, scope: Option<&[LibraryId]>) -> health::SourceHealth {
        health::SourceHealth::of(
            self.libraries
                .values()
                .filter(|info| scope.is_none_or(|ids| ids.contains(&info.id))),
        )
    }
}

/// A key lookup consulted every library, an id only its own.
pub(super) fn consulted(state: &State, selector: &ItemSelector, library: &LibraryId) -> health::SourceHealth {
    state.health(matches!(selector, ItemSelector::Id(_)).then_some(std::slice::from_ref(library)))
}

pub(super) fn select<'a>(
    snapshot: &'a Snapshot,
    libraries: &BTreeMap<LibraryId, LibraryInfo>,
    selector: &ItemSelector,
) -> Result<&'a SnapshotObject, EngineError> {
    match selector {
        ItemSelector::Id(id) => snapshot.get(id).ok_or_else(|| error(ErrorCode::NotFound)),
        ItemSelector::Key(key) => {
            if key.len() > 64 * 1024 || key.is_empty() {
                return Err(error(ErrorCode::BadInput));
            }
            let mut matches = snapshot.objects().iter().filter(|item| {
                let LibraryObject::Record(record) = &item.object else {
                    return false;
                };
                record.answers_to(key)
            });
            let found = matches.next().ok_or_else(|| {
                if libraries
                    .values()
                    .any(|library| library.duplicate_keys.contains_key(key))
                {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::DuplicateKey)
                } else if libraries.values().any(|library| library.damaged_keys.contains_key(key)) {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::DamagedEntry)
                } else if libraries.values().any(|library| library.cut_short) {
                    EngineError::because(ErrorCode::NotFound, ErrorReason::LibraryCutShort)
                } else {
                    error(ErrorCode::NotFound)
                }
            })?;
            // Copies of one work in several libraries resolve to the first; only
            // different works make the key ambiguous.
            let LibraryObject::Record(first) = &found.object else {
                unreachable!("only records answer to keys")
            };
            if matches
                .any(|other| !matches!(&other.object, LibraryObject::Record(other) if first.same_work_as(other, key)))
            {
                return Err(EngineError::because(ErrorCode::BadInput, ErrorReason::AmbiguousKey));
            }
            Ok(found)
        }
    }
}
