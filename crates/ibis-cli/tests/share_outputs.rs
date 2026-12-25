//! A shared BibTeX file is an ordinary library, with the same records and keys.
#![cfg(test)]
use ibis_engine::Engine;
use ibis_engine::test_support::{TestHome, has_program};
use serde_json::{Value, json};
use std::{io::Cursor, path::Path};

fn run(path: &Path, args: &[&str]) -> (u8, String, String) {
    let mut argv = vec!["ibis", "--file", path.to_str().unwrap()];
    argv.extend_from_slice(args);
    let (mut output, mut errors) = (vec![], vec![]);
    let code = ibis::run_with(
        Engine::new().unwrap().without_file_watches(),
        argv.into_iter().map(Into::into).collect(),
        Cursor::new(vec![]),
        &mut output,
        &mut errors,
        ibis::OutputMode::Plain,
    );
    (
        code,
        String::from_utf8(output).unwrap(),
        String::from_utf8(errors).unwrap(),
    )
}

#[test]
fn shared_bibtex_reopens_with_the_same_records_and_keys() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let source = dir.join("share-source.json");
    let exported = dir.join("share-out.bib");
    let records = json!([
        {"id":"one","citation-key":"atlas2026","type":"book","title":"Invented atlas","author":[{"family":"Doe","given":"Ada"}],"publisher":"Imaginary Press","issued":{"date-parts":[[2026]]},"note":"PRIVATE","URL":"file:///home/PRIVATE/atlas.pdf"},
        {"id":"two","citation-key":"rivers2025","type":"article-journal","title":"Invented rivers","container-title":"Imaginary Journal","volume":"4","issue":"2","page":"12–20","DOI":"10.1000/Invented%2F~_#{x}^","URL":"https://example.invalid/a~b^c", "issued":{"date-parts":[[2025]]}},
        {"id":"three","citation-key":"hostile","type":"book","title":r"Invented } @misc{ \input{x} \write18{x} a--b and ``c''"},
        {"id":"four","citation-key":"rich","type":"book","author":[{"family":"Berg","given":"Jan","dropping-particle":"van der"},{"family":"Wit","given":"Ada","non-dropping-particle":"de"},{"family":"de Vale","given":"Rui"},{"literal":"Invented Research and Tests"}],"title":"Invented <i>rivers</i> &amp; tides <span class=\"nocase\">DNA</span> <b>bold</b> <sub>2</sub>"}
    ]);
    std::fs::write(&source, records.to_string()).unwrap();
    let (code, bibtex, errors) = run(
        &source,
        &[
            "cite",
            "--format",
            "bibtex",
            "--biblatex",
            "atlas2026",
            "rivers2025",
            "hostile",
            "rich",
        ],
    );
    // The source's private URL produces the existing source-field warning.
    assert_eq!(code, 1, "{errors}");
    assert!(!bibtex.contains("PRIVATE"));
    assert!(bibtex.contains("author = {Doe, Ada}"), "{bibtex}");
    assert!(bibtex.contains("{de Vale}, Rui"), "{bibtex}");
    assert!(bibtex.contains("{Invented Research and Tests}"), "{bibtex}");
    std::fs::write(&exported, bibtex).unwrap();
    let (code, search, errors) = run(&exported, &["search", "Invented", "--json"]);
    assert_eq!(code, 0, "{errors}");
    let search: Value = serde_json::from_str(&search).unwrap();
    assert_eq!(search["data"]["hits"].as_array().unwrap().len(), 4, "{search}");
    let (code, text, errors) = run(
        &exported,
        &[
            "cite",
            "--format",
            "csl-json",
            "atlas2026",
            "rivers2025",
            "hostile",
            "rich",
        ],
    );
    assert_eq!(code, 0, "{errors}");
    let reopened: Vec<Value> = serde_json::from_str(&text).unwrap();
    for (original, reopened) in records.as_array().unwrap().iter().zip(reopened) {
        for field in [
            "citation-key",
            "type",
            "title",
            "author",
            "publisher",
            "issued",
            "container-title",
            "volume",
            "issue",
            "page",
            "DOI",
            "URL",
        ] {
            if field == "URL" && original["citation-key"] == "atlas2026" {
                assert!(reopened[field].is_null());
            } else if field == "title" && original["citation-key"] == "rich" {
                // An ampersand that starts no reference stays as CSL processors print it.
                let canonical = original[field].as_str().unwrap().replace("&amp;", "&");
                assert_eq!(reopened[field], canonical, "{reopened}");
            } else {
                assert_eq!(original[field], reopened[field], "{field}: {reopened}");
            }
        }
    }
}

