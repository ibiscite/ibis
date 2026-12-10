//! Add-only library tools and user-reviewed picker output offers.
use super::*;
use crate::mcp::Session;
use ibis_core::contract::LibraryId;
use ibis_core::contract::picker::PickerOutputKind;
use ibis_engine::picker::assistant;
use ibis_engine::write::{AddReference, Proposal, Proposals};
use serde::Deserialize;

pub(in crate::mcp) const ADD_TOOLS: [Tool; 3] = [
    Tool {
        name: "add_reference",
        title: "Add a reference",
        description: "Add a new reference by DOI, arXiv ID, ISBN, or PubMed ID. A verified match is added immediately. Supplied metadata the catalogue cannot verify needs confirmation in Ibis. Existing references never change.",
        input: || {
            json!({
                "type":"object",
                "properties": {
                    "identifier":{"type":"string","description":"DOI, arXiv ID, ISBN or PubMed ID."},
                    "fields":{"type":"object","description":"Optional CSL-JSON metadata, with a title if no identifier resolves."},
                    "library":{"type":"string","description":"A library ID from additions. Required if multiple writable libraries are open."}
                },
                "anyOf":[{"required":["identifier"]},{"required":["fields"]}],
                "additionalProperties":false
            })
        },
        output: addition_schema,
        reads_library: |_| true,
        answer: Answer::Adds(add_reference),
    },
    Tool {
        name: "project_append",
        title: "Append a reference to a project bibliography",
        description: "Append a library reference to a saved project's append-enabled .bib file. Use the exact project name, and a ref from search. Ibis asks for confirmation if the record cannot be verified.",
        input: || {
            json!({
                "type":"object",
                "properties":{"project":{"type":"string","minLength":1,"maxLength":80},"ref":{"type":"string"}},
                "required":["project","ref"],
                "additionalProperties":false
            })
        },
        output: addition_schema,
        reads_library: |_| true,
        answer: Answer::Adds(append_to_project),
    },
    Tool {
        name: "additions",
        title: "List addition targets and statuses",
        description: "Find the IDs of open writable libraries, and statuses for this connected app's recent addition requests.",
        input: || json!({"type":"object","properties":{},"additionalProperties":false}),
        output: || {
            json!({
                "type":"object",
                "properties": {
                    "additions":{"type":"array","items":addition_schema()},
                    "libraries":{"type":"array","items":{"type":"object","required":["library","kind","references"]}},
                    "provenance":{"type":"string"}
                },
                "required":["additions","libraries","provenance"]
            })
        },
        reads_library: |_| false,
        answer: Answer::Lists(additions),
    },
];

pub(in crate::mcp) const OUTPUT_TOOLS: [Tool; 2] = [
    Tool {
        name: "propose_insert",
        title: "Propose a citation to insert",
        description: "Send selected references to the Ibis picker for review. The person chooses when and where to insert the citation.",
        input: output_input,
        output: output_reply,
        reads_library: |_| true,
        answer: Answer::ProposesOutput(propose_insert),
    },
    Tool {
        name: "propose_export",
        title: "Propose an export of references",
        description: "Propose a reference pack from selected references. The user confirms and chooses a file in the Ibis picker.",
        input: output_input,
        output: output_reply,
        reads_library: |_| true,
        answer: Answer::ProposesOutput(propose_export),
    },
];

fn output_input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "refs": {
                "type": "array", "minItems": 1, "maxItems": assistant::MAX_ITEMS,
                "items": {"type": "string", "description": "A ref from search."}
            }
        },
        "required": ["refs"],
        "additionalProperties": false
    })
}

fn output_reply() -> Value {
    json!({
        "type": "object",
        "properties": {
            "proposal": {"type": "string"},
            "message": {"type": "string"}
        },
        "required": ["proposal", "message"]
    })
}

fn propose_insert(
    engine: &Engine,
    session: &crate::mcp::Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    propose_output(engine, session, arguments, cancel, PickerOutputKind::Insert)
}

fn propose_export(
    engine: &Engine,
    session: &crate::mcp::Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    propose_output(engine, session, arguments, cancel, PickerOutputKind::Export)
}

