use super::*;
use crate::Engine;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryKind, picker::DeliveryEffect, utc_minute};

/// Every string here is invented and distinctive, so finding any of them in
/// a report means library text, a key or a path got through.
const SECRETS: [&str; 7] = [
    "Quokka",
    "Wombat",
    "Zephyrine",
    "Marmalade",
    "zzqkey",
    "zzqdup",
    "zzqbroken",
];

fn invented_library() -> (tempfile::TempDir, Engine) {
    let folder = tempfile::Builder::new().prefix("Quokka-Private-").tempdir().unwrap();
    let path = folder.path().join("Wombat Secret Notes.bib");
    let entries = concat!(
        "@book{zzqkeyAlpha,title={Zephyrine Marmalade Theorem},author={Quokka, Ada},year={2026},",
        "file={/Users/Wombat/Zephyrine.pdf}}\n",
        "@article{zzqdupKey,title={Marmalade Bridges},author={Wombat, Teo},year={2024}}\n",
        "@article{zzqdupKey,title={Zephyrine Again},author={Wombat, Teo},year={2025}}\n",
        "@book{zzqbrokenKey,title={Quokka Unclosed\n",
    );
    std::fs::write(&path, entries).unwrap();
    let engine = Engine::new().unwrap().without_file_watches();
    engine.open_file_id(&path, &Cancellation::default()).unwrap();
    (folder, engine)
}

fn shell(path: &str) -> ShellFacts {
    ShellFacts {
        system: ShellSystem::Macos,
        app_version: Token::new("0.9.0"),
        app_build: Token::new("20261202.1"),
        os_version: Token::new("26.1"),
        // A shell that sends a path or a sentence where a code belongs.
        last_connection_error: Some(Token::new(path)),
        paste_permission: Some(true),
        secure_input: Some(false),
        shortcut_registered: Some(true),
        updates: Some(UpdateFacts {
            staged: true,
            last_failure: Some(UpdateFailure {
                domain: Token::new("Zephyrine Marmalade failure"),
                code: 2001,
                at_ms: 1_764_000_000_000,
            }),
            last_grant_check: Some(UpdateGrantCheck {
                from_build: Token::new("20261201.1"),
                to_build: Token::new("20261202.1"),
                before: Some(true),
                after: false,
                at_ms: 1_764_000_000_000,
            }),
        }),
        deliveries: (0..30)
            .map(|index| DeliveryFact {
                app: Token::new(if index == 0 { "com.example.writer" } else { path }),
                app_version: Some(Token::new("14.2")),
                effect: DeliveryEffect::PasteSent {},
            })
            .collect(),
    }
}

#[test]
fn a_report_of_an_invented_library_holds_no_titles_keys_or_paths() {
    let (folder, engine) = invented_library();
    let (_, mut libraries) = engine.health().unwrap();
    assert_eq!(libraries.len(), 1);
    // A refresh that failed after the first read, as a watched file can.
    libraries[0].refresh_error = Some(ErrorCode::SourceUnavailable);
    libraries[0].refresh_reason = Some(ErrorReason::MissingFile);
    libraries[0].zotero_read = Some(ZoteroRead::Closed);
    assert!(
        libraries[0]
            .warnings
            .iter()
            .any(|warning| warning.key.is_some() || warning.entry.is_some())
    );

    let problems = Problems::default();
    problems.note("picker/forms", EngineError::new(ErrorCode::NotFound));
    problems.note(
        "settings/change",
        EngineError {
            reason: Some(ErrorReason::ZoteroNotFound),
            ..EngineError::new(ErrorCode::SourceUnavailable)
        },
    );
    let settings = folder.path().join("Wombat-settings.json");
    std::fs::write(&settings, b"{Zephyrine invalid").unwrap();
    let report = report(Facts {
        engine: AnsweringEngine::Daemon,
        sources: libraries.iter().map(source).collect(),
        checks: checks(Some(settings), Ok(false), &Cancellation::default()),
        problems: problems.latest(),
        shell: Some(shell(&folder.path().join("Zephyrine.pdf").to_string_lossy())),
    });

    let json = serde_json::to_string(&report).unwrap();
    let folder_text = folder.path().to_string_lossy();
    for text in [&json, &report.text] {
        for secret in SECRETS
            .iter()
            .copied()
            .chain([folder_text.as_ref(), "/Users/", "\\Users\\"])
        {
            assert!(
                !text.to_lowercase().contains(&secret.to_lowercase()),
                "{secret:?} reached the report:\n{text}"
            );
        }
    }
    // What a maintainer needs is still there, as codes and counts.
    let text = &report.text;
    for line in [
        "answered by daemon",
        "settings: failed config-invalid",
        "library 1: file (closed read), findings, ",
        "library-ids: not-checked ids-this-run\n",
        "refresh failed source-unavailable (missing-file)",
        "repeated-key 1",
        "  settings/change zotero-not-found\n  picker/forms not-found\n",
        "last connection error: redacted\n",
        "last update failure: redacted 2001 at 2025-11-24T16:00Z\n",
        "paste permission across the last update: lost (20261201.1 to 20261202.1",
        "  com.example.writer 14.2: pasted\n",
    ] {
        assert!(text.contains(line), "{line:?} is missing:\n{text}");
    }
    assert_eq!(report.shell.as_ref().unwrap().deliveries.len(), MAX_DELIVERIES);
    assert_eq!(text.matches("redacted 14.2: pasted").count(), MAX_DELIVERIES - 1);
}

