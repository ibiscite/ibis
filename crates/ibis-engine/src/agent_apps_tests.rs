use super::*;
use crate::test_support::AgentHome;

std::thread_local! {
    // One shot and local to this test thread, so parallel tests cannot consume it.
    static BEFORE_FINAL_CHECK: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
}

pub(super) fn before_final_check() {
    if let Some(hook) = BEFORE_FINAL_CHECK.take() {
        hook();
    }
}

#[test]
fn agent_full_path_clients_without_a_command_are_blocked_without_writing() {
    for id in ["claude-desktop", "antigravity", "devin", "lm-studio", "cline"] {
        for existing in [None, Some(COMMAND), Some("/missing/ibis")] {
            let home = AgentHome::new().unwrap();
            let path = absolute_settings(&home, id, existing.unwrap_or("other"));
            if existing.is_none() {
                fs::remove_file(&path).unwrap();
            }
            let before = fs::read(&path).ok();
            let app = plan(&home, &[id]).remove(0);
            assert_eq!(app.state, AgentAppState::Blocked);
            assert_eq!(app.detail, "Install the ibis command first");
            let change = app.connect(&home, true, false, true);
            assert_eq!(change.outcome, Outcome::Blocked);
            assert_eq!(change.detail, "Install the ibis command first");
            assert_eq!(fs::read(&path).ok(), before);
        }
    }
}

fn desktop(home: &Home) -> PathBuf {
    let path = home
        .config
        .clone()
        .unwrap()
        .join("Claude")
        .join("claude_desktop_config.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    path
}

fn known_command(home: &mut Home) -> PathBuf {
    let command = home
        .root
        .join("bin")
        .join(format!("ibis{}", std::env::consts::EXE_SUFFIX));
    fs::write(&command, "invented command").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();
    }
    home.ibis = Some(IbisCommand::Installed(command.clone()));
    command
}

fn absolute_settings(home: &Home, id: &str, command: &str) -> PathBuf {
    let client = CLIENTS.iter().find(|client| client.id == id).unwrap();
    let Store::Json { file, .. } = client.store else {
        panic!("JSON client")
    };
    let path = file(home).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        json!({"mcpServers":{"ibis":{"command":command,"args":ARGS}}}).to_string(),
    )
    .unwrap();
    path
}

const DESKTOP: &str = "{\n    \"mcpServers\": {\n        \"other\": {\"command\": \"invented\", \"args\": []}\n    },\n    \"theme\": \"dark\"\n}\n";

fn changes(home: &Home, action: &str, chosen: &[&str], replace: bool) -> Vec<(AgentApp, Change)> {
    plan(home, chosen)
        .into_iter()
        .map(|app| {
            let change = match action {
                "setup" => app.connect(home, true, false, replace),
                "remove" => app.disconnect(home, true, false),
                "status" => app.status(),
                _ => panic!("unknown fixture action"),
            };
            (app, change)
        })
        .collect()
}
fn outcome(result: &[(AgentApp, Change)], id: &str) -> String {
    result
        .iter()
        .find(|(app, _)| app.id == id)
        .map(|(_, change)| change.outcome.as_str().to_owned())
        .unwrap_or_default()
}

#[test]
fn setup_merges_the_entry_and_keeps_every_other_setting_in_order() {
    let mut home = AgentHome::new().unwrap();
    let command = known_command(&mut home);
    let path = desktop(&home);
    fs::write(&path, DESKTOP).unwrap();
    let result = changes(&home, "setup", &[], false);
    assert_eq!(outcome(&result, "claude-desktop"), "connected");
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(
        written,
        "{\n    \"mcpServers\": {\n        \"other\": {\"command\": \"invented\", \"args\": []},\n        \"ibis\": {\n            \"command\": \"ibis\",\n            \"args\": [\n                \"mcp\",\n                \"--app-libraries\",\n                \"--settings-client\",\n                \"claude-desktop\"\n            ]\n        }\n    },\n    \"theme\": \"dark\"\n}\n".replace("\"command\": \"ibis\"", &format!("\"command\": {}", json!(command)))
    );
    assert_eq!(
        fs::read_to_string(path.with_file_name("claude_desktop_config.json.ibis-backup-1")).unwrap(),
        DESKTOP
    );
    assert!(!path.with_file_name("claude_desktop_config.json.ibis-lock").exists());
    assert_eq!(fs::read_dir(home.locks.as_ref().unwrap()).unwrap().count(), 1);
    // A second run finds it connected and writes nothing.
    let again = changes(&home, "setup", &[], false);
    assert_eq!(outcome(&again, "claude-desktop"), "connected");
    assert_eq!(fs::read_to_string(&path).unwrap(), written);
    // Removal takes out only Ibis's entry.
    let removed = changes(&home, "remove", &[], false);
    assert_eq!(outcome(&removed, "claude-desktop"), "removed");
    let left: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        left,
        json!({"mcpServers": {"other": {"command": "invented", "args": []}}, "theme": "dark"})
    );
}

