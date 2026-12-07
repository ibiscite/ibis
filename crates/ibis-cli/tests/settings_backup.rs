//! `ibis settings export|import` takes the app's settings to another computer
//! (#1561): a bibliography in the home folder is found again under the other
//! home, and nothing changes until a whole backup has been checked.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use std::path::PathBuf;

const BIB: &str = "@book{lee2024,\n  title = {An Invented Field Guide},\n  author = {Lee, Ada},\n  year = {2024}\n}\n";
const STABLE: &str = "com.ibiscite.ibis";
const NIGHTLY: &str = if cfg!(target_os = "macos") {
    "com.ibiscite.ibis.native"
} else {
    "com.ibiscite.ibis.nightly"
};

/// One invented computer: its own home folder and app settings.
struct Computer {
    home: TestHome,
}

impl Computer {
    fn new() -> Self {
        Self {
            home: TestHome::new().unwrap(),
        }
    }

    fn settings_path(&self, app: &str) -> PathBuf {
        let config = self.home.config_dir();
        config.join(app).join("settings.json")
    }

    fn settings(&self, app: &str, value: &serde_json::Value) -> PathBuf {
        let path = self.settings_path(app);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }

    fn saved(&self, app: &str) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(self.settings_path(app)).unwrap_or_default()).unwrap_or_default()
    }

    fn library(&self) -> PathBuf {
        let path = self.home.path().join("Papers").join("refs.bib");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, BIB).unwrap();
        path
    }

    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let output = self
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .args(args)
            .current_dir(self.home.path())
            .output()
            .unwrap();
        let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
        (
            output.status.code().unwrap_or(-1),
            text(output.stdout),
            text(output.stderr),
        )
    }

    fn file(&self, name: &str) -> String {
        self.home.path().join(name).to_string_lossy().into_owned()
    }
}

fn json(stdout: &str) -> serde_json::Value {
    serde_json::from_str(stdout).unwrap_or_else(|error| panic!("{error}: {stdout}"))
}

