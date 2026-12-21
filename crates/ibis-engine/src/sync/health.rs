//! Sync Health projects journal evidence. Picking a folder never creates a journal.
use crate::events::Subscription;
use crate::settings::detail::{SettingsDetailResult as Page, SettingsDetailRow as Row, change};
use ibis_core::contract::events::Event;
use ibis_core::contract::settings::{SettingsChangeRequest, SettingsDetailAction as Effect, SettingsFilePurpose};
use ibis_core::contract::{EngineError, ErrorCode};
use ibis_os::sync::MutexExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak, mpsc};

fn say(id: &str) -> String {
    crate::catalogue::say(None, id, &[])
}

/// All times are observed locally in Unix seconds. None means no evidence.
#[derive(Default)]
pub struct Health {
    pub committed: Option<u64>,
    pub written: Option<u64>,
    pub first_failure: Option<u64>,
    /// Some (even empty) requires a new device identity. Review unsent work first.
    pub rejoin: Option<Vec<String>>,
    pub peers: Vec<Peer>,
    pub pending_changes: usize,
    pub pending_uploads: usize,
    pub waiting_for_zotero: usize,
    pub conflicts: Vec<AuthorConflict>,
    /// IDs and display names only. Unknown residency requires an explicit request.
    pub downloads: Vec<(String, String)>,
}

pub struct Peer {
    pub name: String,
    /// When this device verified the peer's last applied counter.
    pub acknowledged: Option<u64>,
    /// Oldest local change beyond that counter in this generation.
    pub pending_since: Option<u64>,
}

pub struct AuthorConflict {
    pub id: String,
    pub item: String,
    pub device: String,
    pub local: Vec<String>,
    pub remote: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Retry,
    Rejoin,
    Download(String),
    UseLocalAuthors(String),
    UsePeerAuthors(String),
}

#[derive(Default)]
pub struct Review(Mutex<State>);

#[derive(Default)]
struct State {
    current: Option<Snapshot>,
    desktops: Vec<Weak<Subscription>>,
}

struct Snapshot {
    facts: Health,
    revision: String,
    choices: Vec<Decision>,
    send: Option<mpsc::Sender<Decision>>,
}

impl State {
    fn event(&self) -> Event {
        Event::SyncAttention {
            needed: self.current.as_ref().is_some_and(|s| {
                let h = &s.facts;
                h.first_failure.is_some() || h.rejoin.is_some() || !h.conflicts.is_empty()
            }),
        }
    }

    fn replace(&mut self, current: Option<Snapshot>) {
        self.current = current;
        let event = self.event();
        self.desktops.retain(|weak| {
            let Some(desktop) = weak.upgrade() else { return false };
            desktop.view(event.clone());
            true
        });
    }
}

impl Review {
    /// A single choice belongs to this exact revision. The journal must check
    /// its heads before acting and publish fresh evidence even on failure.
    pub fn publish(&self, facts: Health) -> Result<mpsc::Receiver<Decision>, EngineError> {
        let (send, receive) = mpsc::channel();
        let revision = getrandom::u64().map_err(|_| ErrorCode::Internal)?.to_string();
        self.0.recover_lock().replace(Some(Snapshot {
            facts,
            revision,
            choices: vec![],
            send: Some(send),
        }));
        Ok(receive)
    }

    pub fn clear(&self) {
        self.0.recover_lock().replace(None);
    }

    pub(crate) fn listen(&self, desktop: &Arc<Subscription>) {
        let mut state = self.0.recover_lock();
        state.desktops.retain(|d| d.strong_count() > 0);
        state.desktops.push(Arc::downgrade(desktop));
        if state.current.is_some() {
            desktop.view(state.event());
        }
    }

    pub(crate) fn choose(&self, ticket: &str) -> Result<(), EngineError> {
        let (revision, index) = ticket.split_once('/').ok_or(ErrorCode::BadInput)?;
        let index = index.parse::<usize>().map_err(|_| ErrorCode::BadInput)?;
        let mut state = self.0.recover_lock();
        let snapshot = state
            .current
            .as_mut()
            .filter(|s| s.revision == revision && index < s.choices.len())
            .ok_or(ErrorCode::BadInput)?;
        let send = snapshot.send.take().ok_or(ErrorCode::BadInput)?;
        send.send(snapshot.choices.swap_remove(index))
            .map_err(|_| ErrorCode::SourceUnavailable)?;
        Ok(())
    }

    pub(crate) fn page(&self, folder: Option<String>, settings: &str) -> Page {
        let mut state = self.0.recover_lock();
        if let Some(s) = state.current.as_mut() {
            s.choices.clear();
            let mut rows = s.facts.rows(crate::settings::folder::now(), |row, label, decision| {
                if s.send.is_none() {
                    return row;
                }
                let ticket = format!("{}/{}", s.revision, s.choices.len());
                s.choices.push(decision);
                row.button(label, change(SettingsChangeRequest::ReviewSync { ticket }))
            });
            if s.send.is_none() {
                rows.insert(0, Row::new("working", say("sync-working")));
            }
            rows.push(Row::new("retention", say("sync-retention")));
            return Page::new("settings-library-sync", rows);
        }
        drop(state);
        review(folder, settings)
    }
}

