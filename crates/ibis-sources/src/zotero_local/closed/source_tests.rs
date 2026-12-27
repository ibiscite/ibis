use super::*;
use crate::zotero_local::closed::tests::{control, edit, fixture, read_fixture};
use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

const TITLE: &str = "SELECT value FROM itemDataValues WHERE valueID=1";

fn title(source: &Source) -> Result<String, ClosedError> {
    let db = source.connect().map_err(|_| ClosedError::Unreadable)?;
    db.query_row(TITLE, [], |row| row.get(0))
        .map_err(|_| ClosedError::Damaged)
}

/// Zotero while it runs: the log open, the database locked.
fn running(data: &Path) -> Connection {
    let db = Connection::open(data.join(DATABASE)).unwrap();
    db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")
        .unwrap();
    db
}

fn save(db: &Connection, title: &str) {
    db.execute("UPDATE itemDataValues SET value=?1 WHERE valueID=1", [title])
        .unwrap();
}

/// Every file of a folder with its bytes and time, except the lock's owner's.
fn listing(data: &Path) -> Vec<(PathBuf, Vec<u8>, SystemTime)> {
    let mut files: Vec<_> = std::fs::read_dir(data)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let modified = entry.metadata().unwrap().modified().unwrap();
            (entry.path(), std::fs::read(entry.path()).unwrap(), modified)
        })
        .collect();
    files.sort();
    files
}

#[test]
fn a_running_or_crashed_zoteros_last_saves_are_read_and_its_folder_is_left_alone() {
    let dir = fixture();
    let zotero = running(dir.path());
    save(&zotero, "Saved a moment ago");
    // What a crash leaves: the database, and a log it never took in.
    let crashed = tempfile::tempdir().unwrap();
    for name in [DATABASE, LOG] {
        std::fs::copy(dir.path().join(name), crashed.path().join(name)).unwrap();
    }
    for data in [dir.path(), crashed.path()] {
        let before = listing(data);
        assert_eq!(read(data, &control(), title).unwrap(), "Saved a moment ago");
        assert!(listing(data) == before, "a read changed Zotero's folder");
    }
    // Zotero still holds its lock and saves on.
    save(&zotero, "Saved after the read");
    assert_eq!(read(dir.path(), &control(), title).unwrap(), "Saved after the read");
}

#[test]
fn a_closed_zoteros_folder_is_left_alone() {
    let dir = fixture();
    drop(running(dir.path()));
    let before = listing(dir.path());
    read_fixture(dir.path()).unwrap();
    assert!(listing(dir.path()) == before, "a read changed Zotero's folder");
}

/// A read while Zotero does `change` once, at the read's `moment`th step. Says
/// whether the change happened.
fn read_during<T>(
    data: &Path,
    moment: usize,
    change: impl FnOnce(&Path) + Send + 'static,
    query: impl FnOnce(&Source) -> Result<T, ClosedError>,
) -> (Result<T, ClosedError>, bool) {
    let (steps, change) = (AtomicUsize::new(0), Mutex::new(Some(change)));
    let done = Arc::new(AtomicBool::new(false));
    let (path, happened) = (data.to_owned(), done.clone());
    let step = move || {
        if steps.fetch_add(1, Ordering::SeqCst) == moment
            && let Some(change) = change.lock().unwrap().take()
        {
            change(&path);
            happened.store(true, Ordering::SeqCst);
        }
        false
    };
    let control = Control::within(Arc::new(step), Duration::from_secs(60));
    let found = read(data, &control, query);
    (found, done.load(Ordering::SeqCst))
}

/// Two rows Zotero always saves together, on pages far apart that compacting
/// moves.
fn pair(data: &Path) {
    edit(
        data,
        "CREATE TABLE gone(pad BLOB); INSERT INTO gone VALUES(zeroblob(50000));
         CREATE TABLE pair(id INTEGER PRIMARY KEY, n INT, pad BLOB); DROP TABLE gone;
         INSERT INTO pair VALUES(1,0,zeroblob(9000)),(2,0,zeroblob(3000000)),(3,0,zeroblob(9000));",
    );
}

