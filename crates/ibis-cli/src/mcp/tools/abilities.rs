//! The abilities an AI app gets. Their declarations say what they take; nothing
//! here knows which ability it is. An app can only ask: a person says yes in Ibis.
use super::*;
use crate::mcp::Session;
use ibis_engine::abilities::changes::{Asked, AskedStatus};
use ibis_engine::abilities::{Ability, AppTool};
use ibis_engine::request::{AbilityRequest, ItemSelector};
use std::sync::LazyLock;

pub(super) static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let offered = ibis_engine::abilities::ALL.iter();
    offered
        .filter_map(|ability| {
            Some(match ability.for_apps? {
                AppTool::Add { name, title, description, input } => Tool {
                    name, title, description, input,
                    output: writing::addition_schema,
                    answer: Answer::Adds(writing::add_reference),
                },
                AppTool::Edit { name, title, description, input } => Tool {
                    name, title, description, input,
                    output: writing::output_reply,
                    answer: Answer::ProposesEdit(writing::propose_edit),
                },
                AppTool::Lookup { name } => {
                    let lookup = ability.lookup.as_ref()?;
                    Tool {
                        name,
                        title: lookup.title,
                        description: lookup.description,
                        input: || json!({"type":"object","properties":{"url":{"type":"string"}},"required":["url"],"additionalProperties":false}),
                        output: lookup.output,
                        answer: Answer::Link(ability),
                    }
                }
                AppTool::Propose { name, description } => Tool {
                    name, description,
                    title: ability.docs,
                    input: || json!({"type":"object", "properties":{
                        "project": {"type":"string","minLength":1,"maxLength":80,"description":"A name from projects in libraries."},
                        "refs": {"type":"array","minItems":1,"maxItems":MAX_LIST,"items":{"type":"string","description":"A ref from search."}}
                    }, "required":["project","refs"], "additionalProperties":false}),
                    output: writing::addition_schema,
                    answer: Answer::Ability(ability),
                },
            })
        })
        .collect()
});

pub(super) fn ask(
    engine: &Engine,
    session: &Session,
    ability: &'static Ability,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let settings = session
        .access_path()
        .ok_or_else(|| Refusal::bad(ToolProblem::Writes, &[]))?;
    let wrong = || Refusal::bad(ToolProblem::Arguments, &[]);
    let mut request = AbilityRequest::of(ability.id);
    {
        let project = arguments.get("project").and_then(Value::as_str).ok_or_else(wrong)?;
        let projects = writing::projects(session);
        if !projects.iter().any(|name| name == project) {
            return Err(if projects.is_empty() {
                Refusal::bad(ToolProblem::NoProject, &[])
            } else {
                Refusal::bad(ToolProblem::Project, &[("names", &projects.join(", "))])
            });
        }
        request.project = Some(project.to_owned());
    }
    {
        let refs = arguments.get("refs").and_then(Value::as_array).ok_or_else(wrong)?;
        if refs.is_empty() || refs.len() > MAX_LIST {
            return Err(wrong());
        }
        for reference in refs {
            let one = Map::from_iter([("ref".to_owned(), reference.clone())]);
            let found = selected(engine, &one, cancel)?.value;
            request.items.push(ItemSelector::Id(found.object.id().clone()));
        }
    }
    let source = ibis_engine::write::source(
        session.settings_client.as_deref(),
        session.client.as_deref().unwrap_or_default(),
    );
    let engine = engine.clone().with_online_settings(settings.to_path_buf());
    Ok(asked(&engine.ability_for_app(ability, &request, source, cancel)?))
}

pub(super) fn asked(asked: &Asked) -> Value {
    let message = match asked.status {
        AskedStatus::Nothing => "ai-change-mcp-nothing",
        AskedStatus::Pending => "ai-add-mcp-pending",
        AskedStatus::Applied => "ai-add-mcp-added",
        AskedStatus::Unknown => "ai-change-mcp-unknown",
        AskedStatus::Rejected => "ai-add-mcp-rejected",
        AskedStatus::Undone => "ai-add-mcp-removed",
    };
    let mut answer = json!({
        "addition":asked.addition, "status":asked.status, "title":asked.title,
        "message":ibis_engine::catalogue::text(message, None, &[]), "provenance":PROVENANCE
    });
    if !asked.notices.is_empty() {
        answer["notices"] = json!(asked.notices);
    }
    answer
}

#[test]
fn link_tools_accept_only_the_url_and_never_a_publication_flag() {
    for tool in TOOLS.iter().filter(|tool| matches!(tool.answer, Answer::Link(_))) {
        let schema = tool.input();
        let request = json!({"url": "https://example.invalid/paper"});
        let fields = request.as_object().unwrap();
        assert!(known(fields, &schema, tool.name).is_ok());
        for key in ["save", "publish", "yes", "document", "items"] {
            let mut with_extra = fields.clone();
            with_extra.insert(key.into(), json!(true));
            assert!(known(&with_extra, &schema, tool.name).is_err());
        }
    }
}
