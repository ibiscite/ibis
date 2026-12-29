use ibis_core::contract::{Availability, LibraryObject};

#[test]
fn a_backup_with_an_entry_past_the_read_limit_is_reported_as_cut_short() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("refs.bak");
    let mut text = "@comment{Invented note}\n".repeat(ibis_sources::MAX_LIBRARY_RECORDS + 1);
    text.push_str("@book{one,title={Invented book}}");
    std::fs::write(&path, text)?;
    assert!(ibis_sources::load_file(&path)?.cut_short);
    Ok(())
}

#[test]
fn a_bibtex_attachment_is_found_without_publishing_its_name_or_folder() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("synthetic.pdf"), b"invented attachment")?;
    let path = dir.path().join("synthetic.bib");
    std::fs::write(&path, "@book{one,title={Invented},file={synthetic.pdf}}\n")?;
    let loaded = ibis_sources::load_file(&path)?;
    assert!(loaded.snapshot.objects().iter().any(|item| matches!(&item.object, LibraryObject::Attachment(attachment) if attachment.availability == Availability::OnDisk)));
    let wire = serde_json::to_string(&loaded.snapshot)?;
    assert!(!wire.contains(dir.path().to_string_lossy().as_ref()));
    assert!(!wire.contains("synthetic.pdf"));
    Ok(())
}

#[test]
fn record_keys_cannot_collide_with_generated_attachment_keys() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@book{one,file={missing.pdf}}\n@book{attachment:record:one:0,title={Synthetic}}",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 3);
    assert!(loaded.snapshot.objects().iter().any(|item|matches!(&item.object,LibraryObject::Attachment(attachment) if attachment.availability==Availability::BrokenLink)));
    Ok(())
}

#[test]
fn preserved_parser_keeps_exact_csl_meaning_of_invented_examples() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;
    let examples = [
        "@book{one,title={An Invented {DNA} Study},author={Example, Ada and {Synthetic Organization} and others},date={2024-02-29},publisher={Invented Press},isbn={9780000000002},langid={english}}",
        "@article{two,title={Synthetic \\emph{in vivo} Study},journaltitle={Invented Journal},author={van Example, Ada},date={2023-02-30},pages={12--20},volume={2},number={3},doi={10.0000/synthetic},url={https://example.invalid/synthetic},keywords={one,two}}",
        "@xdata{base,publisher={Synthetic Press},date={2020-02-05}}\n@incollection{three,title={Invented Chapter},booktitle={Synthetic Book},xdata={base},month=mar,editor={Example, Bert},translator={Example, Cora}}",
        "@string{press={Invented Press}}\n@book{four,title={Synthetic},publisher=press,date={2001/2003},origdate={1900~},urldate={2026-10-26}}",
        "@book{five,title={Étude fictive},language={fr-FR},author={范, 明},shorttitle={Fictive},abstract={Invented abstract}}",
    ];
    let expected = [
        serde_json::json!({"ISBN":"9780000000002","author":[{"family":"Example","given":"Ada"},{"literal":"Synthetic Organization"},{"literal":"others"}],"citation-key":"one","id":"one","issued":{"date-parts":[[2024,2,29]]},"language":"en-US","publisher":"Invented Press","title":"An Invented <span class=\"nocase\">DNA</span> Study","type":"book"}),
        serde_json::json!({"DOI":"10.0000/synthetic","URL":"https://example.invalid/synthetic","author":[{"family":"Example","given":"Ada","non-dropping-particle":"van"}],"citation-key":"two","container-title":"Invented Journal","id":"two","issue":"3","issued":{"date-parts":[[2023,2]]},"keyword":"one, two","page":"12–20","title":"Synthetic <i>in vivo</i> Study","type":"article-journal","volume":"2"}),
        serde_json::json!({"citation-key":"three","container-title":"Synthetic Book","editor":[{"family":"Example","given":"Bert"}],"id":"three","issued":{"date-parts":[[2020,3,5]]},"publisher":"Synthetic Press","title":"Invented Chapter","translator":[{"family":"Example","given":"Cora"}],"type":"chapter"}),
        serde_json::json!({"accessed":{"date-parts":[[2026,10,26]]},"citation-key":"four","id":"four","issued":{"date-parts":[[2001],[2003]]},"original-date":{"circa":true,"date-parts":[[1900]]},"publisher":"Invented Press","title":"Synthetic","type":"book"}),
        serde_json::json!({"abstract":"Invented abstract","author":[{"family":"范","given":"明"}],"citation-key":"five","id":"five","language":"fr-FR","title":"Étude fictive","title-short":"Fictive","type":"book"}),
    ];
    let dir = tempfile::tempdir()?;
    for (index, (text, expected)) in examples.into_iter().zip(expected).enumerate() {
        let path = dir.path().join("synthetic.bib");
        std::fs::write(&path, text)?;
        let actual = ibis_sources::load_file(&path)?;
        let expected = BTreeMap::from([(
            expected["citation-key"].as_str().unwrap_or_default().to_owned(),
            expected,
        )]);
        let actual: BTreeMap<_, _> = actual
            .snapshot
            .objects()
            .iter()
            .filter_map(|item| match &item.object {
                LibraryObject::Record(record) => Some((
                    record.citation_key().ok().flatten().unwrap_or_default().to_owned(),
                    serde_json::to_value(&record.csl),
                )),
                _ => None,
            })
            .map(|(key, value)| value.map(|value| (key, value)))
            .collect::<Result<_, _>>()?;
        assert_eq!(actual, expected, "invented case {index}");
    }
    Ok(())
}

