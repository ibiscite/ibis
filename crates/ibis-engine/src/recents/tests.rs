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
        worker.record(&old, Some("invented.writer"), &[item("a")]);
        returned
            .send("copied; ready for delivery")
            .unwrap_or_else(|e| panic!("{e:?}"));
    });
    waiting.recv_timeout(Duration::from_secs(3))?;
    let delivered = copied.recv_timeout(Duration::from_secs(3));
    let forgetting = delivered.as_ref().ok().map(|_| {
        assert_eq!(history.lock().ids(Some("invented.writer")), [item("a")]);
        history.record(&epoch, Some("invented.writer"), &[item("newer")]);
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
        history.record(&epoch, Some("invented.writer"), &[item("delayed")]);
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
fn app_isolation_restart_and_memory_only_session() {
    let (_dir, history) = history();
    let epoch = history.lock().epoch();
    history.record(&epoch, Some("invented.writer"), &[item("a"), item("b")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(&epoch, Some("invented.editor"), &[item("b")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(&epoch, None, &[item("unknown")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.record(&epoch, Some("invented.writer"), &[item("b"), item("b")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    let reopened = List::open(saved(&history), true);
    assert_eq!(reopened.ids(Some("invented.writer")), [item("b"), item("a")]);
    assert_eq!(reopened.ids(Some("invented.editor")), [item("b")]);
    assert!(reopened.ids(None).is_empty());
    assert!(SessionReferences::default().lock().items.is_empty());
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(saved(&history)).unwrap_or_else(|error| panic!("{error}")))
            .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        json,
        serde_json::json!([
            ["invented.writer", [item("b"), item("a")]],
            ["invented.editor", [item("b")]]
        ])
    );
}
#[test]
fn forget_and_disable_retire_delayed_writes_without_replaying_on_enable() {
    let (_dir, history) = history();
    let old = history.lock().epoch();
    history.record(&old, Some("invented.writer"), &[item("a")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    history.forget().unwrap_or_else(|error| panic!("{error}"));
    history.record(&old, Some("invented.writer"), &[item("delayed")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    let old = history.lock().epoch();
    history.set_enabled(false).unwrap_or_else(|error| panic!("{error}"));
    let current = history.lock().epoch();
    history.record(&current, Some("invented.writer"), &[item("while-off")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    history.set_enabled(true).unwrap_or_else(|error| panic!("{error}"));
    history.record(&old, Some("invented.writer"), &[item("delayed")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert!(!history.lock().has_history());
    let current = history.lock().epoch();
    history.record(&current, Some("invented.writer"), &[item("fresh")]);
    history.flush().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(history.lock().ids(Some("invented.writer")), [item("fresh")]);
    history.set_enabled(false).unwrap_or_else(|e| panic!("{e:?}"));
    assert!(!history.lock().has_history());
    assert!(!List::open(saved(&history), true).has_history());
}

fn keys(list: &List) -> Vec<&str> {
    list.items.iter().map(|item| item.key.as_str()).collect()
}

#[test]
fn removing_can_be_undone_in_place_step_by_step() {
    let mut list = List::default();
    list.add([item("a"), item("b"), item("c")]);
    list.remove(&item("b"));
    list.remove(&item("a"));
    assert_eq!(keys(&list), ["c"]);
    list.undo();
    assert_eq!(keys(&list), ["a", "c"]);
    list.undo();
    assert_eq!(keys(&list), ["a", "b", "c"]);
    let revision = list.revision;
    list.undo();
    assert_eq!(
        (keys(&list), list.revision),
        (vec!["a", "b", "c"], revision),
        "nothing left to undo"
    );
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
    first.record(&one, Some("invented.writer"), &[item("a")]);
    first.flush()?;
    // The second engine read the file before the first wrote to it.
    second.record(&two, Some("invented.editor"), &[item("b")]);
    second.flush()?;
    first.record(&one, Some("invented.writer"), &[item("c")]);
    first.flush()?;
    let reopened = List::open(dir.path().join("recents.json"), true);
    assert_eq!(reopened.ids(Some("invented.writer")), [item("c"), item("a")]);
    assert_eq!(reopened.ids(Some("invented.editor")), [item("b")]);
    // Forgetting in either engine clears the history both share.
    second.forget()?;
    assert!(!List::open(dir.path().join("recents.json"), true).has_history());
    Ok(())
}
