use super::*;

type SaveBarrier = (PathBuf, std::sync::mpsc::SyncSender<()>, std::sync::mpsc::Receiver<()>);
static SAVE_BARRIER: Mutex<Option<SaveBarrier>> = Mutex::new(None);
pub(super) fn before_save(path: Option<&std::path::Path>) {
    let mut barrier = SAVE_BARRIER.recover_lock();
    if barrier
        .as_ref()
        .is_some_and(|(expected, _, _)| Some(expected.as_path()) == path)
    {
        let (_, entered, release) = barrier.take().unwrap_or_else(|| panic!("a save barrier"));
        drop(barrier);
        entered.send(()).unwrap_or_else(|e| panic!("{e:?}"));
        release.recv().unwrap_or_else(|e| panic!("{e:?}"));
    }
}

#[test]
fn stalled_storage_does_not_hold_enter_and_forget_wins_after_restart() -> Result<(), Box<dyn std::error::Error>> {
    use std::{sync::mpsc, time::Duration};
    let (dir, history) = history();
    let path = saved(&history);
    let history = Arc::new(history);
    let epoch = history.lock().epoch();
    let (entered, waiting) = mpsc::sync_channel(1);
    let (release, blocked) = mpsc::sync_channel(1);
    *SAVE_BARRIER.recover_lock() = Some((path.clone(), entered, blocked));
    let (returned, copied) = mpsc::sync_channel(1);
    let worker = Arc::clone(&history);
    let old = Arc::clone(&epoch);
    let copy = std::thread::spawn(move || {
        // This is called only after the clipboard has accepted the citation.
        worker.record(&old, Some("invented.writer"), None, &[item("a")], None);
        returned
            .send("copied; ready for delivery")
            .unwrap_or_else(|e| panic!("{e:?}"));
    });
    waiting.recv_timeout(Duration::from_secs(3))?;
    let delivered = copied.recv_timeout(Duration::from_secs(3));
    let forgetting = delivered.as_ref().ok().map(|_| {
        assert_eq!(history.lock().ids(Some("invented.writer")), [item("a")]);
        history.record(&epoch, Some("invented.writer"), None, &[item("newer")], None);
        assert_eq!(history.lock().ids(Some("invented.writer")), [item("newer"), item("a")]);
        let history = Arc::clone(&history);
        std::thread::spawn(move || history.forget())
    });
    // Observe the visible clear while the old disk write is still stalled.
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while delivered.is_ok() && history.lock().has_history() && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    let cleared_while_stalled = delivered.is_ok() && !history.lock().has_history();
    if delivered.is_ok() {
        history.record(&epoch, Some("invented.writer"), None, &[item("delayed")], None);
    }
    // Always release the worker, including on the old blocking implementation.
    release.send(())?;
    copy.join().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(delivered?, "copied; ready for delivery", "Enter must not wait for disk");
    forgetting
        .ok_or("Forget started")?
        .join()
        .unwrap_or_else(|e| panic!("{e:?}"))?;
    assert!(
        cleared_while_stalled,
        "Forget removes visible history without waiting for disk"
    );
    history.flush()?;
    assert!(!List::open(path, true).has_history(), "Forget survives reopening");
    drop(dir);
    Ok(())
}

fn item(key: &str) -> ItemRef {
    ItemRef {
        library: ibis_core::contract::LibraryId::new("invented").unwrap_or_else(|error| panic!("{error}")),
        key: key.into(),
    }
}
fn history() -> (tempfile::TempDir, SessionReferences) {
    let dir = tempfile::tempdir().unwrap_or_else(|error| panic!("{error}"));
    let history = SessionReferences::default();
    *history.lock() = List::open(dir.path().join("recents.json"), true);
    (dir, history)
}
fn saved(history: &SessionReferences) -> PathBuf {
    history
        .lock()
        .path
        .clone()
        .unwrap_or_else(|| panic!("a persistent store"))
}
#[test]
fn citing_beyond_the_recent_list_limit_still_supersedes_an_older_version() -> Result<(), Box<dyn std::error::Error>> {
    let (_dir, history) = history();
    let epoch = history.lock().epoch();
    let path = saved(&history);
    let capture = CitationCapture {
        repeat: None,
        revisions: vec![CitedVersion {
            item: item("tides"),
            identity: Fingerprint::of_bytes(b"tides"),
            revision: crate::Revision {
                version: Some("1.2".into()),
                ..Default::default()
            },
            at_ms: 1,
        }],
    };
    history.record(&epoch, Some("first"), None, &[item("tides")], Some(capture));
    history.flush()?;
    assert_eq!(List::open(path.clone(), true).groups()[0].revisions.len(), 1);
    let mut items: Vec<_> = (0..MAX_RECENT).map(|index| item(&format!("book-{index}"))).collect();
    items.push(item("tides"));
    history.record(&epoch, Some("second"), None, &items, None);
    assert!(history.lock().groups().iter().all(|group| group.revisions.is_empty()));
    history.flush()?;
    let reopened = List::open(path, true);
    assert_eq!(reopened.groups()[0].items.len(), MAX_RECENT);
    assert!(reopened.groups().iter().all(|group| group.revisions.is_empty()));
    Ok(())
}

