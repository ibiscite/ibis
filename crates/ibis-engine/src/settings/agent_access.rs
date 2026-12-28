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
use std::time::{Duration, Instant, SystemTime};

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
    /// Proposals only, for the one file selected when the person opted in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edits: Option<(LibraryId, Attribution)>,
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

pub(crate) fn edit_library(settings: &Settings) -> Option<LibraryId> {
    let super::LibrarySetting::Bibtex(path) = settings.chosen()? else {
        return None;
    };
    let path = path.clone();
    ibis_sources::inspect_io(move || ibis_sources::named_library_id(&path))
}

pub(crate) fn edit_grant<'a>(settings: &'a Settings, app: &str) -> Option<&'a LibraryId> {
    if app == MANUAL || !search_enabled(settings, app) {
        return None;
    }
    Some(&settings.device.ai_grants.get(app)?.edits.as_ref()?.0)
}

pub fn edits_enabled(settings: &Settings, app: &str) -> bool {
    edit_grant(settings, app).is_some_and(|id| edit_library(settings).as_ref() == Some(id))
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

#[derive(PartialEq)]
struct AttachmentScope {
    outside: bool,
    effective: Attachment,
    app_override: Option<Attachment>,
}

fn scope(settings: &Settings, app: Option<&str>, library: &LibraryId) -> AttachmentScope {
    AttachmentScope {
        outside: settings.device.attachment_text_outside_library,
        effective: attachment(settings, app, library),
        app_override: app.and_then(|id| attachment_override(settings, id, library)),
    }
}

/// Compare against one settings snapshot, including an explicit app override
/// even when it happens to equal the library default.
pub fn same_attachment(before: &Settings, saved: &Settings, app: Option<&str>, library: &LibraryId) -> bool {
    scope(before, app, library) == scope(saved, app, library)
}

impl super::Device {
    /// An explicit edit counts even if Once already left the switch off.
    /// None is the initial revision. If entropy fails, still save revocations
    /// but leave quote verification disabled until the next successful edit.
    pub(super) fn edit_ai_access(&mut self) {
        self.ai_access_revision = Some(crate::library::identity::random_id().unwrap_or_default());
    }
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
        consume_once(saved, app, library);
        Ok(true)
    })
    .map(|(_, allowed)| allowed)
    .map_err(EngineError::from)
}

fn consume_once(saved: &mut Settings, app: Option<&str>, library: &LibraryId) {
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
}

/// Keep with one verified match in memory. Only the final local click may
/// spend this check. It grants no further access to an assistant.
pub struct QuoteReopen {
    app: Option<String>,
    library: LibraryId,
    revision: Option<String>,
    remaining: AttachmentScope,
    started: Instant,
    issued: SystemTime,
}

impl QuoteReopen {
    const WINDOW: Duration = Duration::from_secs(5 * 60);

    pub(crate) fn deadline(&self) -> Instant {
        self.started + Self::WINDOW
    }

    /// Whether the offer may still be shown. A click checks again under the writer lock.
    pub(crate) fn current(&self, saved: &Settings, app: Option<&str>) -> bool {
        // Some monotonic clocks stop while the computer sleeps.
        self.app.as_deref() == app
            && self.started.elapsed() < Self::WINDOW
            && self.issued.elapsed().is_ok_and(|age| age < Self::WINDOW)
            && saved.device.ai_access_revision == self.revision
            && active(saved, app)
            && app.is_none_or(|id| search_enabled(saved, id))
            && scope(saved, app, &self.library) == self.remaining
    }

    /// Commit only the local handoff under the settings writer lock. Never
    /// edit settings or do slow Reader work inside `open`.
    pub(crate) fn open_if_current<T>(
        self,
        path: &Path,
        app: Option<&str>,
        library: &LibraryId,
        open: impl FnOnce() -> T,
    ) -> Option<T> {
        if &self.library != library {
            return None;
        }
        super::with_delivery_settings(path, |saved| self.current(saved?, app).then(open))
            .ok()
            .flatten()
    }
}

