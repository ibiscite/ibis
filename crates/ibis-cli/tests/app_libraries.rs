//! With no library named, commands read the libraries chosen in the Ibis app,
//! read-only, and stop with the reason when those settings cannot be used.
#![cfg(test)]

#[cfg(unix)]
use crate::readiness;

use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const BIB: &str = "@book{lee2024,\n  title = {An Invented Field Guide},\n  author = {Lee, Ada},\n  year = {2024}\n}\n";
/// The folder every native picker writes its chosen library to.
const PROFILE: &str = ibis_engine::settings::PROFILE;
/// The app's folder on the other systems, which is never read here.
const OTHER_PROFILE: &str = if cfg!(target_os = "macos") {
    "com.ibiscite.ibis.nightly"
} else {
    "com.ibiscite.ibis.native"
};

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

    fn populate(&self, file: Option<&Path>) {
        // A process of its own uses the same profile and identity key as the CLI.
        let output = self
            .home
            .command(std::env::current_exe().unwrap())
            .args(["--exact", "app_libraries::save_library_edits"])
            .env("IBIS_TEST_EDIT", file.unwrap_or(Path::new("")))
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = self.home.command(env!("CARGO_BIN_EXE_ibis"));
        command.args(args);
        command
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self.command(args).stdin(Stdio::null()).output().unwrap();
        (
            output.status.code().unwrap_or(-1),
            String::from_utf8(output.stdout).unwrap(),
            String::from_utf8(output.stderr).unwrap(),
        )
    }
}

