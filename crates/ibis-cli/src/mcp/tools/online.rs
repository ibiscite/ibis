//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;
use ibis_engine::{Method, Row, methods};

pub(super) const TOOLS: [Tool; 7] = [
    Tool {
        description: "Look up an identifier, public URL or search phrase, or read a pasted citation or reference.",
        input: lookup_input,
        ..tool::<methods::Lookup>("lookup", "Look up a reference")
    },
    tool::<methods::RetractionCheck>("retraction_check", "Check Crossref for updates"),
    tool::<methods::DeadLinkCheck>("dead_link_check", "Check web links"),
    Tool {
        description: "Find an existing Wayback snapshot for a public URL.",
        input: archive_input,
        ..tool::<methods::ArchiveLink>("archive_link", "Find a Wayback snapshot")
    },
    tool::<methods::OpenAccess>("open_access", "Find a free copy with Unpaywall"),
    tool::<methods::CheckIdentifiers>("check_identifiers", "Check DOIs and ISBNs"),
    tool::<methods::SuggestNames>("suggest_names", "Suggest author names from ORCID"),
];

const fn tool<M: Row>(name: &'static str, title: &'static str) -> Tool {
    Tool {
        name,
        title,
        description: M::DOCS,
        input: || M::METHOD.params_schema(),
        output: || M::METHOD.result_schema(),
        reads_library: |_| false,
        answer: Answer::Online(M::METHOD),
    }
}

fn archive_input() -> Value {
    let mut schema = Method::ArchiveLink.params_schema();
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.remove("save");
    }
    schema
}

fn lookup_input() -> Value {
    let mut schema = Method::Lookup.params_schema();
    if let Some(properties) = schema["properties"].as_object_mut() {
        properties.remove("pdf");
    }
    schema["required"] = serde_json::json!(["identifier"]);
    schema
}

pub(super) fn call(
    engine: &Engine,
    tool: &Tool,
    method: Method,
    arguments: &Value,
    cancel: &Cancellation,
) -> Result<ibis_engine::DispatchResult<Value>, Refusal> {
    engine.check_online_actions(cancel)?;
    let arguments_map = arguments
        .as_object()
        .ok_or_else(|| Refusal::bad(ToolProblem::Arguments, &[]))?;
    known(arguments_map, &(tool.input)(), tool.name)?;
    Ok(engine.dispatch(method, arguments, cancel)?)
}
