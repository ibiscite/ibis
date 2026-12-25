//! Every preference a Settings row offers, set the way the apps set it, must
//! read back the same after a restart, through `ibis settings get`, after a
//! hand edit of the file, and return to its default on reset. The rows come
//! from the declaration every shell draws, so a new preference is covered
//! without a new test.
#![cfg(test)]

use crate::support::settings as fixture;
use ibis_core::contract::settings::{
    Preference, PreferenceValue, SettingsChangeRequest, SettingsReadRequest, SettingsResult,
};
use ibis_core::contract::{Language, Resting};
use ibis_engine::settings::declaration::{self, Binding, Control, Platform};
use ibis_engine::settings::{self, native};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::Path;

fn change(path: &Path, request: SettingsChangeRequest, what: impl std::fmt::Debug) -> SettingsResult {
    let owner = settings::Owner::open(path.to_path_buf());
    native::change_settings(request, &owner, None, |_, _| unreachable!("no library changes here"))
        .unwrap_or_else(|error| panic!("{what:?}: {error:?}"))
}

fn read(path: &Path) -> SettingsResult {
    let owner = settings::Owner::open(path.to_path_buf());
    native::read_settings(SettingsReadRequest::Read {}, &owner, None).unwrap_or_else(|error| panic!("{error:?}"))
}

/// The value as the file holds it: a switch as a boolean, a choice as its id.
fn file_value(value: &PreferenceValue) -> Value {
    serde_json::to_value(value).unwrap()
}

fn raw(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_preference_row_round_trips_through_restart_the_command_line_a_hand_edit_and_reset() {
    let mut covered = BTreeSet::new();
    // Rows this system shows as a preference. The Mac's language row shares its id with the
    // other systems' choice but opens System Settings, so it never shows as changed.
    let here: std::collections::HashSet<_> = declaration::compile(Platform::HERE, Language::English)
        .unwrap()
        .pages
        .iter()
        .flat_map(|page| &page.groups)
        .flat_map(|group| &group.rows)
        .filter(|row| matches!(row.binding, Binding::Preference { .. }))
        .map(|row| row.id)
        .collect();
    for platform in Platform::ALL {
        let declared = declaration::compile(platform, Language::English).unwrap();
        let rows = declared
            .pages
            .iter()
            .flat_map(|page| &page.groups)
            .flat_map(|group| &group.rows);
        for row in rows {
            let Binding::Preference { key } = row.binding else {
                continue;
            };
            if !covered.insert(key.file_key()) {
                continue;
            }
            let (declared, options) = match &row.control {
                Control::Toggle { default } => (
                    PreferenceValue::Switch(*default),
                    vec![PreferenceValue::Switch(true), PreferenceValue::Switch(false)],
                ),
                Control::Choice { options, default, .. } => (
                    PreferenceValue::Choice((*default).to_owned()),
                    options
                        .iter()
                        .map(|option| PreferenceValue::Choice(option.id.to_owned()))
                        .collect(),
                ),
                _ => panic!("{key:?} is a preference its row can’t set"),
            };
            let (_dir, path) = fixture::file();
            // Some defaults depend on the system, so the running one decides.
            let default = read(&path).preferences.value(key);
            if matches!(
                (platform, Platform::HERE),
                (Platform::MacOS, Platform::MacOS)
                    | (Platform::Windows, Platform::Windows)
                    | (Platform::Linux, Platform::Linux)
            ) {
                // The offline test profile overrides the live value. The
                // declaration still describes the normal app default.
                if key == Preference::OnlineActions && std::env::var_os("IBIS_TEST_PROFILE").is_some_and(|v| v == "1") {
                    assert_eq!(declared, PreferenceValue::Switch(settings::DEFAULTS.online_actions));
                    assert_eq!(default, PreferenceValue::Switch(false));
                } else {
                    assert_eq!(declared, default, "{key:?}: the row shows the default the engine uses");
                }
            }
            let values: Vec<_> = options.into_iter().filter(|value| *value != default).collect();
            assert!(!values.is_empty(), "{key:?} offers no value besides its default");
            for value in &values {
                let shown = change(
                    &path,
                    SettingsChangeRequest::Set {
                        key,
                        value: value.clone(),
                    },
                    (key, value),
                );
                assert_eq!(
                    &shown.preferences.value(key),
                    value,
                    "{key:?} as Settings shows the change"
                );
                assert_eq!(
                    shown.changed_rows.contains(&row.id),
                    here.contains(&row.id),
                    "{key:?} shows as changed only where the row edits the preference"
                );
                assert_eq!(&read(&path).preferences.value(key), value, "{key:?} after a restart");
                let owner = settings::Owner::open(path.clone());
                assert_eq!(
                    native::get_key(&owner, key.file_key()).unwrap(),
                    file_value(value),
                    "{key:?} as `ibis settings get` reads it"
                );
                assert_eq!(
                    raw(&path)[key.file_key()],
                    file_value(value),
                    "{key:?} as the file holds it"
                );
            }
            // A person edits the file by hand: Settings shows their value.
            let mut edited = raw(&path);
            edited[key.file_key()] = file_value(&values[0]);
            std::fs::write(&path, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
            assert_eq!(
                read(&path).preferences.value(key),
                values[0],
                "{key:?} after a hand edit"
            );
            // A row resets where this system shows it.
            if here.contains(&row.id) {
                let reset = change(&path, SettingsChangeRequest::ResetRow { row: row.id }, (key, "reset"));
                assert_eq!(reset.preferences.value(key), default, "{key:?} after reset");
                assert!(
                    !reset.changed_rows.contains(&row.id),
                    "{key:?} no longer shows as changed"
                );
            }
        }
    }
    let every: BTreeSet<_> = Preference::ALL
        .iter()
        // The draft languages rest, and their row with them.
        .filter(|key| **key != Preference::InterfaceLanguage || Resting::DraftLanguages.offered())
        .map(|key| key.file_key())
        .collect();
    assert_eq!(covered, every, "every preference has a Settings row on some system");
}