/// Use instead of `finish_attachment` only after successful quote verification.
/// Recheck remembered access with a read. For Once, take the post-consumption
/// scope from the same transaction that approved it.
pub fn finish_verified_quote(
    path: &Path,
    before: &Settings,
    app: Option<&str>,
    library: &LibraryId,
) -> Result<Option<QuoteReopen>, EngineError> {
    let grant = attachment(before, app, library).grant;
    if grant == Grant::Off || !active(before, app) || before.device.ai_access_revision.as_deref() == Some("") {
        return Ok(None);
    }
    let current = |saved: &Settings| {
        active(saved, app)
            && saved.device.ai_access_revision == before.device.ai_access_revision
            && same_attachment(before, saved, app, library)
    };
    let guard = |saved: &Settings| QuoteReopen {
        app: app.map(str::to_owned),
        library: library.clone(),
        revision: saved.device.ai_access_revision.clone(),
        remaining: scope(saved, app, library),
        started: Instant::now(),
        issued: SystemTime::now(),
    };
    if grant == Grant::Remember {
        // A read must not invalidate another verification of the same snapshot.
        let loaded = super::load_at_once(path);
        return Ok(loaded.cites().ok().filter(|saved| current(saved)).map(guard));
    }
    super::transaction(path, |saved| {
        if !current(saved) {
            return Ok::<_, EngineError>(None);
        }
        consume_once(saved, app, library);
        // A spent Once can look just like a missing settings file.
        if saved.device.ai_access_revision.is_none() {
            saved.device.ai_access_revision = Some(crate::library::identity::random_id()?);
        }
        Ok(Some(guard(saved)))
    })
    .map(|(_, guard)| guard)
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
            device.edit_ai_access();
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
        settings.device.edit_ai_access();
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
            grants.edits = None;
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
        settings.device.edit_ai_access();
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

    fn set_access(owner: &Owner, app: Option<&str>, library: &LibraryId, grant: Grant) {
        change_attachment(
            owner,
            app.map(str::to_owned),
            library.clone(),
            Some(grant),
            Actor::Settings,
        )
        .unwrap();
    }

    fn verified(path: &Path, app: Option<&str>, library: &LibraryId) -> QuoteReopen {
        finish_verified_quote(path, load(path).cites().unwrap(), app, library)
            .unwrap()
            .unwrap()
    }

    impl QuoteReopen {
        fn allows_open(self, path: &Path, app: Option<&str>, library: &LibraryId) -> bool {
            self.open_if_current(path, app, library, || ()).is_some()
        }
    }

    #[test]
    fn two_first_remembered_quotes_share_a_snapshot_without_writing_settings() {
        let local = tempfile::tempdir().unwrap();
        let path = local.path().join("settings.json");
        let library = LibraryId::new("invented-library").unwrap();
        let original = r#"{"attachment_text":["invented-library"]}"#;
        std::fs::write(&path, original).unwrap();
        let loaded = load(&path);
        let before = loaded.cites().unwrap();
        assert!(before.device.ai_access_revision.is_none());
        let finish = || finish_verified_quote(&path, before, None, &library).unwrap().unwrap();
        let guards = std::thread::scope(|scope| {
            let first = scope.spawn(finish);
            let second = scope.spawn(finish);
            [first.join().unwrap(), second.join().unwrap()]
        });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        assert!(!path.with_extension("json.bak").exists());
        assert!(!path.with_extension("json.lock").exists());
        for guard in guards {
            assert!(guard.allows_open(&path, None, &library));
        }
    }

    #[test]
    fn only_once_needs_the_settings_writer_to_answer_a_verified_quote() {
        let local = tempfile::tempdir().unwrap();
        let path = &local.path().join("settings.json");
        let remembered = LibraryId::new("remembered").unwrap();
        let once = LibraryId::new("once").unwrap();
        std::fs::write(
            path,
            r#"{"attachment_text":["remembered"],"attachment_text_once":["once"],"ai_access_revision":"saved"}"#,
        )
        .unwrap();
        let loaded = load(path);
        let before = loaded.cites().unwrap();
        let lock = path.with_extension("json.lock");
        std::fs::create_dir(&lock).unwrap();
        let guard = finish_verified_quote(path, before, None, &remembered).unwrap().unwrap();
        assert!(finish_verified_quote(path, before, None, &once).is_err());
        std::fs::remove_dir(lock).unwrap();
        assert!(guard.allows_open(path, None, &remembered));
        assert!(take_attachment_grant(path, None, &once).unwrap());
    }

    #[test]
    fn a_verified_quote_spends_once_and_only_the_winner_can_reopen() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        let app = Some("codex");
        set_access(&owner, None, &library, Grant::Remember);
        set_access(&owner, app, &library, Grant::Once);
        let loaded = load(path);
        let finish = || finish_verified_quote(path, loaded.cites().unwrap(), app, &library).unwrap();
        let guard = finish().unwrap();
        assert!(finish().is_none());
        assert!(!take_attachment_grant(path, app, &library).unwrap());
        assert!(guard.allows_open(path, app, &library));
        assert!(take_attachment_grant(path, None, &library).unwrap());
    }

    #[test]
    fn turning_off_already_spent_access_cancels_a_quote() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        for app in [None, Some("codex")] {
            set_access(&owner, app, &library, Grant::Once);
            let guard = verified(path, app, &library);
            assert!(!take_attachment_grant(path, app, &library).unwrap());
            set_access(&owner, app, &library, Grant::Off);
            assert!(!guard.allows_open(path, app, &library));
        }
        set_access(&owner, None, &library, Grant::Once);
        let guard = verified(path, None, &library);
        crate::settings::native::set_key(&owner, "attachment_text_once", serde_json::json!([])).unwrap();
        assert!(!guard.allows_open(path, None, &library));
    }

    #[test]
    fn a_remembered_quote_is_bound_to_one_app_library_and_five_minutes() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        let other = LibraryId::new("other-library").unwrap();
        let app = Some("codex");
        set_access(&owner, None, &library, Grant::Remember);
        let guard = || verified(path, app, &library);
        assert!(!guard().allows_open(path, Some("cursor"), &library));
        assert!(!guard().allows_open(path, app, &other));
        let mut expired = guard();
        expired.issued -= Duration::from_secs(300);
        assert!(!expired.allows_open(path, app, &library));
        let fresh = guard();
        crate::settings::native::set_key(&owner, "ai_log_queries", serde_json::json!(true)).unwrap();
        assert!(fresh.allows_open(path, app, &library));
        assert!(take_attachment_grant(path, app, &library).unwrap());
    }

    #[test]
    fn restoring_access_never_revives_a_quote_or_approves_a_stale_check() {
        use crate::settings::native::change_settings;
        use ibis_core::contract::settings::SettingsChangeRequest as Change;
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        let app = Some("codex");
        let set = |grant| set_access(&owner, None, &library, grant);
        set(Grant::Remember);
        let change = |request| {
            change_settings(request, &owner, None, |_, _| Ok(0)).unwrap();
        };
        let check = |edit: &dyn Fn()| {
            let loaded = load(path);
            let before = loaded.cites().unwrap();
            let guard = finish_verified_quote(path, before, app, &library).unwrap().unwrap();
            edit();
            assert!(!guard.allows_open(path, app, &library));
            assert!(finish_verified_quote(path, before, app, &library).unwrap().is_none());
            assert!(take_attachment_grant(path, app, &library).unwrap());
        };
        check(&|| {
            set(Grant::Off);
            set(Grant::Remember);
        });
        check(&|| {
            for paused in [true, false] {
                change(Change::PauseAi { paused });
            }
        });
        check(&|| {
            for enabled in [false, true] {
                change(Change::SetAiSearch {
                    app: "codex".into(),
                    enabled,
                });
            }
        });
        check(&|| {
            for connected in [false, true] {
                note_connection(path, "codex", connected, Actor::Settings).unwrap();
            }
        });
        check(&|| {
            for enabled in [true, false] {
                change(Change::SetOutsideFiles { enabled });
            }
        });
        check(&|| change(Change::ResetAll {}));
    }

    #[test]
    fn repairing_settings_cannot_revive_a_quote_from_the_backup() {
        let local = tempfile::tempdir().unwrap();
        let owner = Owner::open(local.path().join("settings.json"));
        let path = owner.path();
        let library = LibraryId::new("invented-library").unwrap();
        std::fs::write(path, r#"{"attachment_text":["invented-library"]}"#).unwrap();
        for _ in 0..2 {
            // Exercise both the initial revision and one saved by an earlier repair.
            let loaded = load(path);
            let before = loaded.cites().unwrap();
            let finish = || finish_verified_quote(path, before, None, &library).unwrap();
            let guard = finish().unwrap();
            owner.reset_all().unwrap();
            assert!(finish().is_none());
            std::fs::write(path, "{").unwrap();
            assert!(finish().is_none());
            let (_, plan) = crate::settings_backup::prepare(path.to_owned(), path.with_extension("json.bak")).unwrap();
            owner.restore(&plan).unwrap();
            assert!(take_attachment_grant(path, None, &library).unwrap());
            assert!(!guard.allows_open(path, None, &library));
            assert!(finish().is_none());
        }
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
