//! What a person reads in a terminal: each message must be true, and each next
//! step must work when followed. Runs the program with an empty home folder.
#![cfg(test)]
use ibis_engine::test_support::TestHome;
use std::path::Path;

const BIB: &str = r"@article{vale2024lanterns,
  title = {Lanterns on the Tidal Marsh},
  author = {Vale, Mira and van der Berg, Anna},
  journal = {Journal of Invented Studies},
  volume = {12}, pages = {45--67}, year = {2024}, doi = {10.1000/invented.1},
  note = {Invented private note}
}
@book{many2020, title={Many Hands}, author={Ash, Ada and Birch, Bo and Cedar, Cy and Dale, Di and Elm, Ed}, year=2020}
@article{same, title={First}, year=2000}
@article{same, title={Second}, year=2001}
";

struct Lab(TestHome);

impl Lab {
    fn new() -> Self {
        Self(TestHome::new().unwrap())
    }
    fn file(&self, name: &str, contents: &str) -> String {
        let path = self.0.path().join(name);
        std::fs::write(&path, contents).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self
            .0
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        crate::decode(output)
    }
}

#[test]
fn ibis_alone_shows_what_it_can_do() {
    let lab = Lab::new();
    let (code, stdout, stderr) = lab.run(&[]);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.contains("Commands:") && stderr.contains("search"), "{stderr}");
    assert!(!stderr.contains("requires a subcommand"), "{stderr}");
    let (code, _, stderr) = lab.run(&["settings"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("export"), "{stderr}");
}

#[test]
fn a_file_with_no_entries_is_not_called_a_failed_search() {
    let lab = Lab::new();
    // A `.txt` must be RIS (#1531); a `.bib` with no entries is only empty.
    let file = lab.file("notes.bib", "Shopping list\nno references here\n");
    let (code, stdout, _) = lab.run(&["search", "shopping", "--file", &file]);
    assert_eq!(code, 0);
    assert!(stdout.contains("holds any references"), "{stdout}");
    assert!(stdout.contains("open another library with --file"), "{stdout}");
}

#[test]
fn an_unknown_file_is_refused_with_supported_formats_and_a_next_step() {
    let lab = Lab::new();
    let file = lab.file("notes.xyz", "Invented notes without references.\n");
    let (code, stdout, stderr) = lab.run(&["search", "x", "--file", &file]);
    assert_eq!((code, stdout.as_str()), (3, ""), "{stderr}");
    for words in [
        "notes.xyz",
        "isn’t in a format Ibis reads",
        "BibTeX",
        "BibLaTeX",
        "CSL-JSON",
        "RIS",
        "CSV",
        "Choose another file",
    ] {
        assert!(stderr.contains(words), "{stderr}");
    }
    assert!(!stderr.contains("holds any references"), "{stderr}");
    let (code, stdout, _) = lab.run(&["search", "x", "--file", &file, "--json"]);
    assert_eq!(code, 3);
    let response: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(response["error"]["code"], "bad-input");
    assert_eq!(response["error"]["reason"], "unknown-format");
}

#[test]
fn show_at_prints_only_a_supported_recording_link() {
    let lab = Lab::new();
    let file = lab.file("media.csl.json", r#"[
        {"id":"film","citation-key":"coast","title":"Coastal field film","type":"motion_picture","URL":"https://youtu.be/coast?list=waves"},
        {"id":"book","citation-key":"marsh","title":"Marsh","type":"book","URL":"https://youtu.be/marsh"}
    ]"#);
    let show = |key, time| lab.run(&["show", key, "--at", time, "--file", &file]);
    let (code, text, error) = show("coast", "1:02:03");
    assert_eq!(code, 0, "{error}");
    assert_eq!(text.trim(), "https://youtu.be/coast?t=3723s");
    let (code, json, error) = lab.run(&["show", "coast", "--at", "12:34", "--file", &file, "--json"]);
    assert_eq!(code, 0, "{error}");
    let response: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        response["data"],
        serde_json::json!({"uri":"https://youtu.be/coast?t=754s"})
    );
    for (key, time) in [("marsh", "1:02"), ("coast", "1:02-1:04"), ("coast", "1:60")] {
        let (code, text, error) = show(key, time);
        assert_ne!(code, 0);
        assert!(text.is_empty() && error.contains("timestamp"), "{text} {error}");
    }
}