#[test]
fn app_isolation_after_restart() {
    let (_dir, history) = history();
    let epoch = history.lock().epoch();
    let document = PickerHistoryDocument {
        name: "Invented Draft.md".into(),
        identity: "a".repeat(64),
    };
    history.record(
        &epoch,
        Some("invented.writer"),
        Some(&document),
        &[item("a"), item("b")],
        None,
    );
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(&epoch, Some("invented.editor"), None, &[item("b")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(&epoch, None, None, &[item("unknown")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(
        &epoch,
        Some("invented.writer"),
        Some(&document),
        &[item("b"), item("b")],
        None,
    );
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    let reopened = List::open(saved(&history), true);
    assert_eq!(reopened.ids(Some("invented.writer")), [item("b"), item("a")]);
    assert_eq!(reopened.ids(Some("invented.editor")), [item("b")]);
    assert!(reopened.ids(None).is_empty());
    assert_eq!(reopened.groups()[0].document.as_ref(), Some(&document));
    assert!(reopened.groups()[1].document.is_none());
}
#[test]
fn forget_and_disable_retire_delayed_writes_without_replaying_on_enable() {
    let (_dir, history) = history();
    let old = history.lock().epoch();
    history.record(&old, Some("invented.writer"), None, &[item("a")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.forget().unwrap_or_else(|error| panic!("{error}"));
    history.record(&old, Some("invented.writer"), None, &[item("delayed")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    let old = history.lock().epoch();
    history.set_enabled(false).unwrap_or_else(|error| panic!("{error}"));
    let current = history.lock().epoch();
    history.record(&current, Some("invented.writer"), None, &[item("while-off")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    history.set_enabled(true).unwrap_or_else(|error| panic!("{error}"));
    history.record(&old, Some("invented.writer"), None, &[item("delayed")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    let current = history.lock().epoch();
    history.record(&current, Some("invented.writer"), None, &[item("fresh")], None);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(history.lock().ids(Some("invented.writer")), [item("fresh")]);
    history.set_enabled(false).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!history.lock().has_history());
    assert!(!List::open(saved(&history), true).has_history());
}

#[test]
fn recents_resolve_only_current_records_after_changes_deletion_and_source_close()
-> Result<(), Box<dyn std::error::Error>> {
    use crate::{Cancellation, Engine, Method};
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invented.bib");
    std::fs::write(
        &path,
        "@book{a,title={Old invented title}}\n@book{b,title={Deleted invented title}}",
    )
    .map_err(|_| "libraries")?;
    let engine = Engine::new().map_err(|_| "engine")?.without_file_watches();
    engine
        .dispatch(
            Method::Libraries,
            &serde_json::json!({"action":"open-file","path":path}),
            &Cancellation::default(),
        )
        .map_err(|_| "libraries")?;
    let snapshot = engine.snapshot().map_err(|_| "snapshot")?;
    let ids: Vec<_> = snapshot
        .objects()
        .iter()
        .map(|object| object.object.id().clone())
        .collect();
    assert_eq!(resolve(&snapshot, &ids, false).len(), 2);
    std::fs::write(&path, "@book{a,title={Current invented title}}")?;
    engine
        .dispatch(
            Method::Libraries,
            &serde_json::json!({"action":"reload"}),
            &Cancellation::default(),
        )
        .map_err(|_| "libraries")?;
    let snapshot = engine.snapshot().map_err(|_| "snapshot")?;
    let picked = resolve(&snapshot, &ids, false);
    assert_eq!(picked.len(), 1);
    assert!(
        ids.contains(picked[0].0.object.id()),
        "the surviving record keeps its identity"
    );
    assert!(matches!(&picked[0].0.object, LibraryObject::Record(record)
        if record.summary().title.as_deref() == Some("Current invented title")));
    let empty = Engine::new()
        .map_err(|_| "engine")?
        .snapshot()
        .map_err(|_| "snapshot")?;
    assert!(resolve(&empty, &ids, true).is_empty());
    Ok(())
}
#[test]
fn two_engines_keep_each_others_history() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, first) = history();
    let second = SessionReferences::default();
    *second.lock() = List::open(dir.path().join("recents.json"), true);
    let (one, two) = (first.lock().epoch(), second.lock().epoch());
    first.record(&one, Some("invented.writer"), None, &[item("a")], None);
    first.flush()?;
    // The second engine read the file before the first wrote to it.
    second.record(&two, Some("invented.editor"), None, &[item("b")], None);
    second.flush()?;
    second.record(&two, Some("invented.writer"), None, &[item("d")], None);
    second.flush()?;
    first.record(&one, Some("invented.writer"), None, &[item("c")], None);
    first.flush()?;
    let reopened = List::open(dir.path().join("recents.json"), true);
    assert_eq!(reopened.ids(Some("invented.writer")), [item("c"), item("d"), item("a")]);
    assert_eq!(reopened.ids(Some("invented.editor")), [item("b")]);
    // A failed clear or a late receipt from the first engine cannot erase or add to the new history.
    let path = saved(&first);
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(first.forget().is_err());
    fs::remove_dir(&path)?;
    second.forget()?;
    assert!(!List::open(path.clone(), true).has_history());
    let fresh = second.lock().epoch();
    second.record(&fresh, Some("invented.writer"), None, &[item("new")], None);
    second.flush()?;
    first.flush()?;
    first.record(&one, Some("invented.writer"), None, &[item("late")], None);
    first.flush()?;
    assert_eq!(first.lock().ids(Some("invented.writer")), [item("new")]);
    assert_eq!(List::open(path, true).ids(Some("invented.writer")), [item("new")]);
    Ok(())
}

#[test]
fn reading_in_zotero_orders_equal_results_and_fades_within_a_month() {
    let item = |key: &str| ItemRef {
        library: ibis_core::contract::LibraryId::new("invented").unwrap_or_else(|error| panic!("{error}")),
        key: key.into(),
    };
    let now = 1_800_000_000u64;
    let day = 86_400i64;
    let mut scores = None;
    super::learning::add_reading(
        &mut scores,
        [
            (item("TODAY001"), now as i64 - 60),
            (item("AHEAD001"), now as i64 + day),
            (item("WEEK0001"), now as i64 - 7 * day),
            (item("OLD00001"), now as i64 - 30 * day),
            (item("NEGATIVE"), -1),
        ]
        .into_iter(),
        now,
    );
    let scores = scores.unwrap_or_else(|| panic!("reading adds scores"));
    assert_eq!(scores.get(&item("TODAY001")), Some(&32));
    assert_eq!(scores.get(&item("AHEAD001")), Some(&32));
    assert_eq!(scores.get(&item("WEEK0001")), Some(&4));
    assert!(!scores.contains_key(&item("OLD00001")) && !scores.contains_key(&item("NEGATIVE")));
    // Nothing read lately adds nothing.
    let mut none = None;
    super::learning::add_reading(&mut none, std::iter::empty(), now);
    assert!(none.is_none());
}

#[test]
fn a_write_or_clear_removes_only_interrupted_history_writes() -> io::Result<()> {
    let (dir, history) = history();
    let interrupted = dir.path().join("recents.json.tmp-32");
    let unrelated = dir.path().join("recents.json.tmp-notes");
    std::fs::write(&unrelated, "notes")?;
    let epoch = history.lock().epoch();
    std::fs::write(&interrupted, "draft")?;
    history.record(&epoch, Some("writer"), None, &[item("one")], None);
    history.flush()?;
    assert!(!interrupted.exists());
    std::fs::write(&interrupted, "draft")?;
    history.forget()?;
    assert!(!interrupted.exists());
    assert!(unrelated.exists());
    let local = saved(&history);
    let roaming = dir.path().join("roaming.json");
    fs::write(&roaming, "old")?;
    remove_roaming(&local, &local)?;
    remove_roaming(&local, &roaming)?;
    assert!(local.exists() && !roaming.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn history_closes_old_permissions_and_refuses_links() -> io::Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (dir, history) = history();
    let path = saved(&history);
    std::fs::write(&path, "{}")?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    let epoch = history.lock().epoch();
    history.record(&epoch, Some("writer"), None, &[item("one")], None);
    history.flush()?;
    assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
    let other = dir.path().join("other");
    std::fs::rename(&path, &other)?;
    symlink(&other, &path)?;
    assert!(!List::open(path.clone(), true).has_history());
    assert!(history.forget().is_err());
    assert!(path.is_symlink());
    assert!(List::open(other, true).has_history());
    Ok(())
}
