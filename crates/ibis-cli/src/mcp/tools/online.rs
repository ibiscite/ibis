//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;
use ibis_core::contract::settings::OnlineService;
use std::path::PathBuf;

pub(super) fn lookup_input() -> Value {
    let mut schema = restricted(Method::Lookup, &["identifier", "style"]);
    schema["required"] = json!(["identifier"]);
    schema["properties"]["identifier"] = json!({
        "type": "string", "minLength": 1, "description": "An identifier, public URL, pasted citation or search phrase."
    });
    schema
}

use ibis_engine::actions::CheckInput;

pub(super) fn service(method: Method) -> Option<OnlineService> {
    method.online_check()?.1
}

pub(super) fn reads_only_libraries(method: Method) -> bool {
    matches!(method.online_check(), Some((CheckInput::Library, _)))
}

fn value_argument(method: Method) -> &'static str {
    if matches!(method.online_check(), Some((CheckInput::Url, _))) {
        "url"
    } else {
        "identifier"
    }
}

/// An app that may not look in the library is offered only the value it sends.
pub(super) fn value_only(method: Method, schema: &mut Value) {
    if method.online_check().is_none() {
        return;
    }
    let value = value_argument(method);
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.retain(|name, _| name == value);
    }
    schema["required"] = json!([value]);
}

pub(super) fn doi_input() -> Value {
    target_input(Some(("identifier", "One DOI or doi.org link.")))
}

pub(super) fn link_input() -> Value {
    target_input(Some(("url", "One public web link.")))
}

pub(super) fn records_input() -> Value {
    target_input(None)
}

fn target_input(value: Option<(&str, &str)>) -> Value {
    let files = if value.is_some() {
        "The absolute path of a saved manuscript or .bib file in the folder of a library or project file the person chose; it is never changed."
    } else {
        "The absolute path of a saved .bib file in the folder of a library or project file the person chose; it is never changed."
    };
    let mut schema = json!({
        "type": "object",
        "properties": {
            "path": {"type": "string", "minLength": 1, "description": files},
            "library": {"type": "string", "minLength": 1, "description": "A library id from libraries. With no argument, every open library is checked."}
        },
        "additionalProperties": false
    });
    if let Some((name, description)) = value {
        schema["properties"][name] = json!({"type": "string", "minLength": 1, "description": description});
    }
    schema
}

/// What a check works on, from its plain arguments: one value, a file by its
/// path, one library, or every open library. `None` for any other tool.
pub(super) fn target(method: Method, arguments: &Map<String, Value>) -> Result<Option<CheckScope>, Refusal> {
    if method.online_check().is_none() {
        return Ok(None);
    }
    let refused = || Refusal::bad(ToolProblem::Target, &[("value", value_argument(method))]);
    let mut given = arguments.iter();
    let Some((name, value)) = given.next() else {
        return Ok(Some(CheckScope::Library { library: None }));
    };
    let value = value
        .as_str()
        .filter(|value| !value.trim().is_empty() && given.next().is_none());
    let value = value.ok_or_else(refused)?;
    Ok(Some(match name.as_str() {
        "library" => CheckScope::Library {
            library: Some(serde_json::from_value(json!(value)).map_err(|_| refused())?),
        },
        "path" => {
            let path = PathBuf::from(value);
            let bib = path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case("bib"));
            if !path.is_absolute() || (!bib && reads_only_libraries(method)) {
                return Err(if reads_only_libraries(method) {
                    Refusal::bad(ToolProblem::BibPath, &[])
                } else {
                    refused()
                });
            }
            if bib {
                CheckScope::Bib { path }
            } else {
                CheckScope::Manuscript { document: path }
            }
        }
        _ if name == value_argument(method) && !reads_only_libraries(method) => CheckScope::One {
            value: value.to_owned(),
        },
        _ => return Err(refused()),
    }))
}
