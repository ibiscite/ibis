use ibis_core::contract::OutputSpec;
use ibis_core::contract::settings::TextSize;
use ibis_engine::settings::{self, Settings, writings};

use crate::support::settings as fixture;
fn output() -> OutputSpec {
    OutputSpec::Key {
        syntax: "pandoc".into(),
        command: None,
    }
}

#[test]
fn invalid_or_duplicate_names_leave_all_definitions_unchanged() {
    let mut settings = Settings::default();
    writings::create(&mut settings, "Atlas".into(), output(), None).unwrap();
    let before = settings.clone();
    for name in ["ATLAS", "", "   ", "Atlas\nChapter", "Atlas\u{202e}Chapter"] {
        assert!(writings::create(&mut settings, name.into(), output(), None).is_err());
        assert_eq!(settings, before);
    }
    assert!(
        writings::create(
            &mut settings,
            "Bad format".into(),
            OutputSpec::Csl {
                style: "invented-unavailable-style".into()
            },
            None
        )
        .is_err()
    );
    assert_eq!(settings, before);
}

#[test]
fn another_process_that_keeps_the_lock_is_not_waited_for_and_retry_preserves_its_changes() {
    use std::io::{BufRead, Read};
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;
    const CHILD: &str = "IBIS_SETTINGS_EXTERNAL_WRITER";
    if let Some(path) = std::env::var_os(CHILD) {
        let lock = std::fs::OpenOptions::new().read(true).write(true).open(path).unwrap();
        lock.try_lock().unwrap();
        // The serial test harness writes its progress prefix to stdout.
        eprintln!("ibis-writer-ready");
        std::io::stdin().read_to_end(&mut Vec::new()).unwrap();
        return;
    }
    struct Running(Child);
    impl Drop for Running {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let (_directory, path) = fixture::file();
    fixture::edit(&path, |s| {
        s.portable.recent_citations = Some(false);
    })
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    let mut child = Running(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "writings_settings::another_process_that_keeps_the_lock_is_not_waited_for_and_retry_preserves_its_changes",
                "--nocapture",
            ])
            .env(CHILD, path.with_extension("json.lock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let child_output = child.0.stderr.take().unwrap();
    let (ready, waiting) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(child_output).lines().map_while(Result::ok) {
            if line == "ibis-writer-ready" {
                ready.send(()).unwrap();
            }
        }
    });
    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
    let (finished, result) = std::sync::mpsc::channel();
    let saving = path.clone();
    let save = std::thread::spawn(move || {
        finished
            .send(
                ibis_engine::settings::Owner::open(saving.clone())
                    .change(|current| {
                        *current = Settings::default();
                        Ok::<_, ibis_engine::settings::SettingsError>(())
                    })
                    .map(|_| ()),
            )
            .unwrap();
    });
    // The child still holds the lock: waiting for it without an end cannot pass.
    let error = result.recv_timeout(Duration::from_secs(5)).unwrap().unwrap_err();
    save.join().unwrap();
    assert!(matches!(error, settings::SettingsError::Busy));
    assert_eq!(
        ibis_engine::settings_backup::settings_problem(&error).as_str(),
        "settings are being saved by another Ibis"
    );
    assert_eq!(
        ibis_engine::settings_backup::settings_message(&error),
        "settings are being saved by another Ibis; wait for it to finish, then try again"
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let backup = settings::backup::parse(&settings::backup::export(&Settings::default(), "0.0.0").unwrap()).unwrap();
    let plan = settings::backup::plan(&fixture::read(&path), &backup, |_| true);
    let refused = ibis_engine::settings::Owner::open(path.clone())
        .restore(&plan)
        .unwrap_err();
    assert_eq!(
        ibis_engine::settings_backup::problem(&refused),
        settings::backup::BackupProblem::Busy
    );
    assert_eq!(
        ibis_engine::settings_backup::message(&refused),
        "settings are being saved by another Ibis; wait for it to finish, then try again. Nothing was changed."
    );
    assert!(
        settings::Owner::open(path.clone())
            .change(|s| writings::create(s, "Atlas".into(), output(), None))
            .map(|(_, writing)| writing)
            .is_err()
    );
    drop(child.0.stdin.take());
    assert!(child.0.wait().unwrap().success());
    // Once the external writer finishes, the same caller can save normally.
    settings::Owner::open(path.clone())
        .change(|s| writings::create(s, "Atlas".into(), output(), None))
        .map(|(_, writing)| writing)
        .unwrap();
    let saved = fixture::read(&path);
    assert_eq!(saved.portable.recent_citations, Some(false));
    assert_eq!(saved.device.writings.len(), 1);
}

#[test]
fn an_app_binding_limit_cannot_publish_settings_that_the_next_launch_refuses() {
    let (_directory, path) = fixture::file();
    fixture::edit(&path, |settings| {
        settings.portable.density = Some(ibis_core::contract::settings::Density::Compact);
    })
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(
        fixture::edit(&path, |settings| {
            {
                settings.device.writing_apps = (0..201)
                    .map(|index| (format!("macos:org.example.writer{index}"), "a".repeat(32)))
                    .collect();
            };
        })
        .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(settings::load(&path).problem.is_none());
}

#[test]
fn a_dangling_writing_binding_is_reported_and_never_silently_saved_as_another_format() {
    let (_directory, path) = fixture::file();
    std::fs::write(
        &path,
        serde_json::json!({
            "schema_version": 2,
            "output": "apa",
            "writings": [{"name":"Thesis", "format":"pandoc"}],
            "writing_apps": {"macos:com.microsoft.word":"Missing writing"}
        })
        .to_string(),
    )
    .unwrap();
    let before = std::fs::read(&path).unwrap();
    assert!(settings::load(&path).problem.is_some());
    assert!(
        fixture::edit(&path, |settings| {
            settings.portable.text_size = Some(TextSize::Larger);
        })
        .is_err()
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
