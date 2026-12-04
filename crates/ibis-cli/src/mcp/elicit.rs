//! Asking the person which library's record to cite when one reference is in
//! several libraries, through their client's form (MCP multi round-trip
//! requests, 2026-07-28). Clients that cannot show a form, or older revisions,
//! get the `choose-library` answer to relay instead.
use serde_json::{Map, Value, json};

const KEY: &str = "library-";

/// Whether the client said it can show the person a form.
pub(super) fn can_ask(capabilities: Option<&Value>) -> bool {
    capabilities
        .and_then(|capabilities| capabilities.get("elicitation"))
        .and_then(Value::as_object)
        .is_some_and(|elicitation| elicitation.is_empty() || elicitation.contains_key("form"))
}

/// A retry's arguments with the person's choices in cite's items, or why the
/// retry does not answer the question it claims to. The state names the
/// original arguments and the records offered, so a retry cannot change what
/// is cited or pick a record the form did not offer; the engine checks the
/// choice revisions as for any choice.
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
    for (key, choice) in state["choices"].as_object().ok_or(STALE)? {
        let response = responses.get(key).ok_or(STALE)?;
        if response["action"] != "accept" {
            continue;
        }
        let record = response
            .pointer("/content/record")
            .filter(|record| {
                choice["records"]
                    .as_array()
                    .is_some_and(|offered| offered.contains(record))
            })
            .ok_or(STALE)?;
        let fields = key
            .strip_prefix(KEY)
            .and_then(|item| item.parse::<usize>().ok())
            .and_then(|item| arguments.get_mut("items")?.get_mut(item))
            .and_then(Value::as_object_mut)
            .ok_or(STALE)?;
        fields.remove("choose_library");
        fields.insert("record_id".into(), record.clone());
        fields.insert("choice_revision".into(), choice["revision"].clone());
    }
    Ok(arguments)
}

/// A `choose-library` answer to `arguments` as a question for the person, or
/// `None` for any other answer or when no record can be offered.
pub(super) fn question(answer: &Value, arguments: &Value) -> Option<Value> {
    let data = answer.get("structuredContent")?;
    if data["outcome"] != "choose-library" {
        return None;
    }
    let (mut requests, mut choices) = (Map::new(), Map::new());
    for choice in data["choices"].as_array()? {
        let item = choice["item"].as_u64()?;
        // Only records the engine could cite: each offered with its citation.
        let (records, options): (Vec<Value>, Vec<Value>) = choice["candidates"]
            .as_array()?
            .iter()
            .filter_map(|candidate| {
                let record = candidate.pointer("/candidate/record_id")?.as_str()?;
                let text = candidate["text"].as_str()?;
                let source = candidate
                    .pointer("/candidate/source_label")
                    .and_then(Value::as_str)
                    .unwrap_or(record);
                Some((
                    json!(record),
                    json!({"const": record, "title": format!("{source}: {text}")}),
                ))
            })
            .unzip();
        if options.is_empty() {
            return None;
        }
        let key = format!("{KEY}{item}");
        requests.insert(
            key.clone(),
            json!({"method": "elicitation/create", "params": {
                "mode": "form",
                "message": format!("Reference {} is in more than one library. Which library's record should Ibis cite?", item + 1),
                "requestedSchema": {"type": "object", "properties": {
                    "record": {"type": "string", "title": "Library", "oneOf": options},
                }, "required": ["record"]},
            }}),
        );
        choices.insert(key, json!({"revision": choice["revision"], "records": records}));
    }
    Some(json!({
        "resultType": "input_required",
        "inputRequests": requests,
        "requestState": json!({"arguments": arguments, "choices": choices}).to_string(),
    }))
}