#[cfg(unix)]
#[test]
fn settings_offers_claude_code_repair_and_replacement_and_shows_command_failure() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let extra = home.root.join("additional-bin");
    fs::create_dir(&extra).unwrap();
    // An invented executable stands in for a discovered client command.
    std::os::unix::fs::symlink("/usr/bin/false", extra.join("claude")).unwrap();
    home.program_dirs.push(extra);
    let path = home.root.join(".claude.json");
    for (command, label) in [
        ("/invented/older/ibis", "Repair"),
        ("another-server", "Replace Connection"),
    ] {
        let original = json!({"mcpServers":{"ibis":{"command":command,"args":ARGS}}}).to_string();
        fs::write(&path, &original).unwrap();
        let app = settings(&home)
            .apps
            .into_iter()
            .find(|app| app.id == "claude-code")
            .unwrap();
        let action = app.action.unwrap();
        assert_eq!(action.label, label);
        assert!(app.preview.is_some());
        let result = change_settings(&home, &home.root.join("invented-ibis-settings.json"), action.request).unwrap();
        assert!(result.outcome.unwrap().contains("didn’t succeed"));
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        assert!(
            saved_copies(&home).is_empty(),
            "nothing was taken out, so no copy is kept"
        );
    }
}

#[test]
fn backups_keep_each_original_in_a_new_private_file() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let path = desktop(&home);
    let original = json!({"mcpServers":{"ibis":{"command":"ibis","args":["mcp","--file","invented.bib"]}}}).to_string();
    fs::write(&path, &original).unwrap();
    let setup = changes(&home, "setup", &["claude-desktop"], true);
    assert_eq!(outcome(&setup, "claude-desktop"), "replaced");
    let connected = fs::read_to_string(&path).unwrap();
    let remove = changes(&home, "remove", &["claude-desktop"], false);
    assert_eq!(outcome(&remove, "claude-desktop"), "removed");
    for (number, expected) in [(1, original), (2, connected)] {
        let backup = path.with_file_name(format!("claude_desktop_config.json.ibis-backup-{number}"));
        assert_eq!(fs::read_to_string(&backup).unwrap(), expected);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(backup).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}

#[cfg(unix)]
fn change_during_staging(link: bool) {
    let home = AgentHome::new().unwrap();
    let path = desktop(&home);
    fs::write(&path, "{\"mcpServers\":{}}\n").unwrap();
    let saved = home.root.join("saved.json");
    let changed = "{\"mcpServers\":{},\"theme\":\"new choice\"}\n";
    fs::write(&saved, changed).unwrap();
    BEFORE_FINAL_CHECK.set(Some(Box::new({
        let path = path.clone();
        move || {
            if link {
                fs::remove_file(&path).unwrap();
                std::os::unix::fs::symlink(&saved, &path).unwrap();
            } else {
                fs::rename(&saved, &path).unwrap();
            }
        }
    })));
    let result = edit_json(
        &home,
        &path,
        "mcpServers",
        None,
        Some(entry(false, false, COMMAND, &ARGS)),
    );
    assert!(result.is_err(), "a concurrent change must abort: {result:?}");
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    assert_eq!(fs::symlink_metadata(&path).unwrap().is_symlink(), link);
    assert!(
        fs::read_dir(path.parent().unwrap()).unwrap().all(|entry| {
            let name = entry.unwrap().file_name();
            let name = name.to_string_lossy();
            !name.contains(".ibis-backup") && !name.contains(".tmp-")
        }),
        "an aborted edit leaves neither staging nor its backup"
    );
}

#[cfg(unix)]
#[test]
fn a_link_swap_during_staging_is_refused() {
    change_during_staging(true);
}

