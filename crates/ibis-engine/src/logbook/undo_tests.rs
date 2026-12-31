//! Undo in a folder that a co-author is still writing in.
use super::*;
use std::fs;

const OAK: &str = "@book{oak,title={Invented Trees}}\n";

struct Project {
    _dir: tempfile::TempDir,
    path: PathBuf,
    files: Proposals,
    book: Logbook,
}

impl Project {
    fn new() -> Self {
        let dir = crate::test_support::scratch().unwrap();
        let root = ibis_sources::real_path(dir.path()).unwrap();
        let files = Proposals::beside(&root.join("settings.json"));
        let path = root.join("refs.bib");
        fs::write(&path, "").unwrap();
        Self {
            _dir: dir,
            path,
            book: files.logbook(),
            files,
        }
    }

    fn change(&self) -> Change {
        let step = bib::step(&self.path, Some(""), OAK).unwrap();
        Change::by_person("add", "Add".into(), vec![step]).unwrap()
    }

    fn edit(&self, after: &str) -> Fingerprint {
        self.try_edit(after).unwrap()
    }

    fn try_edit(&self, after: &str) -> Result<Fingerprint, WriteError> {
        let before = fs::read_to_string(&self.path).unwrap();
        let step = bib::step(&self.path, Some(&before), after).unwrap();
        let change = Change::by_person("edit", "Edit".into(), vec![step]).unwrap();
        Ok(self.book.make(&self.files.lock().unwrap(), change, &|| Ok(()))?.change)
    }

    fn add(&self) -> Fingerprint {
        self.book
            .make(&self.files.lock().unwrap(), self.change(), &|| Ok(()))
            .unwrap()
            .change
    }

    fn undo(&self, id: &Fingerprint) -> Result<Became, WriteError> {
        let claims = self.book.undo(&self.files.lock()?, id, &Cancellation::default())?;
        Ok(claims[0].is)
    }
}

#[test]
fn the_last_change_stays_the_last_when_the_clock_is_put_back() {
    let p = Project::new();
    let first = p.add();
    let place = p.book.place(&first);
    let mut record = p.book.record(&first).unwrap();
    record.at += Duration::from_secs(3600).as_nanos() as u64;
    write(&place, &record).unwrap();
    let last = p.edit(&format!("{OAK}@book{{elm,title={{Lamps}}}}\n"));
    let newest = |book: &Logbook| book.undoable().pop().unwrap().0;
    assert_eq!(newest(&p.book), last);
}

#[test]
fn a_disk_full_in_the_middle_of_a_line_costs_no_record() {
    for lines in 0..6 {
        let p = Project::new();
        let other = p.path.with_file_name("other.bib");
        fs::write(&other, "").unwrap();
        let steps = [&p.path, &other].map(|path| bib::step(path, Some(""), OAK).unwrap());
        let change = Change::by_person("add", "Add".into(), steps.into()).unwrap();
        laws::disk::fill(lines);
        let _ = p.book.make(&p.files.lock().unwrap(), change, &|| Ok(()));
        // There is room again.
        assert!(p.book.scan().unwrap().blocked.is_empty(), "{lines}");
        p.book.settle(&p.files.lock().unwrap());
        for (id, _) in p.book.undoable() {
            p.undo(&id).unwrap();
        }
        for path in [&p.path, &other] {
            assert_eq!(fs::read_to_string(path).unwrap(), "", "{lines}");
        }
    }
}

#[test]
fn a_slow_save_offers_undo_as_soon_as_the_written_file_is_confirmed() {
    let p = Project::new();
    let change = p.change();
    let id = p.book.begin(change.clone()).unwrap();
    let mut permit = p.book.start(&id, 0).unwrap();
    let step = &change.steps[0];
    let order = step.order(&permit, &[State::Started]);
    step.document
        .carrier()
        .unwrap()
        .carry_out(&order, &|written| {
            p.book.add(
                &id,
                &Line::Staged {
                    step: 0,
                    staged: written.unwrap(),
                },
                true,
            )
        })
        .unwrap();
    drop(order);
    // The disk took the rest of the permit after the last check.
    permit.until = 0;
    p.book.ended(&permit, State::Done).unwrap();
    assert_eq!(p.book.undoable()[0].0, id);
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
}

