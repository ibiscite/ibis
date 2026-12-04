//! Asking the person for what only they know, through their client's form
//! (MCP multi round-trip requests, 2026-07-28): the page of a quotation an
//! agent cites without one. Clients that cannot show a form, and older
//! revisions, get cite's refusal to relay instead.
use ibis_core::model::is_hidden;
use serde_json::{Map, Value, json};

const KEY: &str = "locator-";

/// Whether the client said it can show the person a form.
pub(super) fn can_ask(capabilities: Option<&Value>) -> bool {
    capabilities
        .and_then(|capabilities| capabilities.get("elicitation"))
        .and_then(Value::as_object)
        .is_some_and(|elicitation| elicitation.is_empty() || elicitation.contains_key("form"))
}

/// The cite items that back a quotation and give no locator, by index.
fn unlocated(arguments: &Value) -> Vec<(usize, &str)> {
    let Some(items) = arguments.get("items").and_then(Value::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| item["quotation"] == true && item.get("locator").is_none())
        .filter_map(|(index, item)| Some((index, item["ref"].as_str()?)))
        .collect()
}

/// A question for the person before citing `arguments`, or `None` when
/// nothing is missing.
pub(super) fn question(arguments: &Value) -> Option<Value> {
    let missing = unlocated(arguments);
    if missing.is_empty() {
        return None;
    }
    let mut requests = Map::new();
    for (index, reference) in &missing {
        // The key a person knows, not the ref's opaque suffix; the agent wrote
        // it, so an odd one is named by its place instead.
        let key = reference.split('#').next().unwrap_or(reference);
        let source =
            if key.is_empty() || key.chars().count() > 64 || key.chars().any(|c| c.is_control() || is_hidden(c)) {
                format!("reference {}", index + 1)
            } else {
                key.to_owned()
            };
        requests.insert(
            format!("{KEY}{index}"),
            json!({"method": "elicitation/create", "params": {
                "mode": "form",
                "message": format!("The quotation from {source} needs its page. Which page or other place in the source is it from?"),
                "requestedSchema": {"type": "object", "properties": {
                    "locator": {"type": "string", "title": "Page", "description": "Such as 12, p. 12, 12-14 or ch. 3", "minLength": 1, "maxLength": 100},
                }, "required": ["locator"]},
            }}),
        );
    }
    let items: Vec<usize> = missing.iter().map(|(index, _)| *index).collect();
    Some(json!({
        "resultType": "input_required",
        "inputRequests": requests,
        "requestState": json!({"arguments": arguments, "items": items}).to_string(),
    }))
}

/// A retry's arguments with the person's answers as locators, or why the
/// retry does not answer the question it claims to. The state names the
/// original arguments, so a retry cannot change what is cited; a declined
/// question leaves its item as it was, for cite to refuse.
pub(super) fn answered(params: &Value, arguments: &Value) -> Result<Value, &'static str> {
    const STALE: &str = "Invalid params: requestState does not belong to this request";
    let state = params
        .get("requestState")
        .and_then(Value::as_str)
        .and_then(|state| serde_json::from_str::<Value>(state).ok())
        .filter(|state| &state["arguments"] == arguments)
        .ok_or(STALE)?;
    let responses = params.get("inputResponses").and_then(Value::as_object).ok_or(STALE)?;
    let mut arguments = arguments.clone();
    for index in state["items"].as_array().ok_or(STALE)? {
        let index = index.as_u64().ok_or(STALE)? as usize;
        let response = responses.get(&format!("{KEY}{index}")).ok_or(STALE)?;
        if response["action"] != "accept" {
            continue;
        }
        let locator = response
            .pointer("/content/locator")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|locator| !locator.is_empty())
            .ok_or(STALE)?;
        let item = arguments
            .get_mut("items")
            .and_then(|items| items.get_mut(index))
            .and_then(Value::as_object_mut)
            .ok_or(STALE)?;
        item.insert("locator".into(), json!(locator));
    }
    Ok(arguments)
}
