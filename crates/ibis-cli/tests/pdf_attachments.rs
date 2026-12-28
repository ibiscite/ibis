//! A BibTeX library's PDF attachments, read through the real `ibis`
//! executable: the extractor runs as its child process.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::Value;
use std::path::PathBuf;

/// A folder of its own, with a library whose attachments are invented files.
struct Library {
    home: TestHome,
    root: PathBuf,
    program: PathBuf,
}

impl Library {
    fn allow_outside(&self, on: bool) {
        let path = self
            .home
            .config_dir()
            .join(ibis_engine::settings::PROFILE)
            .join("settings.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(
            path,
            serde_json::json!({"schema_version":2, "attachment_text_outside_library":on}).to_string(),
        )
        .unwrap();
    }

    fn new() -> Self {
        let home = TestHome::new().unwrap();
        let root = home.path().to_path_buf();
        std::fs::create_dir_all(root.join("papers")).unwrap();
        let pdf = ibis_sources::pdf::invented::invented_pdf(
            &[
                "Invented preface.",
                "Invented chapter opening.",
                "Invented page that holds a brass lantern.",
            ],
            Some(&[(0, Some("r"), "", 1), (1, Some("D"), "", 1)]),
        );
        std::fs::write(root.join("papers/atlas.pdf"), pdf).unwrap();
        std::fs::write(root.join("papers/notes.pdf"), "Invented notes saved as text.").unwrap();
        std::fs::write(
            root.join("refs.bib"),
            "@book{atlas2026,\n  title = {An Invented Atlas},\n  author = {Lee, Ada},\n  year = {2026},\n  \
             file = {Invented atlas:papers/atlas.pdf:application/pdf;Invented notes:papers/notes.pdf:application/pdf;\
             Gone:papers/gone.pdf:application/pdf}\n}\n",
        )
        .unwrap();
        let program = PathBuf::from(env!("CARGO_BIN_EXE_ibis"));
        Self { home, root, program }
    }

