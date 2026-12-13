//! Every system offers the same things. What one system lacks is written down
//! in `fixtures/parity-gaps.txt`, one line per gap, and this test keeps that
//! list exact: a new gap fails it, and so does a closed gap still listed. The
//! list may only shrink against the ledger at the PR base.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ibis_core::contract::Language;
use ibis_core::contract::picker::PickerActionId;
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
    // Word has no Linux version. GTK 4 can't place a window, so GNOME keeps no position to reset.
    system == "gnome" && surface == "picker" && (item.starts_with("word-") || item == "reset-position")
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

fn ledger(source: &str) -> BTreeSet<String> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn ledger_errors(found: &BTreeSet<String>, listed: &BTreeSet<String>, base: Option<&BTreeSet<String>>) -> Vec<String> {
    let mut errors: Vec<_> = found
        .difference(listed)
        .map(|gap| format!("New gap between systems: {gap}"))
        .chain(
            listed
                .difference(found)
                .map(|gap| format!("Delete the closed gap: {gap}")),
        )
        .collect();
    if let Some(base) = base {
        errors.extend(
            listed
                .difference(base)
                .map(|gap| format!("Gap added since the PR base: {gap}")),
        );
    }
    errors
}

#[test]
fn every_gap_between_systems_is_written_down_and_the_list_only_shrinks() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/parity-gaps.txt");
    let listed = ledger(&std::fs::read_to_string(path).unwrap());
    let base = std::env::var_os("IBIS_PARITY_BASE_LEDGER")
        .map(|path| ledger(&std::fs::read_to_string(path).expect("CI must provide the PR base parity ledger")));
    let errors = ledger_errors(&gaps(), &listed, base.as_ref());
    assert!(errors.is_empty(), "{path}:\n{}", errors.join("\n"));
}

#[test]
fn a_gap_cannot_be_added_to_the_ledger_to_make_ci_pass() {
    let base = ledger("gnome picker quick-look-pdf");
    let proposed = ledger("gnome picker quick-look-pdf\nwindows picker verify-citations");
    assert_eq!(
        ledger_errors(&proposed, &proposed, Some(&base)),
        ["Gap added since the PR base: windows picker verify-citations"]
    );
    assert_eq!(
        ledger_errors(&proposed, &base, Some(&base)),
        ["New gap between systems: windows picker verify-citations"]
    );
}

#[test]
fn the_last_exemption_must_be_removed_when_the_gap_closes() {
    let base = ledger("gnome picker quick-look-pdf");
    let empty = ledger("# No exemptions\n\n");
    assert_eq!(
        ledger_errors(&empty, &base, Some(&base)),
        ["Delete the closed gap: gnome picker quick-look-pdf"]
    );
    assert!(ledger_errors(&empty, &empty, Some(&base)).is_empty());
}

/// The native apps' own source, without generated files.
fn shell_sources() -> Vec<std::path::PathBuf> {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                // WinUI copies Windows App SDK assets into its build output.
                if dir.ends_with("native/windows/IbisPicker")
                    && matches!(entry.file_name().to_str(), Some("obj" | "bin"))
                {
                    continue;
                }
                walk(&path, out);
            } else if path.extension().is_some_and(|ext| {
                ["swift", "cs", "rs", "xaml", "mjs", "js", "html", "py"].contains(&&*ext.to_string_lossy())
            }) {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    // Every app and plugin a person reads: the three apps, the Word pane, the
    // Obsidian plugin and the LibreOffice macro.
    for dir in [
        "native/macos/Sources",
        "native/windows/IbisPicker",
        "native/linux/src",
        "plugins/word",
        "plugins/obsidian",
        "plugins/libreoffice",
    ] {
        walk(&root.join(dir), &mut files);
    }
    files.retain(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        let generated_or_test = name.contains(".test.")
            || name.ends_with(".Tests.cs")
            || path.components().any(|part| part.as_os_str() == "vendor");
        !(generated_or_test
            || name.ends_with(".g.cs")
            || [
                "EngineContract.swift",
                "PickerWords.swift",
                "SettingsDeclaration.swift",
                "LayoutTokens.swift",
                "action-errors.generated.mjs",
            ]
            .contains(&name.as_ref()))
    });
    files.sort();
    files
}

