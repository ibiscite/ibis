use ibis_core::contract::{Availability, LibraryObject};

#[test]
fn an_editor_role_warning_does_not_guess_the_source_field() -> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::WarningCause;

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("refs.bib");
    std::fs::write(
        &path,
        "@book{one,title={Invented reference},editora={Sample, Reader},editoratype={invented-role}}",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert!(loaded.warnings.iter().any(|warning| {
        warning.cause == Some(WarningCause::Role) && warning.line == Some(1) && warning.field.is_none()
    }));
    assert!(
        matches!(&loaded.snapshot.objects()[0].object, LibraryObject::Record(record)
        if record.csl.get("contributor").and_then(serde_json::Value::as_array).is_some_and(|people| people.len() == 1))
    );
    Ok(())
}
use ibis_sources::WarningCause;

#[test]
fn bibtex_diagnostics_name_only_known_fields() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invented.bib");
    std::fs::write(
        &path,
        "@book{one,title={Visible} # missing,invented-private-field=missing}\n\
         @book{two,invented-private-field}\n\
         @book{three,TiTle}",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    for (line, cause, field) in [
        (1, WarningCause::Abbreviation, Some("title")),
        (1, WarningCause::Abbreviation, None),
        (2, WarningCause::MissingValue, None),
        (3, WarningCause::MissingValue, Some("title")),
    ] {
        assert!(
            loaded.warnings.iter().any(|warning| {
                warning.line == Some(line) && warning.cause == Some(cause) && warning.field.as_deref() == field
            }),
            "{line}, {cause:?}, {field:?}: {:?}",
            loaded.warnings
        );
    }
    assert!(!serde_json::to_string(&loaded.warnings)?.contains("invented-private-field"));
    Ok(())
}

#[test]
fn inherited_bibtex_warnings_point_to_the_entry_with_the_problem() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invented.bib");
    std::fs::write(
        &path,
        "@book{child,title={Visible},xdata={parent}}\n\
         @xdata{parent,title=missing,xdata={nested}}\n\
         @xdata{nested,xdata={unknown}}\n\
         @book{other,title={Another},crossref={anchor}}\n\
         @book{anchor,title={Root},xdata={absent}}",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 3);
    assert!(loaded.snapshot.objects().iter().any(|entry| matches!(&entry.object,
        LibraryObject::Record(record) if record.csl.get("title").and_then(serde_json::Value::as_str) == Some("Visible"))));
    for (line, cause, field) in [
        (2, WarningCause::Abbreviation, "title"),
        (3, WarningCause::Inheritance, "xdata"),
        (5, WarningCause::Inheritance, "xdata"),
    ] {
        assert!(
            loaded.warnings.iter().any(|warning| {
                warning.line == Some(line) && warning.cause == Some(cause) && warning.field.as_deref() == Some(field)
            }),
            "{line}, {cause:?}, {field}: {:?}",
            loaded.warnings
        );
    }
    assert!(
        !loaded
            .warnings
            .iter()
            .any(|warning| matches!(warning.line, Some(1 | 4)))
    );
    Ok(())
}

#[test]
fn unknown_file_names_require_reference_entry_blocks() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let mut outcomes = Vec::new();
    for name in ["notes.xyz", "library"] {
        let path = dir.path().join(name);
        for text in [
            "Invented notes without references.",
            "",
            "@COMMENT{A note with @book{hidden,title={Not an entry}}}\n@PREAMBLE{\"Invented\"}\n@STRING{press={Invented Press}}",
            "@comment{An unclosed invented note",
        ] {
            std::fs::write(&path, text)?;
            outcomes.push((name, ibis_sources::load_file(&path).err()));
            outcomes.push((name, ibis_sources::reload_file(&path).err()));
        }
    }
    assert!(
        outcomes
            .iter()
            .all(|(_, error)| *error == Some(ibis_sources::SourceError::UnknownFormat)),
        "unknown names must be refused rather than opened empty: {outcomes:?}"
    );
    Ok(())
}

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
fn nonempty_json_without_csl_records_is_a_format_error_but_empty_libraries_are_allowed()
-> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::SourceError;
    let dir = tempfile::tempdir()?;
    for extension in ["json", "csljson"] {
        let path = dir.path().join(format!("synthetic.{extension}"));
        for text in [r#"[{"theme":"dark"}]"#, "[null, 1, []]", r#"[{"id":"no-type"}]"#] {
            std::fs::write(&path, text)?;
            assert_eq!(ibis_sources::load_file(&path).err(), Some(SourceError::InvalidData));
            assert_eq!(ibis_sources::reload_file(&path).err(), Some(SourceError::InvalidData));
        }
        for text in ["", " \n", "[]", "[ \n ]"] {
            std::fs::write(&path, text)?;
            assert!(ibis_sources::load_file(&path)?.snapshot.objects().is_empty());
            assert!(ibis_sources::reload_file(&path)?.snapshot.objects().is_empty());
        }
        std::fs::write(&path, r#"[{"theme":"dark"},{"id":"synthetic","type":"book"}]"#)?;
        let loaded = ibis_sources::load_file(&path)?;
        assert_eq!(loaded.snapshot.objects().len(), 1);
        assert!(!loaded.warnings.is_empty());
    }
    Ok(())
}

