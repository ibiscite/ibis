//! The generated surface and the written docs name every command and MCP tool.
use serde_json::Value;
use std::error::Error;
use std::path::Path;

fn read(path: &str) -> Result<String, Box<dyn Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    Ok(std::fs::read_to_string(root.join(path))?)
}

#[test]
fn every_mcp_tool_and_command_is_in_the_docs() -> Result<(), Box<dyn Error>> {
    let docs = read("docs/cli.md")?;
    let tools: Vec<Value> = serde_json::from_str(&read("fixtures/mcp-tools.json")?)?;
    assert!(!tools.is_empty());
    for tool in &tools {
        let name = tool["name"].as_str().ok_or("a tool has a name")?;
        assert!(
            docs.contains(&format!("`{name}`")),
            "docs/cli.md does not name the MCP tool {name}"
        );
    }
    let surface: Value = serde_json::from_str(&read("fixtures/cli-surface.json")?)?;
    let commands = surface["command"]["subcommands"]
        .as_object()
        .ok_or("the surface lists commands")?;
    for (name, command) in commands {
        if command["hidden"] == true {
            continue;
        }
        assert!(
            docs.contains(&format!("ibis {name}")),
            "docs/cli.md does not name the command ibis {name}"
        );
    }
    Ok(())
}
