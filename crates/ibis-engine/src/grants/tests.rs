use super::*;
use crate::test_support::choose_delivery;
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

/// An invented program location digest, as the desktop's capture makes one.
fn identity(seed: char) -> Option<String> {
    Some(seed.to_string().repeat(64))
}

fn grants_in(directory: &tempfile::TempDir) -> Grants {
    Grants::beside(&directory.path().join("settings.json"))
}

#[test]
fn another_executable_with_the_same_basename_does_not_inherit_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    let first = AppId {
        system: System::Windows,
        id: r"C:\Invented\Writer\editor.exe".into(),
    };
    let other = AppId {
        system: System::Windows,
        id: r"C:\Invented\Viewer\editor.exe".into(),
    };
    choose_delivery(&grants, &first, AppPaste::Paste, identity('a').as_deref())?;
    assert_eq!(
        grants.paste_for(&first, identity('a').as_deref()),
        Ok(Some(AppPaste::Paste))
    );
    // Both normalize to `editor.exe`; only the program's own identity differs.
    assert_eq!(grants.paste_for(&other, identity('b').as_deref()), Ok(None));
    Ok(())
}

#[test]
fn a_reused_mac_bundle_id_or_missing_identity_requires_new_approval() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let app = mac("org.example.writer");
    let grants = grants_in(&directory);
    assert!(choose_delivery(&grants, &app, AppPaste::Paste, None).is_err());
    choose_delivery(&grants, &app, AppPaste::Paste, identity('a').as_deref())?;
    let reopened = grants_in(&directory);
    assert_eq!(
        reopened.paste_for(&app, identity('a').as_deref()),
        Ok(Some(AppPaste::Paste))
    );
    assert_eq!(reopened.paste_for(&app, identity('b').as_deref()), Ok(None));
    assert_eq!(reopened.paste_for(&app, None), Ok(None));
    Ok(())
}

#[test]
fn no_refused_app_can_be_approved() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    for entry in ibis_core::destination::APPS
        .iter()
        .filter(|entry| entry.safety != PasteSafety::Normal)
    {
        let app = AppId {
            system: entry.system,
            id: entry.id.into(),
        };
        assert!(
            choose_delivery(&grants, &app, AppPaste::Paste, identity('a').as_deref()).is_err(),
            "{}",
            entry.name
        );
        assert!(!matches!(grants.paste_for(&app, identity('a').as_deref()), Ok(Some(_))));
    }
    Ok(())
}

#[test]
fn a_full_store_keeps_explicit_choices_and_evicts_discovered_apps() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    let observed = mac("org.example.observed");
    let added = mac("org.example.added");
    for n in 0..MAX_APPS - 1 {
        choose_delivery(&grants, &mac(&format!("org.example.app{n}")), AppPaste::CopyOnly, None)?;
    }
    grants.remember(&observed, None, None);
    choose_delivery(&grants, &added, AppPaste::Paste, identity('a').as_deref())?;
    assert_eq!(
        grants.paste_for(&mac("org.example.app0"), None),
        Ok(Some(AppPaste::CopyOnly))
    );
    assert_eq!(
        grants.paste_for(&added, identity('a').as_deref()),
        Ok(Some(AppPaste::Paste))
    );
    let apps = grants.delivery_apps(System::Macos)?;
    assert_eq!(apps.len(), MAX_APPS);
    assert!(!apps.iter().any(|row| row.app == observed.id));
    assert_eq!(
        choose_delivery(&grants, &observed, AppPaste::CopyOnly, None)
            .unwrap_err()
            .kind(),
        io::ErrorKind::NotFound
    );
    Ok(())
}

#[test]
fn delivery_rows_use_the_captured_app_name_or_a_readable_label() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    let captured = mac("org.example.app-173");
    grants.remember(&captured, None, Some("Invented Writer"));
    grants.edit_delivery(&captured, Some(AppPaste::CopyOnly))?;
    let fallback = mac("org.example.example-notes");
    grants.remember(&fallback, None, Some(&fallback.id));
    let apps = grants_in(&directory).delivery_apps(System::Macos)?;
    assert_eq!(
        apps.iter().map(|app| app.name.as_str()).collect::<Vec<_>>(),
        ["Example Notes", "Invented Writer"]
    );
    Ok(())
}

