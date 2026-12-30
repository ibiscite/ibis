#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};

#[test]
fn untrusted_controls_cannot_execute_in_terminal_output_and_json_stays_literal()
-> Result<(), Box<dyn std::error::Error>> {
    use ibis_core::contract::*;
    use std::{io::Cursor, sync::Arc};
    let case: GoldenCase = serde_json::from_str(include_str!("../../../fixtures/cases/02-pandoc.json"))?;
    let LibraryObject::Record(mut record) = case.library.objects()[0].object.clone() else {
        panic!("record")
    };
    record
        .csl
        .insert("title".into(), json!("Synthetic\u{1b}[2J\u{202e}text"));
    let engine = ibis_engine::Engine::from_snapshot(Arc::new(Snapshot::new(vec![LibraryObject::Record(record)])?));
    for json in [false, true] {
        let mut args = vec!["ibis", "show", "Example2026"];
        if json {
            args.push("--json");
        }
        let mut output = vec![];
        let mut errors = vec![];
        assert_eq!(
            ibis::run_with(
                engine.clone(),
                args.into_iter().map(Into::into).collect(),
                Cursor::new(vec![]),
                &mut output,
                &mut errors,
                ibis::OutputMode::Terminal
            ),
            0
        );
        let mut text = String::from_utf8(output.clone())?;
        if !json {
            // Ibis's own colors are the only controls let through; the title's are spelled out.
            assert!(text.contains("\\u{1b}[2J"), "{text:?}");
            for code in ["0", "1", "2", "1;31", "32", "36"] {
                text = text.replace(&format!("\u{1b}[{code}m"), "");
            }
        }
        assert!(!text.contains('\u{1b}'), "{text:?}");
        if json {
            assert_eq!(
                serde_json::from_slice::<Value>(&output)?["data"]["object"]["data"]["csl"]["title"],
                "Synthetic\u{1b}[2J\u{202e}text"
            );
        } else {
            assert!(!text.contains('\u{202e}'));
            assert!(text.contains("\\u{202e}"));
        }
    }
    Ok(())
}

#[test]
fn mcp_serves_agents_from_the_files_given() -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let home = TestHome::new().unwrap();
    let mut child = home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["mcp", "--file", "../../fixtures/bibtex/fidelity.bib"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or("stdin")?;
    for message in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":ibis::mcp::INITIALIZE_VERSIONS[0],"capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"cite","arguments":{"items":[{"ref":"accents2021"}],"format":"pandoc"}}}),
        // A 2026-07-28 client in the same process: no handshake, the revision in `_meta`.
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"cite","arguments":{"items":[{"ref":"accents2021"}],"format":"pandoc"},"_meta":{"io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,"io.modelcontextprotocol/clientCapabilities":{}}}}),
    ] {
        writeln!(stdin, "{message}")?;
    }
    drop(stdin);
    let output = child.wait_with_output()?;
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let replies: Vec<Value> = String::from_utf8(output.stdout)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    assert_eq!(replies.len(), 3);
    assert_eq!(
        replies[0]["result"]["protocolVersion"],
        ibis::mcp::INITIALIZE_VERSIONS[0]
    );
    assert_eq!(replies[1]["result"]["structuredContent"]["text"], "[@accents2021]");
    assert_eq!(replies[2]["result"]["structuredContent"]["text"], "[@accents2021]");
    assert_eq!(replies[2]["result"]["resultType"], "complete");
    Ok(())
}