#[test]
fn files_that_are_not_plain_json_or_are_links_are_left_alone() {
    let home = AgentHome::new().unwrap();
    let path = home.root.join(".gemini").join("settings.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let commented = "{\n  // invented comment\n  \"mcpServers\": {}\n}\n";
    fs::write(&path, commented).unwrap();
    let result = changes(&home, "setup", &[], false);
    assert_eq!(outcome(&result, "gemini"), "blocked");
    assert!(result[0].1.detail.contains("https://ibiscite.org/setup"));
    assert_eq!(fs::read_to_string(&path).unwrap(), commented);
    #[cfg(unix)]
    {
        let target = home.root.join("dotfiles.json");
        fs::write(&target, "{}").unwrap();
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let result = changes(&home, "setup", &[], false);
        assert_eq!(outcome(&result, "gemini"), "blocked");
        assert_eq!(fs::read_to_string(&target).unwrap(), "{}");
    }
}

#[test]
fn an_entry_with_settings_of_its_own_is_never_removed() {
    let home = AgentHome::new().unwrap();
    let path = desktop(&home);
    let text = r#"{"mcpServers":{"ibis":{"command":"ibis","args":["mcp","--app-libraries"],"env":{"INVENTED":"1"}}}}"#;
    fs::write(&path, text).unwrap();
    let result = changes(&home, "remove", &["claude-desktop"], false);
    assert_eq!(outcome(&result, "claude-desktop"), "kept");
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

/// Google moved people from Gemini CLI to Antigravity, whose settings live in
/// the same folder: having one must not show the other.
#[test]
fn antigravity_and_gemini_are_told_apart() {
    let home = AgentHome::new().unwrap();
    let found = || {
        list(&home)
            .into_iter()
            .filter(|app| app.found)
            .map(|app| app.id)
            .collect::<Vec<_>>()
    };
    fs::create_dir_all(home.root.join(".gemini/config")).unwrap();
    assert_eq!(found(), ["antigravity"]);
    fs::write(home.root.join(".gemini/settings.json"), "{}").unwrap();
    assert_eq!(found(), ["gemini", "antigravity"]);
}

#[test]
fn a_packaged_claude_desktop_is_set_up_in_the_file_it_reads() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let usual = desktop(&home);
    fs::write(&usual, "{}").unwrap();
    let private = home
        .packages
        .clone()
        .unwrap()
        .join("Claude_invented/LocalCache/Roaming/Claude");
    fs::create_dir_all(&private).unwrap();
    // Until the app writes its own copy, it reads the usual file.
    assert_eq!(home.claude_desktop(), Some(usual.clone()));
    let own = private.join("claude_desktop_config.json");
    fs::write(&own, "{\"theme\":\"dark\"}").unwrap();
    let result = changes(&home, "setup", &["claude-desktop"], false);
    assert_eq!(outcome(&result, "claude-desktop"), "connected");
    assert_eq!(fs::read_to_string(&usual).unwrap(), "{}");
    let written: Value = serde_json::from_str(&fs::read_to_string(&own).unwrap()).unwrap();
    assert_eq!(written["theme"], "dark");
    assert!(ours(&written["mcpServers"]["ibis"]));

    // A package left behind without a copy changes nothing; one with a copy
    // leaves no way to tell which is read, so neither is touched.
    let old = home
        .packages
        .clone()
        .unwrap()
        .join("Claude_earlier/LocalCache/Roaming/Claude");
    fs::create_dir_all(&old).unwrap();
    assert_eq!(home.claude_desktop(), Some(own.clone()));
    let before = fs::read_to_string(&own).unwrap();
    fs::write(old.join("claude_desktop_config.json"), "{}").unwrap();
    assert_eq!(home.claude_desktop(), None);
    let result = changes(&home, "setup", &["claude-desktop"], false);
    assert_eq!(outcome(&result, "claude-desktop"), "blocked");
    assert_eq!(fs::read_to_string(&own).unwrap(), before);
    assert_eq!(fs::read_to_string(&usual).unwrap(), "{}");
}

#[test]
fn a_settings_file_that_names_something_twice_is_left_alone() {
    for text in [
        r#"{"mcpServers":{"lamp":{"command":"lamp"}},"mcpServers":{}}"#,
        r#"{"mcpServers":{"lamp":{"command":"lamp"},"lamp":{"command":"kite"}}}"#,
        r#"{"theme":"dark","theme":"light"}"#,
    ] {
        let mut home = AgentHome::new().unwrap();
        known_command(&mut home);
        let file = desktop(&home);
        fs::write(&file, text).unwrap();
        let result = changes(&home, "setup", &["claude-desktop"], false);
        assert_eq!(outcome(&result, "claude-desktop"), "blocked");
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        assert!(
            json_edited(text, "mcpServers", None, Some("{}"))
                .unwrap_err()
                .contains("twice")
        );
    }
}

#[test]
fn every_supported_app_is_listed_found_first_with_a_replacement_diff() {
    let home = AgentHome::new().unwrap();
    fs::create_dir_all(home.root.join(".cursor")).unwrap();
    let apps = list(&home);
    let expected = std::iter::once("cursor").chain(ids().filter(|id| *id != "cursor"));
    assert_eq!(
        apps.iter().map(|app| app.id).collect::<Vec<_>>(),
        expected.collect::<Vec<_>>()
    );
    assert!(apps[0].found);
    assert!(apps[1..].iter().all(|app| !app.found));
    let review = settings_app(&home, &apps[0]);
    assert!(review.preview.is_some());
    assert_eq!(
        review.action.unwrap().label,
        crate::catalogue::say(None, "picker-apply", &[])
    );
    let path = home.root.join(".cursor/mcp.json");
    fs::write(
        path,
        r#"{"mcpServers":{"ibis":{"command":"other","env":{"TOKEN":"invented-secret"}}}}"#,
    )
    .unwrap();
    let app = list(&home).remove(0);
    assert_eq!(app.state, AgentAppState::Different);
    assert!(!app.detail.contains("invented-secret"));
    let diff = app.diff.unwrap();
    assert!(diff.contains("--settings-client") && !diff.contains("invented-secret"));
}

#[test]
fn a_change_after_observation_is_refused() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let path = desktop(&home);
    fs::write(&path, DESKTOP).unwrap();
    let app = list(&home).into_iter().find(|app| app.id == "claude-desktop").unwrap();
    let saved = r#"{"mcpServers":{"ibis":{"command":"other"}}}"#;
    fs::write(&path, saved).unwrap();
    let change = app.connect(&home, true, false, true);
    assert_eq!(change.outcome.as_str(), "failed");
    assert_eq!(change.detail, CHANGED);
    assert_eq!(fs::read_to_string(path).unwrap(), saved);
}

/// The Store copy names its own alias in every connection, since PATH may not
/// hold it or may hold another package's `ibis`; a bare `ibis` it finds is stale.
#[test]
fn the_store_copy_names_its_own_alias_in_every_connection() {
    let mut home = AgentHome::new().unwrap();
    let alias = home.root.join("WindowsApps").join("ibis.exe");
    home.ibis = Some(IbisCommand::Packaged(alias.clone()));
    let alias_text = alias.to_string_lossy().into_owned();
    for id in ["vscode", "cursor", "claude-desktop"] {
        let client = CLIENTS.iter().find(|client| client.id == id).unwrap();
        let Store::Json {
            file,
            key,
            typed,
            every_tool,
            ..
        } = client.store
        else {
            panic!("JSON client")
        };
        let path = file(&home).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            format!(
                "{{\"{key}\":{{\"ibis\":{}}}}}",
                entry(typed, every_tool, COMMAND, &ARGS)
            ),
        )
        .unwrap();
        let app = plan(&home, &[id]).remove(0);
        assert_eq!(app.state, AgentAppState::Stale, "{id}");
        assert_eq!(
            app.connect(&home, true, false, false).outcome,
            Outcome::Replaced,
            "{id}"
        );
        let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(written[key]["ibis"]["command"], alias_text.as_str(), "{id}");
        assert_eq!(plan(&home, &[id]).remove(0).state, AgentAppState::Connected, "{id}");
    }
    let codex = plan(&home, &["codex"]).remove(0);
    assert_eq!(codex.connect(&home, true, false, false).outcome, Outcome::Connected);
    let written: toml::Table = fs::read_to_string(home.root.join(".codex").join("config.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        written["mcp_servers"]["ibis"]["command"].as_str(),
        Some(alias_text.as_str())
    );
    home.ibis = Some(IbisCommand::Installed(alias.clone()));
    assert_eq!(
        command(CLIENTS.iter().find(|client| client.id == "vscode").unwrap(), &home),
        alias_text
    );
}

/// Codex, its IDE extension and the ChatGPT desktop app share one
/// config.toml: setup adds one table, keeping comments and other servers, and
/// shows it first.
#[test]
fn codex_and_chatgpt_share_one_config_edited_in_place() {
    let home = AgentHome::new().unwrap();
    let path = home.root.join(".codex").join("config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let original = "# invented settings\nmodel = \"invented\"\n\n[mcp_servers.other]\ncommand = \"invented\" # kept\n";
    fs::write(&path, original).unwrap();
    let app = plan(&home, &["codex"]).remove(0);
    assert!(app.found);
    let shown = app.connect(&home, false, true, false);
    assert_eq!(shown.outcome, Outcome::WouldConnect);
    assert!(
        shown
            .detail
            .ends_with("config.toml:\n[mcp_servers.ibis]\ncommand = \"ibis\"\nargs = [\"mcp\", \"--app-libraries\", \"--settings-client\", \"codex\"]"),
        "{}",
        shown.detail
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), original);
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Connected);
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(
        written,
        format!(
            "{original}\n[mcp_servers.ibis]\ncommand = \"ibis\"\nargs = [\"mcp\", \"--app-libraries\", \"--settings-client\", \"codex\"]\n"
        )
    );
    assert_eq!(plan(&home, &["codex"]).remove(0).state, AgentAppState::Connected);
    assert_eq!(
        plan(&home, &["codex"]).remove(0).disconnect(&home, true, false).outcome,
        Outcome::Removed
    );
    let left = fs::read_to_string(&path).unwrap();
    assert!(
        left.starts_with("# invented settings") && left.contains("command = \"invented\" # kept"),
        "{left}"
    );
    assert!(!left.contains("ibis"), "{left}");
    // A ChatGPT desktop install alone is found, and an empty file is fine.
    let home = AgentHome::new().unwrap();
    fs::create_dir_all(home.config.clone().unwrap().join("ChatGPT")).unwrap();
    let app = plan(&home, &[]).into_iter().find(|app| app.id == "codex").unwrap();
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Connected);
    assert_eq!(
        fs::read_to_string(home.root.join(".codex").join("config.toml")).unwrap(),
        "[mcp_servers.ibis]\ncommand = \"ibis\"\nargs = [\"mcp\", \"--app-libraries\", \"--settings-client\", \"codex\"]\n"
    );
}

