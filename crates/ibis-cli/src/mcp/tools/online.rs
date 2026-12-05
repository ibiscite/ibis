//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;
use ibis_engine::{Method, Row, methods};

pub(super) const TOOLS: [Tool; 4] = [
    tool::<methods::Lookup>("lookup", "Look up a DOI or PMID"),
    tool::<methods::RetractionCheck>("retraction_check", "Check Crossref for updates"),
    tool::<methods::DeadLinkCheck>("dead_link_check", "Check web links"),
    Tool {
        description: "Find an existing Wayback snapshot for a public URL.",
        input: archive_input,
        ..tool::<methods::ArchiveLink>("archive_link", "Find a Wayback snapshot")
    },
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

pub(super) fn call(
    engine: &Engine,
    method: Method,
    arguments: &Value,
    cancel: &Cancellation,
) -> Result<ibis_engine::DispatchResult<Value>, Refusal> {
    engine.check_online_actions(cancel)?;
    if method == Method::ArchiveLink {
        let arguments = arguments
            .as_object()
            .ok_or_else(|| Refusal::bad(ToolProblem::Arguments, &[]))?;
        known(arguments, &archive_input(), "archive_link")?;
    }
    Ok(engine.dispatch(method, arguments, cancel)?)
}