/// Stable names, review harness inputs and invented records have no interface translation.
fn named_non_copy(path: &str, text: &str) -> bool {
    let names: &[&str] = match path {
        "native/linux/src/main.rs" => &["Ibis Nightly"],
        "native/linux/src/settings/login.rs" => &["Desktop Entry"],
        "plugins/word/mac.mjs" => &["Microsoft Word"],
        // Fixed archive paths from service/share.rs, as in the Mac's HomeStore.
        "native/windows/IbisPicker/IbisWindow.References.cs" => &["Reading list.html", "Reading list.txt"],
        "native/windows/IbisPicker/PickerWindow.Peek.cs" => &["Cascadia Mono, Consolas"],
        _ => match path.strip_prefix("native/macos/Sources/IbisNative/") {
            Some("App/ReviewState.swift") => &[
                "Check Library in Cited",
                "Differentiate Without Colour is off",
                "Each tide rewrote the edge of the harbour.",
                "Field Notes",
                "Field Notes.bib",
                "Field Notes.md",
                "First run",
                "Ibis window",
                "Increase Contrast is off",
                "Invented References.bib",
                "Larger Text capture requires an isolated settings directory",
                "Larger Text to apply",
                "Lecture Notes",
                "Reading Log",
                "Reduce Transparency is off",
                "Settings to load",
                "Thesis Drafts",
            ],
            Some("App/WordPane.swift") => &["For Word"],
            Some("Demo/DemoExternal.swift") => &["Microsoft Word"],
            Some("Demo/DemoSession.swift") => &["Demo Library Copy.json", "Sample References.json"],
            Some("Engine/EngineClient.swift") => &["Ibis engine"],
            Some("Home/HomeStore.swift") => &["Ibis Packs", "Ibis Share", "Reading list.html", "Reading list.txt"],
            Some("Library/LibraryEngine.swift") => &["Ibis Library engine"],
            Some("Picker/PickerCitationShelf.swift") => &["Details Back", "Details Copy"],
            Some("Picker/PickerFormatMenu.swift") => &["Format Back", "Format Options", "Remember Format"],
            Some("Picker/PickerPractice.swift") => &["Sample References"],
            Some("Settings/AppearancePreview.swift") => &["Reading the Tide Line", "Shorelines in Motion"],
            _ => &[],
        },
    };
    names.contains(&text)
}

/// English an app writes itself instead of reading it from `locales/`: a
/// capitalised phrase of two or more words in a string literal, outside
/// comments and tests.
fn shell_literals() -> BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap();
    // Swift's static metadata needs its English fallback at the call site. The
    // bundle check in scripts/macos-system-words.mjs checks the compiled metadata.
    let intent_default =
        regex::Regex::new(r#"LocalizedStringResource\("(intent-[a-z0-9-]+)", defaultValue: "((?:[^"\\]|\\.)*)"\)"#)
            .unwrap();
    let system_words = ibis_engine::picker::system_words(Language::English);
    let system_english = &system_words["Localizable"];
    let phrase = regex::Regex::new(r"^[A-Z][a-z]+(?:[ ’'][A-Za-z…,.!?’'-]+)+[.…!?]?$").unwrap();
    let mut found = BTreeSet::new();
    for path in shell_sources() {
        let relative = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let source = std::fs::read_to_string(&path).unwrap();
        // The mobile plugin has no engine. gen.mjs checks the catalogue table
        // it ships, and this guard still checks the handwritten code around it.
        let sections = if relative == "plugins/obsidian/main.js" {
            let (before, generated) = source
                .split_once("// Generated by node scripts/gen.mjs from the catalogue's obsidian-* messages.")
                .expect("Obsidian's generated words have a start marker");
            let (_, after) = generated
                .split_once("// End of generated words.")
                .expect("Obsidian's generated words have an end marker");
            [before, after]
        } else {
            [source.as_str(), ""]
        };
        for line in sections.into_iter().flat_map(str::lines) {
            let code = line.trim_start();
            if code.starts_with("#[cfg(test)]") || code.starts_with("mod tests") {
                break;
            }
            if code.starts_with("//") || code.starts_with('*') || code.starts_with("///") {
                continue;
            }
            for capture in literal.captures_iter(line) {
                let value = capture.get(1).unwrap();
                let text = value.as_str();
                let checked = relative.ends_with(".swift")
                    && intent_default.captures_iter(line).any(|intent| {
                        if intent.get(2).unwrap().range() != value.range() {
                            return false;
                        }
                        let id = &intent[1];
                        assert_eq!(
                            system_english.get(id).map(String::as_str),
                            Some(text),
                            "{relative}: {id} must use the catalogue's English as its default"
                        );
                        true
                    });
                if !checked && phrase.is_match(text) && !named_non_copy(&relative, text) {
                    found.insert(format!("{relative}: {text}"));
                }
            }
        }
    }
    found
}

