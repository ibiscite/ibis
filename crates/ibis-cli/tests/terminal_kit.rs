//! Terminal scenarios use invented files and pipes; diagnostics never need a TTY.
#![cfg(test)]
use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::{io::ErrorKind, path::PathBuf, process::Output};

fn directory(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("terminal-kit-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap_or_else(|error| panic!("{error}"));
    path
}

const IBIS: &str = env!("CARGO_BIN_EXE_ibis");

fn doctor(args: &[&str]) -> (i32, Value) {
    let output = TestHome::new()
        .unwrap()
        .command(IBIS)
        .args(["doctor", "--json"])
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("{error}"));
    assert!(output.stderr.is_empty(), "{:?}", output.stderr);
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(report["ibis"], 1);
    assert_eq!(report["ok"], true);
    (output.status.code().unwrap_or(-1), report["data"].clone())
}

#[test]
fn success_without_a_tty_reports_versions_capabilities_and_freshness_without_contents() {
    let (code, report) = doctor(&["--file", "../../fixtures/bibtex/fidelity.bib"]);
    assert_eq!(code, 0);
    assert_eq!(report["contract_version"], 1);
    assert_eq!(report["cli_version"], ibis_core::VERSION);
    assert_eq!(report["stdout_tty"], false);
    assert_eq!(
        report["capabilities"]["methods"],
        json!(ibis_engine::Method::ALL.as_slice())
    );
    assert!(
        report["capabilities"]["key_outputs"]
            .as_array()
            .is_some_and(|values| !values.is_empty())
    );
    assert!(
        report["capabilities"]["csl_styles"]["count"]
            .as_u64()
            .is_some_and(|count| count > 10_000)
    );
    assert_eq!(
        report["capabilities"]["key_outputs"][0]["single_item_forms"],
        json!(["narrative"])
    );
    assert_eq!(report["sources"][0]["status"], "ok");
    assert_eq!(report["sources"][0]["freshness"]["state"], "current");
    assert!(
        report["sources"][0]["freshness"]["updated_at_ms"]
            .as_u64()
            .is_some_and(|time| time > 0)
    );
    let text = report.to_string();
    for private in ["fidelity.bib", "\"csl\"", "accents2021", "Garcia", "fingerprints"] {
        assert!(!text.contains(private), "{text}");
    }
    assert!(!report["sources"].to_string().contains("\"title\""));
}

#[test]
fn failed_sources_do_not_hide_successes_or_echo_private_paths() {
    let missing = directory("missing").join("synthetic-private-name.bib");
    let (code, report) = doctor(&[
        "--file",
        missing.to_str().unwrap_or_default(),
        "--file",
        "../../fixtures/bibtex/empty.bib",
        "--file",
        "../../fixtures/bibtex/fidelity.bib",
    ]);
    assert_eq!(code, 1);
    assert_eq!(report["sources"][0]["code"], "library-missing");
    assert_eq!(report["sources"][0]["freshness"]["state"], "unknown");
    assert_eq!(report["sources"][1]["status"], "ok");
    assert_eq!(report["sources"][2]["status"], "ok");
    assert!(!report.to_string().contains("synthetic-private-name"));
    assert!(!missing.exists());
}

#[test]
fn broken_config_does_not_hide_sources_or_repair_primary_or_backup() {
    let dir = directory("config");
    let config = dir.join("settings.json");
    let backup = dir.join("settings.json.bak");
    let broken = b"{synthetic private config payload";
    let saved = serde_json::to_vec(&ibis_engine::settings::Settings::default()).unwrap_or_default();
    std::fs::write(&config, broken).unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(&backup, &saved).unwrap_or_else(|error| panic!("{error}"));
    let (code, report) = doctor(&[
        "--config",
        config.to_str().unwrap_or_default(),
        "--file",
        "../../fixtures/bibtex/empty.bib",
    ]);
    assert_eq!(code, 1);
    assert_eq!(report["config"]["code"], "config-invalid");
    assert_eq!(report["config"]["from_backup"], true);
    assert_eq!(report["sources"][0]["status"], "ok");
    assert_eq!(std::fs::read(config).unwrap_or_default(), broken);
    assert_eq!(std::fs::read(backup).unwrap_or_default(), saved);
    assert!(!report.to_string().contains("private config"));
    assert_eq!(
        std::fs::read_dir(dir).unwrap_or_else(|error| panic!("{error}")).count(),
        2
    );
}

