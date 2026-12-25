//! What rests until after the first release shows nowhere, on any system.
use ibis_core::contract::settings::SettingsRowId;
use ibis_core::contract::{ErrorCode, Language, Snapshot};
use ibis_core::destination::System;
use ibis_engine::settings::declaration::{Platform, compile};
use ibis_engine::{Cancellation, Engine, Method, keys};
use serde_json::{Value, json};
use std::sync::Arc;

const METHODS: [Method; 2] = [Method::DeadLinkCheck, Method::ArchiveLink];
const ROWS: [SettingsRowId; 5] = [
    SettingsRowId::InterfaceLanguage,
    SettingsRowId::ConnectionGoogleDocs,
    SettingsRowId::KeyDeadLinkCheck,
    SettingsRowId::KeyArchiveLink,
    SettingsRowId::KeySaveArchiveLink,
];

/// Every string a declaration names, wherever it stands.
fn strings(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::String(text) => found.push(text.clone()),
        Value::Array(values) => values.iter().for_each(|value| strings(value, found)),
        Value::Object(fields) => fields.values().for_each(|value| strings(value, found)),
        _ => {}
    }
}

#[test]
fn settings_welcome_menus_and_the_demo_leave_it_out() {
    let mut hidden: Vec<String> = ROWS.map(|row| json!(row).as_str().unwrap().to_owned()).into();
    hidden.extend(["demo-present", "settings-welcome-writing-google-docs-line"].map(str::to_owned));
    hidden.extend(["dead-link-check", "archive-link", "save-archive-link"].map(str::to_owned));
    for platform in Platform::ALL {
        let mut declaration = json!(compile(platform, Language::English).unwrap());
        // The word table may hold more than any page shows.
        declaration.as_object_mut().unwrap().remove("words");
        let mut found = Vec::new();
        strings(&declaration, &mut found);
        assert!(found.len() > 100);
        for id in &hidden {
            assert!(!found.contains(id), "{} shows {id}", platform.id());
        }
    }
}

#[test]
fn no_key_command_or_service_reaches_it() {
    let engine = Engine::from_snapshot(Arc::new(Snapshot::new(vec![]).unwrap()));
    for method in Method::ALL {
        assert_eq!(method.offered(), !METHODS.contains(&method), "{}", method.as_str());
    }
    let url = "https://atlas.example/";
    for (method, params) in [
        (Method::DeadLinkCheck, json!({"target":{"scope":"one","value":url}})),
        (Method::ArchiveLink, json!({"url":url})),
    ] {
        let refused = engine.dispatch(method, &params, &Cancellation::default()).unwrap_err();
        assert_eq!(refused.code, ErrorCode::Usage, "{}", method.as_str());
    }
    for command in keys::COMMANDS {
        let name = json!(command);
        let rests = ["dead-link-check", "archive-link", "save-archive-link"].contains(&name.as_str().unwrap());
        for system in [System::Macos, System::Windows, System::Linux] {
            assert!(!(rests && keys::available(command, system)), "{name}");
        }
    }
}

#[test]
fn the_interface_speaks_only_reviewed_languages() {
    for language in Language::ALL {
        assert_eq!(Language::negotiate([language.tag()]), Language::English);
        // A document keeps its own language, whatever Ibis's window speaks.
        assert_eq!(Language::of_document(language.tag()), language);
    }
}