#[test]
fn deeply_nested_custom_json_is_private_and_does_not_hide_other_records() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.json");
    let depth = 20_000;
    let text = format!(
        "[{{\"id\":\"deep\",\"type\":\"book\",\"custom\":{}null{}}},{{\"id\":\"good\",\"type\":\"book\",\"title\":\"Synthetic\"}}]",
        "[".repeat(depth),
        "]".repeat(depth)
    );
    std::fs::write(&path, text)?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 2);
    assert!(!loaded.warnings.is_empty());
    let wire = serde_json::to_string(&loaded.snapshot)?;
    assert!(!wire.contains("custom"));
    Ok(())
}

#[test]
fn remote_and_ambiguous_attachment_locations_never_become_local_paths() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.json");
    std::fs::write(
        &path,
        r#"[{"id":"one","type":"book","file":"https://example.invalid/synthetic.pdf;\\\\synthetic.invalid\\share\\file.pdf;ambiguous:thing:else"}]"#,
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    let states: Vec<_> = loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Attachment(attachment) => Some(attachment.availability),
            _ => None,
        })
        .collect();
    assert_eq!(
        states,
        [Availability::Online, Availability::Unknown, Availability::Unknown]
    );
    let wire = serde_json::to_string(&loaded.snapshot)?;
    assert!(!wire.contains("synthetic.invalid"));
    assert!(!loaded.warnings.is_empty());
    Ok(())
}

#[test]
fn relative_file_urls_stay_in_private_provenance() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.json");
    for url in [
        "~/invented/private.pdf",
        "../invented/private.pdf",
        "./invented/private.pdf",
        "C:invented.pdf",
        r"\invented\private.pdf",
        r"papers\private.pdf",
        "papers/private.pdf",
        "zotero://open-pdf/library/items/INVENTED",
        "papers.zip",
        "x-devonthink-item://INVENTED",
    ] {
        std::fs::write(
            &path,
            serde_json::to_string(&serde_json::json!([{"id":"one","type":"book","URL":url}]))?,
        )?;
        let loaded = ibis_sources::load_file(&path)?;
        let wire = serde_json::to_string(&loaded.snapshot)?;
        assert!(!wire.contains("URL"), "local URL was published");
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.code == ibis_sources::WarningCode::Field)
        );
        assert!(matches!(loaded.snapshot.objects()[0].object, LibraryObject::Record(_)));
    }
    for url in [
        "https://example.invalid/invented.pdf",
        "ftp://example.invalid/paper.pdf",
        "mailto:invented@example.invalid",
        "https://doi.org/10.1000/invented",
    ] {
        std::fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!([{"id":"online","type":"book","URL":url}]))?,
        )?;
        let online = ibis_sources::load_file(&path)?;
        assert!(serde_json::to_string(&online.snapshot)?.contains(url));
        assert!(online.warnings.is_empty());
    }
    Ok(())
}

/// Text a caller holds reads as the same file would, apart from what needs the
/// file itself: its identity, attachments and proposals.
#[test]
fn text_reads_as_its_file_does() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for (name, text) in [
        ("damaged.bib", include_str!("../../../fixtures/bibtex/damaged.bib")),
        (
            "real-world.bib",
            include_str!("../../../fixtures/bibtex/real-world.bib"),
        ),
        ("damaged.ris", include_str!("../../../fixtures/ris/damaged.ris")),
        ("damaged.csv", include_str!("../../../fixtures/csv/damaged.csv")),
    ] {
        let path = dir.path().join(name);
        std::fs::write(&path, text)?;
        let file = ibis_sources::load_file(&path)?;
        let library = ibis_core::contract::LibraryId::digest(name.as_bytes());
        let held = ibis_sources::load_text(library.clone(), name, text)?;
        let csl = |loaded: &ibis_sources::LoadedLibrary| -> Vec<serde_json::Value> {
            loaded
                .snapshot
                .objects()
                .iter()
                .filter_map(|object| match &object.object {
                    LibraryObject::Record(record) => Some(serde_json::to_value(&record.csl).ok()?),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(csl(&held), csl(&file), "{name}");
        assert_eq!(held.warnings, file.warnings, "{name}");
        assert_eq!(
            held.damaged_keys.keys().collect::<Vec<_>>(),
            file.damaged_keys.keys().collect::<Vec<_>>()
        );
        assert!(
            held.snapshot
                .objects()
                .iter()
                .all(|object| object.object.id().library == library)
        );
        assert!(!held.capabilities.contains(&ibis_sources::SourceCapability::Proposals));
    }
    let too_large = " ".repeat(usize::try_from(ibis_sources::MAX_LIBRARY_BYTES)? + 1);
    assert!(matches!(
        ibis_sources::load_text(ibis_core::contract::LibraryId::digest(b"large"), "refs.bib", &too_large),
        Err(ibis_sources::SourceError::TooLarge)
    ));
    Ok(())
}