#[test]
fn doctor_leaves_an_entire_invented_home_and_selected_sources_unchanged() {
    fn contents(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(root).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                entries.push((path.clone(), Vec::new()));
                entries.extend(contents(&path));
            } else {
                entries.push((path.clone(), std::fs::read(path).unwrap()));
            }
        }
        entries.sort();
        entries
    }
    let home = TestHome::new().unwrap();
    let config = home.path().join("settings.json");
    let file = home.path().join("invented.bib");
    std::fs::write(&config, b"{invalid invented settings").unwrap();
    std::fs::write(
        config.with_extension("json.bak"),
        serde_json::to_vec(&ibis_engine::settings::Settings::default()).unwrap(),
    )
    .unwrap();
    std::fs::write(&file, "@misc{invented,title={Invented}}").unwrap();
    std::fs::create_dir_all(home.path().join("Documents")).unwrap();
    std::fs::write(home.path().join("Documents/unselected.bib"), "not reference data").unwrap();
    let before = contents(home.path());
    let output = home
        .command(IBIS)
        .args(["doctor", "--json", "--zotero", "--zotero-group", "42", "--config"])
        .arg(config)
        .arg("--file")
        .arg(file)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["data"]["sources"][0]["status"], "ok");
    assert_eq!(report["data"]["sources"][1]["code"], "zotero-not-checked");
    assert_eq!(report["data"]["sources"][2]["code"], "zotero-not-checked");
    assert_eq!(contents(home.path()), before);
    assert!(output.stderr.is_empty());
}

