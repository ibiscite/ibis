//! Every system offers the same things. A picker command that one app has no
//! code for is written down in `fixtures/parity-gaps.txt`, one line per gap, and
//! this test keeps that list exact: a new gap fails it, and so does a closed gap still listed. The
//! list may only shrink against the ledger at the PR base.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ibis_core::contract::Language;
use ibis_core::contract::picker::PickerActionId;
use ibis_core::destination::System;
use ibis_engine::keys;
use ibis_engine::settings::declaration::Platform;
use std::collections::{BTreeMap, BTreeSet};

const SYSTEMS: [(System, Platform, &str); 3] = [
    (System::Macos, Platform::MacOS, "mac"),
    (System::Windows, Platform::Windows, "windows"),
    (System::Linux, Platform::Linux, "gnome"),
];

#[test]
fn the_picker_opens_as_tall_on_every_system() {
    use ibis_core::contract::settings::PickerSize;
    use ibis_engine::picker::layout::picker_frame;
    for size in [PickerSize::Compact, PickerSize::Standard, PickerSize::Large] {
        let frames = SYSTEMS.map(|(_, platform, _)| picker_frame(platform, size));
        for frame in frames {
            assert_eq!(frame.height, frames[0].height);
            assert!(frame.width >= frame.height);
        }
    }
}

fn name<T: serde::Serialize>(value: T) -> String {
    serde_json::to_value(value).unwrap().as_str().unwrap().to_owned()
}

/// Gaps that are not gaps: the system has nothing to offer there.
fn not_applicable(system: &str, surface: &str, item: &str) -> bool {
    // Desktop Word has no Linux version.
    system == "gnome" && surface == "picker" && item.starts_with("word-")
}