#[test]
fn markdown_links_need_only_a_title_and_a_public_link() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("sparse-links.json");
    let cases = [
        (
            "url",
            json!({"URL":"https://example.org/lantern"}),
            "https://example.org/lantern",
        ),
        (
            "doi",
            json!({"DOI":"10.5555/invented-lantern"}),
            "https://doi.org/10.5555/invented-lantern",
        ),
        (
            "doi-url",
            json!({"URL":"doi:10.5555/invented-lantern"}),
            "https://doi.org/10.5555/invented-lantern",
        ),
        (
            "ftp",
            json!({"URL":"ftp://example.org/lantern"}),
            "ftp://example.org/lantern",
        ),
    ];
    let records: Vec<_> = cases
        .iter()
        .map(|(key, link, _)| {
            let mut record = json!({"id":key,"citation-key":key,"type":"webpage","title":"Invented lantern"});
            record
                .as_object_mut()
                .unwrap()
                .extend(link.as_object().unwrap().clone());
            record
        })
        .collect();
    std::fs::write(&path, json!(records).to_string()).unwrap();
    for (key, _, expected) in cases {
        let (code, text, errors) = run(&path, &["cite", key, "--format", "markdown-link"]);
        assert_eq!(code, 0, "{key}: {errors}");
        assert_eq!(text, format!("[Invented lantern]({expected})\n"));
    }
}

#[test]
fn doi_links_keep_successes_and_identify_records_without_a_doi() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("share-dois.json");
    std::fs::write(
        &path,
        json!([
            {"id":"one","citation-key":"atlas","type":"book","title":"Invented atlas"},
            {"id":"two","citation-key":"rivers","type":"book","title":"Invented rivers","DOI":"10.1000/Invented"}
        ])
        .to_string(),
    )
    .unwrap();
    let (code, text, errors) = run(&path, &["cite", "--format", "doi-links", "atlas", "rivers"]);
    assert_eq!(code, 1, "{errors}");
    assert_eq!(text, "https://doi.org/10.1000/Invented\n");
    assert!(errors.contains("atlas") && errors.contains("DOI"), "{errors}");
}

#[test]
fn reading_list_is_a_plain_share_output_for_the_same_references() {
    let home = TestHome::new().unwrap();
    let source = home.path().join("reading-list.json");
    std::fs::write(
        &source,
        json!([
            {"id":"one","citation-key":"atlas","type":"book","title":"Invented atlas","author":[{"family":"Lee"}],
             "issued":{"date-parts":[[2026]]},"DOI":"10.5555/invented-atlas"},
            {"id":"two","citation-key":"rivers","type":"book","title":"Invented rivers","author":[{"family":"Fen"}],
             "issued":{"date-parts":[[2025]]}}
        ])
        .to_string(),
    )
    .unwrap();
    let (code, text, errors) = run(&source, &["cite", "--format", "reading-list", "atlas", "rivers"]);
    assert_eq!(code, 0, "{errors}");
    assert!(
        text.contains("Invented atlas") && text.contains("Invented rivers") && text.contains("10.5555/invented-atlas"),
        "{text}"
    );
    assert_eq!(text.lines().count(), 2, "{text}");
}

#[test]
fn exported_csl_json_replaces_zotero_user_urls_with_the_citation_key() {
    let source = Path::new(env!("CARGO_TARGET_TMPDIR")).join("share-zotero-id.json");
    std::fs::write(&source, json!([{"id":"http://zotero.org/users/12345/items/ABCD1234", "citation-key":"good", "type":"book", "title":"Invented atlas"}]).to_string()).unwrap();
    let (code, text, errors) = run(&source, &["cite", "good", "--format", "csl-json"]);
    assert_eq!(code, 0, "{errors}");
    let records: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(records[0]["id"], "good");
    assert!(!text.contains("12345") && !text.contains("ABCD1234"), "{text}");
}

