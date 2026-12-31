//! Word returns only revisions touching the requested range. Compare that
//! view with the complete story, including overlapping authors' changes.
use serde_json::{Value, json};

fn arrangements() -> Vec<Value> {
    let mut cases = Vec::new();
    for end in [16, 22] {
        for kind in [1, 2, 3, 14, 15] {
            for start in [0, 9, 15, 16, 18, 21, 22, 24] {
                for stop in [10, 16, 17, 19, 22, 23, 50] {
                    if start >= stop {
                        continue;
                    }
                    let change = json!({"Type":kind, "Range":{"Start":start, "End":stop}});
                    for mut items in [vec![], vec![json!({"Type":2,"Range":{"Start":17,"End":19}})]] {
                        items.push(change.clone());
                        cases.push(json!({"end":end,"items":items}));
                    }
                }
            }
        }
    }
    cases
}

#[test]
fn listing_a_story_agrees_with_the_revisions_at_each_field() {
    for case in arrangements() {
        let end = case["end"].as_i64().unwrap();
        let items: Vec<_> = case["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                (
                    v["Type"].as_i64().unwrap(),
                    v["Range"]["Start"].as_i64().unwrap(),
                    v["Range"]["End"].as_i64().unwrap(),
                )
            })
            .collect();
        let at_range = |lo, hi| items.iter().copied().filter(move |&(_, a, b)| a < hi && b > lo);
        let deleted = at_range(9, end + 1).any(|(kind, a, b)| matches!(kind, 2 | 14) && a <= 9 && b > end);
        let held = [[2, 14], [1, 15]].iter().any(|kinds| {
            let length: i64 = at_range(16, end)
                .filter(|(kind, _, _)| kinds.contains(kind))
                .map(|(_, a, b)| b.min(end) - a.max(16))
                .sum();
            length > 0 && length < end - 16
        });

        assert_eq!(super::revision_state(&items, 9, 16, end), (deleted, held), "{case}");
    }
}

#[cfg(windows)]
#[test]
fn word_story_lists_match_the_original_range_functions() {
    use std::process::Command;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("compare.ps1");
    let functions = include_str!("windows.ps1")
        .split("# One request per line")
        .next()
        .unwrap();
    std::fs::write(
        folder.path().join("cases.json"),
        serde_json::to_vec(&arrangements()).unwrap(),
    )
    .unwrap();
    std::fs::write(
        folder.path().join("held.json"),
        include_str!("../../../../fixtures/held.json"),
    )
    .unwrap();
    std::fs::write(&path, format!("{functions}\n{}", include_str!("revision_tests.ps1"))).unwrap();
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