/// An inline `mcp_servers` map stays inline, and Windows line endings stay
/// Windows line endings.
#[test]
fn codex_inline_servers_and_crlf_files_keep_their_form() {
    let home = AgentHome::new().unwrap();
    let path = home.root.join(".codex").join("config.toml");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "mcp_servers = { other = { command = \"invented\" } }\n").unwrap();
    let app = plan(&home, &["codex"]).remove(0);
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Connected);
    let written = fs::read_to_string(&path).unwrap();
    assert!(
        written.starts_with("mcp_servers = { other = { command = \"invented\" }")
            && written.contains("ibis = { command = \"ibis\", args = [\"mcp\", \"--app-libraries\", \"--settings-client\", \"codex\"] } }\n"),
        "{written}"
    );
    assert_eq!(plan(&home, &["codex"]).remove(0).state, AgentAppState::Connected);
    assert_eq!(
        plan(&home, &["codex"]).remove(0).disconnect(&home, true, false).outcome,
        Outcome::Removed
    );
    assert!(!fs::read_to_string(&path).unwrap().contains("ibis"));

    let original = "# invented\r\nmodel = \"\"\"\r\ntwo\r\nlines\"\"\"\r\n";
    fs::write(&path, original).unwrap();
    let app = plan(&home, &["codex"]).remove(0);
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Connected);
    let written = fs::read_to_string(&path).unwrap();
    assert!(written.starts_with(original), "{written:?}");
    assert!(!written.replace("\r\n", "").contains('\n'), "{written:?}");
}

