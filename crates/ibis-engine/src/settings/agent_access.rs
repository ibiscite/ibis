//! Device-local assistant request controls and bounded activity.
use super::{Owner, SettingsError, load, read_regular_bytes, writer_lock};
use ibis_core::contract::settings::{SettingsAiActivity, SettingsAttachmentGrant};
use ibis_core::contract::{EngineError, ErrorCode, LibraryId};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 100;

pub fn paused(path: &Path) -> bool {
    load(path).cites().is_ok_and(|saved| saved.device.pause_ai)
}

pub fn search_enabled(path: &Path, app: &str) -> bool {
    load(path)
        .cites()
        .is_ok_and(|saved| !saved.device.ai_search_denied.contains(app))
}

/// Consume the one-use grant under the same settings writer as remembered grants.
pub fn take_attachment_grant(path: &Path, library: &LibraryId) -> Result<bool, EngineError> {
    let saved = load(path);
    let saved = saved.cites().map_err(crate::settings_backup::settings_code)?;
    if saved.attachment_text(library) {
        return Ok(true);
    }
    if !saved.device.attachment_text_once.contains(library) {
        return Ok(false);
    }
    let (_, allowed) = super::transaction(path, |settings| {
        let grants = &mut settings.device.attachment_text_once;
        let allowed = settings.device.attachment_text.contains(library) || grants.contains(library);
        grants.retain(|id| id != library);
        Ok::<_, SettingsError>(allowed)
    })
    .map_err(|error| crate::settings_backup::settings_code(&error))?;
    Ok(allowed)
}

pub(super) fn change_attachment(
    owner: &Owner,
    library: LibraryId,
    grant: SettingsAttachmentGrant,
) -> Result<(), EngineError> {
    let _ = owner
        .change(|settings| {
            let device = &mut settings.device;
            device.attachment_text.retain(|id| id != &library);
            device.attachment_text_once.retain(|id| id != &library);
            match grant {
                SettingsAttachmentGrant::Off => {}
                SettingsAttachmentGrant::Once => device.attachment_text_once.push(library),
                SettingsAttachmentGrant::Remember => device.attachment_text.push(library),
            }
            if device.attachment_text.len() > super::MAX_ATTACHMENT_TEXT
                || device.attachment_text_once.len() > super::MAX_ATTACHMENT_TEXT
            {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "too many attachment grants").into());
            }
            Ok::<_, SettingsError>(())
        })
        .map_err(|error| crate::settings_backup::settings_code(&error))?;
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

pub fn clear(settings: &Path, app: &str) -> Result<(), EngineError> {
    let path = activity_path(settings, app).ok_or(ErrorCode::BadInput)?;
    let _lock = writer_lock(&path).map_err(|error| crate::settings_backup::settings_code(&error))?;
    super::backup::save(&path, "[]", true).map_err(|_| ErrorCode::SourceUnavailable.into())
}

/// Only callers with a recognized tool name may record a request. The log
/// holds no response text or paths. Query text is off unless the person opts in.
pub fn record(settings: &Path, app: &str, tool: &str, library: Option<&LibraryId>, query: Option<&str>) {
    let Some(path) = activity_path(settings, app) else {
        return;
    };
    let Ok(_lock) = writer_lock(&path) else { return };
    let mut recent = read(&path);
    let query = query.filter(|_| load(settings).cites().is_ok_and(|saved| saved.device.ai_log_queries));
    recent.insert(
        0,
        SettingsAiActivity {
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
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
