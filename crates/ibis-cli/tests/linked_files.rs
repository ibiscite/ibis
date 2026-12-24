//! Files reached through a link. A path a person types is followed once to
//! the real file, which is what a change is written to; a path an AI app
//! names is followed only where the person chose the link.
#![cfg(test)]

use ibis_engine::test_support::TestHome;
use serde_json::{Value, json};
use std::io::Write;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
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

/// What an AI app is told of each `(tool, path)`, with `library` open:
/// whether Ibis read the file.
fn asked(files: &Files, library: &str, calls: &[(&str, &str)]) -> Vec<bool> {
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
                "name": tool, "arguments": {"path": files.root.join(path)}
            }})
        )
        .unwrap();
    }
    drop(input);
    let answers = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    (1..=calls.len())
        .map(|id| {
            let answer: Value = answers
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .find(|answer| answer["id"] == id)
                .unwrap_or_else(|| panic!("{answers}"));
            let answer = &answer["result"]["structuredContent"];
            answer["findings"].is_array()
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
