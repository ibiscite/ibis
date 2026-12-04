use super::*;
use ibis_core::destination::System;

fn mac(id: &str) -> AppId {
    AppId {
        system: System::Macos,
        id: id.into(),
    }
}

fn word() -> AppId {
    mac("com.microsoft.word")
}

fn grants_in(directory: &tempfile::TempDir) -> Grants {
    Grants::beside(&directory.path().join("settings.json"))
}

#[test]
fn the_plugin_note_shows_once_per_app_and_survives_a_restart() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    assert!(grants.take_plugin_note(&word()));
    assert!(!grants.take_plugin_note(&word()));
    assert!(grants.take_plugin_note(&mac("com.apple.iwork.pages")), "per app");
    assert!(!grants_in(&directory).take_plugin_note(&word()));
    Ok(())
}

#[test]
fn a_copy_only_rule_can_be_set_and_removed() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let app = mac("org.example.writer");
    let grants = grants_in(&directory);
    assert_eq!(grants.copy_only(&app), Ok(false));
    grants.set_copy_only(&app, true)?;
    let reopened = grants_in(&directory);
    assert_eq!(reopened.copy_only(&app), Ok(true));
    assert_eq!(reopened.copy_only_apps(System::Macos)?, std::slice::from_ref(&app.id));
    reopened.set_copy_only(&app, false)?;
    assert_eq!(grants.copy_only(&app), Ok(false));
    assert!(grants.copy_only_apps(System::Macos)?.is_empty());
    Ok(())
}

#[test]
fn ineligible_apps_need_no_rule() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    assert!(grants.set_copy_only(&mac("com.apple.terminal"), true).is_err());
    assert!(grants.copy_only_apps(System::Macos)?.is_empty());
    Ok(())
}

#[test]
fn filling_the_store_keeps_existing_copy_only_rules() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    for n in 0..MAX_APPS {
        grants.set_copy_only(&mac(&format!("org.example.app{n}")), true)?;
    }
    assert!(grants.set_copy_only(&mac("org.example.extra"), true).is_err());
    assert_eq!(grants.copy_only(&mac("org.example.app0")), Ok(true));
    let file: serde_json::Value = serde_json::from_str(&fs::read_to_string(directory.path().join("apps.json"))?)?;
    assert_eq!(
        file["apps"][0],
        serde_json::json!({
            "app": { "system": "macos", "id": "org.example.app0" }, "copy_only": true
        })
    );
    Ok(())
}

/// The file is the only copy: one process's choice is seen by the next answer
/// in another, and neither overwrites the other's apps.
#[test]
fn two_owners_of_one_file_keep_each_others_choices() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let (app, daemon) = (grants_in(&directory), grants_in(&directory));
    app.set_copy_only(&mac("org.example.one"), true)?;
    daemon.set_copy_only(&mac("org.example.two"), true)?;
    assert_eq!(daemon.copy_only(&mac("org.example.one")), Ok(true));
    assert_eq!(app.copy_only(&mac("org.example.two")), Ok(true));
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let grants = grants_in(&directory);
            std::thread::spawn(move || grants.set_copy_only(&mac(&format!("org.example.many{n}")), true))
        })
        .collect();
    for thread in threads {
        thread.join().map_err(|_| io::Error::other("a writer panicked"))??;
    }
    for n in 0..8 {
        assert_eq!(app.copy_only(&mac(&format!("org.example.many{n}"))), Ok(true));
    }
    Ok(())
}

#[test]
fn an_unreadable_file_grants_nothing_until_each_app_is_chosen_again() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let grants = grants_in(&directory);
    let app = mac("org.example.writer");
    grants.set_copy_only(&app, true)?;
    fs::write(&path, "not json")?;
    assert_eq!(grants.copy_only(&app), Err(CopyReason::PasteUnavailable));
    assert!(!grants.take_plugin_note(&word()));
    grants.set_copy_only(&app, false)?;
    assert_eq!(grants.copy_only(&app), Ok(false));
    // Another app still needs its own answer.
    assert_eq!(
        grants.copy_only(&mac("org.example.other")),
        Err(CopyReason::PasteUnavailable)
    );
    Ok(())
}