fn progress(id: &str, label: String, time: Option<u64>, missing: &str) -> Row {
    let mut row = Row::new(id, label);
    row.timestamp = time;
    if time.is_none() {
        row.value = Some(say(missing));
    }
    row
}

impl Health {
    fn rows(&self, now: u64, mut action: impl FnMut(Row, &'static str, Decision) -> Row) -> Vec<Row> {
        let mut rows = vec![
            progress("commit", say("sync-local"), self.committed, "sync-no-commit"),
            progress(
                "write",
                say("sync-written"),
                self.written.filter(|_| self.rejoin.is_none()),
                "sync-no-write",
            ),
            Row::new("pending", say("sync-pending")).value(self.pending_changes.to_string()),
            Row::new("uploads", say("sync-uploads")).value(self.pending_uploads.to_string()),
            Row::new("zotero", say("sync-zotero")).value(self.waiting_for_zotero.to_string()),
        ];
        if self.rejoin.is_some() || self.peers.is_empty() {
            rows.push(Row::new("receipt", say("sync-confirmed")).value(say("sync-no-confirmation")));
        }
        if let Some(unsent) = &self.rejoin {
            let row = Row::new("rejoin", say("sync-unsent"))
                .help(say("sync-rejoin-review"))
                .value(unsent.join("\n"));
            rows.insert(0, action(row, "sync-rejoin", Decision::Rejoin));
            return rows;
        }
        if let Some(since) = self.first_failure {
            let mut row = Row::new("stalled", say("sync-stalled-since"));
            row.timestamp = Some(since);
            rows.insert(0, action(row, "project-check-retry", Decision::Retry));
        }
        for (i, peer) in self.peers.iter().enumerate() {
            let label = |id| crate::catalogue::say(None, id, &[("device", &peer.name)]);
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
        rows.push(Row::new("conflicts", say("sync-conflicts")).value(self.conflicts.len().to_string()));
        for conflict in &self.conflicts {
            let id = &conflict.id;
            let title = crate::catalogue::say(None, "sync-authors", &[("item", &conflict.item)]);
            for (side, source, authors, decision) in [
                (
                    "local",
                    say("sync-local-version"),
                    &conflict.local,
                    Decision::UseLocalAuthors(id.clone()),
                ),
                (
                    "peer",
                    conflict.device.clone(),
                    &conflict.remote,
                    Decision::UsePeerAuthors(id.clone()),
                ),
            ] {
                let row =
                    Row::new(&format!("authors-{id}-{side}"), format!("{title} · {source}")).value(authors.join("\n"));
                rows.push(action(row, "sync-use-authors", decision));
            }
        }
        for (id, name) in &self.downloads {
            let row = Row::new(&format!("download-{id}"), name).help(say("sync-unknown"));
            rows.push(action(row, "sync-download", Decision::Download(id.clone())));
        }
        rows
    }
}

fn review(folder: Option<String>, settings: &str) -> Page {
    let mut status = Row::new("sync", say("sync-offline")).help(say("sync-history"));
    let mut rows = vec![];
    let mut choose = "sync-review-folder";
    if let Some(folder) = folder {
        let path = PathBuf::from(&folder);
        let settings = PathBuf::from(settings);
        let message = ibis_sources::inspect_io(move || inspect(&path, &settings)).unwrap_or("sync-local-copy");
        let mut row = Row::new("folder", say(message)).value(folder);
        if message == "sync-local-copy" {
            choose = "sync-choose-local";
            row = row.button("project-check-retry", Effect::Refresh {});
        }
        rows.push(row);
    }
    status = status.main_button(
        choose,
        Effect::PickFile {
            purpose: SettingsFilePurpose::SyncFolder,
        },
    );
    rows.insert(0, status);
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

    fn report() -> Health {
        Health {
            committed: Some(10),
            written: Some(11),
            first_failure: Some(12),
            pending_uploads: 2,
            downloads: vec![("doc".into(), "Private draft.pdf".into())],
            conflicts: vec![AuthorConflict {
                id: "paper".into(),
                item: "Invented title".into(),
                device: "Finch".into(),
                local: vec!["River".into(), "Brook".into()],
                remote: vec!["Brook".into(), "River".into()],
            }],
            ..Default::default()
        }
    }

    fn choice(page: &Page, id: &str) -> SettingsChangeRequest {
        use ibis_core::contract::settings::SettingsDetailControl::Button;
        let row = page.groups[0].rows.iter().find(|row| row.id == id).unwrap();
        let [
            Button {
                action: Effect::Change { request, .. },
                ..
            },
        ] = row.controls.as_slice()
        else {
            panic!("missing single action for {id}")
        };
        request.clone()
    }

    #[test]
    fn decisions_belong_to_one_revision_and_never_imply_success() {
        use crate::settings::{Owner, native::change_settings};
        let root = tempfile::tempdir().unwrap();
        let owner = Owner::open(root.path().join("settings.json"));
        let submit = |request| change_settings(request, &owner, None, |_, _| unreachable!());
        let page = || owner.sync.page(None, owner.path().to_str().unwrap());
        let old = owner.sync.publish(report()).unwrap();
        let stale = choice(&page(), "authors-paper-peer");
        for (id, decision) in [
            ("authors-paper-local", Decision::UseLocalAuthors("paper".into())),
            ("authors-paper-peer", Decision::UsePeerAuthors("paper".into())),
            ("download-doc", Decision::Download("doc".into())),
            ("stalled", Decision::Retry),
            ("rejoin", Decision::Rejoin),
        ] {
            let mut facts = report();
            if decision == Decision::Rejoin {
                facts.rejoin = Some(vec!["Unsent revision".into()]);
            }
            let decisions = owner.sync.publish(facts).unwrap();
            let review = page();
            let rows = &review.groups[0].rows;
            if decision == Decision::Rejoin {
                assert_eq!(rows.iter().filter(|r| !r.controls.is_empty()).count(), 1);
                assert_eq!(rows[0].value.as_deref(), Some("Unsent revision"));
            } else {
                let value = |id| rows.iter().find(|r| r.id == id).unwrap().value.as_deref();
                assert_eq!(value("authors-paper-local"), Some("River\nBrook"));
                assert_eq!(value("authors-paper-peer"), Some("Brook\nRiver"));
                assert_eq!(value("uploads"), Some("2"));
            }
            assert!(submit(stale.clone()).is_err());
            assert!(decisions.try_recv().is_err());
            let request = choice(&review, id);
            submit(request.clone()).unwrap();
            assert_eq!(decisions.try_recv().unwrap(), decision);
            assert!(submit(request).is_err());
            assert!(page().groups[0].rows.iter().all(|r| r.controls.is_empty()));
        }
        assert!(old.try_recv().is_err());
    }

    #[test]
    fn desktop_alerts_are_redacted_and_review_survives_without_a_listener() {
        let feed = crate::events::Feed::default();
        let desktop = Arc::new(feed.subscribe(None, || {}).unwrap());
        let other = feed.subscribe(None, || {}).unwrap();
        let review = Review::default();
        review.listen(&desktop);
        let mut facts = report();
        facts.first_failure = None;
        facts.conflicts.clear();
        let _quiet = review.publish(facts).unwrap();
        assert!(matches!(
            desktop.drain()[0].event,
            Event::SyncAttention { needed: false }
        ));
        let _pending = review.publish(report()).unwrap();
        assert_eq!(
            serde_json::to_value(&desktop.drain()[0].event).unwrap(),
            serde_json::json!({"kind":"sync-attention","needed":true})
        );
        assert!(other.drain().is_empty());
        drop(desktop);
        let _ = choice(&review.page(None, ""), "authors-paper-local");
        review.clear();
        assert!(review.page(None, "").groups[0].rows.iter().all(|r| r.id != "conflicts"));
    }

    #[test]
    fn offline_review_only_offers_actions_that_can_help() {
        let root = tempfile::tempdir().unwrap();
        let settings = root.path().join("Private/settings.json");
        let settings = settings.to_str().unwrap();
        let page = review(None, settings);
        assert_eq!(page.groups[0].rows.len(), 1, "no empty progress dashboard when off");
        let invalid = review(Some(root.path().display().to_string()), settings);
        assert!(
            invalid.groups[0].rows[1].controls.is_empty(),
            "refresh cannot fix overlap"
        );
    }

    #[test]
    fn publication_does_not_acknowledge_a_peer_or_clear_an_outage() {
        let peers = vec![
            Peer {
                name: "Atlas".into(),
                acknowledged: Some(19),
                pending_since: Some(20),
            },
            Peer {
                name: "Finch".into(),
                acknowledged: None,
                pending_since: None,
            },
        ];
        let mut health = Health {
            committed: Some(20),
            written: Some(21),
            peers,
            first_failure: Some(22),
            ..Default::default()
        };
        let times = |health: &Health, now| {
            health
                .rows(now, |row, _, _| row)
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
        health.rejoin = Some(vec![]);
        let rejoin = times(&health, 100_000);
        assert!(rejoin.contains_key("rejoin"));
        assert_eq!(rejoin["write"], None, "a previous generation's write is stale");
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
        assert!(!rows.iter().any(|row| row.id == "receipt"));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "retained");
        assert_eq!(folder.read_dir().unwrap().count(), 1);
        assert!(!settings.exists());
    }
}
