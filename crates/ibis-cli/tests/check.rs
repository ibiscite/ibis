//! `ibis check` through the real `ibis` executable: the manuscript is read by
//! its document child and the attachments by its PDF child.
//! Every manuscript, record and PDF here is invented.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::Value;

struct Project {
    home: TestHome,
}

impl Project {
    fn new() -> Self {
        let home = TestHome::new().unwrap();
        let root = home.path();
        std::fs::create_dir_all(root.join("papers")).unwrap();
        // Printed pages i, 1, 2: the lantern is on page 2.
        let pdf = ibis_sources::pdf::invented::invented_pdf(
            &[
                "Invented preface.",
                "Invented chapter opening.",
                "Invented page that holds a brass lantern by the door.",
            ],
            Some(&[(0, Some("r"), "", 1), (1, Some("D"), "", 1)]),
        );
        std::fs::write(root.join("papers/atlas.pdf"), pdf).unwrap();
        let project = Self { home };
        project.library("Invented seas");
        project
    }

    fn library(&self, title: &str) {
        std::fs::write(
            self.home.path().join("refs.bib"),
            format!(
                "@book{{atlas2026, title = {{An Invented Atlas}}, author = {{Lee, Ada}}, year = {{2026}}, \
                 file = {{Invented atlas:papers/atlas.pdf:application/pdf}}}}\n\
                 @book{{okafor2018, title = {{{title}}}, author = {{Okafor, Ada}}, year = {{2018}}}}\n"
            ),
        )
        .unwrap();
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.home.path().join(name), text).unwrap();
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(self.home.path())
            .arg("--file")
            .arg(self.home.path().join("refs.bib"))
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

const DRAFT: &str = "\
Lee finds \u{201c}a brass lantern\u{201d} [@atlas2026, p. 2].

Lee also finds \u{201c}a brass lantern by the door\u{201d} [@atlas2026, p. 1].

Okafor writes \u{201c}invented seas\u{201d} [@okafor2018], as [@ghost] does.
";

#[test]
fn reviewer_reply_checks_only_the_chosen_text_files() {
    let project = Project::new();
    let draft = "\u{feff}# Results\r\n\r\nThe lanterns shone\r\nacross the bay.";
    let reply = "Line 1: “The lanterns shone across the bay.”";
    project.write("paper.md", draft);
    project.write("reply.txt", reply);
    let (status, stdout, stderr) = project.run(&["check", "paper.md", "--reply", "reply.txt", "--json"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    let row = &serde_json::from_str::<Value>(&stdout).unwrap()["data"]["findings"][0];
    assert_eq!(row["status"], "moved");
    assert_eq!(row["replacement"], "“The lanterns shone across the bay.” (Lines 3–4)");
    assert_eq!(
        std::fs::read_to_string(project.home.path().join("paper.md")).unwrap(),
        draft
    );
    assert_eq!(
        std::fs::read_to_string(project.home.path().join("reply.txt")).unwrap(),
        reply
    );
    project.write("reply.txt", row["replacement"].as_str().unwrap());
    let (status, stdout, stderr) = project.run(&["check", "paper.md", "--reply", "reply.txt"]);
    assert_eq!(status, 0, "{stdout}{stderr}");
    assert!(stdout.contains("Lines 3–4"), "{stdout}");
}

#[test]
fn source_comments_do_not_infer_an_end_page_from_a_single_number() {
    let project = Project::new();
    project.write(
        "refs.bib",
        "@article{fen2023, title={Invented hills}, author={Fen, Ada}, year={2023}, pages={100}}\n",
    );
    project.write("model.rs", "// [@fen2023, p. 103]\n");
    let (status, stdout, stderr) = project.run(&["check", "model.rs"]);
    assert_eq!(status, 0, "{stdout}{stderr}");
    assert!(stdout.contains("Citations read: 1. Keys: 1. Problems: 0."), "{stdout}");
}

#[test]
fn source_comments_check_each_page_and_unknown_keys_through_the_document_child() {
    let project = Project::new();
    project.write(
        "refs.bib",
        "@article{fen2023, title={Clouds over invented hills}, author={Fen, Ada}, year={2023}, pages={1--9}}\n",
    );
    let valid = "name = \"# [@ghost]\"\r\nscore = 2  # [@fen2023, pp. 3-5]\r\n";
    project.write("model.py", valid);
    let (status, stdout, stderr) = project.run(&["check", "model.py"]);
    assert_eq!(status, 0, "{stdout}{stderr}");
    assert!(stdout.contains("Citations read: 1. Keys: 1. Problems: 0."), "{stdout}");

    let text = format!("{valid}# [@ghost]\n# [@fen2023, p. 12]\n# [@fen2023, {{here}}]\n# [@fen2023, ch. 12]\n");
    project.write("model.py", &text);
    let (status, stdout, stderr) = project.run(&["check", "model.py", "--json"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    let data = &serde_json::from_str::<Value>(&stdout).unwrap()["data"];
    assert_eq!(data["kind"], "comments");
    assert_eq!(data["citations"], 4);
    assert_eq!(data["keys"], 2);
    let findings = data["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "{data}");
    for (finding, (line, problem)) in findings
        .iter()
        .zip([(3, "missing"), (4, "page-out-of-range"), (5, "locator")])
    {
        assert_eq!(finding["place"]["line"], line);
        assert_eq!(finding["place"]["column"], 3);
        assert_eq!(finding["problem"], problem);
    }
    assert_eq!(findings[0]["key"], "ghost");
    assert_eq!(findings[1]["key"], "fen2023");
    assert_eq!(
        std::fs::read_to_string(project.home.path().join("model.py")).unwrap(),
        text
    );
}

#[test]
fn a_manuscript_is_checked_line_by_line_and_fails_the_build_on_findings() {
    let project = Project::new();
    project.write("draft.md", DRAFT);

    let (status, stdout, stderr) = project.run(&["check", "draft.md"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert_eq!(
        stdout,
        "5:31\tokafor2018\tThe quotation is cited without a page or other locator\n\
         5:49\tghost\tNo open library has this reference\n\
         Citations read: 4. Keys: 3. Problems: 2.\n\
         Read Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\nNo PDF: okafor2018\n"
    );

    let (status, stdout, stderr) = project.run(&["check", "draft.md", "--quotes"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert_eq!(
        stdout,
        "3:46\tatlas2026\tThe quotation isn’t on the cited page; it is on 2\n\
         5:31\tokafor2018\tThe quotation is cited without a page or other locator\n\
         5:31\tokafor2018\tQuotation not checked. Attachment text was unavailable. Run ibis attachments on this reference to check for files outside the library folder.\n\
         5:49\tghost\tNo open library has this reference\n\
         Citations read: 4. Keys: 3. Problems: 4.\n\
         Read Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\nNo PDF: okafor2018\n"
    );
    // The manuscript's text and the attachment's never reach the report.
    assert!(!stdout.contains("door") && !stdout.contains("Invented page"));

    let (status, stdout, _) = project.run(&["check", "draft.md", "--quotes", "--json"]);
    assert_eq!(status, 1);
    let answer: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["data"]["outcome"], "checked");
    assert_eq!(answer["data"]["complete"], true);
    let found = &answer["data"]["findings"][0];
    assert_eq!(
        (&found["problem"], &found["pages"], &found["place"]["line"]),
        (
            &Value::from("quote-on-other-page"),
            &serde_json::json!(["2"]),
            &Value::from(3)
        )
    );

    project.write(
        "clean.md",
        "Lee finds \u{201c}a brass lantern\u{201d} [@atlas2026, p. 2] and [@okafor2018].\n",
    );
    let (status, stdout, stderr) = project.run(&["check", "clean.md", "--quotes"]);
    assert_eq!(
        (status, stdout.as_str()),
        (
            0,
            "Citations read: 2. Keys: 2. Problems: 0.\nRead Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\nNo PDF: okafor2018\n"
        ),
        "{stderr}"
    );
}

#[test]
fn lab_note_citation_uses_the_literal_saved_key_even_when_the_library_changes() {
    let project = Project::new();
    project.write("lab.md", "[@wash].\n[@wash; @rinse].");
    let library = "@book{wash, title={Invented Wash Protocol}, author={Vale, Ada}, date={2025-03-04}, version={1}, doi={10.5555/wash.v1}}";
    project.write("refs.bib", library);
    let (status, set, stderr) = project.run(&["cite", "wash", "--format", "csl-json"]);
    assert_eq!(status, 0, "{stderr}");
    project.write("lab.json", &set);
    let check = ["check", "lab.md", "--set", "lab.json", "--citation", "wash"];
    let (_, text, _) = project.run(&check);
    assert!(
        text.starts_with("1:1, 2:1\twash\tSaved: version 1, dated 2025-03-04, DOI 10.5555/wash.v1."),
        "{text}"
    );
    project.write(
        "refs.bib",
        &library
            .replace("version={1}", "version={2}")
            .replace("wash.v1", "wash.v2"),
    );
    let mut args = check.to_vec();
    args.push("--json");
    let (status, json, _) = project.run(&args);
    assert_eq!(status, 1, "{json}");
    let data = &serde_json::from_str::<Value>(&json).unwrap()["data"];
    let entry = &data["revisions"]["wash"];
    assert_eq!(entry["saved"]["version"], "1");
    assert_eq!(entry["current"]["doi"], "10.5555/wash.v2");
    assert_eq!(entry["places"][1]["line"], 2);
    assert!(data["revisions"].get("rinse").is_none());
    assert!(data.get("cited").is_none());

    project.write(
        "refs.bib",
        &library
            .replace("Invented Wash Protocol", "Unrelated Study")
            .replace("version={1}", "version={7}"),
    );
    let (_, text, _) = project.run(&check);
    assert!(
        text.contains("Saved: version 1") && !text.contains("version 7"),
        "{text}"
    );

    project.library("Invented seas");
    let (_, text, _) = project.run(&check);
    assert!(
        text.contains("Saved: version 1") && !text.contains("In your library now"),
        "{text}"
    );
    assert_eq!(
        std::fs::read_to_string(project.home.path().join("lab.json")).unwrap(),
        set
    );
    project.write("lab.md", "[@atlas2026]");
    let (status, text, _) = project.run(&check);
    assert_eq!(status, 1);
    assert!(text.contains("isn’t cited") && !text.contains("wash.v1"), "{text}");
}

#[test]
fn a_reference_set_locks_the_cited_records_for_co_authors() {
    let project = Project::new();
    project.write("draft.md", "As [@atlas2026] and [@okafor2018] show.\n");
    let (status, set, stderr) = project.run(&["cite", "atlas2026", "okafor2018", "--format", "csl-json"]);
    assert_eq!(status, 0, "{stderr}");
    project.write("references.json", &set);
    let (status, stdout, stderr) = project.run(&["check", "draft.md", "--set", "references.json"]);
    assert_eq!(
        (status, stdout.as_str()),
        (
            0,
            "Citations read: 2. Keys: 2. Problems: 0.\nRead Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\nNo PDF: okafor2018\n"
        ),
        "{stderr}"
    );

    // A co-author's library has changed one record since the set was written.
    project.library("Invented seas, revised");
    let (status, stdout, _) = project.run(&["check", "draft.md", "--set", "references.json"]);
    assert_eq!(status, 1);
    assert_eq!(
        stdout,
        "1:21\tokafor2018\tThe record changed since the reference set was written\n\
         Citations read: 2. Keys: 2. Problems: 1.\n\
         Read Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\nNo PDF: okafor2018\n"
    );

    // A new revision is shown beside the saved one, without saying which is newer.
    project.library("Invented seas");
    let library = std::fs::read_to_string(project.home.path().join("refs.bib")).unwrap();
    project.write(
        "refs.bib",
        &library.replace(
            "year = {2018}",
            "date = {2019-02-03}, version = {2}, doi = {10.5555/seas.v2}",
        ),
    );
    let (status, stdout, _) = project.run(&["check", "draft.md", "--set", "references.json"]);
    assert_eq!(status, 1);
    assert!(
        stdout.starts_with(
            "1:21\tokafor2018\tThe record changed since the reference set was written\n\
             \t\tSaved: no version, dated 2018, no DOI. \
             In your library now: version 2, dated 2019-02-03, DOI 10.5555/seas.v2.\n"
        ),
        "{stdout}"
    );

    // Selecting either citation should still show the changed revision exactly once.
    for key in ["atlas2026", "okafor2018"] {
        let (status, report, _) = project.run(&["check", "draft.md", "--set", "references.json", "--citation", key]);
        assert_eq!(status, 1);
        assert_eq!(report.matches("In your library now: version 2").count(), 1, "{report}");
    }

    let (status, stdout, _) = project.run(&["check", "draft.md", "--set", "missing.json"]);
    assert_eq!(
        (status, stdout.as_str()),
        (1, "Couldn’t read the reference set: nothing is at that path.\n")
    );
    let (status, stdout, _) = project.run(&["check", "missing.md"]);
    assert_eq!(
        (status, stdout.as_str()),
        (1, "Couldn’t read the manuscript: nothing is at that path.\n")
    );
}

#[test]
fn a_following_page_or_typst_supplement_is_read_and_nocite_is_named() {
    let project = Project::new();
    project.write(
        "draft.md",
        "Lee finds \u{201c}a brass lantern\u{201d} [@atlas2026, p. 1f].\n",
    );
    let (status, stdout, stderr) = project.run(&["check", "draft.md", "--quotes"]);
    assert_eq!(
        (status, stdout.as_str()),
        (
            0,
            "Citations read: 1. Keys: 1. Problems: 0.\nRead Pandoc citation markers such as [@key, p. 12].\nChecked against refs.bib.\n"
        ),
        "{stderr}"
    );
    project.write("draft.typ", "Lee finds \"a brass lantern\" @atlas2026[p. 1].\n");
    let (status, stdout, _) = project.run(&["check", "draft.typ", "--quotes"]);
    assert_eq!(status, 1);
    assert!(stdout.contains("isn’t on the cited page; it is on 2"), "{stdout}");
    project.write("draft.tex", "\\nocite{*} See \\cite{atlas2026}.\n");
    let (status, stdout, _) = project.run(&["check", "draft.tex"]);
    assert_eq!(
        (status, stdout.as_str()),
        (
            0,
            "Citations read: 1. Keys: 1. Problems: 0.\n\
             Read LaTeX citation commands such as \\cite.\n\
             \\nocite{*} cites the whole bibliography; only the keys cited by name were checked.\nChecked against refs.bib.\n"
        )
    );
}

#[test]
fn a_manuscript_with_no_library_named_is_checked_against_its_own_bib() {
    let project = Project::new();
    project.write("more.bib", "@book{lantern, title={Invented Lanterns}, year={2022}}\n");
    project.write(
        "draft.tex",
        "See \\cite{atlas2026} and \\cite{ghost}. Also \\cite{lantern}.\n[cite: Vale maps]\n\\bibliography{refs,more}\n",
    );
    let output = project
        .home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .current_dir(project.home.path())
        .args(["check", "draft.tex"])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stdout}");
    assert!(
        stdout.starts_with("1:26\tghost\tNo open library has this reference\n2:1\t"),
        "{stdout}"
    );
    assert!(stdout.contains("\tCitation to fill in: “Vale maps”\n"), "{stdout}");
    assert!(!stdout.contains("atlas2026"), "{stdout}");
    assert!(stdout.ends_with("No PDF: lantern\n"), "{stdout}");
}

#[test]
fn a_pack_of_a_manuscript_goes_by_the_bib_it_names() {
    let project = Project::new();
    let pack = |to: &str| {
        let output = project
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(project.home.path())
            .args(["pack", "--document", "draft.tex", "--folder", "--to", to])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        (output.status.code(), String::from_utf8(output.stderr).unwrap())
    };
    project.write("draft.tex", "See \\cite{atlas2026}.\n\\bibliography{refs,gone}\n");
    let (status, said) = pack("one");
    assert!(status != Some(0) && said.contains("gone.bib"), "{said}");
    assert!(!project.home.path().join("one").exists());
    project.write("draft.tex", "See \\cite{atlas2026}.\n\\bibliography{refs}\n");
    let (_, said) = pack("two");
    assert!(project.home.path().join("two").is_dir(), "{said}");
}

#[test]
fn a_quotation_on_two_printed_pages_suggests_the_range_for_either_end() {
    let project = Project::new();
    let pdf = ibis_sources::pdf::invented::invented_pdf(
        &["The tide turns", "at dawn.", "The next day."],
        Some(&[(0, Some("D"), "", 387)]),
    );
    std::fs::write(project.home.path().join("papers/atlas.pdf"), pdf).unwrap();
    for (locator, status, problem) in [
        ("pp. 387–388", 0, None),
        ("p. 387", 0, Some("quote-page-range")),
        ("p. 388", 0, Some("quote-page-range")),
        ("p. 389", 1, Some("quote-on-other-page")),
        ("pp. 386–387", 1, Some("quote-on-other-page")),
        ("pp. 388–389", 1, Some("quote-on-other-page")),
        ("pp. 387, 389", 1, Some("quote-on-other-page")),
        ("pp. 386–389", 0, None),
    ] {
        project.write(
            "draft.md",
            &format!("\"The tide turns at dawn\" [@atlas2026, {locator}].\n"),
        );
        let (code, stdout, stderr) = project.run(&["check", "draft.md", "--quotes", "--json"]);
        assert_eq!(code, status, "{stdout}{stderr}");
        let answer: Value = serde_json::from_str(&stdout).unwrap();
        let findings = answer["data"]["findings"].as_array().unwrap();
        if let Some(problem) = problem {
            assert_eq!(findings.len(), 1);
            assert_eq!(findings[0]["problem"], problem);
            assert_eq!(findings[0]["pages"], serde_json::json!(["387–388"]));
        } else {
            assert!(findings.is_empty(), "{stdout}");
        }
        if problem == Some("quote-page-range") {
            let (_, report, _) = project.run(&["check", "draft.md", "--quotes"]);
            assert!(report.contains("runs on to page 388. Cite 387–388."), "{report}");
        }
    }
}

#[test]
fn a_block_is_checked_against_the_cited_pdf() {
    let project = Project::new();
    project.write(
        "blocks.qmd",
        "> a brass [small] lantern by the door [@atlas2026, p. 2]\n\n\
        > a glass [small] lantern by the door\n[@atlas2026, p. 2]\n\n\
        > a brass lantern by the door [@atlas2026, p. 1]\n\n\
        > [!NOTE]\n> a glass lantern [@atlas2026]\n\n\
        > “a glass lantern” [@atlas2026, p. 2]\n\n\
        > an uncited epigraph\n",
    );
    let (status, stdout, _) = project.run(&["check", "blocks.qmd", "--quotes", "--json"]);
    assert_eq!(status, 1);
    let data = &serde_json::from_str::<Value>(&stdout).unwrap()["data"];
    let findings = data["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "{data}");
    assert_eq!(findings[0]["place"]["line"], 4);
    assert_eq!(findings[0]["problem"], "quote-not-found");
    assert_eq!(findings[1]["problem"], "quote-on-other-page");
    assert_eq!(findings[2]["problem"], "quote-not-found");
    assert_eq!(findings[2]["place"]["line"], 11);
}

#[test]
fn a_partial_bibliography_checks_readable_files_and_names_the_rest() {
    let project = Project::new();
    let check = |draft: &str, json: bool| {
        let mut command = project.home.command(env!("CARGO_BIN_EXE_ibis"));
        command.current_dir(project.home.path()).args(["check", draft]);
        if json {
            command.arg("--json");
        }
        let output = command.stdin(std::process::Stdio::null()).output().unwrap();
        (output.status.code(), String::from_utf8(output.stdout).unwrap())
    };
    project.write("refs.ris", "TY  - BOOK\nID  - lamp\nTI  - South\nER  - \n");
    project.write("draft.md", "---\nbibliography: refs.ris\n---\n[@lam]");
    let (status, report) = check("draft.md", false);
    assert_eq!(status, Some(1), "{report}");
    assert!(report.contains("Didn’t check refs.ris"), "{report}");
    assert!(!report.contains("open library") && !report.contains("lamp"), "{report}");

    for (draft, text) in [
        (
            "draft.qmd",
            "---\nbibliography: [gone.bib, refs.bib]\n---\nSee [@atlas2026; @ghost].",
        ),
        (
            "draft.md",
            "---\nbibliography:\n  - refs.bib\n  - gone.bib\n---\nSee [@atlas2026; @ghost].",
        ),
        (
            "draft.typ",
            "See @atlas2026 and @ghost.\n#bibliography((\"refs.bib\", \"gone.bib\"))",
        ),
        (
            "draft.tex",
            "\\addbibresource{gone.bib}\n\\addbibresource{refs.bib}\n\\cite{atlas2026,ghost}",
        ),
    ] {
        project.write(draft, text);
        let (status, report) = check(draft, false);
        assert_eq!(status, Some(1), "{report}");
        assert!(
            report.contains("gone.bib") && report.contains("refs.bib") && report.contains("may be"),
            "{report}"
        );
        assert!(report.contains("ghost") && !report.contains("atlas2026"), "{report}");
        let (_, json) = check(draft, true);
        let data = &serde_json::from_str::<Value>(&json).unwrap()["data"];
        assert_eq!(data["unread_bibliography"][0], "gone.bib", "{json}");
    }
    project.write(
        "draft.md",
        "---\nbibliography: [gone.bib, refs.bib]\n---\nSee [@atlas2026].",
    );
    assert_eq!(check("draft.md", false).0, Some(1));
    project.write(
        "draft.typ",
        "See @atlas2026.\n#bibliography((\"refs.bib\", \"gone.bib\"))",
    );
    let (status, json) = check("draft.typ", true);
    assert_eq!(status, Some(1), "{json}");
    let data = &serde_json::from_str::<Value>(&json).unwrap()["data"];
    assert_eq!(data["citations"], 1);
    assert_eq!(data["findings"], serde_json::json!([]));
    assert_eq!(data["unread_bibliography"][0], "gone.bib");
    project.write(
        "draft.md",
        "---\nbibliography: [gone.bib, absent.bib]\n---\nSee [@atlas2026].",
    );
    assert!(check("draft.md", false).0.unwrap() > 1);
}

#[test]
fn typst_refuses_a_bibliography_when_no_file_opens() {
    let project = Project::new();
    project.write(
        "draft.typ",
        "See @atlas2026.\n#bibliography((\"gone.bib\", \"absent.bib\"))\n",
    );
    let check = |more: &[&str]| {
        let output = project
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(project.home.path())
            .args(more)
            .args(["check", "draft.typ"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (output.status.code(), text(output.stdout), text(output.stderr))
    };
    let (status, stdout, stderr) = check(&[]);
    assert!(status.is_some_and(|code| code > 1), "{status:?} {stdout}{stderr}");
    assert!(stdout.is_empty(), "{stdout}");
    assert!(
        stderr.contains("gone.bib as its bibliography, but there is no file at that path"),
        "{stderr}"
    );
    project.write("refs.unknown", "Not a library");
    project.write("draft.typ", r#"#bibliography("refs.unknown")"#);
    let (_, _, stderr) = check(&[]);
    assert!(
        stderr.contains("refs.unknown") && stderr.contains("format Ibis reads"),
        "{stderr}"
    );
    project.write("draft.typ", "See @atlas2026.\n#bibliography(\"gone.bib\")\n");
    // A library named by hand still checks it.
    let (status, stdout, stderr) = check(&["--file", "refs.bib"]);
    assert_eq!(status, Some(0), "{stdout}{stderr}");
}

#[test]
fn free_copy_quote_cli_previews_stdin_and_never_echoes_it() {
    let project = Project::new();
    let settings = project.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    std::fs::write(
        settings.join("settings.json"),
        r#"{"online_actions":true,"online_services":["unpaywall"],"unpaywall_email":"reader@example.org"}"#,
    )
    .unwrap();
    let check = |quote: &str, extra: &[&str]| {
        project.write("quotation.txt", quote);
        let output = project
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(["check", "--free-copy", "10.5555/lanterns", "--json"])
            .args(extra)
            .stdin(std::fs::File::open(project.home.path().join("quotation.txt")).unwrap())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let response: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(response["data"]["outcome"], "preview");
        assert!(!response.to_string().contains("private"));
        response["data"].clone()
    };
    let preview = check("private invented words", &[]);
    assert_eq!(preview["doi"], "10.5555/lanterns");
    assert!(preview["message"].as_str().unwrap().contains("reader@example.org"));
    let changed = check(
        "changed private words",
        &["--confirm-free-copy", preview["confirm"].as_str().unwrap()],
    );
    assert_ne!(changed["confirm"], preview["confirm"]);
}

#[test]
fn verify_checks_just_the_selection_from_stdin() {
    let project = Project::new();
    let draft = "See Lee (2015) and [@missing].";
    project.write("draft.md", draft);
    let root = project.home.path();
    for (selection, status, expected) in [
        ("Lee (2015)", 1, "1 · Lee (2015) · Year differs"),
        (
            "Lee, A. (2026). An Invented\nAtlas.",
            0,
            "1 · Lee, A. (2026). An Invented Atlas. · Found in the library (@atlas2026)",
        ),
        (
            "Lee, A. (2026). An Invented Atlas.\n(Fen, 2025)",
            1,
            "1 · Lee, A. (2026). An Invented Atlas. · Found in the library (@atlas2026)\n2 · Fen, 2025 · Not found · Looked in: the library",
        ),
    ] {
        project.write("selection.txt", selection);
        let output = project
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(root)
            .args(["--file", "refs.bib", "verify"])
            .stdin(std::fs::File::open(root.join("selection.txt")).unwrap())
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(status), "{output:?}");
        assert_eq!(String::from_utf8(output.stdout).unwrap().trim(), expected);
    }
    assert_eq!(std::fs::read_to_string(root.join("draft.md")).unwrap(), draft);
}

#[test]
fn verify_reads_a_reference_list_named_by_its_file() {
    let project = Project::new();
    project.write(
        "list.txt",
        "Lee, A. (2026). An invented atlas.\nGhost, A. (2020). Nobody wrote this.\n",
    );
    let (status, stdout, stderr) = project.run(&["verify", "list.txt"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert!(stdout.contains("Found in the library (@atlas2026)"), "{stdout}");
    assert!(stdout.contains("2 · Ghost"), "{stdout}");
    project.write("draft.txt", "See Lee (2015) for the atlas.\n");
    let (status, stdout, _) = project.run(&["verify", "draft.txt"]);
    assert_eq!(status, 1);
    assert_eq!(stdout.trim(), "1 · Lee (2015) · Year differs");
    std::fs::write(project.home.path().join("draft.docx"), b"PK\x03\x04\xff\xfe").unwrap();
    let (status, _, stderr) = project.run(&["verify", "draft.docx"]);
    assert_ne!(status, 0);
    assert!(stderr.contains("ibis check draft.docx"), "{stderr}");
}

#[test]
fn outside_pdf_leaves_other_quotations_checked() {
    let project = Project::new();
    let outside = Project::new();
    project.write("refs.bib",&format!("@book{{atlas2026,title={{Atlas}},file={{papers/atlas.pdf}}}}\n@book{{okafor2018,title={{Seas}},file={{{}}}}}",outside.home.path().join("papers/atlas.pdf").display()));
    project.write(
        "draft.md",
        "Lee finds “a brass lantern” [@okafor2018, p. 2].\n\nLee finds “a brass lantern” [@atlas2026, p. 1].",
    );
    let (status, stdout, stderr) = project.run(&["check", "draft.md", "--quotes"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert!(
        stdout.contains("okafor2018\tQuotation not checked")
            && stdout.contains("atlas2026\tThe quotation isn’t on the cited page"),
        "{stdout}"
    );
}

#[test]
fn manuscript_guard_explains_unreadable_names() {
    let project = Project::new();
    for draft in [
        r#"#bibliography("https://example.org/refs.bib")"#,
        r#"#bibliography(bytes(read(path)))"#,
        r#"#bibliography("unclosed"#,
    ] {
        project.write("draft.typ", draft);
        let output = project
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(project.home.path())
            .args(["check", "draft.typ"])
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains("Ibis can't read this kind of bibliography name"),
            "{stderr}"
        );
        assert!(stderr.contains(draft), "{stderr}");
        assert!(stderr.contains("--file or --app-libraries"), "{stderr}");
    }
}

#[test]
fn unread_pages_leave_only_the_unconfirmed_quote_unchecked() {
    let project = Project::new();
    let pdf = ibis_sources::pdf::invented::invented_pdf(
        &["The tide turns at dawn.", "", "12", "The ship sailed."],
        Some(&[(0, Some("D"), "", 10)]),
    );
    std::fs::write(project.home.path().join("papers/atlas.pdf"), pdf).unwrap();
    project.write(
        "draft.md",
        "\"The tide turns at dawn\" [@atlas2026, p. 10].\n\n\"The ship came home\" [@atlas2026, p. 11].\n",
    );
    let (code, stdout, _) = project.run(&["check", "draft.md", "--quotes", "--json"]);
    assert_eq!(code, 1, "{stdout}");
    let answer: Value = serde_json::from_str(&stdout).unwrap();
    let findings = answer["data"]["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1, "{stdout}");
    assert_eq!(findings[0]["problem"], "quote-unchecked");
    assert_eq!(findings[0]["pages"], serde_json::json!(["2–3"]));
    let (_, report, _) = project.run(&["check", "draft.md", "--quotes"]);
    assert!(report.contains("couldn’t read these PDF pages (2–3)"), "{report}");
}

#[test]
fn an_appendix_page_range_checks_in_markdown_and_latex() {
    let project = Project::new();
    let pdf =
        ibis_sources::pdf::invented::invented_pdf(&["The tide turns", "at dawn."], Some(&[(0, Some("D"), "A-", 3)]));
    std::fs::write(project.home.path().join("papers/atlas.pdf"), pdf).unwrap();
    for (name, text) in [
        ("draft.md", r#""The tide turns at dawn" [@atlas2026, pp. A-3–A-4]."#),
        (
            "draft.tex",
            r#"``The tide turns at dawn'' \cite[pp.~A-3--A-4]{atlas2026}."#,
        ),
    ] {
        project.write(name, text);
        let (code, stdout, stderr) = project.run(&["check", name, "--quotes"]);
        assert_eq!(code, 0, "{stdout}{stderr}");
    }
}

impl Project {
    /// The exhibit after a replacement: these pages, printed from 1.
    fn exhibit(&self, pages: &[&str]) {
        let pdf = ibis_sources::pdf::invented::invented_pdf(pages, Some(&[(0, Some("D"), "", 1)]));
        std::fs::write(self.home.path().join("papers/atlas.pdf"), pdf).unwrap();
    }

    fn pages(&self, args: &[&str]) -> (i32, Value) {
        let (code, stdout, stderr) = self.run(&[&["correct-pages"][..], args, &["--json"]].concat());
        let answer: Value = serde_json::from_str(&stdout).unwrap_or_else(|_| panic!("{stdout}{stderr}"));
        (code, answer["data"].clone())
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.home.path().join(name)).unwrap()
    }
}

const RENUMBERED: [&str; 7] = [
    "Invented cover.",
    "Inserted map.",
    "Inserted key.",
    "The tide turns at dawn by the wall.",
    "Lamps burn blue all night here.",
    "The bell rings twice at noon.",
    "The bell rings twice at noon.",
];

#[test]
fn only_a_chosen_page_changes_in_a_copy_of_the_manuscript() {
    let project = Project::new();
    project.exhibit(&RENUMBERED);
    let draft = "\u{feff}\"The tide turns at dawn\" [@atlas2026, p. 2].\r\n\r\n\
                 \"Lamps burn blue all night\" [see @atlas2026, p. 3, my emphasis].\r\n\r\n\
                 No words here [@atlas2026, p. 3].\r\n\r\n\
                 \"The bell rings twice at noon\" [@atlas2026, p. 4].\r\n";
    project.write("draft.md", draft);
    let (code, review) = project.pages(&["draft.md"]);
    assert_eq!(code, 1, "{review}");
    assert_eq!(review["outcome"], "review");
    let found = review["corrections"].as_array().unwrap();
    let to: Vec<_> = found.iter().map(|page| (&page["from"], &page["to"])).collect();
    assert_eq!(serde_json::json!(to), serde_json::json!([["2", "4"], ["3", "5"]]));
    let reasons: Vec<_> = review["unresolved"]
        .as_array()
        .unwrap()
        .iter()
        .map(|page| page["reason"].as_str().unwrap())
        .collect();
    assert_eq!(reasons, ["no-quotation", "several-places"]);

    let id = found[1]["id"].as_str().unwrap();
    let (code, written) = project.pages(&["draft.md", "--apply", id, "--to", "copy.md"]);
    assert_eq!(code, 0, "{written}");
    assert_eq!(written["outcome"], "written");
    assert_eq!(written["left"], 1);
    assert_eq!(project.read("copy.md"), draft.replace("p. 3, my", "p. 5, my"));
    assert_eq!(project.read("draft.md"), draft);

    for (to, reason) in [
        ("copy.md", "output-exists"),
        ("draft.md", "same-file"),
        ("copy.tex", "output-kind"),
    ] {
        let (code, refused) = project.pages(&["draft.md", "--apply", id, "--to", to]);
        assert_eq!((code, refused["reason"].as_str()), (1, Some(reason)));
    }
    assert_eq!(project.read("draft.md"), draft);
    for alone in [&["--to", "new.md"][..], &["--apply", id]] {
        let (code, _, _) = project.run(&[&["correct-pages", "draft.md"][..], alone].concat());
        assert_eq!(code, 2);
    }
}

#[test]
fn a_page_correction_ends_when_the_manuscript_or_the_exhibit_changes() {
    let project = Project::new();
    project.exhibit(&RENUMBERED);
    let draft = "\"The tide turns at dawn\" [@atlas2026, p. 2].\n";
    let review = || {
        project.write("draft.md", draft);
        project.exhibit(&RENUMBERED);
        let (_, review) = project.pages(&["draft.md"]);
        review["corrections"][0]["id"].as_str().unwrap().to_owned()
    };
    let refused = |id: &str| {
        let (code, result) = project.pages(&["draft.md", "--apply", id, "--to", "copy.md"]);
        assert_eq!((code, result["reason"].as_str()), (1, Some("changed")), "{result}");
        assert!(!project.home.path().join("copy.md").exists());
    };
    let id = review();
    project.write("draft.md", &format!("{draft}One more line.\n"));
    refused(&id);
    let id = review();
    // Another page goes in: the words are on page 5 now.
    project.exhibit(&[
        "Invented cover.",
        "One.",
        "Two.",
        "Three.",
        "The tide turns at dawn by the wall.",
    ]);
    refused(&id);
    let id = review();
    let twice = [&RENUMBERED[..], &["The tide turns at dawn by the wall."]].concat();
    project.exhibit(&twice);
    refused(&id);
    review();
    refused("0123456789abcdef");
}

#[test]
fn a_moved_range_is_written_as_each_format_writes_it() {
    let project = Project::new();
    project.exhibit(&[
        "Invented cover.",
        "Inserted map.",
        "The tide turns",
        "at dawn.",
        "The next day.",
    ]);
    for (name, text, wanted) in [
        ("a.md", "\"The tide turns at dawn\" [@atlas2026, pp. 1–2].", "pp. 3–4"),
        (
            "b.tex",
            r"``The tide turns at dawn'' \cite[pp.~1--2]{atlas2026}.",
            "pp.~3--4",
        ),
        ("c.typ", "\"The tide turns at dawn\" @atlas2026[pp. 1-2].", "pp. 3-4"),
    ] {
        project.write(name, text);
        let (_, review) = project.pages(&[name]);
        let id = review["corrections"][0]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{review}"));
        let copy = format!("copy-{name}");
        let (code, written) = project.pages(&[name, "--apply", id, "--to", &copy]);
        assert_eq!(code, 0, "{written}");
        let old = wanted.replace('3', "1").replace('4', "2");
        assert_eq!(project.read(&copy), text.replace(&old, wanted));
        assert_eq!(project.read(name), text);
    }
}

#[test]
fn a_page_that_is_not_certain_is_listed_and_never_offered() {
    let project = Project::new();
    project.exhibit(&RENUMBERED);
    for (text, reason) in [
        ("\"The tide turns\" [@atlas2026, p. 2].", "shortened"),
        ("\"The tide \u{2026} by the wall\" [@atlas2026, p. 2].", "shortened"),
        ("\"The tide turns at dawn\" [@atlas2026, pp. 1, 2].", "unwritable"),
        (
            "\"The tide turns at dawn\" [@atlas2026, p. 2; @okafor2018, p. 2].",
            "several-references",
        ),
        ("\"The tide turns at dawn\" [@ghost, p. 2].", "reference"),
        (
            "\"The tide turns at dawn\" [@atlas2026, p. 4; @okafor2018, p. 3].",
            "several-references",
        ),
        ("\"by the wall. Lamps burn blue\" [@atlas2026, p. 4].", "several-places"),
        // On the cited page, and on the next one too.
        ("\"The bell rings twice at noon\" [@atlas2026, p. 6].", "several-places"),
        ("\"Clouds gather over some marsh\" [@atlas2026, p. 2].", "not-found"),
    ] {
        project.write("draft.md", text);
        let (code, review) = project.pages(&["draft.md"]);
        assert_eq!(code, 1, "{review}");
        assert_eq!(review["corrections"], serde_json::json!([]), "{text}");
        assert_eq!(review["unresolved"][0]["reason"], reason, "{text}");
    }
    project.write("draft.md", "\"The tide turns at dawn\" [@atlas2026, p. 2].");
    let unlabelled = ibis_sources::pdf::invented::invented_pdf(&RENUMBERED, None);
    std::fs::write(project.home.path().join("papers/atlas.pdf"), unlabelled).unwrap();
    let (_, review) = project.pages(&["draft.md"]);
    assert_eq!(review["corrections"], serde_json::json!([]));
    assert_eq!(review["unresolved"][0]["reason"], "pages-unknown");
}

#[test]
fn a_cited_reference_without_a_pdf_is_named_and_the_check_still_passes() {
    let project = Project::new();
    project.write("lamps.pdf", "%PDF-1.4\n%%EOF\n");
    project.write(
        "refs.bib",
        "@book{lamps, title={Invented Lamps}, year={2020}, file={lamps.pdf}}\n@book{harbour, title={Invented Harbour}, year={2021}}\n",
    );
    project.write("paper.md", "See [@lamps; @harbour].\n");
    let (status, stdout, stderr) = project.run(&["check", "paper.md"]);
    assert_eq!(status, 0, "{stdout}{stderr}");
    assert!(stdout.contains("No PDF: harbour"), "{stdout}");
    assert!(stdout.contains("Problems: 0."), "{stdout}");
}