#[test]
fn the_text_is_rendered_from_the_typed_report_alone() {
    let report = report(Facts {
        engine: AnsweringEngine::InProcess,
        sources: Vec::new(),
        checks: Vec::new(),
        problems: Vec::new(),
        shell: None,
    });
    assert_eq!(render(&report), report.text);
    assert!(
        report.text.contains("libraries: none open\nrecent problems: none\n"),
        "{}",
        report.text
    );
    assert!(!report.text.contains("deliveries"), "{}", report.text);
    let read: DiagnosticsReport = serde_json::from_str(&serde_json::to_string(&report).unwrap()).unwrap();
    assert_eq!(read, report);
}

#[test]
fn the_ring_keeps_the_latest_problems_newest_first() {
    let problems = Problems::default();
    for _ in 0..MAX_PROBLEMS {
        problems.note("settings/change", EngineError::from(ErrorCode::SourceUnavailable));
    }
    problems.note("library/open", EngineError::from(ErrorCode::Cancelled));
    let latest = problems.latest();
    assert_eq!(latest.len(), MAX_PROBLEMS);
    assert_eq!(latest[0].method.as_str(), "library/open");
    assert_eq!(utc_minute(0), "1970-01-01T00:00Z");
    assert_eq!(utc_minute(31_536_000_000 + 61_000), "1971-01-01T00:01Z");
}

#[test]
fn every_identifier_a_shell_sends_is_redacted_when_it_is_not_one() {
    // All nine identifier fields of the shell's facts, as a shell would send
    // them, each holding a path or library text instead of a code.
    let hostile = "/Users/Wombat/Zephyrine Marmalade.bib";
    let shell: ShellFacts = serde_json::from_value(serde_json::json!({
        "system": "macos",
        "app_version": hostile,
        "app_build": "Quokka build",
        "os_version": "C:\\Users\\Wombat",
        "last_connection_error": hostile,
        "updates": {
            "staged": false,
            "last_failure": {"domain": hostile, "code": 7, "at_ms": 0},
            "last_grant_check": {"from_build": hostile, "to_build": "zzqkey 2", "after": true, "at_ms": 0}
        },
        "deliveries": [{"app": hostile, "app_version": "Marmalade 1", "effect": {"outcome": "paste-sent"}}]
    }))
    .unwrap();
    let report = report(Facts {
        engine: AnsweringEngine::Private,
        sources: vec![unread_source(LibraryKind::File, CheckStatus::Failed, hostile)],
        checks: Vec::new(),
        problems: Vec::new(),
        shell: Some(shell.clone()),
    });
    let json = serde_json::to_string(&report).unwrap();
    for text in [&json, &report.text, &render_unreachable(&shell)] {
        for secret in SECRETS.iter().copied().chain(["/Users/", "\\Users\\"]) {
            assert!(
                !text.to_lowercase().contains(&secret.to_lowercase()),
                "{secret:?} reached the report:\n{text}"
            );
        }
    }
    assert_eq!(json.matches("\"redacted\"").count(), 10, "{json}");
    assert!(
        report.text.contains("library 1: file, failed redacted\n"),
        "{}",
        report.text
    );
    let unreachable = render_unreachable(&shell);
    assert!(
        unreachable.starts_with("Ibis diagnostics\nengine: unreachable\napp: macos redacted build redacted"),
        "{unreachable}"
    );
    assert!(
        unreachable.contains("last update failure: redacted 7 at 1970-01-01T00:00Z\n"),
        "{unreachable}"
    );
}
