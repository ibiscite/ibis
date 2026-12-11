//! Every system offers the same things. What one system lacks is written down
//! in `fixtures/parity-gaps.txt`, one line per gap, and this test keeps that
//! list exact: a new gap fails it, and so does a closed gap still listed. The
//! list may only shrink.

#![allow(clippy::unwrap_used)]

use ibis_core::destination::System;
use ibis_engine::keys;
use ibis_engine::settings::declaration::{self, Platform};
use std::collections::BTreeSet;

const SYSTEMS: [(System, Platform, &str); 3] = [
    (System::Macos, Platform::MacOS, "mac"),
    (System::Windows, Platform::Windows, "windows"),
    (System::Linux, Platform::Linux, "gnome"),
];

fn name<T: serde::Serialize>(value: T) -> String {
    serde_json::to_value(value).unwrap().as_str().unwrap().to_owned()
}

/// Gaps that are not gaps: the system has nothing to offer there.
fn not_applicable(system: &str, surface: &str, item: &str) -> bool {
    // Word has no Linux version.
    system == "gnome" && surface == "picker" && item.starts_with("word-")
}

fn gaps() -> BTreeSet<String> {
    let mut gaps = BTreeSet::new();
    let mut note = |system: &str, surface: &str, item: String| {
        if !not_applicable(system, surface, &item) {
            gaps.insert(format!("{system} {surface} {item}"));
        }
    };
    // Picker commands: any command one system offers, the others should too.
    for command in keys::COMMANDS {
        if !SYSTEMS.iter().any(|(system, ..)| keys::available(command, *system)) {
            continue;
        }
        for (system, _, label) in SYSTEMS {
            if !keys::available(command, system) {
                note(label, "picker", name(command));
            }
        }
    }
    // The menu bar or tray menu.
    let menus: Vec<_> = SYSTEMS
        .iter()
        .map(|(_, platform, label)| (*label, declaration::status_menu(*platform)))
        .collect();
    let every: BTreeSet<String> = menus
        .iter()
        .flat_map(|(_, items)| items.iter().map(|item| name(item.command)))
        .collect();
    for (label, items) in &menus {
        let here: BTreeSet<String> = items.iter().map(|item| name(item.command)).collect();
        for command in every.difference(&here) {
            note(label, "menu", command.clone());
        }
    }
    gaps
}

#[test]
fn every_gap_between_systems_is_written_down_and_the_list_only_shrinks() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/parity-gaps.txt");
    let listed: BTreeSet<String> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let found = gaps();
    let new: Vec<_> = found.difference(&listed).collect();
    let closed: Vec<_> = listed.difference(&found).collect();
    assert!(
        new.is_empty(),
        "New gaps between systems. Build the feature on every system in the same change, \
         rather than adding it here: {new:#?}"
    );
    assert!(
        closed.is_empty(),
        "These gaps are closed. Delete their lines from {path}: {closed:#?}"
    );
}