#[test]
fn stopping_before_publication_never_claims_an_identical_save() {
    let p = Project::new();
    let id = p.book.begin(p.change()).unwrap();
    p.book.start(&id, 0).unwrap();
    fs::write(&p.path, OAK).unwrap();
    drop(p.files.lock().unwrap());
    assert_eq!(p.book.record(&id).unwrap().states[0], [State::Unknown]);
    assert!(p.undo(&id).is_err());
    assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
}

#[test]
fn a_draft_holds_up_undo_without_losing_the_offer() {
    let p = Project::new();
    let id = p.add();
    let draft = p.path.with_file_name("paper.tex");
    let offered = || p.book.undoable().iter().any(|(name, _)| name == &id);
    fs::write(&draft, r"\cite{oak}").unwrap();
    assert!(offered());
    assert_eq!(p.undo(&id).unwrap(), Became::Used);
    assert!(offered());
    fs::write(&draft, "Still writing").unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
    assert!(!offered());
}

#[test]
fn undo_leaves_a_restored_copy_at_the_same_path() {
    let p = Project::new();
    let id = p.add();
    let backup = p.path.with_file_name("backup.bib");
    fs::rename(&p.path, &backup).unwrap();
    fs::copy(&backup, &p.path).unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::Changed);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
    assert_eq!(fs::read_to_string(backup).unwrap(), OAK);
}

#[test]
fn successive_undos_survive_reopening_the_logbook() {
    let elm = "@book{elm,title={Invented Grove}}\n";
    for newest in [true, false] {
        let mut p = Project::new();
        let first = p.add();
        let second = p.edit(&format!("{OAK}{elm}"));
        let (one, left, two) = if newest {
            (second, OAK, first)
        } else {
            (first, elm, second)
        };
        assert_eq!(p.undo(&one).unwrap(), Became::TakenBack);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), left);
        p.files = Proposals::beside(&p.path.with_file_name("settings.json"));
        p.book = p.files.logbook();
        assert_eq!(p.undo(&two).unwrap(), Became::TakenBack);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), "");
    }
}

#[test]
fn undo_of_a_rename_or_removal_leaves_the_earlier_undo() {
    for after in ["", &OAK.replace("oak", "elm")] {
        let p = Project::new();
        let first = p.add();
        let second = p.edit(after);
        assert_eq!(p.undo(&second).unwrap(), Became::TakenBack);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
        assert_eq!(p.undo(&first).unwrap(), Became::TakenBack);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), "");
    }
}

#[test]
fn undo_cannot_claim_another_editors_removal() {
    let p = Project::new();
    let id = p.add();
    laws::when(&p.path, "carry", |path| fs::write(path, "").unwrap());
    let _ = p.undo(&id);
    assert_eq!(p.book.record(&id).unwrap().states[0], [State::Gone]);
}

#[test]
fn matching_bytes_after_an_interrupted_undo_are_not_a_receipt() {
    let p = Project::new();
    let id = p.add();
    laws::when(&p.path, "checked", |_| std::panic::resume_unwind(Box::new(())));
    let stopped = std::panic::catch_unwind(|| p.undo(&id)).unwrap_err();
    assert!(stopped.is::<()>());
    fs::write(&p.path, "").unwrap();
    drop(p.files.lock().unwrap());
    assert_eq!(p.book.record(&id).unwrap().states[0], [State::Unknown]);
}

#[test]
fn desktop_files_databases_and_images_are_not_drafts() {
    let p = Project::new();
    let id = p.add();
    for name in [
        ".DS_Store",
        "Thumbs.db",
        "desktop.ini",
        "library.sqlite",
        "icon.bmp",
        "scan.avif",
    ] {
        fs::write(p.path.with_file_name(name), b"\0a\0b oak").unwrap();
    }
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
}

#[test]
fn binary_signatures_and_nonletters_are_not_unmarked_drafts() {
    let p = Project::new();
    let id = p.add();
    for (name, bytes) in [
        ("index", b"SQLite format 3\0a\0b".as_slice()),
        ("finder", b"\0\0\0\x01Bud1\0a\0b"),
        ("image", b"\x89PNG\r\n\x1a\n\0a\0b"),
        ("elf", b"\x7fELF\0a\0b"),
        ("program", b"\xcf\xfa\xed\xfe\0a\0b"),
        ("universal", b"\xca\xfe\xba\xbe\0a\0b"),
        ("data", b"<stata_dta><header>\0a\0b"),
        ("sheet", b"PK\x03\x04\0a\0b"),
        ("object", b"X\n\0\0\0\x03\0a\0b"),
        ("font", b"OTTO\0a\0b"),
        ("module", b"\xa7\r\r\n\0\0\0\0\0a\0b"),
        ("numbers", b"\0!\0?\x001\x002"),
    ] {
        fs::write(p.path.with_file_name(name), bytes).unwrap();
    }
    let mut pe = [0; 72];
    pe[..2].copy_from_slice(b"MZ");
    pe[60] = 64;
    pe[64..].copy_from_slice(b"PE\0\0\0a\0b");
    let program = p.path.with_file_name("large");
    fs::write(&program, pe).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(program)
        .unwrap()
        .set_len(20 << 20)
        .unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
}