#[test]
fn only_the_ibis_entry_changes_whatever_the_file_looks_like() {
    let entry = r#"{"command":"ibis","args":["mcp"]}"#;
    let ibis: Value = serde_json::from_str(entry).unwrap();
    for (text, connected) in [
        (
            "{\n  \"mcpServers\": {\n    \"lamp\": { \"args\": [ ] , \"n\":1.0e2 }\n  },\n  \"theme\":\"dark\"\n}",
            Some(
                "{\n  \"mcpServers\": {\n    \"lamp\": { \"args\": [ ] , \"n\":1.0e2 },\n    \"ibis\": {\n      \"command\": \"ibis\",\n      \"args\": [\n        \"mcp\"\n      ]\n    }\n  },\n  \"theme\":\"dark\"\n}",
            ),
        ),
        ("{\r\n\t\"mcpServers\": {\r\n\t\t\"lamp\": {}\r\n\t}\r\n}\r\n", None),
        (r#"{"mcpServers":{"lamp":{"args":[]}},"theme":"dark"}"#, None),
        ("{\n  \"mcpServers\": {}\n}\n", None),
        (
            "{ \"mcpServers\": {\n    // Mine\n    \"lamp\": {}, // On\n  },\n}\n",
            None,
        ),
    ] {
        let with = jsonc::edited(text, "mcpServers", None, Some(entry)).unwrap();
        if let Some(connected) = connected {
            assert_eq!(with, connected);
        }
        assert_eq!(with.contains('\r'), text.contains('\r'));
        assert!(!with.replace("\r\n", "").contains('\r'));
        assert_eq!(jsonc::servers(&with, "mcpServers").unwrap()["ibis"], ibis);
        // Taking it out again gives the file back, byte for byte.
        let without = jsonc::edited(&with, "mcpServers", Some(&ibis), None).unwrap();
        assert_eq!(without, text);
        // A repair replaces the entry alone.
        let old = with.replace("\"mcp\"", "\"old\"");
        let stale = json!({"command":"ibis", "args":["old"]});
        assert_eq!(
            jsonc::edited(&old, "mcpServers", Some(&stale), Some(entry)).unwrap(),
            with
        );
    }
    for text in ["", "{}", "{\n}\n", "{\n    \"theme\": \"dark\"\n}\n"] {
        let with = jsonc::edited(text, "mcpServers", None, Some(entry)).unwrap();
        assert_eq!(jsonc::servers(&with, "mcpServers").unwrap()["ibis"], ibis, "{with}");
        let without = jsonc::edited(&with, "mcpServers", Some(&ibis), None).unwrap();
        assert_eq!(jsonc::servers(&without, "mcpServers").unwrap(), json!({}), "{without}");
    }
}

#[test]
fn taking_ibis_out_leaves_other_servers_and_comments() {
    let own = r#""ibis": {"command":"ibis"}"#;
    let ibis = json!({"command":"ibis"});
    for (text, left) in [
        (
            "{\n  // Mine\n  IBIS, \"other\": {}\n}",
            "{\n  // Mine\n  \"other\": {}\n}",
        ),
        (
            "{\n  \"other\": {}, // Mine\n  IBIS}",
            "{\n  \"other\": {} // Mine\n  }",
        ),
        (
            "{\n  // Mine\n  IBIS,/*\n  \"off\": {},// */\n  \"other\": {}\n}",
            "{\n  // Mine\n  /*\n  \"off\": {},// */\n  \"other\": {}\n}",
        ),
        (
            "{\n  IBIS /* Keep */, \"other\": {}\n}",
            "{ /* Keep */ \"other\": {}\n}",
        ),
        (
            "{\n  \"other\": {}, // One\n  IBIS // Two\n}",
            "{\n  \"other\": {} // One\n  // Two\n}",
        ),
        ("{\n  /* Mine */\n  IBIS,\n}", "{\n  /* Mine */\n}"),
        ("{\n  IBIS ,\n}", "{}"),
        (
            "{\n  \"other\": {}, // Mine\n  IBIS,\n}",
            "{\n  \"other\": {}, // Mine\n}",
        ),
    ] {
        let file = |servers: &str| format!("{{\"context_servers\": {servers}, \"theme\": 1}}\n");
        let with = file(&text.replace("IBIS", own));
        let without = jsonc::edited(&with, "context_servers", Some(&ibis), None);
        assert_eq!(without, Ok(file(left)), "{with}");
    }
    assert!(jsonc::servers("{\"context_servers\": {,}}", "context_servers").is_err());
}

/// Copilot in VS Code reads the portable file, with every tool on.
#[test]
fn vs_code_gets_the_copilot_file_with_every_tool() {
    let home = AgentHome::new().unwrap();
    fs::create_dir_all(home.config.clone().unwrap().join("Code").join("User")).unwrap();
    let app = plan(&home, &[]).into_iter().find(|app| app.id == "vscode").unwrap();
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Connected);
    let written: Value =
        serde_json::from_str(&fs::read_to_string(home.root.join(".copilot").join("mcp-config.json")).unwrap()).unwrap();
    assert_eq!(
        written,
        json!({"mcpServers":{"ibis":{"type":"stdio","command":"ibis","args":connection_args("vscode"),"tools":["*"]}}})
    );
    assert_eq!(plan(&home, &["vscode"]).remove(0).state, AgentAppState::Connected);
}