#[test]
fn cited_uses_the_captured_desktop_name_without_offering_paste_on_linux() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let app = AppId {
        system: System::Linux,
        id: "org.example.WritingDesk".into(),
    };
    grants_in(&directory).remember(&app, None, Some("Writing Desk"));
    let grants = grants_in(&directory);
    assert_eq!(grants.app_name(&app), "Writing Desk");
    assert!(grants.delivery_apps(System::Linux)?.is_empty());
    assert_eq!(grants.paste_for(&app, None), Ok(None));
    Ok(())
}

#[test]
fn an_app_is_named_as_people_know_it_never_by_its_id() {
    let directory = tempfile::tempdir().unwrap();
    let grants = grants_in(&directory);
    let windows = |id: &str| AppId {
        system: System::Windows,
        id: id.into(),
    };
    assert_eq!(grants.app_name(&windows(r"C:\Invented\Claude\claude.exe")), "Claude");
    assert_eq!(grants.app_name(&word()), "Microsoft Word");
    let captured = mac("org.example.app-173");
    grants.remember(&captured, None, Some("Invented Writer"));
    assert_eq!(grants.app_name(&captured), "Invented Writer");
}

/// The file is the only copy: one process's choice is seen by the next answer
/// in another, and neither overwrites the other's apps.
#[test]
fn two_owners_of_one_file_keep_each_others_choices() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let (app, daemon) = (grants_in(&directory), grants_in(&directory));
    choose_delivery(&app, &mac("org.example.one"), AppPaste::CopyOnly, None)?;
    choose_delivery(
        &daemon,
        &mac("org.example.two"),
        AppPaste::Paste,
        identity('c').as_deref(),
    )?;
    assert_eq!(
        daemon.paste_for(&mac("org.example.one"), None),
        Ok(Some(AppPaste::CopyOnly))
    );
    assert_eq!(
        app.paste_for(&mac("org.example.two"), identity('c').as_deref()),
        Ok(Some(AppPaste::Paste))
    );
    let threads: Vec<_> = (0..8)
        .map(|n| {
            let grants = grants_in(&directory);
            std::thread::spawn(move || {
                choose_delivery(&grants, &mac(&format!("org.example.many{n}")), AppPaste::CopyOnly, None)
            })
        })
        .collect();
    for thread in threads {
        thread.join().map_err(|_| io::Error::other("a writer panicked"))??;
    }
    for n in 0..8 {
        assert_eq!(
            app.paste_for(&mac(&format!("org.example.many{n}")), None),
            Ok(Some(AppPaste::CopyOnly))
        );
    }
    Ok(())
}

#[test]
fn an_unreadable_file_grants_nothing_until_each_app_is_chosen_again() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let grants = grants_in(&directory);
    let app = mac("org.example.writer");
    choose_delivery(&grants, &app, AppPaste::CopyOnly, None)?;
    fs::write(&path, "not json")?;
    assert_eq!(grants.paste_for(&app, None), Err(CopyReason::PasteUnavailable));
    grants.remember(&app, identity('a').as_deref(), None);
    assert_eq!(
        grants.paste_for(&app, identity('a').as_deref()),
        Err(CopyReason::PasteUnavailable)
    );
    assert_eq!(grants.delivery_apps(System::Macos)?[0].choice, AppPaste::CopyOnly);
    grants.edit_delivery(&app, Some(AppPaste::Paste))?;
    assert_eq!(
        grants.paste_for(&app, identity('a').as_deref()),
        Ok(Some(AppPaste::Paste))
    );
    // Another app still needs its own answer.
    assert_eq!(
        grants.paste_for(&mac("org.example.other"), None),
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
    choose_delivery(&grants, &browser, AppPaste::CopyOnly, None)?;
    let before = fs::read(&path)?;
    assert!(choose_delivery(&grants, &mac(&"x".repeat(MAX_BYTES as usize)), AppPaste::CopyOnly, None).is_err());
    assert_eq!(fs::read(&path)?, before);
    assert_eq!(grants.paste_for(&browser, None), Ok(Some(AppPaste::CopyOnly)));
    // A directory at the destination refuses the replacement and grants nothing.
    fs::remove_file(&path)?;
    fs::create_dir(&path)?;
    assert!(choose_delivery(&grants, &browser, AppPaste::Paste, identity('a').as_deref()).is_err());
    assert_eq!(grants.paste_for(&browser, None), Err(CopyReason::PasteUnavailable));
    Ok(())
}

