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
fn a_copy_in_the_old_place_is_someone_elses() {
    let p = Project::new();
    let id = p.add();
    fs::rename(&p.path, p.path.with_file_name("moved.bib")).unwrap();
    fs::write(&p.path, OAK).unwrap();
    assert_eq!(p.undo(&id).unwrap(), Became::Changed);
    assert_eq!(fs::read_to_string(&p.path).unwrap(), OAK);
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
    for name in ["paper.org", "paper.tex"] {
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
