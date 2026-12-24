//! A test build started without a test profile leaves the person's own Ibis
//! alone. This once went wrong: such builds opened the real library.
use std::{path::Path, process::Command};

/// This build as someone starts it by hand: their own home and no test profile.
/// The folders it would use are empty stand-ins, so a broken guard changes
/// nothing of theirs. A Mac has no setting for those folders, so there the
/// system itself blocks writing to the home.
fn started_by_hand(stand_in: &Path) -> Command {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/sandbox-exec");
        let rule = "(version 1)(allow default)(deny file-write* (subpath (param \"HOME\")))";
        command
            .arg("-D")
            .arg(format!("HOME={}", std::env::home_dir().unwrap().display()))
            .args(["-p", rule, env!("CARGO_BIN_EXE_ibis")]);
        command
    } else {
        Command::new(env!("CARGO_BIN_EXE_ibis"))
    };
    for name in [
        "IBIS_CONFIG_DIR",
        "IBIS_TEST_PROFILE",
        "IBIS_TEST_ROOT",
        "IBIS_OWN_LIBRARY",
    ] {
        command.env_remove(name);
    }
    for name in [
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "CODEX_HOME",
    ] {
        command.env(name, stand_in);
    }
    command
}

#[test]
fn without_a_test_profile_nothing_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let stand_in = folder.path().join("person");
    std::fs::create_dir(&stand_in).unwrap();

    for arguments in [
        &["settings", "set", "online_actions", "false"][..],
        &["projects", "create", "Invented", "--format", "pandoc"],
        &["agents", "setup", "--client", "codex", "--yes"],
    ] {
        let output = started_by_hand(&stand_in).args(arguments).output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout) + String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && said.contains("test build"),
            "{arguments:?} said {said}"
        );
        let written: Vec<_> = std::fs::read_dir(&stand_in)
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        assert!(written.is_empty(), "{arguments:?} wrote {written:?}");
    }
}
