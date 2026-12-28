//! What rests until after the first release shows nowhere, on any system.
use ibis_core::contract::Language;
use ibis_core::contract::settings::SettingsRowId;
use ibis_engine::settings::declaration::{Platform, compile};
use serde_json::{Value, json};

const ROWS: [SettingsRowId; 2] = [SettingsRowId::InterfaceLanguage, SettingsRowId::ConnectionGoogleDocs];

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
fn settings_welcome_and_the_demo_leave_it_out() {
    let mut hidden: Vec<String> = ROWS.map(|row| json!(row).as_str().unwrap().to_owned()).into();
    hidden.extend(["demo-present", "settings-welcome-writing-google-docs-line"].map(str::to_owned));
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
fn the_interface_speaks_only_reviewed_languages() {
    for language in Language::ALL {
        assert_eq!(Language::negotiate([language.tag()]), Language::English);
        // A document keeps its own language, whatever Ibis's window speaks.
        assert_eq!(Language::of_document(language.tag()), language);
    }
}