fn save_pair(db: &Connection, n: i64) {
    db.execute_batch(&format!(
        "BEGIN; UPDATE pair SET n={n}, pad=randomblob(9000) WHERE id=1;
         UPDATE pair SET n={n}, pad=randomblob(9000) WHERE id=3; COMMIT;"
    ))
    .expect("Ibis reading must never fail a save");
}

/// The pair's number, once both rows and the whole database agree.
fn whole_pair(source: &Source) -> Result<i64, ClosedError> {
    let db = source.connect().map_err(|_| ClosedError::Unreadable)?;
    let (a, b, check): (i64, i64, String) = db
        .query_row(
            "SELECT a.n, b.n, (SELECT integrity_check FROM pragma_integrity_check)
             FROM pair a, pair b WHERE a.id=1 AND b.id=3",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .map_err(|_| ClosedError::Damaged)?;
    assert_eq!((a, check.as_str()), (b, "ok"));
    Ok(a)
}

const EMPTY_LOG: &str = "PRAGMA wal_checkpoint(TRUNCATE)";

type Change = fn(Connection, &Path);

/// Whatever Zotero does at whichever step of a read, the read gives the library
/// as it was before or after, never a mix.
#[test]
fn a_change_at_any_step_of_a_read_is_seen_whole_or_not_at_all() {
    // Zotero goes on running after each change: it keeps its files open.
    let changes: [(&str, Change); 5] = [
        ("save", |db, _| {
            save_pair(&db, 2);
            std::mem::forget(db);
        }),
        ("save and move the log into the database", |db, _| {
            save_pair(&db, 2);
            db.execute_batch(EMPTY_LOG).unwrap();
            std::mem::forget(db);
        }),
        ("move the log into the database and save", |db, _| {
            db.execute_batch(EMPTY_LOG).unwrap();
            save_pair(&db, 2);
            std::mem::forget(db);
        }),
        ("save and quit", |db, _| save_pair(&db, 2)),
        ("compact and save", |db, data| {
            save_pair(&db, 2);
            let compacted = data.join("compacted");
            db.execute("VACUUM INTO ?1", [compacted.to_str().unwrap()]).unwrap();
            drop(db);
            std::fs::rename(compacted, data.join(DATABASE)).unwrap();
            let db = running(data);
            save_pair(&db, 2);
            std::mem::forget(db);
        }),
    ];
    std::thread::scope(|scope| {
        for (name, change) in changes {
            for logged in [false, true] {
                scope.spawn(move || change_at_every_step(name, change, logged));
            }
        }
    });
}

fn change_at_every_step(name: &str, change: Change, logged: bool) {
    let (mut before, mut after) = (0, 0);
    for moment in 0.. {
        let dir = fixture();
        pair(dir.path());
        let zotero = running(dir.path());
        save_pair(&zotero, 1);
        if !logged {
            zotero.execute_batch(EMPTY_LOG).unwrap();
        }
        let (found, happened) = read_during(dir.path(), moment, move |data| change(zotero, data), whole_pair);
        match found {
            Ok(1) => before += 1,
            Ok(2) => after += 1,
            other => panic!("{name}, log {logged}, step {moment}: {other:?}"),
        }
        if !happened {
            break;
        }
    }
    assert!(before > 0 && after > 3, "{name}, log {logged}: {before} {after}");
}

#[test]
fn a_database_that_keeps_changing_is_refused_after_three_copies() {
    let dir = fixture();
    let zotero = Mutex::new(running(dir.path()));
    let saves = AtomicUsize::new(0);
    let busy = move || {
        let n = saves.fetch_add(1, Ordering::SeqCst);
        save(&zotero.lock().unwrap(), &format!("Title {n}"));
        false
    };
    let control = Control::within(Arc::new(busy), Duration::from_secs(60));
    assert_eq!(read(dir.path(), &control, title), Err(ClosedError::Changing));
}

/// Two rows change together in every save. A read must see both or neither,
/// while Zotero saves, moves its log into the database and starts it again.
#[test]
fn a_read_during_saves_sees_whole_saves_only() {
    let dir = fixture();
    pair(dir.path());
    let zotero = running(dir.path());
    zotero.execute_batch("PRAGMA wal_autocheckpoint=8").unwrap();
    std::thread::scope(|scope| {
        // Dropping the sender stops the writer even if a read panics.
        let (slow_down, requests) = mpsc::channel();
        scope.spawn(move || {
            let mut n = 1;
            save_pair(&zotero, n);
            let mut gap = Duration::from_millis(3);
            loop {
                match requests.recv_timeout(gap) {
                    Ok(()) => gap += Duration::from_millis(3),
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        n += 1;
                        save_pair(&zotero, n);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            assert!(n > 1);
        });
        let (mut last, mut whole) = (0, 0);
        for _ in 0..60 {
            if whole == 15 {
                break;
            }
            match read(dir.path(), &control(), whole_pair) {
                Ok(n) => {
                    assert!(n >= last, "a read went back in time");
                    (last, whole) = (n, whole + 1);
                }
                // On a slow disk all three copies can be overtaken. Keep saving,
                // but give the next copy a longer gap to catch a whole state.
                Err(error) => {
                    assert_eq!(error, ClosedError::Changing);
                    slow_down.send(()).unwrap();
                }
            }
        }
        assert!(whole > 0, "no read succeeded beside the saves");
    });
}

#[test]
fn search_detects_wal_bytes_replaced_with_the_same_stamp() {
    let dir = fixture();
    let log = dir.path().join(LOG);
    std::fs::write(&log, b"first").unwrap();
    let stamp = Stamp::of(dir.path(), &control()).unwrap();
    let modified = log.metadata().unwrap().modified().unwrap();
    std::fs::write(&log, b"other").unwrap();
    File::options()
        .write(true)
        .open(log)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert!(stamp.current(dir.path(), &control(), false).unwrap());
    assert!(!stamp.current(dir.path(), &control(), true).unwrap());
}

#[test]
fn a_stamp_changes_with_every_save_and_only_then() {
    let dir = fixture();
    let stamp = || Stamp::of(dir.path(), &control()).unwrap();
    let mut seen = vec![stamp()];
    let zotero = running(dir.path());
    // The log keeps its size once it starts again from its beginning.
    zotero.execute_batch("PRAGMA wal_autocheckpoint=1").unwrap();
    for title in ["One", "Two", "Six", "Ten"] {
        save(&zotero, title);
        assert!(!seen.contains(&stamp()), "the save of {title} went unseen");
        seen.push(stamp());
        assert!(seen.last() == Some(&stamp()));
    }
    std::fs::create_dir(dir.path().join("better-bibtex")).unwrap();
    std::fs::write(dir.path().join(KEYS), "[]").unwrap();
    assert!(!seen.contains(&stamp()));
    seen.push(stamp());
    // Keys that cannot be read leave the library readable.
    std::fs::remove_file(dir.path().join(KEYS)).unwrap();
    std::fs::create_dir(dir.path().join(KEYS)).unwrap();
    assert!(!seen.contains(&stamp()));
}

/// Two compacted databases can have the same size, time and first page.
#[test]
fn a_stamp_tells_a_replaced_database_from_the_one_before() {
    let dir = fixture();
    let path = dir.path().join(DATABASE);
    let before = Stamp::of(dir.path(), &control()).unwrap();
    let time = path.metadata().unwrap().modified().unwrap();
    let copy = dir.path().join("compacted");
    std::fs::copy(&path, &copy).unwrap();
    File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_modified(time)
        .unwrap();
    std::fs::rename(copy, path).unwrap();
    assert!(Stamp::of(dir.path(), &control()).unwrap() != before);
}

#[test]
fn a_folder_with_any_name_is_read() {
    let outer = tempfile::tempdir().unwrap();
    let names: &[&str] = if cfg!(windows) {
        &["100% #1 'a' Zürich 図書"]
    } else {
        &["100% #1 'a' Zürich 図書", "why? a&b=c", r"back\slash"]
    };
    for name in names {
        let data = outer.path().join(name);
        std::fs::create_dir(&data).unwrap();
        std::fs::copy(fixture().path().join(DATABASE), data.join(DATABASE)).unwrap();
        assert_eq!(read(&data, &control(), title).unwrap(), "The Synthetic Atlas");
    }
}

#[test]
fn a_read_leaves_no_copy_behind() {
    let dir = fixture();
    let root = tempfile::tempdir().unwrap();
    let failed = read_in(dir.path(), root.path(), &control(), |source| {
        remove_left_behind(root.path(), SystemTime::now() + LEFT_BEHIND * 2);
        assert_eq!(title(source).unwrap(), "The Synthetic Atlas");
        Err::<(), _>(ClosedError::Cancelled)
    });
    assert_eq!(failed, Err(ClosedError::Cancelled));
    assert!(fs::read_dir(root.path()).unwrap().next().is_none());
}

/// A killed reader loses its lock without removing its temporary folder.
fn abandoned(root: &Path) -> PathBuf {
    let (copy, _owner) = new_copy(root).unwrap();
    fs::write(copy.path().join(DATABASE), "invented").unwrap();
    copy.keep()
}

#[test]
fn only_an_old_abandoned_copy_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let copy = abandoned(root);
    for name in [LOG, JOURNAL, "zotero.sqlite-shm"] {
        fs::write(copy.join(name), "invented").unwrap();
    }
    remove_left_behind(root, SystemTime::now());
    assert!(copy.join(DATABASE).is_file());

    let unrelated = abandoned(root);
    fs::remove_file(unrelated.join(OWNER)).unwrap();
    let wrong = abandoned(root);
    fs::write(wrong.join(OWNER), "another folder").unwrap();
    let extra = abandoned(root);
    fs::write(extra.join("notes"), "keep me").unwrap();
    let nested = abandoned(root);
    fs::create_dir(nested.join(LOG)).unwrap();
    let linked = abandoned(root);
    fs::hard_link(linked.join(DATABASE), linked.join(LOG)).unwrap();
    #[cfg(unix)]
    let symlink = {
        let folder = abandoned(root);
        std::os::unix::fs::symlink(unrelated.join(DATABASE), folder.join(LOG)).unwrap();
        folder
    };

    remove_left_behind(root, SystemTime::now() + LEFT_BEHIND * 2);
    assert!(!copy.exists());
    for folder in [&unrelated, &wrong, &extra, &nested, &linked] {
        assert_eq!(fs::read(folder.join(DATABASE)).unwrap(), b"invented");
    }
    assert_eq!(fs::read(extra.join("notes")).unwrap(), b"keep me");
    assert!(nested.join(LOG).is_dir());
    assert!(linked.join(LOG).is_file());
    #[cfg(unix)]
    assert!(symlink.join(LOG).is_symlink() && symlink.join(DATABASE).is_file());
}

#[cfg(unix)]
#[test]
fn links_and_devices_in_the_folder_are_never_opened() {
    use nix::sys::stat::Mode;
    for name in [DATABASE, LOG] {
        let (dir, elsewhere) = (fixture(), fixture());
        if name == DATABASE {
            std::fs::remove_file(dir.path().join(name)).unwrap();
        }
        std::os::unix::fs::symlink(elsewhere.path().join(DATABASE), dir.path().join(name)).unwrap();
        assert!(read(dir.path(), &control(), title).is_err());
        std::fs::remove_file(dir.path().join(name)).unwrap();
        nix::unistd::mkfifo(&dir.path().join(name), Mode::S_IRUSR | Mode::S_IWUSR).unwrap();
        assert!(read(dir.path(), &control(), title).is_err());
    }
}