#[test]
fn damaged_bibtex_keeps_records_and_private_attachments() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    std::fs::write(dir.path().join("synthetic.pdf"), b"invented attachment")?;
    let path = dir.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@book{one,title={Invented},file={synthetic.pdf}}\n@book{broken,title={Unclosed}\n@book{two,title={Second}}\n",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    let records: Vec<_> = loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        })
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].citation_key()?, Some("one"));
    assert!(!loaded.warnings.is_empty());
    assert!(loaded.snapshot.objects().iter().any(|item| matches!(&item.object, LibraryObject::Attachment(attachment) if attachment.availability == Availability::OnDisk)));
    let wire = serde_json::to_string(&loaded.snapshot)?;
    assert!(!wire.contains(dir.path().to_string_lossy().as_ref()));
    assert!(!wire.contains("synthetic.pdf"));
    Ok(())
}

#[test]
fn csl_json_keys_come_only_from_citation_key_and_lines_are_exact() -> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::WarningCode;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.json");
    std::fs::write(
        &path,
        "[\n {\"id\":\"native\",\"citation-key\":\"Chosen2026\",\"type\":\"book\",\"title\":\"Invented\",\"custom\":{\"path\":\"/invented/private\"}},\n {\"id\":7,\"type\":\"article-journal\"},\n {\"id\":\"twice\",\"type\":\"book\"},\n {\"type\":\"book\"},\n {\"id\":\"partial\",\"type\":\"book\",\"title\":{}},\n {\"id\":\"last\",\"type\":\"book\",\"URL\":\"file:///invented/private\"},\n {\"id\":\"twice\",\"citation-key\":\"Later2026\",\"type\":\"book\"}\n]",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    let records: Vec<_> = loaded
        .snapshot
        .objects()
        .iter()
        .filter_map(|item| match &item.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        })
        .collect();
    assert_eq!(records.len(), 4);
    assert_eq!(
        records
            .iter()
            .find(|record| record.id.key == "record:native")
            .and_then(|record| record.citation_key().ok().flatten()),
        Some("Chosen2026")
    );
    assert_eq!(
        records
            .iter()
            .find(|record| record.id.key == "record:7")
            .map(|record| record.citation_key()),
        Some(Ok(None)),
        "an id is not a key"
    );
    // A repeated id refuses every record under it, naming each line.
    assert!(records.iter().all(|record| record.id.key != "record:twice"));
    for line in [4, 8] {
        assert!(
            loaded
                .warnings
                .iter()
                .any(|warning| warning.code == WarningCode::DuplicateKey
                    && warning.line == Some(line)
                    && warning.key.as_deref() == Some("twice"))
        );
    }
    assert!(
        loaded
            .warnings
            .iter()
            .any(|warning| warning.code == WarningCode::Syntax && warning.line == Some(5))
    );
    let wire = serde_json::to_string(&loaded.snapshot)?;
    assert!(!wire.contains("/invented/private"));
    assert!(records.iter().any(|record| record.id.key == "record:native"));
    Ok(())
}

#[test]
fn file_identity_survives_edits_and_follows_the_canonical_location() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.bib");
    std::fs::write(&path, "@book{one,title={First}}")?;
    let first = ibis_sources::load_file(&path)?;
    std::fs::write(&path, "@book{one,title={Changed}}")?;
    let second = ibis_sources::load_file(&path)?;
    assert_eq!(first.library, second.library);
    assert_ne!(first.snapshot.fingerprints(), second.snapshot.fingerprints());
    let moved = dir.path().join("moved.bib");
    std::fs::rename(path, &moved)?;
    assert_ne!(second.library, ibis_sources::load_file(&moved)?.library);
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
fn duplicate_json_fields_are_refused_without_guessing_a_key() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.json");
    std::fs::write(
        &path,
        r#"[{"id":"ambiguous","type":"book","citation-key":"First","citation-key":"Second"},{"id":"good","type":"book"}]"#,
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 1);
    assert!(!loaded.warnings.is_empty());
    Ok(())
}

