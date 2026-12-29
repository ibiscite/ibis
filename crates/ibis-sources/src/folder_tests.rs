use super::*;

fn folder(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ibis-folder-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    root
}

#[test]
fn pdfs_are_listed_to_the_depth_limit_without_links_or_hidden_entries() {
    let root = folder("list");
    let mut deep = root.clone();
    for part in ["a", "b", "c", "d", "e"] {
        deep = deep.join(part);
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join(format!("{part}.PDF")), b"%PDF-1.7").unwrap();
    }
    std::fs::write(root.join("tides.pdf"), b"%PDF-1.7").unwrap();
    std::fs::write(root.join("notes.txt"), b"invented").unwrap();
    std::fs::write(root.join(".hidden.pdf"), b"%PDF-1.7").unwrap();
    std::fs::write(root.join("brace{d}.pdf"), b"%PDF-1.7").unwrap();
    std::fs::create_dir_all(root.join(".trash")).unwrap();
    std::fs::write(root.join(".trash/gone.pdf"), b"%PDF-1.7").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("tides.pdf"), root.join("link.pdf")).unwrap();
    let listing = list(&root, &|| false).unwrap();
    assert_eq!(
        listing.pdfs,
        ["a/a.PDF", "a/b/b.PDF", "a/b/c/c.PDF", "a/b/c/d/d.PDF", "tides.pdf"]
    );
    assert!(!listing.cut_short);
    // The fifth level, the hidden file and folder, the braced name and the link.
    assert_eq!(listing.skipped, if cfg!(unix) { 5 } else { 4 });
    assert_eq!(list(&root.join("missing"), &|| false), Err(SourceError::Missing));
    assert_eq!(list(&root, &|| true), Err(SourceError::Cancelled));
    let _ = std::fs::remove_dir_all(&root);
}
