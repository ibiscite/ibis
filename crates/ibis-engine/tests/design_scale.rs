//! Native shells name roles for spacing, padding, margins and corners.
//! Count remaining literals separately from custom controls and platform boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use regex::Regex;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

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

// Compare declarations, not a count per file: moving or renaming a boundary
// requires a fresh review even if the number of custom controls stays flat.
fn git(args: &[&str]) -> String {
    let output = Command::new("git").args(args).current_dir(root()).output().unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

static DECLARATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?m)^[ \t]*(?:\[\w[^\n]*\][ \t]*\r?\n[ \t]*)*",
        r"(?:(?:(?:pub(?:\(\w+\))?|public|private|internal|protected|sealed|partial|static|final|override|async|export|unsafe|mutating)\s+)*",
        r"(?:struct|enum|class|func|fn|function|const|let|var)\s+(\w+)",
        r"|(?:public|private|internal|protected)\s+(?:[\w<>?]+\s+)+(\w+)\s*\(",
        r#"|<\w+[^>\n]*\b(?:x:Key|x:Name|id)="([^"]+)")"#,
    )).unwrap()
});

static CUSTOM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?ix)\b(?:Canvas\s*(?:\([^)]*\)\s*)?\{|(?:InsettableShape|Shape|ButtonStyle|ToggleStyle)\s*\{|override\s+func\s+draw\s*\(|CGContext\s*\()"#,
        r#"|<(?:\w+:)?(?:ControlTemplate|Path|Canvas)\b|\bclass\s+\w+\s*:\s*(?:[\w.]+\.)?(?:Panel|Control)\b"#,
        r#"|\[\s*(?:\w+\.)*(?:DllImport|LibraryImport)\s*\(|\bXamlReader\.Load\s*\("#,
        r#"|\b(?:set_draw_func|connect_draw|DrawingArea::(?:new|builder))\s*\(|outline(?:-color)?\s*:\s*(?:none|transparent|0\b)"#,
        r#"|<(?:div|span)\b[^>]*\b(?:onclick\s*=|role\s*=\s*["'](?:button|checkbox|switch)["'])"#,
        r#"|\borg\.freedesktop\.(?:impl\.)?portal\.|\b(?:fn|func|function)\s+(?:encode|decode|parse)_?(?:base64|hex|json|xml|csv|url|uri|utf8|percent|html|ini|toml|yaml)\b"#,
        r#"|\b(?:document\.)?createElement\(\s*["'](?:div|span)["']\s*\)\s*\.onclick\s*="#,
    )).unwrap()
});

fn platform(path: &str) -> Option<&'static str> {
    match path.split('/').take(2).collect::<Vec<_>>().as_slice() {
        ["native", "macos"] => Some("Mac"),
        ["native", "linux"] => Some("GNOME"),
        ["native", "windows"] => Some("Windows"),
        ["plugins", _] => Some("Host"),
        ["crates", _] => Some("Shared"),
        _ => None,
    }
}

fn source_path(path: &str) -> bool {
    !path.contains(['*', '?', '[', ']', '\\']) && path.split('/').all(|p| !matches!(p, "" | "." | ".."))
}

fn declarations(source: &str) -> impl Iterator<Item = (usize, &str)> {
    DECLARATION.captures_iter(source).map(|c| {
        let name = (1..=3).find_map(|i| c.get(i)).unwrap();
        (c.get(0).unwrap().start(), name.as_str())
    })
}

fn exceptions(table: &str, read: impl Fn(&str) -> String) -> BTreeMap<&str, (&str, &str)> {
    let mut ids = BTreeMap::new();
    let mut owners = BTreeSet::new();
    let id_pattern = Regex::new(r"^[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+$").unwrap();
    for line in table.lines().filter(|s| s.starts_with('|')).skip(2) {
        let fields: Vec<_> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [id, system, path, symbol, alternative, _, _, _, test, _]: [&str; 10] =
            fields.as_slice().try_into().expect("Expected ten exception fields");
        assert!(fields.iter().all(|s| !s.is_empty()), "Incomplete exception {id}");
        assert!(
            id_pattern.is_match(id) && source_path(path) && platform(path) == Some(system),
            "{line}"
        );
        assert!(
            alternative.contains("](https://") && alternative.ends_with(')'),
            "Missing documentation for {id}"
        );
        assert!(
            ids.insert(id, (path, symbol)).is_none() && owners.insert((path, symbol)),
            "Duplicate {line}"
        );
        let (file, name) = test.split_once('#').unwrap();
        assert!(
            source_path(file)
                && file.ends_with(".rs")
                && !name.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        );
        let reference = format!("#[test]\nfn {name}(");
        assert_eq!(
            read(file).matches(&reference).count(),
            1,
            "Missing or ambiguous test {test}"
        );
    }
    ids
}