/// The picker commands each app has no code for. The menu bar and tray menu need no
/// check: an app that leaves out one of their places does not build.
fn gaps([mac, windows, gnome]: [&str; 3]) -> BTreeSet<String> {
    let missing = [
        (System::Macos, missing_mac_runners(mac)),
        (System::Windows, missing_windows_runners(windows)),
        (System::Linux, missing_gnome_runners(gnome)),
    ];
    let mut gaps = BTreeSet::new();
    for (system, _, label) in SYSTEMS {
        let (_, unrun) = missing.iter().find(|(of, _)| *of == system).unwrap();
        for command in keys::COMMANDS {
            // A command no system offers rests; it is no gap between them.
            if SYSTEMS.iter().all(|&(of, ..)| !keys::available(command, of)) {
                continue;
            }
            let item = name(command);
            if (!keys::available(command, system) || unrun.contains(&command))
                && !not_applicable(label, "picker", &item)
            {
                gaps.insert(format!("{label} picker {item}"));
            }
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
    let errors = ledger_errors(&gaps(PICKERS), &listed, base.as_ref());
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

fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            // Windows shell projects copy SDK assets into their build outputs.
            if (dir.ends_with("native/windows/IbisPicker") || dir.ends_with("native/windows/IbisPalette"))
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

/// The native apps' own source, without generated files.
fn shell_sources() -> Vec<std::path::PathBuf> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    // Only files shipped in the sidebar, excluding the connectivity spike.
    for file in ["sidebar.html", "sidebar.mjs", "gdocs.mjs", "Code.js"] {
        files.push(root.join("plugins/google-docs").join(file));
    }
    for dir in [
        "native/macos/Sources",
        "native/windows/IbisPicker",
        "native/windows/IbisPalette",
        "native/linux/src",
        "plugins/word",
        "plugins/obsidian",
        "plugins/libreoffice/extension",
    ] {
        walk(&root.join(dir), &mut files);
    }
    // The other files beside the add-on only drive its tests.
    for file in ["writer.mjs", "writer.py"] {
        files.push(root.join("plugins/libreoffice").join(file));
    }
    files.retain(|path| {
        let name = path.file_name().unwrap().to_string_lossy();
        let generated_or_test = name.contains(".test.")
            || name.contains(".browser.")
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
        "native/linux/src/picker/window.rs" => &["Ibis Nightly"],
        "native/linux/src/settings/login.rs" => &["Desktop Entry"],
        "plugins/word/mac.mjs" => &["Microsoft Word"],
        // The app's name before a title the catalogue gives.
        "plugins/libreoffice/extension/python/ibis.py" => &["Ibis: {title}…"],
        // Automation ids of two menus, whose titles the catalogue gives.
        "native/windows/IbisPicker/IbisWindow.Browse.cs" => &["LibraryExport", "LibraryStyle"],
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
            let python_comment = relative.ends_with(".py") && (code.starts_with('#') || code.starts_with("\"\"\""));
            if code.starts_with("//") || code.starts_with('*') || python_comment {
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

/// Messages whose id is put together while Ibis runs, by the start of the id.
/// A plugin gets every message under its prefix; the others end in a code.
const BUILT_IDS: [&str; 16] = [
    "ai-add-",
    "app-project-error-",
    "app-settings-error-",
    "google-docs-",
    "intent-",
    "language-name-",
    "libreoffice-addon-",
    "locator-",
    "maintenance-",
    "mcp-error-",
    "obsidian-",
    "output-name-",
    "preview-",
    "settings-online-service-",
    "settings-word-",
    "word-pane-",
];

/// What the engine, the command line and the shells ship, without inline tests.
fn shipped_sources() -> Vec<(std::path::PathBuf, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = shell_sources();
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        walk(&entry.path().join("src"), &mut files);
    }
    let inline_tests = regex::Regex::new(r"\n#\[cfg\(test\)\]\nmod \w+ \{").unwrap();
    files
        .into_iter()
        .map(|path| {
            let mut source = std::fs::read_to_string(&path).unwrap();
            if let Some(tests) = inline_tests.find(&source) {
                source.truncate(tests.start());
            }
            (path, source)
        })
        .collect()
}

/// Two lists hand words to the shells, so being on one is not a use: only a
/// shell that asks for the word by its name is. Takes their entries out of
/// `source` and adds each as the shells' name for it and its id.
fn handed_words(path: &std::path::Path, source: String, listed: &mut Vec<(String, String)>) -> String {
    let (start, entry) = if path.ends_with("src/picker/words.rs") {
        (0, r#"\(\s*"(?<name>[a-z]\w*)",\s*"(?<id>[a-z][a-z0-9-]*)""#)
    } else if path.ends_with("src/settings/declaration.rs") {
        let start = source
            .find("pub fn compile(")
            .expect("the words of the Settings window");
        (start, r#"(?m)^\s+"(?<id>[a-z][a-z0-9-]*)",$"#)
    } else {
        return source;
    };
    let entry = regex::Regex::new(entry).unwrap();
    let (before, list) = source.split_at(start);
    let rest = entry.replace_all(list, |found: &regex::Captures| {
        let id = &found["id"];
        let name = found
            .name("name")
            .map_or_else(|| camel(id), |name| name.as_str().to_owned());
        listed.push((name, id.to_owned()));
        String::new()
    });
    format!("{before}{rest}")
}

/// `settings-reset-row` as the Swift and C# names spell it: `settingsResetRow`.
fn camel(id: &str) -> String {
    let mut parts = id.split('-');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |name, part| {
        let mut letters = part.chars();
        let initial = letters.next().into_iter().flat_map(char::to_uppercase);
        name + &initial.chain(letters).collect::<String>()
    })
}

/// The ids nothing asks for: no code outside tests names them, no message
/// another part shows refers to them, and no code builds them.
fn unused_messages() -> Vec<String> {
    let id = regex::Regex::new(r"[a-z][a-z0-9]*(?:-[a-z0-9]+)+|[a-z][a-z0-9]+").unwrap();
    let name = regex::Regex::new(r"\w+").unwrap();
    let mut asked = BTreeSet::new();
    let mut names = BTreeSet::new();
    let mut listed = Vec::new();
    for (path, source) in shipped_sources() {
        let source = handed_words(&path, source, &mut listed);
        for line in source.lines().filter(|line| !line.trim_start().starts_with("//")) {
            asked.extend(id.find_iter(line).map(|found| found.as_str().to_owned()));
            names.extend(name.find_iter(line).map(|found| found.as_str().to_owned()));
        }
    }
    asked.extend(
        listed
            .into_iter()
            .filter(|(name, _)| names.contains(name))
            .map(|(_, id)| id),
    );
    // A message lasts from its id to the next line that starts a new entry.
    let mut messages: std::collections::BTreeMap<&str, String> = std::collections::BTreeMap::new();
    let mut current = None;
    for line in ibis_engine::catalogue::SOURCE.lines() {
        if line.starts_with(|first: char| first.is_ascii_alphabetic() || first == '-') {
            current = line.split_once(" =").map(|(id, _)| id);
        } else if line.starts_with('#') {
            current = None;
        }
        if let Some(id) = current {
            messages
                .entry(id)
                .or_default()
                .push_str(line.split_once(" =").map_or(line, |(_, text)| text));
        }
    }
    let built = |id: &str| {
        BUILT_IDS.iter().any(|start| id.starts_with(start))
            || ibis_engine::catalogue::GROUPS
                .iter()
                .any(|group| id.starts_with(&format!("{group}-")))
    };
    let reference = regex::Regex::new(r"\{\s*(-?[a-z][a-zA-Z0-9-]*)").unwrap();
    let mut shown: BTreeSet<&str> = messages
        .keys()
        .copied()
        .filter(|id| built(id) || asked.contains(*id))
        .collect();
    let mut next: Vec<&str> = shown.iter().copied().collect();
    while let Some(id) = next.pop() {
        for found in reference.captures_iter(&messages[id]) {
            if let Some((&id, _)) = messages.get_key_value(&found[1])
                && shown.insert(id)
            {
                next.push(id);
            }
        }
    }
    messages
        .into_keys()
        .filter(|id| !shown.contains(id))
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_message_is_asked_for() {
    let unused = unused_messages();
    assert!(
        unused.is_empty(),
        "Nothing shows these messages. Delete them from every file in locales/:\n{}",
        unused.join("\n")
    );
}

/// Views and window methods that only their own declaration names. Compilers
/// say nothing about them: "Libraries found on this computer" once lost its
/// calls in a merge and was missing for two weeks. Rust's `dead_code` already
/// covers GNOME.
fn undrawn(sources: &[(String, String)]) -> Vec<String> {
    let comment = regex::Regex::new(r"//[^\n]*").unwrap();
    let word = regex::Regex::new(r"\w+").unwrap();
    let swift =
        regex::Regex::new(r"struct (\w+)(?:<[^{]*?>)?: [^{]*\b(?:View|ViewModifier|NS\w+Representable)\b").unwrap();
    let windows =
        regex::Regex::new(r"(?m)^    (?:private|internal) (?:static |async )*[\w<>?,\[\]. ()]+? (\w+)(?:\(| =>)")
            .unwrap();
    let mut unused = Vec::new();
    for (extension, declared) in [("swift", swift), ("cs", windows)] {
        let texts: Vec<_> = sources
            .iter()
            .filter(|(path, _)| path.ends_with(extension) || extension == "cs" && path.ends_with("xaml"))
            .map(|(_, text)| comment.replace_all(text, ""))
            .collect();
        let mut said = BTreeMap::<&str, usize>::new();
        for name in texts.iter().flat_map(|text| word.find_iter(text)) {
            *said.entry(name.as_str()).or_default() += 1;
        }
        let names = texts.iter().flat_map(|text| declared.captures_iter(text));
        let names = names.map(|found| found.get(1).unwrap().as_str());
        unused.extend(names.filter(|name| said[name] == 1).map(str::to_owned));
    }
    unused
}

#[test]
fn every_view_and_window_method_is_used() {
    let sources: Vec<_> = shell_sources()
        .into_iter()
        .map(|path| {
            (
                path.to_string_lossy().into_owned(),
                std::fs::read_to_string(&path).unwrap(),
            )
        })
        .collect();
    let unused = undrawn(&sources);
    assert!(
        unused.is_empty(),
        "Nothing uses these. Call them again, or delete them if the feature left on purpose:\n{}",
        unused.join("\n")
    );
    let lost = [
        (
            "a.swift",
            "struct FoundRows: View {}\nstruct Shown: View { let x = 1 }\nShown()",
        ),
        (
            "b.cs",
            "    private StackPanel FoundPanel()\n    private void Shown() => Run();\n    internal void Run() => Shown();",
        ),
    ];
    let lost = lost.map(|(path, text)| (path.to_owned(), text.to_owned()));
    assert_eq!(undrawn(&lost), ["FoundRows", "FoundPanel"]);
}

/// A missing message shows its raw id. The Mac's picker asks through a
/// generated enum, so its compiler checks this already.
#[test]
fn every_message_asked_for_by_name_exists() {
    let messages: BTreeSet<&str> = ibis_engine::catalogue::SOURCE
        .lines()
        .filter_map(|line| line.split_once(" =").map(|(id, _)| id))
        .collect();
    let ask = regex::Regex::new(
        r#"(?:\b(?:say|word|word_with|counted|count_in|pack_word|cli|Word|Text)|words?\.get|[^.\w]w|\.button|Page::new)\(\s*(?:[\w.&]+,\s*)?"([a-z][a-z0-9]*(?:-[a-z0-9]+)+)""#,
    )
    .unwrap();
    let mut asked = 0;
    let mut missing = BTreeSet::new();
    for (path, source) in shipped_sources() {
        for found in ask.captures_iter(&source) {
            asked += 1;
            // The Mac's reader and Peek ask for its words without their shared start.
            let id = if path.ends_with("Preview/PreviewWindow.swift") || path.ends_with("Picker/PeekPanel.swift") {
                format!("preview-{}", &found[1])
            } else {
                found[1].to_owned()
            };
            if !messages.contains(id.as_str()) {
                missing.insert(format!("{}: {id}", path.display()));
            }
        }
    }
    assert!(
        asked > 1000,
        "The check found only {asked} requests, so it no longer reads them"
    );
    assert!(
        missing.is_empty(),
        "locales/en-US.ftl lacks these, so people would see the raw id:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn the_docs_sidebar_reads_catalogue_labels_and_actions() {
    let html = include_str!("../../../plugins/google-docs/sidebar.html");
    let script = include_str!("../../../plugins/google-docs/sidebar.mjs");
    let lookup = regex::Regex::new(r#"(?:data-word="|words\.)([a-zA-Z0-9]+)"#).unwrap();
    let pane = ibis_engine::picker::google_docs_words(Language::English);
    for source in [html, script] {
        for key in lookup.captures_iter(source) {
            assert!(pane.words.contains_key(&key[1]), "missing Docs word {}", &key[1]);
        }
    }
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

const WINDOWS_PICKER: &str = include_str!("../../../native/windows/IbisPicker/PickerWindow.Commands.cs");
const GNOME_PICKER: &str = concat!(
    include_str!("../../../native/linux/src/picker/commands.rs"),
    include_str!("../../../native/linux/src/picker/turns.rs"),
);
const MAC_PICKER: &str = include_str!("../../../native/macos/Sources/IbisNative/Picker/PickerCommands.swift");
const PICKERS: [&str; 3] = [MAC_PICKER, WINDOWS_PICKER, GNOME_PICKER];

fn shell_method<'a>(source: &'a str, signature: &str) -> &'a str {
    source
        .split_once(signature)
        .unwrap_or_else(|| panic!("Missing native method {signature}"))
        .1
        .split_once("\n    }")
        .unwrap_or_else(|| panic!("Missing end of native method {signature}"))
        .0
}

fn missing_runners(system: System, mut runs: impl FnMut(PickerActionId) -> bool) -> Vec<PickerActionId> {
    keys::COMMANDS
        .into_iter()
        .filter(|&command| keys::available(command, system) && !runs(command))
        .collect()
}

fn missing_windows_runners(source: &str) -> Vec<PickerActionId> {
    let execute = shell_method(source, "private void Execute(");
    let notice = shell_method(source, "private void ActOnNotice(");
    let cases = regex::Regex::new(r"(?m)^[ \t]*case (?:PickerActionId\.([A-Za-z]+)\b)?[^:\n]*:").unwrap();
    let mut runners = BTreeSet::new();
    for method in [execute, notice] {
        let last_statement = method.rfind('}').unwrap();
        let mut end = last_statement;
        let mut has_body = false;
        for case in cases.captures_iter(method).collect::<Vec<_>>().into_iter().rev() {
            let label = case.get(0).unwrap();
            let mut lines = method[label.end()..end]
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("//"));
            if let Some(first) = lines.next() {
                has_body = !matches!(first, "break;" | "return;" | "{}");
            }
            if let Some(command) = case.get(1).filter(|_| has_body) {
                runners.insert(command.as_str());
            }
            end = label.start();
        }
    }
    // A bound command travels through one typed runner. Only native commands need a case.
    missing_runners(System::Windows, |command| {
        if ibis_engine::test_support::engine_runs(command) {
            return execute.contains("SubmitAct(intent,");
        }
        if ibis_engine::test_support::engine_delivers(command) {
            return execute.contains("?.Deliver is { } variant") && execute.contains("Press(variant);");
        }
        let variant = format!("{command:?}");
        runners.contains(variant.as_str())
    })
}

#[test]
fn an_available_command_needs_a_handler_in_the_dispatcher() {
    let missing = WINDOWS_PICKER.replace("case PickerActionId.ResetPosition:", "case PickerActionId.Unknown:");
    assert_eq!(missing_windows_runners(&missing), [PickerActionId::ResetPosition]);
    let unbound = WINDOWS_PICKER.replace("SubmitAct(intent,", "");
    assert!(missing_windows_runners(&unbound).contains(&PickerActionId::KeepOpen));
    let lost = gaps([MAC_PICKER, &missing, GNOME_PICKER]);
    let known = gaps(PICKERS);
    assert_eq!(
        lost.difference(&known).collect::<Vec<_>>(),
        ["windows picker reset-position"]
    );
}

fn gnome_runners(method: &str) -> BTreeSet<String> {
    let arms = regex::Regex::new(r"(?m)^\s*([A-Z][A-Za-z]+(?:\s*\|\s*[A-Z][A-Za-z]+)*)\s*=>\s*").unwrap();
    arms.captures_iter(method)
        .filter(|arm| {
            !method[arm.get(0).unwrap().end()..]
                .strip_prefix('{')
                .is_some_and(|body| body.trim_start().starts_with('}'))
        })
        .flat_map(|arm| arm.get(1).unwrap().as_str().split('|'))
        .map(|variant| variant.trim().to_owned())
        .collect()
}

fn missing_gnome_runners(source: &str) -> Vec<PickerActionId> {
    let commands = shell_method(source, "fn run_command(");
    let effects = shell_method(source, "fn run_effect_command(");
    let mut runners = gnome_runners(commands);
    runners.extend(gnome_runners(effects));
    // The Actions shortcut is installed on the application and opens the palette.
    let app_keys = include_str!("../../../native/linux/src/keys.rs");
    if app_keys.contains(r#"(PickerActionId::Actions, "app.actions")"#)
        && source.contains("window.picker.toggle_commands(false)")
    {
        runners.insert("Actions".into());
    }
    missing_runners(System::Linux, |command| {
        if ibis_engine::test_support::engine_runs(command) {
            return commands.contains("Input::Command(command)") && source.contains("action.intent.as_deref()");
        }
        if ibis_engine::test_support::engine_delivers(command) {
            return commands.contains("action.deliver") && commands.contains("self.submit(None, variant)");
        }
        runners.contains(&format!("{command:?}"))
    })
}

fn missing_mac_runners(source: &str) -> Vec<PickerActionId> {
    let run = shell_method(source, "func run(_ command:");
    let cases = regex::Regex::new(r"(?m)^\s*case (\.[a-z][A-Za-z]+(?:,\s*\.[a-z][A-Za-z]+)*):\s*").unwrap();
    let runners: BTreeSet<_> = cases
        .captures_iter(run)
        .filter(|case| !run[case.get(0).unwrap().end()..].starts_with("return false"))
        .flat_map(|case| case.get(1).unwrap().as_str().split(','))
        .map(|variant| variant.trim().trim_start_matches('.').to_owned())
        .collect();
    missing_runners(System::Macos, |command| {
        if ibis_engine::test_support::engine_runs(command) {
            return run.contains("action(command)?.intent") && run.contains("send(intent)");
        }
        if ibis_engine::test_support::engine_delivers(command) {
            return run.contains("action(command)?.deliver { deliver(variant)");
        }
        if command == PickerActionId::RespondToNotice {
            return run.contains("notice.command == command {\n            actOnNotice(notice)");
        }
        let variant = format!("{command:?}");
        let native = variant[..1].to_ascii_lowercase() + &variant[1..];
        runners.contains(&native)
    })
}

/// Swift and Rust don't build when a settings page sends a control or an action they have no code
/// for. C# does, and shows an empty row instead.
#[test]
fn windows_draws_every_settings_control_and_runs_every_action() {
    let contract = include_str!("../../../native/windows/IbisPicker/EngineContract.g.cs");
    let page = include_str!("../../../native/windows/IbisPicker/SettingsDetails.cs");
    let sent = regex::Regex::new(r"record (SettingsDetail(?:Action|Control)[A-Za-z]+)\b").unwrap();
    let handled = |name: &str| regex::Regex::new(&format!(r"case {name}\b")).unwrap().is_match(page);
    let sent: BTreeSet<_> = sent
        .captures_iter(contract)
        .map(|kind| kind.extract::<1>().1[0])
        .collect();
    assert!(sent.len() > 10, "{sent:?}");
    assert_eq!(
        sent.into_iter().filter(|name| !handled(name)).collect::<Vec<_>>(),
        [""; 0]
    );
}

const WINDOWS_FORMATS: &str = include_str!("../../../native/windows/IbisPicker/PickerWindow.Formats.cs");
const GNOME_FORMATS: &str = include_str!("../../../native/linux/src/format.rs");
const MAC_FORMATS: &str = include_str!("../../../native/macos/Sources/IbisNative/Picker/PickerFormatMenu.swift");

#[test]
fn pending_format_previews_do_not_report_failure() {
    let reset = shell_method(GNOME_FORMATS, "fn reset_preview(");
    assert!(reset.contains("picker-native-format-preview\""));
    let clear = shell_method(WINDOWS_FORMATS, "void ClearFormatPreview(");
    assert!(clear.contains("Visibility.Collapsed"));
    let preview = shell_method(MAC_FORMATS, "private var preview: some View");
    let (pending, _) = preview.split_once(".formatPreviewUnavailable").unwrap();
    assert!(pending.contains("mode.previewPending") && pending.contains("ProgressView()"));
}

#[test]
fn sample_footnote_precedes_the_bibliography() {
    let mac = include_str!("../../../native/macos/Sources/IbisNative/Picker/PickerSamplePage.swift");
    for (page, note, entry) in [
        (
            shell_method(mac, "private var page: some View"),
            "footnote(mark)",
            "Text(heading)",
        ),
        (
            WINDOWS_FORMATS,
            "page.Children.Add(separator)",
            "page.Children.Add(heading)",
        ),
        (GNOME_FORMATS, "sheet.append(&note)", "sheet.append(&entry_heading)"),
    ] {
        assert!(
            page.find(note).unwrap() < page.find(entry).unwrap(),
            "{note} should come before {entry}"
        );
    }
}