#[test]
fn import_mentions_the_backup_file_only_when_it_saves_replaced_settings() {
    let source = Computer::new();
    source.settings(STABLE, &serde_json::json!({"output": "ieee"}));
    let backup = source.file("settings-backup.json");
    assert_eq!(source.run(&["settings", "export", &backup]).0, 0);

    let destination = Computer::new();
    let replaced = destination.settings_path(STABLE).with_extension("json.bak");
    let (code, stdout, stderr) = destination.run(&["settings", "import", &backup]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(destination.saved(STABLE)["output"], "ieee");
    assert!(!replaced.exists());
    assert!(!stdout.contains("settings.json.bak"), "{stdout}");

    let previous = b"{\"output\":\"apa\"}";
    std::fs::write(destination.settings_path(STABLE), previous).unwrap();
    let (code, stdout, stderr) = destination.run(&["settings", "import", &backup]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(destination.saved(STABLE)["output"], "ieee");
    assert_eq!(std::fs::read(replaced).unwrap(), previous);
    assert!(
        stdout.contains("The replaced settings are kept as settings.json.bak."),
        "{stdout}"
    );
}

#[test]
fn a_backup_restored_on_another_computer_finds_the_library_under_its_home() {
    let first = Computer::new();
    let library = first.library();
    first.settings(
        STABLE,
        &serde_json::json!({"library": {"bibtex": library}, "output": "ieee", "update_checks": true,
            "picker_windows": {"display-1": {"width": 600, "height": 400, "custom_size": true, "x": 1, "y": 2}}}),
    );
    let backup = first.file("Ibis settings.json");
    let (code, stdout, stderr) = first.run(&["settings", "export", &backup]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Ibis settings.json"), "{stdout}");
    assert!(
        !stdout.contains(&*first.home.path().to_string_lossy()),
        "no private folder is shown: {stdout}"
    );
    let written = std::fs::read_to_string(&backup).unwrap();
    assert!(written.contains("~/Papers/refs.bib"), "{written}");
    assert!(
        !written.contains("picker_windows") && !written.contains("update_checks"),
        "{written}"
    );

    let second = Computer::new();
    second.library();
    second.settings(
        STABLE,
        &serde_json::json!({"density": "comfortable", "update_checks": false}),
    );
    let before = std::fs::read_to_string(second.settings_path(STABLE)).unwrap();
    let copied = second.file("Ibis settings.json");
    std::fs::copy(&backup, &copied).unwrap();

    // Looking first changes nothing.
    let (code, stdout, stderr) = second.run(&["settings", "import", "--dry-run", &copied]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Default format: default → ieee"), "{stdout}");
    assert!(stdout.contains("Library: default → refs.bib"), "{stdout}");
    assert!(stdout.contains("Nothing changed"), "{stdout}");
    assert_eq!(std::fs::read_to_string(second.settings_path(STABLE)).unwrap(), before);

    let (code, stdout, stderr) = second.run(&["settings", "import", &copied, "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let report = json(&stdout);
    assert_eq!(report["data"]["restored"], true);
    assert_eq!(report["data"]["notes"], serde_json::json!([]));
    let settings: Vec<_> = report["data"]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["setting"].clone())
        .collect();
    assert_eq!(settings, ["density", "library", "output"]);
    assert!(
        !stdout.contains(&*first.home.path().to_string_lossy())
            && !stdout.contains(&*second.home.path().to_string_lossy())
    );
    let saved = second.saved(STABLE);
    assert_eq!(saved["output"], "ieee");
    assert_eq!(
        saved["update_checks"], false,
        "the update question stays this computer's"
    );
    assert!(saved.get("picker_windows").is_none());
    let replaced = second.settings_path(STABLE).with_extension("json.bak");
    assert_eq!(std::fs::read_to_string(replaced).unwrap(), before);

    // The restored library is this computer's own copy.
    let (code, stdout, stderr) = second.run(&["search", "invented", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("An Invented Field Guide"), "{stdout}");
}

#[test]
fn backup_and_restore_choose_the_platform_nightly_profile() {
    let computer = Computer::new();
    computer.settings(NIGHTLY, &serde_json::json!({"output": "ieee"}));
    let (code, stdout, stderr) = computer.run(&["settings", "export", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let nightly = json(&stdout);
    assert_eq!(nightly["data"]["app"], "Ibis Nightly");
    assert_eq!(nightly["data"]["backup"]["settings"]["output"], "ieee");

    computer.settings(STABLE, &serde_json::json!({"output": "apa"}));
    let (code, stdout, stderr) = computer.run(&["settings", "export", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(json(&stdout)["data"]["app"], "Ibis");
    let (code, stdout, stderr) = computer.run(&["settings", "export", "--nightly", "--json"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(json(&stdout), nightly);

    let backup = computer.file("Nightly settings.json");
    std::fs::write(&backup, serde_json::to_vec(&nightly["data"]["backup"]).unwrap()).unwrap();
    computer.settings(NIGHTLY, &serde_json::json!({"output": "mla"}));
    let (code, stdout, stderr) = computer.run(&["settings", "import", "--nightly", &backup, "--json"]);
    assert_eq!(code, 0, "{stderr}");
    let report = json(&stdout);
    assert_eq!(report["data"]["app"], "Ibis Nightly");
    assert_eq!(report["data"]["restored"], true);
    assert_eq!(computer.saved(NIGHTLY)["output"], "ieee");
    assert_eq!(computer.saved(STABLE)["output"], "apa");
}

#[test]
fn export_goes_to_stdout_and_never_replaces_a_file_unless_asked() {
    let computer = Computer::new();
    computer.settings(STABLE, &serde_json::json!({"density": "compact", "shortcut": "Alt+K"}));
    let (code, stdout, _) = computer.run(&["settings", "export"]);
    assert_eq!(code, 0);
    let backup = json(&stdout);
    assert_eq!(backup["ibis_settings_backup"], 1);
    assert_eq!(backup["settings"]["density"], "compact");
    assert!(
        backup["settings"]["shortcut"].is_object(),
        "the shortcut names its system"
    );
    let (code, stdout, _) = computer.run(&["settings", "export", "-", "--json"]);
    assert_eq!(code, 0);
    assert_eq!(json(&stdout)["data"]["backup"]["settings"]["density"], "compact");

    let existing = computer.file("existing.json");
    std::fs::write(&existing, "keep me").unwrap();
    let (code, _, stderr) = computer.run(&["settings", "export", &existing]);
    assert_eq!(code, 2, "{stderr}");
    assert!(stderr.contains("--force"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), "keep me");
    assert_eq!(computer.run(&["settings", "export", &existing, "--force"]).0, 0);
    assert!(
        std::fs::read_to_string(&existing)
            .unwrap()
            .contains("ibis_settings_backup")
    );
    let leftovers: Vec<_> = std::fs::read_dir(computer.home.path())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".partial"))
        .collect();
    assert!(leftovers.is_empty());
}

#[test]
fn foreign_damaged_and_newer_backups_change_nothing() {
    let computer = Computer::new();
    computer.settings(STABLE, &serde_json::json!({"density": "comfortable"}));
    let before = std::fs::read_to_string(computer.settings_path(STABLE)).unwrap();
    let write = |name: &str, text: &str| {
        let path = computer.file(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    for (path, code, words) in [
        (write("notes.txt", "Invented notes"), 3, "not an Ibis settings backup"),
        (
            computer.settings_path(STABLE).to_string_lossy().into_owned(),
            3,
            "settings file, not a backup",
        ),
        (
            write("newer.json", r#"{"ibis_settings_backup":2}"#),
            6,
            "newer version of Ibis",
        ),
        (
            write(
                "inside.json",
                r#"{"ibis_settings_backup":1,"made_on":"linux","made_by":"0.2.8","settings":{"density":"roomy"}}"#,
            ),
            3,
            "settings in the backup are not valid",
        ),
        (computer.file("absent.json"), 4, "no backup file at that path"),
    ] {
        let (status, stdout, stderr) = computer.run(&["settings", "import", &path]);
        assert_eq!(status, code, "{path}: {stderr}");
        assert!(
            stderr.contains(words) && stderr.contains("Nothing was changed"),
            "{path}: {stderr}"
        );
        assert!(stdout.is_empty());
        assert!(!stderr.contains("roomy"), "no value from the file is repeated");
        assert_eq!(std::fs::read_to_string(computer.settings_path(STABLE)).unwrap(), before);
    }
    // This computer's settings are from a newer Ibis: left alone.
    let backup = computer.file("good.json");
    assert_eq!(computer.run(&["settings", "export", &backup]).0, 0);
    computer.settings(STABLE, &serde_json::json!({"schema_version": 99}));
    let (code, _, stderr) = computer.run(&["settings", "import", &backup]);
    assert_eq!(code, 6, "{stderr}");
    assert_eq!(computer.saved(STABLE), serde_json::json!({"schema_version": 99}));
}

#[test]
fn import_previews_and_restores_the_owners_automatic_recovery_copy() {
    let computer = Computer::new();
    let target = computer.settings(STABLE, &serde_json::json!({"output":"ieee", "density":"compact"}));
    let source = target.with_extension("json.bak");
    std::fs::rename(&target, &source).unwrap();
    let source = source.strip_prefix(computer.home.path()).unwrap().to_str().unwrap();
    let (code, stdout, stderr) = computer.run(&["settings", "import", source, "--dry-run"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("damaged or missing"), "{stdout}");
    assert!(!target.exists());
    let (code, stdout, stderr) = computer.run(&["settings", "import", source]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(computer.saved(STABLE)["output"], "ieee");
    assert!(
        !stdout.contains("The replaced settings are kept as settings.json.bak."),
        "{stdout}"
    );
}

#[test]
fn settings_set_says_whether_the_key_or_the_value_is_wrong() {
    let computer = Computer::new();
    let (code, _, stderr) = computer.run(&["settings", "set", "invented_key", "1"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("no setting called invented_key"), "{stderr}");
    let (code, _, stderr) = computer.run(&["settings", "set", "online_actions", "maybe"]);
    assert_ne!(code, 0);
    assert!(stderr.contains("online_actions cannot be set to maybe"), "{stderr}");
}
