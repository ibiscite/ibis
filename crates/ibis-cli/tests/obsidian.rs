//! Obsidian setup and control against an invented vault and app profile.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use std::path::Path;

/// Runs `ibis obsidian ARGS --json` against an invented Obsidian profile.
fn obsidian(home: &TestHome, profile: &Path, args: &[&str]) -> (bool, serde_json::Value) {
    let out = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .arg("--json")
        .arg("obsidian")
        .arg("--obsidian-profile")
        .arg(profile)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("can’t run ibis: {e}"));
    let mut answer = serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    (out.status.success(), answer["data"].take())
}

#[test]
fn obsidian_setup_installs_updates_and_removes_the_plugin_in_a_vault() {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let root = home.path().join("obsidian-test");
    let (notes, essays, gone, profile) = (
        root.join("Notes"),
        root.join("Essays"),
        root.join("Gone"),
        root.join("profile"),
    );
    for folder in [&notes, &essays, &profile] {
        std::fs::create_dir_all(folder.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    }
    let list = serde_json::json!({"vaults": {
        "a": {"path": notes, "ts": 1, "open": true},
        "b": {"path": essays, "ts": 2},
        "c": {"path": gone, "ts": 3},
    }});
    std::fs::write(profile.join("obsidian.json"), list.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let plugins = notes.join(".obsidian/community-plugins.json");
    std::fs::write(&plugins, r#"["dataview"]"#).unwrap_or_else(|e| panic!("{e}"));

    // A copy someone put in a vault by hand, which Ibis was never set up in.
    let by_hand = essays.join(".obsidian/plugins/ibis");
    std::fs::create_dir_all(&by_hand).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(by_hand.join("main.js"), "by hand").unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(by_hand.join("manifest.json"), "{}").unwrap_or_else(|e| panic!("{e}"));

    for action in ["setup", "remove"] {
        assert!(
            !obsidian(
                &home,
                &profile,
                &[action, "--vault", essays.to_str().unwrap_or_default()]
            )
            .0
        );
    }
    assert_eq!(
        std::fs::read_to_string(by_hand.join("main.js")).unwrap_or_default(),
        "by hand"
    );

    // Obsidian's vaults by name, newest first; none is looked inside until Ibis is set up there.
    let (ok, status) = obsidian(&home, &profile, &["status"]);
    assert!(ok, "{status}");
    let paths: Vec<_> = status["vaults"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| v["path"].clone())
        .collect();
    assert_eq!(
        paths,
        [
            serde_json::json!(gone),
            serde_json::json!(essays),
            serde_json::json!(notes)
        ]
    );
    assert_eq!(status["vaults"][2]["open"], true);
    assert_eq!(status["vaults"][1]["installed"], false, "a vault not chosen isn’t read");

    let (ok, set) = obsidian(
        &home,
        &profile,
        &["setup", "--vault", notes.to_str().unwrap_or_default()],
    );
    assert!(ok, "{set}");
    assert_eq!(set["vaults"][0]["current"], true);
    assert_eq!(set["vaults"][0]["enabled"], true);
    // Updating the first vault succeeds before the second refuses to overwrite a manual installation.
    let batch = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["--json", "obsidian", "--obsidian-profile"])
        .arg(&profile)
        .args(["setup", "--vault"])
        .arg(&notes)
        .arg("--vault")
        .arg(&essays)
        .output()
        .unwrap_or_else(|e| panic!("can’t run ibis: {e}"));
    assert!(!batch.status.success());
    let response: serde_json::Value = serde_json::from_slice(&batch.stdout).unwrap_or_default();
    assert_eq!(response["error"]["completed_vaults"], set["vaults"], "{response}");
    let enabled = std::fs::read_to_string(&plugins).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&enabled).ok(),
        Some(serde_json::json!(["dataview", "ibis"]))
    );

    // An old copy is brought up to date; the plugin's own settings stay.
    let folder = notes.join(".obsidian/plugins/ibis");
    std::fs::write(folder.join("main.js"), "old").unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(folder.join("data.json"), "{}").unwrap_or_else(|e| panic!("{e}"));
    let record = home
        .config_dir()
        .join(ibis_engine::settings::PROFILE)
        .join("obsidian-vaults.json");
    let chosen = std::fs::read_to_string(&record).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&chosen).ok(),
        Some(serde_json::json!([notes]))
    );
    assert_eq!(obsidian(&home, &profile, &["status"]).1["vaults"][2]["current"], false);
    // Update touches only the vaults set up from Ibis.
    let (ok, updated) = obsidian(&home, &profile, &["update"]);
    assert!(ok, "{updated}");
    assert_eq!(updated["vaults"].as_array().map(Vec::len), Some(1));
    assert_eq!(updated["vaults"][0]["current"], true);
    assert_eq!(
        std::fs::read_to_string(by_hand.join("main.js")).unwrap_or_default(),
        "by hand"
    );

    // A later version, from Obsidian's own updater, is not taken back.
    let later = r#"{"id": "ibis", "name":"Ibis", "author":"Ibis contributors", "version": "99.0.0"}"#;
    std::fs::write(folder.join("manifest.json"), later).unwrap_or_else(|e| panic!("{e}"));
    std::fs::write(folder.join("main.js"), "later").unwrap_or_else(|e| panic!("{e}"));
    let (ok, updated) = obsidian(&home, &profile, &["update"]);
    assert!(ok, "{updated}");
    assert_eq!(updated["vaults"][0]["current"], true);
    assert_eq!(
        std::fs::read_to_string(folder.join("main.js")).unwrap_or_default(),
        "later"
    );

    let (ok, removed) = obsidian(
        &home,
        &profile,
        &["remove", "--vault", notes.to_str().unwrap_or_default()],
    );
    assert!(ok, "{removed}");
    assert_eq!(removed["vaults"][0]["installed"], false);
    let chosen = std::fs::read_to_string(&record).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&chosen).ok(),
        Some(serde_json::json!([]))
    );
    assert!(folder.join("data.json").is_file(), "settings are kept");
    assert!(!folder.join("main.js").exists());
    let enabled = std::fs::read_to_string(&plugins).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&enabled).ok(),
        Some(serde_json::json!(["dataview"]))
    );

    // A plugin taken out in Obsidian is left out from then on.
    let notes_arg = notes.to_str().unwrap_or_default();
    assert!(obsidian(&home, &profile, &["setup", "--vault", notes_arg]).0);
    std::fs::remove_file(folder.join("main.js")).unwrap_or_else(|e| panic!("{e}"));
    let (ok, updated) = obsidian(&home, &profile, &["update"]);
    assert!(ok, "{updated}");
    assert_eq!(updated["vaults"].as_array().map(Vec::len), Some(0));
    assert!(!folder.join("main.js").exists(), "update puts nothing back");
    let chosen = std::fs::read_to_string(&record).unwrap_or_default();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&chosen).ok(),
        Some(serde_json::json!([]))
    );

    // A folder that is not a vault is refused.
    let (ok, _) = obsidian(
        &home,
        &profile,
        &["setup", "--vault", gone.to_str().unwrap_or_default()],
    );
    assert!(!ok);
}

