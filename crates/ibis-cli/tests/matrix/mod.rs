//! The table the setup and flow matrices fill: every cell runs before any
//! assertion, the table is written to `target/matrix/NAME.md` (never
//! committed), and then the test fails on any unexpected result.
//!
//! A cell is `pass`, `fail`, `known` (a failure with an open report, so main
//! stays green; it fails the test once it passes), `unsupported` (Ibis does not
//! claim it) or `missing` (something a researcher needs that Ibis lacks). A
//! cell may also be marked `confusing`: it works, but its wording or behaviour
//! would puzzle a researcher.
#![allow(dead_code)] // Each matrix uses its own part.

pub mod zotero;

use std::fmt::Write as _;
use std::path::Path;

/// A failure reported elsewhere. It stays `known` only while the same front
/// end fails the same way, showing `seen`; any other failure fails the test.
pub struct Known {
    pub setup: &'static str,
    pub front: &'static str,
    pub case: &'static str,
    pub seen: &'static str,
    pub report: &'static str,
}

/// Paths on this computer leave the table: the checkout and private homes
/// become `…/` and the file's name.
fn redact(text: &str) -> String {
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../");
    let mut text = text.replace(&*checkout.to_string_lossy(), "");
    for root in [
        std::env::temp_dir().to_string_lossy().into_owned(),
        "/private/tmp/".to_owned(),
        "/tmp/".to_owned(),
    ] {
        let mut done = String::new();
        while let Some(start) = text.find(&root) {
            let after = start + root.len();
            let end = text[after..]
                .find([' ', '\'', '"', '\t', '\n', ':', ')'])
                .map_or(text.len(), |n| after + n);
            let name = text[start..end].rsplit(['/', '\\']).next().unwrap_or_default();
            done.push_str(&text[..start]);
            done.push_str("…/");
            done.push_str(name);
            text = text[end..].to_owned();
        }
        done.push_str(&text);
        text = done;
    }
    text
}

pub enum Outcome {
    Pass,
    Fail(String),
    /// Ibis does not claim it.
    Unsupported(&'static str),
    /// Something a researcher needs that Ibis does not do yet.
    Missing(&'static str),
}

struct Cell {
    setup: String,
    front: &'static str,
    case: String,
    outcome: Outcome,
    seen: String,
    confusing: Option<String>,
}

#[derive(Default)]
pub struct Matrix {
    cells: Vec<Cell>,
}

impl Matrix {
    /// Record a cell: `check` says what is wrong with what was seen, if anything.
    pub fn check(&mut self, setup: &str, front: &'static str, case: &str, seen: &str, check: Result<(), String>) {
        let outcome = match check {
            Ok(()) => Outcome::Pass,
            Err(reason) => Outcome::Fail(reason),
        };
        self.push(setup, front, case, seen, outcome);
    }

    pub fn push(&mut self, setup: &str, front: &'static str, case: &str, seen: &str, outcome: Outcome) {
        self.cells.push(Cell {
            setup: setup.to_owned(),
            front,
            case: case.to_owned(),
            outcome,
            seen: seen.to_owned(),
            confusing: None,
        });
    }

    /// Mark the last cell as confusing to a researcher, and why.
    pub fn confusing(&mut self, why: &str) {
        if let Some(cell) = self.cells.last_mut() {
            cell.confusing = Some(why.to_owned());
        }
    }

    /// Write the table, then fail on any unexpected result.
    pub fn finish(self, name: &str, known: &[Known]) {
        let mut table =
            String::from("| Setup | Front end | Case | Result | What was seen |\n| --- | --- | --- | --- | --- |\n");
        let mut problems = Vec::new();
        let (mut pass, mut fail, mut reported, mut other, mut confusing) = (0, 0, 0, 0, 0);
        for cell in &self.cells {
            let seen = redact(&cell.seen);
            let report = known
                .iter()
                .find(|known| known.setup == cell.setup && known.front == cell.front && known.case == cell.case)
                .map(|known| (known.report, seen.contains(known.seen)));
            let mut result = match (&cell.outcome, report) {
                (Outcome::Pass, None) => {
                    pass += 1;
                    "pass".to_owned()
                }
                (Outcome::Pass, Some((report, _))) => {
                    problems.push(format!(
                        "{} / {}: passes now; remove it from the known list ({report})",
                        cell.setup, cell.case
                    ));
                    fail += 1;
                    "fail: passes now, remove it from the known list".to_owned()
                }
                (Outcome::Fail(reason), Some((report, true))) => {
                    reported += 1;
                    format!("known: {reason} ({report})")
                }
                (Outcome::Fail(reason), _) => {
                    problems.push(format!(
                        "{} / {} / {}: {reason}\n  seen: {}",
                        cell.setup, cell.front, cell.case, seen
                    ));
                    fail += 1;
                    format!("fail: {reason}")
                }
                (Outcome::Unsupported(why), _) => {
                    other += 1;
                    format!("unsupported: {why}")
                }
                (Outcome::Missing(why), _) => {
                    other += 1;
                    format!("missing: {why}")
                }
            };
            if let Some(why) = &cell.confusing {
                confusing += 1;
                let _ = write!(result, "; confusing: {why}");
            }
            let seen = seen.trim().replace('\n', " ⏎ ");
            let seen: String = seen.chars().take(260).collect();
            let cells = [&cell.setup, cell.front, &cell.case, &result, &seen].map(|text| text.replace('|', "\\|"));
            let _ = writeln!(
                table,
                "| {} | {} | {} | {} | `{}` |",
                cells[0], cells[1], cells[2], cells[3], cells[4]
            );
        }
        let summary = format!(
            "{pass} pass, {fail} fail, {reported} known, {other} unsupported or missing; {confusing} confusing\n\n"
        );
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/matrix");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join(format!("{name}.md")), format!("{summary}{table}")).unwrap();
        assert!(problems.is_empty(), "{summary}{}", problems.join("\n"));
    }
}
