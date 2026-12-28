//! `ibis project` checks exact keys against one read-only `.bib`, and
//! `ibis entry` gives a missing entry with its key (#1377).
use ibis_engine::Engine;
use ibis_engine::test_support::TestHome;
use serde_json::Value;
use std::{
    io::Cursor,
    path::{Path, PathBuf},
};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const PROJECT: &str = "@book{taylor2026,title={Synthetic signals},year={2026}}\n\
@book{twice2024,title={Repeated}}\n@book{twice2024,title={Repeated again}}\n\
@book{lee2020,title={Quite another work},year={2020}}\n";
const LIBRARY: &str = "@string{press = {Imaginary Press}}\n\
@book{taylor2026,title={Synthetic signals},year={2026}}\n\
@book{okafor2018,title={Invented seas},year={2018},publisher=press}\n\
@book{lee2020,title={Clockwork clouds},year={2020}}\n";

fn run(args: &[&str]) -> Result<(u8, String, String)> {
    let (mut output, mut errors) = (vec![], vec![]);
    let mut all = vec!["ibis"];
    all.extend_from_slice(args);
    let code = ibis::run_with(
        Engine::new().map_err(|_| "engine")?,
        all.into_iter().map(Into::into).collect(),
        Cursor::new(vec![]),
        &mut output,
        &mut errors,
        ibis::OutputMode::Plain,
    );
    Ok((code, String::from_utf8(output)?, String::from_utf8(errors)?))
}

struct Files {
    dir: PathBuf,
}
impl Files {
    fn new(test: &str) -> Result<Self> {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("project-{test}"));
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("thesis.bib"), PROJECT)?;
        std::fs::write(dir.join("refs.bib"), LIBRARY)?;
        Ok(Self { dir })
    }
    fn path(&self, name: &str) -> String {
        self.dir.join(name).to_string_lossy().into_owned()
    }
}

#[test]
fn every_state_reads_as_the_app_words_it_and_names_only_the_file() -> Result {
    let files = Files::new("states")?;
    let thesis = files.path("thesis.bib");
    let (code, text, _) = run(&[
        "project",
        &thesis,
        "taylor2026",
        "okafor2018",
        "twice2024",
        "lee2020",
        "--file",
        &files.path("refs.bib"),
    ])?;
    assert_eq!(code, 1, "anything but In is a finding");
    assert_eq!(
        text,
        "taylor2026\tIn thesis.bib (line 1)\n\
         okafor2018\tMissing from thesis.bib\n\
         twice2024\tKey appears more than once (lines 2, 3)\n\
         lee2020\tKey may name another reference (line 4): this entry and the library differ\n"
    );
    assert!(!text.contains(files.dir.to_string_lossy().as_ref()));

    let (code, text, _) = run(&["project", &thesis, "taylor2026"])?;
    assert_eq!((code, text.as_str()), (0, "taylor2026\tIn thesis.bib (line 1)\n"));
    Ok(())
}

#[test]
fn the_project_never_becomes_a_search_library_or_changes() -> Result {
    let files = Files::new("separate")?;
    let thesis = files.path("thesis.bib");
    let refs = files.path("refs.bib");
    // lee2020 is in both files; a second owner would refuse the citation.
    let (code, text, _) = run(&["project", &thesis, "lee2020", "--file", &refs, "--json"])?;
    assert_eq!(code, 1);
    let value: Value = serde_json::from_str(&text)?;
    assert_eq!(value["data"]["name"], "thesis.bib");
    assert_eq!(value["data"]["keys"][0]["check"]["status"], "may-name-another");
    assert_eq!(std::fs::read_to_string(&thesis)?, PROJECT);
    Ok(())
}

#[test]
fn an_entry_is_never_given_from_a_file_that_changed_after_the_read() -> Result {
    let files = Files::new("changed")?;
    let path = files.path("refs.bib");
    let engine = Engine::new().map_err(|_| "engine")?.without_file_watches();
    let cancel = ibis_engine::Cancellation::default();
    let dispatch = |method, params: Value| engine.dispatch(method, &params, &cancel);
    dispatch(
        ibis_engine::Method::Libraries,
        serde_json::json!({"action":"open-file","path":path}),
    )
    .map_err(|_| "open")?;
    std::fs::write(Path::new(&path), LIBRARY.replace("Invented seas", "A different work"))?;
    let result = dispatch(
        ibis_engine::Method::Entry,
        serde_json::json!({"item":{"by":"key","value":"okafor2018"}}),
    )
    .map_err(|_| "entry")?;
    assert_eq!(result.data["outcome"], "refused");
    assert_eq!(result.data["reason"], "changed");
    Ok(())
}