#[test]
fn zed_connects_and_disconnects_inside_its_commented_settings() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let dir = home.dot_config("zed").unwrap();
    fs::create_dir_all(&dir).unwrap();
    let config = dir.join("settings.json");
    let other = r#""other": {"url": "https://example.invalid/mcp"}"#;
    fs::write(
        &config,
        format!("{{\n // Keep this setting\n \"context_servers\": {{ {other}, }},\n \"theme\": \"Test\",\n}}\n"),
    )
    .unwrap();
    assert_eq!(outcome(&changes(&home, "setup", &["zed"], false), "zed"), "connected");
    let connected = fs::read_to_string(&config).unwrap();
    assert!(connected.contains(other) && connected.contains("// Keep this setting"));
    assert!(
        jsonc::servers(&connected, "context_servers").unwrap()["ibis"]["args"]
            .as_array()
            .unwrap()
            .contains(&json!("zed"))
    );
    assert_eq!(outcome(&changes(&home, "remove", &["zed"], false), "zed"), "removed");
    let disconnected = fs::read_to_string(config).unwrap();
    assert!(disconnected.contains(other) && disconnected.contains("// Keep this setting"));
    assert!(
        jsonc::servers(&disconnected, "context_servers")
            .unwrap()
            .get("ibis")
            .is_none()
    );
}

/// An invented `claude` that runs `script` with only shell builtins: the
/// home's PATH holds nothing else.
#[cfg(unix)]
fn fake_claude(home: &mut Home, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = home.root.join("client-bin");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude");
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    home.program_dirs.push(dir);
}

#[cfg(unix)]
fn claude_code(home: &Home) -> SettingsAiApp {
    settings(home)
        .apps
        .into_iter()
        .find(|app| app.id == "claude-code")
        .unwrap()
}

#[cfg(unix)]
#[test]
fn a_client_cannot_echo_private_arguments_to_the_terminal_or_settings() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    fake_claude(
        &mut home,
        "printf '\\033[31minvented: no room for ibis\\033[0m\\nsecond line\\n' >&2\nexit 1",
    );
    let change = plan(&home, &["claude-code"])
        .remove(0)
        .connect(&home, true, false, false);
    assert_eq!(change.outcome, Outcome::Failed);
    assert!(change.detail.contains("didn’t succeed") && !change.detail.contains("invented: no room"));
    let action = claude_code(&home).action.unwrap();
    let shown = change_settings(&home, &home.root.join("invented-ibis-settings.json"), action.request)
        .unwrap()
        .outcome
        .unwrap();
    assert!(shown.contains("didn’t succeed"), "{shown}");
    assert!(!shown.contains("invented: no room"), "{shown}");
}

#[cfg(unix)]
#[test]
fn a_read_only_settings_file_says_so_and_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let home = AgentHome::new().unwrap();
    let path = home.root.join(".cursor").join("mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, "{}\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    let change = plan(&home, &["cursor"]).remove(0).connect(&home, true, false, false);
    assert_eq!(change.outcome, Outcome::Failed);
    assert!(
        change
            .detail
            .starts_with("the file couldn’t be written (the file is read-only)"),
        "{}",
        change.detail
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), "{}\n");
}

#[test]
fn reasons_name_the_kind_of_failure_and_never_a_path() {
    use std::io::{Error, ErrorKind};
    assert_eq!(
        because(
            &why("ai-apps-why-unwritten", &[]),
            None,
            &ErrorKind::PermissionDenied.into()
        ),
        "the file couldn’t be written (permission denied)"
    );
    assert_eq!(
        cause(None, &ErrorKind::WouldBlock.into()).as_deref(),
        Some("another program is using it")
    );
    assert_eq!(
        cause(None, &Error::from_raw_os_error(1_000_000)).as_deref(),
        Some("system error 1000000")
    );
    assert_eq!(cause(None, &Error::other("/invented/private/path")), None);
}

/// An app opened from the desktop has no user folders on its PATH, and
/// Claude Code may be a script whose interpreter is beside it.
#[cfg(unix)]
#[test]
fn claude_code_finds_the_interpreter_beside_it() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    fake_claude(&mut home, "invented-interpreter");
    let dir = home.program_dirs.last().unwrap().clone();
    let interpreter = dir.join("invented-interpreter");
    fs::copy(dir.join("claude"), &interpreter).unwrap();
    fs::write(&interpreter, "#!/bin/sh\nexit 0\n").unwrap();
    assert!(run_program(&home, "claude", &["mcp"], None).is_ok());
}

#[cfg(unix)]
const OLD_CLAUDE_ENTRY: &str =
    r#"{"command":"invented-server","args":["--invented"],"env":{"INVENTED_TOKEN":"invented-secret"}}"#;

/// Claude Code whose add always fails after its remove; `restore` is the
/// shell its add-json runs.
#[cfg(unix)]
fn failing_replacement(restore: &str) -> AgentHome {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let script = [
        r#"printf '%s\n' "$*" >> "$HOME/claude-calls""#,
        r#"case "$2" in"#,
        r#"remove) printf '{"mcpServers":{}}' > "$HOME/.claude.json" ;;"#,
        r#"add) printf 'invented: add refused\n' >&2; exit 1 ;;"#,
        &format!("add-json) {restore} ;;"),
        "esac",
    ];
    fake_claude(&mut home, &script.join("\n"));
    fs::write(
        home.root.join(".claude.json"),
        format!("{{\"mcpServers\":{{\"ibis\":{OLD_CLAUDE_ENTRY}}}}}"),
    )
    .unwrap();
    home
}

