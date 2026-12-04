//! The prompts a person can pick in their client, `cite` and
//! `check-manuscript`, and completion of their arguments: citation style ids
//! from every official CSL style, and citation keys from the open libraries.
use ibis_engine::request::StylesRequest;
use ibis_engine::{Cancellation, Engine};
use serde_json::{Value, json};

/// The methods [`answer`] serves.
pub(super) const METHODS: [&str; 3] = ["prompts/list", "prompts/get", "completion/complete"];
/// Values one completion offers; MCP allows at most 100.
const MOST: usize = 20;
const KINDS: [&str; 3] = ["markdown", "latex", "typst"];

fn list() -> Value {
    json!([
        {
            "name": "cite",
            "title": "Cite from my library",
            "description": "Find a reference in your library and cite it in a style.",
            "arguments": [
                {"name": "reference", "description": "A citation key, or words from the author, title or year", "required": true},
                {"name": "style", "description": "A CSL style id, such as apa or ieee; apa if left out"},
            ],
        },
        {
            "name": "check-manuscript",
            "title": "Check a manuscript's citations",
            "description": "Check every citation in the current manuscript against your library.",
            "arguments": [
                {"name": "kind", "description": "markdown, latex or typst", "required": true},
            ],
        },
    ])
}

/// The answer to one of [`METHODS`], or why the request was refused.
pub(super) fn answer(engine: &Engine, method: &str, params: &Value) -> Result<Value, &'static str> {
    match method {
        "prompts/list" => Ok(json!({"prompts": list()})),
        "prompts/get" => get(params),
        _ => complete(engine, params),
    }
}

fn get(params: &Value) -> Result<Value, &'static str> {
    let argument = |name: &str| {
        params
            .pointer(&format!("/arguments/{name}"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let (description, text) = match params.get("name").and_then(Value::as_str) {
        Some("cite") => {
            let reference = argument("reference").ok_or("Invalid params: cite needs a reference")?;
            let style = argument("style").unwrap_or("apa");
            (
                "Cite from my library",
                format!(
                    "Find the reference I mean with the Ibis search tool, searching for: {}\nThen cite it with the cite tool in the CSL style {}. If several match, show me the closest and ask which one; never cite from memory.",
                    serde_json::to_string(reference).unwrap_or_default(),
                    serde_json::to_string(style).unwrap_or_default(),
                ),
            )
        }
        Some("check-manuscript") => {
            let kind = argument("kind")
                .filter(|kind| KINDS.contains(kind))
                .ok_or("Invalid params: kind must be markdown, latex or typst")?;
            (
                "Check a manuscript's citations",
                format!(
                    "Check the citations in the manuscript we are working on with the Ibis check tool, with kind {kind} and its full text. Then tell me each problem it finds, where it is, and what to change."
                ),
            )
        }
        _ => return Err("Invalid params: unknown prompt"),
    };
    Ok(json!({"description": description, "messages": [{"role": "user", "content": {"type": "text", "text": text}}]}))
}

fn complete(engine: &Engine, params: &Value) -> Result<Value, &'static str> {
    let prompt = params
        .pointer("/ref/name")
        .and_then(Value::as_str)
        .filter(|_| params.pointer("/ref/type") == Some(&json!("ref/prompt")));
    let name = params.pointer("/argument/name").and_then(Value::as_str);
    let value = params
        .pointer("/argument/value")
        .and_then(Value::as_str)
        .filter(|value| value.len() <= 1024)
        .ok_or("Invalid params: complete needs an argument value")?;
    let values: Vec<String> = match (prompt, name) {
        (Some("cite"), Some("style")) => engine
            .styles(&StylesRequest {
                query: (!value.is_empty()).then(|| value.to_owned()),
                limit: MOST,
                offset: 0,
            })
            .map(|page| page.styles.into_iter().map(|style| style.id).collect())
            .unwrap_or_default(),
        (Some("cite"), Some("reference")) if !value.trim().is_empty() => keys(engine, value),
        (Some("check-manuscript"), Some("kind")) => KINDS
            .iter()
            .filter(|kind| kind.starts_with(value))
            .map(|kind| (*kind).to_owned())
            .collect(),
        (Some("cite" | "check-manuscript"), _) => Vec::new(),
        _ => return Err("Invalid params: unknown prompt or argument"),
    };
    Ok(json!({"completion": {"values": values, "hasMore": false}}))
}

/// Citation keys of the references a few words find, read through the search
/// tool so a completion shows nothing that tool would not.
fn keys(engine: &Engine, words: &str) -> Vec<String> {
    let Some(search) = super::tools::offered_tool(engine, &super::Formats::Defaults, false, Some("search")) else {
        return Vec::new();
    };
    let arguments = json!({"query": words, "limit": MOST});
    let answer = super::tools::call(
        engine,
        None,
        &super::Formats::Defaults,
        search,
        &arguments,
        &Cancellation::default(),
        None,
        None,
    );
    let mut keys = Vec::new();
    for hit in answer["structuredContent"]["hits"].as_array().into_iter().flatten() {
        // Records without a usable key have opaque refs, which are no help to type.
        let key = hit["ref"]
            .as_str()
            .and_then(|reference| reference.split_once('#'))
            .map(|(key, _)| key);
        if let Some(key) = key.filter(|key| !key.contains(':'))
            && !keys.iter().any(|known| known == key)
        {
            keys.push(key.to_owned());
        }
    }
    keys
}