#[test]
fn the_apps_write_no_english_of_their_own_and_the_list_only_shrinks() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/shell-literals.txt");
    let listed: BTreeSet<String> = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect();
    let found = shell_literals();
    let new: Vec<_> = found.difference(&listed).collect();
    let gone: Vec<_> = listed.difference(&found).collect();
    assert!(
        new.is_empty(),
        "English written in an app. Put it in locales/en-US.ftl and read it through the generated words, \
         or mark a fixed name or review fixture in named_non_copy: {new:#?}"
    );
    assert!(
        gone.is_empty(),
        "These lines are gone from the apps. Delete them from {path}: {gone:#?}"
    );
}

/// The line each app puts over the commands it cannot run yet. The arm under
/// it must name only commands `keys::available` keeps off that system, so a
/// command the engine offers is never a button that does nothing.
const NOT_BUILT: &str = "// Not built on this system yet: fixtures/parity-gaps.txt lists each.";

#[test]
fn windows_runs_every_available_picker_command() {
    // The last Windows gap closed. Check the runners directly instead of requiring
    // an empty "not built" arm. Row menus and notices have their own controls.
    let source = include_str!("../../../native/windows/IbisPicker/PickerWindow.Commands.cs");
    let missing = missing_windows_runners(source);
    assert!(missing.is_empty(), "Windows needs picker runners for {missing:?}");
}

fn missing_windows_runners(source: &str) -> Vec<PickerActionId> {
    let (_, source) = source
        .split_once("private void Execute(")
        .expect("Windows dispatches picker commands");
    let (source, _) = source
        .split_once("\n    }")
        .expect("the picker dispatcher has a closing brace");
    let cases = regex::Regex::new(r"case PickerActionId\.([A-Za-z]+)\b").unwrap();
    let runners: BTreeSet<_> = cases.captures_iter(source).map(|case| case[1].to_owned()).collect();
    keys::COMMANDS
        .into_iter()
        .filter(|&command| {
            keys::available(command, System::Windows)
                && !matches!(command, PickerActionId::RowMenu | PickerActionId::RespondToNotice)
                && !runners.contains(&format!("{command:?}"))
        })
        .collect()
}

#[test]
fn an_available_command_needs_a_handler_in_the_dispatcher() {
    let source = include_str!("../../../native/windows/IbisPicker/PickerWindow.Commands.cs");
    let missing_handler = source.replace("case PickerActionId.KeepOpen:", "case PickerActionId.KeepClosed:");
    assert_eq!(missing_windows_runners(&missing_handler), [PickerActionId::KeepOpen]);
}

#[test]
fn gnome_does_not_offer_a_command_it_cannot_run() {
    let source = include_str!("../../../native/linux/src/main.rs");
    let arm = source.split_once(NOT_BUILT).map_or("", |(_, rest)| {
        rest.split_once("=> {}").expect("GNOME has one empty match arm").0
    });
    let word = regex::Regex::new(r"\b([A-Z][A-Za-z]+)\b").unwrap();
    let mut placeholders = BTreeSet::new();
    for capture in word.captures_iter(arm) {
        let variant = &capture[1];
        let command = keys::COMMANDS
            .into_iter()
            .find(|command| format!("{command:?}") == variant)
            .unwrap_or_else(|| panic!("GNOME: {variant} is not a picker command with a key"));
        placeholders.insert(format!("gnome picker {}", name(command)));
    }
    let expected: BTreeSet<_> = gaps()
        .into_iter()
        .filter(|gap| gap.starts_with("gnome picker "))
        .collect();
    assert_eq!(
        placeholders, expected,
        "GNOME's empty dispatch arms must match its picker gaps"
    );
}