#[test]
fn project_append_is_one_byte_preserving_write_with_an_exact_undo() -> Result {
    let home = TestHome::new()?;
    let root = home.path().canonicalize()?;
    let bib = root.join("Project.bib");
    let library = root.join("Library.bib");
    let original = b"% Invented BibDesk bibliography\r\n@book(Old2025,\r\n\ttitle={Old Atlas},\r\n\tyear={2025}\r\n)";
    std::fs::write(&bib, original)?;
    std::fs::write(
        &library,
        "@article{Vale2026,\n  author={Vale, Ada}, title={Clockwork lanterns}, journal={Imaginary Press}, year={2026}, doi={10.5555/synthetic-vale}}\n@book{Fen2026,title={Invented shores},year={2026}}",
    )?;
    let run = |args: &[&str]| -> Result<(Option<i32>, Value)> {
        let output = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(&root)
            .args(args)
            .arg("--json")
            .output()?;
        Ok((output.status.code(), serde_json::from_slice(&output.stdout)?))
    };
    let (code, result) = run(&[
        "project",
        "Project.bib",
        "Vale2026",
        "Fen2026",
        "--append",
        "--file",
        "Library.bib",
    ])?;
    assert_eq!(code, Some(0), "{result}");
    let undo = result["data"]["mutation"]["undo"].as_str().ok_or("missing undo")?;
    assert_eq!(
        result["data"]["mutation"]["keys"],
        serde_json::json!(["Vale2026", "Fen2026"])
    );
    let appended = std::fs::read(&bib)?;
    assert!(appended.starts_with(original));
    let tail = std::str::from_utf8(&appended[original.len()..])?;
    assert!(
        tail.contains("@article(Vale2026,") && tail.contains("\r\n\tjournal={Imaginary Press}"),
        "{tail:?}"
    );
    assert!(
        tail.contains("\r\n\tyear={2026}") && !tail.contains("journaltitle"),
        "{tail:?}"
    );
    assert_eq!(
        run(&[
            "project",
            "Project.bib",
            "Vale2026",
            "--append",
            "--file",
            "Library.bib"
        ])?
        .1["data"]["mutation"]["outcome"],
        "unchanged"
    );
    let mut edited = appended.clone();
    edited.extend(b"% An intervening edit\r\n");
    std::fs::write(&bib, &edited)?;
    assert_eq!(run(&["project", "Project.bib", "--undo", undo])?.0, Some(1));
    assert_eq!(std::fs::read(&bib)?, edited);
    std::fs::write(&bib, appended)?;
    assert_eq!(
        run(&["project", "Project.bib", "--undo", undo])?.1["data"]["mutation"]["outcome"],
        "undone"
    );
    assert_eq!(std::fs::read(&bib)?, original);
    assert_eq!(run(&["project", "Project.bib", "--undo", undo])?.0, Some(1));

    assert_eq!(
        run(&[
            "projects",
            "create",
            "Atlas",
            "--format",
            "pandoc",
            "--bibliography",
            "Project.bib"
        ])?
        .1["data"]["writing"]["append_to_bibliography"],
        true
    );
    let (code, cite) = run(&["cite", "Vale2026", "--project", "Atlas", "--file", "Library.bib"])?;
    assert_eq!(code, Some(0), "{cite}");
    assert_eq!(cite["data"]["bibliography"]["mutation"]["outcome"], "appended");
    assert_eq!(
        run(&["projects", "update", "Atlas", "--append-bibliography", "false"])?.0,
        Some(0)
    );
    let before = std::fs::read(&bib)?;
    let (_, cite) = run(&["cite", "Fen2026", "--project", "Atlas", "--file", "Library.bib"])?;
    assert_eq!(cite["data"]["bibliography"]["keys"][0]["check"]["status"], "missing");
    assert_eq!(std::fs::read(bib)?, before);
    Ok(())
}

#[test]
fn a_reference_set_cannot_adopt_a_version_just_because_the_key_exists() -> Result {
    let home = TestHome::new()?;
    let root = home.path();
    std::fs::write(
        root.join("tides.bib"),
        "@dataset{tides, title={Synthetic tides}, author={Vale, Ada}, year={2026}, version={2}}",
    )?;
    for confirm in [false, true] {
        let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
        command.current_dir(root).args([
            "reference-set",
            "new.json",
            "--file",
            "tides.bib",
            "--cited",
            "tides",
            "--json",
        ]);
        if confirm {
            command.arg("--confirm").arg("a".repeat(64));
        }
        let output = command.output()?;
        let result: Value = serde_json::from_slice(&output.stdout)?;
        assert_eq!(result["data"]["outcome"], "unavailable", "{result}");
        assert!(!output.status.success());
        assert!(!root.join("new.json").exists());
    }
    Ok(())
}