#[test]
fn save_library_edits() {
    let Some(file) = std::env::var_os("IBIS_TEST_EDIT") else {
        return;
    };
    ibis_engine::identity::use_saved_key(true).unwrap();
    let mut library = ibis_engine::library::store::LocalLibrary::open().unwrap();
    if file.is_empty() {
        return;
    }
    let loaded = ibis_sources::load_file(Path::new(&file)).unwrap();
    library.import(&loaded, &Default::default()).unwrap();
    let snapshot = library.engine().snapshot().unwrap();
    let row = &snapshot.objects()[0];
    let mut fields = row.object.as_record().unwrap().csl.clone();
    fields.insert("title".into(), json!("Invented Star Atlas"));
    library
        .edit(row.object.id(), &row.fingerprints.full, fields.clone(), None)
        .unwrap()
        .published
        .unwrap();
    fields.insert("title".into(), json!("Invented Private Meteor"));
    library.add(fields, Some("meteor"), None).unwrap().published.unwrap();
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
    home.populate(Some(&library));
    assert_eq!(search("guide").0, json!([]));
    assert_eq!(search("atlas").0[0]["item"]["object"]["data"]["id"], id);
    assert_eq!(search("meteor").0.as_array().unwrap().len(), 1);
    let (status, out, err) = home.run(&["cite", "lee2024", "--style", "apa", "--bibliography"]);
    assert!(status == 0 && out.contains("Star Atlas"), "{out}{err}");
    assert!(
        home.run(&["search", "guide", "--file", library.to_str().unwrap()])
            .1
            .contains("Field Guide")
    );
    assert_eq!(std::fs::read_to_string(&library).unwrap(), BIB);
    std::fs::write(&library, BIB.replace("Field Guide", "Source Revision")).unwrap();
    let (edited, warning) = search("atlas");
    assert_eq!(edited[0]["item"]["object"]["data"]["id"], id);
    assert_eq!(warning, "", "the person's correction stays");
    std::fs::write(&library, BIB.replace("2024}", "2031}")).unwrap();
    assert!(search("atlas").0.to_string().contains("2031"));
    std::fs::rename(&library, library.with_extension("moved")).unwrap();
    let (saved, warning) = search("atlas");
    assert!(
        saved.to_string().contains("2024") && !saved.to_string().contains("2031"),
        "{saved}"
    );
    assert!(warning.contains("library file was moved"), "{warning}");
    let offline_id = &saved[0]["item"]["object"]["data"]["id"];
    assert_ne!(offline_id["library"], id["library"]);
    assert_eq!(offline_id["key"].as_str().unwrap().len(), 32);
    let (status, out, err) = home.run(&["cite", "lee2024", "--style", "apa", "--bibliography"]);
    assert!(
        status == 0 && out.contains("Star Atlas") && err.contains("library file was moved"),
        "{out}{err}"
    );
    assert_eq!(home.run(&["search", "atlas", "--file", library.to_str().unwrap()]).0, 5);
    home.settings(PROFILE, r#"{"schema_version":2}"#);
    assert_eq!(search("meteor").0.as_array().unwrap().len(), 1);
}

/// Refreshes from the library as the Writer add-on does, answering for the document.
fn writer(home: &Home, prefs: &str, fields: &Value) -> (Value, Value) {
    use ibis_engine::protocol::{read_response_frame, write_frame};
    let properties: Vec<_> = prefs
        .as_bytes()
        .chunks(255)
        .enumerate()
        .map(|(at, piece)| json!([format!("ZOTERO_PREF_{}", at + 1), std::str::from_utf8(piece).unwrap()]))
        .collect();
    let mut child = home
        .command(&["libreoffice", "edit", "refresh-library"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut written = json!([]);
    loop {
        let asked = read_response_frame(&mut output).unwrap().unwrap();
        if asked.get("moved").is_some() {
            continue;
        }
        let result = match asked["action"].as_str() {
            Some("read") => json!({"properties": properties, "fields": fields}),
            Some("write") => {
                written = asked["edits"].clone();
                json!([])
            }
            Some(other) => panic!("unexpected {other}"),
            None => {
                // Ibis waits for no answer now, or the test fails here instead of hanging.
                drop(input);
                child.wait().unwrap();
                return (asked, written);
            }
        };
        write_frame(&mut input, &json!({ "result": result })).unwrap();
    }
}

#[test]
fn a_manuscript_is_checked_against_the_library_chosen_in_the_app() {
    let home = Home::new();
    let library = home.library("refs.bib");
    home.choose(PROFILE, &library);
    home.populate(Some(&library));
    let draft = library.with_file_name("draft.md");
    std::fs::write(&draft, "See [@lee2024].\n").unwrap();
    let (status, out, err) = home.run(&["check", draft.to_str().unwrap()]);
    assert_eq!(status, 0, "{out}{err}");
}

#[test]
fn a_document_keeps_its_newer_details_when_the_library_cannot_be_read_again() {
    let home = Home::new();
    let library = home.library("refs.bib");
    home.choose(PROFILE, &library);
    home.populate(Some(&library));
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

    // The source has a correction that only this document has seen.
    std::fs::write(&library, BIB.replace("2024}", "2031}")).unwrap();
    let (answer, edits) = writer(&home, prefs, &document);
    assert!(
        answer["done"].is_object() && answer["done"].get("outdated").is_none(),
        "{answer}"
    );
    assert!(edits[0]["text"].as_str().unwrap().contains("2031"), "{edits}");
    let document = field(&edits[0]);
    assert_eq!(writer(&home, prefs, &document).1, json!([]));

    std::fs::rename(&library, library.with_extension("moved")).unwrap();
    let (answer, edits) = writer(&home, prefs, &document);
    assert_eq!(answer["done"]["outdated"], true, "{answer}");
    assert_eq!(edits, json!([]), "the saved copy is older than the document");
}

#[test]
fn the_platform_profile_supplies_the_mcp_library() {
    let home = Home::new();
    let library = home.library("native.bib");
    home.choose(OTHER_PROFILE, &library);
    let (status, stdout, _) = home.run(&["search", "invented", "--json"]);
    assert_eq!((status, code(&stdout).as_str()), (2, "usage"));

    home.choose(PROFILE, &library);
    home.populate(Some(&library));
    let mut child = home
        .command(&["mcp", "--app-libraries"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        child.stdin.take().unwrap(),
        "{}",
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "search",
                "arguments": {"query": "invented"},
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": ibis::mcp::PROTOCOL_VERSION,
                    "io.modelcontextprotocol/clientCapabilities": {}
                }
            }
        })
    )
    .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        reply.pointer("/result/structuredContent/hits/0/title"),
        Some(&json!("Invented Star Atlas")),
        "{reply}"
    );

    assert_eq!(
        reply["result"]["structuredContent"]["hits"].as_array().unwrap().len(),
        1
    );
    assert!(!reply.to_string().contains("Meteor"));
    home.settings(PROFILE, "{not json");
    let (status, stdout, stderr) = home.run(&["search", "invented", "--json"]);
    assert_eq!((status, code(&stdout).as_str()), (3, "bad-input"));
    assert!(stderr.contains("Open Ibis to repair"), "{stderr}");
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
fn the_plugin_declares_local_execution_and_ships_its_listing_icons() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/ibis");
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("plugin.json")).unwrap()).unwrap();
    let openai = &manifest["extensions"]["com.openai"];
    assert_eq!(openai["requires_local_executor"], true);
    let interface = &openai["interface"];
    for (field, limit) in [("displayName", 30), ("shortDescription", 30), ("longDescription", 4000)] {
        let text = interface[field].as_str().unwrap();
        assert!(!text.is_empty() && text.chars().count() <= limit, "{field}");
    }
    for field in ["logo", "composerIcon"] {
        let path = interface[field].as_str().unwrap();
        assert!(path.starts_with("./"));
        assert!(root.join(path).is_file(), "missing {field}");
    }
}

