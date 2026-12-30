//! A new way to save needs a test that stops it halfway, or a reason why not.
#![allow(clippy::unwrap_used)]
use std::path::{Path, PathBuf};

/// The files that write, and in how many places, against `saves.txt`.
#[test]
fn every_place_that_saves_is_tried_halfway_or_says_why_not() {
    fn walk(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name().into_string().unwrap());
            // The generator writes no file of a person's.
            if path.is_dir() && !["tests", "target", "ibis-gen"].contains(&name.as_str()) {
                walk(&path, found);
            } else if name.ends_with(".rs")
                && !name.contains("test")
                && !["attack.rs", "laws.rs", "build.rs"].contains(&name.as_str())
            {
                found.push(path);
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    walk(crates, &mut files);
    let writes = regex::Regex::new(
        r"AtomicFile::(new|editing|shared|private_copy|export)\(|StagedDir::new\(|\bfs::(write|rename|copy)\(|\bFile::create(_new)?\(|\.(append|create|create_new)\(true\)",
    )
    .unwrap();
    // First the tests kept in another file, then those that stand here.
    let elsewhere =
        regex::Regex::new(r"(?m)^#\[cfg\((test|all\(test, \w+\))\)\]\n(#\[.*\n)*(pub(\(.*\))? )?(mod|use) [^{\n]*;$")
            .unwrap();
    let here = regex::Regex::new(r"(?ms)^#\[(test|cfg\((test|all\(test, \w+\))\))\]\n.*?^\}$").unwrap();
    let mut found = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let text = text.replace('\r', "");
        let shipped = elsewhere.replace_all(&text, "");
        let shipped = here.replace_all(&shipped, "");
        let places = shipped
            .lines()
            .filter(|line| writes.is_match(line) && !line.trim_start().starts_with("//") && !line.contains("unwrap"))
            .count();
        if places > 0 {
            let name = file.strip_prefix(crates).unwrap().to_str().unwrap().replace('\\', "/");
            found.push(format!("{name} {places}"));
        }
    }
    found.sort();
    let tried = [
        include_str!("../../ibis-cli/tests/stopped/mod.rs"),
        include_str!("../src/logbook/laws.rs"),
    ]
    .concat();
    let mut listed = Vec::new();
    for line in include_str!("../../ibis-cli/tests/stopped/saves.txt")
        .lines()
        .filter(|line| !line.starts_with('#'))
    {
        let (place, why) = line.split_once(" | ").unwrap();
        listed.push(place.to_owned());
        if let Some(names) = why.strip_prefix("tests: ") {
            for name in names.split(", ") {
                assert!(tried.contains(&format!("fn {name}(")), "no test is named {name}");
            }
        }
    }
    assert_eq!(
        found, listed,
        "A place that saves came or went. Add a test in ibis-cli/tests/stopped that stops it halfway, then its line in saves.txt there."
    );
}