#[test]
fn show_links_only_the_chosen_words_or_physical_page() {
    let lab = Lab::new();
    let file = lab.file("sources.csl.json", r#"[
        {"id":"web","citation-key":"marsh","title":"Marsh","type":"webpage","URL":"https://example.org/marsh","note":"private notes"},
        {"id":"file","citation-key":"coast","title":"Coast","type":"report","URL":"https://example.org/coast.PDF#page=2","page":"300-400"},
        {"id":"unlisted","citation-key":"vimeo","title":"Unlisted","type":"webpage","URL":"https://vimeo.com/123456789/private"},
        {"id":"series","citation-key":"playlist","title":"Playlist","type":"broadcast","URL":"https://www.youtube.com/embed/videoseries?list=private"},
        {"id":"paid","citation-key":"signed","title":"Paid","type":"report","URL":"https://example.org/coast.pdf?token=private"}
    ]"#);
    let run = |args: &[&str]| lab.run(&[&["show", "--file", &file][..], args].concat());
    let (code, text, error) = run(&["marsh", "--text", "High-tide, café & sea"]);
    assert_eq!(code, 0, "{error}");
    assert_eq!(
        text.trim(),
        "https://example.org/marsh#:~:text=High%2Dtide%2C%20caf%C3%A9%20%26%20sea"
    );
    let (code, json, error) = run(&["coast", "--page", "5", "--json"]);
    assert_eq!(code, 0, "{error}");
    let response: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(
        response["data"],
        serde_json::json!({"uri":"https://example.org/coast.PDF#page=5"})
    );
    for args in [
        &["marsh", "--page", "5"][..],
        &["coast", "--text", "words"],
        &["coast", "--page", "0"],
        &["signed", "--page", "1"],
        &["vimeo", "--text", "words"],
        &["playlist", "--at", "1:02"],
        &["marsh", "--text", "a\u{202e}b"],
        &["marsh", "--text", "   "],
        &["marsh", "--text", "words", "--page", "1"],
    ] {
        let (code, text, error) = run(args);
        assert_ne!(code, 0, "{args:?}");
        assert!(text.is_empty() && !error.contains("private"), "{text} {error}");
    }
}

#[test]
fn show_prints_a_reference_for_reading_and_json_keeps_everything() {
    let lab = Lab::new();
    let file = lab.file("refs.bib", BIB);
    let (_, stdout, _) = lab.run(&["show", "vale2024lanterns", "--file", &file]);
    for line in [
        "vale2024lanterns",
        "Title: Lanterns on the Tidal Marsh",
        "Authors: Mira Vale, Anna van der Berg",
        "Year: 2024",
        "Published in: Journal of Invented Studies",
        "Pages: 45–67",
        "DOI: 10.1000/invented.1",
    ] {
        assert!(stdout.contains(line), "{line}: {stdout}");
    }
    assert!(!stdout.contains("fingerprints"), "{stdout}");
    assert!(stdout.lines().count() < 12, "{stdout}");
    let (_, stdout, _) = lab.run(&["show", "many2020", "--file", &file]);
    assert!(
        stdout.contains("Authors: Ada Ash, Bo Birch, Cy Cedar, Di Dale, Ed Elm"),
        "{stdout}"
    );
    let (_, stdout, _) = lab.run(&["search", "many", "--file", &file]);
    assert!(stdout.contains("Ada Ash, Bo Birch, Cy Cedar, et al."), "{stdout}");
    let (_, stdout, _) = lab.run(&["show", "vale2024lanterns", "--file", &file, "--json"]);
    assert!(stdout.contains("fingerprints"), "{stdout}");
}