#[cfg(unix)]
#[test]
fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
    let home = Home::new();
    let pipe = home.home.path().join("refs.bib");
    assert!(Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    let mut child = home
        .home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["search", "invented", "--json", "--file"])
        .arg(&pipe)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let status = readiness::wait_for("Ibis to refuse the named pipe", readiness::READINESS_TIMEOUT, || {
        child.try_wait().unwrap().ok_or("Ibis is still running")
    })
    .unwrap_or_else(|error| {
        let _ = child.kill();
        let _ = child.wait();
        panic!("{error}");
    });
    assert!(!status.success());
}

#[test]
fn doctor_reports_broken_requested_app_settings_even_with_a_healthy_named_file() {
    let home = Home::new();
    let library = home.library("invented.bib");
    let file = library.to_str().unwrap();
    for (settings, code, words) in [
        ("{\"schema_version\":99}", "newer-format", "Update this ibis command"),
        ("{not json", "bad-input", "Open Ibis to repair"),
        (
            "{\"schema_version\":2}",
            "no-library",
            "no library is chosen in Ibis yet",
        ),
    ] {
        home.settings(PROFILE, settings);
        let (status, stdout, stderr) = home.run(&["doctor", "--app-libraries", "--file", file, "--json"]);
        assert_eq!(status, 1, "{stdout}{stderr}");
        let report: serde_json::Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(report["data"]["library_check"]["status"], "failed");
        assert_eq!(report["data"]["library_check"]["code"], code);
        assert!(
            report["data"]["library_check"]["message"]
                .as_str()
                .unwrap()
                .contains(words),
            "{stdout}"
        );
        assert_eq!(report["data"]["sources"][0]["status"], "ok");
        let (status, stdout, _) = home.run(&["doctor", "--app-libraries", "--file", file]);
        assert_eq!(status, 1, "{stdout}");
        assert!(
            stdout.contains(words) && stdout.contains("fail  Libraries:"),
            "{stdout}"
        );
        assert!(!stdout.contains("All good"), "{stdout}");
    }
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
fn an_endnote_xml_in_app_settings_keeps_native_names_and_matches_supported_readings() {
    use ibis_engine::test_support::TestHome;
    let home = TestHome::new().unwrap();
    let library = home.path().join("Invented Export.xml");
    let settings = home.config_dir().join(PROFILE).join("settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&library, include_str!("../../../fixtures/endnote/readings.xml")).unwrap();
    std::fs::write(
        settings,
        serde_json::json!({"schema_version":2,"library":{"bibtex":library}}).to_string(),
    )
    .unwrap();
    let run = |args: &[&str]| {
        let output = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let direct = run(&["libraries", "--file", library.to_str().unwrap()]);
    let saved = run(&["libraries", "--app-libraries"]);
    assert_eq!(
        saved["data"]["libraries"][0]["id"],
        direct["data"]["libraries"][0]["id"]
    );
    assert_eq!(saved["data"]["libraries"][0]["kind"], "endnote");
    assert_eq!(
        saved["data"]["libraries"][0]["capabilities"],
        serde_json::json!(["bibliographic-records"])
    );
    for (reading, family) in [("namu hana", "나무"), ("sakura minori", "さくら"), ("林", "林")] {
        let query = format!("a:\"{reading}\"");
        let result = run(&["search", &query, "--app-libraries"]);
        assert_eq!(result["data"]["hits"].as_array().map(Vec::len), Some(1), "{result}");
        let record = &result["data"]["hits"][0]["item"]["object"]["data"];
        assert_eq!(record["csl"]["author"][0]["family"], family);
        let request =
            serde_json::json!({"items":[{"item":record["id"]}], "output":{"kind":"csl","style":"apa"}}).to_string();
        let output = run(&["call", "cite", "--params", &request, "--app-libraries"]);
        assert!(output["data"]["text"].as_str().unwrap().contains(family), "{output}");
    }
}

#[test]
fn saved_only_requires_a_settings_file() {
    let home = Home::new();
    home.populate(Some(&home.library("invented.bib")));
    assert_eq!(home.run(&["search", "atlas"]).0, 2);
}

#[test]
fn saved_only_requires_a_record() {
    let home = Home::new();
    home.settings(PROFILE, r#"{"schema_version":2}"#);
    home.populate(None);
    assert_eq!(home.run(&["search", "atlas"]).0, 2);
}
