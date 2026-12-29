use super::super::tests::two_books;
use super::*;

fn drafts_in(directory: &tempfile::TempDir) -> Drafts {
    Drafts::beside(&directory.path().join("settings.json"))
}

#[test]
fn two_pickers_saving_at_once_keep_the_citations_of_both_libraries() {
    let (_library, engine) = two_books();
    let snapshot = engine.snapshot().unwrap();
    let record = snapshot.objects()[0].object.as_record().unwrap();
    let kept = KeptItem {
        item: record.id.clone(),
        work: ConfirmedWork::read(record),
        details: PickerDetails::default(),
        page_proposed: false,
        origin: Default::default(),
    };
    let directory = tempfile::tempdir().unwrap();
    let libraries = ["harbour.bib", "river.bib"].map(|name| LibrarySetting::Bibtex(name.into()));
    for round in 0..40 {
        let draft = PickerDraft {
            items: vec![kept.clone()],
            keep_order: false,
            held: Some(round.to_string()),
            waiting: None,
        };
        let together = std::sync::Barrier::new(libraries.len());
        std::thread::scope(|scope| {
            for library in &libraries {
                scope.spawn(|| {
                    let drafts = drafts_in(&directory);
                    together.wait();
                    drafts.save(Some(library), &draft).unwrap();
                });
            }
        });
        for library in &libraries {
            let saved = drafts_in(&directory).load(Some(library)).map(|(saved, _)| saved);
            assert_eq!(saved.as_ref(), Some(&draft), "round {round}, {library:?}");
        }
    }
}

#[test]
fn an_empty_or_stale_draft_leaves_nothing_behind() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let drafts = drafts_in(&directory);
    let path = directory.path().join("picker-draft.json");
    drafts.save(None, &PickerDraft::default())?;
    assert!(!path.exists());

    let stale =
        r#"{"version":3,"drafts":[{"library":null,"at_ms":1,"draft":{"items":[],"keep_order":false,"held":null}}]}"#;
    fs::write(&path, stale)?;
    assert_eq!(drafts.load(None), None, "a draft older than ten minutes is ignored");
    drafts.save(None, &PickerDraft::default())?;
    assert!(!path.exists(), "a delivered or emptied citation removes the file");

    fs::write(&path, "not json")?;
    assert_eq!(drafts.load(None), None);
    Ok(())
}