#[test]
fn reference_set_mints_pins_and_forgets_without_reusing_a_changed_key() -> Result {
    let home = TestHome::new()?;
    let root = home.path().canonicalize()?;
    let source = root.join("Library.json");
    let record = |title| {
        serde_json::json!([{
            "id":"synthetic-source-id", "type":"book", "title":title,
            "author":[{"family":"Vale", "given":"Ada"}], "issued":{"date-parts":[[2026]]},
            "note":"Omit this invented note"
        }])
    };
    let original = serde_json::to_vec(&record("Lantern atlas"))?;
    std::fs::write(&source, &original)?;
    let run = |args: &[&str]| -> Result<(Option<i32>, Value)> {
        let output = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(&root)
            .args(args)
            .arg("--json")
            .output()?;
        Ok((output.status.code(), serde_json::from_slice(&output.stdout)?))
    };
    let (_, found) = run(&["search", "lantern", "--file", "Library.json"])?;
    let id = found["data"]["hits"][0]["item"]["object"]["data"]["id"].to_string();
    let (code, minted) = run(&[
        "reference-set",
        "references.json",
        "--id",
        &id,
        "--file",
        "Library.json",
    ])?;
    assert_eq!(code, Some(0), "{minted}");
    let key = minted["data"]["keys"][0].as_str().ok_or("missing key")?;
    assert_eq!(key, "vale2026lantern");
    let bytes = std::fs::read_to_string(root.join("references.json"))?;
    assert!(
        bytes.starts_with("[\n  {\n    \"id\": \"vale2026lantern\",\n    \"citation-key\": \"vale2026lantern\","),
        "{bytes}"
    );
    assert!(!bytes.contains("synthetic-source-id") && !bytes.contains("Omit this"));
    assert_eq!(std::fs::read(&source)?, original);
    std::fs::write(
        root.join("draft.md"),
        format!("\"Lanterns guide invented ships\" [@{key}, p. 12].\n"),
    )?;
    for file in [
        "set.txt",
        "many words.txt",
        "海.txt",
        "<i>lamp</i>.txt",
        r#"<span class="nocase">X</span>.txt"#,
    ] {
        if cfg!(windows) && file.contains('<') {
            continue;
        }
        std::fs::create_dir_all(root.join(file).parent().unwrap())?;
        std::fs::write(root.join(file), &bytes)?;
        let (code, result) = run(&["check", "draft.md", "--set", file, "--file", "references.json"])?;
        assert_eq!(code, Some(0), "{result}");
    }
    let check = || {
        run(&[
            "check",
            "draft.md",
            "--set",
            "references.json",
            "--file",
            "Library.json",
        ])
    };
    assert_eq!(check()?.0, Some(0));
    let (code, quotes) = run(&[
        "check",
        "draft.md",
        "--set",
        "references.json",
        "--quotes",
        "--file",
        "Library.json",
    ])?;
    assert_eq!(code, Some(1), "{quotes}");
    assert_eq!(quotes["data"]["findings"][0]["problem"], "quote-unchecked", "{quotes}");
    std::fs::write(&source, serde_json::to_vec(&record("Lantern atlas revised"))?)?;
    let (code, changed) = check()?;
    assert_eq!(code, Some(1), "{changed}");
    assert_eq!(changed["data"]["findings"][0]["problem"], "project-key-changed");
    assert_eq!(
        changed["data"]["set_offers"][0],
        serde_json::json!({"action":"forget", "key":key})
    );
    assert!(changed["data"]["findings"][0]["revision"].is_null(), "{changed}");
    // A new DOI and date change the pinned identity; the finding still names both revisions.
    let mut next = record("Lantern atlas");
    next[0]["version"] = "2".into();
    next[0]["DOI"] = "10.5555/lantern.v2".into();
    next[0]["issued"] = serde_json::json!({"date-parts":[[2027, 2, 3]]});
    std::fs::write(&source, serde_json::to_vec(&next)?)?;
    let (_, changed) = check()?;
    assert_eq!(changed["data"]["findings"][0]["problem"], "project-key-changed");
    assert_eq!(
        changed["data"]["findings"][0]["revision"],
        serde_json::json!({
            "saved": {"issued": "2026"},
            "current": {"version": "2", "issued": "2027-02-03", "doi": "10.5555/lantern.v2"}
        }),
        "{changed}"
    );
    assert_eq!(std::fs::read_to_string(root.join("references.json"))?, bytes);
    // Another record now owns the pinned key. Do not attribute a revision to it.
    next.as_array_mut().unwrap().push(serde_json::json!({
        "id":"other-id", "type":"book", "title":"Another work", "citation-key":key
    }));
    std::fs::write(&source, serde_json::to_vec(&next)?)?;
    let (_, collision) = check()?;
    assert_eq!(
        collision["data"]["findings"][0]["problem"], "project-key-changed",
        "{collision}"
    );
    assert!(collision["data"]["findings"][0]["revision"].is_null(), "{collision}");
    std::fs::write(&source, serde_json::to_vec(&record("Lantern atlas revised"))?)?;
    assert_eq!(run(&["reference-set", "references.json", "--forget", key])?.0, Some(0));
    let (code, minted) = run(&[
        "reference-set",
        "references.json",
        "--id",
        &id,
        "--file",
        "Library.json",
    ])?;
    assert_eq!(code, Some(0), "{minted}");
    assert_eq!(minted["data"]["keys"][0], "vale2026lanterna");
    Ok(())
}
