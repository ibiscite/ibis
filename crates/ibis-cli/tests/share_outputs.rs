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

#[test]
fn a_chapter_whose_book_is_in_another_file_is_named_and_never_written_without_it() {
    let home = TestHome::new().unwrap();
    let file = |name: &str, text: &str| {
        let path = home.path().join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let shelf = file(
        "shelf.bib",
        "@inbook{twig,title={Twigs},author={Vale, Ada},crossref={tree}}\n\
         @book{leaf,title={Leaves},author={Fen, Rui},xdata={press}}\n\
         @book{whole,title={Lanterns},author={Berg, Jan},publisher={Invented Press},year={2026}}\n",
    );
    let second = file(
        "second.bib",
        "@book{tree,title={Trees},publisher={Oak Press},year={2024}}\n@xdata{press,publisher={Reed},year={2023}}\n",
    );
    let paper = file("paper.tex", r"\cite{twig,leaf,whole}");
    let project = file("project.bib", "");
    let run = |args: &[&str]| {
        let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
        for library in [&shelf, &second] {
            command.arg("--file").arg(library);
        }
        let output = command.args(args).stdin(std::process::Stdio::null()).output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (output.status.code(), text(output.stdout), text(output.stderr))
    };
    let paper = paper.to_str().unwrap();
    let named = |errors: &str| errors.contains("Twigs") && errors.contains("Leaves") || errors.contains("twig, leaf");

    for args in [
        &["bib", "export", "twig", "leaf", "whole"][..],
        &["bib", "export", "--document", paper],
    ] {
        let (code, text, errors) = run(args);
        assert_eq!(code, Some(1), "{args:?}: {errors}");
        assert!(named(&errors), "{args:?}: {errors}");
        assert!(text.contains("{whole,"), "{args:?}: {text}");
        assert!(!text.contains("Twigs") && !text.contains("Leaves"), "{args:?}: {text}");
    }
    // With nothing to write, no file is made and none is emptied.
    let (fresh, kept) = (home.path().join("fresh.bib"), file("kept.bib", ""));
    let (code, _, errors) = run(&["bib", "export", "whole", "--to", kept.to_str().unwrap()]);
    assert_eq!(code, Some(0), "{errors}");
    let before = std::fs::read(&kept).unwrap();
    for path in [&fresh, &kept] {
        let (code, text, errors) = run(&["bib", "export", "twig", "--to", path.to_str().unwrap()]);
        assert_eq!(code, Some(1), "{errors}");
        assert!(
            errors.contains("Twigs") && text.contains("Nothing was written"),
            "{text}{errors}"
        );
    }
    assert!(!fresh.exists());
    assert_eq!(std::fs::read(&kept).unwrap(), before);
    for format in ["bibtex", "biblatex", "ris", "csl-json", "csv", "reading-list"] {
        for key in ["twig", "leaf"] {
            let (code, text, errors) = run(&["cite", key, "--format", format]);
            assert_ne!(code, Some(0), "{format} {key}: {text}{errors}");
            assert!(!text.contains("Twigs") && !text.contains("Leaves"), "{format}: {text}");
        }
    }

    let pack = home.path().join("pack");
    let (code, _, errors) = run(&[
        "pack",
        "twig",
        "leaf",
        "whole",
        "--to",
        pack.to_str().unwrap(),
        "--folder",
    ]);
    assert_eq!(code, Some(1), "{errors}");
    assert!(named(&errors), "{errors}");
    let files: Vec<_> = std::fs::read_dir(&pack)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    assert!(files.len() >= 7, "{files:?}");
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Lanterns"), "{path:?}: {text}");
        assert!(!text.contains("Twigs") && !text.contains("Leaves"), "{path:?}: {text}");
    }

    let (draft, copy) = (home.path().join("draft.docx"), home.path().join("copy.docx"));
    let words = "<w:p><w:r><w:t>See [@twig] and [@whole].</w:t></w:r></w:p>";
    std::fs::write(&draft, crate::office_support::docx(words)).unwrap();
    let (code, text, errors) = run(&["format", draft.to_str().unwrap(), "--to", copy.to_str().unwrap()]);
    assert_eq!(code, Some(1), "{text}{errors}");
    assert!(format!("{text}{errors}").contains("twig"), "{text}{errors}");
    assert!(!copy.exists());

    let into = project.to_str().unwrap();
    let (code, _, errors) = run(&["add-to-project", into, "twig", "--yes"]);
    assert_ne!(code, Some(0), "{errors}");
    assert_eq!(std::fs::read_to_string(&project).unwrap(), "");
}