    #[cfg(target_os = "linux")]
    fn without_page_helper(mut self) -> Self {
        // Ibis resolves helpers relative to its executable. Give this fixture
        // its own installation so system tools cannot change the case it tests.
        let installation = self.home.runtime_dir().join("without-helper");
        std::fs::create_dir(&installation).unwrap();
        let program = installation.join("ibis");
        if std::fs::hard_link(&self.program, &program).is_err() {
            std::fs::copy(&self.program, &program).unwrap();
        }
        self.program = program;
        self
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let library = self.root.join("refs.bib");
        let output = self
            .home
            .command(&self.program)
            .arg("--file")
            .arg(&library)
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

    fn json(&self, args: &[&str]) -> Value {
        let mut args = args.to_vec();
        args.push("--json");
        let (status, stdout, stderr) = self.run(&args);
        assert_eq!(status, 0, "{stdout}{stderr}");
        serde_json::from_str(&stdout).unwrap()
    }
}

#[test]
fn outside_attachments_need_the_device_permission_for_outline_read_and_find_in() {
    let mut library = Library::new();
    let inner = library.root.join("library");
    std::fs::create_dir(&inner).unwrap();
    library.root = inner;
    std::fs::write(
        library.root.join("refs.bib"),
        "@book{atlas2026, title={Invented atlas}, file={../papers/atlas.pdf}}",
    )
    .unwrap();
    let (status, stdout, stderr) = library.run(&["attachments", "atlas2026"]);
    assert_eq!(status, 0, "{stderr}");
    assert!(stdout.contains("Settings › Libraries"), "{stdout}{stderr}");
    assert!(!stdout.contains("atlas.pdf"));
    library.allow_outside(true);
    let outline = library.json(&["attachments", "atlas2026"]);
    let attachment = &outline["data"]["attachments"][0];
    assert_eq!(attachment["text"], "available");
    let id = attachment["id"].as_str().unwrap();
    assert_eq!(
        library.json(&["read", id])["data"]["pages"][0]["text"],
        "Invented preface."
    );
    assert_eq!(
        library.json(&["find", id, "lantern"])["data"]["passages"][0]["pdf_page"],
        3
    );
    library.allow_outside(false);
    assert_eq!(
        library.json(&["attachments", "atlas2026"])["data"]["attachments"][0]["text"],
        "outside-library"
    );
    for args in [vec!["read", id], vec!["find", id, "lantern"]] {
        let (status, stdout, stderr) = library.run(&args);
        assert_ne!(status, 0);
        assert!(stderr.contains("Settings › Libraries"), "{stdout}{stderr}");
        assert!(!stderr.contains("atlas.pdf"), "{stderr}");
    }
}

#[test]
fn a_command_waiting_for_its_request_loses_the_outside_permission_when_it_is_turned_off() {
    use std::io::Write;
    use std::process::Stdio;
    let mut library = Library::new();
    let inner = library.root.join("library");
    std::fs::create_dir(&inner).unwrap();
    library.root = inner;
    std::fs::write(
        library.root.join("refs.bib"),
        "@book{atlas2026, title={Invented atlas}, file={../papers/atlas.pdf}}",
    )
    .unwrap();
    library.allow_outside(true);
    let outline = library.json(&["attachments", "atlas2026"]);
    let id = &outline["data"]["attachments"][0]["id"];
    let mut child = library
        .home
        .command(&library.program)
        .arg("--file")
        .arg(library.root.join("refs.bib"))
        .args(["call", "read", "--stdin", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // The command opens its library first, then waits here.
    std::thread::sleep(std::time::Duration::from_secs(1));
    library.allow_outside(false);
    let request = serde_json::json!({"attachment": id}).to_string();
    child.stdin.take().unwrap().write_all(request.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    let answer = String::from_utf8(output.stdout).unwrap();
    assert!(!output.status.success(), "{answer}");
    assert!(answer.contains("attachment-outside-library"), "{answer}");
}

#[cfg(unix)]
#[test]
fn a_symlink_inside_the_library_cannot_authorize_an_outside_attachment() {
    let mut library = Library::new();
    let target = library.root.join("papers/atlas.pdf");
    let inner = library.root.join("library");
    std::fs::create_dir(&inner).unwrap();
    std::os::unix::fs::symlink(target, inner.join("escape.pdf")).unwrap();
    library.root = inner;
    std::fs::write(
        library.root.join("refs.bib"),
        "@book{atlas2026, title={Invented atlas}, file={escape.pdf}}",
    )
    .unwrap();
    let outline = library.json(&["attachments", "atlas2026"]);
    assert_eq!(
        outline["data"]["attachments"][0]["text"], "outside-library",
        "{outline}"
    );
    assert!(!outline.to_string().contains("escape.pdf"));
}

#[test]
fn ibis_read_gives_a_bib_pdf_attachments_pages_with_their_printed_labels() {
    let library = Library::new();
    let outline = library.json(&["attachments", "atlas2026"]);
    let attachments = outline["data"]["attachments"].as_array().unwrap();
    assert_eq!(
        attachments
            .iter()
            .map(|attachment| attachment["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["available", "not-pdf", "missing"]
    );
    let atlas = &attachments[0];
    assert_eq!(
        (atlas["pages"].as_u64(), atlas["pages_known"].as_bool()),
        (Some(3), Some(true))
    );
    assert_eq!(atlas["cite_pages_known"], true);
    let id = atlas["id"].as_str().unwrap().to_owned();
    let outline = serde_json::to_string(&outline).unwrap();
    assert!(
        !outline.contains("papers") && !outline.contains("atlas.pdf"),
        "no path leaves the engine: {outline}"
    );

    let read = library.json(&["read", &id, "--pages", "1-2"]);
    let pages = read["data"]["pages"].as_array().unwrap();
    assert_eq!(
        (&pages[0]["pdf_page"], &pages[0]["cite_page"], &pages[0]["text"]),
        (&Value::from(1), &Value::from("i"), &Value::from("Invented preface."))
    );
    assert_eq!(pages[1]["cite_page"], "1");
    assert_eq!(read["data"]["next"]["first_page"], 3);

    let (status, stdout, _) = library.run(&["find", &id, "brass LANTERN"]);
    assert_eq!(status, 0);
    assert_eq!(
        stdout,
        "[file page 3, printed page 2]\tInvented page that holds a brass lantern.\t@atlas2026\n"
    );
    let (status, stdout, stderr) = library.run(&["find", &id, "brass lantern", "--keys"]);
    assert_eq!((status, stdout.as_str(), stderr.as_str()), (0, "atlas2026\tp. 2\n", ""));
    let passages = library.json(&["find", &id, "brass lantern"]);
    assert_eq!(passages["data"]["citekey"], "atlas2026");
    assert_eq!(passages["data"]["passages"][0]["pdf_page_index"], 2);
    assert_eq!(passages["data"]["passages"][0]["cite_page"], "2");
    let (status, stdout, _) = library.run(&["attachments", "atlas2026"]);
    assert_eq!(status, 0);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(
        lines[0].ends_with("\ttext, 3 pages with printed page numbers"),
        "{stdout}"
    );
    assert!(lines[1].ends_with("\tno text: the file isn’t a PDF"), "{stdout}");
    assert!(
        lines[2].ends_with("\tno text: no file where the library says"),
        "{stdout}"
    );

    // A file that is not a PDF is refused, with outline saying why.
    let notes = attachments[1]["id"].as_str().unwrap();
    let (status, _, stderr) = library.run(&["read", notes]);
    assert_ne!(status, 0);
    assert!(stderr.contains("ibis attachments"), "{stderr}");
}

#[cfg(unix)]
#[test]
fn a_citation_key_names_the_one_attachment_that_can_be_read() {
    let library = Library::new();
    let text = library.json(&["read", "atlas2026", "--pages", "3"]);
    assert!(text.to_string().contains("brass lantern"), "{text}");
    let found = library.json(&["find", "atlas2026", "brass lantern"]);
    assert_eq!(found["data"]["passages"].as_array().unwrap().len(), 1, "{found}");
    // With two to choose from, the person chooses.
    std::fs::copy(
        library.root.join("papers/atlas.pdf"),
        library.root.join("papers/notes.pdf"),
    )
    .unwrap();
    let (code, _, stderr) = library.run(&["read", "atlas2026"]);
    assert_eq!(code, 3, "{stderr}");
    assert!(stderr.contains("ibis attachments atlas2026 --file "), "{stderr}");
    let (code, _, stderr) = library.run(&["read", "nobody"]);
    assert_eq!(code, 4);
    assert!(stderr.contains("no reference has the key 'nobody'"), "{stderr}");
}

// Making a link takes special rights on Windows.
#[cfg(unix)]
#[test]
fn a_linked_pdf_is_never_followed() {
    let library = Library::new();
    let papers = library.root.join("papers");
    std::fs::rename(papers.join("atlas.pdf"), library.root.join("elsewhere.pdf")).unwrap();
    std::os::unix::fs::symlink(library.root.join("elsewhere.pdf"), papers.join("atlas.pdf")).unwrap();
    let outline = library.json(&["attachments", "atlas2026"]);
    assert_eq!(outline["data"]["attachments"][0]["text"], "not-local");
}

#[test]
fn a_printed_page_must_survive_the_key_list_unchanged() {
    let library = Library::new();
    let pdf = ibis_sources::pdf::invented::invented_pdf(
        &["Amber lantern.", "Violet lantern."],
        Some(&[(0, None, "1-2", 1), (1, None, "1--2", 1)]),
    );
    std::fs::write(library.root.join("papers/atlas.pdf"), pdf).unwrap();
    let outline = library.json(&["attachments", "atlas2026"]);
    let id = outline["data"]["attachments"][0]["id"].as_str().unwrap();
    let (code, output, _) = library.run(&["find", id, "amber", "--keys"]);
    assert_eq!((code, output.as_str()), (0, "atlas2026\tp. 1-2\n"));
    let found = library.json(&["find", id, "violet"]);
    assert_eq!(found["data"]["passages"][0]["cite_page"], "1--2");
    // A refusal withholds the entire list, even the first, readable result.
    let (code, output, errors) = library.run(&["find", id, "lantern", "--keys"]);
    assert_eq!((code, output.as_str()), (3, ""));
    assert!(errors.contains("--json"), "{errors}");
}

#[test]
fn contradicting_pdf_labels_give_no_cite_pages_in_outline_read_or_find_in() {
    let library = Library::new();
    let pdf = ibis_sources::pdf::invented::invented_pdf(
        &["Invented preface.\niv", "78\nAn invented brass lantern."],
        Some(&[(0, Some("r"), "", 5), (1, Some("D"), "", 79)]),
    );
    std::fs::write(library.root.join("papers/atlas.pdf"), pdf).unwrap();
    let outline = library.json(&["attachments", "atlas2026"]);
    let attachment = &outline["data"]["attachments"][0];
    assert_eq!(attachment["cite_pages_known"], false);
    let id = attachment["id"].as_str().unwrap();
    let read = library.json(&["read", id]);
    for page in read["data"]["pages"].as_array().unwrap() {
        assert_eq!(page["cite_page"], Value::Null);
    }
    let found = library.json(&["find", id, "lantern"]);
    assert_eq!(found["data"]["passages"][0]["cite_page"], Value::Null);
    let (status, stdout, stderr) = library.run(&["find", id, "lantern", "--keys"]);
    assert_eq!((status, stdout.as_str()), (0, "atlas2026\n"));
    assert!(stderr.contains("doesn’t say which printed page"), "{stderr}");
}

#[test]
fn a_quotation_can_be_compared_with_a_replacement_without_reusing_the_old_attachment() {
    let library = Library::new();
    let words = "holds a brass lantern";
    let old = library.json(&["find", "atlas2026", words]);
    let old_id = old["data"]["attachment"].as_str().unwrap();
    let pages = [
        "The guide holds a bronze lantern.",
        "A new chapter.",
        "The tide turned.",
        "East holds a brass lantern. West holds a brass lantern.",
    ];
    std::fs::write(
        library.root.join("papers/atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&pages, Some(&[(0, Some("D"), "", 31)])),
    )
    .unwrap();
    assert_ne!(library.run(&["find", old_id, words, "--quotation"]).0, 0);
    let review = library.json(&["find", "atlas2026", words, "--quotation"]);
    let current = &review["data"];
    assert_ne!(current["attachment"], old_id);
    let hits = current["passages"].as_array().unwrap();
    assert_eq!(hits.len(), 3, "{current}");
    for hit in &hits[..2] {
        assert_eq!(hit["exact"], true);
        assert_eq!(hit["quote"], words);
        assert_eq!(hit["pdf_page"], 4);
        assert_eq!(hit["cite_page"], "34");
    }
    assert_ne!(hits[0]["text"], hits[1]["text"]);
    assert_eq!(hits[2]["exact"], false);
    assert_eq!(hits[2]["quote"], "holds a bronze lantern");
    assert_eq!(hits[2]["pdf_page"], 1);
    assert_ne!(library.run(&["quote", "atlas2026", words, "--pdf-page", "1"]).0, 0);
    assert_ne!(library.run(&["find", "atlas2026", words, "--quotation", "--keys"]).0, 0);
    let split = library.json(&["find", "atlas2026", "chapter. The tide turned", "--quotation"]);
    let span = &split["data"]["passages"][0];
    assert_eq!(span["exact"], true);
    assert_eq!(span["pdf_page"], 2);
    assert_eq!(span["last_pdf_page"], 3);
    assert_eq!(span["cite_page"], "32");
    assert_eq!(span["last_cite_page"], "33");
    let missing = library.json(&["find", "atlas2026", "The moon rose at midnight", "--quotation"]);
    assert_eq!(missing["data"]["passages"], serde_json::json!([]));
    assert!(missing["data"]["notice"].as_str().unwrap().contains("unchanged"));
}

#[test]
fn quote_uses_a_verified_printed_label_or_a_page_supplied_by_the_reader() {
    let library = Library::new();
    let path = library.root.join("papers/atlas.pdf");
    let pages = [
        "The brass lantern is on the cover.",
        "Invented text: A brass  lan-\ntern shines.",
    ];
    let labels = &[(0, None, "Cover", 1), (1, Some("D"), "", 417)];
    std::fs::write(&path, ibis_sources::pdf::invented::invented_pdf(&pages, Some(labels))).unwrap();
    let outline = || {
        library.json(&["attachments", "atlas2026"])["data"]["attachments"][0]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let id = outline();

    let (status, _, stderr) = library.run(&["quote", &id, "brass lantern"]);
    assert_ne!(status, 0);
    assert!(stderr.contains("more than one PDF page"), "{stderr}");
    let (status, _, stderr) = library.run(&["quote", &id, "bronze lantern"]);
    assert_ne!(status, 0);
    assert!(stderr.contains("weren’t found together on a PDF page"), "{stderr}");

    let found = library.json(&["find", &id, "A BRASS LANTERN"]);
    let matched = &found["data"]["passages"][0];
    assert_eq!(matched["quote"], "A brass lantern");
    assert_eq!(matched["pdf_page"], 2);
    let words = matched["quote"].as_str().unwrap();
    let (status, stdout, stderr) = library.run(&["quote", &id, words, "--pdf-page", "2"]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "“A brass lantern” (Lee, 2026, p. 417)\n");
    assert!(stderr.contains("Found on PDF page 2, printed page 417."), "{stderr}");
    let via_call = serde_json::json!({"attachment": id, "quote": "A BRASS LANTERN", "pdf_page": 2}).to_string();
    let result = library.json(&["call", "quote", "--params", &via_call]);
    assert_eq!(result["data"]["text"], stdout.trim());
    assert_eq!(result["data"]["quote"], "A brass lantern");
    assert_eq!(result["data"]["pdf_page"], 2);
    assert_eq!(result["data"]["cite_page"], "417");

    std::fs::write(&path, ibis_sources::pdf::invented::invented_pdf(&pages, None)).unwrap();
    let (status, _, _) = library.run(&["quote", &id, words]);
    assert_ne!(status, 0, "a replaced PDF retires the previous attachment id");
    let id = outline();
    let unknown = library.json(&["quote", &id, words]);
    assert!(unknown["data"]["cite_page"].is_null());
    assert!(unknown["data"]["text"].is_null());
    assert_eq!(
        unknown["data"]["notice"],
        "Found on PDF page 2. The PDF doesn’t say which printed page that is, so add it by hand."
    );
    let (status, stdout, stderr) = library.run(&["quote", &id, words]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "“A brass lantern”\n");
    assert!(
        stderr.contains("Found on PDF page 2. The PDF doesn’t say which printed page that is, so add it by hand."),
        "{stderr}"
    );
    let (status, stdout, stderr) = library.run(&["quote", &id, words, "--page", "419"]);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "“A brass lantern” (Lee, 2026, p. 419)\n");
    assert!(
        stderr.contains("Found on PDF page 2. Printed page unknown. Citing page 419 as supplied."),
        "{stderr}"
    );
}

#[test]
fn pdf_find_lists_skipped_pages_with_and_without_matches() {
    let library = Library::new();
    std::fs::write(
        library.root.join("papers/atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&["", "Lantern", "", "Tide"], None),
    )
    .unwrap();
    let (status, stdout, stderr) = library.run(&["find", "atlas2026", "harbour"]);
    assert_eq!(status, 0, "{stderr}");
    let notice = "Couldn’t search 2 PDF pages (1, 3)";
    assert_eq!(stdout.trim(), format!("No matches. {notice}"));
    let (status, stdout, stderr) = library.run(&["find", "atlas2026", "lantern"]);
    assert_eq!(status, 0, "{stderr}");
    assert!(stdout.contains("Lantern") && stdout.contains(notice), "{stdout}");
    let found = library.json(&["find", "atlas2026", "lantern"]);
    assert_eq!(found["data"]["passages"][0]["pdf_page"], 2);
    assert_eq!(found["data"]["notice"], notice);
    // Warnings stay off the key list, including when no passage was found.
    for (query, key) in [("lantern", "atlas2026"), ("harbour", "")] {
        let (code, keys, notes) = library.run(&["find", "atlas2026", query, "--keys"]);
        assert_eq!(code, 0, "{notes}");
        assert_eq!(keys.trim(), key);
        assert_eq!(notes.matches(notice).count(), 1, "{notes}");
        assert!(!notes.contains("No passage holds those words"), "{notes}");
    }
}

#[test]
fn find_names_a_run_of_six_unread_pages_even_with_a_hit() {
    let library = Library::new();
    std::fs::write(
        library.root.join("papers/atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&["Lantern", "", "", "", "", "", "", "Tide"], None),
    )
    .unwrap();
    for query in ["lantern", "harbour"] {
        let found = library.json(&["find", "atlas2026", query]);
        let notice = found["data"]["notice"].as_str().unwrap();
        assert!(notice.ends_with("Couldn’t search 6 PDF pages (2–7)"), "{notice}");
        assert_eq!(
            found["data"]["passages"].as_array().unwrap().is_empty(),
            query == "harbour"
        );
    }
}

#[test]
fn image_only_pdfs_say_they_have_no_text_to_search() {
    let library = Library::new();
    #[cfg(target_os = "linux")]
    let library = library.without_page_helper();
    std::fs::write(
        library.root.join("papers/atlas.pdf"),
        ibis_sources::pdf::invented::invented_scan(),
    )
    .unwrap();
    let outline = library.json(&["attachments", "atlas2026"]);
    let scan = &outline["data"]["attachments"][0];
    if cfg!(windows) {
        // Cargo builds the Windows page helper beside the test executable, so a
        // scan waits for on-device recognition instead.
        assert_eq!(scan["text"], "indexing", "{scan}");
        return;
    }
    assert_eq!(scan["text"], "no-text");
    let id = scan["id"].as_str().unwrap();
    let notice = "This PDF has no text to search; it may be a scan that needs OCR.";
    let (status, stdout, _) = library.run(&["attachments", "atlas2026"]);
    assert_eq!(status, 0);
    assert!(stdout.contains(notice), "{stdout}");
    for args in [
        vec!["read", id],
        vec!["find", id, "lantern"],
        vec!["quote", id, "lantern"],
    ] {
        let (status, stdout, stderr) = library.run(&args);
        assert_ne!(status, 0);
        assert!(stdout.is_empty());
        assert!(stderr.contains(notice), "{stderr}");
    }
}

#[test]
fn share_previews_then_writes_a_pack_and_never_replaces_it() {
    let library = Library::new();
    // The missing file and the text saved as a PDF are named, not dropped in silence.
    let (status, preview, stderr) = library.run(&["pack", "atlas2026", "--pdfs"]);
    assert_eq!(status, 1, "{preview}{stderr}");
    assert!(stderr.contains("left out") && stderr.contains("atlas2026"), "{stderr}");
    assert!(preview.contains("Reading list.md\t"), "{preview}");
    assert!(preview.contains("Reading list.txt\t"), "{preview}");
    assert!(
        preview.contains("Attachments/Lee 2026 - An Invented Atlas.pdf\t"),
        "{preview}"
    );
    assert!(
        preview.contains("8 files") && preview.contains("Add --to PATH"),
        "{preview}"
    );
    let pack = library.root.join("pack.zip");
    let (status, written, stderr) =
        library.run(&["pack", "atlas2026", "--pdfs", "--to", pack.to_str().unwrap(), "--json"]);
    assert_eq!(status, 1, "{stderr}");
    let written: Value = serde_json::from_str(&written).unwrap();
    assert_eq!(written["data"]["written"], true, "{written}");
    assert_eq!(written["data"]["files_left_out"], serde_json::json!([0]), "{written}");
    let files = written["data"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 8, "{written}");
    assert!(files.iter().any(|file| file["path"] == "Reading list.md"), "{written}");
    assert!(files.iter().any(|file| file["path"] == "Reading list.txt"), "{written}");
    assert!(files.iter().any(|file| file["path"] == "References.ris"), "{written}");
    assert!(files.iter().any(|file| file["path"] == "References.json"), "{written}");
    assert!(files.iter().any(|file| file["path"] == "References.csv"), "{written}");
    assert!(
        !written.to_string().contains(library.root.to_str().unwrap()),
        "{written}"
    );
    let size = std::fs::metadata(&pack).unwrap().len();
    let (status, stdout, stderr) = library.run(&["pack", "atlas2026", "--to", pack.to_str().unwrap()]);
    assert_eq!(status, 3, "{stdout}{stderr}");
    assert!(stderr.contains("already there"), "{stderr}");
    assert_eq!(std::fs::metadata(&pack).unwrap().len(), size);
}

#[test]
fn share_names_references_omitted_only_from_ris() {
    let library = Library::new();
    let bib = library.root.join("refs.bib");
    let mut entries = std::fs::read_to_string(&bib).unwrap();
    entries.push_str(concat!(
        "\n@misc{tides2026, author={Cove, Ari}, title={Tides measured in the field}, year={2026}}\n",
        "@book{guide2026, editor={{Hall, Cove Institute}}, title={An invented field guide}, year={2026}}\n",
    ));
    std::fs::write(&bib, entries).unwrap();

    let mut args = vec!["pack", "atlas2026", "tides2026", "guide2026"];
    let (status, stdout, stderr) = library.run(&args);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert!(stdout.contains("References.ris\t"), "{stdout}");
    assert!(
        stderr.contains("RIS") && !stderr.contains("tides2026") && stderr.contains("guide2026"),
        "{stderr}"
    );

    args.push("--json");
    let (status, stdout, stderr) = library.run(&args);
    assert_eq!(status, 1, "{stdout}{stderr}");
    let answer: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(answer["data"]["not_in_ris"], serde_json::json!([2]));
    assert!(answer["data"].get("not_in_bibtex").is_none(), "{answer}");
}

#[test]
fn page_images_need_the_platform_helper_and_a_current_attachment() {
    let library = Library::new();
    let outline = library.json(&["attachments", "atlas2026"]);
    let id = outline["data"]["attachments"][0]["id"].as_str().unwrap();
    let helper_available = cfg!(windows)
        || (cfg!(target_os = "linux")
            && ["pdftoppm", "tesseract"]
                .iter()
                .all(|tool| ibis_os::tools::find(tool).is_some()));
    if helper_available {
        // Cargo builds the Windows and Linux page helper beside the executable.
        let (status, stdout, stderr) = library.run(&["page-image", id, "1", "--json"]);
        assert_eq!(status, 0, "{stdout}{stderr}");
        let answer: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(answer["data"]["width"], 800);
        assert!(
            answer["data"]["png_base64"]
                .as_str()
                .unwrap()
                .starts_with("iVBORw0KGgo"),
            "{answer}"
        );
    }
    // Another text check than the outline gave is not this attachment.
    let stale = format!("{}{}", &id[..id.len() - 1], if id.ends_with('0') { '1' } else { '0' });
    let (status, stdout, _) = library.run(&["page-image", &stale, "1", "--json"]);
    assert_ne!(status, 0);
    assert!(stdout.contains("not-found"), "{stdout}");

    // The Mac helper is built separately. On Linux, exercise the missing
    // helper with a separate installation even when both system tools exist.
    #[cfg(target_os = "linux")]
    let library = library.without_page_helper();
    if !cfg!(windows) {
        let (status, stdout, stderr) = library.run(&["page-image", id, "1", "--json"]);
        assert_ne!(status, 0);
        assert!(stdout.contains("page-images-unavailable"), "{stdout}{stderr}");
        let (status, _, stderr) = library.run(&["page-image", id, "1"]);
        assert_ne!(status, 0);
        assert!(stderr.contains("draw PDF pages here"), "{stderr}");
    }
}

/// Windows documents its text recognition for packaged apps only, but it reads
/// for the setup file's copy too, so scans must not depend on the package.
#[cfg(windows)]
#[test]
fn a_page_is_read_without_a_windows_package() {
    use std::io::Write;
    let mut helper = std::process::Command::new(env!("CARGO_BIN_EXE_IbisOCR"))
        .arg("1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let pdf = ibis_sources::pdf::invented::invented_pdf(&["An invented brass lantern"], None);
    helper.stdin.take().unwrap().write_all(&pdf).unwrap();
    let output = helper.wait_with_output().unwrap();
    assert!(output.status.success());
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    let text = answer["read"]["text"][0].as_str().unwrap_or_default();
    assert!(text.contains("brass lantern"), "{answer}");
}

#[test]
fn pack_names_the_key_and_withheld_field() {
    let library = Library::new();
    std::fs::write(
        library.root.join("refs.bib"),
        "@book{reef,author={Fen, Ada},title={/Users/ada/secret.pdf},year={2001}}",
    )
    .unwrap();
    let (status, stdout, stderr) = library.run(&["pack", "reef"]);
    assert_eq!(status, 1, "{stdout}{stderr}");
    assert!(
        stdout.contains("References.bib")
            && stderr.contains("reef")
            && stderr.contains("title")
            && !stderr.contains("secret"),
        "{stdout}{stderr}"
    );
}

#[test]
fn page_words_in_a_real_pdf() {
    let library = Library::new();
    let pages = include_str!("../../../fixtures/page-words.txt")
        .trim()
        .split("\n\n")
        .collect::<Vec<_>>();
    std::fs::write(
        library.root.join("papers/atlas.pdf"),
        ibis_sources::pdf::invented::invented_pdf(&pages, None),
    )
    .unwrap();
    for (query, expected) in [
        (
            "author's claim about \"quiet lanterns\"",
            "author’s claim about “quiet lanterns”",
        ),
        ("well-known problem", "well-known problem"),
        ("wellknown problem", "wellknown problem"),
        ("representative", "representative"),
    ] {
        let result = library.json(&["find", "atlas2026", query]);
        assert_eq!(result["data"]["passages"][0]["quote"], expected);
        let shown = result["data"]["passages"][0]["text"].as_str().unwrap();
        assert!(
            shown.contains(if query == "representative" {
                "representative"
            } else {
                "well-known"
            }),
            "{shown}"
        );
        let result = library.json(&["quote", "atlas2026", query]);
        assert_eq!(result["data"]["quote"], expected);
    }
}
