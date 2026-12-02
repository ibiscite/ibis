//! The golden shell replies in `fixtures/shell-replies` match the current
//! method schemas and decode into the engine's own types. `ibis`'s daemon tests
//! capture them (`shell_replies_match_their_fixtures`).
#![cfg(test)]
use ibis_core::contract::{EngineError, ErrorCode, FormDetails};
use ibis_engine::grants::PasteChoice;
use ibis_engine::picker::*;
use ibis_engine::settings::native::{SettingsChangeRequest, SettingsReadRequest, SettingsResult};
use ibis_engine::{PickerMethod, protocol::MAX_RESPONSE_BYTES, wire::encode};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

struct Fixture {
    name: String,
    method: String,
    params: Value,
    reply: Value,
}

fn fixtures() -> Vec<Fixture> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shell-replies");
    let mut fixtures: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let request = &fixture["request"];
            assert_eq!(request["jsonrpc"], "2.0", "{name}");
            assert_eq!(fixture["reply"]["jsonrpc"], "2.0", "{name}");
            assert_eq!(request["id"], fixture["reply"]["id"], "{name}");
            Fixture {
                method: request["method"].as_str().unwrap().to_owned(),
                params: request["params"].clone(),
                reply: fixture["reply"].clone(),
                name,
            }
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
    let replied: BTreeSet<_> = fixtures()
        .into_iter()
        .filter(|fixture| fixture.reply.get("result").is_some())
        .map(|fixture| fixture.method)
        .collect();
    for method in schemas().into_keys() {
        assert!(
            replied.contains(&method),
            "{method} has no reply fixture; capture one in crates/ibis-cli/tests/daemon.rs"
        );
    }
}

#[test]
fn reply_fixtures_match_the_schemas_and_decode_into_engine_types() {
    let schemas = schemas();
    let fixtures = fixtures();
    assert!(fixtures.iter().any(|fixture| fixture.reply.get("error").is_some()));
    for fixture in &fixtures {
        let name = &fixture.name;
        assert!(
            name.starts_with(&format!("{}.", fixture.method.replace('/', "-"))),
            "{name} is named after {}",
            fixture.method
        );
        let (params, result) = &schemas[&fixture.method];
        check(params, &fixture.params, &format!("{name} params"));
        if let Some(error) = fixture.reply.get("error") {
            let decoded: EngineError = serde_json::from_value(error["data"].clone()).unwrap();
            assert_eq!(decoded.code, ErrorCode::BadInput, "{name}");
            assert_eq!(error["code"], -32602, "{name}");
            continue;
        }
        let reply = &fixture.reply["result"];
        check(result, reply, &format!("{name} result"));
        let method = PickerMethod::parse(&fixture.method).unwrap();
        let decoded = match method {
            PickerMethod::CapturePolicy => decode::<PickerCapturePolicyRequest, PasteChoice>(fixture),
            PickerMethod::Open => decode::<PickerOpenRequest, PickerOpenResult>(fixture),
            PickerMethod::Practice => decode::<PickerPracticeRequest, PickerPracticeResult>(fixture),
            PickerMethod::Act => decode::<PickerIntent, PickerState>(fixture),
            PickerMethod::ChangeFormat => decode::<PickerChangeFormatRequest, PickerState>(fixture),
            PickerMethod::Forms => decode::<PickerFormsRequest, FormDetails>(fixture),
            PickerMethod::Deliver => decode::<PickerDeliverRequest, PickerDeliverResult>(fixture),
            PickerMethod::SettingsRead => decode::<SettingsReadRequest, SettingsResult>(fixture),
            PickerMethod::SettingsChange => decode::<SettingsChangeRequest, SettingsResult>(fixture),
        };
        // Every field survives decoding: the engine type writes the same bytes back.
        assert_eq!(
            String::from_utf8(encode(&decoded, MAX_RESPONSE_BYTES).unwrap()).unwrap(),
            String::from_utf8(encode(reply, MAX_RESPONSE_BYTES).unwrap()).unwrap(),
            "{name}"
        );
    }
}

#[test]
fn reply_fixtures_decode_to_the_invented_library() {
    let fixtures = fixtures();
    let reply = |name: &str| fixtures.iter().find(|fixture| fixture.name == name).unwrap().reply["result"].clone();
    let typed = |name: &str| serde_json::from_value::<PickerState>(reply(name)).unwrap();

    let settings: SettingsResult = serde_json::from_value(reply("settings-change.choose-file.json")).unwrap();
    let library = settings.library.unwrap();
    assert_eq!(
        (library.name.as_str(), library.file.as_deref()),
        ("invented.bib", Some("/invented/library.bib"))
    );
    assert_eq!(settings.version, "0.0.0-fixture");
    let opened: PickerOpenResult = serde_json::from_value(reply("picker-open.json")).unwrap();
    assert!(matches!(
        opened.library.unwrap().condition,
        PickerLibraryCondition::Ready
    ));
    let lantern = typed("picker-act.json");
    assert_eq!(lantern.preview.unwrap().text, "[@lantern]");
    let both = typed("picker-act.type-more.json");
    assert_eq!(both.citation.len(), 2);
    assert_eq!(both.citation[0].row.title.as_deref(), Some("Invented Lantern"));
    let delivered: PickerDeliverResult = serde_json::from_value(reply("picker-deliver.json")).unwrap();
    assert_eq!(delivered.text, "[@lantern; @bridge]");
    assert!(!delivered.paste);
    let practice: PickerPracticeResult = serde_json::from_value(reply("picker-practice.complete.json")).unwrap();
    assert_eq!(practice.completed.as_deref(), Some("(Vale, 2024) [Sample]"));
}

/// Decode a turn's parameters and reply into the engine's types, and write the reply back.
fn decode<P: DeserializeOwned, R: DeserializeOwned + Serialize>(fixture: &Fixture) -> Value {
    if let Err(error) = serde_json::from_value::<P>(fixture.params.clone()) {
        panic!("{} params: {error}", fixture.name);
    }
    match serde_json::from_value::<R>(fixture.reply["result"].clone()) {
        Ok(reply) => serde_json::to_value(reply).unwrap(),
        Err(error) => panic!("{} result: {error}", fixture.name),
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
                        _ => return Err(format!("{at}: unsupported format {rule}")),
                    };
                    if !range.contains(&number) {
                        return Err(format!("{at}: {value} is not a {rule}"));
                    }
                }
                "pattern" => {
                    // The one pattern in the method schemas; another needs its own check here.
                    if rule != "^[A-Za-z0-9_-]{1,64}$" {
                        return Err(format!("{at}: unsupported pattern {rule}"));
                    }
                    let Some(text) = value.as_str() else { continue };
                    let fits = (1..=64).contains(&text.len())
                        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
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
