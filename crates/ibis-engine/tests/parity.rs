//! The native shells share layout, vocabulary and settings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ibis_core::contract::Language;
use ibis_core::contract::settings::{SettingsDetailAction, SettingsPart};
use ibis_core::destination::System;
use ibis_engine::settings::declaration::Platform;
use std::collections::{BTreeMap, BTreeSet};

const SYSTEMS: [(System, Platform, &str); 3] = [
    (System::Macos, Platform::MacOS, "mac"),
    (System::Windows, Platform::Windows, "windows"),
    (System::Linux, Platform::Linux, "gnome"),
];

// Read the dispatchers themselves. A missing arm (including Swift's default)
// and an explicitly refused task both need a line in the ledger.
#[test]
fn picker_task_refusals_match_the_gap_ledger() {
    let mac = include_str!("../../../native/macos/Sources/IbisNative/Picker/SceneDriver.swift");
    let windows = include_str!("../../../native/windows/IbisPicker/PickerTasks.cs");
    let handlers = include_str!("../../../native/windows/IbisPicker/PickerWindow.Tasks.cs");
    let gnome = include_str!("../../../native/linux/src/picker/tasks.rs");
    let contract = include_str!("../../ibis-core/src/contract/picking.rs");
    let capitals = regex::Regex::new("([a-z])([A-Z])").unwrap();
    let names = |source: &str, pattern: &str| {
        regex::Regex::new(pattern)
            .unwrap()
            .captures_iter(source)
            .map(|m| capitals.replace_all(&m[1], "$1-$2").to_ascii_lowercase())
            .collect::<BTreeSet<_>>()
    };
    let variants = |id: &str| {
        let body = contract
            .split_once(&format!("pub enum {id} {{"))
            .unwrap()
            .1
            .split_once("\n}")
            .unwrap()
            .0;
        names(body, r"(?m)^    ([A-Z]\w*)[ ,]")
    };
    let tasks = variants("PickerTask");
    let mac_switch = mac
        .split_once("switch news.task {")
        .unwrap()
        .1
        .split_once("\n        }")
        .unwrap()
        .0;
    let mac_switch = regex::Regex::new(r"(?m)^        case [^:\n]+:\s*outcome = \.failed\b")
        .unwrap()
        .replace_all(mac_switch, "");
    let mac_tasks = names(&mac_switch, r"(?m)(?:^        case |, )(?:let )?\.(\w+)(?:\(|,|:)");
    let mut windows_tasks = names(windows, r"(?:case | or )PickerTask(\w+)");
    let refused =
        regex::Regex::new(r"case ((?:PickerTask\w+)(?: or PickerTask\w+)*):\s*return new PickerOutcomeFailed\(\);")
            .unwrap();

    for arm in refused.captures_iter(windows) {
        for task in names(&arm[1], r"PickerTask(\w+)") {
            windows_tasks.remove(&task);
        }
    }
    let gnome_arms = regex::Regex::new(r"(?ms)^            (PickerTask::[^=]+?) =>\s*([^\s,]+)").unwrap();
    let mut gnome_tasks = BTreeSet::new();
    for arm in gnome_arms.captures_iter(gnome) {
        if &arm[2] != "false" {
            gnome_tasks.extend(names(&arm[1], r"PickerTask::(\w+)"));
        }
    }
    let mut gaps = BTreeSet::new();
    for (system, supported, capture, permission) in [
        (
            "mac",
            mac_tasks,
            names(&mac_switch, r"\.capture\(\.(\w+)"),
            names(&mac_switch, r"(?m)(?:\.permission\(|^            case )\.(\w+)"),
        ),
        (
            "windows",
            windows_tasks,
            names(handlers, r"PickerCapture\.(\w+)"),
            names(handlers, r"PickerPermission\.(\w+)"),
        ),
        (
            "gnome",
            gnome_tasks,
            names(gnome, r"PickerCapture::(\w+)"),
            names(gnome, r"PickerPermission::(\w+)"),
        ),
    ] {
        assert!(supported.contains("deliver"), "{system} dispatcher missing");
        for task in tasks.difference(&supported) {
            gaps.insert(format!("{system} picker {task}"));
        }
        for source in variants("PickerCapture").difference(&capture) {
            gaps.insert(format!("{system} picker capture-{source}"));
        }
        for kind in variants("PickerPermission").difference(&permission) {
            gaps.insert(format!("{system} picker permission-{kind}"));
        }
    }
    // Other documented omissions have no standalone task of their own.
    let engine = include_str!("../../../native/linux/src/engine.rs");
    let mut sources = Vec::new();
    for folder in ["picker", "desktop_focus"] {
        let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native/linux/src");
        walk(&shell.join(folder), &mut sources);
    }
    let picker = sources
        .into_iter()
        .filter(|path| !path.ends_with("tests.rs"))
        .map(|path| std::fs::read_to_string(path).unwrap())
        .collect::<String>();
    for (gap, missing) in [
        (
            "gnome picker document-history",
            !engine.lines().map(str::trim).any(|line| {
                line.starts_with("history_document,") || line.starts_with("history_document:") && !line.contains("None")
            }),
        ),
        ("gnome picker sample-hanging-indent", !picker.contains("hanging_indent")),
        ("gnome picker browser-clue", !picker.contains("PickerTouch::Browser")),
        ("gnome picker selected-text", !picker.contains("PickerTouch::Selected")),
        ("gnome picker correct-at-caret", gnome.contains("grant.over.is_some()")),
        (
            "windows picker correct-at-caret",
            handlers.contains("delivery.Over is not null"),
        ),
        (
            "windows picker correct-in-word",
            handlers.contains("delivery.Word?.Change is not null"),
        ),
    ] {
        if missing {
            gaps.insert(gap.to_owned());
        }
    }
    // The Ibis window has no list of tasks: compare what the shells read of its model,
    // and the actions on a prepared file that only a shell can offer.
    let home = include_str!("../../ibis-core/src/contract/home.rs");
    let model = home.split_once("pub struct HomeModel {").unwrap().1;
    let fields = names(model.split_once("\n}").unwrap().0, r"(?m)^    pub (\w+):");
    assert!(fields.contains("cloud_folders"));
    for (system, folder) in [
        ("mac", "native/macos/Sources/IbisNative/Home"),
        ("windows", "native/windows/IbisPicker"),
        ("gnome", "native/linux/src/ibis_window"),
    ] {
        let mut files = Vec::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        walk(&root.join(folder), &mut files);
        if system == "gnome" {
            files.push(root.join("native/linux/src/ibis_window.rs"));
        }
        let source = files
            .into_iter()
            .filter(|path| !path.to_string_lossy().ends_with(".g.cs"))
            .map(|path| std::fs::read_to_string(path).unwrap())
            .collect::<String>();
        let read = source.replace('_', "").to_ascii_lowercase();
        for field in &fields {
            if !read.contains(&format!(".{}", field.replace('_', ""))) {
                gaps.insert(format!("{system} home {}", field.replace('_', "-")));
            }
        }
        // On GNOME the engine's card has this button.
        if system != "gnome" && !source.contains("\"home-open-with\"") {
            gaps.insert(format!("{system} home open-with"));
        }
    }
    let lines = |file: &'static str| {
        file.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
    };
    let mut listed = lines(include_str!("../../../fixtures/parity-gaps.txt"))
        .map(str::to_owned)
        .collect::<BTreeSet<_>>();
    // What a system has no use for is not a gap. Each says why.
    for line in lines(include_str!("../../../fixtures/not-on-this-system.txt")) {
        let (task, reason) = line.split_once(": ").expect("a task and its reason");
        assert!(!reason.is_empty(), "{task} needs its reason");
        assert!(listed.insert(task.to_owned()), "{task} is on both lists");
    }
    assert!(
        gaps == listed,
        "the lists of gaps need {:?}, remove {:?}",
        gaps.difference(&listed).collect::<Vec<_>>(),
        listed.difference(&gaps).collect::<Vec<_>>()
    );
}

