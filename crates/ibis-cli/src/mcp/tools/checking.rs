//! `check`: a manuscript's citations against the user's library and,
//! when sent, a reference set's records (docs/reference-set.md). The agent
//! sends the text, or the path of a saved manuscript, which is read under the
//! local-file rules and parsed only in the document child (decision 0060).
//! The answer names keys and places, never the manuscript's text.
use super::*;
use ibis_core::contract::TextKind;
use ibis_engine::{CheckRequest, CheckResult, DocumentChecked, Finding};

/// Findings one answer lists at most; `more` counts the rest.
pub const MAX_FINDINGS: usize = 200;
/// The longest citation key a finding names; longer ones are manuscript text.
const MAX_KEY: usize = 100;

pub(super) fn check_input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": {"type": "string", "minLength": 1, "description": "The manuscript's whole text, as saved. Needs kind."},
            "kind": {
                "type": "string",
                "enum": TextKind::ALL,
                "description": "Use markdown for Markdown or R Markdown, quarto for Quarto, latex for LaTeX, or typst for Typst."
            },
            "path": {
                "type": "string",
                "minLength": 1,
                "description": "Instead of text: the absolute path of a saved .md, .qmd, .Rmd, .tex, .typ, .docx or .odt manuscript."
            },
            "set": {
                "type": "array",
                "items": {"type": "object"},
                "description": "A reference set: the CSL-JSON records the manuscript was written against, as its references.json holds them."
            }
        },
        "oneOf": [{"required": ["text", "kind"]}, {"required": ["path"]}],
        "additionalProperties": false
    })
}

pub(super) fn check_output() -> Value {
    json!({
        "type": "object",
        "properties": {
            "outcome": {"type": "string", "enum": ["checked", "refused"]},
            "settled": {"type": "boolean", "description": "Nothing stops the manuscript building from these libraries."},
            "citations": {"type": "integer"},
            "keys": {"type": "integer"},
            "complete": {"type": "boolean", "description": "The whole text was read; a text read in part never settles."},
            "cites_everything": {"type": "boolean", "description": "\\nocite{*} cites the whole bibliography; only keys cited by name were checked."},
            "findings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "place": {"type": "object", "properties": {"line": {"type": "integer"}, "column": {"type": "integer"}}},
                        "key": {"type": "string"},
                        "current": {"type": "string", "description": "For a renamed key, the key to use now."},
                        "problem": {"type": "string"}
                    },
                    "required": ["problem"]
                }
            },
            "more": {"type": "integer", "description": "Findings left out of this answer."},
            "set_offers": {"type": "array", "items": {
                "type": "object", "required": ["action", "key"],
                "properties": {"action": {"enum": ["mint", "forget"]}, "key": {"type": "string"}}
            }},
            "file": {"type": "string", "description": "For a refusal: document or set."},
            "reason": {"type": "string", "description": "For a refusal: why it was not read."},
            "source_health": {"type": "object"},
            "provenance": {"type": "string"}
        },
        "required": ["outcome", "settled"]
    })
}

