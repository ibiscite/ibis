//! A shared BibTeX file is an ordinary library, with the same records and keys.
#![cfg(test)]
use ibis_engine::Engine;
use ibis_engine::test_support::TestHome;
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
        {"id":"two","citation-key":"rivers2025","type":"article-journal","title":"Invented rivers","container-title":"Imaginary Journal","volume":"4","issue":"2","page":"12–20","DOI":"10.1000/Invented%2F~_#{x}^","URL":"https://example.invalid/a~b^c", "issued":{"date-parts":[[2025]]},"wikidata":"Q999900001"},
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
    let (code, q, errors) = run(&exported, &["cite", "--format", "wikipedia-cite-q", "rivers2025"]);
    assert_eq!(code, 0, "{errors}");
    assert_eq!(q, "{{Cite Q|Q999900001}}\n");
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