#[test]
fn a_vault_set_up_while_ibis_remembers_another_is_remembered_too() {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let profile = home.path().join("profile");
    let vaults = ["Notes", "Essays"].map(|name| home.path().join(name));
    for vault in &vaults {
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    }
    let mut first = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .env("IBIS_TEST_SLOW_DISK", "obsidian-vaults.json")
        .args(["obsidian", "setup", "--vault"])
        .arg(&vaults[0])
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    // The first list is on its way to a busy disk when the second starts.
    std::thread::sleep(std::time::Duration::from_secs(1));
    let second = vaults[1].to_str().unwrap_or_default();
    let (ok, set) = obsidian(&home, &profile, &["setup", "--vault", second]);
    assert!(ok, "{set}");
    assert!(first.wait().is_ok_and(|status| status.success()));
    let (_, status) = obsidian(&home, &profile, &["status"]);
    assert_eq!(status["vaults"].as_array().map(Vec::len), Some(2), "{status}");
}

/// Runs `ibis --json ARGS` in the test home and returns success and the reply's data.
fn ibis(home: &TestHome, args: &[&str]) -> (bool, serde_json::Value) {
    let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
    crate::maintenance_home::isolate(&mut command, home.path());
    let out = command
        .arg("--json")
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("can’t run ibis: {e}"));
    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    (out.status.success(), answer["data"].clone())
}