#[cfg(unix)]
fn saved_copies(home: &Home) -> Vec<PathBuf> {
    fs::read_dir(&home.root)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains(".claude.json.ibis-entry"))
        .collect()
}

#[cfg(unix)]
#[test]
fn a_failed_claude_code_replacement_puts_the_previous_entry_back() {
    let home =
        failing_replacement(r#"read -r entry; printf '{"mcpServers":{"ibis":%s}}' "$entry" > "$HOME/.claude.json""#);
    let action = claude_code(&home).action.unwrap();
    assert_eq!(action.label, "Replace Connection");
    let result = change_settings(&home, &home.root.join("invented-ibis-settings.json"), action.request).unwrap();
    let shown = result.outcome.unwrap();
    assert!(shown.contains("so Ibis put the previous one back"), "{shown}");
    assert!(
        !shown.contains("invented-secret") && !shown.contains("add refused"),
        "{shown}"
    );
    let config: Value = serde_json::from_str(&fs::read_to_string(home.root.join(".claude.json")).unwrap()).unwrap();
    assert_eq!(
        config["mcpServers"]["ibis"],
        serde_json::from_str::<Value>(OLD_CLAUDE_ENTRY).unwrap()
    );
    let claude = CLIENTS.iter().find(|client| client.id == "claude-code").unwrap();
    assert_eq!(
        fs::read_to_string(home.root.join("claude-calls")).unwrap(),
        format!(
            "mcp remove --scope user ibis\nmcp add --scope user --transport stdio ibis -- {} mcp --app-libraries --settings-client claude-code\nmcp add-json --scope user ibis -\n",
            command(claude, &home)
        ),
        "the entry goes back on standard input, never as an argument"
    );
    assert!(saved_copies(&home).is_empty(), "no copy is left once it is back");
    assert_eq!(
        claude_code(&home).status,
        crate::catalogue::say(None, "ai-apps-claude-replace", &[])
    );
}

#[cfg(unix)]
#[test]
fn a_lost_claude_code_entry_is_kept_in_a_private_copy_named_in_settings() {
    use std::os::unix::fs::PermissionsExt;
    for in_settings in [true, false] {
        let home = failing_replacement("exit 1");
        let shown = if in_settings {
            let action = claude_code(&home).action.unwrap();
            let result =
                change_settings(&home, &home.root.join("invented-ibis-settings.json"), action.request).unwrap();
            result.outcome.unwrap()
        } else {
            plan(&home, &["claude-code"])
                .remove(0)
                .connect(&home, true, false, true)
                .detail
        };
        let [copy] = <[PathBuf; 1]>::try_from(saved_copies(&home)).unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&fs::read_to_string(&copy).unwrap()).unwrap(),
            serde_json::from_str::<Value>(OLD_CLAUDE_ENTRY).unwrap()
        );
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
        let restore = format!("claude mcp add-json --scope user ibis - < {}", copy.display());
        assert!(
            shown.contains(&restore),
            "names the copy and how to add it back: {shown}"
        );
        assert!(
            !shown.contains("invented-secret") && !shown.contains("add refused"),
            "{shown}"
        );
    }
}

/// Ibis's own settings can't be written here: their folder is a file.
#[test]
fn settings_says_when_ibis_cannot_record_a_change_and_never_hides_one_it_made() {
    let home = AgentHome::new().unwrap();
    let blocked = home.root.join("invented-file");
    fs::write(&blocked, "").unwrap();
    let settings_path = blocked.join("settings.json");
    let config = home.root.join(".cursor").join("mcp.json");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    fn cursor(result: &SettingsAiResult) -> &SettingsAiApp {
        result.apps.iter().find(|app| app.id == "cursor").unwrap()
    }
    let say = |id| crate::catalogue::say(None, id, &[("app", "Cursor")]);

    assert!(!home.any_connected());
    let request = cursor(&settings(&home)).action.as_ref().unwrap().request.clone();
    assert!(request.operation == SettingsAiOperation::Connect);
    let connected = change_settings(&home, &settings_path, request).expect("the connection was made");
    assert_eq!(
        connected.outcome.as_deref(),
        Some(say("ai-apps-connected-unrecorded").as_str())
    );
    assert!(cursor(&connected).connected);
    assert!(home.any_connected());
    let written = fs::read_to_string(&config).unwrap();
    assert!(written.contains("\"cursor\""), "{written}");

    // Grants are revoked before removal, so a removal waits for the record.
    let request = cursor(&connected).action.as_ref().unwrap().request.clone();
    assert!(request.operation == SettingsAiOperation::Remove);
    let kept = change_settings(&home, &settings_path, request).unwrap();
    assert_eq!(kept.outcome.as_deref(), Some(say("ai-apps-unrecorded").as_str()));
    assert!(cursor(&kept).connected);
    assert_eq!(fs::read_to_string(&config).unwrap(), written);
}

