//! The golden shell turns in `fixtures/shell-replies` match the current method
//! schemas and decode into the engine's own types. `ibis`'s daemon tests
//! capture them (`shell_replies_match_their_fixtures`).
#![cfg(test)]
use ibis_core::contract::diagnostics::{AnsweringEngine, DiagnosticsReport, DiagnosticsRequest};
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::{SettingsChangeRequest, SettingsReadRequest, SettingsResult};
use ibis_core::contract::{EngineError, ErrorCode, FormDetails};
use ibis_engine::{PickerMethod, protocol::MAX_RESPONSE_BYTES, wire::encode};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One request and the engine's reply to it, within a transcript.
struct Turn {
    at: String,
    method: String,
    params: Value,
    reply: Value,
}

struct Fixture {
    name: String,
    turns: Vec<Turn>,
}

/// Each file is a transcript: shell frames and engine frames in the order they
/// cross the wire. Every request is answered by the next frame, with its id;
/// a granted delivery is held until the shell acknowledges it with a boolean.
fn fixtures() -> Vec<Fixture> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shell-replies");
    let mut fixtures: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let mut frames = fixture["transcript"].as_array().unwrap().iter().enumerate();
            let mut turns = Vec::new();
            while let Some((index, frame)) = frames.next() {
                let at = format!("{name} frame {index}");
                let request = &frame["shell"];
                assert_eq!(request["jsonrpc"], "2.0", "{at} is a shell request");
                let reply = &frames.next().unwrap_or_else(|| panic!("{at} has no reply")).1["engine"];
                assert_eq!(reply["jsonrpc"], "2.0", "{at}");
                assert_eq!(request["id"], reply["id"], "{at}");
                let method = request["method"].as_str().unwrap().to_owned();
                if method == "picker/deliver" && reply.get("result").is_some() {
                    let acknowledgement = frames.next().map(|(_, frame)| &frame["shell"]);
                    assert!(
                        acknowledgement.is_some_and(Value::is_boolean),
                        "{at}: a grant is acknowledged"
                    );
                }
                turns.push(Turn {
                    at,
                    method,
                    params: request["params"].clone(),
                    reply: reply.clone(),
                });
            }
            assert!(!turns.is_empty(), "{name} is empty");
            Fixture { name, turns }
        })
        .collect();
    fixtures.sort_by(|a, b| a.name.cmp(&b.name));
    fixtures
}

fn schemas() -> BTreeMap<String, (Value, Value)> {
    let Value::Array(rows) = PickerMethod::schemas() else {
        panic!("the method schemas are a list")
    };
    rows.into_iter()
        .map(|row| {
            (
                row["method"].as_str().unwrap().to_owned(),
                (row["params"].clone(), row["result"].clone()),
            )
        })
        .collect()
}

#[test]
fn every_shell_method_has_a_reply_fixture() {
    let fixtures = fixtures();
    let turns = || fixtures.iter().flat_map(|fixture| &fixture.turns);
    let replied: BTreeSet<_> = turns()
        .filter(|turn| turn.reply.get("result").is_some())
        .map(|turn| turn.method.as_str())
        .collect();
    for method in schemas().keys() {
        assert!(
            replied.contains(method.as_str()),
            "{method} has no reply fixture; capture one in crates/ibis-cli/tests/daemon.rs"
        );
    }
    // A refusal in each family: the picker session, its practice and settings.
    for family in ["picker/deliver", "picker/practice", "settings/"] {
        assert!(
            turns().any(|turn| turn.method.starts_with(family) && turn.reply.get("error").is_some()),
            "{family} has no refusal fixture"
        );
    }
    assert!(
        fixtures
            .iter()
            .any(|fixture| fixture.name == "picker-deliver.json" && fixture.turns.len() > 1)
    );
}

