use super::*;

#[test]
fn manual_zoom_uses_the_page_even_after_the_viewport_changes() {
    assert_eq!(zoom_width(3200, 800_000, 1.25), 3200);
    assert_eq!(zoom_width(400, 800_000, 0.8), 400);
    assert_eq!(zoom_width(3200, 1_000_000, 1.25), 4000);
    assert_eq!(zoom_width(3200, 600_000, 1.25), 3200);
    assert_eq!(zoom_width(300, 800_000, 0.8), 300);
    assert_eq!(zoom_width(800, 800_000, 0.8), 640);
}

#[test]
fn standalone_copies_have_distinct_windows_and_share_a_revision_place() {
    let root = crate::test_support::scratch().unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let open = |name| {
        let path = root.path().join(name);
        std::fs::write(&path, b"%PDF-1.7\nInvented").unwrap();
        engine
            .preview_snapshot(PreviewTarget::File(path), &Cancellation::default())
            .unwrap()
    };
    let (source, revision, _) = open("invented.pdf");
    let (copied, copy_revision, _) = open("copy.pdf");
    assert_ne!(source.identity, copied.identity);
    assert_eq!(revision, copy_revision);
    assert_eq!(source.place_key(), copied.place_key());
}

fn target(attachment: Option<Fingerprint>) -> PreviewTarget {
    PreviewTarget::Item {
        item: ItemSelector::Key("two".into()),
        attachment,
    }
}

#[test]
fn resolves_the_exact_attachment_without_extraction_and_refuses_replacements() {
    let root = crate::test_support::scratch().unwrap();
    let path = root.path().join("two.bib");
    std::fs::write(
        &path,
        "@book{two,title={Two},file={:main.pdf:PDF;:other.pdf:PDF;:missing.pdf:PDF}}",
    )
    .unwrap();
    let a = b"%PDF-1.7\nfirst";
    let b = b"%PDF-1.7\nother";
    std::fs::write(root.path().join("main.pdf"), a).unwrap();
    std::fs::write(root.path().join("other.pdf"), b).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    let cancel = Cancellation::default();
    engine.open_file_id(&path, &cancel).unwrap();
    let (info, _, bytes) = engine.preview_snapshot(target(None), &cancel).unwrap();
    assert_eq!(info.attachments.len(), 3);
    assert_eq!(info.title.as_deref(), Some("Two"));
    assert_eq!(bytes, a);
    assert_eq!(info.selected.as_ref(), Some(&info.attachments[0].id));
    let other = info.attachments[1].id.clone();
    let read_other = || engine.preview_snapshot(target(Some(other.clone())), &cancel);
    let (previous, previous_revision, bytes) = read_other().unwrap();
    assert_eq!(bytes, b);
    let previous_place = previous.place_key();
    let places = crate::picker::PdfPlaces::beside(&root.path().join("settings.json"));
    let position = ibis_core::contract::preview::PreviewPlace { page: 1, y: 40_000 };
    places
        .remember_reader(
            &ibis_core::contract::picker::PickerPdfPlaceRequest {
                key: previous_place.clone(),
                page: 1,
                printed: None,
            },
            false,
            &previous_revision,
            position,
        )
        .unwrap();
    assert_eq!(
        engine
            .preview_snapshot(target(Some(Fingerprint::of_bytes(b"unknown"))), &cancel)
            .unwrap_err(),
        PreviewError::Stale
    );
    assert_eq!(info.attachments[2].availability, TextAvailability::Missing);
    assert_eq!(
        engine
            .preview_snapshot(target(Some(info.attachments[2].id.clone())), &cancel)
            .unwrap_err(),
        PreviewError::File(TextAvailability::Missing)
    );
    std::fs::write(root.path().join("other.pdf"), b"%PDF-new").unwrap();
    let (new, revision, _) = read_other().unwrap();
    assert_eq!(new.identity, previous.identity);
    assert_eq!(new.place_key(), previous_place);
    assert_eq!(places.reader_place(&new.place_key(), &revision), None);
    assert_eq!(
        places.reader_place(&previous_place, &previous_revision),
        Some((position, None))
    );
    assert_eq!(new.selected, Some(other.clone()));
    assert_ne!(revision, Fingerprint::of_bytes(b));
    std::fs::write(&path, "@book{two,title={Changed},file={:main.pdf:PDF}}").unwrap();
    assert!(read_other().is_err());
    std::fs::write(
        &path,
        "@book{two,title={Two},file={:other.pdf:PDF;:main.pdf:PDF;:missing.pdf:PDF}}",
    )
    .unwrap();
    engine.open_file_id(&path, &cancel).unwrap();
    // An open window's name for a PDF still finds it, wherever it is listed.
    assert_eq!(read_other().unwrap().0.path, new.path);
    let (reordered, reordered_revision, bytes) = engine.preview_snapshot(target(None), &cancel).unwrap();
    assert_eq!(reordered.identity, new.identity);
    assert_eq!(reordered_revision, revision);
    assert_eq!(bytes, b"%PDF-new");
}

