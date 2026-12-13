//! Every system offers the same things. What one system lacks is written down
//! in `fixtures/parity-gaps.txt`, one line per gap, and this test keeps that
//! list exact: a new gap fails it, and so does a closed gap still listed. The
//! list may only shrink.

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
        let generated_or_test = name.contains(".test.") || path.components().any(|part| part.as_os_str() == "vendor");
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
fn named_non_copy(path: &str, before: &str, text: &str) -> bool {
    // In WinUI Text("key") looks up a generated word. Text = "Label" is visible copy.
    if path.ends_with(".cs")
        && before.trim_end().ends_with("Text(")
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return true;
    }
    let names: &[&str] = match path {
        "native/linux/src/main.rs" => &["Ibis Nightly"],
        "native/linux/src/settings/login.rs" => &["Desktop Entry"],
        // PowerShell suppresses exception text and sends only the HRESULT to WordActionError.
        "plugins/word/windows.mjs" => &[
            "Place the selection in the main text.",
            "Word did not keep the new field.",
        ],
        "plugins/word/mac.mjs" => &["Microsoft Word"],
        // Fixed archive paths from service/share.rs, as in the Mac's HomeStore.
        "native/windows/IbisPicker/IbisWindow.References.cs" => &["Reading list.html", "Reading list.txt"],
        // A protocol invariant in the copy-only path, never a UI label.
        "native/windows/IbisPicker/PickerEngine.cs" => &["A copy cannot run a paste."],
        // Font-size specimen, with the actual choice label underneath.
        "native/windows/IbisPicker/SettingsRows.cs" => &["Aa"],
        "native/windows/IbisPicker/PickerWindow.Peek.cs" => &["Cascadia Mono, Consolas"],
        _ => match path.strip_prefix("native/macos/Sources/IbisNative/") {
            Some("App/ReviewState.swift") => &[
                r"\(count) results below the stationary search field",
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
            Some("Home/HomeStore.swift") => &[
                r"\(name) \(suffix).zip",
                "Ibis Packs",
                "Ibis Share",
                "Reading list.html",
                "Reading list.txt",
            ],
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

/// Check visible one-word labels as well as phrases. Keep the original spelling
/// in reports, including the expression in an interpolated message.
struct ShellCopy {
    literal: regex::Regex,
    phrase: regex::Regex,
    label: regex::Regex,
    word: regex::Regex,
    error: regex::Regex,
    interpolation: regex::Regex,
}

impl ShellCopy {
    fn new() -> Self {
        let re = |pattern| regex::Regex::new(pattern).unwrap();
        Self {
            literal: re(r#""((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|`((?:[^`\\]|\\.)*)`"#),
            phrase: re(r"^[A-Z][a-z]*[,:]?(?:[ ’'][A-Za-z…,.!?’'-]+)+[.…!?]?$"),
            label: re(r"\b(?:(?:Text|Content|Header|Label)\s*=|(?:Text|Label|Button|Toggle|Menu|say)\s*\()\s*$"),
            error: re(r"\b(?:new Error|raise (?:ValueError|WriterError|RuntimeError|Exception))\(\s*f?$"),
            word: re(r"^[A-Za-z]+[.…!?]?$"),
            interpolation: re(r"\$?\{[^{}]+\}|\\\([^()]+\)"),
        }
    }

    fn visible(&self, before: &str, text: &str) -> bool {
        let plain = self.interpolation.replace_all(text, "Value");
        (self.phrase.is_match(&plain)
            && self
                .interpolation
                .replace_all(text, "")
                .contains(|c: char| c.is_ascii_alphabetic()))
            || (self.error.is_match(before) && text.contains(' '))
            || (self.word.is_match(text) && self.label.is_match(before))
    }
}

#[test]
fn shell_copy_includes_short_labels_and_interpolated_phrases() {
    let copy = ShellCopy::new();
    for example in [
        r#"Text="Help""#,
        "Content = 'Cancel'",
        "Header=\"Details\"",
        "Label(\"Save\", systemImage: icon)",
        "Button(\"Open\")",
        "say('Retry')",
        "throw new Error(`unknown command: ${command}`)",
        "raise ValueError('Try again.')",
        "throw Error(`Could not open ${file}.`)",
        "alert(`Try again`)",
        "alert(`Hello, ${name}!`)",
        "say(f'Open {name}')",
    ] {
        let literal = copy.literal.captures(example).unwrap();
        let text = literal.iter().skip(1).flatten().next().unwrap();
        assert!(
            copy.visible(&example[..literal.get(0).unwrap().start()], text.as_str()),
            "{example}"
        );
    }
}

/// English an app writes itself instead of reading it from `locales/`.
fn shell_literals() -> BTreeSet<String> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let copy = ShellCopy::new();
    // Swift's static metadata needs its English fallback at the call site. The
    // bundle check in scripts/macos-system-words.mjs checks the compiled metadata.
    let intent_default =
        regex::Regex::new(r#"LocalizedStringResource\("(intent-[a-z0-9-]+)", defaultValue: "((?:[^"\\]|\\.)*)"\)"#)
            .unwrap();
    let system_words = ibis_engine::picker::system_words(Language::English);
    let system_english = &system_words["Localizable"];
    // Shortcuts use \(.applicationName) and parameter summaries use \(\.$query).
    let swift_parameter = regex::Regex::new(r"\\\(\\?\.\$?(\w+)\)").unwrap();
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
            if code.starts_with("//") || code.starts_with('*') || (relative.ends_with(".py") && code.starts_with('#')) {
                continue;
            }
            for capture in copy.literal.captures_iter(line) {
                let before = &line[..capture.get(0).unwrap().start()];
                let value = capture.iter().skip(1).flatten().next().unwrap();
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
                // App Intents also require literal parameter summaries and shortcut phrases.
                if relative.ends_with(".swift") && swift_parameter.is_match(text) {
                    let key = swift_parameter.replace_all(text, "$${$1}");
                    assert!(
                        system_words.values().any(|table| table.contains_key(key.as_ref())),
                        "{relative}: no catalogue entry for {key}"
                    );
                    continue;
                }
                if !checked && copy.visible(before, text) && !named_non_copy(&relative, before, text) {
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
    let cases = regex::Regex::new(r"case PickerActionId\.([A-Za-z]+)\b").unwrap();
    let runners: BTreeSet<_> = cases.captures_iter(source).map(|case| case[1].to_owned()).collect();
    for command in keys::COMMANDS {
        if keys::available(command, System::Windows)
            && !matches!(command, PickerActionId::RowMenu | PickerActionId::RespondToNotice)
        {
            assert!(
                runners.contains(&format!("{command:?}")),
                "Windows needs a runner for {command:?}"
            );
        }
    }
}

#[test]
fn gnome_does_not_offer_a_command_it_cannot_run() {
    let source = include_str!("../../../native/linux/src/main.rs");
    let (_, rest) = source.split_once(NOT_BUILT).expect("GNOME names its missing commands");
    let (arm, _) = rest.split_once("=> {}").expect("GNOME has one empty match arm");
    let word = regex::Regex::new(r"\b([A-Z][A-Za-z]+)\b").unwrap();
    assert!(word.is_match(arm));
    for capture in word.captures_iter(arm) {
        let name = &capture[1];
        let command = keys::COMMANDS
            .into_iter()
            .find(|command| format!("{command:?}") == name)
            .unwrap_or_else(|| panic!("GNOME: {name} is not a picker command with a key"));
        assert!(
            !keys::available(command, System::Linux),
            "GNOME needs a runner for {name}"
        );
    }
}