#[test]
fn huge_fields_non_files_invalid_utf8_and_empty_libraries_have_explicit_outcomes()
-> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::SourceError;
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.bib");
    assert_eq!(ibis_sources::load_file(dir.path()).err(), Some(SourceError::NotRegular));
    std::fs::write(&path, [0xff])?;
    assert_eq!(ibis_sources::load_file(&path).err(), Some(SourceError::Unreadable));
    std::fs::write(&path, "")?;
    assert!(ibis_sources::load_file(&path)?.snapshot.objects().is_empty());
    std::fs::write(
        &path,
        format!(
            "@book{{huge,title={{{}}},publisher={{Synthetic Press}}}}\n@book{{last,title={{Last}}}}",
            "x".repeat(128 * 1024)
        ),
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 2);
    assert!(!loaded.warnings.is_empty());
    let file = std::fs::OpenOptions::new().write(true).truncate(true).open(&path)?;
    file.set_len(ibis_sources::MAX_LIBRARY_BYTES + 1)?;
    drop(file);
    assert_eq!(ibis_sources::load_file(&path).err(), Some(SourceError::TooLarge));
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
fn invalid_bibtex_native_key_does_not_discard_adjacent_records() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("synthetic.bib");
    std::fs::write(
        &path,
        "@book{first,title={Invented}}\n@book{bad\0key,title={Damaged}}\n@book{last,title={Other}}",
    )?;
    let loaded = ibis_sources::load_file(&path)?;
    assert_eq!(loaded.snapshot.objects().len(), 2);
    assert!(
        loaded
            .warnings
            .iter()
            .any(|warning| warning.code == ibis_sources::WarningCode::Syntax && warning.line == Some(2))
    );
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

#[test]
fn record_caps_keep_the_same_bounded_prefix_on_open_and_reload() -> Result<(), Box<dyn std::error::Error>> {
    const LIMIT: usize = ibis_sources::MAX_LIBRARY_RECORDS;
    let dir = tempfile::tempdir()?;
    for extension in ["json", "bib"] {
        let path = dir.path().join(format!("synthetic.{extension}"));
        let entries = (0..=LIMIT)
            .map(|index| {
                if extension == "bib" {
                    // Real entries carry fields; the work budget scales with them.
                    format!("@misc{{k{index}, title = {{Synthetic title {index} for the record cap}}}}\n")
                } else {
                    format!(r#"{{"id":"k{index}","type":"book"}}"#)
                }
            })
            .collect::<Vec<_>>();
        let text = if extension == "bib" {
            entries.concat()
        } else {
            format!("[{}]", entries.join(",\r\n"))
        };
        std::fs::write(&path, text)?;
        let initial = ibis_sources::load_file(&path)?;
        assert_eq!(
            initial.snapshot.objects().len(),
            LIMIT,
            "wrong record cap for {extension}"
        );
        assert!(
            initial
                .warnings
                .iter()
                .any(|w| w.code == ibis_sources::WarningCode::WorkLimit && w.line == Some(LIMIT + 1))
        );
        let (fingerprints, warnings) = (initial.snapshot.fingerprints().clone(), initial.warnings.clone());
        drop(initial);
        let reloaded = ibis_sources::reload_file(&path)?;
        assert_eq!(reloaded.snapshot.fingerprints(), &fingerprints, "{extension}");
        assert_eq!(reloaded.warnings, warnings, "{extension}");
    }
    Ok(())
}

#[test]
fn file_json_extensions_use_csl_json() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    for extension in ["json", "csljson", "JSON", "CSLJSON"] {
        let path = dir.path().join(format!("synthetic.{extension}"));
        std::fs::write(&path, r#"[{"id":"invented","type":"book","title":"Invented title"}]"#)?;
        assert_eq!(ibis_sources::load_file(&path)?.snapshot.objects().len(), 1);
        assert_eq!(ibis_sources::reload_file(&path)?.snapshot.objects().len(), 1);
        std::fs::write(&path, "@book{invented,title={Invented title}}")?;
        assert_eq!(
            ibis_sources::load_file(&path).err(),
            Some(ibis_sources::SourceError::InvalidData)
        );
        assert_eq!(
            ibis_sources::reload_file(&path).err(),
            Some(ibis_sources::SourceError::InvalidData)
        );
    }
    Ok(())
}

#[test]
fn each_file_format_declares_what_it_offers() -> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::SourceCapability::*;

    let dir = tempfile::tempdir()?;
    let bibtex = "@book{one,title={Invented reference}}\n";
    let cases: [(&str, &str, &[ibis_sources::SourceCapability]); 5] = [
        (
            "refs.bib",
            bibtex,
            &[
                BibliographicRecords,
                NativeCitationKeys,
                AttachmentText,
                Proposals,
                OriginalEntries,
            ],
        ),
        // Recognised by its text only: never rewritten by a proposal.
        (
            "refs.backup",
            bibtex,
            &[
                BibliographicRecords,
                NativeCitationKeys,
                AttachmentText,
                OriginalEntries,
            ],
        ),
        (
            "refs.json",
            r#"[{"id":"one","type":"book","title":"Invented reference"}]"#,
            &[BibliographicRecords, NativeCitationKeys, AttachmentText],
        ),
        (
            "refs.ris",
            "TY  - BOOK\nTI  - Invented reference\nER  - \n",
            &[BibliographicRecords],
        ),
        (
            "refs.csv",
            "type,title\nbook,Invented reference\n",
            &[BibliographicRecords],
        ),
    ];
    for (name, text, expected) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, text)?;
        let loaded = ibis_sources::load_file(&path)?;
        assert_eq!(loaded.capabilities, expected, "{name}");
        let item = &loaded.snapshot.objects()[0];
        let entry = ibis_sources::original_entry(&path, item.object.id(), "one", &item.fingerprints.cite);
        let expected = if expected.contains(&OriginalEntries) {
            Ok(bibtex.to_owned())
        } else {
            Err(ibis_sources::project::EntryRefusal::NoOriginal)
        };
        assert_eq!(entry, expected, "{name}");
    }
    Ok(())
}

