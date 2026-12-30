/// Run the pinned Zotero code offline for both the source and CLI tests.
pub fn cases() -> Result<Vec<serde_json::Value>, Box<dyn std::error::Error>> {
    let output = std::process::Command::new(std::env::var_os("IBIS_NODE").unwrap_or_else(|| "node".into()))
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/zotero/mapping/generate.mjs"
        ))
        .arg("--json")
        .output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Ok(serde_json::from_slice(&output.stdout)?)
}
