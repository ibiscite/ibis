//! MCP uses the same argument and answer types as the CLI and engine.
use super::*;
use ibis_engine::{Method, Row, methods};

pub(super) const TOOLS: [Tool; 6] = [
    tool::<methods::Lookup>("lookup", "Look up a DOI or PMID"),
    tool::<methods::RetractionCheck>("retraction_check", "Check Crossref for updates"),
    tool::<methods::DeadLinkCheck>("dead_link_check", "Check web links"),
    tool::<methods::ArchiveLink>("archive_link", "Find or request a Wayback snapshot"),
    tool::<methods::AddLookup>("add_lookup", "Add a looked-up reference"),
    tool::<methods::UndoLookup>("undo_lookup", "Undo a BibTeX addition"),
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

pub(super) fn writes(tool: &Tool) -> bool {
    matches!(tool.answer, Answer::Online(Method::AddLookup | Method::UndoLookup))
}

pub(super) fn call(
    engine: &Engine,
    method: Method,
    arguments: &Value,
    cancel: &Cancellation,
    writing: Option<&Writing<'_>>,
) -> Result<ibis_engine::DispatchResult<Value>, Refusal> {
    engine.check_online_actions(cancel)?;
    let changes = matches!(method, Method::AddLookup | Method::UndoLookup)
        || method == Method::ArchiveLink && arguments["save"] == true;
    if changes && writing.is_none() {
        return Err(Refusal::bad(ToolProblem::Writes, &[]));
    }
    Ok(engine.dispatch(method, arguments, cancel)?)
}
