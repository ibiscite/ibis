use ibis::server::serve;
use ibis_engine::{
    Engine,
    protocol::{read_frame, write_frame},
};
use serde_json::json;
use std::io::{BufReader, Cursor};
use std::{path::Path, process::Command};

#[test]
fn python_client_proves_stdio() {
    let python = if cfg!(windows) { "python" } else { "python3" };
    let client = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/stdio_client.py");
    let output = Command::new(python)
        .arg(client)
        .arg(env!("CARGO_BIN_EXE_ibis"))
        .output()
        .unwrap_or_else(|error| panic!("cannot run the stdio proof with {python}: {error}"));
    assert!(
        output.status.success(),
        "Python stdio proof exited with {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn stdio_drains_requests_at_eof_without_replies_to_notifications() -> Result<(), Box<dyn std::error::Error>> {
    let mut input = vec![];
    for message in [
        json!({"jsonrpc":"2.0","id":"one","method":"libraries"}),
        json!({"jsonrpc":"2.0","id":2,"method":"search","params":{"query":"nothing"}}),
        json!({"jsonrpc":"2.0","method":"unknown"}),
        json!({"jsonrpc":"2.0","id":3,"method":"unknown"}),
    ] {
        write_frame(&mut input, &message)?;
    }
    let mut output = vec![];
    serve(
        Engine::new().map_err(|_| "engine")?,
        BufReader::new(Cursor::new(input)),
        &mut output,
    )?;
    let mut reader = Cursor::new(output);
    let mut responses = vec![];
    while let Some(message) = read_frame(&mut reader)? {
        assert!(message.get("id").is_some(), "unexpected notification: {message}");
        responses.push(message);
    }
    assert_eq!(responses.len(), 3);
    assert!(
        responses
            .iter()
            .any(|response| response["id"] == "one" && response["result"]["libraries"] == json!([]))
    );
    assert!(
        responses
            .iter()
            .any(|response| response["id"] == 2 && response["result"]["hits"] == json!([]))
    );
    assert!(
        responses
            .iter()
            .any(|response| response["id"] == 3 && response["error"]["code"] == -32601)
    );
    Ok(())
}
