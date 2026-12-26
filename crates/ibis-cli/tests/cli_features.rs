//! Approved CLI workflows, observed through both output streams.
use ibis_engine::Engine;
use serde_json::{Value, json};
use std::io::Cursor;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn library() -> Result<(tempfile::TempDir, String)> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("refs with spaces.json");
    let mut records = vec![];
    for (id, key) in [
        ("one", "vale2024lanterns"),
        ("two", "fen2023clouds"),
        ("three", ""),
        ("four", ""),
    ] {
        let mut record = json!({"id":id,"type":"book",
            "title":format!("Lantern gardens {}", "invented cities ".repeat(20)),
            "author":[{"family":"Vale"}],"issued":{"date-parts":[[2024]]}});
        if !key.is_empty() {
            record["citation-key"] = json!(key);
        }
        records.push(record);
    }
    std::fs::write(&file, json!(records).to_string())?;
    Ok((dir, file.to_str().ok_or("path")?.into()))
}

fn run(file: &str, args: &[&str], input: &[u8], mode: ibis::OutputMode) -> Result<(u8, String, String)> {
    let mut arguments = vec!["ibis", "--file", file];
    arguments.extend_from_slice(args);
    let (mut stdout, mut stderr) = (vec![], vec![]);
    let code = ibis::run_with(
        Engine::new().map_err(|_| "engine")?,
        arguments.into_iter().map(Into::into).collect(),
        Cursor::new(input),
        &mut stdout,
        &mut stderr,
        mode,
    );
    Ok((code, String::from_utf8(stdout)?, String::from_utf8(stderr)?))
}