/// A removal the app refuses leaves the grants Ibis revoked first as they were.
#[cfg(unix)]
#[test]
fn a_failed_removal_gives_the_app_its_grants_back() {
    use std::os::unix::fs::PermissionsExt;
    let home = AgentHome::new().unwrap();
    let settings_path = home.root.join("ibis").join("settings.json");
    fs::create_dir_all(settings_path.parent().unwrap()).unwrap();
    let config = home.root.join(".cursor").join("mcp.json");
    fs::create_dir_all(config.parent().unwrap()).unwrap();
    let row = |result: SettingsAiResult| result.apps.into_iter().find(|app| app.id == "cursor").unwrap();
    let grants = || {
        crate::settings::load(&settings_path)
            .cites()
            .unwrap()
            .device
            .ai_grants
            .get("cursor")
            .cloned()
    };
    let request = row(settings(&home)).action.unwrap().request;
    let connected = change_settings(&home, &settings_path, request).unwrap();
    let before = grants();
    assert!(
        before.as_ref().is_some_and(|grants| grants.search.is_some()),
        "{before:?}"
    );

    fs::set_permissions(&config, fs::Permissions::from_mode(0o444)).unwrap();
    let request = row(connected).action.unwrap().request;
    assert!(request.operation == SettingsAiOperation::Remove);
    let refused = change_settings(&home, &settings_path, request).unwrap();
    let said = refused.outcome.clone().unwrap();
    assert!(said.contains("the file is read-only"), "{said}");
    assert!(row(refused).connected);
    assert_eq!(grants(), before);
}

/// A connection left in another copy of the app, such as an old `Ibis Nightly.app`,
/// still runs, but Repair points it at the app running now.
#[test]
fn a_connection_into_another_app_copy_is_repaired_to_this_one() {
    let mut home = AgentHome::new().unwrap();
    let make = |bundle: &str| {
        let command = home.root.join(bundle).join("Contents/MacOS/ibis");
        fs::create_dir_all(command.parent().unwrap()).unwrap();
        fs::write(&command, "invented command").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&command, fs::Permissions::from_mode(0o755)).unwrap();
        }
        command
    };
    let old = make("Ibis Nightly.app");
    let current = make("Ibis.app");
    home.ibis = Some(IbisCommand::Installed(current.clone()));
    let path = absolute_settings(&home, "claude-desktop", old.to_str().unwrap());
    let app = plan(&home, &["claude-desktop"]).remove(0);
    assert_eq!(app.state, AgentAppState::Stale);
    assert_eq!(app.connect(&home, true, false, false).outcome, Outcome::Replaced);
    let written: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["mcpServers"]["ibis"]["command"], current.to_str().unwrap());
    assert_eq!(
        plan(&home, &["claude-desktop"]).remove(0).state,
        AgentAppState::Connected
    );
}

/// Nix runs Ibis from a store path that a later update removes, so AI apps
/// get the profile link that follows updates, even when PATH lacks it.
#[cfg(unix)]
#[test]
fn a_nix_install_connects_through_its_profile_not_the_store() {
    assert!(!durable(Path::new("/nix/store/abc-ibis-0.4.0/libexec/ibis/ibis")));
    let mut home = AgentHome::new().unwrap();
    let store = home.root.join("store-ibis");
    fs::write(&store, "").unwrap();
    let profile = home.root.join("profile-bin");
    fs::create_dir(&profile).unwrap();
    std::os::unix::fs::symlink(&store, profile.join(COMMAND)).unwrap();
    assert_eq!(
        home.installed_command(store.clone()),
        IbisCommand::Installed(store.clone())
    );
    home.program_dirs.push(profile.clone());
    assert_eq!(
        home.installed_command(store),
        IbisCommand::Installed(profile.join(COMMAND))
    );
}

#[test]
fn claude_config_dir_controls_settings_and_plugins() {
    let mut home = AgentHome::new().unwrap();
    let client = CLIENTS.iter().find(|client| client.id == "claude-code").unwrap();
    let Store::Program { file, .. } = client.store else {
        unreachable!()
    };
    assert_eq!(file(&home), home.root.join(".claude.json"));
    for folder in ["Other account", "海", "<i>Vale</i>", r#"<span class="nocase">X</span>"#] {
        let dir = home.root.join(folder);
        home.claude_config_dir = Some(dir.clone());
        assert_eq!(file(&home), dir.join(".claude.json"));
        if !folder.contains('<') {
            fs::create_dir_all(dir.join("plugins")).unwrap();
            fs::write(
                dir.join("plugins/installed_plugins.json"),
                r#"{"plugins":{"ibis@invented":[]}}"#,
            )
            .unwrap();
            assert!(plugin_installed(&home));
        }
    }
}

/// Every reason an app can't be connected is shown in Settings.
#[test]
fn settings_shows_no_text_that_skipped_the_catalogue() {
    crate::catalogue::accent();
    crate::resting::wake();
    let mut shown = Vec::new();
    for text in [
        "not json",
        "{} // note",
        r#"{"mcpServers":[]}"#,
        r#"{"mcpServers":{},"mcpServers":{}}"#,
    ] {
        let home = AgentHome::new().unwrap();
        for id in ["claude-desktop", "cursor", "zed"] {
            let client = CLIENTS.iter().find(|client| client.id == id).unwrap();
            let path = client.location(&home).unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
        }
        let reasons: Vec<_> = plan(&home, &[])
            .iter()
            .map(|app| settings_app(&home, app).status)
            .collect();
        shown.push(json!(reasons));
    }
    let skipped = crate::catalogue::unspoken(&json!(shown), &[]);
    assert!(skipped.is_empty(), "not in the catalogue: {skipped:#?}");
}