#[test]
fn an_editors_replacement_is_indistinguishable_from_another_copy() {
    let p = Project::new();
    let id = p.add();
    let new = p.path.with_file_name("editor.bib");
    fs::write(&new, format!("{OAK}% My note\n")).unwrap();
    fs::rename(new, &p.path).unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::Changed);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), format!("{OAK}% My note\n"));
}

#[test]
fn a_draft_saved_created_or_removed_at_the_last_check_stops_undo() {
    for before in [None, Some("Draft"), Some("Remove")] {
        let p = Project::new();
        let id = p.add();
        if let Some(text) = before {
            fs::write(p.path.with_file_name("paper.tex"), text).unwrap();
        }
        laws::when(&p.path, "checked", |path| {
            let draft = path.with_file_name("paper.tex");
            if fs::read_to_string(&draft).as_deref().ok() == Some("Remove") {
                fs::remove_file(draft).unwrap();
            } else {
                fs::write(draft, r"\cite{oak}").unwrap();
            }
        });
        assert_eq!(p.undo(&id).unwrap_err().kind(), WriteProblem::Changed);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn undo_waits_for_a_slow_read_of_the_list() {
    let p = Project::new();
    let id = p.add();
    laws::when(&p.path, "checked", |path| {
        let reader = fs::File::open(path).unwrap();
        assert!(!ibis_os::atomic_file::idle(path));
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(80));
            drop(reader);
        });
    });
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), "");
}

/// A replaced file that a program still writes to is a save nobody finds again.
#[test]
fn a_list_another_program_can_still_write_to_is_left_alone_and_says_so() {
    use std::io::Write;
    let p = Project::new();
    let id = p.add();
    let list = p.list();
    let mut program = fs::File::options().append(true).open(&p.path).unwrap();
    let edit = format!("{list}{ELM}");
    // A busy Mac didn't say in time. The change stands, and the late save is kept.
    let late = |mut program: fs::File, now: &str| {
        program.write_all(b"% late").unwrap();
        drop(program);
        file::settle_beside(&p.files.lock().unwrap(), &p.path).unwrap();
        let kept = fs::read_to_string(p.path.with_file_name("refs (other save 1).bib")).unwrap();
        assert!(kept == format!("{list}% late") && p.list() == now);
    };
    let edited = p.try_edit(&edit);
    if cfg!(target_os = "macos") && edited.is_ok() {
        return late(program, &edit);
    }
    assert_eq!(edited.unwrap_err().kind(), WriteProblem::OpenElsewhere);
    let undone = p.undo(&id);
    if cfg!(target_os = "macos") && undone.is_ok() {
        return late(program, "");
    }
    assert_eq!(undone.unwrap_err().kind(), WriteProblem::OpenElsewhere);
    assert!(!p.book.is_open() && p.list() == list);
    program.write_all(OAK.replace("oak", "yew").as_bytes()).unwrap();
    drop(program);
    assert!(p.list().contains("yew"));
    p.edit(&format!("{}{ELM}", p.list()));
    assert!(p.list().contains("yew") && p.list().contains("elm"));
    let beside = fs::read_dir(p.path.parent().unwrap()).unwrap();
    assert!(
        cfg!(target_os = "macos")
            || beside
                .flatten()
                .all(|file| !file.file_name().to_string_lossy().starts_with(".ibis-"))
    );
}

