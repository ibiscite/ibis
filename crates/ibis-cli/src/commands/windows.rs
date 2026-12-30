//! What a window can do with someone's sources or text, a command can do too, and every command has a
//! window or a reason. `fixtures/command-windows.txt` is the one list for both directions.
use ibis_core::contract::home::{HomeLibraryChange, HomeWork};
use ibis_core::contract::{picker::PickerActionId, settings::SettingsRowId};
use ibis_engine::ShellMethod;
use serde_json::Value;
use std::collections::BTreeSet;

fn commands(root: &clap::Command, prefix: &str, names: &mut BTreeSet<String>) {
    for command in root.get_subcommands() {
        let name = format!("{prefix}{}", command.get_name());
        commands(command, &format!("{name} "), names);
        names.insert(name);
    }
}

/// Every name a contract enum has on the wire.
fn names<T: schemars::JsonSchema>(kind: &str) -> Vec<String> {
    let schema = Value::from(schemars::schema_for!(T));
    let plain = schema["enum"].as_array().into_iter().flatten().cloned();
    let cases = schema["oneOf"].as_array().into_iter().flatten().flat_map(|case| {
        let tagged = case["properties"]["action"]["const"].clone();
        let listed = case["enum"].as_array().cloned().unwrap_or_default();
        listed.into_iter().chain([case["const"].clone(), tagged])
    });
    plain
        .chain(cases)
        .filter_map(|name| Some(format!("{kind}{}", name.as_str()?)))
        .collect()
}

#[test]
fn every_command_has_a_window_and_every_window_action_a_command_or_a_reason() {
    let mut all = BTreeSet::new();
    commands(&crate::command(), "", &mut all);
    let settings = names::<SettingsRowId>("settings:");
    let actions: BTreeSet<_> = [
        names::<PickerActionId>(""),
        names::<HomeWork>("document:"),
        names::<HomeLibraryChange>("library:"),
        ShellMethod::ALL.map(|method| method.as_str().to_owned()).into(),
    ]
    .concat()
    .into_iter()
    .collect();
    let (mut covered, mut done) = (BTreeSet::new(), BTreeSet::new());
    let lines = include_str!("../../../../fixtures/command-windows.txt").lines();
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with('#')) {
        let (left, right) = line.split_once(" | ").unwrap();
        // A reason starts with a capital letter, and a command never does.
        let reason = left.starts_with(char::is_uppercase);
        let named = if reason { right } else { left }.split(", ");
        let named: Vec<_> = named.filter(|name| all.contains(*name)).collect();
        for name in &named {
            assert!(covered.insert((*name).to_owned()), "duplicate command {name}");
        }
        if reason && !named.is_empty() {
            assert_eq!(named.len(), right.split(", ").count(), "obsolete command in {line}");
            continue;
        }
        assert!(
            reason || named.len() == left.split(", ").count(),
            "obsolete command in {line}"
        );
        for action in right.split_whitespace() {
            assert!(
                settings.iter().any(|row| row == action) || actions.contains(action),
                "gone from the windows: {action}"
            );
            assert!(done.insert(action.to_owned()), "written down twice: {action}");
        }
    }
    // A folder's command needs no line.
    for ability in ibis_engine::abilities::ALL {
        let mut name = ability.mode.unwrap_or(ability.id);
        while !all.contains(name) {
            let shorter = name.rsplit_once(' ');
            name = shorter.unwrap_or_else(|| panic!("no command for {}", ability.id)).0;
        }
        covered.insert(name.to_owned());
    }
    let missing: Vec<_> = all.difference(&covered).collect();
    assert!(missing.is_empty(), "commands without a window: {missing:?}");
    let missing: Vec<_> = actions.difference(&done).collect();
    assert!(
        missing.is_empty(),
        "A window can do this. Give it a command, or a reason in the list: {missing:?}"
    );
}
