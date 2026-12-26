//! A test build started without a test profile leaves the person's own Ibis
//! alone. This once went wrong: such builds opened the real library.
use ibis_engine::{settings::PROFILE, test_support::TestHome};
use std::{fs, path::Path, process::Command};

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

const ORIGINAL: &[u8] = br#"{"schema_version":2,"show_tips":true}"#;

fn edit(home: &TestHome) -> Command {
    let mut command = home.command(env!("CARGO_BIN_EXE_ibis"));
    command
        .env_remove("IBIS_TEST_ROOT")
        .env_remove("IBIS_OWN_LIBRARY")
        .args(["settings", "set", "show_tips", "false"]);
    command
}

fn refused(command: &mut Command, settings: &Path) {
    let output = command.output().unwrap();
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && message.contains("IBIS_CONFIG_DIR") && message.contains(".ibis-test-profile"),
        "{message}"
    );
    assert_eq!(fs::read(settings).unwrap(), ORIGINAL);
    assert_eq!(fs::read_dir(settings.parent().unwrap()).unwrap().count(), 1);
}

fn edited(command: &mut Command, settings: &Path) {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(settings).unwrap()).unwrap();
    assert_eq!(saved["show_tips"], false);
}

#[test]
fn ordinary_and_custom_personal_settings_are_untouched() {
    for custom in [false, true] {
        let home = TestHome::new().unwrap();
        let root = home.path().join(if custom {
            "my-profile"
        } else if cfg!(target_os = "macos") {
            "Library/Application Support"
        } else if cfg!(windows) {
            "AppData/Roaming"
        } else {
            ".config"
        });
        let settings = root.join(PROFILE).join("settings.json");
        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(&settings, ORIGINAL).unwrap();
        let mut command = edit(&home);
        if custom {
            command.env("IBIS_CONFIG_DIR", &root);
        } else {
            command
                .env_remove("IBIS_CONFIG_DIR")
                .env("APPDATA", &root)
                .env("XDG_CONFIG_HOME", &root);
        }
        refused(&mut command, &settings);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        if custom {
            edited(command.env("IBIS_OWN_LIBRARY", "1"), &settings);
        }
    }
}

#[test]
fn marked_settings_can_be_edited() {
    let home = TestHome::new().unwrap();
    let settings = home.config_dir().join(PROFILE).join("settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(&settings, ORIGINAL).unwrap();
    edited(&mut edit(&home), &settings);
    edited(&mut edit(&home), &settings);
}

#[test]
fn an_empty_profile_is_refused_and_the_app_never_marks_it() {
    let home = TestHome::new().unwrap();
    let root = home.path().join("empty");
    fs::create_dir(&root).unwrap();
    let output = edit(&home).env("IBIS_CONFIG_DIR", &root).output().unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(".ibis-test-profile"));
    assert!(fs::read_dir(root).unwrap().next().is_none());
}

fn linked_settings(symbolic: bool) {
    let home = TestHome::new().unwrap();
    let outside = home.path().join("personal.json");
    fs::write(&outside, ORIGINAL).unwrap();
    let settings = home.config_dir().join(PROFILE).join("settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    if symbolic {
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &settings).unwrap();
        #[cfg(windows)]
        if let Err(error) = std::os::windows::fs::symlink_file(&outside, &settings) {
            if error.kind() == std::io::ErrorKind::PermissionDenied || error.raw_os_error() == Some(1314) {
                eprintln!("Skipped: Windows requires Developer Mode or permission to create symbolic links.");
                return;
            }
            panic!("Could not link the invented settings: {error}");
        }
    } else {
        fs::hard_link(&outside, &settings).unwrap();
    }
    refused(&mut edit(&home), &settings);
    assert_eq!(fs::symlink_metadata(&settings).unwrap().is_symlink(), symbolic);
    assert_eq!(fs::read_dir(home.config_dir()).unwrap().count(), 2);
    assert_eq!(fs::read(&outside).unwrap(), ORIGINAL);
}

#[test]
fn a_hard_link_cannot_lend_a_marked_profile_personal_settings() {
    linked_settings(false);
}

#[test]
fn a_symlink_cannot_lend_a_marked_profile_personal_settings() {
    linked_settings(true);
}