#[test]
fn reply_fixtures_match_the_schemas_and_decode_into_engine_types() {
    let schemas = schemas();
    for fixture in fixtures() {
        let first = &fixture.turns[0].method;
        assert!(
            fixture.name.starts_with(&format!("{}.", first.replace('/', "-"))),
            "{} is named after {first}",
            fixture.name
        );
        for turn in &fixture.turns {
            let at = &turn.at;
            let (params, result) = &schemas[&turn.method];
            check(params, &turn.params, &format!("{at} params"));
            if let Some(error) = turn.reply.get("error") {
                // Refusals carry the engine's typed error, with the JSON-RPC code for its kind.
                let decoded: EngineError = serde_json::from_value(error["data"].clone()).unwrap();
                let code = match decoded.code {
                    ErrorCode::Usage => -32601,
                    ErrorCode::BadInput => -32602,
                    ErrorCode::NotFound => -32004,
                    ErrorCode::SourceUnavailable => -32005,
                    ErrorCode::ResourceLimit => -32000,
                    ErrorCode::NewerFormat => -32006,
                    ErrorCode::Internal => -32603,
                    ErrorCode::Cancelled => -32800,
                };
                assert_eq!(error["code"], code, "{at}");
                continue;
            }
            let reply = &turn.reply["result"];
            check(result, reply, &format!("{at} result"));
            let method = PickerMethod::parse(&turn.method).unwrap();
            let decoded = match method {
                PickerMethod::CapturePolicy => decode::<PickerCapturePolicyRequest, PasteChoice>(turn),
                PickerMethod::Open => decode::<PickerOpenRequest, PickerOpenResult>(turn),
                PickerMethod::Practice => decode::<PickerPracticeRequest, PickerPracticeResult>(turn),
                PickerMethod::Act => decode::<PickerIntent, PickerState>(turn),
                PickerMethod::ChangeFormat => decode::<PickerChangeFormatRequest, PickerState>(turn),
                PickerMethod::Forms => decode::<PickerFormsRequest, FormDetails>(turn),
                PickerMethod::Deliver => decode::<PickerDeliverRequest, PickerDeliverResult>(turn),
                PickerMethod::SettingsRead => decode::<SettingsReadRequest, SettingsResult>(turn),
                PickerMethod::SettingsChange => decode::<SettingsChangeRequest, SettingsResult>(turn),
                PickerMethod::Diagnostics => decode::<DiagnosticsRequest, DiagnosticsReport>(turn),
            };
            // Every field survives decoding: the engine type writes the same bytes back.
            assert_eq!(
                String::from_utf8(encode(&decoded, MAX_RESPONSE_BYTES).unwrap()).unwrap(),
                String::from_utf8(encode(reply, MAX_RESPONSE_BYTES).unwrap()).unwrap(),
                "{at}"
            );
        }
    }
}

