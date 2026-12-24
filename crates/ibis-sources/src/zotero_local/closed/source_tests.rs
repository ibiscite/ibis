use super::*;
use crate::zotero_local::closed::tests::{control, edit, fixture, read_fixture};
use rusqlite::Connection;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Zotero opens, saves and quits, or swaps in a compacted database, while
/// Ibis reads the file in place.
#[test]
fn a_change_during_a_read_starts_it_again() {
    let quit = |data: &Path| {
        let db = running(data);
        save(&db, "New title");
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
    };
    let kept_open = |data: &Path| {
        let db = running(data);
        save(&db, "New title");
        db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE)").unwrap();
        // Still running when the read ends: Windows may not report the time yet.
        std::mem::forget(db);
    };
    let unsaved_log = |data: &Path| {
        let db = running(data);
        save(&db, "New title");
        std::mem::forget(db);
    };
    let changes: [&dyn Fn(&Path); 3] = [&quit, &kept_open, &unsaved_log];
    for change in changes {
        let dir = fixture();
        let reads = Cell::new(0);
        let found = read(dir.path(), &control(), |source| {
            let found = title(source)?;
            if reads.replace(reads.get() + 1) == 0 {
                change(dir.path());
            }
            Ok(found)
        });
        assert_eq!(found.unwrap(), "New title");
        assert_eq!(reads.get(), 2);
    }
}

/// Windows refuses to replace a file SQLite has open, so Zotero compacts later.
#[cfg(unix)]
#[test]
fn a_database_replaced_during_a_read_starts_it_again() {
    let (dir, compacted) = (fixture(), fixture());
    edit(
        compacted.path(),
        "UPDATE itemDataValues SET value='New title' WHERE valueID=1",
    );
    let reads = Cell::new(0);
    let found = read(dir.path(), &control(), |source| {
        let found = title(source)?;
        if reads.replace(reads.get() + 1) == 0 {
            std::fs::rename(compacted.path().join(DATABASE), dir.path().join(DATABASE)).unwrap();
        }
        Ok(found)
    });
    assert_eq!((found.unwrap().as_str(), reads.get()), ("New title", 2));
}

#[test]
fn a_database_that_keeps_changing_is_refused_after_three_reads() {
    let dir = fixture();
    let reads = Cell::new(0);
    let found = read(dir.path(), &control(), |source| {
        reads.set(reads.get() + 1);
        let found = title(source);
        edit(
            dir.path(),
            &format!(
                "UPDATE itemDataValues SET value='Title {}' WHERE valueID=1",
                reads.get()
            ),
        );
        found
    });
    assert_eq!((found, reads.get()), (Err(ClosedError::Changing), 3));
}

/// Two rows change together in every save. A read must see both or neither,
/// while Zotero saves, moves its log into the database and starts it again.
#[test]
fn a_read_during_saves_sees_whole_saves_only() {
    let dir = fixture();
    let zotero = running(dir.path());
    zotero
        .execute_batch(
            "PRAGMA wal_autocheckpoint=8; CREATE TABLE pair(id INTEGER PRIMARY KEY, n INT, pad BLOB);
            INSERT INTO pair VALUES(1,0,zeroblob(9000)),(2,0,zeroblob(9000));",
        )
        .unwrap();
    let stop = &AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let mut n = 0;
            while !stop.load(Ordering::SeqCst) {
                n += 1;
                zotero
                    .execute_batch(&format!(
                        "BEGIN; UPDATE pair SET n={n}, pad=randomblob(9000) WHERE id=1;
                         UPDATE pair SET n={n}, pad=randomblob(9000) WHERE id=2; COMMIT;"
                    ))
                    .expect("Ibis reading must never fail a save");
                std::thread::sleep(Duration::from_millis(3));
            }
            assert!(n > 1);
        });
        let (mut last, mut whole) = (0, 0);
        for _ in 0..60 {
            let found = read(dir.path(), &control(), |source| {
                let db = source.connect().map_err(|_| ClosedError::Unreadable)?;
                db.query_row(
                    "SELECT a.n, b.n, (SELECT integrity_check FROM pragma_integrity_check)
                     FROM pair a, pair b WHERE a.id=1 AND b.id=2",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .map_err(|_| ClosedError::Damaged)
            });
            match found {
                Ok((a, b, check)) => {
                    let (a, b, check): (i64, i64, String) = (a, b, check);
                    assert_eq!((a, check.as_str()), (b, "ok"));
                    assert!(a >= last, "a read went back in time");
                    (last, whole) = (a, whole + 1);
                }
                // Three saves in a row overtook the copy.
                Err(error) => assert_eq!(error, ClosedError::Changing),
            }
        }
        stop.store(true, Ordering::SeqCst);
        assert!(whole > 0, "no read succeeded beside the saves");
    });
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
}

#[test]
fn a_folder_with_any_name_is_read_in_place() {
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
fn a_cancelled_copy_leaves_nothing_behind() {
    let dir = fixture();
    let zotero = running(dir.path());
    save(&zotero, "Saved a moment ago");
    let copy = Cell::new(None);
    let failed = read(dir.path(), &control(), |source| {
        copy.set(source.copy.as_ref().map(|copy| copy.path().to_owned()));
        Err::<(), _>(ClosedError::Cancelled)
    });
    assert_eq!(failed, Err(ClosedError::Cancelled));
    assert!(!copy.take().unwrap().exists());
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
