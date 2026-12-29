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
