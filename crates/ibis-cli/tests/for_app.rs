//! `ibis cite --for-app` gives the format Ibis uses for the app named, from the
//! app's own settings (decision 0042), from a `.bib` to final text, and says
//! whether the app pastes or copies (#1240). Each run has a home of its own,
//! so no real settings are ever read.
use serde_json::{Value, json};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const LIBRARY: &str = "@book{taylor2026,title={Synthetic signals},author={Taylor, Avery},year={2026},publisher={Imaginary Press},doi={10.5555/imaginary-signals}}\n";

fn library() -> Result<PathBuf> {
    static WRITTEN: std::sync::OnceLock<std::io::Result<PathBuf>> = std::sync::OnceLock::new();
    let written = WRITTEN.get_or_init(|| {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("for-app.bib");
        std::fs::write(&path, LIBRARY).map(|()| path)
    });
    Ok(written.as_ref().map_err(|error| error.to_string())?.clone())
}

/// A home with the stable app's settings, or none at all.
fn home(name: &str, settings: Option<&str>) -> Result<PathBuf> {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("for-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    if let Some(text) = settings {
        let folder = config(&root).join("com.ibiscite.ibis");
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("settings.json"), text)?;
    }
    Ok(root)
}

fn config(root: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        root.join("Library/Application Support")
    } else if cfg!(windows) {
        root.join("AppData")
    } else {
        root.join("config")
    }
}

fn command(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ibis"));
    command
        .env("HOME", root)
        .env("APPDATA", config(root))
        .env("XDG_CONFIG_HOME", config(root));
    command
}

fn run_in(root: &Path, args: &[&str]) -> Result<(u8, String, String)> {
    result(command(root).arg("--file").arg(library()?).args(args).output()?)
}