#[test]
fn repair_restores_the_plugin_and_uninstall_takes_it_out_after_a_plan() {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let root = home.path().join("obsidian-test");
    let (notes, profile) = (root.join("Notes"), root.join("profile"));
    for folder in [&notes, &profile] {
        std::fs::create_dir_all(folder.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    }
    let vault = notes.to_str().unwrap_or_default();
    let (ok, set) = obsidian(&home, &profile, &["setup", "--vault", vault]);
    assert!(ok, "{set}");
    let plugin = notes.join(".obsidian/plugins/ibis");
    let settings = home.config_dir().join(ibis_engine::settings::PROFILE);

    // A damaged copy is put right; repair leaves a sound one alone.
    std::fs::write(plugin.join("main.js"), "damaged").unwrap_or_else(|e| panic!("{e}"));
    let (ok, planned) = ibis(&home, &["repair", "--dry-run"]);
    assert!(ok, "{planned}");
    let steps = planned["steps"].as_array().unwrap_or_else(|| panic!("{planned}"));
    assert!(steps.iter().all(|step| step["kind"] != "word"), "{planned}");
    let plugin_step = steps
        .iter()
        .find(|step| step["kind"] == "obsidian")
        .unwrap_or_else(|| panic!("{planned}"));
    assert_eq!(plugin_step["outcome"], "planned");
    let (ok, repaired) = ibis(&home, &["repair", "--yes"]);
    assert!(ok, "{repaired}");
    assert_ne!(
        std::fs::read_to_string(plugin.join("main.js")).unwrap_or_default(),
        "damaged"
    );
    let (_, again) = ibis(&home, &["repair", "--dry-run"]);
    assert!(
        again["steps"]
            .as_array()
            .is_some_and(|steps| steps.iter().all(|step| step["kind"] != "obsidian")),
        "{again}"
    );

    // A plan confirmed after it changed is refused, and nothing changes.
    let (ok, shown) = ibis(&home, &["uninstall", "--dry-run"]);
    assert!(ok, "{shown}");
    let other = root.join("Other");
    std::fs::create_dir_all(other.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    let (ok, set) = obsidian(
        &home,
        &profile,
        &["setup", "--vault", other.to_str().unwrap_or_default()],
    );
    assert!(ok, "{set}");
    let shown_plan = shown["plan"].as_str().unwrap_or_default();
    let (ok, stale) = ibis(&home, &["uninstall", "--yes", "--plan", shown_plan]);
    assert!(!ok, "{stale}");
    assert!(plugin.join("main.js").is_file() && other.join(".obsidian/plugins/ibis/main.js").is_file());

    // Without --yes and with no one to ask, nothing changes.
    let (ok, _) = ibis(&home, &["uninstall"]);
    assert!(!ok);
    assert!(plugin.join("main.js").is_file());

    let (ok, removed) = ibis(&home, &["uninstall", "--yes"]);
    assert!(ok, "{removed}");
    let step = removed["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|step| step["kind"] == "obsidian");
    assert_eq!(
        step.map(|step| step["outcome"].clone()),
        Some(serde_json::json!("done")),
        "{removed}"
    );
    assert!(!plugin.join("main.js").is_file());
    // Ibis's own settings stay for a reinstall.
    assert!(settings.is_dir());
}

/// Obsidian from Flathub keeps its vault list in its own folder, which Ibis
/// reads when the usual one has none.
#[cfg(target_os = "linux")]
#[test]
fn obsidian_from_flathub_lists_its_vaults() {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let vault = home.path().join("Flathub Notes");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    let profile = home.path().join(".var/app/md.obsidian.Obsidian/config/obsidian");
    std::fs::create_dir_all(&profile).unwrap_or_else(|e| panic!("{e}"));
    let list = serde_json::json!({"vaults": {"a": {"path": vault, "ts": 1}}});
    std::fs::write(profile.join("obsidian.json"), list.to_string()).unwrap_or_else(|e| panic!("{e}"));
    let out = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["--json", "obsidian", "status"])
        .output()
        .unwrap_or_else(|e| panic!("can’t run ibis: {e}"));
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let answer: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or(serde_json::Value::Null);
    assert_eq!(
        answer["data"]["vaults"][0]["path"],
        serde_json::json!(vault),
        "{answer}"
    );
}

/// Obsidian writes its own list of plugins while Ibis copies its files in.
#[test]
fn a_plugin_turned_on_while_ibis_sets_up_stays_on() {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let vault = home.path().join("Notes");
    std::fs::create_dir_all(vault.join(".obsidian")).unwrap_or_else(|e| panic!("{e}"));
    let plugins = vault.join(".obsidian/community-plugins.json");
    std::fs::write(&plugins, r#"["dataview"]"#).unwrap_or_else(|e| panic!("{e}"));
    let mut setup = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .env("IBIS_TEST_SLOW_DISK", "main.js")
        .args(["obsidian", "setup", "--vault"])
        .arg(&vault)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    let copying = vault.join(".obsidian/plugins/ibis/main.js.tmp-1");
    while !copying.exists() && setup.try_wait().is_ok_and(|done| done.is_none()) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    std::fs::write(&plugins, r#"["dataview","calendar"]"#).unwrap_or_else(|e| panic!("{e}"));
    assert!(setup.wait().is_ok_and(|done| done.success()));
    let enabled = std::fs::read_to_string(&plugins).unwrap_or_default();
    let enabled: serde_json::Value = serde_json::from_str(&enabled).unwrap_or_default();
    assert_eq!(enabled, serde_json::json!(["dataview", "calendar", "ibis"]));
}

#[test]
fn synced_obsidian_plugin_can_be_adopted_or_removed() -> std::io::Result<()> {
    let home = TestHome::new().unwrap_or_else(|e| panic!("{e}"));
    let run = |action, path: &Path| {
        obsidian(
            &home,
            home.path(),
            &[action, "--vault", path.to_str().unwrap_or_default()],
        )
        .0
    };
    let original = home.path().join("Original");
    std::fs::create_dir_all(original.join(".obsidian"))?;
    assert!(run("setup", &original));
    for action in ["setup", "remove"] {
        let vault = home.path().join(action);
        let folder = vault.join(".obsidian/plugins/ibis");
        std::fs::create_dir_all(&folder)?;
        for name in ["main.js", "manifest.json", "styles.css"] {
            std::fs::copy(original.join(".obsidian/plugins/ibis").join(name), folder.join(name))?;
        }
        for name in ["data.json", "Draft.md"] {
            std::fs::write(folder.join(name), "keep")?;
        }
        let script = folder.join("main.js");
        let original_script = std::fs::read(&script)?;
        std::fs::write(&script, "different plugin")?;
        assert!(!run(action, &vault));
        assert_eq!(std::fs::read_to_string(&script)?, "different plugin");
        std::fs::write(&script, original_script)?;
        assert!(run(action, &vault), "{action}");
        assert_eq!(folder.join("main.js").exists(), action == "setup");
        for name in ["data.json", "Draft.md"] {
            assert_eq!(std::fs::read_to_string(folder.join(name))?, "keep");
        }
    }
    Ok(())
}