#[test]
fn the_picker_opens_as_tall_on_every_system() {
    use ibis_core::contract::settings::PickerSize;
    use ibis_engine::picker::layout::picker_frame;
    for size in [PickerSize::Compact, PickerSize::Standard, PickerSize::Large] {
        let frames = SYSTEMS.map(|(_, platform, _)| picker_frame(platform, size));
        for ((_, platform, _), frame) in SYSTEMS.iter().zip(frames) {
            // Windows has its sheet under the results already.
            if !matches!(platform, Platform::Windows) {
                assert_eq!(frame.height, frames[0].height);
            }
            assert!(frame.width >= frame.height);
        }
    }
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
        // Hyprland's Lua assertion travels back over the socket as a refusal.
        "native/linux/src/hyprland.rs" => &["Ibis paste target changed"],
        // Invented titles in the project notification privacy test.
        "native/linux/src/picker/app.rs" => &["Invented Harbor", "Invented Lantern", "Island Survey"],
        "native/linux/src/picker/window.rs" => &["Ibis Nightly"],
        // Fixed first words of the background process's own crash report.
        "native/linux/src/picker/crash.rs" => &["Ibis daemon panic"],
        "native/linux/src/desktop_focus/clue/editor.py" => &["Invented tide tables"],
        "native/linux/src/picker/panels.rs" => &["An invented shoreline and its tides"],
        "native/linux/src/settings/login.rs" => &["Desktop Entry"],
        "plugins/word/mac.mjs" => &["Microsoft Word"],
        // The fonts of Google's own sidebar.
        "plugins/google-docs/sidebar.html" => &["Google Sans", "Google Sans Text"],
        // What a failed check of the code says.
        "native/linux/src/settings.rs" => &["Linux declares a library"],
        "native/linux/src/settings/welcome.rs" => &["Welcome is open"],
        // The app's name before a title the catalogue gives.
        "plugins/libreoffice/extension/python/ibis.py" => &["Ibis: {title}…"],
        // Automation ids of two menus, whose titles the catalogue gives.
        "native/windows/IbisPicker/IbisWindow.Browse.cs" => &["LibraryExport", "LibraryStyle"],
        // Font-size specimen, with the actual choice label underneath.
        "native/windows/IbisPicker/SettingsRows.cs" => &["Aa"],
        "native/windows/IbisPicker/PickerWindow.Peek.cs" | "native/windows/IbisPicker/DemoWindow.cs" => {
            &["Cascadia Mono, Consolas"]
        }
        _ => match path.strip_prefix("native/macos/Sources/IbisNative/") {
            Some("App/ReviewState.swift") => &[
                r"\(count) results below the stationary search field",
                "Differentiate Without Colour is off",
                "Field Notes",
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
            Some("Home/HomeShareSheet.swift") => &["Ibis Packs"],
            Some("Picker/PickerCitationShelf.swift") => &["Details Back", "Details Copy"],
            Some("Picker/PickerFormatMenu.swift") => &["Format Back", "Format Options", "Remember Format"],
            Some("Picker/PickerPractice.swift") => &["Sample References"],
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
        // Rust also puts a whole #[cfg(test)] module in a sibling file.
        if path.ends_with("tests.rs") {
            continue;
        }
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
const BUILT_IDS: [&str; 17] = [
    "ai-add-",
    "app-project-error-",
    "app-settings-error-",
    "cli-everyday-",
    "cli-outline-",
    "google-docs-refusal-",
    "intent-",
    "language-name-",
    "libreoffice-addon-",
    "locator-",
    "maintenance-",
    "mcp-error-",
    "output-name-",
    "preview-",
    "settings-online-service-",
    "settings-word-",
    "word-pane-refusal-",
];

/// Words a plugin asks for by the rest of their name, and which plugins ask.
const PLUGINS: [(&str, &[&str]); 3] = [
    ("google-docs-", &["google-docs"]),
    ("obsidian-", &["obsidian"]),
    ("word-pane-", &["word", "google-docs"]),
];

/// Every name in a plugin's own code that could ask for a word: `"searching"`,
/// and in the panes, which hold their words in an object, `words.searching`.
/// The panes also show words the engine names: what is wrong with a citation,
/// and why the Google Docs sidebar was refused.
fn words_in(plugin: &str) -> BTreeSet<String> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    let folder = folder.join(plugin).join(if plugin == "obsidian" { "src" } else { "" });
    let name = regex::Regex::new(if plugin == "obsidian" {
        r#""(\w+)""#
    } else {
        r#"(?:"|words\.|served\.)(\w+)"#
    });
    let name = name.unwrap();
    let mut names = BTreeSet::new();
    let mut files: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|file| file.unwrap().path())
        .collect();
    if plugin != "obsidian" {
        let crates = folder.join("../../crates");
        files.push(crates.join("ibis-engine/src/service/document/fields.rs"));
        files.push(crates.join("ibis-cli/src/word/gdocs.rs"));
    }
    for path in files {
        let file = path.file_name().unwrap().to_str().unwrap();
        if !path.is_file() || file.contains(".test.") || file.contains(".generated.") {
            continue;
        }
        if let Ok(source) = std::fs::read_to_string(&path) {
            names.extend(name.captures_iter(&source).map(|found| found[1].to_owned()));
        }
    }
    names
}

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
    let in_plugins: std::collections::BTreeMap<_, _> = ["obsidian", "word", "google-docs"]
        .map(|plugin| (plugin, words_in(plugin)))
        .into();
    let built = |id: &str| {
        BUILT_IDS.iter().any(|start| id.starts_with(start))
            || PLUGINS.iter().any(|(start, plugins)| {
                id.strip_prefix(start)
                    .is_some_and(|word| plugins.iter().any(|plugin| in_plugins[plugin].contains(&camel(word))))
            })
            || ibis_engine::abilities::ALL
                .iter()
                .any(|ability| ability.words().iter().any(|word| word == id))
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
fn the_apps_write_no_english_of_their_own_and_the_list_only_shrinks() {
    let found = shell_literals();
    assert!(
        found.is_empty(),
        "English written in an app. Put it in locales/en-US.ftl and read it through the generated words, \
         or mark a fixed name or review fixture in named_non_copy: {found:#?}"
    );
}

/// Swift and Rust don't build when a settings page sends a control or an action they have no code
/// for. C# does, and shows an empty row instead.
#[test]
fn windows_draws_every_settings_control_and_runs_every_action() {
    let page = include_str!("../../../native/windows/IbisPicker/SettingsWindow.xaml.cs");
    let handled = |name: &str| regex::Regex::new(&format!(r"\b{name}\b")).unwrap().is_match(page);
    let kinds = |name: &str, schema: schemars::Schema| -> Vec<String> {
        let kinds = schema.as_value()["oneOf"].as_array().unwrap().iter();
        kinds
            .map(|kind| {
                let kind = kind["properties"]["kind"]["const"].as_str().unwrap();
                let words = kind.split('-').map(|word| word[..1].to_uppercase() + &word[1..]);
                format!("{name}{}", words.collect::<String>())
            })
            .collect()
    };
    let mut sent = kinds("SettingsPart", schemars::schema_for!(SettingsPart));
    sent.extend(kinds(
        "SettingsDetailAction",
        schemars::schema_for!(SettingsDetailAction),
    ));
    assert!(sent.len() > 10, "{sent:?}");
    assert_eq!(
        // The engine takes these three steps itself and answers with a screen.
        (sent.into_iter())
            .filter(|name| !["Navigate", "Page", "Refresh"]
                .iter()
                .any(|own| *name == format!("SettingsDetailAction{own}")))
            .filter(|name| !handled(name))
            .collect::<Vec<_>>(),
        [""; 0]
    );
}