#[test]
fn a_damaged_entry_says_why_it_was_skipped_and_which_field_to_fix() {
    let lab = Lab::new();
    let damaged = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/bibtex/damaged.bib");
    let file = damaged.to_str().unwrap();
    let (code, stdout, stderr) = lab.run(&["libraries", "--file", file]);
    assert_eq!(code, 1, "{stdout}");
    assert!(
        !stderr.contains("see: ibis libraries"),
        "it is already the list: {stderr}"
    );
    assert!(
        stdout.contains("line 21: an entry couldn’t be read, so Ibis skips it (it has no citation key)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("line 25: an entry couldn’t be read, so Ibis skips it (it never closes)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("(journal uses an abbreviation that isn’t defined"),
        "{stdout}"
    );
    // Clients get the same as fixed codes and a field name, never the entry's text.
    let (_, json, _) = lab.run(&["libraries", "--file", file, "--json"]);
    let warnings: serde_json::Value =
        serde_json::from_str::<serde_json::Value>(&json).unwrap()["data"]["libraries"][0]["warnings"].clone();
    assert!(
        warnings
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["cause"] == "abbreviation" && w["field"] == "journal" && w["line"] == 15),
        "{warnings}"
    );
    assert!(!json.contains("notdefined"), "{json}");
    // Its key still finds the reason, though no warning carries the key.
    assert!(!json.contains("unclosed"), "{json}");
    let (code, _, stderr) = lab.run(&["cite", "unclosed", "--file", file]);
    assert_eq!(code, 4, "{stderr}");
    assert!(
        stderr.contains("the entry 'unclosed' on line 25 couldn’t be read, so Ibis skips it (it never closes); fix it in your library."),
        "{stderr}"
    );
    let (_, json, _) = lab.run(&["cite", "unclosed", "--file", file, "--json"]);
    let error = &serde_json::from_str::<serde_json::Value>(&json).unwrap()["error"];
    assert_eq!(
        (&error["code"], &error["reason"]),
        (&"not-found".into(), &"damaged-entry".into())
    );
}

/// A script that cites from a real, messy library must not take every citation
/// for a failure, and a person must not read the same note under each one.
#[test]
fn a_broken_entry_elsewhere_leaves_a_good_answer_good() {
    let lab = Lab::new();
    let messy = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared-sources/messy.bib");
    let file = messy.to_str().unwrap();
    for good in [
        ["search", "springs"],
        ["show", "messy-pasted"],
        ["cite", "messy-pasted"],
    ] {
        let (code, stdout, stderr) = lab.run(&[good[0], good[1], "--file", file]);
        assert_eq!((code, stderr.as_str()), (0, ""), "{good:?} {stdout}");
    }
    let (code, _, stderr) = lab.run(&["search", "zeppelin", "--file", file]);
    assert_eq!(code, 0);
    assert!(stderr.contains("see: ibis libraries"), "{stderr}");
    let (code, _, stderr) = lab.run(&["cite", "messy-fieldtwice", "--file", file]);
    assert_eq!(code, 1, "its own entry is the broken one");
    assert!(stderr.contains("messy-fieldtwice"), "{stderr}");
    let (code, stdout, _) = lab.run(&["bib", "check", file]);
    assert_eq!(code, 1);
    for said in [
        "\tmessy-samekey\thas a key that another entry also has",
        "\tmessy-onedoi\thas the same DOI as messy-onedoi-again",
        "\tmessy-titleonly\thas no year or date",
    ] {
        assert!(stdout.contains(said), "{stdout}");
    }
    assert!(
        !stdout.contains("unlike most"),
        "no pattern holds for most keys: {stdout}"
    );
}

#[test]
fn add_explains_why_the_bibliography_cannot_be_opened() {
    let lab = Lab::new();
    let folder = lab.0.path().join("papers");
    let path = folder.join("refs.bib");
    let check = |reason: &str| {
        let (code, _, stderr) = lab.run(&[
            "add",
            "@book{x, title={Brass Atlas}, author={Fen, Rui}, year={2022}}",
            "--bib",
            path.to_str().unwrap(),
        ]);
        assert_ne!(code, 0);
        assert!(stderr.contains(reason), "{stderr}");
    };
    check("there is no file at that path; check the spelling or give the full path");
    std::fs::create_dir_all(&path).unwrap();
    check("it is a folder; give the library file inside it");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::remove_dir(&path).unwrap();
        std::fs::write(&path, BIB).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&path).is_err() {
            check("check its permissions");
        }
    }
}

