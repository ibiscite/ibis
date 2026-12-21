//! Sync folder review. A picked path grants no persistent access. In
//! particular, neither a settings backup nor a directory timestamp is a
//! receipt for a library change.
use crate::settings::detail::{SettingsDetailResult as Page, SettingsDetailRow as Row};
use ibis_core::contract::settings::{SettingsDetailAction as Effect, SettingsFilePurpose};
use std::path::{Path, PathBuf};

fn say(id: &str) -> String {
    crate::catalogue::say(None, id, &[])
}

/// Times are Unix seconds supplied by the local journal. The folder's
/// modification time and the peer's wall clock are never used.
#[derive(Default)]
pub(crate) struct Health<'a> {
    pub committed: Option<u64>,
    pub written: Option<u64>,
    pub first_failure: Option<u64>,
    pub needs_rejoin: bool,
    pub peers: &'a [Peer<'a>],
}

pub(crate) struct Peer<'a> {
    pub name: &'a str,
    /// When this device verified the peer's last applied counter.
    pub acknowledged: Option<u64>,
    /// Oldest local change beyond that counter in this generation.
    pub pending_since: Option<u64>,
}

fn progress(id: &str, label: String, time: Option<u64>, missing: &str) -> Row {
    let mut row = Row::new(id, label);
    if let Some(time) = time {
        row.timestamp = Some(time);
    } else {
        row.value = Some(say(missing));
    }
    row
}

impl Health<'_> {
    fn rows(&self, now: u64) -> Vec<Row> {
        let mut rows = Vec::new();
        if self.needs_rejoin {
            rows.push(Row::new("rejoin", say("sync-rejoin")).help(say("sync-rejoin-review")));
        }
        if let Some(since) = self.first_failure {
            let mut row = Row::new("stalled", say("sync-stalled-since"));
            row.timestamp = Some(since);
            rows.push(row);
        }
        rows.push(progress("commit", say("sync-local"), self.committed, "sync-no-commit"));
        rows.push(progress("write", say("sync-written"), self.written, "sync-no-write"));
        // A receipt from the previous generation cannot confirm current edits.
        if self.needs_rejoin || self.peers.is_empty() {
            rows.push(Row::new("receipt", say("sync-confirmed")).value(say("sync-no-confirmation")));
            return rows;
        }
        for (i, peer) in self.peers.iter().enumerate() {
            let label = |id| crate::catalogue::say(None, id, &[("device", peer.name)]);
            rows.push(progress(
                &format!("peer-{i}"),
                label("sync-confirmation-from"),
                peer.acknowledged,
                "sync-no-confirmation",
            ));
            if let Some(since) = peer.pending_since.filter(|since| now.saturating_sub(*since) >= 86_400) {
                let mut row = Row::new(&format!("waiting-{i}"), label("sync-unconfirmed-since"));
                row.timestamp = Some(since);
                rows.push(row);
            }
        }
        rows
    }
}

pub(crate) fn review(folder: Option<String>, settings: &str) -> Page {
    let mut rows = vec![
        Row::new("sync", say("sync-offline"))
            .help(say("sync-history"))
            .main_button(
                "sync-review-folder",
                Effect::PickFile {
                    purpose: SettingsFilePurpose::SyncFolder,
                },
            ),
    ];
    if let Some(folder) = folder {
        let path = PathBuf::from(&folder);
        let settings = PathBuf::from(settings);
        let message = ibis_sources::inspect_io(move || inspect(&path, &settings)).unwrap_or("sync-local-copy");
        rows.push(
            Row::new("folder", say(message))
                .value(folder)
                .button("settings-detail-refresh", Effect::Refresh {}),
        );
    }
    // No journal in this build. Unknown times stay empty even after a successful probe.
    rows.extend(Health::default().rows(crate::settings::folder::now()));
    Page::new("settings-library-sync", rows)
}

// Inspect only directory metadata. Never open a provider file to find out
// whether it has been downloaded. A local directory says nothing about its children.
fn inspect(folder: &Path, settings: &Path) -> &'static str {
    if !folder.is_absolute()
        || folder.parent().is_none()
        || folder.components().any(|part| part == std::path::Component::ParentDir)
    {
        return "sync-separate";
    }
    if settings
        .parent()
        .is_some_and(|private| private.starts_with(folder) || folder.starts_with(private))
    {
        return "sync-separate";
    }
    if !folder
        .symlink_metadata()
        .is_ok_and(|m| m.is_dir() && ibis_os::checked_file::resident(&m))
    {
        return "sync-local-copy";
    }
    match crate::settings::folder::file(folder).symlink_metadata() {
        Ok(_) => "sync-separate",
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "sync-folder-available",
        Err(_) => "sync-local-copy",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_does_not_acknowledge_a_peer_or_clear_an_outage() {
        let peers = [
            Peer {
                name: "Atlas",
                acknowledged: Some(19),
                pending_since: Some(20),
            },
            Peer {
                name: "Finch",
                acknowledged: None,
                pending_since: None,
            },
        ];
        let mut health = Health {
            committed: Some(20),
            written: Some(21),
            peers: &peers,
            first_failure: Some(22),
            needs_rejoin: false,
        };
        let times = |health: &Health, now| {
            health
                .rows(now)
                .into_iter()
                .map(|row| (row.id, row.timestamp))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let before = times(&health, 20 + 86_399);
        assert_eq!(before["commit"], Some(20));
        assert_eq!(before["write"], Some(21));
        assert_eq!(before["peer-0"], Some(19));
        assert_eq!(before["peer-1"], None);
        assert!(!before.contains_key("waiting-0"));
        let late = times(&health, 20 + 86_400);
        assert_eq!(late["waiting-0"], Some(20));
        assert_eq!(late["stalled"], Some(22));
        health.needs_rejoin = true;
        let rejoin = times(&health, 100_000);
        assert!(rejoin.contains_key("rejoin"));
        assert!(!rejoin.contains_key("peer-0"));
        assert_eq!(rejoin["receipt"], None);
    }

    #[test]
    fn reviewing_a_folder_neither_publishes_nor_confirms_anything() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("Atlas");
        let settings = root.path().join("Private/settings.json");
        assert_eq!(inspect(&folder, &settings), "sync-local-copy");
        assert_eq!(inspect(root.path(), &settings), "sync-separate");
        std::fs::create_dir(&folder).unwrap();
        assert_eq!(inspect(&folder, &settings), "sync-folder-available");
        let backup = crate::settings::folder::file(&folder);
        std::fs::write(&backup, "retained").unwrap();
        assert_eq!(inspect(&folder, &settings), "sync-separate");
        let page = review(Some(folder.display().to_string()), settings.to_str().unwrap());
        let rows = &page.groups[0].rows;
        assert!(rows.iter().all(|row| row.timestamp.is_none()));
        assert_eq!(rows.last().unwrap().value.as_deref(), Some("No verified receipt"));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "retained");
        assert_eq!(folder.read_dir().unwrap().count(), 1);
        assert!(!settings.exists());
    }
}
