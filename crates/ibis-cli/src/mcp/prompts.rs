//! The prompts a person can pick in their client, `cite` and
//! `check-manuscript`, and completion of their arguments from what Ibis ships:
//! style ids from every official CSL style, and the manuscript kinds. Nothing
//! here reads a library; the prompts send the agent to the tools for that.
use super::resources::TTL_MS;
use ibis_core::{contract::TextKind, model::is_hidden};
use ibis_engine::Engine;
use ibis_engine::request::StylesRequest;
use serde_json::{Value, json};

/// The methods [`answer`] serves.
pub(super) const METHODS: [&str; 3] = ["prompts/list", "prompts/get", "completion/complete"];
/// Values one completion offers; MCP allows at most 100.
const MOST: usize = 20;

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
                {"name": "kind", "description": "markdown, quarto, latex or typst", "required": true},
            ],
        },
    ])
}

/// The answer to one of [`METHODS`], or why the request was refused.
pub(super) fn answer(engine: &Engine, method: &str, params: &Value) -> Result<Value, &'static str> {
    match method {
        // Every prompt fits on one page, so no cursor is ever handed out.
        "prompts/list" if params.get("cursor").is_none() => {
            Ok(json!({"prompts": list(), "ttlMs": TTL_MS, "cacheScope": "public"}))
        }
        "prompts/list" => Err("Invalid params: unknown cursor"),
        "prompts/get" => get(params),
        _ => complete(engine, params),
    }
}

/// An argument's text: absent, or a string a person can read in full.
fn argument<'a>(params: &'a Value, name: &str) -> Result<Option<&'a str>, &'static str> {
    match params.get("arguments").and_then(|arguments| arguments.get(name)) {
        None => Ok(None),
        Some(Value::String(text)) if !text.chars().any(is_hidden) => {
            Ok(Some(text.trim()).filter(|text| !text.is_empty()))
        }
        Some(_) => Err("Invalid params: prompt arguments are plain text"),
    }
}

fn get(params: &Value) -> Result<Value, &'static str> {
    let (description, text) = match params.get("name").and_then(Value::as_str) {
        Some("cite") => {
            let reference = argument(params, "reference")?.ok_or("Invalid params: cite needs a reference")?;
            let style = argument(params, "style")?.unwrap_or("apa");
            // A style id is a file name; anything else is not a style.
            if !style
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            {
                return Err("Invalid params: style must be a CSL style id, such as apa");
            }
            (
                "Cite from my library",
                format!(
                    "Search my library with the Ibis search tool for the words I typed, given here as JSON text: {}\nUse the cite tool and the CSL style {style} only for a reference in hits. Never cite from memory or from closest_passages. If several references match, or the one hit is partial or a typo match, show me what you found and ask which one I mean.",
                    serde_json::to_string(reference).unwrap_or_default(),
                ),
            )
        }
        Some("check-manuscript") => {
            let kind = argument(params, "kind")?
                .filter(|kind| TextKind::from_name(kind).is_some())
                .ok_or("Invalid params: kind must be markdown, quarto, latex or typst")?;
            (
                "Check a manuscript's citations",
                format!(
                    "Check the citations in the manuscript we are working on with the Ibis check tool, with kind {kind} and its full text. If the manuscript is too large to send, tell me to run ibis check on the file instead. Then tell me each problem it finds, where it is, and what to change."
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
    let (values, total) = match (prompt, name) {
        (Some("cite"), Some("style")) => {
            let page = engine
                .styles(&StylesRequest {
                    query: (!value.is_empty()).then(|| value.to_owned()),
                    limit: MOST,
                    offset: 0,
                })
                .map_err(|_| "Invalid params: no style matches")?;
            let ids: Vec<String> = page.styles.into_iter().map(|style| style.id).collect();
            (ids, page.total)
        }
        (Some("check-manuscript"), Some("kind")) => {
            let kinds: Vec<String> = TextKind::ALL
                .into_iter()
                .filter_map(|kind| match json!(kind) {
                    Value::String(kind) if kind.starts_with(value) => Some(kind),
                    _ => None,
                })
                .collect();
            let total = kinds.len();
            (kinds, total)
        }
        // A reference is the person's own words; the search tool finds it.
        (Some("cite"), Some("reference")) => (Vec::new(), 0),
        _ => return Err("Invalid params: unknown prompt or argument"),
    };
    Ok(json!({"completion": {"values": values, "total": total, "hasMore": total > MOST}}))
}