#[test]
fn duplicate_suggested_keys_offer_an_executable_id_route_and_keys_explain_omissions() -> Result {
    let dir = tempfile::tempdir()?;
    let a = dir.path().join("a.bib");
    let b = dir.path().join("b.bib");
    std::fs::write(&a, "@book{same, title={Invented lantern A}}")?;
    std::fs::write(&b, "@book{same, title={Invented lantern B}}")?;
    let a = a.to_str().ok_or("path")?;
    let b = b.to_str().ok_or("path")?;
    let (_, output, _) = run(
        a,
        &["--file", b, "show", "samx", "--json"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    let error: Value = serde_json::from_str(&output)?;
    let next = error["error"]["next"].as_array().ok_or("next")?;
    assert_eq!(
        next[1], "search",
        "an ambiguous suggestion must use search --json and the id route"
    );
    assert!(next.contains(&json!("--json")), "{next:?}");
    let next_args = next.iter().skip(1).filter_map(Value::as_str).collect::<Vec<_>>();
    let (code, choices, errors) = run(a, &next_args, b"", ibis::OutputMode::Plain)?;
    assert_eq!(code, 0, "{errors}");
    let choices: Value = serde_json::from_str(&choices)?;
    let hits = choices["data"]["hits"].as_array().ok_or("choices")?;
    assert_eq!(hits.len(), 2);
    for hit in hits {
        let id = hit["item"]["object"]["data"]["id"].to_string();
        let (code, selected, errors) = run(
            a,
            &["--file", b, "show", "--id", &id, "--json"],
            b"",
            ibis::OutputMode::Plain,
        )?;
        assert_eq!(code, 0, "{selected}{errors}");
    }
    let (_, keys, explanation) = run(
        a,
        &["--file", b, "search", "lantern", "--keys", "--limit", "1"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    assert!(
        keys.is_empty(),
        "even a duplicate beyond the requested page makes a bare key unsafe: {keys}"
    );
    assert!(
        explanation.contains("ambiguous") && explanation.contains("--json"),
        "{explanation}"
    );
    Ok(())
}

#[test]
fn sentinel_record_ids_never_enter_cli_human_output() -> Result {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("invented.json");
    std::fs::write(
        &path,
        json!([
            {"id":"SENTINEL-ID-keyless", "type":"book", "title":"Invented keyless lantern"},
            {"id":"SENTINEL-ID-keyed", "citation-key":"lantern2026", "type":"book", "title":"Invented keyed lantern"}
        ])
        .to_string(),
    )?;
    let path = path.to_str().ok_or("path")?;
    for mode in [ibis::OutputMode::Plain, ibis::OutputMode::Terminal] {
        for args in [
            vec!["search", "lantern"],
            vec!["search", "lantern", "--keys"],
            vec!["show", "lantern2026"],
            vec!["cite", "lantern2026"],
        ] {
            let (_, output, errors) = run(path, &args, b"", mode)?;
            assert!(!format!("{output}{errors}").contains("SENTINEL-ID"), "{output}{errors}");
        }
    }
    Ok(())
}

#[test]
fn unknown_keys_suggest_without_citing_and_preserve_library_arguments() -> Result {
    let (_dir, file) = library()?;
    for command in ["show", "cite", "entry"] {
        let (code, output, errors) = run(&file, &[command, "vale2024lantern"], b"", ibis::OutputMode::Plain)?;
        assert_eq!((code, output.as_str()), (4, ""));
        assert!(errors.contains("Did you mean 'vale2024lanterns'?"), "{errors}");
        // The path is quoted the way this system's shell expects.
        assert!(errors.contains("Try: ibis show vale2024lanterns --file "), "{errors}");
        assert!(errors.contains(file.as_str()), "{errors}");
        let (code, output, _) = run(
            &file,
            &[command, "vale2024lantern", "--json"],
            b"",
            ibis::OutputMode::Plain,
        )?;
        assert_eq!(code, 4);
        let error = serde_json::from_str::<Value>(&output)?["error"].clone();
        assert_eq!(error["code"], "not-found");
        assert!(error.get("reason").is_none());
        assert_eq!(error["suggestions"], json!(["vale2024lanterns"]));
        assert_eq!(
            error["next"],
            json!(["ibis", "show", "vale2024lanterns", "--file", file])
        );
    }
    let params = json!({"item":{"by":"key","value":"vale2024lantern"}}).to_string();
    let (code, output, _) = run(
        &file,
        &["call", "show", "--params", &params, "--json"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(code, 4);
    assert_eq!(
        serde_json::from_str::<Value>(&output)?["error"]["suggestions"],
        json!(["vale2024lanterns"])
    );
    Ok(())
}

#[test]
fn color_is_explicit_and_machine_streams_stay_undecorated() -> Result {
    let (_dir, file) = library()?;
    for (extra, no_color, codes) in [
        (vec![], false, false),
        (vec!["--color", "never"], false, false),
        (vec![], true, false),
        (vec!["--color", "always"], true, true),
        (vec!["--color", "always", "--json"], false, false),
        (vec!["--color", "always", "--keys"], false, false),
    ] {
        let home = ibis_engine::test_support::TestHome::new().unwrap();
        let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
        command
            .args(["search", "lantern", "--file", &file])
            .args(extra)
            .env("TERM", "xterm");
        if no_color {
            command.env("NO_COLOR", "");
        } else {
            command.env_remove("NO_COLOR");
        }
        let output = command.output()?;
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(output.stdout.contains(&27), codes);
    }
    let (_, output, _) = run(
        &file,
        &["search", "lantern", "--color", "never", "--width", "60"],
        b"",
        ibis::OutputMode::Terminal,
    )?;
    assert!(!output.contains('\x1b'));
    assert!(output.lines().all(|line| line.chars().count() <= 60), "{output}");
    assert!(output.contains('…'), "{output}");
    let key = "unbrokenkey".repeat(12);
    let long_file = std::path::Path::new(&file).with_file_name("long.json");
    std::fs::write(
        &long_file,
        json!([{"id":"long","type":"book","citation-key":key,"title":"Lantern"}]).to_string(),
    )?;
    let (_, output, _) = run(
        long_file.to_str().ok_or("path")?,
        &["search", "lantern", "--width", "60", "--color", "never"],
        b"",
        ibis::OutputMode::Terminal,
    )?;
    assert_eq!(output.lines().next(), Some(key.as_str()));
    Ok(())
}

#[test]
fn a_page_typed_in_a_search_reaches_the_citation() -> Result {
    let (_dir, file) = library()?;
    let cited = |query: &str| -> Result<(u8, String)> {
        let (code, keys, _) = run(
            &file,
            &["search", query, "--shorthand", "--keys"],
            b"",
            ibis::OutputMode::Plain,
        )?;
        assert_eq!(code, 0, "{query}");
        let (code, text, errors) = run(
            &file,
            &["cite", "--keys-from", "-", "--format", "pandoc"],
            keys.lines().next().ok_or("no keys")?.as_bytes(),
            ibis::OutputMode::Plain,
        )?;
        assert_eq!(errors, "", "{keys:?}");
        Ok((code, text))
    };
    for (query, citation) in [
        ("lantern", "[@vale2024lanterns]\n"),
        ("lantern 417", "[@vale2024lanterns, p. 417]\n"),
        ("lantern pp. 12-14", "[@vale2024lanterns, pp. 12-14]\n"),
        ("lantern ch. 3", "[@vale2024lanterns, chap. 3]\n"),
        ("lantern ch3", "[@vale2024lanterns, chap. 3]\n"),
        ("see lantern p42", "[see @vale2024lanterns, p. 42]\n"),
        ("see lantern", "[see @vale2024lanterns]\n"),
        ("see lantern 417", "[see @vale2024lanterns, p. 417]\n"),
    ] {
        assert_eq!(cited(query)?, (0, citation.to_owned()), "{query}");
    }
    // Each hit is one the page may have been meant for.
    let (_, keys, _) = run(
        &file,
        &["search", "lantern 417", "--shorthand", "--keys"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(keys, "vale2024lanterns\t417\nfen2023clouds\t417\n");
    // What isn't a place is refused, never left out of the citation.
    for line in ["vale2024lanterns\tMara Vale", "vale2024lanterns\tp. 4\tsee\tmore"] {
        let (code, output, _) = run(
            &file,
            &["cite", "--keys-from", "-"],
            line.as_bytes(),
            ibis::OutputMode::Plain,
        )?;
        assert_eq!((code, output.as_str()), (3, ""), "{line}");
    }
    Ok(())
}

#[test]
fn a_missing_key_never_makes_the_page_a_citation() -> Result {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("numbers.bib");
    std::fs::write(&file, "@book{bay, title={Bay}}\n@book{42, title={Another work}}")?;
    let file = file.to_str().ok_or("path")?;
    let cite = |line: &str| {
        run(
            file,
            &["cite", "--keys-from", "-", "--format", "pandoc"],
            line.as_bytes(),
            ibis::OutputMode::Plain,
        )
    };
    for input in ["\t42\n", "bay\r\n  \t42\t7\r\n", "bay\t42\tsee\t"] {
        let (code, output, errors) = cite(input)?;
        assert_eq!((code, output.as_str()), (3, ""), "{input:?}");
        assert!(!errors.is_empty());
    }
    let (code, output, errors) = cite(" # comment\r\n\r\n 42 \r\n bay \t 42 \t see \r\n")?;
    assert_eq!(
        (code, output.as_str(), errors.as_str()),
        (0, "[@42; see @bay, p. 42]\n", "")
    );
    Ok(())
}

#[test]
fn a_key_list_never_turns_one_work_into_a_different_one_or_a_comment() -> Result {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("keys.json");
    let file = file.to_str().ok_or("path")?;
    for key in ["bay\t42", "bay\nquay", "#bay", "bay\rquay"] {
        std::fs::write(
            file,
            json!([
                {"id":"a","type":"book","title":"Harbour East","citation-key":"bay"},
                {"id":"b","type":"book","title":"Harbour West","citation-key":"quay"},
                {"id":"c","type":"book","title":"Harbour North","citation-key":key}
            ])
            .to_string(),
        )?;
        let (code, output, errors) = run(file, &["search", "Harbour", "--keys"], b"", ibis::OutputMode::Plain)?;
        assert_eq!((code, output.as_str()), (3, ""), "{key:?}");
        assert!(errors.contains("--json"), "{errors}");
    }
    Ok(())
}

#[test]
fn explicit_key_input_keeps_order_duplicates_and_whole_citation_refusals() -> Result {
    let (_dir, file) = library()?;
    let input = b" # invented list\n vale2024lanterns \n\nfen2023clouds\nvale2024lanterns\n";
    let (code, output, errors) = run(
        &file,
        &["cite", "--keys-from", "-", "--format", "pandoc"],
        input,
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(
        (code, output.as_str(), errors.as_str()),
        (0, "[@vale2024lanterns; @fen2023clouds; @vale2024lanterns]\n", "")
    );
    let path = std::path::Path::new(&file).with_file_name("keys.txt");
    std::fs::write(&path, input)?;
    let (code, from_file, _) = run(
        &file,
        &[
            "cite",
            "--keys-from",
            path.to_str().ok_or("path")?,
            "--format",
            "pandoc",
        ],
        b"ignored",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!((code, from_file), (0, output));
    let (code, output, _) = run(
        &file,
        &["cite", "--keys-from", "-"],
        b"vale2024lanterns\nmissing\n",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!((code, output.as_str()), (4, ""));
    let (code, output, _) = run(
        &file,
        &["cite", "--keys-from", "-", "--json"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(code, 3);
    assert_eq!(serde_json::from_str::<Value>(&output)?["error"]["code"], "bad-input");
    let (code, output, _) = run(
        &file,
        &["cite", "--keys-from", "-", "--json"],
        &vec![b'x'; 1024 * 1024 + 1],
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(code, 5);
    assert_eq!(
        serde_json::from_str::<Value>(&output)?["error"]["code"],
        "resource-limit"
    );
    let (code, _, _) = run(
        &file,
        &["cite", "vale2024lanterns", "--keys-from", "-"],
        input,
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(code, 2);
    let (code, _, errors) = run(&file, &["cite", "--keys-from", "-"], input, ibis::OutputMode::Terminal)?;
    assert_eq!(code, 0);
    assert!(
        errors.contains("waiting for keys") && errors.contains("Ctrl-D"),
        "{errors}"
    );
    let (code, output, _) = run(
        &file,
        &["cite", "--keys-from", "-", "--json"],
        b"\xff",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!(code, 3);
    assert_eq!(serde_json::from_str::<Value>(&output)?["error"]["code"], "bad-input");
    let (code, output, _) = run(
        &file,
        &["cite", "--keys-from", "missing-keys.txt"],
        b"",
        ibis::OutputMode::Plain,
    )?;
    assert_eq!((code, output.as_str()), (5, ""));
    Ok(())
}

#[test]
fn bib_fix_dois_tidies_a_written_doi_offline_and_changes_nothing_else() -> Result {
    let home = ibis_engine::test_support::TestHome::new()?;
    let path = home.path().join("refs.bib");
    let before = "@article{vale2024,\n  title = {Invented lanterns},\n  author = {Vale, Mira},\n  \
        doi = {https://doi.org/10.5555/LANTERNS.},\n  year = 2024\n}\n";
    std::fs::write(&path, before)?;
    let output = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["bib", "fix"])
        .arg(&path)
        .args(["--dois", "--yes"])
        .stdin(std::process::Stdio::null())
        .output()?;
    let printed = String::from_utf8(output.stdout)? + &String::from_utf8(output.stderr)?;
    assert!(output.status.success(), "{printed}");
    let written = std::fs::read_to_string(&path)?;
    assert!(written.contains("  doi = {10.5555/LANTERNS},\n"), "{written}");
    assert_eq!(
        written.replace("{10.5555/LANTERNS}", "{https://doi.org/10.5555/LANTERNS.}"),
        before
    );
    Ok(())
}

#[test]
fn bib_export_reports_left_out_titles_on_stderr_for_all_document_and_piped_exports() -> Result {
    let home = ibis_engine::test_support::TestHome::new()?;
    let lib1 = home.path().join("lib1.json");
    let lib2 = home.path().join("lib2.bib");
    let lib3 = home.path().join("lib3.json");
    let draft = home.path().join("draft.md");
    std::fs::write(
        &lib1,
        r#"[
            {"id": "one", "type": "book", "citation-key": "vale2024", "title": "Lanterns of the North"},
            {"id": "two", "type": "book", "title": "Maps Without a Key"}
        ]"#,
    )?;
    std::fs::write(
        &lib2,
        "@book{vale2024, title = {Lanterns of the South}, author = {Fen, Rui}, year = {2024}}\n",
    )?;
    std::fs::write(
        &lib3,
        r#"[{"id": "three", "type": "book", "citation-key": "VALE2024", "title": "Lanterns of the East"}]"#,
    )?;
    std::fs::write(&draft, "See [@vale2024; @VALE2024].\n")?;

    let run_export = |files: &[&std::path::Path], extra: &[&str]| -> Result<(String, String)> {
        let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
        for file in files {
            command.arg("--file").arg(file);
        }
        let output = command
            .args(["bib", "export"])
            .args(extra)
            .stdin(std::process::Stdio::null())
            .output()?;
        let stdout = String::from_utf8(output.stdout)?;
        let stderr = String::from_utf8(output.stderr)?;
        let expected = if extra.contains(&"--all") { 1 } else { 0 };
        assert_eq!(output.status.code(), Some(expected), "{stdout}{stderr}");
        Ok((stdout, stderr))
    };

    // --all piped (stdout is clean BibTeX, stderr names omitted keyless and doubled titles).
    let (stdout, stderr) = run_export(&[&lib1, &lib2], &["--all"])?;
    assert!(!stdout.contains("@book{vale2024,"), "{stdout}");
    assert!(!stdout.contains("Maps Without a Key"), "{stdout}");
    assert!(stderr.contains("Maps Without a Key"), "{stderr}");
    assert!(stderr.contains("(vale2024)"), "{stderr}");
    assert!(
        stderr.contains("Lanterns of the North") || stderr.contains("Lanterns of the South"),
        "{stderr}"
    );

    // --all with --to PATH also reports the omitted titles on stderr.
    let all_to = home.path().join("all.bib");
    let (_, stderr) = run_export(&[&lib1, &lib2], &["--all", "--to", all_to.to_str().unwrap()])?;
    assert!(
        stderr.contains("Maps Without a Key") && stderr.contains("(vale2024)"),
        "{stderr}"
    );

    // Case-only differences are valid in biber. Export both keys.
    let (stdout, stderr) = run_export(&[&lib1, &lib3], &["--document", draft.to_str().unwrap()])?;
    assert!(stdout.contains("@book{vale2024,"), "{stdout}");
    assert!(stdout.contains("@book{VALE2024,"), "{stdout}{stderr}");
    Ok(())
}

#[test]
fn sorting_then_renaming_preserves_both_case_distinct_keys() -> Result {
    let home = ibis_engine::test_support::TestHome::new()?;
    let path = home.path().join("refs.bib");
    std::fs::write(
        &path,
        "@book{vale2024,title={South},author={Fen, Rui},year={2023}}\n@book{Vale2024,title={North},author={Lee, Jo},year={2022}}\n",
    )?;
    for (args, keys) in [
        (&["--sort"][..], ["vale2024", "Vale2024"]),
        (&["--key-style", "author-year"][..], ["fen2023", "lee2022"]),
    ] {
        let output = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(["bib", "fix"])
            .arg(&path)
            .args(args)
            .arg("--yes")
            .output()?;
        assert!(output.status.success(), "{output:?}");
        let text = std::fs::read_to_string(&path)?;
        assert_eq!(text.matches("@book{").count(), 2, "{text}");
        for (key, title) in keys.into_iter().zip(["South", "North"]) {
            assert!(text.contains(&format!("@book{{{key},title={{{title}}}")), "{text}");
        }
    }
    Ok(())
}