#[test]
fn zotero_without_a_running_service_is_explicitly_unchecked_and_does_not_read_home() {
    let home = TestHome::new().unwrap();
    let output = home
        .command(IBIS)
        .args(["doctor", "--zotero", "--zotero-group", "42", "--json"])
        .output()
        .unwrap_or_else(|error| panic!("{error}"));
    // A check skipped on purpose is not a finding, as the text says.
    assert_eq!(output.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    assert_eq!(report["data"]["sources"][0]["code"], "zotero-not-checked");
    assert_eq!(report["data"]["sources"][1]["code"], "zotero-not-checked");
    assert_eq!(report["data"]["sources"][0]["freshness"]["state"], "unknown");
    assert!(output.stderr.is_empty());
    assert_eq!(
        std::fs::read_dir(home.path())
            .unwrap_or_else(|error| panic!("{error}"))
            .count(),
        0
    );
}

#[cfg(unix)]
#[test]
fn bash_completions_find_commands_flags_and_values_in_context() {
    let home = TestHome::new().unwrap();
    if !shell_available(&home, "bash", &["--version"]) {
        eprintln!("bash not found; skipping bash completion integration");
        return;
    }
    let script = completion_script(&home, "bash");
    std::fs::write(home.path().join("invented refs.bib"), "").unwrap();
    let bash_cases = [
        ("ibis cite --format = pa", "pandoc", "doctor"),
        ("ibis --file inv", "invented refs.bib", "doctor"),
        ("ibis --file=inv", "--file=invented refs.bib", "doctor"),
    ];
    for &(words, expected, excluded) in COMPLETIONS.iter().chain(&bash_cases) {
        let index = words.split_whitespace().count() - 1;
        let output = home
            .command("bash")
            .current_dir(home.path())
            .args([
                "--noprofile",
                "--norc",
                "-c",
                &format!(
                    "{script}\nCOMP_WORDS=({words}); COMP_CWORD={index}; _ibis; printf '%s\\n' \"${{COMPREPLY[@]}}\""
                ),
            ])
            .output()
            .unwrap_or_else(|error| panic!("{error}"));
        assert_completion(output, words, expected, excluded);
    }
}

const COMPLETIONS: &[(&str, &str, &str)] = &[
    ("ibis doc", "doctor", "--locator"),
    ("ibis cite --lo", "--locator", "--config"),
    ("ibis cite synthetic --omit-author --lo", "--locator", "--config"),
    ("ibis --file cite doctor --co", "--config", "--locator"),
    ("ibis --file x.bib cite --lo", "--locator", "--config"),
    ("ibis --file=x.bib cite --lo", "--locator", "--config"),
    ("ibis agents se", "setup", "search"),
    ("ibis agents setup --dr", "--dry-run", "--format"),
    ("ibis settings import --dr", "--dry-run", "--format"),
    // Windows PowerShell 5.1 never calls a native completer for a bare `-` or `--`.
    ("ibis agents synthetic setup --h", "--help", "--dry-run"),
    ("ibis cite --format pa", "pandoc", "doctor"),
    ("ibis cite --format=pa", "--format=pandoc", "doctor"),
    ("ibis completions ba", "bash", "doctor"),
    ("ibis completions po", "powershell", "doctor"),
    ("ibis help se", "search", "--locator"),
    ("ibis help ci", "cite", "doctor"),
];

fn shell_available(home: &TestHome, shell: &str, args: &[&str]) -> bool {
    match home.command(shell).args(args).output() {
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        result => {
            let output = result.unwrap();
            assert!(output.status.success(), "{shell}: {:?}", output.stderr);
            true
        }
    }
}

fn completion_script(home: &TestHome, shell: &str) -> String {
    let output = home.command(IBIS).args(["completions", shell]).output().unwrap();
    assert!(output.status.success(), "{shell}: {:?}", output.stderr);
    String::from_utf8(output.stdout).unwrap()
}

fn assert_completion(output: Output, line: &str, expected: &str, excluded: &str) {
    assert!(output.status.success(), "{line}: {:?}", output.stderr);
    let results = String::from_utf8(output.stdout).unwrap();
    let candidates = || results.lines().map(|line| line.split('\t').next().unwrap_or_default());
    assert!(candidates().any(|candidate| candidate == expected), "{line}: {results}");
    assert!(
        !candidates().any(|candidate| candidate == excluded),
        "{line}: {results}"
    );
}

#[test]
fn zsh_completions_find_commands_flags_and_values_in_context() {
    let home = TestHome::new().unwrap();
    if !shell_available(&home, "zsh", &["--version"]) {
        eprintln!("zsh not found; skipping zsh completion integration");
        return;
    }
    let script = completion_script(&home, "zsh");
    // compadd and compset need an interactive completion widget. Model their
    // prefix matching and replacement while running Ibis's real function.
    let harness = r#"
compadd() {
  shift
  local candidate
  for candidate in "$@"; do
    if [[ "$candidate" == "$PREFIX"* ]]; then
      printf '%s\n' "$IPREFIX$candidate"
    fi
  done
  return 0
}
compset() {
  IPREFIX="${PREFIX%%=*}="
  PREFIX="${PREFIX#*=}"
}
words=("$@")
CURRENT=$#
PREFIX="${words[CURRENT]}" IPREFIX=''
_ibis
"#;
    let program = format!("autoload -Uz compinit; compinit -Di\n{script}\n{harness}");
    for &(line, expected, excluded) in COMPLETIONS {
        let output = home
            .command("zsh")
            .args(["-f", "-c", &program, "zsh"])
            .args(line.split_whitespace())
            .output()
            .unwrap();
        assert_completion(output, line, expected, excluded);
    }
}

#[test]
fn fish_completions_find_commands_flags_and_values_in_context() {
    let home = TestHome::new().unwrap();
    let script = completion_script(&home, "fish");
    if !shell_available(&home, "fish", &["--version"]) {
        eprintln!("fish not found; skipping fish completion integration");
        return;
    }
    for &(line, expected, excluded) in COMPLETIONS {
        let output = home
            .command("fish")
            .args(["--no-config", "-c", &format!("{script}\ncomplete -C '{line}'")])
            .output()
            .unwrap();
        assert_completion(output, line, expected, excluded);
    }
}

#[test]
fn powershell_completions_find_commands_flags_and_values_in_context() {
    let home = TestHome::new().unwrap();
    let script = home.path().join("completions.ps1");
    std::fs::write(&script, completion_script(&home, "powershell")).unwrap();
    let shells = ["pwsh"].into_iter().chain(cfg!(windows).then_some("powershell.exe"));
    let options = ["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"];
    let mut ran = false;
    for shell in shells {
        if !shell_available(&home, shell, &[&options[..], &["exit 0"]].concat()) {
            continue;
        }
        ran = true;
        let binary_dir = std::path::Path::new(IBIS).parent().unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(binary_dir.into()).chain(std::env::split_paths(&path))).unwrap();
        for &(line, expected, excluded) in COMPLETIONS {
            let output = home
                .command(shell)
                .args(options)
                .arg(
                    "$ErrorActionPreference = 'Stop'; Invoke-Expression (Get-Content -Raw -Encoding UTF8 -LiteralPath $env:IBIS_TEST_SCRIPT); \
                     $line = $env:IBIS_TEST_LINE; [System.Management.Automation.CommandCompletion]::CompleteInput($line, $line.Length, $null).CompletionMatches | % CompletionText",
                )
                .env("PATH", &path)
                .env("IBIS_TEST_SCRIPT", &script)
                .env("IBIS_TEST_LINE", line)
                .output()
                .unwrap();
            assert_completion(output, line, expected, excluded);
        }
    }
    if !ran {
        eprintln!("PowerShell not found; skipping PowerShell completion integration");
    }
}

