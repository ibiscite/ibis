//! Every command, including each nested verb, has an entry point or an explicit reason.
use ibis_core::contract::{picker::PickerActionId, settings::SettingsRowId};
use std::collections::BTreeSet;

fn commands(root: &clap::Command, prefix: &str, names: &mut BTreeSet<String>) {
    for command in root.get_subcommands() {
        let name = format!("{prefix}{}", command.get_name());
        commands(command, &format!("{name} "), names);
        names.insert(name);
    }
}

#[test]
fn every_command_has_a_window_or_a_reason() {
    let mut actual = BTreeSet::new();
    commands(&crate::command(), "", &mut actual);
    let mut covered = BTreeSet::new();
    for line in include_str!("../../../../fixtures/command-windows.txt").lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (target, names) = line.split_once(" | ").unwrap();
        let (kind, id) = target.split_once(' ').unwrap();
        let valid = match kind {
            "ability" => ibis_engine::abilities::find(id).is_some(),
            "settings" => serde_json::from_value::<SettingsRowId>(id.into()).is_ok(),
            "picker" => serde_json::from_value::<PickerActionId>(id.into()).is_ok(),
            "except" => id.split_whitespace().count() >= 3,
            _ => false,
        };
        assert!(valid, "unknown window target or missing reason in {line}");
        for name in names.split(", ") {
            assert!(covered.insert(name.to_owned()), "duplicate command {name}");
        }
    }
    let missing = actual.difference(&covered).collect::<Vec<_>>();
    let stale = covered.difference(&actual).collect::<Vec<_>>();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "without a window {missing:?}, obsolete {stale:?}"
    );
}
