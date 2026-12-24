//! Files reached through a link. A path a person types is followed once to
//! the real file, which is what a change is written to; a path an AI app
//! names is followed only where the person chose the link.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Stdio;

const BIB: &str = "@book{zeta2026,\n  title = {Invented Tides},\n  year = {2026}\n}\n";

/// `real` holds the files, `via` is a link to that folder, and `real/l-…` a
/// link to each file.
struct Files {
    home: TestHome,
    root: PathBuf,
}

impl Files {
    fn new() -> Self {
        let home = TestHome::new().unwrap();
        let root = home.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("real")).unwrap();
        symlink("real", root.join("via")).unwrap();
        let files = Self { home, root };
        files.add("draft.md", "A claim [@zeta2026].\n");
        files.add("refs.bib", BIB);
        files.add(
            "other.bib",
            "@book{alpha2024,\n  title = {An Invented Field Guide},\n  year = {2024}\n}\n",
        );
        files
    }

    fn add(&self, name: &str, text: &str) {
        std::fs::write(self.root.join("real").join(name), text).unwrap();
        symlink(name, self.root.join("real").join(format!("l-{name}"))).unwrap();
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.root.join("real").join(name)).unwrap()
    }

    fn ibis(&self, args: &[&str]) -> Value {
        let output = self
            .home
            .command(env!("CARGO_BIN_EXE_ibis"))
            .current_dir(&self.root)
            .args(args)
            .arg("--json")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let shown = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{args:?}: {shown}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

#[test]
fn a_typed_path_reads_and_changes_the_real_file_and_leaves_the_link() {
    let files = Files::new();
    for (n, at) in ["via/", "real/l-", "via/l-"].into_iter().enumerate() {
        let path = |name: &str| format!("{at}{name}");
        let (draft, refs, other) = (path("draft.md"), path("refs.bib"), path("other.bib"));
        let checked = files.ibis(&["check", &draft, "--file", &refs]);
        assert_eq!(checked["data"]["citations"], 1, "{checked}");
        // A set is made, found again through its link, and checked against.
        let (set, name) = (path(&format!("set{n}.json")), format!("set{n}.json"));
        files.add(&name, "[]");
        files.ibis(&["reference-set", &set, "--mint", "zeta2026", "--file", &refs]);
        assert!(files.read(&name).contains("zeta2026"));
        files.ibis(&["check", &draft, "--set", &set, "--file", &refs]);

        let merged = files.ibis(&["bib", "merge", &refs, &other, "--yes"]);
        assert!(files.read("refs.bib").contains("alpha2024"), "{merged}");
        let undo = merged["data"]["undo"].as_str().unwrap_or_else(|| panic!("{merged}"));
        files.ibis(&["bib", "undo", &refs, undo]);
        assert_eq!(files.read("refs.bib"), BIB);
        files.ibis(&["project", &refs, "--append", "alpha2024", "--file", &other]);
        assert!(files.read("refs.bib").contains("alpha2024"));
        std::fs::write(files.root.join("real/refs.bib"), BIB).unwrap();
    }
    for entry in std::fs::read_dir(files.root.join("real")).unwrap() {
        let entry = entry.unwrap();
        let link = entry.file_name().to_str().unwrap().starts_with("l-");
        assert_eq!(entry.file_type().unwrap().is_symlink(), link, "{entry:?}");
    }
}

/// The tools an AI app names a file to, under `path` or in a `target`.
const LOCAL: [&str; 2] = ["check", "bib_check"];
const ONLINE: [&str; 5] = [
    "retraction_check",
    "dead_link_check",
    "open_access",
    "check_identifiers",
    "suggest_names",
];

/// `tool` asked about the file at `path`.
fn about(tool: &str, path: &Path) -> Value {
    if LOCAL.contains(&tool) {
        json!({"path": path})
    } else if path.extension().is_some_and(|kind| kind == "bib") {
        json!({"target": {"scope": "bib", "path": path}})
    } else {
        json!({"target": {"scope": "manuscript", "document": path}})
    }
}

/// What an AI app is told of each `(tool, path)`, with `library` open:
/// whether Ibis read the file.
fn asked(files: &Files, library: &str, calls: &[(&str, &str)]) -> Vec<bool> {
    // The invented files name no DOI, address or author, so nothing is sent.
    let settings = files.home.config_dir().join(ibis_engine::settings::PROFILE);
    std::fs::create_dir_all(&settings).unwrap();
    let online = json!({
        "online_actions": true,
        "online_services": ["crossref", "websites", "unpaywall", "orcid"],
        "unpaywall_email": "reader@example.org"
    });
    std::fs::write(settings.join("settings.json"), online.to_string()).unwrap();
    let mut child = files
        .home
        .command(env!("CARGO_BIN_EXE_ibis"))
        .args(["mcp", "--file"])
        .arg(files.root.join(library))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "Invented Client", "version": "1"}
        }})
    )
    .unwrap();
    for (id, (tool, path)) in calls.iter().enumerate() {
        writeln!(
            input,
            "{}",
            json!({"jsonrpc": "2.0", "id": id + 1, "method": "tools/call", "params": {
                "name": tool, "arguments": about(tool, &files.root.join(path))
            }})
        )
        .unwrap();
    }
    drop(input);
    let answers = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    (1..=calls.len())
        .zip(calls)
        .map(|(id, (tool, _))| {
            let answer: Value = answers
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .find(|answer| answer["id"] == id)
                .unwrap_or_else(|| panic!("{answers}"));
            let answer = &answer["result"];
            if LOCAL.contains(tool) {
                answer["structuredContent"]["findings"].is_array()
            } else {
                answer["isError"] == false
            }
        })
        .collect()
}

