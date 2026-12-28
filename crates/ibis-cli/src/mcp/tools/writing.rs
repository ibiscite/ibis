//! Library requests and user-reviewed picker output offers.
use super::*;
use crate::mcp::Session;
use ibis_core::contract::LibraryId;
use ibis_core::contract::picker::PickerOutputKind;
use ibis_engine::LibraryInfo;
use ibis_engine::picker::assistant;
use ibis_engine::write::{AddReference, Proposal, Proposals};
use serde::Deserialize;

pub(super) const TOOLS: &[Tool] = &[
    Tool {
        name: "add_reference",
        title: "Add a reference",
        description: "mcp-add-description",
        input: || {
            json!({
                "type":"object",
                "properties": {
                    "identifier":{"type":"string","description":"DOI, arXiv ID, ISBN or PubMed ID. Needed unless fields is given."},
                    "fields":{"type":"object","description":"Optional CSL-JSON metadata, with a title if no identifier resolves."},
                    "library":{"type":"string","description":"A library id from libraries with can_add. Needed when several have it."}
                },
                "additionalProperties":false
            })
        },
        output: addition_schema,
        answer: Answer::Adds(add_reference),
    },
    Tool {
        name: "project_append",
        title: "Append a reference to a project bibliography",
        description: "mcp-append-description",
        input: || {
            json!({
                "type":"object",
                "properties":{
                    "project":{"type":"string","minLength":1,"maxLength":80,"description":"A name from projects in libraries."},
                    "ref":{"type":"string","description":"A ref from search."}
                },
                "required":["project","ref"],
                "additionalProperties":false
            })
        },
        output: addition_schema,
        answer: Answer::Adds(append_to_project),
    },
    Tool {
        name: "additions",
        title: "List your additions",
        description: "What became of the references this app asked to add: waiting for the user, added, declined or undone.",
        input: || json!({"type":"object","properties":{},"additionalProperties":false}),
        output: || {
            json!({
                "type":"object",
                "properties": {
                    "additions":{"type":"array","items":addition_schema()},
                    "provenance":{"type":"string"}
                },
                "required":["additions","provenance"]
            })
        },
        answer: Answer::Lists(additions),
    },
    Tool {
        name: "propose_edit",
        title: "Propose a reference edit",
        description: "Request one change to an existing literal BibTeX title or four-digit year. Send one request per reference. Only the person can apply it in Ibis.",
        input: || {
            json!({
                "type":"object", "properties":{
                    "ref":{"type":"string","description":"The complete checked ref from search."},
                    "field":{"type":"string","enum":["title","year"]},
                    "value":{"type":"string","minLength":1,"maxLength":1024,"description":"Plain text, without TeX commands."}
                },
                "required":["ref","field","value"], "additionalProperties":false
            })
        },
        output: output_reply,
        answer: Answer::ProposesEdit(propose_edit),
    },
    Tool {
        name: "propose_insert",
        title: "Propose a citation to insert",
        description: "Send selected references to the Ibis picker for review. The person chooses when and where to insert the citation.",
        input: output_input,
        output: output_reply,
        answer: Answer::ProposesOutput(|engine, session, args, cancel| {
            propose_output(engine, session, args, cancel, PickerOutputKind::Insert)
        }),
    },
    Tool {
        name: "propose_export",
        title: "Propose an export of references",
        description: "Propose a reference pack from selected references. The user confirms and chooses a file in the Ibis picker.",
        input: output_input,
        output: output_reply,
        answer: Answer::ProposesOutput(|engine, session, args, cancel| {
            propose_output(engine, session, args, cancel, PickerOutputKind::Export)
        }),
    },
];

fn propose_edit(
    engine: &Engine,
    session: &Session,
    args: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let (app, path) = session
        .settings_client
        .as_deref()
        .zip(session.access_path())
        .ok_or_else(|| Refusal::bad(ToolProblem::Arguments, &[]))?;
    let item = selected(engine, args, cancel)?.value;
    let snapshot = engine.snapshot()?;
    let text = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| Refusal::bad(ToolProblem::Arguments, &[]))
    };
    if text("ref")? != ibis_engine::checked_reference(&snapshot, &item) {
        return Err(Refusal::bad(ToolProblem::StaleReference, &[]));
    }
    let proposal = engine.propose_edit(path, app, &item, text("field")?, text("value")?, cancel)?;
    Ok(json!({"proposal":proposal, "message":ibis_engine::catalogue::text("ai-add-mcp-pending", None, &[])}))
}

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
    let projects = projects(session);
    if !projects.contains(&project) {
        return Err(if projects.is_empty() {
            Refusal::bad(ToolProblem::NoProject, &[])
        } else {
            Refusal::bad(ToolProblem::Project, &[("names", &projects.join(", "))])
        });
    }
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

fn additions(_: &Engine, session: &Session, _: &Map<String, Value>, _: &Cancellation) -> Result<Value, Refusal> {
    let settings = session
        .access_path()
        .ok_or_else(|| Refusal::bad(ToolProblem::Writes, &[]))?;
    // An unbound session has no trusted app identity to list by.
    let mine: Vec<_> = if let Some(app) = &session.settings_client {
        Proposals::beside(settings)
            .list()?
            .iter()
            .filter(|proposal| {
                proposal.edit.is_none() && proposal.source.as_ref().is_some_and(|source| &source.app == app)
            })
            .take(MAX_LIST)
            .map(addition)
            .collect()
    } else {
        vec![]
    };
    Ok(json!({"additions":mine,"provenance":PROVENANCE}))
}

/// Whether Ibis can add a reference to this library.
pub(super) fn can_add(engine: &Engine, library: &LibraryInfo) -> bool {
    library.zotero.is_some() || engine.takes_entries(&library.id)
}

/// The projects whose bibliography the person lets additions go to, by name.
pub(super) fn projects(session: &Session) -> Vec<String> {
    let Some(path) = session.access_path() else {
        return vec![];
    };
    let loaded = ibis_engine::settings::load(path);
    let projects = loaded.cites().map(|settings| {
        let writings = settings.device.writings.iter();
        writings
            .filter(|project| project.appends())
            .map(|project| project.name.clone())
            .collect()
    });
    projects.unwrap_or_default()
}