#[cfg(unix)]
#[test]
fn library_reach_and_standalone_local_file_checks_are_preserved() {
    let folder = crate::test_support::scratch().unwrap();
    let library = folder.path().join("library");
    std::fs::create_dir(&library).unwrap();
    let external = folder.path().join("external.pdf");
    std::fs::write(&external, b"%PDF-invented").unwrap();
    let path = library.join("library.bib");
    std::fs::write(
        &path,
        format!("@book{{two,title={{Two}},file={{:{}:PDF}}}}", external.display()),
    )
    .unwrap();
    let engine = Engine::new().unwrap();
    let cancel = Cancellation::default();
    engine.open_file_id(&path, &cancel).unwrap();
    assert_eq!(
        engine.preview_snapshot(target(None), &cancel).unwrap_err(),
        PreviewError::File(TextAvailability::OutsideLibrary)
    );
    // Ibis may not read it, and the person may still open it.
    let tried = Mutex::default();
    engine
        .preview_snapshot_noting(target(None), None, &tried, &cancel)
        .unwrap_err();
    assert_eq!(
        tried.into_inner().unwrap().file,
        Some(ibis_sources::real_path(&external).unwrap())
    );
    let link = library.join("link.pdf");
    std::os::unix::fs::symlink(&external, &link).unwrap();
    assert!(engine.preview_snapshot(PreviewTarget::File(link), &cancel).is_err());
    let standalone = Engine::new().unwrap();
    let (source, _, _) = standalone
        .preview_snapshot(PreviewTarget::File(external), &cancel)
        .unwrap();
    assert!(source.reference.is_none());
    let (allowed, digest, _) = engine
        .clone()
        .with_attachment_text_outside_library(true)
        .preview_snapshot(target(None), &cancel)
        .unwrap();
    assert!(crate::service::reading::stage_share(&engine, &allowed, &digest).is_err());
}

#[test]
fn recovery_removes_abandoned_tiles_but_preserves_live_decoders() {
    let root = crate::test_support::scratch().unwrap();
    let new_cache = || cache::Cache::new_in(16, Some(root.path())).unwrap();
    let abandoned = root.path().join("ibis-tiles-abandoned");
    std::fs::create_dir(&abandoned).unwrap();
    std::fs::write(abandoned.join("owner"), []).unwrap();
    std::fs::write(abandoned.join("stale.bgra"), [1; 8]).unwrap();
    let unrelated = root.path().join("ibis-tiles-other");
    std::fs::create_dir(&unrelated).unwrap();
    let mut first = new_cache();
    assert!(!abandoned.exists());
    let clip = PixelRect {
        x: 0,
        y: 0,
        width: 1,
        height: 2,
    };
    let key = cache::Key {
        revision: Fingerprint::of_bytes(b"page"),
        renderer: "invented",
        tile: Tile {
            page: 1,
            scale: 1000,
            clip: Some(clip),
        },
        rotation: 0,
    };
    let lease = first.put(key, clip, &[3; 8]).unwrap();
    let file = lease.path().to_owned();
    drop(first);
    let _second = new_cache();
    assert_eq!(std::fs::read(&file).unwrap(), [3; 8]);
    assert!(unrelated.exists());
    drop(lease);
    assert!(!file.exists());
}

#[test]
fn inferred_contents_keep_one_running_head_on_each_side_and_every_chapter() {
    fn titles(pages: &[(&str, &str)]) -> Vec<String> {
        let mut entries = Vec::new();
        let mut first = Vec::new();
        for (i, &(head, chapter)) in pages.iter().enumerate() {
            let mut words = PageText {
                text: String::new(),
                chars: vec![],
                runs: vec![],
            };
            for (line, top, font_size) in [
                (head, 20_000, 20),
                (chapter, 90_000, 16),
                (
                    "The tide reached the old stone steps as the sun rose above the harbour.",
                    120_000,
                    10,
                ),
            ] {
                let start = words.chars.len() as u32;
                words.text.push_str(line);
                words
                    .chars
                    .extend(line.chars().map(|_| PreviewChar { rect: None, font_size }));
                words.runs.push(PreviewRun {
                    start,
                    end: words.chars.len() as u32,
                    rect: PreviewRect {
                        left: 0,
                        top,
                        right: 200_000,
                        bottom: top + 12_000,
                    },
                });
            }
            inferred_headings(i as u32 + 1, &words, &mut entries, &mut first);
        }
        trim_running_heads(&mut entries, &first, pages.len() as u32);
        entries.into_iter().map(|entry| entry.title).collect()
    }
    assert_eq!(
        titles(&[
            ("Results", "One"),
            ("Methods", "Two"),
            ("Results", "Three"),
            ("Conclusion", "Four")
        ]),
        [
            "Results",
            "One",
            "Methods",
            "Two",
            "Results",
            "Three",
            "Conclusion",
            "Four"
        ]
    );
    assert_eq!(
        titles(&[("Tides", "One"), ("Vale", "Two"), ("Tides", "Three")]),
        ["Tides", "One", "Vale", "Two", "Three"]
    );
    assert_eq!(
        titles(&[("Tides", "One"), ("Vale", "Two"), ("Tides", "Three"), ("Vale", "Four")]),
        ["Tides", "One", "Vale", "Two", "Three", "Four"]
    );
    assert_eq!(
        titles(&[
            ("Tides", "One"),
            ("Vale", "Two"),
            ("Tides", "Three"),
            ("Vale", "Four"),
            ("Tides", "Five")
        ]),
        ["Tides", "One", "Vale", "Two", "Three", "Four", "Five"]
    );
    assert_eq!(
        titles(&[("Tides", "One"), ("Tides", "Tides"), ("Tides", "Three")]),
        ["Tides", "One", "Tides", "Three"]
    );
    assert_eq!(
        titles(&[
            ("The Tidal Notebook", "Measuring the shoreline"),
            ("The Tidal Notebook", "The edge of the harbour"),
            ("The Tidal Notebook", "The last marker"),
        ]),
        [
            "The Tidal Notebook",
            "Measuring the shoreline",
            "The edge of the harbour",
            "The last marker"
        ]
    );
}
