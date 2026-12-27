//! What the server serves besides tools, all built into the binary: the
//! `ibis-cite` skill (MCP's Skills extension) and the card that shows search
//! results, citations and quotations in hosts with MCP Apps.
//!
//! The skill is the plugin's own `SKILL.md`, so an agent reads the same
//! instructions whether it came through the plugin or only through this server.
use ibis_core::contract::Fingerprint;
use serde_json::{Map, Value, json};

/// The extensions the served resources belong to, as server capabilities.
pub(super) fn extensions() -> Value {
    json!({"io.modelcontextprotocol/skills": {}, "io.modelcontextprotocol/ui": {}})
}
const URI: &str = "skill://ibis-cite/SKILL.md";
const SKILL: &str = include_str!("../../../../plugins/ibis/skills/ibis-cite/SKILL.md");
/// The MCP Apps view that `search` and `cite` name in their `_meta.ui`.
pub(super) const CARD_URI: &str = "ui://ibis/card.html";
const CARD: &str = include_str!("card.html");
const CARD_TYPE: &str = "text/html;profile=mcp-app";
/// How long a client may keep what changes only with the binary.
pub(super) const TTL_MS: u64 = 3_600_000;

/// The methods [`answer`] serves.
pub(super) const METHODS: [&str; 5] = [
    "skills/list",
    "skills/get",
    "resources/list",
    "resources/templates/list",
    "resources/read",
];

/// The answer to one of [`METHODS`], or why a URI was refused.
pub(super) fn answer(method: &str, params: &Value) -> Result<Value, &'static str> {
    let uri = params.get("uri").and_then(Value::as_str);
    let mut result = match (method, uri) {
        ("skills/list", _) => json!({"skills": [entry()]}),
        ("resources/list", _) => json!({"resources": [
            {"uri": URI, "name": "SKILL.md", "title": "Cite with Ibis", "mimeType": "text/markdown", "size": SKILL.len()},
            {"uri": CARD_URI, "name": "card.html", "title": "Ibis card", "mimeType": CARD_TYPE, "size": CARD.len(), "_meta": card_meta()},
        ]}),
        ("resources/templates/list", _) => json!({"resourceTemplates": []}),
        ("skills/get", Some(URI)) => json!({"skill": entry()}),
        ("resources/read", Some(URI)) => {
            json!({"contents": [{"uri": URI, "mimeType": "text/markdown", "text": SKILL}]})
        }
        ("resources/read", Some(CARD_URI)) => {
            json!({"contents": [{"uri": CARD_URI, "mimeType": CARD_TYPE, "text": CARD, "_meta": card_meta()}]})
        }
        _ => return Err("Invalid params: unknown skill or resource"),
    };
    result["ttlMs"] = json!(TTL_MS);
    result["cacheScope"] = json!("public");
    Ok(result)
}

/// The card reaches no network and only writes to the clipboard when the
/// person presses Copy.
fn card_meta() -> Value {
    json!({"ui": {"csp": {}, "permissions": {"clipboardWrite": {}}, "prefersBorder": true}})
}

fn entry() -> Value {
    json!({
        "uri": URI,
        "frontmatter": frontmatter(SKILL),
        "resources": [{
            "uri": URI,
            "digest": format!("sha256:{}", Fingerprint::of_bytes(SKILL.as_bytes()).as_str()),
            "size": SKILL.len(),
        }],
    })
}

/// The YAML frontmatter as JSON. `SKILL.md` keeps to plain YAML: `key: value`
/// lines and one level of nested keys, with no quotes, comments or flow or
/// block values. A test holds it to that, so this reading is exact.
fn frontmatter(skill: &str) -> Value {
    let mut fields = Map::new();
    let mut nested: Option<(String, Map<String, Value>)> = None;
    let body = skill.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n"));
    for line in body.map_or("", |(yaml, _)| yaml).lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let (key, value) = (key.trim().to_owned(), value.trim());
        if line.starts_with("  ") {
            if let Some((_, map)) = nested.as_mut() {
                map.insert(key, json!(value));
            }
            continue;
        }
        if let Some((name, map)) = nested.take() {
            fields.insert(name, Value::Object(map));
        }
        if value.is_empty() {
            nested = Some((key, Map::new()));
        } else {
            fields.insert(key, json!(value));
        }
    }
    if let Some((name, map)) = nested {
        fields.insert(name, Value::Object(map));
    }
    Value::Object(fields)
}
