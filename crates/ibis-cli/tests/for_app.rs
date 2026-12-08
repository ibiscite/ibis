//! `ibis cite --for-app` gives the format Ibis uses for the app named, from the
//! app's own settings (decision 0042), from a `.bib` to final text, and says
//! whether the app pastes or copies (#1240). Each run has a home of its own,
//! so no real settings are ever read.
use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Output, Stdio};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const LIBRARY: &str = "@book{taylor2026,title={Synthetic signals},author={Taylor, Avery},year={2026},publisher={Imaginary Press},doi={10.5555/imaginary-signals}}\n";

fn library(home: &TestHome) -> Result<std::path::PathBuf> {
    let path = home.path().join("refs.bib");
    std::fs::write(&path, LIBRARY)?;
    Ok(path)
}

fn settings(home: &TestHome, text: &str) -> Result {
    let folder = home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("settings.json"), text)?;
    Ok(())
}

fn run_in(root: &TestHome, args: &[&str]) -> Result<(u8, String, String)> {
    result(
        root.command(env!("CARGO_BIN_EXE_ibis"))
            .arg("--file")
            .arg(library(root)?)
            .args(args)
            .output()?,
    )
}

fn send_request(root: &TestHome, request: &Value) -> Result<(u8, String, String)> {
    let mut child = root
        .command(env!("CARGO_BIN_EXE_ibis"))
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
    run_in(&TestHome::new()?, args)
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
        // A browser is documents; a code editor and an app Ibis does not list take
        // keys, except on Linux, which lists no apps yet and keeps documents.
        (
            "com.example.unknown",
            if cfg!(target_os = "linux") {
                "(Taylor, 2026)\n"
            } else {
                "[@taylor2026]\n"
            },
        ),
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
    // An ID no table knows stays on the running system, and Linux never pastes.
    let unknown_action = if cfg!(target_os = "linux") { "copy" } else { "paste" };
    assert_eq!(unknown["delivery"]["action"], unknown_action);
    Ok(())
}

#[test]
fn a_missing_app_id_is_refused() -> Result {
    let (code, _, errors) = run(&["cite", "taylor2026", "--for-app", ""])?;
    assert_eq!(code, 2, "{errors}");
    Ok(())
}

fn select_reference(root: &TestHome) -> Result<Value> {
    let (code, text, errors) = result(
        root.command(env!("CARGO_BIN_EXE_ibis"))
            .args(["search", "Synthetic signals", "--json"])
            .output()?,
    )?;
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
    let root = TestHome::new()?;
    let bibliography = library(&root)?;
    settings(
        &root,
        &json!({
            "schema_version": 2,
            "library": {"bibtex": bibliography},
            "app_outputs": [{"app": {"system": "windows", "id": "obsidian.exe"}, "output": "apa"}]
        })
        .to_string(),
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
    let root = TestHome::new()?;
    let source = root.path().join("source.bib");
    std::fs::write(&source, LIBRARY)?;
    let bibliography = root.path().join("project.bib");
    std::fs::write(
        &bibliography,
        "@book{taylor2026,title={Different work},doi={10.5555/imaginary-other}}\n",
    )?;
    let settings = root.config_dir().join(ibis_engine::settings::PROFILE);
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
    let root = TestHome::new()?;
    settings(
        &root,
        r#"{"schema_version":2,"output":"chicago-author-date","key_output":"typst",
                "app_outputs":[{"app":{"system":"windows","id":"winword.exe"},"output":"modern-language-association"}]}"#,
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
    let damaged = TestHome::new()?;
    settings(&damaged, "{")?;
    let (code, text, errors) = run_in(&damaged, &["cite", "taylor2026", "--for-app", "WINWORD.EXE"])?;
    assert_eq!((code, text.as_str()), (3, ""), "{errors}");
    assert!(errors.contains("cannot read the formats chosen in Ibis"), "{errors}");
    Ok(())
}