fn send_request(root: &Path, request: &Value) -> Result<(u8, String, String)> {
    let mut child = command(root)
        .args(["cite", "--request", "--for-app", "obsidian.exe"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("stdin")?
        .write_all(&serde_json::to_vec(request)?)?;
    result(child.wait_with_output()?)
}

fn result(output: Output) -> Result<(u8, String, String)> {
    let code = output.status.code().ok_or("signal")?;
    Ok((
        u8::try_from(code)?,
        String::from_utf8(output.stdout)?,
        String::from_utf8(output.stderr)?,
    ))
}

/// With nothing chosen in the app: no settings file at all.
fn run(args: &[&str]) -> Result<(u8, String, String)> {
    static EMPTY: std::sync::OnceLock<std::result::Result<PathBuf, String>> = std::sync::OnceLock::new();
    let root = EMPTY
        .get_or_init(|| home("empty", None).map_err(|error| error.to_string()))
        .clone()?;
    run_in(&root, args)
}

#[test]
fn each_app_gets_its_output_from_the_bib_to_final_text() -> Result {
    let cases = [
        // The Word row, on each system's ID, with the output in final text.
        ("com.microsoft.Word", "(Taylor, 2026)\n"),
        ("WINWORD.EXE", "(Taylor, 2026)\n"),
        (
            r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE",
            "(Taylor, 2026)\n",
        ),
        ("md.obsidian", "[@taylor2026]\n"),
        ("obsidian.exe", "[@taylor2026]\n"),
        ("TeXShop", "\\autocite{taylor2026}\n"),
        ("texstudio.exe", "\\autocite{taylor2026}\n"),
        // A browser is documents; a code editor and an app Ibis does not list take keys.
        ("com.example.unknown", "[@taylor2026]\n"),
        ("com.apple.Safari", "(Taylor, 2026)\n"),
        ("com.microsoft.VSCode", "[@taylor2026]\n"),
    ];
    for (app, expected) in cases {
        let (code, text, errors) = run(&["cite", "taylor2026", "--for-app", app])?;
        assert_eq!((code, text.as_str()), (0, expected), "{app}: {errors}");
    }
    Ok(())
}

#[test]
fn the_answer_says_whether_the_app_pastes_or_copies() -> Result {
    let destination = |app: &str| -> Result<Value> {
        let (code, text, _) = run(&["cite", "taylor2026", "--for-app", app, "--json"])?;
        assert_eq!(code, 0, "{app}");
        Ok(serde_json::from_str::<Value>(&text)?["data"]["destination"].clone())
    };
    let word = destination("com.microsoft.Word")?;
    assert_eq!(word["name"], "Microsoft Word");
    assert_eq!(word["delivery"]["action"], "paste");
    assert_eq!(word["output"]["style"], "apa");
    assert_eq!(word["from"], "suggestion");

    let terminal = destination("com.apple.Terminal")?;
    assert_eq!(terminal["delivery"]["action"], "copy");
    assert_eq!(terminal["delivery"]["reason"], "terminal");

    let unknown = destination("com.example.unknown")?;
    assert_eq!(unknown["name"], Value::Null);
    assert_eq!(unknown["delivery"]["action"], "copy");
    Ok(())
}

#[test]
fn a_missing_app_id_is_refused() -> Result {
    let (code, _, errors) = run(&["cite", "taylor2026", "--for-app", ""])?;
    assert_eq!(code, 2, "{errors}");
    Ok(())
}

fn select_reference(root: &Path) -> Result<Value> {
    let (code, text, errors) = result(command(root).args(["search", "Synthetic signals", "--json"]).output()?)?;
    assert_eq!(code, 0, "{errors}");
    let search: Value = serde_json::from_str(&text)?;
    let item = &search["data"]["hits"][0]["item"];
    let request =
        json!({"items": [{"item": item["object"]["data"]["id"], "expected_cite": item["fingerprints"]["cite"]}]});
    assert!(request["items"][0]["expected_cite"].is_string());
    Ok(request)
}

#[test]
fn a_checked_selection_uses_the_apps_format_and_library() -> Result {
    let root = home(
        "checked",
        Some(
            &json!({
                "schema_version": 2,
                "library": {"bibtex": library()?},
                "app_outputs": [{"app": {"system": "windows", "id": "obsidian.exe"}, "output": "apa"}]
            })
            .to_string(),
        ),
    )?;
    let mut request = select_reference(&root)?;

    let (code, text, errors) = send_request(&root, &request)?;
    assert_eq!((code, text.as_str()), (0, "(Taylor, 2026)\n"), "{errors}");

    request["output"] = json!({"kind":"key", "syntax":"pandoc"});
    let (code, text, errors) = send_request(&root, &request)?;
    assert_eq!((code, text.as_str()), (2, ""), "{errors}");
    assert!(errors.contains("Omit output from the JSON request"), "{errors}");
    Ok(())
}

#[test]
fn a_checked_selection_checks_the_apps_project_bibliography() -> Result {
    let root = home("checked-project", None)?;
    let source = root.join("source.bib");
    std::fs::write(&source, LIBRARY)?;
    let bibliography = root.join("project.bib");
    std::fs::write(
        &bibliography,
        "@book{taylor2026,title={Different work},doi={10.5555/imaginary-other}}\n",
    )?;
    let settings = config(&root).join("com.ibiscite.ibis");
    std::fs::create_dir_all(&settings)?;
    std::fs::write(
        settings.join("settings.json"),
        json!({
            "schema_version": 2,
            "library": {"bibtex": source},
            "writings": [{"name": "Examples", "format": "pandoc", "bibliography": bibliography}],
            "writing_apps": {"windows:obsidian.exe": "Examples"}
        })
        .to_string(),
    )?;
    let selected = select_reference(&root)?;
    let (code, text, errors) = send_request(&root, &selected)?;
    assert_eq!((code, text.as_str()), (1, ""), "{errors}");
    assert!(errors.contains("identifies a different work"), "{errors}");

    std::fs::write(&bibliography, LIBRARY)?;
    std::fs::write(&source, LIBRARY.replace("imaginary-signals", "imaginary-other"))?;
    let (code, text, errors) = send_request(&root, &selected)?;
    assert_eq!((code, text.as_str()), (1, ""), "{errors}");
    assert!(
        errors
            .lines()
            .next()
            .is_some_and(|line| line.contains("changed while citing")),
        "{errors}"
    );
    Ok(())
}

#[test]
fn the_apps_own_settings_choose_as_the_picker_does() -> Result {
    let root = home(
        "chosen",
        Some(
            r#"{"schema_version":2,"output":"chicago-author-date","key_output":"typst",
                "app_outputs":[{"app":{"system":"windows","id":"winword.exe"},"output":"modern-language-association"}]}"#,
        ),
    )?;
    let cite = |app: &str| -> Result<String> { Ok(run_in(&root, &["cite", "taylor2026", "--for-app", app])?.1) };
    // Word's own format, then your format of each kind.
    // Windows ids name the same app on every system that runs this.
    assert_eq!(cite("WINWORD.EXE")?, "(Taylor)\n");
    assert_eq!(cite("soffice.exe")?, "(Taylor 2026)\n");
    assert_eq!(cite("obsidian.exe")?, "@taylor2026\n");
    let (_, json, _) = run_in(&root, &["cite", "taylor2026", "--for-app", "WINWORD.EXE", "--json"])?;
    assert_eq!(
        serde_json::from_str::<Value>(&json)?["data"]["destination"]["from"],
        "app"
    );
    // Settings that cannot be read stop the command with the reason; nothing falls back.
    let damaged = home("damaged", Some("{"))?;
    let (code, text, errors) = run_in(&damaged, &["cite", "taylor2026", "--for-app", "WINWORD.EXE"])?;
    assert_eq!((code, text.as_str()), (3, ""), "{errors}");
    assert!(errors.contains("cannot read the formats chosen in Ibis"), "{errors}");
    Ok(())
}