fn propose_output(
    engine: &Engine,
    session: &crate::mcp::Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
    kind: PickerOutputKind,
) -> Result<Value, Refusal> {
    let (app, path) = session
        .settings_client
        .as_deref()
        .zip(session.access_path())
        .ok_or_else(|| EngineError::new(ErrorCode::BadInput))?;
    let refs = arguments
        .get("refs")
        .and_then(Value::as_array)
        .filter(|refs| (1..=assistant::MAX_ITEMS).contains(&refs.len()))
        .ok_or_else(|| Refusal::bad(ToolProblem::Items, &[]))?;
    let items = refs
        .iter()
        .map(|reference| {
            let arguments = Map::from_iter([("ref".to_owned(), reference.clone())]);
            selected(engine, &arguments, cancel).map(|found| found.value.object.id().clone())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let proposal = assistant::propose(engine, path, app, kind, items)?;
    Ok(json!({
        "proposal": proposal,
        "message": ibis_engine::catalogue::text("mcp-proposed-output", None, &[])
    }))
}

/// Every tool, as `fixtures/mcp-tools.json` documents them.
#[cfg(test)]
pub(super) fn full_list() -> Value {
    Value::Array(
        TOOLS
            .iter()
            .chain(reading::READING_TOOLS.iter())
            .chain(ADD_TOOLS.iter())
            .chain(OUTPUT_TOOLS.iter())
            .chain(online::TOOLS.iter())
            .map(|tool| entry(tool, true))
            .collect(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    identifier: Option<String>,
    #[serde(default)]
    fields: Map<String, Value>,
    library: Option<LibraryId>,
}

fn add_reference(
    engine: &Engine,
    session: &Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let Input {
        identifier,
        fields,
        library,
    } = serde_json::from_value(Value::Object(arguments.clone()))
        .map_err(|_| Refusal::bad(ToolProblem::Arguments, &[]))?;
    if identifier.is_none() && fields.is_empty() {
        return Err(Refusal::bad(ToolProblem::Arguments, &[]));
    }
    add(
        engine,
        session,
        AddReference::Library {
            library,
            identifier,
            fields,
        },
        cancel,
    )
}

fn append_to_project(
    engine: &Engine,
    session: &Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let project = arguments
        .get("project")
        .and_then(Value::as_str)
        .ok_or_else(|| Refusal::bad(ToolProblem::Arguments, &[]))?
        .to_owned();
    let item = selected(engine, arguments, cancel)?.value.object.id().clone();
    add(engine, session, AddReference::Project { project, item }, cancel)
}

fn add(engine: &Engine, session: &Session, request: AddReference, cancel: &Cancellation) -> Result<Value, Refusal> {
    let settings = session
        .access_path()
        .ok_or_else(|| Refusal::bad(ToolProblem::Writes, &[]))?;
    let proposal = engine.add_from_ai(
        settings,
        session.settings_client.as_deref(),
        session.client.as_deref().unwrap_or_default(),
        request,
        cancel,
    )?;
    Ok(addition(&proposal))
}

fn addition_schema() -> Value {
    json!({
        "type":"object",
        "properties": {
            "addition":{"type":"string"}, "status":{"type":"string"}, "title":{"type":"string"},
            "key":{"type":"string"}, "message":{"type":"string"}, "provenance":{"type":"string"}
        },
        "required":["addition","status","title","message","provenance"]
    })
}

fn addition(proposal: &Proposal) -> Value {
    use ibis_engine::write::Status;
    let message = match proposal.status {
        Status::Pending => "ai-add-mcp-pending",
        Status::Writing => "ai-add-mcp-writing",
        Status::Applied | Status::Kept => "ai-add-mcp-added",
        Status::Rejected => "ai-add-mcp-rejected",
        Status::Undone => "ai-add-mcp-removed",
    };
    let mut reply = json!({
        "addition":proposal.id, "status":proposal.status, "title":proposal.title(),
        "message":ibis_engine::catalogue::text(message, None, &[]), "provenance":PROVENANCE
    });
    if matches!(proposal.status, Status::Applied | Status::Kept)
        && let Some(key) = proposal.receipt.as_ref().and_then(|receipt| receipt.bibtex_key())
    {
        reply["key"] = json!(key);
    }
    reply
}

fn additions(engine: &Engine, session: &Session, _: &Map<String, Value>, _: &Cancellation) -> Result<Value, Refusal> {
    let settings = session
        .access_path()
        .ok_or_else(|| Refusal::bad(ToolProblem::Writes, &[]))?;
    // An unbound session has no trusted app identity to list by.
    let mine: Vec<_> = if let Some(app) = &session.settings_client {
        Proposals::beside(settings)
            .list()?
            .iter()
            .filter(|proposal| proposal.source.as_ref().is_some_and(|source| &source.app == app))
            .take(MAX_LIST)
            .map(addition)
            .collect()
    } else {
        vec![]
    };
    let libraries: Vec<_> = engine
        .libraries()?
        .libraries
        .into_iter()
        .filter(|library| {
            library.zotero.is_some()
                || library
                    .capabilities
                    .contains(&ibis_sources::SourceCapability::Proposals)
        })
        .map(|library| json!({"library":library.id,"kind":library.kind,"references":library.objects}))
        .collect();
    Ok(json!({"additions":mine,"libraries":libraries,"provenance":PROVENANCE}))
}