#[cfg(unix)]
#[test]
fn original_entries_follow_the_canonical_files_format() -> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::{SourceCapability::OriginalEntries, project::EntryRefusal};

    let dir = tempfile::tempdir()?;
    let bibtex = "@book{one,title={Invented reference}}\n";
    for (target, name, text, expected) in [
        ("real.bib", "linked.json", bibtex, Ok(bibtex.to_owned())),
        ("real.backup", "linked.bib", bibtex, Ok(bibtex.to_owned())),
        (
            "real.json",
            "linked-to-json.bib",
            r#"[{"id":"one","type":"book","title":"Invented reference","citation-key":"one"}]"#,
            Err(EntryRefusal::NoOriginal),
        ),
    ] {
        let real = dir.path().join(target);
        std::fs::write(&real, text)?;
        let link = dir.path().join(name);
        std::os::unix::fs::symlink(&real, &link)?;
        for loaded in [ibis_sources::load_file(&link)?, ibis_sources::reload_file(&link)?] {
            assert_eq!(
                loaded.capabilities.contains(&OriginalEntries),
                expected.is_ok(),
                "{name}"
            );
            let item = &loaded.snapshot.objects()[0];
            assert_eq!(
                ibis_sources::original_entry(&link, item.object.id(), "one", &item.fingerprints.cite),
                expected,
                "{name}"
            );
        }
    }
    Ok(())
}

/// A proposal is written to the path the library was opened by, so that
/// name decides, not the name of the file a link points to.
#[cfg(unix)]
#[test]
fn proposals_follow_the_name_the_library_was_opened_by() -> Result<(), Box<dyn std::error::Error>> {
    use ibis_sources::SourceCapability::Proposals;

    let dir = tempfile::tempdir()?;
    let real = dir.path().join("real.bib");
    std::fs::write(&real, "@book{one,title={Invented reference}}")?;
    for (name, proposals) in [("linked.json", false), ("linked.bib", true)] {
        let link = dir.path().join(name);
        std::os::unix::fs::symlink(&real, &link)?;
        let opened = ibis_sources::load_file(&link)?.capabilities.contains(&Proposals);
        let reloaded = ibis_sources::reload_file(&link)?.capabilities.contains(&Proposals);
        assert_eq!((opened, reloaded), (proposals, proposals), "{name}");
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
