//! Measure the first non-stale list on a new connection, before waiting for the citation.
use ibis_engine::{protocol::PipeClient, test_support::TestHome};
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[test]
fn first_letter_shows_rows_within_a_tenth_of_a_second() -> Result<(), Box<dyn std::error::Error>> {
    let home = TestHome::new()?;
    let library = home.path().join("ten-thousand.bib");
    let made = Command::new(std::env::var_os("PYTHON").unwrap_or_else(|| "python3".into()))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/library.py"))
        .arg("10000")
        .arg(&library)
        .output()?;
    assert!(made.status.success(), "{made:?}");
    let settings = home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings)?;
    std::fs::write(settings.join("settings.json"), r#"{"schema_version":2,"output":"apa"}"#)?;

    // A busy runner gets three chances, each with a cold formatter.
    let mut best = Duration::MAX;
    for _ in 0..3 {
        let child = home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .arg("__picker_stdio")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let child = Arc::new(Mutex::new(child));
        let (tx, rx) = mpsc::channel();
        let mut pipe = PipeClient::observing(child.clone(), move |mut frame| {
            if frame["method"] == "ibis/changed" {
                let _ = tx.send(frame["params"].take());
                None
            } else {
                Some(frame)
            }
        })?;
        let deadline = Instant::now() + Duration::from_secs(45);
        let mut call = |id, method: &str, params: Value| {
            pipe.turn(
                json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}),
                true,
                deadline,
            )
        };
        let news = || rx.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        assert!(call(1, "changes/subscribe", json!({}))?["result"].is_object());
        let reply = call(
            2,
            "library/open",
            json!({"file":library,"app":"libreoffice-writer","language":"en-US","presentation":{"target_name":"Desk"}}),
        )?;
        let opened = &reply["result"];
        assert_eq!(opened["format_scope"]["format"], "apa", "{reply}");
        if opened["libraries"][0]["condition"] == "loading" {
            while news()?["kind"] != "opened" {}
        }
        let start = Instant::now();
        let typed = call(
            3,
            "picker/typed",
            json!({"opening":opened["revision"],"number":1,"text":"h"}),
        )?;
        assert!(typed["result"].is_object(), "{typed}");
        loop {
            let event = news()?;
            let scene = &event["scene"];
            if scene["opening"] == opened["revision"]
                && scene["field"]["typed"] == 1
                && scene["searching"] == false
                && scene["sections"]
                    .as_array()
                    .is_some_and(|sections| sections.iter().any(|g| g["rows"][0]["title"].is_string()))
            {
                best = best.min(start.elapsed());
                break;
            }
        }
        drop(pipe);
        child.lock().map_err(|_| "picker lock")?.wait()?;
    }
    assert!(best < Duration::from_millis(100), "first rows took {best:?}");
    Ok(())
}