#[test]
fn reply_fixtures_decode_to_the_invented_library() {
    let fixtures = fixtures();
    let turn =
        |name: &str, index: usize| &fixtures.iter().find(|fixture| fixture.name == name).unwrap().turns[index].reply;
    let reply = |name: &str| turn(name, 0)["result"].clone();
    let typed = |name: &str| serde_json::from_value::<PickerState>(reply(name)).unwrap();
    let refusal = |name: &str| serde_json::from_value::<EngineError>(turn(name, 0)["error"]["data"].clone()).unwrap();

    let report: DiagnosticsReport = serde_json::from_value(reply("diagnostics-report.json")).unwrap();
    assert_eq!(report.engine, AnsweringEngine::Private);
    assert!(
        report
            .text
            .contains("engine: 0.0.0-fixture contract 1 invented-platform"),
        "{}",
        report.text
    );
    assert!(
        report.text.ends_with("  com.example.notes unknown: secure-input\n"),
        "{}",
        report.text
    );
    let settings: SettingsResult = serde_json::from_value(reply("settings-change.choose-file.json")).unwrap();
    let [library] = settings.libraries.as_slice() else {
        panic!("one library")
    };
    assert_eq!(
        (library.name.as_str(), library.file.as_deref()),
        ("invented.bib", Some("/invented/library.bib"))
    );
    assert_eq!(settings.version, "0.0.0-fixture");
    let opened: PickerOpenResult = serde_json::from_value(reply("picker-open.json")).unwrap();
    assert!(matches!(opened.libraries[0].condition, PickerLibraryCondition::Ready));
    let lantern = typed("picker-act.json");
    assert_eq!(lantern.preview.unwrap().text, "[@lantern]");
    let both = typed("picker-act.type-more.json");
    assert_eq!(both.citation.len(), 2);
    assert_eq!(both.citation[0].row.title.as_deref(), Some("Invented Lantern"));
    let delivered: PickerDeliverResult = serde_json::from_value(reply("picker-deliver.json")).unwrap();
    assert_eq!(delivered.text, "[@lantern; @bridge]");
    assert!(!delivered.paste);
    // After the acknowledgement the citation is spent: the next search starts a new one.
    let after: PickerState = serde_json::from_value(turn("picker-deliver.json", 1)["result"].clone()).unwrap();
    assert_eq!(after.citation.len(), 1);
    let practice: PickerPracticeResult = serde_json::from_value(reply("picker-practice.complete.json")).unwrap();
    assert_eq!(practice.completed.as_deref(), Some("(Vale, 2024) [Sample]"));

    assert_eq!(
        refusal("settings-change.refused.json").code,
        ErrorCode::SourceUnavailable
    );
    assert_eq!(refusal("picker-practice.refused.json").code, ErrorCode::BadInput);
    assert_eq!(refusal("picker-act.refused-in-practice.json").code, ErrorCode::Usage);
    // A changed library and an unknown ticket reach the shell as a cancelled turn today.
    assert_eq!(refusal("picker-deliver.refused.json").code, ErrorCode::Cancelled);
    assert_eq!(refusal("picker-forms.refused.json").code, ErrorCode::Cancelled);
}

/// Decode a turn's parameters and reply into the engine's types, and write the reply back.
fn decode<P: DeserializeOwned, R: DeserializeOwned + Serialize>(turn: &Turn) -> Value {
    if let Err(error) = serde_json::from_value::<P>(turn.params.clone()) {
        panic!("{} params: {error}", turn.at);
    }
    match serde_json::from_value::<R>(turn.reply["result"].clone()) {
        Ok(reply) => serde_json::to_value(reply).unwrap(),
        Err(error) => panic!("{} result: {error}", turn.at),
    }
}

/// The part of JSON Schema 2020-12 the method schemas use. Any other keyword
/// fails, so a new schema shape is handled here before a fixture can pass.
struct Validator<'a> {
    definitions: &'a Map<String, Value>,
}

const ANNOTATIONS: &[&str] = &["$schema", "$defs", "title", "description", "default", "x-ibis-opaque"];

fn check(schema: &Value, value: &Value, at: &str) {
    let none = Map::new();
    let definitions = schema.get("$defs").and_then(Value::as_object).unwrap_or(&none);
    if let Err(problem) = (Validator { definitions }).validate(schema, value, at) {
        panic!("{problem}");
    }
}

