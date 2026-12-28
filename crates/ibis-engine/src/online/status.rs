//! What online checks last found, kept beside the settings for a while so
//! search, `check` and packs can show it without going online. Only the
//! online methods write it; it holds DOIs, links and what services said
//! about them, never library text.
use super::{LinkStatus, RetractionStatus, WorkUpdate};
pub(crate) use crate::service::now_secs as now;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const FILE: &str = "online-status.json";
const DAY: u64 = 24 * 60 * 60;
/// How long a retraction or open-access answer is trusted.
pub(crate) const DOI_TTL: u64 = 30 * DAY;
/// How long a link check is trusted.
pub(crate) const LINK_TTL: u64 = 7 * DAY;
/// The most DOIs or links kept; the oldest go first.
const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DoiStatus {
    /// Seconds since 1970 when Crossref was asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraction_checked: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retraction: Option<RetractionStatus>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub updates: Vec<WorkUpdate>,
    /// When Retraction Watch says the work was withdrawn, as Crossref gives it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawn: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_access_checked: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_access: Option<super::OpenAccess>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct LinkRecord {
    /// Seconds since 1970 when the link was checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<LinkStatus>,
    /// The Wayback snapshot found or saved, and the day it was captured.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_date: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Status {
    #[serde(default)]
    pub dois: BTreeMap<String, DoiStatus>,
    #[serde(default)]
    pub links: BTreeMap<String, LinkRecord>,
    #[serde(default)]
    pub review_position: BTreeMap<String, (u64, usize)>,
}

/// Whether `checked` is recent enough for `ttl`.
pub(crate) fn fresh(checked: Option<u64>, ttl: u64) -> bool {
    checked.is_some_and(|checked| now().saturating_sub(checked) < ttl)
}

fn path(settings: &Path) -> Option<PathBuf> {
    Some(settings.parent()?.join(FILE))
}

/// The file last read, when it changed, and what it held.
type Memo = Option<(PathBuf, Option<SystemTime>, Arc<Status>)>;

static MEMO: Mutex<Memo> = Mutex::new(None);

/// The kept status, read again only when the file changed.
pub(crate) fn read(settings: &Path) -> Arc<Status> {
    let Some(file) = path(settings) else {
        return Arc::default();
    };
    let modified = std::fs::metadata(&file).and_then(|meta| meta.modified()).ok();
    let mut memo = MEMO.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((held, when, status)) = memo.as_ref()
        && *held == file
        && *when == modified
    {
        return status.clone();
    }
    let mut status: Status = std::fs::read(&file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    // A cache file can change outside Ibis. Only expose matching replay links
    // to Open Archived Copy, source packs and citations.
    for (page, entry) in &mut status.links {
        let capture = entry
            .snapshot_url
            .as_deref()
            .and_then(|url| super::lookup_wayback::Capture::for_page(url, page));
        (entry.snapshot_url, entry.snapshot_date) = capture.map(|c| (c.snapshot.into(), c.date.to_string())).unzip();
    }
    let status = Arc::new(status);
    *memo = Some((file, modified, status.clone()));
    status
}

/// Change the kept status. A failed write loses only this cache.
pub(crate) fn update(settings: &Path, change: impl FnOnce(&mut Status)) {
    let Some(file) = path(settings) else { return };
    let mut status = (*read(settings)).clone();
    change(&mut status);
    trim(&mut status.dois, |entry| {
        entry.retraction_checked.max(entry.open_access_checked)
    });
    trim(&mut status.links, |entry| entry.checked);
    trim(&mut status.review_position, |entry| Some(entry.0));
    if let Ok(bytes) = serde_json::to_vec(&status)
        && let Ok(atomic) = ibis_os::atomic_file::AtomicFile::new(&file, &bytes)
        && atomic.replace().is_ok()
    {
        let modified = std::fs::metadata(&file).and_then(|meta| meta.modified()).ok();
        *MEMO.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((file, modified, Arc::new(status)));
    }
}

fn trim<T>(entries: &mut BTreeMap<String, T>, checked: impl Fn(&T) -> Option<u64>) {
    if entries.len() <= MAX_ENTRIES {
        return;
    }
    let mut ages: Vec<(Option<u64>, String)> = entries
        .iter()
        .map(|(key, entry)| (checked(entry), key.clone()))
        .collect();
    ages.sort();
    for (_, key) in ages.into_iter().take(entries.len() - MAX_ENTRIES) {
        entries.remove(&key);
    }
}

/// Crossref's updates to `doi`, if checked within [`DOI_TTL`].
pub(crate) fn updates(status: &Status, doi: &str) -> Option<Vec<WorkUpdate>> {
    let entry = status.dois.get(&doi.to_lowercase())?;
    fresh(entry.retraction_checked, DOI_TTL).then(|| entry.updates.clone())
}

/// The kept Crossref check of `doi`, if made within [`DOI_TTL`].
pub(crate) fn retraction<'a>(status: &'a Status, doi: &str) -> Option<&'a DoiStatus> {
    let entry = status.dois.get(&doi.to_lowercase())?;
    fresh(entry.retraction_checked, DOI_TTL).then_some(entry)
}

/// Whether the last recent check of `url` found it dead.
pub(crate) fn dead(status: &Status, url: &str) -> bool {
    dead_link(status, url).is_some()
}

/// The kept check of `url`, when the last recent one found it dead.
pub(crate) fn dead_link<'a>(status: &'a Status, url: &str) -> Option<&'a LinkRecord> {
    let url = super::http::link(url).ok()?;
    status
        .links
        .get(url.as_str())
        .filter(|entry| entry.status == Some(LinkStatus::Dead) && fresh(entry.checked, LINK_TTL))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cached_snapshot_cannot_redirect_another_pages_open_action() {
        let folder = tempfile::tempdir().unwrap();
        let url = "https://atlas.example/web";
        std::fs::write(
            folder.path().join(FILE),
            serde_json::json!({"links":{(url):{
                "checked": now(), "status":"dead", "snapshot_date":"2025-01-02",
                "snapshot_url":"https://web.archive.org/web/20250102030405/https://atlas.example/other"
            }}})
            .to_string(),
        )
        .unwrap();
        let status = read(&folder.path().join("settings.json"));
        let entry = dead_link(&status, url).unwrap();
        assert!(entry.snapshot_url.is_none() && entry.snapshot_date.is_none());
    }

    #[test]
    fn a_status_is_kept_beside_the_settings_and_expires() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("settings.json");
        let update = WorkUpdate {
            kind: super::super::UpdateKind::Retracted,
            is_notice: false,
            related_doi: Some("10.5555/notice".into()),
        };
        super::update(&settings, |status| {
            status.dois.insert(
                "10.5555/lanterns".into(),
                DoiStatus {
                    retraction_checked: Some(now()),
                    retraction: Some(RetractionStatus::UpdatesListed),
                    updates: vec![update.clone()],
                    ..DoiStatus::default()
                },
            );
        });
        assert_eq!(updates(&read(&settings), "10.5555/LANTERNS"), Some(vec![update]));
        super::update(&settings, |status| {
            status.dois.get_mut("10.5555/lanterns").unwrap().retraction_checked = Some(now() - DOI_TTL - 1);
        });
        assert_eq!(updates(&read(&settings), "10.5555/lanterns"), None);
    }
}
