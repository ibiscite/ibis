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
        let root = dir.path().canonicalize().unwrap();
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
        let before = fs::read_to_string(&self.path).unwrap();
        let step = bib::step(&self.path, Some(&before), after).unwrap();
        let change = Change::by_person("edit", "Edit".into(), vec![step]).unwrap();
        self.book
            .make(&self.files.lock().unwrap(), change, &|| Ok(()))
            .unwrap()
            .change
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
fn a_restored_copy_at_the_same_path_keeps_entry_undo() {
    let p = Project::new();
    let id = p.add();
    let backup = p.path.with_file_name("backup.bib");
    fs::rename(&p.path, &backup).unwrap();
    fs::copy(&backup, &p.path).unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), "");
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
fn an_editor_can_replace_the_file_to_save_a_note() {
    let p = Project::new();
    let id = p.add();
    let new = p.path.with_file_name("editor.bib");
    fs::write(&new, format!("{OAK}% My note\n")).unwrap();
    fs::rename(new, &p.path).unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::TakenBack);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), "% My note\n");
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