#[test]
fn add_starts_a_library_that_is_not_there_yet() {
    let lab = Lab::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("new.bib");
    let bib = path.to_str().unwrap();
    let atlas = "@book{x, title={Brass Atlas}, author={Fen, Rui}, year={2022}}";
    let (code, stdout, stderr) = lab.run(&["add", atlas, "--bib", bib]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Ibis will create"), "{stdout}");
    assert!(!path.exists(), "a preview writes nothing");
    let (code, stdout, stderr) = lab.run(&["add", atlas, "--bib", bib, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(std::fs::read_to_string(&path).unwrap().contains("Brass Atlas"));
    #[cfg(unix)]
    {
        // As any other program saves it, so people who share the folder can read it.
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let plain = folder.path().join("plain.txt");
        std::fs::write(&plain, "").unwrap();
        assert_eq!(mode(&path), mode(&plain));
    }
    let addition = stdout.trim().rsplit_once("ibis undo ").unwrap().1;
    let (code, _, stderr) = lab.run(&["undo", addition, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!path.exists(), "the file was made for this reference alone");
    let (code, _, stderr) = lab.run(&["add", atlas, "--bib", bib, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    let kites = "@book{x, title={Paper Kites}, author={Vale, Mira}, year={2021}}";
    let (code, stdout, stderr) = lab.run(&["add", kites, "--bib", bib]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stdout.contains("will create"), "{stdout}");
    let other = folder.path().join("new.txt");
    let (code, _, _) = lab.run(&["add", atlas, "--bib", other.to_str().unwrap(), "--yes"]);
    assert_ne!(code, 0);
    assert!(!other.exists());
}

#[test]
fn a_reference_is_added_in_one_step_and_taken_back_in_another() {
    let lab = Lab::new();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("refs.bib");
    let original =
        "@book{vale2024lanterns,\n  title = {Invented Lanterns},\n  author = {Vale, Ada},\n  year = {2024},\n}\n";
    std::fs::write(&path, original).unwrap();
    let bib = path.to_str().unwrap();
    let atlas = "@book{x, title={Brass Atlas}, author={Fen, Rui}, year={2022}}";
    let (code, stdout, stderr) = lab.run(&["add", atlas, "--bib", bib]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("title = {Brass Atlas}"), "{stdout}");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        original,
        "a preview writes nothing"
    );
    let dated = "@book{x, title={Brass Atlas}, doi={10.5555/atlas}}";
    for (online, says) in [("true", true), ("false", false)] {
        let (code, _, stderr) = lab.run(&["settings", "set", "online_actions", online]);
        assert_eq!(code, 0, "{stderr}");
        let (code, stdout, stderr) = lab.run(&["add", dated, "--bib", bib]);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(stdout.contains("asks Crossref whether"), says, "{stdout}");
    }
    let (code, stdout, stderr) = lab.run(&["add", atlas, "--bib", bib, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(std::fs::read_to_string(&path).unwrap().contains("Brass Atlas"));
    let addition = stdout.trim().rsplit_once("ibis undo ").unwrap().1.to_owned();
    for options in [&["undo"][..], &["undo", "--yes"], &["undo", "--json"]] {
        let (code, stdout, stderr) = lab.run(options);
        assert_eq!(code, 2, "nobody saw which change it is");
        let said = format!("{stdout}{stderr}");
        assert!(said.contains(&format!("ibis undo {addition} --yes")), "{said}");
        assert!(said.contains("Brass Atlas"), "{said}");
    }
    let (code, _, stderr) = lab.run(&["undo", &addition]);
    assert_eq!(code, 2, "nobody was there to ask");
    assert!(stderr.contains("Brass Atlas"), "it says what it would remove: {stderr}");
    assert!(std::fs::read_to_string(&path).unwrap().contains("Brass Atlas"));
    let (code, _, stderr) = lab.run(&["undo", &addition, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    let (code, _, stderr) = lab.run(&["undo"]);
    assert_ne!(code, 0);
    assert!(
        stderr.contains("can’t be undone") || stderr.contains("undo"),
        "{stderr}"
    );
    let (code, _, stderr) = lab.run(&["add", "--bib", bib]);
    assert_eq!(code, 2);
    assert!(stderr.contains("such as a DOI"), "{stderr}");
}

#[test]
fn feedback_says_what_opening_the_page_already_sends() {
    let (code, stdout, stderr) = Lab::new().run(&["feedback"]);
    assert_eq!(code, 0, "{stderr}");
    let words = stdout.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(words.contains("Opening it already gives GitHub"), "{stdout}");
}

#[test]
fn damaged_library_diagnostics_do_not_echo_unknown_field_names() {
    let lab = Lab::new();
    let file = lab.file(
        "refs.json",
        r#"[{"id":"one","type":"book","title":"Invented reference","invented-private-field":true}]"#,
    );
    let (_, human, _) = lab.run(&["libraries", "--file", &file]);
    assert!(!human.contains("invented-private-field"), "{human}");
    let (_, json, _) = lab.run(&["libraries", "--file", &file, "--json"]);
    let response: serde_json::Value = serde_json::from_str(&json).unwrap();
    let warnings = response["data"]["libraries"][0]["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|warning| warning["cause"] == "unknown-field"));
    assert!(!json.contains("invented-private-field"), "{json}");
}

#[test]
fn a_key_past_the_part_ibis_could_read_says_the_library_was_cut_short() {
    let lab = Lab::new();
    let entries: String = (0..=200_000)
        .map(|i| format!("@misc{{k{i}, title={{T {i}}}}}\n"))
        .collect();
    let file = lab.file("large.bib", &entries);
    let (code, _, stderr) = lab.run(&["cite", "k200000", "--style", "apa", "--file", &file]);
    assert_eq!(code, 4, "{stderr}");
    assert!(stderr.contains("too large to read in full"), "{stderr}");
    assert!(stderr.contains("Split the library"), "{stderr}");
}

#[test]
fn adding_a_saved_choice_uses_only_the_exact_record_without_repeating_the_search() {
    let lab = Lab::new();
    let original = "@book{other, title={The Lost Canal}}\n";
    let bib = lab.file("shelf.bib", original);
    let first = serde_json::json!({"record":{"id":"bnf:1","type":"book","title":"Red Lanterns"}});
    let second = serde_json::json!({"record":{
        "id":"dnb:1", "type":"book", "title":"Green Lanterns", "author":[{"family":"Vale"}],
        "issued":{"date-parts":[[2024]]}, "source":"Invented Catalogue", "accessed":{"date-parts":[[2026,12,24]]}
    }});
    let run = |id: &str, choices: serde_json::Value, options: &[&str]| {
        let data = serde_json::json!({"data":{"choices":choices}});
        let path = lab.file("results.json", &data.to_string());
        let mut cmd = lab.0.command(env!("CARGO_BIN_EXE_ibis"));
        cmd.args(["add", "--choice", id, "--bib", &bib, "--json"]).args(options);
        cmd.stdin(std::fs::File::open(path).unwrap()).output().unwrap()
    };
    let choices = serde_json::json!([first, second]);
    let preview = run("dnb:1", choices.clone(), &[]);
    assert!(preview.status.success(), "{:?}", preview.stderr);
    let result: serde_json::Value = serde_json::from_slice(&preview.stdout).unwrap();
    let preview = &result["data"]["preview"];
    let contents = preview["contents"].as_str().unwrap();
    assert!(
        contents.contains("Green Lanterns") && !contents.contains("Red Lanterns"),
        "{contents}"
    );
    let token = preview["changes"]["confirm"].as_str().unwrap();
    assert!(!run("1", choices.clone(), &["--yes"]).status.success());
    assert!(
        !run("dnb:1", serde_json::json!([second, second]), &["--yes"])
            .status
            .success()
    );
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), original);
    let saved = run("dnb:1", choices, &["--confirm", token]);
    assert!(saved.status.success(), "{:?}", saved.stderr);
    let result: serde_json::Value = serde_json::from_slice(&saved.stdout).unwrap();
    let key = result["data"]["key"].as_str().unwrap();
    let (code, shown, errors) = lab.run(&["show", key, "--file", &bib, "--json"]);
    assert_eq!(code, 0, "{errors}");
    assert!(
        shown.contains("Green Lanterns") && shown.contains("Invented Catalogue"),
        "{shown}"
    );
    assert!(!shown.contains("Red Lanterns"));
}

#[test]
fn show_question_only_prints_the_shareable_work() {
    let lab = Lab::new();
    let file = lab.file("work.csl.json",r#"[{"id":"private-id","citation-key":"marsh","title":"Marsh","type":"book","note":"private note","URL":"https://example.org/private-link"}]"#);
    let (code, text, error) = lab.run(&["show", "marsh", "--question", "--file", &file, "--json"]);
    assert_eq!(code, 0, "{error}");
    let result: serde_json::Value = serde_json::from_str(&text).unwrap();
    let data = &result["data"];
    assert!(data["question"].as_str().unwrap().contains("Marsh"));
    assert!(!data.to_string().contains("private"));
}

/// Another program can save the file between the look and the save. `--yes`
/// then looks again: it never leaves without the reference and without a word.
#[test]
fn adding_from_several_terminals_at_once_loses_none() {
    let lab = Lab::new();
    let bib = lab.file("shared.bib", "@book{kept2001, title={Kept}, year={2001}}\n");
    std::thread::scope(|scope| {
        for number in 0..6 {
            let (lab, bib) = (&lab, &bib);
            scope.spawn(move || {
                let work = format!("@book{{x, title={{Lantern {number}}}, author={{Fen, Rui}}, year={{199{number}}}}}");
                let (code, stdout, stderr) = lab.run(&["add", &work, "--bib", bib, "--yes"]);
                assert_eq!(code, 0, "{stderr}");
                assert!(!stdout.contains("--confirm"), "{stdout}");
            });
        }
    });
    let now = std::fs::read_to_string(&bib).unwrap();
    assert!(now.contains("kept2001"));
    for number in 0..6 {
        assert!(now.contains(&format!("Lantern {number}")), "{now}");
    }
}

#[test]
fn a_message_names_what_works() {
    let lab = Lab::new();
    let file = lab.file("refs.bib", BIB);
    let (_, _, stderr) = lab.run(&["cite", "vale2024lanterns", "--page", "12", "--file", &file]);
    assert!(stderr.contains("--locator"), "{stderr}");
    let (_, _, stderr) = lab.run(&["cite", "vale2024lanterns", "--format", "latex", "--file", &file]);
    assert!(stderr.contains("natbib") && !stderr.contains("nature"), "{stderr}");
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("thesis.bib"), BIB).unwrap();
    let output = lab
        .0
        .command(env!("CARGO_BIN_EXE_ibis"))
        .arg("doctor")
        .current_dir(folder.path())
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let (_, stdout, stderr) = crate::decode(output);
    assert!(stdout.contains("ibis doctor --file thesis.bib"), "{stdout}{stderr}");
}

/// An editor saves its old copy over an addition. Nothing of it "stays".
#[test]
fn undo_says_when_an_older_copy_already_took_the_addition_away() {
    let lab = Lab::new();
    let old = "@book{kept2001, title={Kept}, year={2001}}\n";
    let bib = lab.file("shared.bib", old);
    let atlas = "@book{x, title={Brass Atlas}, author={Fen, Rui}, year={2022}}";
    let (code, stdout, stderr) = lab.run(&["add", atlas, "--bib", &bib, "--yes"]);
    assert_eq!(code, 0, "{stderr}");
    let addition = stdout.trim().rsplit_once("ibis undo ").unwrap().1.to_owned();
    std::fs::write(&bib, old).unwrap();
    let (_, stdout, stderr) = lab.run(&["undo", &addition, "--yes"]);
    assert!(
        format!("{stdout}{stderr}").contains("nothing to undo"),
        "{stdout}{stderr}"
    );
    assert_eq!(std::fs::read_to_string(&bib).unwrap(), old);
}
