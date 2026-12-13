//! Native shells name roles for spacing, padding, margins and corners.
//! The exception list records any remaining literals by file and use count.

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