#[test]
fn an_ai_app_reaches_a_link_only_into_the_folder_of_a_file_the_person_chose() {
    let files = Files::new();
    let apart = files.root.join("apart");
    std::fs::create_dir(&apart).unwrap();
    std::fs::write(apart.join("notes.md"), "Apart.\n").unwrap();
    std::fs::write(apart.join("notes.bib"), BIB).unwrap();
    symlink("apart", files.root.join("aside")).unwrap();
    symlink("../apart/notes.md", files.root.join("real/out.md")).unwrap();
    symlink("../apart/notes.bib", files.root.join("real/out.bib")).unwrap();
    let calls = [
        ("check", "real/draft.md"),
        ("bib_check", "apart/notes.bib"),
        ("check", "via/draft.md"),
        ("bib_check", "via/other.bib"),
        ("bib_check", "via/l-refs.bib"),
        // Out of the chosen folder, by a link in it, beside it or by `..`.
        ("check", "real/out.md"),
        ("bib_check", "via/out.bib"),
        ("check", "aside/notes.md"),
        ("bib_check", "aside/notes.bib"),
        ("bib_check", "via/../aside/notes.bib"),
        ("check", "via/absent.md"),
    ];
    let chosen = [true, true, true, true, true, false, false, false, false, false, false];
    assert_eq!(asked(&files, "real/refs.bib", &calls), chosen);
    assert_eq!(asked(&files, "via/l-refs.bib", &calls), chosen);
    // With another library open, the same links lead nowhere.
    let mut apart = chosen;
    apart[2..5].fill(false);
    apart[5..10].fill(true);
    assert_eq!(asked(&files, "apart/notes.bib", &calls), apart);
}

#[test]
fn the_online_tools_follow_an_ai_apps_path_no_further() {
    let files = Files::new();
    let apart = files.root.join("apart");
    std::fs::create_dir(&apart).unwrap();
    std::fs::write(apart.join("notes.md"), "A claim [@zeta2026].\n").unwrap();
    std::fs::write(apart.join("notes.bib"), BIB).unwrap();
    symlink("apart", files.root.join("aside")).unwrap();
    let paths = [
        ("real/draft.md", true),
        ("via/draft.md", true),
        ("via/l-refs.bib", true),
        ("apart/notes.bib", true),
        ("aside/notes.md", false),
        ("aside/notes.bib", false),
        ("via/../aside/notes.bib", false),
    ];
    // Corrections are for a `.bib` alone, so those two read no manuscript.
    let corrects = |tool| ["check_identifiers", "suggest_names"].contains(&tool);
    let (calls, read): (Vec<_>, Vec<_>) = ONLINE
        .iter()
        .flat_map(|tool| {
            let taken = |path: &str| path.ends_with(".bib") || !corrects(*tool);
            paths
                .iter()
                .map(move |(path, read)| ((*tool, *path), *read && taken(path)))
        })
        .unzip();
    assert_eq!(asked(&files, "real/refs.bib", &calls), read);
}

