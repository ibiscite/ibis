//! Asking the person for what only they know, through their client's form
//! (MCP multi round-trip requests, 2026-07-28): the page of a quotation an
//! agent cites without one. Clients that cannot show a form, and older
//! revisions, get cite's refusal to relay instead.
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

const KEY: &str = "locator-";
const STALE: &str = "Invalid params: requestState does not belong to this request";
/// The longest answer the form takes, in characters.
const MAX_ANSWER: usize = 100;

/// Whether the client said it can show the person a form.
pub(super) fn can_ask(capabilities: Option<&Value>) -> bool {
    capabilities
        .and_then(|capabilities| capabilities.get("elicitation"))
        .and_then(Value::as_object)
        .is_some_and(|elicitation| elicitation.is_empty() || elicitation.contains_key("form"))
}

/// The cite items, by index, that back a quotation and give no locator,
/// leaving out those the person already declined to answer.
pub(super) fn unlocated(arguments: &Value, declined: &[usize]) -> Vec<usize> {
    arguments
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(index, item)| item["quotation"] == true && item.get("locator").is_none() && !declined.contains(index))
        .map(|(index, _)| index)
        .collect()
}

/// The arguments with a stand-in page for each missing one, to check the
/// rest of the request before the person is asked anything.
pub(super) fn trial(arguments: &Value, missing: &[usize]) -> Value {
    let mut trial = arguments.clone();
    for index in missing {
        if let Some(item) = trial["items"].get_mut(*index).and_then(Value::as_object_mut) {
            item.insert("locator".into(), json!("1"));
        }
    }
    trial
}

/// What the person has answered so far, carried from round to round in the
/// request state.
#[derive(Default)]
pub(super) struct Answers {
    /// Each answered item's index and locator.
    pub given: Map<String, Value>,
    pub declined: Vec<usize>,
}

/// One form for each quotation, named by the work the library holds:
/// `asks` pairs an item's index with that name. `original` is the request
/// as the client sent it, which every retry repeats.
pub(super) fn question(original: &Value, asks: &[(usize, String)], answers: &Answers) -> Value {
    let mut requests = Map::new();
    for (index, work) in asks {
        let number = index + 1;
        let message = if work.is_empty() {
            format!(
                "Item {number} of this citation is a quotation. Which page or other place in the source is it from?"
            )
        } else {
            format!("Item {number} of this citation quotes {work}. Which page or other place in the source is it from?")
        };
        requests.insert(
            format!("{KEY}{index}"),
            json!({"method": "elicitation/create", "params": {
                "mode": "form",
                "message": message,
                "requestedSchema": {"type": "object", "properties": {
                    "locator": {"type": "string", "title": "Page", "description": "Such as 12, p. 12, 12-14 or ch. 3", "minLength": 1, "maxLength": MAX_ANSWER},
                }, "required": ["locator"]},
            }}),
        );
    }
    json!({
        "resultType": "input_required",
        "inputRequests": requests,
        "requestState": json!({
            "arguments": fingerprint(original),
            "given": answers.given,
            "declined": answers.declined,
        })
        .to_string(),
    })
}

/// The arguments' digest, so the state names them without carrying them
/// back and forth: the same JSON in any key order gives the same digest.
fn fingerprint(arguments: &Value) -> String {
    fn canonical(value: &Value, out: &mut String) {
        match value {
            Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for (index, key) in keys.into_iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push_str(&Value::String(key.clone()).to_string());
                    out.push(':');
                    canonical(&map[key], out);
                }
                out.push('}');
            }
            Value::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    canonical(item, out);
                }
                out.push(']');
            }
            other => out.push_str(&other.to_string()),
        }
    }
    let mut text = String::new();
    canonical(arguments, &mut text);
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// A retry's arguments with the person's answers, this round's and those
/// carried in the state, as locators. The state names the original
/// arguments by digest, so a retry cannot change what is cited; only items
/// that lack a page are answered, so no answer replaces a page the agent
/// gave. A question left unanswered is asked again.
pub(super) fn answered(params: &Value, original: &Value) -> Result<(Value, Answers), &'static str> {
    const ANSWER: &str = "Invalid params: an accepted answer needs a locator of 1 to 100 characters";
    let state = params
        .get("requestState")
        .and_then(Value::as_str)
        .and_then(|state| serde_json::from_str::<Value>(state).ok())
        .filter(|state| state["arguments"] == fingerprint(original))
        .ok_or(STALE)?;
    let declined = state["declined"]
        .as_array()
        .ok_or(STALE)?
        .iter()
        .map(|index| {
            index
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .ok_or(STALE)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut answers = Answers {
        given: state["given"].as_object().cloned().ok_or(STALE)?,
        declined,
    };
    let responses = params.get("inputResponses").and_then(Value::as_object).ok_or(STALE)?;
    let readable = |locator: Option<&str>| {
        locator
            .map(str::trim)
            .filter(|locator| !locator.is_empty() && locator.chars().count() <= MAX_ANSWER)
            .map(str::to_owned)
    };
    for index in unlocated(original, &answers.declined) {
        let Some(response) = responses.get(&format!("{KEY}{index}")) else {
            continue;
        };
        match response["action"].as_str() {
            Some("accept") => {
                let locator = readable(response.pointer("/content/locator").and_then(Value::as_str)).ok_or(ANSWER)?;
                answers.given.insert(index.to_string(), json!(locator));
            }
            Some("decline" | "cancel") => answers.declined.push(index),
            _ => return Err("Invalid params: an answer's action is accept, decline or cancel"),
        }
    }
    let open = unlocated(original, &[]);
    let mut arguments = original.clone();
    for (index, locator) in &answers.given {
        let index = index.parse::<usize>().map_err(|_| STALE)?;
        let locator = readable(locator.as_str()).ok_or(ANSWER)?;
        if open.contains(&index) {
            arguments["items"][index]["locator"] = json!(locator);
        }
    }
    Ok((arguments, answers))
}
