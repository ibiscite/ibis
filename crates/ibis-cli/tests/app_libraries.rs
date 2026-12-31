//! With no library named, commands read the libraries chosen in the Ibis app,
//! read-only, and stop with the reason when those settings cannot be used.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIB: &str = "@book{lee2024,\n  title = {An Invented Field Guide},\n  author = {Lee, Ada},\n  year = {2024}\n}\n";
/// The folder every native picker writes its chosen library to.
const PROFILE: &str = ibis_engine::settings::PROFILE;

/// A home of its own for each scenario, so no real settings are ever read.
struct Home {
    home: TestHome,
}

impl Home {
    fn new() -> Self {
        Self {
            home: TestHome::new().unwrap(),
        }
    }

    fn settings(&self, app: &str, text: &str) -> PathBuf {
        let path = self.home.config_dir().join(app).join("settings.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    }

    fn library(&self, name: &str) -> PathBuf {
        let path = self.home.path().join(name);
        std::fs::write(&path, BIB).unwrap();
        path
    }

    fn choose(&self, app: &str, library: &Path) -> PathBuf {
        let value = serde_json::json!({"schema_version": 2, "library": {"bibtex": library}});
        self.settings(app, &value.to_string())
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.home.command(env!("CARGO_BIN_EXE_ibis"));
        command.args(args);
        command
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self.command(args).stdin(Stdio::null()).output().unwrap();
        crate::decode(output)
    }
}

fn code(stdout: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(stdout).unwrap();
    value["error"]["code"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn the_library_chosen_in_the_app_is_read_when_none_is_named() {
    let home = Home::new();
    let library = home.library("refs.bib");
    home.choose(PROFILE, &library);
    let (status, stdout, stderr) = home.run(&["cite", "lee2024", "--style", "apa"]);
    assert_eq!((status, stderr.as_str()), (0, ""), "{stdout}");
    assert!(stdout.contains("Lee"), "{stdout}");
    let (status, stdout, _) = home.run(&["libraries"]);
    assert_eq!(status, 0);
    assert!(stdout.contains("Library chosen in Ibis"), "{stdout}");
    assert!(
        !stdout.contains("refs.bib"),
        "an app-chosen path is never shown: {stdout}"
    );
    let search = |query: &str| {
        let (status, out, err) = home.run(&["search", query, "--json"]);
        assert_eq!(status, 0, "{err}{out}");
        let mut reply: Value = serde_json::from_str(&out).unwrap();
        (reply["data"]["hits"].take(), err)
    };
    let id = search("guide").0[0]["item"]["object"]["data"]["id"].clone();
    assert_eq!(id["key"], "record:lee2024");
    // The file is the only copy: an edit there is what Ibis finds next.
    std::fs::write(&library, BIB.replace("Field Guide", "Star Atlas")).unwrap();
    assert_eq!(search("guide").0, json!([]));
    assert_eq!(search("atlas").0[0]["item"]["object"]["data"]["id"], id);
    let (status, out, err) = home.run(&["cite", "lee2024", "--style", "apa", "--bibliography"]);
    assert!(status == 0 && out.contains("Star Atlas"), "{out}{err}");
    std::fs::rename(&library, library.with_extension("moved")).unwrap();
    let (status, out, err) = home.run(&["search", "atlas", "--json"]);
    assert_ne!(status, 0, "{out}{err}");
    assert!(err.contains("library file was moved"), "{err}");
}

/// Refreshes from the library as the Writer add-on does, answering for the document.
fn refresh(child: &mut std::process::Child, prefs: &str, fields: &Value) -> (Value, Value) {
    use ibis_engine::protocol::{read_response_frame, write_frame};
    let mut properties: Vec<_> = prefs
        .as_bytes()
        .chunks(255)
        .enumerate()
        .map(|(at, piece)| json!([format!("ZOTERO_PREF_{}", at + 1), std::str::from_utf8(piece).unwrap()]))
        .collect();
    let input = child.stdin.as_mut().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.as_mut().unwrap());
    write_frame(input, &json!({"command": "refresh-library"})).unwrap();
    let mut fields = fields.clone();
    let mut written = json!([]);
    loop {
        let asked = read_response_frame(&mut output).unwrap().unwrap();
        if asked.get("moved").is_some() {
            continue;
        }
        let result = match asked["action"].as_str() {
            Some("read") => json!({"properties": properties, "fields": fields}),
            Some("write") => {
                // Like Writer, return the fields and preferences just written
                // when the logbook reads back the result.
                if let Some(prefs) = asked["prefs"].as_array() {
                    properties.clone_from(prefs);
                }
                written = asked["edits"].clone();
                for edit in written.as_array().unwrap() {
                    let field = fields
                        .as_array_mut()
                        .unwrap()
                        .iter_mut()
                        .find(|f| f["id"] == edit["id"])
                        .unwrap();
                    assert_eq!(field["code"], edit["expect"]);
                    field["code"] = edit["code"].clone();
                    if edit["code_only"] != true {
                        field["text"] = edit["text"].clone();
                    }
                }
                json!([])
            }
            Some(other) => panic!("unexpected {other}"),
            None => return (asked, written),
        };
        write_frame(input, &json!({ "result": result })).unwrap();
    }
}

#[test]
fn writer_file_events_still_work_before_restarting_after_an_update() {
    use ibis_engine::protocol::{read_response_frame, write_frame};
    let home = Home::new();
    let citation = r#"ZOTERO_ITEM CSL_CITATION {"citationID":"island"}"#;
    let mut code = format!("{citation} RNDisland");
    for event in ["to-word", "to-writer"] {
        let mut helper = home
            .command(&["libreoffice", "edit", event])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = std::io::BufReader::new(helper.stdout.take().unwrap());
        // An already running add-on expects the helper to speak first.
        let read = read_response_frame(&mut output).unwrap().unwrap();
        assert_eq!(read["action"], "read");
        let field = json!({"id":"one","at":0,"note":0,"code":code,"text":"(Vale, 2024)"});
        let input = helper.stdin.as_mut().unwrap();
        write_frame(input, &json!({"result":{"properties":[], "fields":[field]}})).unwrap();
        let write = read_response_frame(&mut output).unwrap().unwrap();
        assert_eq!(write["action"], "write");
        let edit = &write["edits"][0];
        assert_eq!(edit["text"], "(Vale, 2024)");
        code = edit["code"].as_str().unwrap().to_owned();
        if event == "to-word" {
            assert_eq!(code.trim(), format!("ADDIN {citation}"));
        } else {
            assert!(code.starts_with(&format!("{citation} RND")));
        }
        write_frame(input, &json!({"result":[]})).unwrap();
        let answer = read_response_frame(&mut output).unwrap().unwrap();
        assert!(answer["done"].is_object(), "{answer}");
        assert!(helper.wait().unwrap().success());
    }
}

#[test]
fn a_document_keeps_its_newer_details_when_the_library_cannot_be_read_again() {
    let home = Home::new();
    let library = home.library("refs.bib");
    home.choose(PROFILE, &library);
    let cite = json!({
        "app": "libreoffice", "style": "apa",
        "fields": [{"id": "one", "set": {"citation": [{"item": {"by": "key", "value": "lee2024"}}]}}]
    });
    let (status, out, err) = home.run(&[
        "--app-libraries",
        "call",
        "fields",
        "--params",
        &cite.to_string(),
        "--json",
    ]);
    assert_eq!(status, 0, "{out}{err}");
    let reply: Value = serde_json::from_str(&out).unwrap();
    let prefs = reply["data"]["prefs"].as_str().unwrap();
    let field = |edit: &Value| json!([{"id": "one", "at": 0, "note": 0, "code": edit["code"], "text": edit["text"]}]);
    let document = field(&reply["data"]["edits"][0]);
    assert!(document.to_string().contains("2024"), "{document}");

    let mut helper = home
        .command(&["libreoffice", "edit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (answer, edits) = refresh(&mut helper, prefs, &document);
    assert!(answer["done"].is_object(), "{answer}");
    assert_eq!(edits, json!([]));

    // The source has a correction that only this document has seen.
    std::fs::write(&library, BIB.replace("2024}", "2031}")).unwrap();
    let (answer, edits) = refresh(&mut helper, prefs, &document);
    assert!(
        answer["done"].is_object() && answer["done"].get("outdated").is_none(),
        "{answer}"
    );
    assert!(edits[0]["text"].as_str().unwrap().contains("2031"), "{edits}");
    let document = field(&edits[0]);
    assert_eq!(refresh(&mut helper, prefs, &document).1, json!([]));

    std::fs::rename(&library, library.with_extension("moved")).unwrap();
    let (answer, edits) = refresh(&mut helper, prefs, &document);
    assert_eq!(answer["done"]["outdated"], true, "{answer}");
    assert_eq!(edits, json!([]), "the saved copy is older than the document");
    assert!(helper.wait().unwrap().success());
}

#[test]
fn named_libraries_replace_the_app_and_servers_read_it_only_when_asked() {
    let home = Home::new();
    let settings = home.settings(PROFILE, "{\"schema_version\":99}");
    let library = home.library("refs.bib");
    let file = library.to_str().unwrap();
    // Unusable settings are never read when a library is named, or by servers and
    // commands that need no library.
    for args in [
        vec!["search", "invented", "--file", file],
        vec!["styles"],
        vec!["schema", "search"],
        vec!["mcp"],
    ] {
        let (status, _, stderr) = home.run(&args);
        assert_eq!((status, stderr.as_str()), (0, ""), "{args:?}");
    }
    // The MCP server starts and says why through its tools; closing stdin ends it.
    let (status, stdout, stderr) = home.run(&["mcp", "--app-libraries", "--json"]);
    assert_eq!((status, stdout.as_str()), (0, ""));
    assert!(stderr.contains("newer version of Ibis"), "{stderr}");
    let (status, stdout, _) = home.run(&["libraries", "--app-libraries", "--file", file, "--json"]);
    assert_eq!((status, code(&stdout).as_str()), (6, "newer-format"));
    // Reading never changes the settings file.
    assert_eq!(std::fs::read_to_string(settings).unwrap(), "{\"schema_version\":99}");
}

#[test]
fn the_only_bib_in_the_folder_is_read_when_nothing_is_chosen() {
    let home = Home::new();
    let folder = tempfile::tempdir().unwrap();
    let write = |name: &str, title: &str| {
        let entry = format!("@book{{{title}2024, title={{{title} tables}}, year={{2024}}}}");
        std::fs::write(folder.path().join(name), entry).unwrap();
    };
    let search = |home: &Home| {
        let mut command = home.command(&["search", "tables"]);
        crate::decode(command.current_dir(folder.path()).output().unwrap())
    };
    let (code, _, stderr) = search(&home);
    assert!(code == 2 && stderr.contains("--file refs.bib"), "{stderr}");
    write("refs.bib", "tide");
    let (code, stdout, stderr) = search(&home);
    assert!(code == 0 && stdout.contains("tide2024"), "{stderr}");
    assert!(stderr.contains("Reading refs.bib in this folder"), "{stderr}");
    write("other.bib", "lake");
    let (code, stdout, stderr) = search(&home);
    assert_eq!((code, stdout.as_str()), (2, ""));
    assert!(stderr.contains("other.bib, refs.bib"), "{stderr}");
    // The library chosen in the app stays the one that is read.
    home.choose(PROFILE, &home.library("chosen.bib"));
    let (code, _, stderr) = search(&home);
    assert!(code == 0 && !stderr.contains("in this folder"), "{stderr}");
}

#[test]
fn an_added_work_is_cited_by_its_year_however_its_date_was_written() {
    let home = Home::new();
    let folder = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| crate::decode(home.command(args).current_dir(folder.path()).output().unwrap());
    for (at, (date, cited)) in [
        ("October 27, 2009", "2009"),
        ("3 January 2017", "2017"),
        ("Jan 2017", "2017"),
        ("2017-01-03", "2017"),
        ("2017", "2017"),
        ("c2017", "2017"),
        ("[2017]", "2017"),
        ("\u{a9} 2017", "2017"),
        ("Spring 2017", "2017"),
        ("ca. 1850", "ca. 1850"),
        ("1998-2001", "1998–2001"),
        ("October 2009 - January 2010", "2009"),
        ("in press", "in press"),
        ("2017a", "2017a"),
    ]
    .into_iter()
    .enumerate()
    {
        let work = json!([{"id": "x", "citation-key": "x", "type": "book", "title": "Dunes", "issued": {"raw": date},
            "author": [{"family": "Moor", "given": "Ida"}]}])
        .to_string();
        let bib = format!("{at}.bib");
        std::fs::write(folder.path().join(&bib), "").unwrap();
        let (code, stdout, stderr) = run(&["add", &work, "--bib", &bib, "--yes"]);
        assert_eq!(code, 0, "{date}: {stdout}{stderr}");
        let text = std::fs::read_to_string(folder.path().join(&bib)).unwrap();
        let key = text.split_once('{').unwrap().1.split_once(',').unwrap().0;
        let (code, stdout, stderr) = run(&["cite", key, "--file", &bib, "--style", "apa"]);
        assert_eq!(code, 0, "{date}: {stderr}");
        assert_eq!(stdout.trim(), format!("(Moor, {cited})"), "{date}: {text}");
        // The key shown for it has the year too.
        if cited == "2017" {
            assert!(key.contains("2017"), "{date}: {key}");
        }
        // A library of CSL JSON says the same without a .bib between.
        std::fs::write(folder.path().join("library.json"), &work).unwrap();
        let (_, stdout, stderr) = run(&["cite", "x", "--file", "library.json", "--style", "apa"]);
        assert_eq!(stdout.trim(), format!("(Moor, {cited})"), "library, {date}: {stderr}");
    }
}

#[test]
fn unusable_settings_stop_with_their_reason_and_never_fall_back() {
    let home = Home::new();
    let library = home.library("refs.bib");
    home.choose(PROFILE, &library);
    // A full path on every platform; "/invented/..." is relative on Windows.
    let missing = serde_json::json!({
        "schema_version": 2,
        "library": {"bibtex": home.home.path().join("private-project").join("refs.bib")},
    })
    .to_string();
    for (text, expected, exit, words) in [
        ("{\"schema_version\":99}", "newer-format", 6, "Update this ibis command"),
        ("{not json", "bad-input", 3, "Open Ibis to repair"),
        ("{\"schema_version\":2}", "usage", 2, "no library is chosen in Ibis yet"),
        (
            missing.as_str(),
            "source-unavailable",
            5,
            "can’t open the library chosen in Ibis: The library file was moved",
        ),
        (
            "{\"schema_version\":2,\"library\":{\"bibtex\":\"private-project/refs.bib\"}}",
            "bad-input",
            3,
            "isn’t a full path",
        ),
        (
            "{\"schema_version\":2,\"density\":\"PRIVATE_SETTINGS_VALUE\"}",
            "bad-input",
            3,
            "its settings file isn’t valid",
        ),
        // An invalid selection is refused before Zotero's shared port can answer.
        (
            "{\"schema_version\":2,\"library\":{\"zotero\":[\"user\",\"PRIVATE_GROUP\"]}}",
            "bad-input",
            3,
            "its settings file isn’t valid (Zotero library entry 2)",
        ),
    ] {
        home.settings(PROFILE, text);
        let (status, stdout, stderr) = home.run(&["search", "invented", "--json"]);
        let found = code(&stdout);
        assert!(
            stderr.starts_with("ibis: ") && stderr.contains(words),
            "{text}: {stderr}"
        );
        assert_eq!(stderr.lines().count(), 1, "{stderr}");
        // Nothing from inside the settings reaches stderr, which agents read too.
        assert!(
            !stderr.contains("private-project") && !stderr.contains("PRIVATE"),
            "{stderr}"
        );
        assert_eq!(found, expected, "{text}: {stderr}");
        assert_eq!(status, exit, "{text}");
    }
}

#[test]
fn online_verification_needs_no_chosen_library() {
    let home = Home::new();
    let text = "Fen, R. (2025). The invented lantern trial.";
    let (status, stdout, _) = home.run(&["verify", text, "--json"]);
    assert_eq!((status, code(&stdout).as_str()), (2, "usage"), "{stdout}");
    assert!(stdout.contains("no-library-chosen"), "{stdout}");
    // Online actions are off in this home, so the check stops there, past the library.
    let (_, stdout, _) = home.run(&["verify", text, "--online", "--json"]);
    assert!(!stdout.contains("no-library-chosen"), "{stdout}");
    assert!(stdout.contains("online-actions-off"), "{stdout}");
}

#[test]
fn a_backup_is_not_used_in_place_of_missing_settings() {
    let home = Home::new();
    let library = home.library("refs.bib");
    let settings = home.choose(PROFILE, &library);
    std::fs::rename(&settings, settings.with_extension("json.bak")).unwrap();
    let (status, stdout, stderr) = home.run(&["search", "invented", "--json"]);
    assert_eq!((status, code(&stdout).as_str()), (5, "source-unavailable"), "{stderr}");
    assert!(stderr.contains("doesn’t use its backup"), "{stderr}");
    assert!(!settings.exists(), "the backup must not be restored");
}

#[test]
fn the_doctor_report_names_what_it_could_not_read_by_code_never_by_path() {
    let home = Home::new();
    home.settings(PROFILE, "{not json");
    let missing = home.home.path().join("Quokka-missing.bib");
    let folder = home.home.path().join("Wombat-folder.bib");
    std::fs::create_dir_all(&folder).unwrap();
    let config = home.home.path().join("Zephyrine-settings.json");
    std::fs::write(&config, "{Marmalade").unwrap();
    let mut args = vec![
        "doctor".to_owned(),
        "--report".to_owned(),
        "--app-libraries".to_owned(),
        "--config".to_owned(),
        config.to_string_lossy().into_owned(),
        "--zotero-group".to_owned(),
        "7".to_owned(),
    ];
    for file in [&missing, &folder] {
        args.extend(["--file".to_owned(), file.to_string_lossy().into_owned()]);
    }
    // A file this account cannot read, where permissions say so.
    #[cfg(unix)]
    let locked = {
        use std::os::unix::fs::PermissionsExt;
        let locked = home.home.path().join("Marmalade-locked.bib");
        std::fs::write(&locked, BIB).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        args.extend(["--file".to_owned(), locked.to_string_lossy().into_owned()]);
        std::fs::read(&locked).is_err().then_some(locked)
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (status, text, stderr) = home.run(&args);
    assert_eq!(status, 1, "{text}{stderr}");
    for line in [
        "settings: failed config-invalid\n",
        "libraries: failed bad-input\n",
        "library 1: file, failed library-missing\n",
        "library 2: file, failed library-not-regular\n",
        ": zotero, not-checked zotero-not-checked\n",
    ] {
        assert!(text.contains(line), "{line:?} is missing:\n{text}");
    }
    #[cfg(unix)]
    if locked.is_some() {
        assert!(text.contains("library 3: file, failed library-unavailable\n"), "{text}");
    }
    let mut json_args = args.clone();
    json_args.push("--json");
    let (status, json, _) = home.run(&json_args);
    assert_eq!(status, 1, "{json}");
    let report: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["data"]["sources"][0]["unread"], "library-missing", "{json}");
    let root = home.home.path().to_string_lossy();
    for output in [&text, &json] {
        for secret in ["Quokka", "Wombat", "Zephyrine", "Marmalade", root.as_ref()] {
            assert!(!output.contains(secret), "{secret:?} reached the report:\n{output}");
        }
    }
}

/// Checks as (check, status, code), and each library's status with the code
/// for why it was not read.
type Outcomes = (Vec<(String, String, String)>, Vec<(String, Option<String>)>);

/// Plain doctor's outcomes.
fn plain_checks(report: &Value) -> Outcomes {
    let data = &report["data"];
    let checks = [
        ("settings", &data["config"]),
        ("libraries", &data["library_check"]),
        ("library-ids", &data["library_ids"]),
        ("source-adapters", &data["source_adapters"]),
    ]
    .into_iter()
    .filter(|(_, check)| !check.is_null())
    .map(|(name, check)| (name.to_owned(), check["status"].to_string(), check["code"].to_string()))
    .collect();
    let sources = data["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| {
            let read = source["freshness"]["state"] != "unknown";
            (
                source["status"].to_string(),
                (!read).then(|| source["code"].to_string()),
            )
        })
        .collect();
    (checks, sources)
}

/// The same from `doctor --report`.
fn report_checks(report: &Value) -> Outcomes {
    let data = &report["data"];
    let checks = data["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|check| {
            (
                check["check"].as_str().unwrap().to_owned(),
                check["status"].to_string(),
                check["code"].to_string(),
            )
        })
        .collect();
    let sources = data["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|source| (source["status"].to_string(), source.get("unread").map(Value::to_string)))
        .collect();
    (checks, sources)
}

#[test]
fn doctor_and_its_report_agree_on_every_check_code_and_exit_status() {
    let home = Home::new();
    let library = home.library("invented.bib");
    let folder = home.home.path().join("folder.bib");
    std::fs::create_dir_all(&folder).unwrap();
    let adapters = home
        .home
        .config_dir()
        .join("com.ibiscite.ibis")
        .join("source-adapters.json");
    let missing = home.home.path().join("missing-settings.json");
    let file = |path: &Path| path.to_string_lossy().into_owned();
    let setups: [(&str, Vec<String>, i32); 4] = [
        ("healthy", vec!["--file".into(), file(&library)], 0),
        ("bad adapters", vec!["--file".into(), file(&library)], 1),
        (
            "missing config",
            vec!["--file".into(), file(&library), "--config".into(), file(&missing)],
            1,
        ),
        ("unreadable library", vec!["--file".into(), file(&folder)], 1),
    ];
    for (setup, args, expected) in setups {
        if setup == "bad adapters" {
            std::fs::create_dir_all(adapters.parent().unwrap()).unwrap();
            std::fs::write(&adapters, "{not json").unwrap();
        } else {
            let _ = std::fs::remove_file(&adapters);
        }
        let mut plain: Vec<&str> = vec!["doctor", "--json"];
        plain.extend(args.iter().map(String::as_str));
        let mut report = plain.clone();
        report.push("--report");
        let (plain_status, plain_out, plain_err) = home.run(&plain);
        let (report_status, report_out, report_err) = home.run(&report);
        assert_eq!(plain_status, expected, "{setup}: {plain_out}{plain_err}");
        assert_eq!(report_status, expected, "{setup}: {report_out}{report_err}");
        let plain = plain_checks(&serde_json::from_str(&plain_out).unwrap());
        let report = report_checks(&serde_json::from_str(&report_out).unwrap());
        assert_eq!(plain, report, "{setup}:\n{plain_out}\n{report_out}");
    }
}

#[test]
fn doctor_lists_named_offline_sources() {
    let home = Home::new();
    home.choose(PROFILE, &home.library("chosen.bib"));
    let (code, out, err) = home.run(&[
        "--zotero-web",
        "user/475",
        "doctor",
        "--zotero-web",
        "group/17",
        "--json",
    ]);
    assert_eq!(code, 0, "{err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(report["data"]["sources"].as_array().unwrap().len(), 2, "{out}");
    for (flag, value, kind) in [
        ("--source", "endnote=Invented.enl", "adapter"),
        ("--zotero-web", "user/475", "zotero-web"),
        ("--shared-bib", "https://group.example/refs.bib", "shared-bib"),
    ] {
        let (status, out, err) = home.run(&["doctor", flag, value, "--json"]);
        assert_eq!(status, 0, "{err}");
        let report: Value = serde_json::from_str(&out).unwrap();
        let sources = report["data"]["sources"].as_array().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0]["kind"], kind);
        assert_eq!(sources[0]["status"], "not-checked");
    }
}

#[test]
fn doctor_and_cite_reject_conflicting_primary_libraries() {
    let home = Home::new();
    home.choose(PROFILE, &home.library("chosen.bib"));
    let sources = [
        "--shared-bib",
        "https://group.example/refs.bib",
        "--app-libraries",
        "--json",
    ];
    for command in [&["doctor"][..], &["cite", "lee2024"][..]] {
        let args = [command, &sources].concat();
        let (status, out, err) = home.run(&args);
        assert_eq!((status, code(&out).as_str()), (2, "usage"), "{out}{err}");
        assert!(err.contains("--shared-bib and --app-libraries"), "{err}");
    }
}

#[test]
fn doctor_lists_saved_web_libraries() {
    let home = Home::new();
    home.settings(
        PROFILE,
        r#"{"schema_version":2,"library":{"zotero-web":[{"user":475},{"group":17}]}}"#,
    );
    let (status, out, err) = home.run(&["doctor", "--json"]);
    assert_eq!(status, 0, "{err}");
    let report: Value = serde_json::from_str(&out).unwrap();
    let sources = report["data"]["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 2);
    for source in sources {
        assert_eq!(source["kind"], "zotero-web");
        assert_eq!(source["status"], "not-checked");
    }
}

#[test]
fn a_shared_bibliography_is_read_from_its_kept_copy_and_never_replaced() {
    let home = Home::new();
    home.choose(PROFILE, &home.library("chosen.bib"));
    let address = "https://group.example/refs.bib?token=quiet";
    // Without a copy the command says how to get one, and never reads the app's library instead.
    let (code, out, err) = home.run(&["search", "tides", "--shared-bib", address]);
    assert_ne!(code, 0, "{out}");
    assert!(err.contains("ibis shared-bib") && !out.contains("chosen"), "{out}{err}");

    let kept = home.home.config_dir().join("cache/com.ibiscite.ibis/shared-bib");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(
        kept.join(format!(
            "{}.bib",
            ibis_core::contract::Fingerprint::of_bytes(address.as_bytes()).as_str()
        )),
        "@book{vale2020, title={Invented Tides}, author={Vale, Ana}, year={2020}}",
    )
    .unwrap();
    let (code, out, err) = home.run(&["search", "tides", "--shared-bib", address]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(out.contains("Invented Tides") && !out.contains("quiet"), "{out}");

    let (code, _, _) = home.run(&["search", "tides", "--shared-bib", "http://group.example/refs.bib"]);
    assert_ne!(code, 0);
    let (code, _, _) = home.run(&["search", "tides", "--shared-bib", address, "--app-libraries"]);
    assert_ne!(code, 0);
}

fn with_pdf_words() -> (Home, PathBuf, PathBuf) {
    let home = Home::new();
    let settings = home.choose(PROFILE, &home.library("quiet.bib"));
    let (code, out, err) = home.run(&["settings", "get", "online_actions"]);
    assert_eq!(code, 0, "{out}{err}");
    let words = home.home.config_dir().join("cache/com.ibiscite.ibis/pdf-words");
    std::fs::create_dir_all(&words).unwrap();
    std::fs::write(words.join("a".repeat(64)), "invented pdf words").unwrap();
    (home, settings, words)
}

#[test]
fn settings_set_retires_pdf_words_without_a_running_app() {
    let (home, _, words) = with_pdf_words();
    let (code, out, err) = home.run(&["settings", "set", "library.zotero", "user"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(!words.exists());
}

fn pdf_library(home: &Home) -> PathBuf {
    // The private words cache must be outside the library folder.
    let shelf = home.home.path().join("shelf");
    std::fs::create_dir(&shelf).unwrap();
    let library = shelf.join("birds.bib");
    std::fs::write(&library, "@book{vale,title={Imaginary coast},file={:birds.pdf:PDF}}").unwrap();
    let pdf = ibis_sources::pdf::invented::invented_pdf(&["A cobalt lantern."], None);
    std::fs::write(shelf.join("birds.pdf"), pdf).unwrap();
    library
}

fn profile_library_id(home: &Home, library: &Path) -> String {
    // Library IDs use the profile's key. Listing the library does not search its PDFs.
    let output = home
        .command(&["libraries", "--json", "--file"])
        .arg(library)
        .output()
        .unwrap();
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    reply["data"]["libraries"][0]["id"].as_str().unwrap().to_owned()
}

// Make the private daemon directory unavailable, leaving the profile writable.
fn local_search(home: &Home, library: &Path, query: &str) -> Command {
    let mut command = home.command(&["search", query, "--file"]);
    command.arg(library);
    #[cfg(target_os = "macos")]
    {
        // A short socket path avoids falling back to the system temp folder.
        let runtime = tempfile::tempdir_in("/tmp").unwrap();
        // The missing parent prevents the socket directory from being created.
        command.env("TMPDIR", runtime.path().join("absent"));
    }
    #[cfg(target_os = "linux")]
    command.env_remove("XDG_RUNTIME_DIR");
    #[cfg(windows)]
    command.env_remove("LOCALAPPDATA");
    command
}

#[test]
fn local_search_replaces_an_old_pdf_cache_entry() {
    use ibis_core::contract::Fingerprint;
    if !ibis_engine::test_support::has_pdfium() {
        return;
    }
    let home = Home::new();
    let library = pdf_library(&home);
    let id = profile_library_id(&home, &library);
    let name = Fingerprint::of_bytes(format!("{}:attachment:record:vale:0", id.as_str()).as_bytes());
    let revision = Fingerprint::of_bytes(&std::fs::read(library.with_extension("pdf")).unwrap());
    let body = r#"["Old words."]"#;
    let checksum = Fingerprint::of_bytes(body.as_bytes());
    let root = home.home.config_dir().join("cache/com.ibiscite.ibis");
    let words = root.join("pdf-words");
    std::fs::create_dir_all(&words).unwrap();
    ibis_os::atomic_file::open_private(&root.join("pdf-words.lock")).unwrap();
    let path = words.join(name.as_str());
    write!(
        ibis_os::atomic_file::open_private(&path).unwrap(),
        "page-words-1 {} {}\n{body}",
        revision.as_str(),
        checksum.as_str()
    )
    .unwrap();
    let output = local_search(&home, &library, "cobalt").arg("--json").output().unwrap();
    let answer: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(answer["data"]["hits"].as_array().unwrap().len(), 1, "{answer}");
    let entry = std::fs::read_to_string(path).unwrap();
    assert!(entry.starts_with("page-lines-2 ") && entry.contains("cobalt"));
}

#[test]
fn a_grant_report_says_what_goes_to_crossref_before_it_does() {
    if ibis_engine::abilities::find("grant-report").is_none() {
        return;
    }
    let home = Home::new();
    let library = home.library("refs.bib");
    let (status, help, _) = home.run(&["grant-report", "--help"]);
    assert_eq!(status, 0);
    assert!(
        help.contains("Crossref gets") && help.contains("AB-42 funder:10.13039/501100001659"),
        "{help}"
    );
    let report = home.library("report.md");
    let ask = |grant: &str, more: &[&str]| {
        let [report, file] = [&report, &library].map(|path| path.to_str().unwrap());
        let args = [&["grant-report", report, "--grant", grant, "--file", file], more].concat();
        home.run(&args)
    };
    let (_, _, stderr) = ask("AB-42", &[]);
    assert!(
        stderr.starts_with("Crossref gets the award number, and the funder’s DOI if you added it."),
        "{stderr}"
    );
    let (_, _, stderr) = ask("AB-42", &["--json"]);
    assert!(stderr.contains("Crossref gets"), "{stderr}");
}

#[test]
fn the_new_works_command_keeps_the_report_fields_and_the_label_optional() {
    if ibis_engine::abilities::find("new-works").is_none() {
        return;
    }
    let home = Home::new();
    home.settings(PROFILE, r#"{"online_actions":true,"online_services":["openalex"]}"#);
    let library = home.library("refs.bib");
    let draft = home.library("draft.md");
    std::fs::write(&draft, "A draft without DOIs [@lee2024].").unwrap();
    let ask = |since: &str, more: &[&str]| {
        let args = [
            "new-works",
            draft.to_str().unwrap(),
            "--file",
            library.to_str().unwrap(),
            "--since",
            since,
        ];
        home.run(&[args.as_slice(), more].concat())
    };
    let (status, out, err) = ask("2026-01-31", &["--json"]);
    assert_eq!(status, 0, "{err}{out}");
    assert!(err.contains("OpenAlex gets"), "{err}");
    let answer: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(
        answer["data"],
        json!({
            "label":"draft.md", "since":"2026-01-31", "works":[], "found":0,
            "compared":0, "unknown":[], "not_checked":0, "unresolved_citations":0, "complete":true
        })
    );
    let (status, out, err) = ask("2026-01-31", &["--label", "My chapter"]);
    assert_eq!(status, 0, "{err}{out}");
    assert!(
        err.contains("OpenAlex gets") && out.contains("“My chapter”"),
        "{err}{out}"
    );
    let (status, _, err) = ask("9999-01-01", &[]);
    assert_ne!(status, 0);
    assert!(err.contains("give a date that has passed"), "{err}");
}