#[test]
fn a_checked_quarto_paper_builds_with_only_its_shared_bibliography() {
    let home = TestHome::new().unwrap();
    let paper = include_str!("../../../fixtures/manuscripts/lanterns.qmd");
    let library = include_str!("../../../fixtures/manuscripts/lanterns.bib");
    let root = home.path();
    std::fs::write(root.join("lanterns.qmd"), paper).unwrap();
    std::fs::write(root.join("library.bib"), library).unwrap();
    let ibis = |args: &[&str]| {
        home.command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(root)
            .args(["--file", "library.bib"])
            .args(args)
            .output()
            .unwrap()
    };

    let checked = ibis(&["check", "lanterns.qmd"]);
    let report = String::from_utf8(checked.stdout).unwrap();
    assert_eq!(checked.status.code(), Some(1), "{report}");
    assert!(
        report.contains("clouds2052\tNo open library has this reference"),
        "{report}"
    );
    assert!(report.contains("Citations read: 3. Keys: 3. Problems: 1."), "{report}");
    assert!(
        report.contains("Pandoc citation markers such as [@key, p. 12]"),
        "{report}"
    );

    let share_args = ["pack", "--document", "lanterns.qmd", "--folder", "--to", "pack"];
    let refused = ibis(&share_args);
    let reason = String::from_utf8(refused.stderr).unwrap();
    assert!(
        !refused.status.success() && reason.contains("Run ibis check"),
        "{reason}"
    );
    let pack = root.join("pack");
    assert!(!pack.exists());

    let paper = paper.replace("@clouds2052", "@clouds2025");
    std::fs::write(root.join("lanterns.qmd"), &paper).unwrap();
    let shared = ibis(&share_args);
    assert!(shared.status.success(), "{}", String::from_utf8_lossy(&shared.stderr));
    let bib = std::fs::read_to_string(pack.join("References.bib")).unwrap();
    let entries: Vec<_> = bib.lines().filter(|line| line.starts_with('@')).collect();
    assert_eq!(entries, ["@book{atlas2026,", "@book{clouds2025,"], "{bib}");
    let plain = std::fs::read_to_string(pack.join("Reading list.txt")).unwrap();
    let addresses: Vec<_> = plain
        .split_whitespace()
        .filter(|word| word.starts_with("https://"))
        .collect();
    assert_eq!(
        addresses,
        ["https://example.org/clouds", "https://doi.org/10.5555/invented-atlas"],
        "{plain}"
    );

    let build = root.join("build");
    std::fs::create_dir(&build).unwrap();
    std::fs::write(build.join("lanterns.qmd"), paper).unwrap();
    std::fs::write(build.join("References.bib"), bib).unwrap();
    if !has_program("pandoc") {
        return;
    }
    let rendered = home
        .command("pandoc")
        .current_dir(&build)
        .args([
            "--from=markdown",
            "--to=plain",
            "--wrap=none",
            "--citeproc",
            "--fail-if-warnings",
            "lanterns.qmd",
        ])
        .output()
        .unwrap();
    assert!(
        rendered.status.success(),
        "{}",
        String::from_utf8_lossy(&rendered.stderr)
    );
    let text = String::from_utf8(rendered.stdout).unwrap();
    assert!(text.contains("(Lee 2026, 12)"), "{text}");
    assert!(text.contains("(Fen 2025, 12)"), "{text}");
    assert!(
        text.contains("An Invented Atlas") && text.contains("An Invented Cloud Survey"),
        "{text}"
    );
    assert!(!text.contains("Tide Table"), "{text}");
}

#[test]
fn export_names_omitted_keys_on_stderr() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let source = dir.join("omitted.json");
    std::fs::write(
        &source,
        json!([
            {"id":"one","citation-key":"same","type":"book","title":"Lamps"},
            {"id":"two","citation-key":"same","type":"book","title":"Boats"},
            {"id":"three","citation-key":"other","type":"book","title":"Trains"}
        ])
        .to_string(),
    )
    .unwrap();
    let home = TestHome::new().unwrap();
    let output = home.path().join("omitted.bib");
    let path = output.to_str().unwrap();
    for args in [
        &["bib", "export", "--all"][..],
        &["bib", "export", "--all", "--to", path],
    ] {
        let (code, _, errors) = run(&source, args);
        assert_eq!(code, 1, "{errors}");
        assert!(errors.contains("same"), "{errors}");
    }
}