fn review(path: &str, source: &str, changed: &BTreeSet<usize>, ids: &mut BTreeMap<&str, (&str, &str)>) -> Vec<String> {
    let mut problems = vec![];
    let mut starts = declarations(source).collect::<Vec<_>>();
    starts.insert(0, (0, "<file>"));
    starts.push((source.len(), ""));
    let mut markers = source
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            let line = line.trim();
            let id = line
                .strip_prefix("// ibis-exception ")
                .or_else(|| line.strip_prefix("<!-- ibis-exception ")?.strip_suffix(" -->"))
                .or_else(|| line.strip_prefix("/* ibis-exception ")?.strip_suffix(" */"))?;
            Some((index + 2, id))
        })
        .collect::<BTreeMap<_, _>>();
    let mut first = 1;
    for pair in starts.windows(2) {
        let (offset, name) = pair[0];
        let body = &source[offset..pair[1].0];
        let end = first + body.matches('\n').count();
        let last = if body.ends_with('\n') { end - 1 } else { end };
        let custom = CUSTOM.find(body);
        if let Some(id) = markers.remove(&first) {
            if ids.remove(id) != Some((path, name)) || custom.is_none() {
                problems.push(format!("{path}:{first} stale or mismatched {id} on {name}"));
            }
        } else if let Some(hit) = custom {
            let detail = format!("{path}:{first} {name} ({})", hit.as_str());
            if changed.range(first..=last).next().is_some() || changed.contains(&0) {
                problems.push(detail);
            } else if std::env::var_os("IBIS_DESIGN_INVENTORY").is_some() {
                eprintln!("Review existing boundary: {detail}");
            }
        }
        first = end;
    }
    for (line, id) in markers {
        problems.push(format!("{path}:{line} no declaration for {id}"));
    }
    problems
}

fn changes(base: &str) -> BTreeMap<String, BTreeSet<usize>> {
    let mut files = BTreeMap::<String, BTreeSet<usize>>::new();
    let mut current = String::new();
    let hunks = Regex::new(r"^@@ -[0-9,]+ \+(\d+)(?:,(\d+))? @@").unwrap();
    for line in git(&[
        "-c",
        "core.quotePath=false",
        "diff",
        "--no-ext-diff",
        "--no-renames",
        "-U0",
        base,
        "--",
        "native",
        "plugins",
        "crates",
    ])
    .lines()
    {
        if let Some(file) = line.strip_prefix("+++ b/") {
            current = file.to_owned();
        } else if let Some(c) = hunks.captures(line) {
            let first: usize = c[1].parse().unwrap();
            let count = c.get(2).map_or(1, |m| m.as_str().parse::<usize>().unwrap());
            files
                .entry(current.clone())
                .or_default()
                .extend(first..first + count.max(1));
        }
    }
    for file in git(&[
        "ls-files",
        "-zo",
        "--exclude-standard",
        "--",
        "native",
        "plugins",
        "crates",
    ])
    .split_terminator('\0')
    {
        files.entry(file.to_owned()).or_default().insert(0);
    }
    files
}