#[cfg(unix)]
#[test]
fn a_non_utf8_source_path_is_reported_without_a_panic_or_path_disclosure() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let path = directory("non-utf8").join(OsString::from_vec(b"invented-\xff.bib".to_vec()));
    let output = TestHome::new()
        .unwrap()
        .command(IBIS)
        .args(["doctor", "--json", "--file"])
        .arg(&path)
        .output()
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap_or_default();
    assert_eq!(report["data"]["sources"][0]["code"], "library-invalid");
    assert!(!String::from_utf8_lossy(&output.stdout).contains("invented-"));
}

#[cfg(unix)]
#[test]
fn fzf_recipe_cites_identities_and_refuses_a_changed_selection_or_failed_source() {
    use std::os::unix::fs::PermissionsExt;
    let home = TestHome::new().unwrap();
    if home.command("jq").arg("--version").output().is_err() {
        eprintln!("recipe integration needs jq; generation and Rust scenarios still run");
        return;
    }
    let dir = directory("recipe");
    let fzf = dir.join("fzf");
    let library = dir.join("invented library.bib");
    let rows = dir.join("rows.tsv");
    let binary_dir = std::path::Path::new(env!("CARGO_BIN_EXE_ibis"))
        .parent()
        .unwrap_or(&dir);
    let run = || {
        home.command("bash")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/recipes/ibis-fzf"))
            .arg(&library)
            .arg("Invented")
            .env(
                "PATH",
                format!("{}:{}:/usr/bin:/bin", dir.display(), binary_dir.display()),
            )
            .env("IBIS_TEST_LIBRARY", &library)
            .env("IBIS_TEST_ROWS", &rows)
            .output()
            .unwrap_or_else(|error| panic!("{error}"))
    };
    std::fs::write(
        &library,
        "@book{synthetic, title={Invented \u{202e}\u{009b}\u{001b}[2J title}}",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(&fzf, "#!/bin/sh\ncat > \"$IBIS_TEST_ROWS\"\ncat \"$IBIS_TEST_ROWS\"\n")
        .unwrap_or_else(|error| panic!("{error}"));
    std::fs::set_permissions(&fzf, std::fs::Permissions::from_mode(0o700)).unwrap_or_else(|error| panic!("{error}"));
    let output = run();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, b"[@synthetic]\n");
    let rows = std::fs::read_to_string(&rows).unwrap_or_default();
    let display = rows.split_once('\t').map_or("", |(_, display)| display);
    for control in ['\u{202e}', '\u{009b}', '\u{001b}'] {
        assert!(
            !display.contains(control),
            "fzf display must not contain a terminal control"
        );
    }
    // fzf returns the original selected row, then the library changes before cite.
    std::fs::write(
        &fzf,
        "#!/bin/sh\ncat\nprintf '@book{synthetic, title={Changed title}}\\n' > \"$IBIS_TEST_LIBRARY\"\n",
    )
    .unwrap_or_else(|error| panic!("{error}"));
    let output = run();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("changed"));
    // No TTY / fzf failure must not turn an empty selection into a citation.
    std::fs::write(&library, b"@book{synthetic, title={Invented title}}").unwrap_or_else(|error| panic!("{error}"));
    std::fs::write(&fzf, "#!/bin/sh\ncat >/dev/null\nexit 2\n").unwrap_or_else(|error| panic!("{error}"));
    let output = run();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    std::fs::remove_file(&library).unwrap_or_else(|error| panic!("{error}"));
    let output = run();
    assert_eq!(output.status.code(), Some(5));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("search failed"));
}
