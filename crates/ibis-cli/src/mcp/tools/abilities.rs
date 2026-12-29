//! The abilities an AI app gets. Their declarations say what they take; nothing
//! here knows which ability it is. An app can only ask: a person says yes in Ibis.
use super::*;
use crate::mcp::Session;
use ibis_engine::abilities::changes::{Asked, AskedStatus};
use ibis_engine::abilities::{Ability, Takes};
use ibis_engine::request::{AbilityRequest, ItemSelector};
use std::sync::LazyLock;

pub(super) static TOOLS: LazyLock<Vec<Tool>> = LazyLock::new(|| {
    let offered = ibis_engine::abilities::ALL.iter();
    offered
        .filter_map(|ability| {
            if let Some(lookup) = &ability.lookup {
                return Some(Tool {
                    name: ability.id.replace('-', "_").leak(),
                    title: lookup.title,
                    description: lookup.description,
                    input: || json!({}),
                    output: lookup.output,
                    answer: Answer::Link(ability),
                });
            }
            Some(Tool {
                name: ability.id.replace('-', "_").leak(),
                title: ability.docs,
                description: ability.for_apps?,
                input: || json!({}),
                output: writing::addition_schema,
                answer: Answer::Ability(ability),
            })
        })
        .collect()
});

pub(super) fn input(ability: &Ability) -> Value {
    let mut schema = json!({"type":"object", "properties":{}, "required":[], "additionalProperties":false});
    for takes in ability.takes {
        let (name, takes) = match takes {
            // Only a person can send something.
            Takes::Pack => continue,
            Takes::Link => ("url", json!({"type": "string"})),
            // An app never gets a file: no ability that takes one is `for_apps`.
            Takes::SecondFile | Takes::Document | Takes::Quotation | Takes::Library => continue,
            Takes::Project => (
                "project",
                json!({"type":"string","minLength":1,"maxLength":80,"description":"A name from projects in libraries."}),
            ),
            Takes::Works => (
                "refs",
                json!({"type":"array","minItems":1,"maxItems":MAX_LIST,"items":{"type":"string","description":"A ref from search."}}),
            ),
        };
        schema["properties"][name] = takes;
        if let Some(required) = schema["required"].as_array_mut() {
            required.push(json!(name));
        }
    }
    schema
}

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
    if ability.takes.contains(&Takes::Project) {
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
    if ability.takes.contains(&Takes::Works) {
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
    json!({
        "addition":asked.addition, "status":asked.status, "title":asked.title,
        "message":ibis_engine::catalogue::text(message, None, &[]), "provenance":PROVENANCE
    })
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