impl Validator<'_> {
    fn validate(&self, schema: &Value, value: &Value, at: &str) -> Result<(), String> {
        let Value::Object(schema) = schema else {
            return match schema {
                Value::Bool(true) => Ok(()),
                _ => Err(format!("{at}: unsupported schema {schema}")),
            };
        };
        for (keyword, rule) in schema {
            match keyword.as_str() {
                _ if ANNOTATIONS.contains(&keyword.as_str()) => {}
                "$ref" => {
                    let name = rule.as_str().and_then(|reference| reference.strip_prefix("#/$defs/"));
                    let target = name.and_then(|name| self.definitions.get(name));
                    let target = target.ok_or_else(|| format!("{at}: unknown reference {rule}"))?;
                    self.validate(target, value, at)?;
                }
                "type" => {
                    let types: Vec<&str> = match rule {
                        Value::String(one) => vec![one],
                        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
                        _ => return Err(format!("{at}: unsupported type {rule}")),
                    };
                    if !types.iter().any(|kind| is_type(value, kind)) {
                        return Err(format!("{at}: expected {rule}, found {value}"));
                    }
                }
                "enum" if !rule.as_array().is_some_and(|values| values.contains(value)) => {
                    return Err(format!("{at}: {value} is not one of {rule}"));
                }
                "enum" => {}
                "const" if rule != value => return Err(format!("{at}: expected {rule}, found {value}")),
                "const" => {}
                "properties" | "required" | "additionalProperties" => {
                    let Value::Object(object) = value else { continue };
                    let properties = schema.get("properties").and_then(Value::as_object);
                    match keyword.as_str() {
                        "properties" => {
                            for (name, rule) in properties.into_iter().flatten() {
                                if let Some(field) = object.get(name) {
                                    self.validate(rule, field, &format!("{at}.{name}"))?;
                                }
                            }
                        }
                        "required" => {
                            for name in rule.as_array().into_iter().flatten().filter_map(Value::as_str) {
                                if !object.contains_key(name) {
                                    return Err(format!("{at}: {name} is required"));
                                }
                            }
                        }
                        _ => {
                            for (name, field) in object {
                                if properties.is_some_and(|properties| properties.contains_key(name)) {
                                    continue;
                                }
                                match rule {
                                    Value::Bool(false) => return Err(format!("{at}: {name} is not declared")),
                                    rule => self.validate(rule, field, &format!("{at}.{name}"))?,
                                }
                            }
                        }
                    }
                }
                "items" => {
                    for (index, item) in value.as_array().into_iter().flatten().enumerate() {
                        self.validate(rule, item, &format!("{at}[{index}]"))?;
                    }
                }
                "anyOf" | "oneOf" => {
                    let rules = rule.as_array().ok_or_else(|| format!("{at}: {keyword} is a list"))?;
                    let passed = rules
                        .iter()
                        .filter(|rule| self.validate(rule, value, at).is_ok())
                        .count();
                    let fits = if keyword == "oneOf" { passed == 1 } else { passed > 0 };
                    if !fits {
                        return Err(format!("{at}: {value} matches {passed} of the {keyword} alternatives"));
                    }
                }
                "minimum" | "maximum" => {
                    let (Some(number), Some(bound)) = (value.as_f64(), rule.as_f64()) else {
                        continue;
                    };
                    if (keyword == "minimum" && number < bound) || (keyword == "maximum" && number > bound) {
                        return Err(format!("{at}: {value} is outside {keyword} {bound}"));
                    }
                }
                "format" => {
                    let Some(number) = value.as_i64().map(i128::from).or(value.as_u64().map(i128::from)) else {
                        continue;
                    };
                    let range = match rule.as_str() {
                        Some("uint" | "uint64") => 0..=i128::from(u64::MAX),
                        Some("uint16") => 0..=i128::from(u16::MAX),
                        Some("int32") => i128::from(i32::MIN)..=i128::from(i32::MAX),
                        Some("int64") => i128::from(i64::MIN)..=i128::from(i64::MAX),
                        _ => return Err(format!("{at}: unsupported format {rule}")),
                    };
                    if !range.contains(&number) {
                        return Err(format!("{at}: {value} is not a {rule}"));
                    }
                }
                "pattern" => {
                    // The patterns in the method schemas; another needs its own check here.
                    let Some(text) = value.as_str() else { continue };
                    let word = |part: &str, extra: &str| {
                        (1..=64).contains(&part.len())
                            && part.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
                    };
                    let fits = match rule.as_str() {
                        Some("^[A-Za-z0-9_-]{1,64}$") => word(text, "_-"),
                        Some("^[A-Za-z0-9._+-]{1,64}$") => word(text, "._+-"),
                        Some("^[a-z-]+(/[a-z-]+)?$") => {
                            text.split('/').count() <= 2
                                && text.split('/').all(|part| {
                                    !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                                })
                        }
                        _ => return Err(format!("{at}: unsupported pattern {rule}")),
                    };
                    if !fits {
                        return Err(format!("{at}: {text:?} does not match {rule}"));
                    }
                }
                _ => return Err(format!("{at}: unsupported schema keyword {keyword}")),
            }
        }
        Ok(())
    }
}

fn is_type(value: &Value, kind: &str) -> bool {
    match kind {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        _ => false,
    }
}
