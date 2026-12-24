use super::*;
use crate::settings::ZoteroLibrary;
use std::sync::mpsc;
use std::thread;

#[test]
fn cancelled_openings_keep_their_slots_and_do_not_block_another_access_mode() {
    let reads = Reads::default();
    let local = LibrarySetting::Zotero(ZoteroLibrary::User.into());
    let file = LibrarySetting::Bibtex("invented.bib".into());
    let mut releases = Vec::new();
    for _ in 0..4 {
        let (release, blocked) = mpsc::channel::<()>();
        let (start, started) = mpsc::channel();
        let cancel = Cancellation::default();
        thread::scope(|scope| {
            let stop = cancel.clone();
            let reads = &reads;
            let local = &local;
            let waiting = scope.spawn(move || {
                reads.run(local, &stop, Admission::Immediate, move || {
                    start.send(()).unwrap();
                    let _ = blocked.recv();
                })
            });
            started.recv_timeout(Duration::from_secs(5)).unwrap();
            cancel.cancel();
            assert_eq!(waiting.join().unwrap(), Err(Error::Cancelled));
        });
        releases.push(release);
    }
    assert_eq!(
        reads.run(&local, &Cancellation::default(), Admission::Immediate, || ()),
        Err(Error::Capacity)
    );
    assert_eq!(
        reads.run(&file, &Cancellation::default(), Admission::Immediate, || 42),
        Ok(42)
    );
    drop(releases);
}

#[test]
fn the_opening_deadline_cancels_the_read_and_discards_its_late_result() {
    let reads = Reads {
        deadline: Duration::from_millis(100),
        ..Reads::default()
    };
    let source = LibrarySetting::Bibtex("invented.bib".into());
    let cancel = Cancellation::default();
    let (release, blocked) = mpsc::channel::<()>();
    let result = reads.run(&source, &cancel, Admission::Immediate, move || blocked.recv());
    assert_eq!(result, Err(Error::TimedOut));
    assert!(cancel.is_cancelled());
    assert_eq!(
        worker_error(&source, Error::TimedOut).reason,
        Some(ErrorReason::FileReadTimeout)
    );
    drop(release);
}

