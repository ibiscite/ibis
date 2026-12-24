//! Native shells name roles for spacing, padding, margins and corners.
//! Count remaining literals separately from custom controls and platform boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(folder: &str, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root().join(folder)];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy();
            if path.is_dir() {
                if !matches!(name.as_ref(), "bin" | "obj" | "target" | "Tests") {
                    folders.push(path);
                }
            } else if name.ends_with(extension) && !name.contains(".g.") && name != "tokens.css" {
                found.push(path);
            }
        }
    }
    found
}

const NUMBER: &str = r"[+-]?(?:\d+(?:\.\d+)?|\.\d+)";

/// Reports literal components even when another component uses a role.
fn literals() -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    let number = Regex::new(&format!(r"^(?:\()?({NUMBER})(px|em|rem|%)?\)?$")).unwrap();
    let mut scan = |folder, extension, pattern: &str, default_kind: &str| {
        let uses = Regex::new(&pattern.replace("{number}", NUMBER)).unwrap();
        for path in files(folder, extension) {
            let text = fs::read_to_string(&path).unwrap();
            let file = path.strip_prefix(root()).unwrap().to_string_lossy().replace('\\', "/");
            for found in uses.captures_iter(&text) {
                let kind = match found.name("property").map(|name| name.as_str()) {
                    Some("CornerRadius" | "border-radius") => "corner",
                    _ => default_kind,
                };
                let value = found.name("value").or_else(|| found.name("other")).unwrap();
                // Components are separated by spaces or commas. A capsule's
                // radius is the one nonzero literal allowed in CSS.
                for part in value.as_str().split(|c: char| c == ',' || c.is_whitespace()) {
                    let Some(found) = number.captures(part) else { continue };
                    let value = &found[1];
                    if value.parse::<f64>().unwrap() == 0.0
                        || (extension == ".css" && kind == "corner" && part == "999px")
                    {
                        continue;
                    }
                    *counts.entry(format!("{file} {kind} {value}")).or_default() += 1;
                }
            }
        }
    };
    scan(
        "native/linux/src",
        ".rs",
        r"(?:\.(?:set_)?(?:spacing|margin_top|margin_bottom|margin_start|margin_end|column_spacing|row_spacing)\(|\bBox::new\(\s*(?:gtk::)?Orientation::\w+\s*,)\s*(?P<value>{number})\s*\)",
        "gap",
    );
    scan(
        "native/linux/src",
        ".css",
        r"\b(?P<property>margin(?:-[a-z]+)?|padding(?:-[a-z]+)?|(?:column-|row-)?gap|border-radius)\s*:\s*(?P<value>[^;}]+)",
        "gap",
    );
    scan(
        "native/windows/IbisPicker",
        ".xaml",
        r#"\b(?P<property>Spacing|ColumnSpacing|RowSpacing|Margin|Padding|CornerRadius)(?:"\s+Value)?\s*=\s*"(?P<value>[^"]+)""#,
        "gap",
    );
    scan(
        "native/windows/IbisPicker",
        ".cs",
        r"\b(?:Spacing|ColumnSpacing|RowSpacing)\s*=\s*(?P<value>{number})\s*[;,}]",
        "gap",
    );
    scan(
        "native/windows/IbisPicker",
        ".cs",
        r"\b(?:Margin|Padding)\s*=\s*new(?:\s+Thickness)?\s*\((?P<value>[^)]+)\)",
        "gap",
    );
    scan(
        "native/windows/IbisPicker",
        ".cs",
        r"\bnew\s+CornerRadius\s*\((?P<value>[^)]+)\)",
        "corner",
    );
    scan(
        "native/macos/Sources/IbisNative",
        ".swift",
        r"\.(?:padding|contentMargins)\(\s*(?:\.\w+\s*,\s*)?(?P<value>{number})\s*[,)]|\bspacing\s*[:=]\s*(?P<other>{number})\b",
        "gap",
    );
    scan(
        "native/macos/Sources/IbisNative",
        ".swift",
        r"\b(?:NS)?EdgeInsets\s*\((?P<value>[^)]+)\)",
        "gap",
    );
    scan(
        "native/macos/Sources/IbisNative",
        ".swift",
        r"\bcornerRadius\s*[:(]\s*(?P<value>{number})\b",
        "corner",
    );
    counts
}

#[test]
fn shells_use_design_roles() {
    let path = root().join("fixtures/design-exceptions.txt");
    let found = literals();
    let written: String = found.iter().map(|(key, count)| format!("{key} {count}\n")).collect();
    if std::env::var_os("IBIS_WRITE_DESIGN_EXCEPTIONS").is_some() {
        let header = "# Literal shell spacing, padding, margins or radii, with counts by file.\n\
             # Use generated design roles. The list may only shrink.\n";
        fs::write(&path, format!("{header}{written}")).unwrap();
        return;
    }
    let file = fs::read_to_string(&path).unwrap();
    let listed: String = file
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(
        listed, written,
        "design scale: use a named role for each literal and shrink the list when an exception is fixed"
    );
}

