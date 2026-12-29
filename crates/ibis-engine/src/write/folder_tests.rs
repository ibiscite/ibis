use super::*;
use ibis_core::contract::Fingerprint;

#[test]
fn folder_identity_follows_the_directory_and_detects_its_replacement() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("Papers");
    let moved = root.path().join("Moved");
    std::fs::create_dir(&path).unwrap();
    let identity = FileIdentity::of(&path, true).unwrap();
    std::fs::write(path.join("atlas.pdf"), b"%PDF-1.7\n").unwrap();
    assert_eq!(FileIdentity::of(&path, true).as_ref(), Some(&identity));
    std::fs::rename(&path, &moved).unwrap();
    assert_eq!(FileIdentity::of(&moved, true).as_ref(), Some(&identity));
    std::fs::create_dir(&path).unwrap();
    assert_ne!(FileIdentity::of(&path, true), Some(identity));
    assert_eq!(FileIdentity::of(&path.join("missing"), true), None);
    assert_eq!(FileIdentity::of(&moved.join("atlas.pdf"), true), None);
    assert!(!path.join(LIBRARY_FILE).exists());
}

#[test]
fn keeping_a_pdf_skips_the_key_of_a_missing_parent() {
    let root = crate::test_support::scratch().unwrap();
    let folder = root.path();
    let path = folder.join(LIBRARY_FILE);
    std::fs::write(&path, "@inbook{leaf,title={Leaves},crossref={rocks}}\n").unwrap();
    // An unreadable PDF gets its key from the file name.
    std::fs::write(folder.join("Rocks.pdf"), b"damaged").unwrap();
    let engine = Engine::new()
        .unwrap()
        .without_file_watches()
        .with_pdf_reader(PdfReader::new(folder.join("unused-reader")));
    let store = Proposals::new(folder.join("proposals"));
    let report = engine
        .keep_folder(&store, folder, &BTreeSet::new(), &Cancellation::default())
        .unwrap();
    assert_eq!(report.kept, 1);
    let text = std::fs::read_to_string(path).unwrap();
    let file = BibFile::read(&text).unwrap();
    assert!(!file.key_taken("rocks") && file.key_taken("rocksa"), "{text}");
}

#[test]
fn first_keep_preserves_a_bibliography_created_after_its_final_check() {
    let root = crate::test_support::scratch().unwrap();
    let path = root.path().join(LIBRARY_FILE);
    let store = Proposals::new(root.path().join("proposals"));
    let store = store.lock().unwrap();
    let competing = "@book{mine, title={An Invented Existing Book}}";
    let ours = "@book{kept, title={An Invented Kept Book}}";
    let result = publish_library(&store, &path, None, ours, || {
        assert!(!path.exists());
        std::fs::write(&path, competing).unwrap();
        Ok(())
    });
    assert_eq!(std::fs::read_to_string(&path).unwrap(), competing);
    assert_eq!(result, Err(WriteProblem::FolderChanged.into()));

    // The next keep can append, with the newly present bibliography as its backup.
    let appended = format!("{competing}\n{ours}");
    publish_library(&store, &path, Some(competing), &appended, || Ok(())).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), appended);
    let backups = root.path().join("library-backups");
    let library = std::fs::read_dir(backups).unwrap().next().unwrap().unwrap();
    let backup = std::fs::read_dir(library.path()).unwrap().next().unwrap().unwrap();
    assert_eq!(std::fs::read_to_string(backup.path()).unwrap(), competing);
}

fn details() -> PdfDetails {
    PdfDetails {
        revision: Fingerprint::of_bytes(b"invented"),
        pages: 3,
        title: Some("An Invented Atlas of Tides".into()),
        authors: vec!["Ada Lee".into(), "Venn-Harrow, Bo".into(), "Quillfeather".into()],
        container: Some("Journal of Invented Oceans".into()),
        publisher: None,
        volume: Some("12".into()),
        issue: None,
        page: Some("101-119".into()),
        issued: Some("2026-05".into()),
        doi: Some("10.5555/invented.atlas".into()),
        page_doi: Some("10.5555/never.written".into()),
        arxiv: None,
        page_arxiv: None,
    }
}

#[test]
fn an_entry_holds_only_what_the_pdf_said_and_its_file() {
    let fields = csl(&details());
    assert_eq!(fields["type"], "article-journal");
    assert_eq!(
        fields["author"],
        json!([{"family": "Lee", "given": "Ada"}, {"family": "Venn-Harrow", "given": "Bo"}, {"literal": "Quillfeather"}])
    );
    assert_eq!(fields["issued"], json!({"date-parts": [[2026, 5]]}));
    assert!(!fields.contains_key("publisher") && !fields.contains_key("issue"));
    // A DOI printed on the first page is a candidate, never the record's.
    assert_eq!(fields["DOI"], "10.5555/invented.atlas");
    let text = entry(&BibFile::read("").unwrap(), "lee2026invented", fields, "maps/atlas.pdf").unwrap();
    assert!(
        text.starts_with("@article{lee2026invented,\n  file = {:./maps/atlas.pdf:application/pdf},\n"),
        "{text}"
    );
    assert!(!text.contains("never.written"));
    let file = BibFile::read(&text).unwrap();
    assert!(file.key_taken("lee2026invented"));
}
