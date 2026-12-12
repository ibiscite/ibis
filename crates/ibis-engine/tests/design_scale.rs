//! Every gap, padding and corner a Windows or GNOME shell types sits on its
//! own system's scale (`ibis_engine::picker::design`, docs/patterns.md "The
//! scale"), so the two shells cannot drift into one-off numbers. A number off
//! the scale is written down in `fixtures/design-exceptions.txt` with how many
//! times a file uses it; this test keeps that list exact, so it may only shrink.
//! Run with `IBIS_WRITE_DESIGN_EXCEPTIONS=1` to rewrite it after fixing some.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ibis_engine::picker::design::Scale;
use ibis_engine::settings::declaration::Platform;
use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// What a number sets: a gap (spacing, margin, padding) or a corner.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gap,
    Corner,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn files(folder: &str, extension: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![root().join(folder)];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                if !matches!(name.as_str(), "bin" | "obj" | "target" | "Tests") {
                    folders.push(path);
                }
            } else if name.ends_with(extension) && !name.contains(".g.") && name != "tokens.css" {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Every typed gap and corner in one system's shell, with its file.
fn typed(platform: Platform) -> Vec<(String, Kind, u32)> {
    let mut numbers = Vec::new();
    let mut note = |path: &Path, kind: Kind, text: &str| {
        let relative = path
            .strip_prefix(root())
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let relative = relative.trim_start_matches("../").to_owned();
        for part in text.split([',', ' ']).map(str::trim).filter(|part| !part.is_empty()) {
            let part = part.trim_end_matches("px").trim_start_matches('-');
            if let Ok(value) = part.parse::<f64>() {
                // Fractions are optical nudges, never gaps.
                let value = if value.fract() == 0.0 { value as u32 } else { u32::MAX };
                numbers.push((relative.clone(), kind, value));
            }
        }
    };
    match platform {
        Platform::Linux => {
            let calls = Regex::new(
                r"\.(?:set_)?(spacing|margin_top|margin_bottom|margin_start|margin_end|column_spacing|row_spacing)\((\d+)\)",
            )
            .unwrap();
            for path in files("native/linux/src", ".rs") {
                let text = fs::read_to_string(&path).unwrap();
                for found in calls.captures_iter(&text) {
                    note(&path, Kind::Gap, &found[2]);
                }
            }
            let rules = Regex::new(r"(?m)\b(margin|padding|border-radius|margin-[a-z]+|padding-[a-z]+)\s*:\s*([^;}]+)")
                .unwrap();
            for path in files("native/linux/src", ".css") {
                let text = fs::read_to_string(&path).unwrap();
                for found in rules.captures_iter(&text) {
                    let value = &found[2];
                    // A capsule is written 999px; a role is var(--ibis-…).
                    if value.contains("var(") || value.contains("999px") {
                        continue;
                    }
                    let kind = if &found[1] == "border-radius" {
                        Kind::Corner
                    } else {
                        Kind::Gap
                    };
                    note(&path, kind, value);
                }
            }
        }
        Platform::Windows => {
            let attributes =
                Regex::new(r#"\b(Spacing|ColumnSpacing|RowSpacing|Margin|Padding|CornerRadius)="([-0-9., ]+)""#)
                    .unwrap();
            let code = Regex::new(
                r"\b(Spacing|ColumnSpacing|RowSpacing)\s*=\s*([0-9.]+)\b|new Thickness\(([-0-9., ]+)\)|new CornerRadius\(([0-9., ]+)\)",
            )
            .unwrap();
            for path in files("native/windows/IbisPicker", ".xaml") {
                let text = fs::read_to_string(&path).unwrap();
                for found in attributes.captures_iter(&text) {
                    let kind = if &found[1] == "CornerRadius" {
                        Kind::Corner
                    } else {
                        Kind::Gap
                    };
                    note(&path, kind, &found[2]);
                }
            }
            for path in files("native/windows/IbisPicker", ".cs") {
                let text = fs::read_to_string(&path).unwrap();
                for found in code.captures_iter(&text) {
                    if let Some(value) = found.get(2).or(found.get(3)) {
                        note(&path, Kind::Gap, value.as_str());
                    } else if let Some(value) = found.get(4) {
                        note(&path, Kind::Corner, value.as_str());
                    }
                }
            }
        }
        Platform::MacOS => {}
    }
    numbers
}

/// Numbers off their system's scale, counted per file: "file kind value" to count.
fn off_scale() -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for platform in [Platform::Windows, Platform::Linux] {
        let scale = Scale::of(platform);
        let (gaps, corners) = (scale.gaps(), scale.corners());
        for (file, kind, value) in typed(platform) {
            let on = match kind {
                Kind::Gap => gaps.contains(&value),
                Kind::Corner => corners.contains(&value),
            };
            if !on {
                let kind = if kind == Kind::Gap { "gap" } else { "corner" };
                let value = if value == u32::MAX {
                    "fraction".to_owned()
                } else {
                    value.to_string()
                };
                *counts.entry(format!("{file} {kind} {value}")).or_default() += 1;
            }
        }
    }
    counts
}

#[test]
fn windows_and_gnome_type_only_their_own_scale() {
    let path = root().join("fixtures/design-exceptions.txt");
    let found = off_scale();
    let written: String = found.iter().map(|(key, count)| format!("{key} {count}\n")).collect();
    if std::env::var_os("IBIS_WRITE_DESIGN_EXCEPTIONS").is_some() {
        let header = "# Gaps and corners a Windows or GNOME shell types off its system's scale:\n\
             # file, kind, value, how many times. Move each onto the scale (a role from\n\
             # DesignTokens.g.xaml or tokens.css, or the nearest step), then delete its line.\n\
             # crates/ibis-engine/tests/design_scale.rs keeps this list exact; it may only shrink.\n";
        fs::write(&path, format!("{header}{written}")).unwrap();
        return;
    }
    let listed: BTreeMap<String, usize> = fs::read_to_string(&path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| {
            let (key, count) = line.rsplit_once(' ').unwrap();
            (key.to_owned(), count.parse().unwrap())
        })
        .collect();
    let mut problems = Vec::new();
    for (key, count) in &found {
        match listed.get(key) {
            Some(allowed) if count <= allowed => {}
            Some(allowed) => problems.push(format!("{key}: {count} uses, the list allows {allowed}")),
            None => problems.push(format!("{key}: off the scale; use a role or the nearest step")),
        }
    }
    for (key, allowed) in &listed {
        if found.get(key).copied().unwrap_or(0) < *allowed {
            problems.push(format!(
                "{key}: fewer uses now; shrink the list (IBIS_WRITE_DESIGN_EXCEPTIONS=1)"
            ));
        }
    }
    assert!(problems.is_empty(), "design scale:\n{}", problems.join("\n"));
}
