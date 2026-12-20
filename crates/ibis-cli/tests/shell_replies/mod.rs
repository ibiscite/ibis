//! The shell turns `shell_replies_are_captured_for_the_shells` records from a
//! private engine: checked against the method schemas and the engine's own
//! types, then written to `target/shell-replies` for the Mac, Windows and GTK
//! decoders. The hand-written examples in `fixtures/shell-wire` are the wire
//! contract, matched with aliases that hold within one example.
use ibis_core::contract::diagnostics::{
    AnsweringEngine, DiagnosticsReport, DiagnosticsRequest, FeedbackLink, FeedbackRequest,
};
use ibis_core::contract::home::*;
use ibis_core::contract::picker::*;
use ibis_core::contract::settings::{
    LibraryWatchResult, SettingsAiChangeRequest, SettingsAiRequest, SettingsAiResult, SettingsBackupRequest,
    SettingsBackupResult, SettingsCatalogueRequest, SettingsCatalogueResult, SettingsChangeRequest,
    SettingsDetailRequest, SettingsFile, SettingsFileRequest, SettingsLicencesRequest, SettingsLicencesResult,
    SettingsReadRequest, SettingsResult, SettingsWatchResult, WelcomeLookupRequest, WelcomeLookupResult,
};
use ibis_core::contract::system_actions::{
    AiAdditionsWatchResult, IntegrationRequest, IntegrationResult, MaintenanceRequest, MaintenanceResult,
    SpotlightChangeRequest, SpotlightChangeResult, SystemActionRequest, SystemActionResult, SystemReferenceChange,
    SystemReferenceChanged,
};
use ibis_core::contract::{ErrorCode, FormDetails};
use ibis_engine::settings::declaration::{SearchRequest, SearchResult};
use ibis_engine::{ShellMethod, ShellRow, protocol::MAX_RESPONSE_BYTES, shell_methods, wire::encode};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The generated corpus, one transcript per file; never committed.
const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/shell-replies");
/// The hand-written wire examples.
const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/shell-wire");

/// One request and the engine's reply to it, within a transcript.
struct Turn {
    at: String,
    method: String,
    params: Value,
    reply: Value,
}