/// The free text an input takes, by property name.
fn texts(root: &Value, node: &Value, name: &str, into: &mut BTreeSet<String>) {
    if let Some(at) = node["$ref"].as_str() {
        return texts(root, root.pointer(&at[1..]).unwrap(), name, into);
    }
    let kind = node["type"].as_str();
    let open = kind == Some("object") && node.get("properties").is_none();
    if open || kind == Some("string") && node.get("enum").is_none() && node.get("const").is_none() {
        into.insert(name.to_owned());
    }
    for (name, node) in node["properties"].as_object().into_iter().flatten() {
        texts(root, node, name, into);
    }
    let either = ["anyOf", "oneOf", "allOf"]
        .iter()
        .filter_map(|key| node[key].as_array());
    for node in either.flatten().chain(node.get("items")) {
        texts(root, node, name, into);
    }
}

#[test]
fn every_file_an_ai_app_can_name_is_one_the_link_tests_try() {
    // What is never a path. A new name fails here until it is known to be one
    // of these, or its tool reads the file with the engine's one guard and is
    // tried above.
    let words = [
        "attachment",
        "collection",
        "fields",
        "for_app",
        "identifier",
        "library",
        "locale",
        "locator",
        "page",
        "prefix",
        "project",
        "query",
        "quote",
        "records",
        "ref",
        "refs",
        "set",
        "style",
        "suffix",
        "tag",
        "text",
        "url",
        "value",
    ];
    let tools: Vec<Value> = serde_json::from_str(include_str!("../../../fixtures/mcp-tools.json")).unwrap();
    let mut named = BTreeSet::new();
    for tool in &tools {
        let schema = &tool["inputSchema"];
        let mut found = BTreeSet::new();
        texts(schema, schema, "", &mut found);
        found.retain(|name| !name.is_empty() && !words.contains(&name.as_str()));
        let tool = tool["name"].as_str().unwrap();
        named.extend(found.into_iter().map(|name| (tool.to_owned(), name)));
    }
    let tried = LOCAL
        .iter()
        .map(|tool| (*tool, "path"))
        .chain(ONLINE.iter().flat_map(|tool| [(*tool, "document"), (*tool, "path")]))
        .map(|(tool, name)| (tool.to_owned(), name.to_owned()));
    assert_eq!(named, tried.collect());
}

#[test]
fn a_link_ibis_cannot_follow_is_refused_by_name() {
    let files = Files::new();
    // The kind of file is the one the person typed.
    std::fs::write(files.root.join("real/ab12"), BIB).unwrap();
    symlink("ab12", files.root.join("real/other-kind.bib")).unwrap();
    symlink("round.bib", files.root.join("real/round.bib")).unwrap();
    // Off this computer's disks, where a write must not follow either.
    let away = if cfg!(target_os = "macos") {
        "/dev"
    } else {
        "/proc/self"
    };
    symlink(away, files.root.join("away")).unwrap();
    for path in ["real/other-kind.bib", "real/round.bib", "away/refs.bib"] {
        for action in ["check", "undo"] {
            let mut command = files.home.command(env!("CARGO_BIN_EXE_ibis"));
            command.current_dir(&files.root).args(["bib", action, path]);
            if action == "undo" {
                command.arg("0".repeat(64));
            }
            let output = command.arg("--json").stdin(Stdio::null()).output().unwrap();
            let said = String::from_utf8_lossy(&output.stdout);
            assert!(
                !output.status.success() && said.contains("link-refused"),
                "{path}: {said}"
            );
        }
    }
}

#[test]
fn a_linked_manuscript_is_checked_against_the_bib_beside_the_real_one() {
    let files = Files::new();
    files.add("own.md", "---\nbibliography: refs.bib\n---\nA claim [@zeta2026].\n");
    symlink("real/own.md", files.root.join("own.md")).unwrap();
    std::fs::write(files.root.join("refs.bib"), "").unwrap();
    assert_eq!(files.ibis(&["check", "own.md"])["data"]["citations"], 1);
}
