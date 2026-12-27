//! Device-local assistant request controls and bounded activity.
use super::{Owner, Settings, SettingsError, load, read_regular_bytes, writer_lock};
use crate::service::now_secs as now;
use ibis_core::contract::settings::{
    SettingsAiActivity, SettingsAttachmentGrant as Grant, SettingsGrantActor as Actor,
    SettingsGrantAttribution as Attribution,
};
use ibis_core::contract::{EngineError, ErrorCode, LibraryId};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

const LIMIT: usize = 100;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct AppGrants {
    /// An already running process outlives removal from its client's config.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub disconnected: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<Attribution>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adding_denied: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Attribution>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub outputs_denied: bool,
    /// Reading what the person marked and wrote in their files. Off until they
    /// allow it, and never implied by leave to read the files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlights: Option<Attribution>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub attachment_text: BTreeMap<LibraryId, Attachment>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Attachment {
    pub grant: Grant,
    pub granted: Option<Attribution>,
}

impl Attachment {
    fn new(grant: Grant, by: Actor) -> Self {
        Self {
            grant,
            granted: (grant != Grant::Off).then(|| attribution(by)),
        }
    }
}

pub(super) fn attribution(by: Actor) -> Attribution {
    Attribution { by, time: now() }
}

pub fn attachment_override(settings: &Settings, app: &str, library: &LibraryId) -> Option<Attachment> {
    settings
        .device
        .ai_grants
        .get(app)?
        .attachment_text
        .get(library)
        .copied()
}