/// A transcript is shell frames and engine frames in the order they cross the
/// wire. Every request is answered by the next frame, with its id; a granted
/// delivery is held until the shell acknowledges it with a DeliveryAck.
fn turns(name: &str, frames: &[Value]) -> Vec<Turn> {
    let mut frames = frames.iter().enumerate();
    let mut turns = Vec::new();
    while let Some((index, frame)) = frames.next() {
        let at = format!("{name} frame {index}");
        let request = &frame["shell"];
        assert_eq!(request["jsonrpc"], "2.0", "{at} is a shell request");
        let reply = &frames.next().unwrap_or_else(|| panic!("{at} has no reply")).1["engine"];
        assert_eq!(reply["jsonrpc"], "2.0", "{at}");
        assert_eq!(request["id"], reply["id"], "{at}");
        let method = request["method"].as_str().unwrap().to_owned();
        let held = ShellMethod::parse(&method).is_some_and(|method| method.turn() == ibis_engine::Turn::Held);
        if held && reply.get("result").is_some() {
            let acknowledgement = frames.next().map(|(_, frame)| &frame["shell"]);
            assert!(
                acknowledgement.is_some_and(|ack| serde_json::from_value::<DeliveryAck>(ack.clone()).is_ok()),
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
    turns
}

/// Check every captured transcript, then replace the corpus with them.
pub fn check_and_write(transcripts: &[(&str, Vec<Value>)]) {
    let fixtures: Vec<_> = transcripts
        .iter()
        .map(|(name, frames)| (*name, turns(name, frames)))
        .collect();
    cover_every_method(&fixtures);
    match_the_schemas_and_engine_types(&fixtures);
    decode_to_the_invented_library(&fixtures);

    let folder = Path::new(CORPUS);
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => panic!("{}: {error}", folder.display()),
        _ => std::fs::create_dir_all(folder).unwrap(),
    }
    for (name, frames) in transcripts {
        let bytes = serde_json::to_vec(&json!({ "transcript": frames })).unwrap();
        std::fs::write(folder.join(format!("{name}.json")), bytes).unwrap();
    }
}

fn schemas() -> BTreeMap<String, (Value, Value)> {
    let Value::Array(rows) = ShellMethod::schemas() else {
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

fn cover_every_method(fixtures: &[(&str, Vec<Turn>)]) {
    let turns = || fixtures.iter().flat_map(|(_, turns)| turns);
    let replied: BTreeSet<_> = turns()
        .filter(|turn| turn.reply.get("result").is_some())
        .map(|turn| turn.method.as_str())
        .collect();
    for method in schemas().keys() {
        // The capture runs offline. Welcome lookup exercises the no-consent refusal.
        // PDFium is optional on the test host. The preview transcript
        // exercises a missing document and refuses work on its closed handle.
        let covered = if method.starts_with("preview/") {
            turns().any(|turn| turn.method == *method)
        } else if method == "welcome/lookup" {
            turns().any(|turn| turn.method == *method && turn.reply.get("error").is_some())
        } else {
            replied.contains(method.as_str())
        };
        assert!(covered, "{method} has no captured reply");
    }
    // A refusal in each family: the picker session, its practice and settings.
    for family in ["picker/deliver", "picker/practice", "settings/", "home/"] {
        assert!(
            turns().any(|turn| turn.method.starts_with(family) && turn.reply.get("error").is_some()),
            "{family} has no captured refusal"
        );
    }
}

fn match_the_schemas_and_engine_types(fixtures: &[(&str, Vec<Turn>)]) {
    let schemas = schemas();
    for (name, turns) in fixtures {
        let first = &turns[0].method;
        assert!(
            name.starts_with(&first.replace('/', "-")),
            "{name} is named after {first}"
        );
        for turn in turns {
            let at = &turn.at;
            let (params, result) = &schemas[&turn.method];
            check(params, &turn.params, &format!("{at} params"));
            if let Some(error) = turn.reply.get("error") {
                // Refusals carry the shell's error, words included, with the JSON-RPC code for its kind.
                let decoded: ShellError = serde_json::from_value(error["data"].clone()).unwrap();
                assert!(!decoded.text.trim().is_empty(), "{at} has no words");
                let code = match decoded.code {
                    ErrorCode::Usage => -32601,
                    ErrorCode::BadInput => -32602,
                    ErrorCode::NotFound => -32004,
                    ErrorCode::SourceUnavailable => -32005,
                    ErrorCode::ResourceLimit => -32000,
                    ErrorCode::NewerFormat => -32006,
                    ErrorCode::Internal => -32603,
                    ErrorCode::TimedOut => -32007,
                    ErrorCode::AlreadyDelivered => -32008,
                    ErrorCode::Cancelled => -32800,
                };
                assert_eq!(error["code"], code, "{at}");
                continue;
            }
            let reply = &turn.reply["result"];
            check(result, reply, &format!("{at} result"));
            let method = ShellMethod::parse(&turn.method).unwrap();
            let decoded = match method {
                ShellMethod::ChangesSubscribe => {
                    decode::<ibis_core::contract::events::Subscribe, ibis_core::contract::events::ChangeSnapshot>(turn)
                }
                ShellMethod::Hello => decode::<PickerHelloRequest, PickerHelloResult>(turn),
                ShellMethod::CapturePolicy => decode::<PickerCapturePolicyRequest, PasteChoice>(turn),
                ShellMethod::Open => decode::<PickerOpenRequest, PickerOpenResult>(turn),
                ShellMethod::EditorWait => decode::<PickerEditorWaitRequest, PickerEditorWaitResult>(turn),
                ShellMethod::LibraryWatch => decode::<WatchRequest, LibraryWatchResult>(turn),
                ShellMethod::PracticeOpen => decode::<PickerPracticeOpenRequest, PickerPracticeResult>(turn),
                ShellMethod::Practice => decode::<PickerPracticeRequest, PickerPracticeResult>(turn),
                ShellMethod::Act => decode::<PickerIntent, PickerState>(turn),
                ShellMethod::Format => decode::<PickerFormatRequest, PickerState>(turn),
                ShellMethod::FormatPreview => decode::<PickerFormatPreviewRequest, PickerFormatPreviewResult>(turn),
                ShellMethod::FormatMenu => decode::<PickerFormatMenuRequest, PickerFormatMenu>(turn),
                ShellMethod::WhyFormat => decode::<PickerWhyFormatRequest, PickerWhyFormat>(turn),
                ShellMethod::Drag => decode::<PickerDragRequest, PickerDragResult>(turn),
                ShellMethod::Peek => decode::<PickerPeekRequest, PickerPeek>(turn),
                ShellMethod::PreviewOpen => decode_preview::<shell_methods::PreviewOpen>(turn),
                ShellMethod::PreviewPage => decode_preview::<shell_methods::PreviewPage>(turn),
                ShellMethod::PreviewOutline => decode_preview::<shell_methods::PreviewOutline>(turn),
                ShellMethod::PreviewTile => decode_preview::<shell_methods::PreviewTile>(turn),
                ShellMethod::PreviewRelease => decode_preview::<shell_methods::PreviewRelease>(turn),
                ShellMethod::PreviewText => decode_preview::<shell_methods::PreviewText>(turn),
                ShellMethod::PreviewFind => decode_preview::<shell_methods::PreviewFind>(turn),
                ShellMethod::PreviewSelect => decode_preview::<shell_methods::PreviewSelect>(turn),
                ShellMethod::PreviewAct => decode_preview::<shell_methods::PreviewAct>(turn),
                ShellMethod::PreviewPlace => decode_preview::<shell_methods::PreviewPlace>(turn),
                ShellMethod::PreviewClose => decode_preview::<shell_methods::PreviewClose>(turn),
                ShellMethod::PreviewPoll => decode_preview::<shell_methods::PreviewPoll>(turn),
                ShellMethod::PreviewCancel => decode_preview::<shell_methods::PreviewCancel>(turn),
                ShellMethod::PreviewKeys => decode_preview::<shell_methods::PreviewKeys>(turn),
                ShellMethod::PreviewWords => decode_preview::<shell_methods::PreviewWords>(turn),
                ShellMethod::PdfPlace => decode::<PickerPdfPlaceRequest, PickerPdfPlace>(turn),
                ShellMethod::ChangeFormat => decode::<PickerChangeFormatRequest, PickerState>(turn),
                ShellMethod::Forms => decode::<PickerFormsRequest, FormDetails>(turn),
                ShellMethod::Deliver => decode::<PickerDeliverRequest, PickerDeliverResult>(turn),
                ShellMethod::DeliveryReceipt => decode::<PickerDeliveryReceiptRequest, DeliveryReceipt>(turn),
                ShellMethod::ProjectUndo => decode::<ProjectUndoRequest, ProjectUndoResult>(turn),
                ShellMethod::Bib => {
                    decode::<ibis_engine::request::BibRequest, ibis_engine::write::bibtools::BibResult>(turn)
                }
                ShellMethod::SettingsRead => decode::<SettingsReadRequest, SettingsResult>(turn),
                ShellMethod::SettingsWatch => decode::<WatchRequest, SettingsWatchResult>(turn),
                ShellMethod::SettingsChange => decode::<SettingsChangeRequest, SettingsResult>(turn),
                ShellMethod::SettingsAi => decode::<SettingsAiRequest, SettingsAiResult>(turn),
                ShellMethod::SettingsAiChange => decode::<SettingsAiChangeRequest, SettingsAiResult>(turn),
                ShellMethod::SystemAction => decode::<SystemActionRequest, SystemActionResult>(turn),
                ShellMethod::AiAdditionsWatch => decode::<WatchRequest, AiAdditionsWatchResult>(turn),
                ShellMethod::SystemReferenceChange => decode::<SystemReferenceChange, SystemReferenceChanged>(turn),
                ShellMethod::SpotlightChange => decode::<SpotlightChangeRequest, SpotlightChangeResult>(turn),
                ShellMethod::Integration => decode::<IntegrationRequest, IntegrationResult>(turn),
                ShellMethod::Maintenance => decode::<MaintenanceRequest, MaintenanceResult>(turn),
                ShellMethod::SettingsSearch => decode::<SearchRequest, SearchResult>(turn),
                ShellMethod::SettingsDetail => {
                    decode::<SettingsDetailRequest, ibis_engine::settings::detail::SettingsDetailResult>(turn)
                }
                ShellMethod::SettingsFile => decode::<SettingsFileRequest, SettingsFile>(turn),
                ShellMethod::Updates => decode::<
                    ibis_core::contract::settings::UpdatesRequest,
                    ibis_core::contract::settings::UpdatesResult,
                >(turn),
                ShellMethod::SettingsCatalogue => decode::<SettingsCatalogueRequest, SettingsCatalogueResult>(turn),
                ShellMethod::SettingsLicences => decode::<SettingsLicencesRequest, SettingsLicencesResult>(turn),
                ShellMethod::SettingsImport | ShellMethod::SettingsExport => {
                    decode::<SettingsBackupRequest, SettingsBackupResult>(turn)
                }
                ShellMethod::WelcomeLookup => decode::<WelcomeLookupRequest, WelcomeLookupResult>(turn),
                ShellMethod::Diagnostics => decode::<DiagnosticsRequest, DiagnosticsReport>(turn),
                ShellMethod::Feedback => decode::<FeedbackRequest, FeedbackLink>(turn),
                ShellMethod::HomeModel => decode::<HomeReadRequest, HomeModel>(turn),
                ShellMethod::HomeOverview => decode::<
                    ibis_core::contract::home::HomeOverviewRequest,
                    ibis_core::contract::home::HomeLibraryOverview,
                >(turn),
                ShellMethod::HomeStart => decode::<HomeStartRequest, HomeJobState>(turn),
                ShellMethod::HomePoll | ShellMethod::HomeCancel => decode::<HomeJobRequest, HomeJobState>(turn),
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

fn decode_to_the_invented_library(fixtures: &[(&str, Vec<Turn>)]) {
    let turn = |name: &str, index: usize| {
        let (_, turns) = fixtures.iter().find(|(found, _)| *found == name).unwrap();
        &turns[index].reply
    };
    let reply = |name: &str| turn(name, 0)["result"].clone();
    let typed = |name: &str| serde_json::from_value::<PickerState>(reply(name)).unwrap();
    let refusal = |name: &str| serde_json::from_value::<ShellError>(turn(name, 0)["error"]["data"].clone()).unwrap();

    let report: DiagnosticsReport = serde_json::from_value(reply("diagnostics-report")).unwrap();
    assert_eq!(report.engine, AnsweringEngine::Private);
    let engine = format!(
        "engine: {} contract 1 {}",
        ibis_core::VERSION,
        ibis_engine::diagnostics::platform()
    );
    assert!(report.text.contains(&engine), "{}", report.text);
    assert!(
        report.text.ends_with("  com.example.notes unknown: secure-input\n"),
        "{}",
        report.text
    );
    let settings: SettingsResult = serde_json::from_value(reply("settings-change.choose-file")).unwrap();
    let [library] = settings.libraries.as_slice() else {
        panic!("one library")
    };
    assert_eq!(library.name, "invented.bib");
    assert!(
        library
            .file
            .as_deref()
            .is_some_and(|file| file.ends_with("invented.bib"))
    );
    assert_eq!(settings.version, ibis_core::VERSION);
    assert_eq!(settings.build_commit.as_deref(), ibis_engine::about::BUILD_COMMIT);
    let opened: PickerOpenResult = serde_json::from_value(reply("library-open")).unwrap();
    assert!(matches!(opened.libraries[0].condition, PickerLibraryCondition::Ready));
    // An unlisted app takes keys, except on Linux, which lists no apps yet.
    let (one, two) = if cfg!(target_os = "linux") {
        ("(Vale, 2026)", "(Fen & Oro, 2024; Vale, 2026)")
    } else {
        ("[@lantern]", "[@lantern; @bridge]")
    };
    let lantern = typed("picker-act");
    assert_eq!(lantern.screen.preview.unwrap().text, one);
    let both = typed("picker-act.type-more");
    assert_eq!(both.citation.len(), 2);
    assert_eq!(both.citation[0].row.title, "Invented Lantern");
    let delivered: PickerDeliverResult = serde_json::from_value(reply("picker-deliver")).unwrap();
    assert_eq!(delivered.text, two);
    assert_eq!(delivered.plan.action, DeliveryAction::Copy);
    // After the acknowledgement the citation is spent: the next search starts a new one.
    let after: PickerState = serde_json::from_value(turn("picker-deliver", 1)["result"].clone()).unwrap();
    assert_eq!(after.citation.len(), 1);
    let practice: PickerPracticeResult = serde_json::from_value(reply("picker-practice.complete")).unwrap();
    assert_eq!(practice.completed.as_deref(), Some("(Shannon, 1948) [Sample]"));

    assert_eq!(refusal("settings-change.refused").code, ErrorCode::SourceUnavailable);
    assert_eq!(refusal("picker-practice.refused").code, ErrorCode::BadInput);
    assert_eq!(refusal("picker-act.refused-in-practice").code, ErrorCode::Usage);
    // A changed library and an unknown ticket reach the shell as a cancelled turn today.
    assert_eq!(refusal("picker-deliver.refused").code, ErrorCode::Cancelled);
    assert_eq!(refusal("picker-forms.refused").code, ErrorCode::Cancelled);
}

/// The hand-written wire examples, by file name: each a transcript like the
/// captured ones, but with only the members that matter in engine frames.
pub fn examples() -> Vec<(String, Vec<Value>)> {
    let mut examples: Vec<_> = std::fs::read_dir(EXAMPLES)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let example: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            (name, example["transcript"].as_array().unwrap().clone())
        })
        .collect();
    examples.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!examples.is_empty(), "no wire examples in {EXAMPLES}");
    examples
}

/// A shell frame with its aliases replaced by the values they hold. An alias
/// is a whole string starting with `$`, and a shell frame may use only one
/// that is already bound.
pub fn fill(frame: &Value, aliases: &BTreeMap<String, Value>, at: &str) -> Value {
    match frame {
        Value::String(text) if text.starts_with('$') => aliases
            .get(text)
            .unwrap_or_else(|| panic!("{at}: {text} isn’t bound yet"))
            .clone(),
        Value::Object(object) => Value::Object(
            object
                .iter()
                .map(|(name, value)| (name.clone(), fill(value, aliases, &format!("{at}.{name}"))))
                .collect(),
        ),
        Value::Array(values) => Value::Array(values.iter().map(|value| fill(value, aliases, at)).collect()),
        value => value.clone(),
    }
}

/// An engine frame matches an example when every member the example names
/// matches (an absent member matches `null`), an object is an object, lists
/// have the example's length, and each alias holds one value
/// throughout the example: bound where it first appears. Distinct aliases may
/// hold the same value, as a ticket may equal its content hash.
pub fn expect(example: &Value, actual: &Value, aliases: &mut BTreeMap<String, Value>, at: &str) {
    match example {
        Value::String(alias) if alias.starts_with('$') => {
            let bound = aliases.entry(alias.clone()).or_insert_with(|| actual.clone());
            assert_eq!(bound, actual, "{at}: {alias} changed value");
        }
        Value::Object(members) => {
            let Some(object) = actual.as_object() else {
                panic!("{at}: expected an object, found {actual}")
            };
            for (name, member) in members {
                let found = object.get(name).unwrap_or(&Value::Null);
                expect(member, found, aliases, &format!("{at}.{name}"));
            }
        }
        Value::Array(items) => {
            let found = actual.as_array().map_or(&[][..], Vec::as_slice);
            assert_eq!(items.len(), found.len(), "{at}: {actual}");
            for (index, (item, found)) in items.iter().zip(found).enumerate() {
                expect(item, found, aliases, &format!("{at}[{index}]"));
            }
        }
        value => assert_eq!(value, actual, "{at}"),
    }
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

fn decode_preview<M: ShellRow>(turn: &Turn) -> Value {
    let mut decoded = decode::<M::Params, M::Result>(turn);
    // The same envelope serves a pending job and its several final shapes.
    // Its unused optional fields can be omitted on the wire.
    if let Some(fields) = decoded.as_object_mut() {
        fields.retain(|name, value| !value.is_null() || turn.reply["result"].get(name).is_some());
    }
    decoded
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
                    return Err(format!("{at}: {value} isn’t one of {rule}"));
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
                                    Value::Bool(false) => return Err(format!("{at}: {name} isn’t declared")),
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
                        Some("uint32") => 0..=i128::from(u32::MAX),
                        Some("int32") => i128::from(i32::MIN)..=i128::from(i32::MAX),
                        Some("int64") => i128::from(i64::MIN)..=i128::from(i64::MAX),
                        _ => return Err(format!("{at}: unsupported format {rule}")),
                    };
                    if !range.contains(&number) {
                        return Err(format!("{at}: {value} isn’t a {rule}"));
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
                        Some("^[0-9a-f]{64}$") => {
                            text.len() == 64
                                && text
                                    .bytes()
                                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
                        }
                        Some("^[a-z-]+(/[a-z-]+)?$") => {
                            text.split('/').count() <= 2
                                && text.split('/').all(|part| {
                                    !part.is_empty() && part.chars().all(|c| c.is_ascii_lowercase() || c == '-')
                                })
                        }
                        _ => return Err(format!("{at}: unsupported pattern {rule}")),
                    };
                    if !fits {
                        return Err(format!("{at}: {text:?} doesn’t match {rule}"));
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