#[test]
fn a_read_only_file_refuses_changes_and_keeps_its_choice() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("apps.json");
    let grants = grants_in(&directory);
    choose_delivery(&grants, &word(), AppPaste::Paste, None)?;
    let mut permissions = fs::metadata(&path)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions)?;
    let before = fs::read(&path)?;
    assert_eq!(
        choose_delivery(&grants, &word(), AppPaste::CopyOnly, None)
            .err()
            .map(|error| error.kind()),
        Some(io::ErrorKind::PermissionDenied)
    );
    assert_eq!(grants.paste_for(&word(), None), Ok(Some(AppPaste::Paste)));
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
    choose_delivery(
        &grants_in(&directory),
        &mac("example.browser"),
        AppPaste::CopyOnly,
        None,
    )?;
    assert_eq!(fs::read_to_string(occupied)?, "synthetic existing data");
    Ok(())
}

#[test]
fn a_store_that_disappears_never_turns_copy_only_into_a_paste() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    // A new profile has no store yet: Word pastes by default.
    assert_eq!(grants.paste_for(&word(), None), Ok(None));
    choose_delivery(&grants, &word(), AppPaste::CopyOnly, None)?;
    fs::remove_file(directory.path().join("apps.json"))?;
    // The lost store may have said Copy only, so nothing pastes unasked.
    assert_eq!(grants.paste_for(&word(), None), Err(CopyReason::PasteUnavailable));
    choose_delivery(&grants, &word(), AppPaste::CopyOnly, None)?;
    assert_eq!(grants.paste_for(&word(), None), Ok(Some(AppPaste::CopyOnly)));
    assert_eq!(
        grants.paste_for(&mac("com.apple.iwork.pages"), None),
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
    choose_delivery(&grants, &unlisted, AppPaste::CopyOnly, None)?;
    for bad in ["short", &"g".repeat(64), &"a".repeat(65)] {
        let refused = choose_delivery(&grants, &unlisted, AppPaste::Paste, Some(bad));
        assert_eq!(
            refused.map_err(|error| error.kind()),
            Err(io::ErrorKind::PermissionDenied),
            "{bad}"
        );
    }
    assert!(choose_delivery(&grants, &mac("bad\nid"), AppPaste::CopyOnly, None).is_err());
    assert_eq!(
        grants.paste_for(&unlisted, None),
        Ok(Some(AppPaste::CopyOnly)),
        "the file still reads"
    );
    Ok(())
}

#[test]
fn a_change_waits_a_bounded_time_for_another_process() -> io::Result<()> {
    let directory = tempfile::tempdir()?;
    let grants = grants_in(&directory);
    choose_delivery(&grants, &word(), AppPaste::CopyOnly, None)?;
    // Another process holds the lock and never lets go, as a suspended one would.
    let held = open_private(&directory.path().join("apps.json.lock"))?;
    held.lock()?;
    let started = std::time::Instant::now();
    let refused = choose_delivery(&grants, &word(), AppPaste::Paste, None);
    assert_eq!(refused.map_err(|error| error.kind()), Err(io::ErrorKind::WouldBlock));
    assert!(started.elapsed() < LOCK_WAIT * 2);
    assert_eq!(
        grants.paste_for(&word(), None),
        Ok(Some(AppPaste::CopyOnly)),
        "reads never wait"
    );
    drop(held);
    choose_delivery(&grants, &word(), AppPaste::Paste, None)?;
    assert_eq!(grants.paste_for(&word(), None), Ok(Some(AppPaste::Paste)));
    Ok(())
}