pub fn attachment(settings: &Settings, app: Option<&str>, library: &LibraryId) -> Attachment {
    if app.is_some_and(|app| !search_enabled(settings, app)) {
        return Attachment {
            grant: Grant::Off,
            granted: None,
        };
    }
    if let Some(rule) = app.and_then(|app| attachment_override(settings, app, library)) {
        return rule;
    }
    let grant = if settings.attachment_text(library) {
        Grant::Remember
    } else if settings.device.attachment_text_once.contains(library) {
        Grant::Once
    } else {
        Grant::Off
    };
    let granted = (grant != Grant::Off)
        .then(|| settings.device.attachment_text_grants.get(library).copied())
        .flatten();
    Attachment { grant, granted }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Block {
    Disconnected,
    Paused,
}

pub fn block(settings: &Settings, app: Option<&str>) -> Option<Block> {
    if app.is_some_and(|id| settings.device.ai_grants.get(id).is_some_and(|g| g.disconnected)) {
        Some(Block::Disconnected)
    } else if settings.device.pause_ai || app.is_some_and(|id| !adding_app(id)) {
        Some(Block::Paused)
    } else {
        None
    }
}

pub(crate) fn active(settings: &Settings, app: Option<&str>) -> bool {
    block(settings, app).is_none()
}

pub fn blocked(path: &Path, app: Option<&str>) -> Option<Block> {
    load(path)
        .cites()
        .map_or(Some(Block::Paused), |saved| block(saved, app))
}

/// The door to the library. Whatever adds, proposes or reads a PDF would tell
/// which references exist, so nothing else is allowed while this is off.
pub fn search_enabled(settings: &Settings, app: &str) -> bool {
    active(settings, Some(app)) && !settings.device.ai_search_denied.contains(app)
}

pub fn outputs_enabled(settings: &Settings, app: &str) -> bool {
    app != MANUAL
        && search_enabled(settings, app)
        && !settings
            .device
            .ai_grants
            .get(app)
            .is_some_and(|grants| grants.outputs_denied)
}

/// `None` is an app the person set up by hand.
pub fn highlights_enabled(settings: &Settings, app: Option<&str>) -> bool {
    active(settings, app)
        && app.is_none_or(|app| search_enabled(settings, app))
        && settings
            .device
            .ai_grants
            .get(app.unwrap_or(MANUAL))
            .is_some_and(|grants| grants.highlights.is_some())
}

pub const MANUAL: &str = "manual";

pub fn adding_app(app: &str) -> bool {
    app == MANUAL || crate::agent_apps::ids().any(|id| id == app)
}

pub fn adding_enabled(settings: &Settings, app: &str) -> bool {
    search_enabled(settings, app)
        && !settings
            .device
            .ai_grants
            .get(app)
            .is_some_and(|grants| grants.adding_denied)
}

/// Compare against one settings snapshot, including an explicit app override
/// even when it happens to equal the library default.
pub fn same_attachment(before: &Settings, saved: &Settings, app: Option<&str>, library: &LibraryId) -> bool {
    saved.device.attachment_text_outside_library == before.device.attachment_text_outside_library
        && attachment(saved, app, library) == attachment(before, app, library)
        && app.is_none_or(|id| attachment_override(saved, id, library) == attachment_override(before, id, library))
}

/// Validate the same library and scope again after extraction. The writer
/// serializes the final decision for Once, never the slow PDF operation.
/// Even a failed extraction counts as the one request.
pub fn finish_attachment(
    path: &Path,
    before: &Settings,
    app: Option<&str>,
    library: &LibraryId,
    reads_text: bool,
) -> Result<bool, EngineError> {
    let rule = attachment(before, app, library);
    if rule.grant == Grant::Off || !active(before, app) {
        return Ok(false);
    }
    let current = |saved: &Settings| active(saved, app) && same_attachment(before, saved, app, library);
    if !reads_text || rule.grant == Grant::Remember {
        return Ok(load(path).cites().is_ok_and(current));
    }
    super::transaction(path, |saved| {
        if !current(saved) {
            return Ok::<_, SettingsError>(false);
        }
        if let Some(rule) = app.and_then(|id| saved.device.ai_grants.get_mut(id)?.attachment_text.get_mut(library)) {
            // Do not fall back to a more permissive library default.
            *rule = Attachment {
                grant: Grant::Off,
                granted: None,
            };
        } else {
            saved.device.attachment_text_once.retain(|id| id != library);
            saved.device.attachment_text_grants.remove(library);
        }
        Ok(true)
    })
    .map(|(_, allowed)| allowed)
    .map_err(EngineError::from)
}

pub(super) fn change_attachment(
    owner: &Owner,
    app: Option<String>,
    library: LibraryId,
    grant: Option<Grant>,
    by: Actor,
) -> Result<(), EngineError> {
    if app
        .as_ref()
        .is_some_and(|app| !crate::agent_apps::ids().any(|known| known == app))
    {
        return Err(ErrorCode::BadInput.into());
    }
    let _ = owner
        .change(|settings| {
            let device = &mut settings.device;
            if let Some(app) = app {
                let rules = &mut device.ai_grants.entry(app).or_default().attachment_text;
                if let Some(grant) = grant {
                    if !rules.contains_key(&library) && rules.len() >= super::MAX_ATTACHMENT_TEXT {
                        return Err(too_many_grants());
                    }
                    rules.insert(library, Attachment::new(grant, by));
                } else {
                    rules.remove(&library);
                }
                return Ok(());
            }
            device.attachment_text.retain(|id| id != &library);
            device.attachment_text_once.retain(|id| id != &library);
            device.attachment_text_grants.remove(&library);
            match grant.unwrap_or(Grant::Off) {
                Grant::Off => return Ok(()),
                Grant::Once => device.attachment_text_once.push(library.clone()),
                Grant::Remember => device.attachment_text.push(library.clone()),
            }
            if device.attachment_text.len() > super::MAX_ATTACHMENT_TEXT
                || device.attachment_text_once.len() > super::MAX_ATTACHMENT_TEXT
            {
                return Err(too_many_grants());
            }
            device.attachment_text_grants.insert(library, attribution(by));
            Ok::<_, SettingsError>(())
        })
        .map_err(EngineError::from)?;
    Ok(())
}

fn too_many_grants() -> SettingsError {
    io::Error::new(io::ErrorKind::InvalidInput, "too many attachment grants").into()
}

/// Record a change in the app's configuration. Returns the app's grants as
/// they were, so a removal that then fails can put them back.
pub fn note_connection(path: &Path, app: &str, connected: bool, by: Actor) -> Result<Option<AppGrants>, EngineError> {
    if !crate::agent_apps::ids().any(|id| id == app) {
        return Err(ErrorCode::BadInput.into());
    }
    let (_, before) = super::transaction(path, |settings| {
        let before = settings.device.ai_grants.get(app).cloned();
        let grants = settings.device.ai_grants.entry(app.to_owned()).or_default();
        grants.disconnected = !connected;
        if connected {
            grants.search.get_or_insert_with(|| attribution(by));
            if !grants.outputs_denied {
                grants.outputs.get_or_insert_with(|| attribution(by));
            }
        } else {
            grants.search = None;
            grants.outputs = None;
            grants.highlights = None;
            for grant in grants.attachment_text.values_mut() {
                *grant = Attachment {
                    grant: Grant::Off,
                    granted: None,
                };
            }
        }
        Ok::<_, SettingsError>(before)
    })
    .map_err(EngineError::from)?;
    Ok(before)
}

/// Put back the grants `note_connection` returned, after the app's own
/// change failed.
pub fn restore_grants(path: &Path, app: &str, grants: Option<AppGrants>) -> Result<(), EngineError> {
    if !crate::agent_apps::ids().any(|id| id == app) {
        return Err(ErrorCode::BadInput.into());
    }
    super::transaction(path, |settings| {
        match grants {
            Some(grants) => settings.device.ai_grants.insert(app.to_owned(), grants),
            None => settings.device.ai_grants.remove(app),
        };
        Ok::<_, SettingsError>(())
    })
    .map_err(EngineError::from)?;
    Ok(())
}

fn activity_path(settings: &Path, app: &str) -> Option<PathBuf> {
    (app == "manual" || crate::agent_apps::ids().any(|id| id == app))
        .then(|| settings.with_file_name(format!("ai-activity-{app}.json")))
}

fn read(path: &Path) -> Vec<SettingsAiActivity> {
    read_regular_bytes(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn activity(settings: &Path, app: &str) -> Vec<SettingsAiActivity> {
    let Some(path) = activity_path(settings, app) else {
        return Vec::new();
    };
    read(&path).into_iter().take(LIMIT).collect()
}

/// The latest managed request, without any request contents.
pub(crate) fn last_request(settings: &Path) -> Option<u64> {
    crate::agent_apps::ids()
        .filter_map(|app| activity(settings, app).first().map(|entry| entry.time))
        .max()
}

pub fn clear(settings: &Path, app: &str) -> Result<(), EngineError> {
    let path = activity_path(settings, app).ok_or(ErrorCode::BadInput)?;
    let _lock = writer_lock(&path).map_err(EngineError::from)?;
    super::backup::save(&path, "[]", true).map_err(|_| ErrorCode::SourceUnavailable.into())
}

/// Only callers with a recognized tool name may record a request. The log
/// holds no response text or paths. Query text is off unless the person opts in.
pub fn record(
    settings: &Path,
    app: &str,
    tool: &str,
    library: Option<&LibraryId>,
    query: Option<&str>,
    succeeded: bool,
) {
    let Some(path) = activity_path(settings, app) else {
        return;
    };
    let Ok(_lock) = writer_lock(&path) else { return };
    let mut recent = read(&path);
    let query = query.filter(|_| {
        succeeded && tool == "search" && load(settings).cites().is_ok_and(|saved| saved.device.ai_log_queries)
    });
    recent.insert(
        0,
        SettingsAiActivity {
            succeeded,
            time: now(),
            tool: tool.to_owned(),
            library: library.cloned(),
            query: query.map(|text| text.chars().filter(|c| !c.is_control()).take(200).collect()),
        },
    );
    recent.truncate(LIMIT);
    if let Ok(text) = serde_json::to_string(&recent) {
        let _ = super::backup::save(&path, &text, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take_attachment_grant(path: &Path, app: Option<&str>, library: &LibraryId) -> Result<bool, EngineError> {
        finish_attachment(path, load(path).cites().unwrap(), app, library, true)
    }

    #[test]
    fn a_request_is_logged_while_another_ibis_logs_its_own() {
        let local = tempfile::tempdir().unwrap();
        let settings = local.path().join("settings.json");
        let lock = local.path().join("ai-activity-codex.json.lock");
        let other = ibis_os::atomic_file::open_private(&lock).unwrap();
        other.lock().unwrap();
        std::thread::scope(|scope| {
            scope.spawn(|| record(&settings, "codex", "search", None, None, true));
            std::thread::sleep(std::time::Duration::from_millis(200));
            other.unlock().unwrap();
        });
        assert_eq!(activity(&settings, "codex").len(), 1);
    }

    #[test]
    fn disconnected_is_not_paused() {
        let local = tempfile::tempdir().unwrap();
        let path = local.path().join("settings.json");
        note_connection(&path, "cursor", false, Actor::Settings).unwrap();
        assert_eq!(blocked(&path, Some("cursor")), Some(Block::Disconnected));
        assert_eq!(blocked(&path, None), None);
        note_connection(&path, "cursor", true, Actor::Settings).unwrap();
        assert_eq!(blocked(&path, Some("cursor")), None);
    }

    #[test]
    fn disconnect_revokes_live_clients_even_with_a_library_default() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        change_attachment(&owner, None, library.clone(), Some(Grant::Remember), Actor::Settings).unwrap();
        for connected in [true, false, true] {
            note_connection(path, "cursor", connected, Actor::CommandLine).unwrap();
            let loaded = load(path);
            let saved = loaded.cites().unwrap();
            assert_eq!(search_enabled(saved, "cursor"), connected);
            assert_eq!(outputs_enabled(saved, "cursor"), connected);
            assert_eq!(adding_enabled(saved, "cursor"), connected);
            assert_eq!(
                take_attachment_grant(path, Some("cursor"), &library).unwrap(),
                connected
            );
            assert!(take_attachment_grant(path, None, &library).unwrap());
            // Neither connecting nor file access brings highlights with it, and
            // connecting again doesn't bring back a choice made before.
            assert!(!highlights_enabled(saved, Some("cursor")));
            if connected {
                super::super::transaction(path, |settings| {
                    let grants = settings.device.ai_grants.get_mut("cursor").unwrap();
                    grants.highlights = Some(attribution(Actor::Settings));
                    Ok::<_, SettingsError>(())
                })
                .unwrap();
            }
            let loaded = load(path);
            let saved = loaded.cites().unwrap();
            assert_eq!(highlights_enabled(saved, Some("cursor")), connected);
            assert!(!highlights_enabled(saved, None));
        }
    }

    #[test]
    fn once_is_consumed_by_one_request_from_one_assistant() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let library = LibraryId::new("invented-library").unwrap();
        change_attachment(&owner, None, library.clone(), Some(Grant::Remember), Actor::CommandLine).unwrap();
        change_attachment(
            &owner,
            Some("codex".into()),
            library.clone(),
            Some(Grant::Once),
            Actor::Settings,
        )
        .unwrap();
        let before = owner.read();
        assert_eq!(
            attachment(before.cites().unwrap(), Some("codex"), &library)
                .granted
                .unwrap()
                .by,
            Actor::Settings
        );
        let read = || take_attachment_grant(owner.path(), Some("codex"), &library).unwrap();
        let permissions = std::thread::scope(|scope| {
            let first = scope.spawn(read);
            let second = read();
            [first.join().unwrap(), second]
        });
        assert_eq!(permissions.into_iter().filter(|allowed| *allowed).count(), 1);
        assert!(!take_attachment_grant(owner.path(), Some("codex"), &library).unwrap());
        assert!(take_attachment_grant(owner.path(), None, &library).unwrap());
    }
}
