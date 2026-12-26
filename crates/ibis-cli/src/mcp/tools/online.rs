//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;
use ibis_core::contract::settings::OnlineService;
use std::path::PathBuf;

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        description: "Look up an identifier, public URL or search phrase, or read a pasted citation or reference. A search phrase answers with `choices`: ask the person which work they mean.",
        input: lookup_input,
        ..tool::<methods::Lookup>("lookup", "Look up a reference")
    },
    Tool {
        description: "Check Crossref for retractions, corrections and expressions of concern: one DOI, a manuscript or .bib file, or a library.",
        input: doi_input,
        ..tool::<methods::RetractionCheck>("retraction_check", "Check Crossref for updates")
    },
    Tool {
        description: "Check that web links still open and follow their redirects: one link, a manuscript or .bib file, or a library.",
        input: link_input,
        ..tool::<methods::DeadLinkCheck>("dead_link_check", "Check web links")
    },
    Tool {
        description: "Find an existing Wayback snapshot for a public URL.",
        input: archive_input,
        ..tool::<methods::ArchiveLink>("archive_link", "Find a Wayback snapshot")
    },
    Tool {
        description: "Find a free, legal copy with Unpaywall for one DOI, or for the works of a manuscript, .bib file or library.",
        input: doi_input,
        ..tool::<methods::OpenAccess>("open_access", "Find a free copy with Unpaywall")
    },
    Tool {
        description: "Check every DOI and ISBN of a library or .bib file, and suggest fixes without writing them.",
        input: records_input,
        ..tool::<methods::CheckIdentifiers>("check_identifiers", "Check DOIs and ISBNs")
    },
    Tool {
        description: "Suggest fuller author names from ORCID for a library or .bib file, without writing them.",
        input: records_input,
        ..tool::<methods::SuggestNames>("suggest_names", "Suggest author names from ORCID")
    },
];

const fn tool<M: Row>(name: &'static str, title: &'static str) -> Tool {
    Tool {
        name,
        ..action::<M>(title, None)
    }
}

fn archive_input() -> Value {
    restricted(Method::ArchiveLink, &["url"])
}

fn lookup_input() -> Value {
    let mut schema = restricted(Method::Lookup, &["identifier", "style"]);
    schema["required"] = json!(["identifier"]);
    schema["properties"]["identifier"] = json!({
        "type": "string", "minLength": 1, "description": "An identifier, public URL, pasted citation or search phrase."
    });
    schema
}

/// The service a check can do nothing without. The others still check what
/// they can on this computer, or ask several.
pub(super) fn service(method: Method) -> Option<OnlineService> {
    match method {
        Method::RetractionCheck => Some(OnlineService::Crossref),
        Method::OpenAccess => Some(OnlineService::Unpaywall),
        Method::SuggestNames => Some(OnlineService::Orcid),
        Method::DeadLinkCheck => Some(OnlineService::Websites),
        _ => None,
    }
}

/// These review whole records, so without the library there is nothing to ask.
pub(super) fn reads_only_libraries(method: Method) -> bool {
    matches!(method, Method::CheckIdentifiers | Method::SuggestNames)
}

/// The argument that holds one value to check.
fn value_argument(method: Method) -> &'static str {
    if method == Method::DeadLinkCheck {
        "url"
    } else {
        "identifier"
    }
}

fn checks(method: Method) -> bool {
    matches!(
        method,
        Method::RetractionCheck
            | Method::DeadLinkCheck
            | Method::OpenAccess
            | Method::CheckIdentifiers
            | Method::SuggestNames
    )
}

/// An app that may not look in the library is offered only the value it sends.
pub(super) fn value_only(method: Method, schema: &mut Value) {
    if !checks(method) {
        return;
    }
    let value = value_argument(method);
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.retain(|name, _| name == value);
    }
    schema["required"] = json!([value]);
}

fn doi_input() -> Value {
    target_input(Some(("identifier", "One DOI or doi.org link.")))
}

fn link_input() -> Value {
    target_input(Some(("url", "One public web link.")))
}

fn records_input() -> Value {
    target_input(None)
}

fn target_input(value: Option<(&str, &str)>) -> Value {
    let files = if value.is_some() {
        "The absolute path of a saved manuscript or .bib file; it is never changed."
    } else {
        "The absolute path of a saved .bib file; it is never changed."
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
    if !checks(method) {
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