#[test]
fn native_or_standard_first() {
    let base = std::env::var("IBIS_DESIGN_BASE").unwrap_or_else(|_| {
        if std::env::var_os("IBIS_PARITY_BASE_LEDGER").is_some() {
            "HEAD^1"
        } else {
            "HEAD"
        }
        .into()
    });
    let changed = changes(&base);
    let read = |path: &str| fs::read_to_string(root().join(path)).expect(path).replace("\r\n", "\n");
    let docs = read("docs/patterns.md");
    let table = docs
        .split_once("### Custom exceptions\n")
        .unwrap()
        .1
        .split_once("\n## ")
        .unwrap()
        .0;
    let mut ids = exceptions(table, read);
    let mut problems = vec![];
    let empty = BTreeSet::new();
    let glyphs = Regex::new(r#"(?m)^ *<symbol id="icon-.*</symbol>$"#).unwrap();
    for path in git(&[
        "ls-files",
        "-zco",
        "--exclude-standard",
        "--",
        "native",
        "plugins",
        "crates",
    ])
    .split_terminator('\0')
    {
        if !matches!(
            path.rsplit('.').next(),
            Some("swift" | "cs" | "xaml" | "css" | "js" | "mjs" | "ts" | "html" | "rs" | "svg")
        ) || path.contains("/tests/")
            || path.contains("/Tests/")
            || !root().join(path).is_file()
        {
            continue;
        }
        let mut source = read(path);
        // Only the published bundle and these exact inline glyphs are vendor art.
        // Keep the surrounding task pane and its line numbers in the review.
        if path == "plugins/word/vendor/web-components.min.js" {
            assert_eq!(
                digest(source.as_bytes()),
                "9223fa94975ddd710772e3671b40dd0c131fa8f4973744e7081840e8412344c2"
            );
            assert!(read("plugins/word/vendor/README.md").contains("@fluentui/web-components 3.2.5"));
            assert!(read("plugins/word/vendor/LICENSE-fluent-web-components.txt").contains("Microsoft Corporation"));
            assert!(!read("plugins/word/vendor/NOTICE-fluent-web-components.txt").is_empty());
            continue;
        }
        if path == "plugins/word/taskpane.html" {
            let icons: String = glyphs.find_iter(&source).map(|m| format!("{}\n", m.as_str())).collect();
            assert_eq!(
                digest(icons.as_bytes()),
                "515d601a11b6fe56b134af7a56ed43d3a2e02736f28a4b501b05b27dc1331eb5"
            );
            assert!(read("plugins/word/vendor/README.md").contains("@fluentui/svg-icons 1.1.347"));
            assert!(read("plugins/word/vendor/LICENSE-fluent-system-icons.txt").contains("Microsoft Corporation"));
            source = glyphs.replace_all(&source, "").into_owned();
        }
        let brand = match path {
            "native/linux/ibis-mark-symbolic.svg" => Some((
                "brand/exports/ibis-mark-flat.svg",
                "6e161c6b48106ef19e76c9886c474ddd15806e5d8d10ae28b00ae3e2ea699347",
            )),
            "native/linux/ibis-quote-symbolic.svg" => Some((
                "brand/exports/ibis-quote-beak.svg",
                "ec3909ae192858a66bf34fa3bf59f30f9af505adcf5ceb311538cb2c4c095828",
            )),
            _ => None,
        };
        if let Some((asset, expected)) = brand {
            assert_eq!(
                digest(source.as_bytes()),
                expected,
                "Review branding derived from {asset}"
            );
            assert!(
                source.contains(asset) && root().join(asset).is_file() && read("brand/README.md").contains(&asset[6..])
            );
            continue;
        }
        if changed.contains_key(path)
            || source.contains("ibis-exception ")
            || std::env::var_os("IBIS_DESIGN_INVENTORY").is_some()
        {
            problems.extend(review(path, &source, changed.get(path).unwrap_or(&empty), &mut ids));
        }
    }
    assert!(
        ids.is_empty() && problems.is_empty(),
        "Unmatched exceptions {ids:?}; review custom boundaries in docs/patterns.md:\n{}",
        problems.join("\n")
    );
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

#[test]
fn native_controls_pass_but_fake_controls_need_an_exact_live_exception() {
    let path = "plugins/example/pane.js";
    let changed = BTreeSet::from([1, 2, 3]);
    let mut ids = BTreeMap::new();
    assert!(
        review(
            path,
            "function show() { return '<button>Go</button>'; }",
            &changed,
            &mut ids
        )
        .is_empty()
    );
    assert!(
        !review(
            path,
            "function show() {\n  return '<span role=\"switch\">';",
            &BTreeSet::from([2]),
            &mut ids
        )
        .is_empty()
    );
    let fake = "function show() { return '<div role=\"button\">Go</div>'; }";
    assert!(!review(path, fake, &changed, &mut ids).is_empty());
    let marked = format!("// ibis-exception HOST-ROW\n{fake}");
    for (file, name, body, pass) in [
        (path, "show", marked.as_str(), true),
        (path, "shown", &marked, false),
        ("plugins/example/renamed.js", "show", &marked, false),
        (path, "show", "// ibis-exception HOST-ROW\nfunction show() {}", false),
    ] {
        ids.insert("HOST-ROW", (file, name));
        assert_eq!(review(path, body, &changed, &mut ids).is_empty(), pass);
    }
}

#[test]
fn platform_import_belongs_to_its_own_declaration() {
    let source = "private void Resize() {}\n[DllImport(\"x\")]\nprivate static extern uint Dpi();\n";
    for line in 1..=3 {
        let hits = review(
            "native/windows/Test.cs",
            source,
            &BTreeSet::from([line]),
            &mut BTreeMap::new(),
        );
        assert_eq!(hits.is_empty(), line == 1, "{hits:?}");
    }
}
