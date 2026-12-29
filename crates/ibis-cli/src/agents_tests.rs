use super::*;
use ibis_engine::test_support::AgentHome;
use serde_json::Value;
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;

fn run(home: &Home, args: &[&str], answers: &str, interactive: bool) -> (Result<DispatchResult, Failure>, String) {
    let matches = command()
        .try_get_matches_from(std::iter::once("agents").chain(args.iter().copied()))
        .unwrap();
    let mut errors = vec![];
    let result = run_in(
        home,
        &matches,
        &mut Cursor::new(answers.as_bytes()),
        &mut errors,
        interactive,
        || Ok(home.root.join("settings.json")),
    );
    (result, String::from_utf8(errors).unwrap())
}

fn outcome(result: &DispatchResult, id: &str) -> String {
    result.data["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|app| app["id"] == id)
        .map(|app| app["outcome"].as_str().unwrap().to_owned())
        .unwrap_or_default()
}

#[test]
fn status_and_dry_run_keep_the_terminal_and_json_report_bytes() {
    let mut home = AgentHome::new().unwrap();
    known_command(&mut home);
    let (status, questions) = run(&home, &["status", "--client", "cursor"], "", false);
    let status = status.ok().unwrap();
    assert_eq!(questions, "");
    assert_eq!(status.exit_code, ExitCode::Ok);
    assert_eq!(status.text.unwrap(), "Cursor not connected: run: ibis agents setup");
    assert_eq!(
        serde_json::to_string(&status.data).unwrap(),
        r#"{"action":"status","apps":[{"detail":"run: ibis agents setup","id":"cursor","name":"Cursor","outcome":"not-connected"}],"dry_run":false,"ibis_on_path":true,"server":{"args":["mcp","--app-libraries"],"command":"ibis"}}"#
    );
    let (preview, questions) = run(&home, &["setup", "--dry-run", "--client", "cursor"], "", false);
    let preview = preview.ok().unwrap();
    assert_eq!(questions, "");
    assert_eq!(preview.exit_code, ExitCode::Ok);
    // The plan says where and what it would write.
    let file = home.root.join(".cursor").join("mcp.json");
    let shown = format!(
        "in {}, under \"mcpServers\": \"ibis\": {{\"type\":\"stdio\",\"command\":\"ibis\",\"args\":[\"mcp\",\"--app-libraries\",\"--settings-client\",\"cursor\"]}}",
        file.display()
    );
    assert_eq!(
        preview.text.unwrap(),
        format!("Cursor would connect: {shown}\n\nNothing was changed (--dry-run).")
    );
    assert_eq!(preview.data["apps"][0]["detail"], shown.as_str());
    assert_eq!(preview.data["apps"][0]["outcome"], "would-connect");
}

#[test]
fn a_different_ibis_entry_is_shown_and_replaced_only_on_a_yes() {
    let home = AgentHome::new().unwrap();
    let path = home.root.join(".cursor").join("mcp.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let own = r#"{"mcpServers":{"ibis":{"command":"ibis","args":["mcp","--file","invented.bib"]}}}"#;
    fs::write(&path, own).unwrap();
    let (result, _) = run(&home, &["setup", "--yes"], "", false);
    let result = result.ok().unwrap();
    assert_eq!(outcome(&result, "cursor"), "kept");
    assert!(!result.text.unwrap().contains("invented.bib"));
    assert_eq!(result.exit_code, ExitCode::Findings);
    assert_eq!(fs::read_to_string(&path).unwrap(), own);
    // Asked in a terminal, a no keeps it and a yes replaces it, after
    // showing what would be written where.
    let (_, asked) = run(&home, &["setup"], "y\nn\n", true);
    assert!(asked.contains("has a different ibis entry"), "{asked}");
    assert!(asked.starts_with(&format!("Cursor: in {}", path.display())), "{asked}");
    assert_eq!(fs::read_to_string(&path).unwrap(), own);
    let (result, _) = run(&home, &["setup"], "y\ny\n", true);
    assert_eq!(outcome(&result.ok().unwrap(), "cursor"), "replaced");
    let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        value["mcpServers"]["ibis"],
        json!({"type": "stdio", "command": "ibis", "args": ["mcp", "--app-libraries", "--settings-client", "cursor"]})
    );
    // A live MCP client must lose its grants before the config disappears.
    let settings = home.root.join("settings.json");
    fs::write(&settings, "{").unwrap();
    let (blocked, _) = run(&home, &["remove", "--yes"], "", false);
    assert_eq!(outcome(&blocked.ok().unwrap(), "cursor"), "failed");
    assert_eq!(
        serde_json::from_str::<Value>(&fs::read_to_string(&path).unwrap()).unwrap(),
        value
    );
    fs::write(&settings, "{}").unwrap();
    let (removed, _) = run(&home, &["remove", "--yes"], "", false);
    assert_eq!(outcome(&removed.ok().unwrap(), "cursor"), "removed");
    use ibis_engine::settings::agent_access::{self, Block};
    assert_eq!(
        agent_access::blocked(&settings, Some("cursor")),
        Some(Block::Disconnected)
    );
    // Removal leaves an entry setup did not write.
    fs::write(&path, own).unwrap();
    let (removed, _) = run(&home, &["remove", "--yes"], "", false);
    assert_eq!(outcome(&removed.ok().unwrap(), "cursor"), "kept");
    assert_eq!(fs::read_to_string(&path).unwrap(), own);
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
    home.ibis = Some(ibis_engine::agent_apps::IbisCommand::Installed(command.clone()));
    command
}