#[test]
fn native_text_can_reflow() {
    let traps = [
        ("windows/IbisPicker/PickerWindow.Look.cs", "Layout.RenderTransform"),
        ("windows/IbisPicker/PickerWindow.xaml", "<Viewbox"),
        ("windows/IbisPicker/WelcomeWindow.xaml", "Threshold\">0<"),
        (
            "macos/Sources/IbisNative/Setup/WelcomeWindow.swift",
            "LayoutTokens.welcomeColumn",
        ),
        ("linux/src/settings/welcome.rs", "WELCOME_COLUMN"),
        ("linux/src/style.css", "outline-color: transparent"),
    ];
    let blocked: Vec<_> = traps
        .into_iter()
        .filter(|(path, trap)| {
            fs::read_to_string(root().join("native").join(path))
                .unwrap()
                .contains(trap)
        })
        .collect();
    assert!(blocked.is_empty(), "blocked reflow or focus: {blocked:?}");
}

/// See `BareSwitch.swift`: only that view gives such a switch its press back.
#[test]
fn a_switch_with_a_hidden_label_can_still_be_pressed_by_voiceover() {
    for path in files("native/macos/Sources", "swift") {
        if path.ends_with("BareSwitch.swift") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<_> = source.lines().collect();
        for near in lines.windows(4) {
            let has = |text: &str| near.iter().any(|line| line.contains(text));
            assert!(
                !(has(".toggleStyle(.switch)") && has(".labelsHidden()")),
                "use BareSwitch in {}:\n{}",
                path.display(),
                near.join("\n")
            );
        }
    }
}

#[test]
fn vendored_art_is_unchanged() {
    let read = |path: &str| fs::read_to_string(root().join(path)).expect(path).replace("\r\n", "\n");
    assert_eq!(
        digest(read("plugins/word/vendor/web-components.min.js").as_bytes()),
        "9223fa94975ddd710772e3671b40dd0c131fa8f4973744e7081840e8412344c2"
    );
    assert!(read("plugins/word/vendor/README.md").contains("@fluentui/web-components 3.2.5"));
    assert!(read("plugins/word/vendor/LICENSE-fluent-web-components.txt").contains("Microsoft Corporation"));
    assert!(!read("plugins/word/vendor/NOTICE-fluent-web-components.txt").is_empty());

    let glyphs = Regex::new(r#"(?m)^ *<symbol id="icon-.*</symbol>$"#).unwrap();
    let pane = read("plugins/word/taskpane.html");
    let icons: String = glyphs.find_iter(&pane).map(|m| format!("{}\n", m.as_str())).collect();
    assert_eq!(
        digest(icons.as_bytes()),
        "ecf7ed67696cb5440e8bb8c6b21e7e60bb81f8ecbd7516a4b8df58a2e6ffada5"
    );
    assert!(read("plugins/word/vendor/README.md").contains("@fluentui/svg-icons 1.1.347"));
    assert!(read("plugins/word/vendor/LICENSE-fluent-system-icons.txt").contains("Microsoft Corporation"));

    for (path, asset, expected) in [
        (
            "native/linux/ibis-mark-symbolic.svg",
            "brand/exports/ibis-mark-flat.svg",
            "6e161c6b48106ef19e76c9886c474ddd15806e5d8d10ae28b00ae3e2ea699347",
        ),
        (
            "native/linux/ibis-quote-symbolic.svg",
            "brand/exports/ibis-quote-beak.svg",
            "ec3909ae192858a66bf34fa3bf59f30f9af505adcf5ceb311538cb2c4c095828",
        ),
    ] {
        let source = read(path);
        assert_eq!(
            digest(source.as_bytes()),
            expected,
            "Review branding derived from {asset}"
        );
        assert!(
            source.contains(asset) && root().join(asset).is_file() && read("brand/README.md").contains(&asset[6..])
        );
    }
}

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn licensed_icons_match_their_named_sources_and_notice() {
    let dir = root().join("brand/icons");
    let manifest: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("SOURCES.json")).unwrap()).unwrap();
    let notice = fs::read_to_string(dir.join("LICENSE-phosphor")).unwrap();
    assert!(notice.contains("MIT License") && notice.contains("Copyright (c) 2023 Phosphor Icons"));
    let glyphs = manifest["glyphs"].as_object().unwrap();
    let icons = files("brand/icons", ".svg");
    assert_eq!(icons.len(), glyphs.len());
    for icon in icons {
        assert_eq!(icon.parent(), Some(dir.as_path()));
        let name = icon.file_stem().unwrap().to_str().unwrap();
        let source = glyphs[name].as_str().unwrap();
        let digest = digest(&fs::read(&icon).unwrap());
        assert_eq!(manifest["sha256"][source], digest, "Unlicensed or modified {name}");
    }
}