/// The system didn't say in time whether a program has the replaced file open.
#[test]
fn a_replaced_file_waits_until_nobody_can_save_into_it() {
    use std::io::Write;
    let p = Project::new();
    fs::write(&p.path, OAK).unwrap();
    let beside = || {
        let files = fs::read_dir(p.path.parent().unwrap()).unwrap().flatten();
        let mut names: Vec<_> = files.map(|file| file.file_name().into_string().unwrap()).collect();
        names.retain(|name| name.starts_with(".ibis-") || name.contains("other save"));
        names
    };
    let until = |done: &mut dyn FnMut() -> bool| {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(200);
        while !done() {
            assert!(std::time::Instant::now() < end, "{:?}", beside());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let name = p.path.file_stem().unwrap().to_str().unwrap().to_owned();
    for late in [false, true] {
        let out = p.path.with_file_name("out");
        fs::write(&out, OAK).unwrap();
        let mut program = fs::File::options().append(true).open(&out).unwrap();
        file::wait(&p.path, &out, file::short(&Fingerprint::of_bytes(OAK.as_bytes())));
        let settle = || file::settle_beside(&p.files.lock().unwrap(), &p.path).unwrap();
        settle();
        assert!(!out.exists() && beside().len() == 1 && beside()[0].starts_with(".ibis-"));
        if late {
            program.write_all(ELM.as_bytes()).unwrap();
            drop(program);
            settle();
            // The thread that watches the file can be the one that finds it, and tells a moment later.
            let mut told = None;
            until(&mut || {
                told = p.files.interrupted(ibis_core::contract::Language::English);
                told.is_some()
            });
            assert!(told.unwrap().contains("other save 1"));
            assert_eq!(beside(), [format!("{name} (other save 1).bib")]);
            let kept = p.path.with_file_name(&beside()[0]);
            assert_eq!(fs::read_to_string(kept).unwrap(), format!("{OAK}{ELM}"));
        } else {
            drop(program);
            until(&mut || beside().is_empty());
        }
    }
}

/// The process that asked macOS can outlive Ibis, and then deletes only a file
/// that waits and still holds its text.
#[test]
fn a_late_answer_puts_away_only_the_file_that_waits() {
    let p = Project::new();
    fs::write(&p.path, ELM).unwrap();
    let print = |text: &str| file::short(&Fingerprint::of_bytes(text.as_bytes())).to_owned();
    let start = format!(".ibis-{}", print("refs.bib"));
    for (name, text, goes) in [
        (format!("{start}-waiting-{}-1", print(OAK)), OAK, true),
        (format!("{start}-waiting-{}-2", print(OAK)), ELM, false),
        (format!("{start}-{}-{}", print(OAK), print(ELM)), OAK, false),
        ("refs.bib".into(), ELM, false),
    ] {
        let file = p.path.with_file_name(&name);
        fs::write(&file, text).unwrap();
        file::put_away_alone(&file);
        assert_eq!(!file.exists(), goes, "{name}");
    }
}

/// With Citation history off the old list waits no longer than it has to, also
/// when Ibis ended meanwhile.
#[test]
fn a_replaced_list_that_waits_goes_after_a_restart() {
    let p = Project::new();
    p.history(false);
    fs::write(&p.path, ELM).unwrap();
    let out = p.path.with_file_name("out");
    fs::write(&out, OAK).unwrap();
    let program = fs::File::options().append(true).open(&out).unwrap();
    file::wait(&p.path, &out, file::short(&Fingerprint::of_bytes(OAK.as_bytes())));
    let waits = || {
        let mut files = fs::read_dir(p.path.parent().unwrap()).unwrap().flatten();
        files.any(|file| file.file_name().to_string_lossy().starts_with(".ibis-"))
    };
    // Only the note is left of the process that ended.
    drop(p.files.lock().unwrap());
    file::note_replaced(&p.files, &p.path);
    assert!(p.kept(), "nobody asks for it");
    p.files.watch_replaced();
    assert!(waits() && !p.kept());
    drop(program);
    // A note about a drive that isn't there stays until somebody can look.
    let away = p.path.with_file_name("drive").join("refs.bib");
    file::note_replaced(&p.files, &away);
    p.files.watch_replaced();
    let noted = |id: &String| p.files.read_note::<std::path::PathBuf>("replaced-", id).as_ref() == Some(&away);
    assert!(p.files.notes("replaced-").iter().any(noted), "the drive is away");
    fs::create_dir(away.parent().unwrap()).unwrap();
    p.files.watch_replaced();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(200);
    while waits() || !p.files.notes("replaced-").is_empty() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(p.list(), ELM);
}

#[test]
fn a_citation_saved_without_changing_the_time_or_during_exchange_stops_undo() {
    for event in ["checked", "exchanged"] {
        let p = Project::new();
        let id = p.add();
        fs::write(p.path.with_file_name("paper.tex"), r"\cite{sea}").unwrap();
        laws::when(&p.path, event, |path| {
            let draft = path.with_file_name("paper.tex");
            let time = fs::metadata(&draft).unwrap().modified().unwrap();
            fs::write(&draft, r"\cite{oak}").unwrap();
            fs::File::options()
                .write(true)
                .open(draft)
                .unwrap()
                .set_modified(time)
                .unwrap();
        });
        assert_eq!(p.undo(&id).unwrap_err().kind(), WriteProblem::Changed);
        assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
    }
}

#[test]
fn unmarked_utf16_is_no_proof_that_a_draft_cites_nothing() {
    for name in ["paper.org", "paper.tex", "notes", "draft.txt"] {
        for encode in [u16::to_le_bytes, u16::to_be_bytes] {
            let p = Project::new();
            let id = p.add();
            let bytes: Vec<_> = r"See \cite{oak}.".encode_utf16().flat_map(encode).collect();
            fs::write(p.path.with_file_name(name), bytes).unwrap();
            assert_eq!(p.undo(&id).unwrap(), Became::CantTell);
            assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
        }
    }
}

/// A list, a table or what a program printed names a key without citing it.
#[test]
fn a_key_in_plain_text_that_cites_nothing_does_not_stop_undo() {
    for (name, text, left) in [
        ("run.txt", "added oak to refs.bib", false),
        ("table.csv", "oak,2020", false),
        ("export.ris", "ID  - oak", false),
        ("draft.txt", "As shown [@oak].", true),
        ("draft.txt", r"As shown \cite{elm,\n oak}.", true),
        ("paper.org", "added oak", true),
    ] {
        let p = Project::new();
        let id = p.add();
        fs::write(p.path.with_file_name(name), text).unwrap();
        let expected = if left { Became::CantTell } else { Became::TakenBack };
        assert_eq!(p.undo(&id).unwrap(), expected, "{name}: {text}");
    }
}

#[test]
fn a_failed_directory_entry_cannot_disappear_from_the_scan() {
    let entries = [
        Ok(PathBuf::from("paper.tex")),
        Err(std::io::ErrorKind::PermissionDenied.into()),
    ];
    assert!(needed::listed(entries.into_iter()).is_err());
}

#[test]
fn a_replaced_include_outside_the_listing_stops_undo() {
    let p = Project::new();
    let id = p.add();
    let parts = p.path.with_file_name("parts");
    fs::create_dir(&parts).unwrap();
    fs::write(p.path.with_file_name("paper.tex"), r"\input{parts/one}").unwrap();
    fs::write(parts.join("one.tex"), "Old words!").unwrap();
    laws::when(&p.path, "checked", |path| {
        let parts = path.with_file_name("parts");
        let new = parts.join("editor");
        fs::write(&new, r"\cite{oak}").unwrap();
        fs::rename(new, parts.join("one.tex")).unwrap();
    });
    assert_eq!(p.undo(&id).unwrap_err().kind(), WriteProblem::Changed);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
}

#[test]
fn only_our_own_replacements_pass_on_ownership_of_a_created_file() {
    let p = Project::new();
    fs::remove_file(&p.path).unwrap();
    let step = bib::step(&p.path, None, OAK).unwrap();
    let change = Change::by_person("create", "Create".into(), vec![step]).unwrap();
    let created = p
        .book
        .make(&p.files.lock().unwrap(), change, &|| Ok(()))
        .unwrap()
        .change;
    let added = p.edit(&format!("{OAK}@book{{elm,title={{Grove}}}}\n"));
    assert_eq!(p.undo(&added).unwrap(), Became::TakenBack);
    assert_eq!(p.undo(&created).unwrap(), Became::TakenBack);
    assert!(!p.path.exists());
}

#[test]
fn no_cut_in_a_record_releases_its_file() {
    let p = Project::new();
    let id = p.add();
    let path = p.book.place(&id);
    let bytes = fs::read(&path).unwrap();
    let change = p.change();
    for cut in 0..bytes.len() {
        fs::write(&path, &bytes[..cut]).unwrap();
        let answer = p.book.begin(change.clone());
        assert!(answer.is_err(), "byte {cut}");
    }
    fs::write(&path, &bytes).unwrap();
    assert!(p.book.begin(change).is_ok());
}

#[test]
fn a_broken_middle_line_still_holds_the_document_after_a_report() {
    let p = Project::new();
    let id = p.add();
    let path = p.book.place(&id);
    let mut bytes = fs::read(&path).unwrap();
    let line = bytes.iter().position(|b| *b == b'\n').unwrap();
    bytes.splice(line..line, b"\nbroken".iter().copied());
    fs::write(&path, &bytes).unwrap();
    assert!(p.book.record(&id).is_none());
    p.book.tell_losses(&p.files.lock().unwrap());
    assert!(p.book.begin(p.change()).is_err());
    let mut other = p.change();
    other.steps[0].document = Document::Bib {
        path: p.path.with_file_name("other.bib"),
    };
    assert!(p.book.begin(other).is_ok());
    p.book.let_go(&p.path, Some(&id)).unwrap();
    assert!(p.book.begin(p.change()).is_ok());
}

#[test]
fn an_unknown_document_holds_all_writes_until_acknowledged() {
    let p = Project::new();
    let id = p.add();
    fs::write(p.book.place(&id), b"{").unwrap();
    p.book.tell_losses(&p.files.lock().unwrap());
    let mut other = p.change();
    other.steps[0].document = Document::Bib {
        path: p.path.with_file_name("other.bib"),
    };
    assert!(p.book.begin(other.clone()).is_err());
    let held = p.book.waiting_files();
    assert_eq!(held.len(), 1);
    p.book.let_go(&held[0].1, Some(&id)).unwrap();
    assert!(p.book.begin(other).is_ok());
}

#[test]
fn an_unreadable_record_let_go_leaves_with_the_history() {
    for off_first in [false, true] {
        let p = Project::new();
        p.history(true);
        let id = p.add();
        fs::write(p.book.place(&id), b"{ Invented").unwrap();
        if off_first {
            p.history(false);
        }
        let held = p.book.waiting_files();
        p.book.let_go(&held[0].1, Some(&id)).unwrap();
        if !off_first {
            assert!(p.kept());
            p.history(false);
        }
        assert!(!p.kept(), "turned off first: {off_first}");
    }
}

impl Project {
    fn history(&self, on: bool) {
        let settings = self.path.with_file_name("settings.json");
        let text = format!(r#"{{"schema_version":2,"recent_citations":{on}}}"#);
        fs::write(&settings, text).unwrap();
        crate::recents::clear_disabled(&settings).unwrap();
    }

    fn list(&self) -> String {
        fs::read_to_string(&self.path).unwrap()
    }

    /// Whether any file but the list itself has a word of the references. A list that
    /// macOS hasn't said is free yet may wait beside it, while Ibis asks for it.
    fn kept(&self) -> bool {
        let asked = file::watched(&self.path);
        let mut folders = vec![self.path.parent().unwrap().to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path != self.path && !asked.contains(&path) {
                    let text = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
                    if text.contains("Invented") {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn offered(&self, id: &Fingerprint) -> bool {
        let offers = crate::write::undo::offers(&self.files);
        offers.iter().any(|offer| offer.change == *id)
    }
}

const ELM: &str = "@book{elm,title={Invented Grove}}\n";

/// Without Citation history an edit or a removal has its Undo until Ibis
/// ends, and the words it needs are in no file.
#[test]
fn private_words_of_an_edit_or_removal_stay_in_memory() {
    let list = format!("{OAK}{ELM}");
    let edits = [
        ELM.to_owned(),
        list.replace("Trees", "Woods"),
        list.replace("oak", "ash").replace("Trees", "Woods"),
        format!("{ELM}{OAK}"),
    ];
    for after in &edits {
        for restarted in [false, true] {
            let p = Project::new();
            p.history(false);
            fs::write(&p.path, &list).unwrap();
            laws::when(&p.path, "carry", |path| {
                let book = Logbook::beside(&path.with_file_name("settings.json"));
                let open = book.places().pop().unwrap().1;
                assert!(!fs::read_to_string(open).unwrap().contains("Invented"));
            });
            let id = p.edit(after);
            assert!(!p.kept() && p.offered(&id), "{after}");
            // Another change on top, and back, leaves the offer.
            let more = p.edit(&format!("{after}@book{{yew,title={{Invented Hedge}}}}\n"));
            assert_eq!(p.undo(&more).unwrap(), Became::TakenBack);
            assert!(!p.kept() && p.offered(&id), "{after}");
            if restarted {
                held::end();
                assert!(!p.offered(&id) && !p.book.record(&id).unwrap().undoable());
                assert_eq!(p.undo(&id).unwrap_err().kind(), WriteProblem::NothingToUndo);
                assert_eq!(&p.list(), after);
            } else {
                assert_eq!(p.undo(&id).unwrap(), Became::TakenBack, "{after}");
                assert_eq!(p.list(), list);
                assert!(!p.offered(&id) && !held::any());
            }
            assert!(!p.kept() && !p.book.is_open());
        }
    }
}

/// The background process as a command sees it: it answers, it is too slow, or it isn't there.
struct Away(std::sync::Mutex<(Option<std::io::ErrorKind>, std::collections::BTreeMap<PathBuf, String>)>);
static AWAY: Away = Away(std::sync::Mutex::new((None, std::collections::BTreeMap::new())));

impl Away {
    fn says(&self, error: Option<std::io::ErrorKind>) {
        self.0.lock().unwrap().0 = error;
    }
    fn ask<T>(&self, answer: impl FnOnce(&mut std::collections::BTreeMap<PathBuf, String>) -> T) -> std::io::Result<T> {
        let mut held = self.0.lock().unwrap();
        if let Some(error) = held.0 {
            return Err(error.into());
        }
        Ok(answer(&mut held.1))
    }
}

impl held::Keeper for &'static Away {
    fn names(&self, _: &Path) -> std::io::Result<Vec<PathBuf>> {
        self.ask(|held| held.keys().cloned().collect())
    }
    fn words(&self, name: &Path) -> std::io::Result<Option<String>> {
        self.ask(|held| held.get(name).cloned())
    }
    fn keep(&self, name: &Path, words: Option<String>) -> std::io::Result<bool> {
        self.ask(|held| match words {
            Some(words) => held.insert(name.to_owned(), words),
            None => held.remove(name),
        })?;
        Ok(true)
    }
}

#[test]
fn a_command_asks_again_for_words_after_a_failed_connection_and_names_no_undo_that_ends_with_it() {
    use std::io::ErrorKind::{ConnectionRefused, TimedOut};
    held::keep_with(Box::new(&AWAY));
    let p = Project::new();
    p.history(false);
    fs::write(&p.path, format!("{OAK}{ELM}")).unwrap();
    let id = p.edit(ELM);
    assert!(p.book.undo_lasts(&id));
    held::end();
    AWAY.says(Some(TimedOut));
    assert!(!p.offered(&id));
    AWAY.says(None);
    assert!(p.offered(&id));

    // Words of another change under this name change nothing.
    held::end();
    let own = AWAY.ask(|held| held.clone()).unwrap();
    AWAY.ask(|held| held.values_mut().for_each(|words| *words = words.replace("oak", "elm")))
        .unwrap();
    assert!(!p.offered(&id));
    held::end();
    AWAY.ask(|held| *held = own).unwrap();
    assert!(p.offered(&id));

    AWAY.says(Some(ConnectionRefused));
    let id = p.edit(&ELM.replace("Grove", "Garden"));
    assert!(p.offered(&id) && !p.book.undo_lasts(&id));
    let added = p.edit(&format!(
        "{}@book{{yew,title={{Hedge}}}}\n",
        ELM.replace("Grove", "Garden")
    ));
    assert!(p.offered(&added) && !p.book.undo_lasts(&added));
}

#[test]
fn turning_history_off_writes_what_changes_and_goes_on_after_a_stop() {
    let p = Project::new();
    fs::write(&p.path, format!("{OAK}{ELM}")).unwrap();
    let ids = [p.edit(ELM), p.edit(&ELM.replace("Grove", "Garden"))];
    let read = || ids.each_ref().map(|id| fs::read(p.book.place(id)).unwrap());
    let before = read();
    p.history(false);
    let after = read();
    assert!(!p.kept() && ids.iter().zip(&before).zip(&after).all(|((_, a), b)| a != b));
    // As if it was stopped between the two.
    fs::write(p.book.place(&ids[1]), &before[1]).unwrap();
    let first = fs::metadata(p.book.place(&ids[0])).unwrap().modified().unwrap();
    crate::recents::clear_disabled(&p.path.with_file_name("settings.json")).unwrap();
    assert!(!p.kept() && read() == after);
    assert_eq!(fs::metadata(p.book.place(&ids[0])).unwrap().modified().unwrap(), first);
}

#[test]
fn turning_history_off_moves_the_words_from_the_disk_to_memory() {
    for restarted in [false, true] {
        let p = Project::new();
        fs::write(&p.path, format!("{OAK}{ELM}")).unwrap();
        let id = p.edit(ELM);
        assert!(p.kept());
        p.history(false);
        assert!(!p.kept() && p.offered(&id));
        // Asked again, and with history on again, they stay where they are.
        p.history(false);
        p.history(true);
        let more = p.edit(&format!("{ELM}@book{{yew,title={{Hedge}}}}\n"));
        assert!(!p.kept() && p.offered(&id));
        if restarted {
            held::end();
            assert!(!p.offered(&id) && p.offered(&more));
        } else {
            assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
            assert!(p.list().contains(OAK) && p.list().contains("Hedge"));
        }
        assert!(!p.kept());
    }
}

/// The oldest of more than twenty goes from memory too.
#[test]
fn private_words_go_with_the_offer() {
    let p = Project::new();
    p.history(false);
    fs::write(&p.path, OAK).unwrap();
    let id = p.edit(ELM);
    for i in 0..MAX_UNDO {
        assert!(p.offered(&id));
        p.edit(&format!("{}@book{{k{i},title={{Hedge {i}}}}}\n", p.list()));
    }
    assert!(!p.offered(&id) && !p.kept());
}

/// An addition too, although the file still has its words.
#[test]
fn without_history_the_undo_of_an_addition_ends_with_ibis() {
    for restarted in [false, true] {
        let p = Project::new();
        p.history(false);
        let id = p.add();
        assert!(p.offered(&id) && !p.kept());
        let list = p.list();
        if restarted {
            held::end();
            assert!(!p.offered(&id));
            assert_eq!(p.undo(&id).unwrap_err().kind(), WriteProblem::NothingToUndo);
            assert_eq!(p.list(), list);
        } else {
            assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
            assert_eq!(p.list(), "");
        }
        assert!(!p.book.is_open() && !p.kept());
    }
}

/// An entry that somebody gave another key is there still, so Undo never says that nothing is left.
#[test]
fn an_addition_under_another_key_is_changed_not_gone() {
    // The first entry of a new list, and one added to a list that was there.
    for before in [None, Some("@book{moss,title={Invented Moss}}\n")] {
        let p = Project::new();
        match before {
            Some(text) => fs::write(&p.path, text).unwrap(),
            None => fs::remove_file(&p.path).unwrap(),
        }
        let after = format!("{}{OAK}", before.unwrap_or_default());
        let step = bib::step(&p.path, before, &after).unwrap();
        let change = Change::by_person("add", "Add".into(), vec![step]).unwrap();
        let made = p.book.make(&p.files.lock().unwrap(), change, &|| Ok(())).unwrap();
        let renamed = after.replacen("oak", "elder", 1);
        assert_ne!(renamed, after);
        fs::write(&p.path, &renamed).unwrap();
        assert!(!matches!(p.undo(&made.change), Ok(Became::Gone | Became::TakenBack)));
        assert_eq!(p.list(), renamed);
    }
}

#[test]
fn an_old_copy_written_over_an_addition_leaves_it_gone_not_changed() {
    const ELM: &str = "@book{elm,title={Lamps}}\n";
    let old = format!("{OAK}\n@misc{{ash, title = {{Invented Ash}}}}\n");
    // Added to a list, then the old list again; the first entry of a new list, then an empty one.
    for in_place in [false, true] {
        for (before, after, now) in [
            (Some(&*old), format!("{old}{ELM}"), &*old),
            (None, ELM.to_owned(), ""),
            (None, ELM.to_owned(), &*old),
            // The words of an entry were changed, and then the entry left.
            (Some(&*old), old.replace("Ash", "Elm"), OAK),
        ] {
            let p = Project::new();
            match before {
                Some(text) => fs::write(&p.path, text).unwrap(),
                None => fs::remove_file(&p.path).unwrap(),
            }
            let step = bib::step(&p.path, before, &after).unwrap();
            let change = Change::by_person("add", "Add".into(), vec![step]).unwrap();
            let id = p
                .book
                .make(&p.files.lock().unwrap(), change, &|| Ok(()))
                .unwrap()
                .change;
            // Some editors write into the file, others put a new one under its name.
            if in_place {
                fs::write(&p.path, now).unwrap();
            } else {
                let beside = p.path.with_extension("tmp");
                fs::write(&beside, now).unwrap();
                fs::rename(&beside, &p.path).unwrap();
            }
            assert_eq!(p.undo(&id).unwrap(), Became::Gone, "{in_place} {after:?} then {now:?}");
            assert_eq!(fs::read_to_string(&p.path).unwrap(), now);
        }
    }
}