pub(super) fn check(
    engine: &Engine,
    _: &Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let set = match arguments.get("set") {
        None => None,
        Some(Value::Array(records)) if records.iter().all(Value::is_object) => Some(records.clone()),
        Some(_) => return Err(Refusal::bad(ToolProblem::Set, &[])),
    };
    // MCP may supply an inline set, never a path to a second file.
    let check = |request| engine.call::<methods::Check>(request, cancel).map(|answer| answer.data);
    let result = match (arguments.get("path"), arguments.get("text")) {
        (Some(path), None) => {
            let path = path
                .as_str()
                .map(std::path::Path::new)
                .filter(|path| path.is_absolute())
                .ok_or_else(|| Refusal::bad(ToolProblem::ManuscriptPath, &[]))?;
            if arguments.contains_key("kind") {
                return Err(Refusal::bad(ToolProblem::ManuscriptKind, &[]));
            }
            match set {
                Some(_) => engine.check_file(path, set, cancel)?,
                None => check(CheckRequest {
                    document: Some(path.to_owned()),
                    ..Default::default()
                })?,
            }
        }
        (None, Some(text)) => {
            let text = text
                .as_str()
                .ok_or_else(|| Refusal::bad(ToolProblem::Text, &[("name", "text")]))?;
            let kind = arguments
                .get("kind")
                .and_then(Value::as_str)
                .and_then(TextKind::from_name)
                .ok_or_else(|| Refusal::bad(ToolProblem::ManuscriptKind, &[]))?;
            match set {
                Some(_) => engine.check_text(kind, text, set, cancel)?,
                None => check(CheckRequest {
                    text: Some(text.to_owned()),
                    kind: Some(kind),
                    ..Default::default()
                })?,
            }
        }
        _ => return Err(Refusal::bad(ToolProblem::ManuscriptPath, &[])),
    };
    let settled = result.value.settled();
    let mut answer = match result.value {
        CheckResult::Refused { file, reason } => {
            json!({"outcome": "refused", "settled": false, "file": file, "reason": reason})
        }
        CheckResult::Checked(DocumentChecked { read, set_offers, .. }) => {
            let more = read.findings.len().saturating_sub(MAX_FINDINGS);
            let mut answer = json!({
                "outcome": "checked",
                "settled": settled,
                "citations": read.citations,
                "keys": read.keys,
                "complete": read.complete,
                "cites_everything": read.cites_everything,
                "findings": read.findings.iter().take(MAX_FINDINGS).map(finding).collect::<Vec<_>>(),
            });
            if more > 0 {
                answer["more"] = json!(more);
            }
            if !set_offers.is_empty() {
                answer["set_offers"] = json!(
                    set_offers
                        .iter()
                        .take(MAX_FINDINGS)
                        .filter(|offer| match offer {
                            ibis_engine::SetOffer::Mint { key } | ibis_engine::SetOffer::Forget { key } => keylike(key),
                            ibis_engine::SetOffer::MintItem { .. } => false,
                        })
                        .collect::<Vec<_>>()
                );
            }
            answer
        }
    };
    answer["source_health"] = json!(result.source_health);
    // A renamed key's current name comes from the library.
    answer["provenance"] = json!(PROVENANCE);
    Ok(answer)
}

pub(super) fn bib_input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "path": {"type": "string", "minLength": 1, "description": "The absolute path of a saved .bib file; it is never changed."}
        },
        "required": ["path"],
        "additionalProperties": false
    })
}

pub(super) fn bib_output() -> Value {
    json!({
        "type": "object",
        "properties": {
            "findings": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "code": {"type": "string"},
                        "line": {"type": "integer"},
                        "key": {"type": "string"},
                        "field": {"type": "string"},
                        "with": {"type": "array", "items": {"type": "string"}}
                    },
                    "required": ["code"]
                }
            },
            "more": {"type": "integer", "description": "Findings left out of this answer."},
            "provenance": {"type": "string"}
        },
        "required": ["findings"]
    })
}

/// `bib_check`: what is wrong with a `.bib` file, by key, field and line.
pub(super) fn check_bib(
    engine: &Engine,
    _: &Session,
    arguments: &Map<String, Value>,
    cancel: &Cancellation,
) -> Result<Value, Refusal> {
    let path = arguments
        .get("path")
        .and_then(Value::as_str)
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| Refusal::bad(ToolProblem::BibPath, &[]))?;
    let request = ibis_engine::request::BibRequest::Check { path };
    let ibis_engine::write::bibtools::BibResult::Checked { findings } =
        engine.call::<methods::Bib>(request, cancel)?.data
    else {
        return Err(Refusal::bad(ToolProblem::BibPath, &[]));
    };
    let shown: Vec<_> = findings
        .iter()
        .filter(|finding| finding.key.as_deref().is_none_or(keylike))
        .take(MAX_FINDINGS)
        .collect();
    let mut answer = json!({"findings": shown, "provenance": PROVENANCE});
    if findings.len() > shown.len() {
        answer["more"] = json!(findings.len() - shown.len());
    }
    Ok(answer)
}

/// A finding as the agent sees it. A "key" no citation key could be, such as
/// words inside a broken citation, is manuscript text: its place stands for it.
fn finding(finding: &Finding) -> Value {
    let mut value = json!(finding);
    if finding.key.as_deref().is_some_and(|key| !keylike(key))
        && let Some(fields) = value.as_object_mut()
    {
        fields.remove("key");
    }
    value
}

fn keylike(key: &str) -> bool {
    !key.is_empty()
        && key.chars().count() <= MAX_KEY
        && !key
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || ibis_core::model::is_hidden(c))
}
