//! `ibis cite --for-app` gives the format Ibis uses for the app named, from the
//! app's own settings, from a `.bib` to final text, and says
//! whether the app pastes or copies (#1240). Each run has a home of its own,
//! so no real settings are ever read.
use ibis_engine::test_support::TestHome;
use serde_json::Value;
use std::process::Output;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const LIBRARY: &str = "@book{taylor2026,title={Synthetic signals},author={Taylor, Avery},year={2026},publisher={Imaginary Press},doi={10.5555/imaginary-signals}}\n";

fn library(home: &TestHome) -> Result<std::path::PathBuf> {
    let path = home.path().join("refs.bib");
    std::fs::write(&path, LIBRARY)?;
    Ok(path)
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
    // An ID no table knows stays on the running system, and Linux never pastes.
    let unknown_action = if cfg!(target_os = "linux") { "copy" } else { "paste" };
    assert_eq!(unknown["delivery"]["action"], unknown_action);
    Ok(())
}