#[test]
fn a_failed_or_oversized_save_keeps_the_previous_durable_choice() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let grants = grants_in(&directory);
    let browser = mac("example.browser");
    grants.set_copy_only(&browser, true)?;
    let before = fs::read(&path)?;
    assert!(
        grants
            .set_copy_only(&mac(&"x".repeat(MAX_BYTES as usize)), true)
            .is_err()
    );
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(grants.copy_only(&browser), Ok(true));
    // A directory at the destination refuses the replacement and grants nothing.
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(grants.set_copy_only(&browser, false).is_err());
    assert_eq!(grants.copy_only(&browser), Err(CopyReason::PasteUnavailable));
    Ok(())
}

#[test]
fn a_read_only_file_refuses_changes_and_keeps_its_choice() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let grants = grants_in(&directory);
    grants.set_copy_only(&word(), false)?;
    let mut permissions = fs::metadata(&path)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions)?;
    let before = fs::read(&path)?;
    assert_eq!(
        grants.set_copy_only(&word(), true).err().map(|error| error.kind()),
        Some(io::ErrorKind::PermissionDenied)
    );
    assert_eq!(grants.copy_only(&word()), Ok(false));
    assert_eq!(fs::read(&path)?, before);
    Ok(())
}

#[cfg(unix)]
#[test]
fn an_existing_temporary_symlink_is_never_truncated() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let occupied = directory.path().join("occupied");
    fs::write(&occupied, "synthetic existing data")?;
    std::os::unix::fs::symlink(&occupied, path.with_extension("json.tmp-1"))?;
    grants_in(&directory).set_copy_only(&mac("example.browser"), true)?;
    assert_eq!(fs::read_to_string(occupied)?, "synthetic existing data");
    Ok(())
}

#[test]
fn a_store_that_disappears_never_turns_copy_only_into_a_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    // A new profile has no store yet: Word pastes by default.
    assert_eq!(grants.copy_only(&word()), Ok(false));
    grants.set_copy_only(&word(), true)?;
    fs::remove_file(directory.path().join("apps.json"))?;
    // The lost store may have said Copy only, so nothing pastes unasked.
    assert_eq!(grants.copy_only(&word()), Err(CopyReason::PasteUnavailable));
    grants.set_copy_only(&word(), true)?;
    assert_eq!(grants.copy_only(&word()), Ok(true));
    assert_eq!(
        grants.copy_only(&mac("com.apple.iwork.pages")),
        Err(CopyReason::PasteUnavailable),
        "every other app is asked again"
    );
    Ok(())
}

#[test]
fn a_choice_the_reader_would_refuse_is_never_written() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    let unlisted = mac("org.example.writer");
    grants.set_copy_only(&unlisted, true)?;
    assert!(grants.set_copy_only(&mac("bad\nid"), true).is_err());
    assert!(!grants.take_plugin_note(&mac("")));
    assert_eq!(grants.copy_only(&unlisted), Ok(true), "the file still reads");
    Ok(())
}

#[test]
fn a_change_waits_a_bounded_time_for_another_process() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    grants.set_copy_only(&word(), true)?;
    // Another process holds the lock and never lets go, as a suspended one would.
    let held = open_private(&directory.path().join("apps.json.lock"))?;
    held.lock()?;
    let started = std::time::Instant::now();
    let refused = grants.set_copy_only(&word(), false);
    assert_eq!(refused.map_err(|error| error.kind()), Err(io::ErrorKind::WouldBlock));
    assert!(started.elapsed() < LOCK_WAIT * 2);
    assert_eq!(grants.copy_only(&word()), Ok(true), "reads never wait");
    drop(held);
    grants.set_copy_only(&word(), false)?;
    assert_eq!(grants.copy_only(&word()), Ok(false));
    Ok(())
}
