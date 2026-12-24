//! Everything that shows the library agrees, whatever was done to it.
//!
//! A random run of edits goes through the Library window and through the
//! `.bib` file itself. After each one, a command started fresh says what the
//! library holds. The Library window, the picker, the launcher's search and an
//! AI app stay open all along and must say the same, each for the part it may
//! see. The Trash is left out: showing deleted references is its purpose.
use super::*;
use proptest::{prelude::*, test_runner::RngSeed};
use std::sync::LazyLock;

/// Few keys, titles, years and DOIs, so files written by hand repeat them, share
/// them, move them from one entry to another and correct one of them.
#[derive(Clone, Debug)]
struct Entry {
    key: u8,
    name: u8,
    year: u16,
    doi: Option<u8>,
}

/// The entries of the shared messy library that a search for "invented" finds:
/// repeated keys and DOIs, half-filled entries, odd names and scripts.
static MESS: LazyLock<Vec<String>> = LazyLock::new(|| {
    include_str!("../../../../fixtures/shared-sources/messy.bib")
        .replace("Clockwork", "Invented")
        .replace("clockwork", "invented")
        .split("\n\n")
        .filter(|block| block.starts_with('@') && block.to_lowercase().contains("title") && block.contains("nvented"))
        .map(|block| format!("{block}\n"))
        .collect()
});

fn entry() -> impl Strategy<Value = Entry> {
    (0..5u8, 0..6u8, 2024..2027u16, proptest::option::of(0..3u8)).prop_map(|(key, name, year, doi)| Entry {
        key,
        name,
        year,
        doi,
    })
}

/// One thing a person does. The number picks a reference.
#[derive(Clone, Debug)]
enum Step {
    Add(u8),
    Rename(u8, u8),
    Trash(u8),
    Restore(u8),
    Delete(u8),
    Undo,
    /// Another program writes the `.bib` file, with some of `MESS`, and may
    /// leave the last entry half written.
    File(Vec<Entry>, Vec<prop::sample::Index>, bool),
    /// The person chooses the other file as their library.
    OtherFile,
    /// The `.bib` file is gone, as when a drive is unplugged.
    Unplug,
}

fn step() -> impl Strategy<Value = Step> {
    let number = 0..6u8;
    prop_oneof![
        4 => number.clone().prop_map(Step::Add),
        2 => (number.clone(), number.clone()).prop_map(|(item, name)| Step::Rename(item, name)),
        3 => number.clone().prop_map(Step::Trash),
        2 => number.clone().prop_map(Step::Restore),
        2 => number.clone().prop_map(Step::Delete),
        2 => Just(Step::Undo),
        5 => (proptest::collection::vec(entry(), 0..5), proptest::collection::vec(any::<prop::sample::Index>(), 0..4), proptest::bool::weighted(0.2))
            .prop_map(|(entries, mess, broken)| Step::File(entries, mess, broken)),
        1 => Just(Step::OtherFile),
        1 => Just(Step::Unplug),
    ]
}

/// How long a change may take to show everywhere.
const PATIENCE: Duration = Duration::from_secs(3);

const NAMES: [&str; 6] = ["Anchor", "Beacon", "Compass", "Dory", "Estuary", "Foghorn"];

fn title(number: u8) -> String {
    format!("Invented {}", NAMES[usize::from(number)])
}

/// The title and year of every reference someone is shown, in no order, or
/// nothing where they are told the file is gone. Two alike count as two.
type Shown = Option<Vec<String>>;

struct People {
    home: Home,
    files: [PathBuf; 2],
    chosen: usize,
    /// The Library window.
    window: PrivateEngine,
    /// The window says it could not read the file.
    problem: bool,
    /// The picker, opened again for each look, on one connection.
    picker: PrivateEngine,
    /// An AI app's session.
    agent: Process,
    replies: std::sync::mpsc::Receiver<Value>,
    asked: u64,
    _daemon: Process,
}

impl People {
    fn new() -> Self {
        let home = Home::new();
        let files = ["one.bib", "two.bib"].map(|name| home.0.path().join(name));
        for (number, file) in (0..).zip(&files) {
            let entry = Entry {
                key: number,
                name: number,
                year: 2026,
                doi: None,
            };
            write_bib(file, &[entry], &[], false);
        }
        let daemon = Process(spawn_copy(home.command().arg("daemon")));
        home.connect(Path::new(IBIS));
        let mut window = PrivateEngine::start_with_mode(&home, "__picker_daemon");
        window.call("settings/change", json!({"operation":"choose-file","file":files[0]}));
        window.call("changes/subscribe", json!({}));
        let picker = PrivateEngine::start_with_mode(&home, "__picker_daemon");
        let mut agent = Process(spawn_copy(
            home.command()
                .args(["mcp", "--app-libraries"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped()),
        ));
        let (_, replies) = mcp_replies(agent.0.stdout.take().unwrap());
        Self {
            home,
            files,
            chosen: 0,
            window,
            problem: false,
            picker,
            agent,
            replies,
            asked: 0,
            _daemon: daemon,
        }
    }

    /// The window's rows, in or out of the Trash.
    fn rows(&mut self, trash: bool) -> Vec<Value> {
        let mut overview = self.window.call("home/overview", json!({"language":"en-US"}));
        while let Some(wait) = overview["read_again_ms"].as_u64() {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            overview = self
                .window
                .call("home/overview", json!({"language":"en-US", "again":true}));
        }
        self.problem = overview["problem"].is_string();
        let query = json!({"query":"","trash":trash,"offset":0});
        let view = self
            .window
            .call("home/browse", json!({"language":"en-US","query":query}));
        view["rows"].as_array().unwrap().clone()
    }

    fn row(&mut self, number: u8, trash: bool) -> Option<Value> {
        let rows = self.rows(trash);
        let found = rows.iter().find(|row| row["title"] == title(number));
        found.map(|row| json!({"item":row["item"],"revision":row["revision"]}))
    }

    fn change(&mut self, change: Value) {
        let work = json!({"action":"library-change","change":change});
        let started = self.window.call("home/start", json!({"language":"en-US","work":work}));
        // A refusal is an answer too: what matters is what everyone shows after it.
        let mut state = started.clone();
        while state["running"] == true {
            let notice = read_response_frame(&mut self.window.output).unwrap().unwrap();
            let job = &notice["params"]["event"]["job"];
            if job["id"] == started["id"] {
                state = job.clone();
            }
        }
    }

    fn take(&mut self, step: &Step) {
        match step {
            Step::Add(number) => self.change(json!({"action":"save","draft":draft(None, *number)})),
            Step::Rename(number, name) => {
                if let Some(row) = self.row(*number, false) {
                    self.change(json!({"action":"save","draft":draft(Some(row), *name)}));
                }
            }
            Step::Trash(number) => {
                if let Some(row) = self.row(*number, false) {
                    self.change(json!({"action":"trash","items":[row]}));
                }
            }
            Step::Restore(number) => {
                if let Some(row) = self.row(*number, true) {
                    self.change(json!({"action":"restore","items":[row]}));
                }
            }
            Step::Delete(number) => {
                if let Some(row) = self.row(*number, true) {
                    self.change(json!({"action":"delete-permanently","items":[row],"confirmed":true}));
                }
            }
            Step::Undo => {
                let query = json!({"query":"","trash":false,"offset":0});
                let view = self
                    .window
                    .call("home/browse", json!({"language":"en-US","query":query}));
                if let Some(change) = view["undo"].get("change") {
                    self.change(json!({"action":"undo","change":change}));
                }
            }
            Step::File(entries, mess, broken) => write_bib(&self.files[self.chosen], entries, mess, *broken),
            Step::OtherFile => {
                self.chosen = 1 - self.chosen;
                let file = &self.files[self.chosen];
                if file.is_file() {
                    self.window
                        .call("settings/change", json!({"operation":"choose-file","file":file}));
                } else {
                    self.chosen = 1 - self.chosen;
                }
            }
            Step::Unplug => drop(std::fs::remove_file(&self.files[self.chosen])),
        }
    }

    /// What the library holds, and the part of it that is in the chosen file.
    fn fresh(&self) -> (Shown, Shown) {
        let output = self
            .home
            .command()
            .args(["search", "invented", "--app-libraries", "--limit", "50", "--json"])
            .output()
            .unwrap();
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        if missing(&reply) {
            return (None, None);
        }
        let hits = &reply["data"]["hits"];
        let in_file = hits.as_array().into_iter().flatten().filter(|hit| {
            let library = hit.pointer("/item/object/data/id/library").and_then(Value::as_str);
            library.is_some_and(|id| id.starts_with("lib_"))
        });
        let at = (
            "/item/object/data/csl/title",
            "/item/object/data/csl/issued/date-parts/0/0",
        );
        (Some(works(hits, at)), Some(works(&in_file.cloned().collect(), at)))
    }

    fn window(&mut self) -> Shown {
        let rows = works(&Value::Array(self.rows(false)), ("/title", "/year"));
        (!rows.is_empty() || !self.problem).then_some(rows)
    }

    fn picker(&mut self) -> Shown {
        self.picker.call("library/open", json!({"language":"en-US"}));
        let typed = self
            .picker
            .call("picker/act", json!({"intent":"type","query":"invented"}));
        let sections = typed["screen"]["sections"].as_array().unwrap().iter();
        let mut rows: Vec<_> = sections
            .flat_map(|section| works(&section["rows"], ("/title", "/year")))
            .collect();
        rows.sort();
        let actions = typed["screen"]["actions"].as_array().unwrap();
        let gone = actions
            .iter()
            .any(|action| action["refusal"]["cause"] == "library-missing");
        (!rows.is_empty() || !gone).then_some(rows)
    }

    fn launcher(&mut self) -> Shown {
        let search = system_action(json!({"action":"search","query":"invented"}));
        let found = self.picker.reply(shell_action(ActionId::SystemAction), search);
        (!missing(&found)).then(|| works(&found["result"]["references"], ("/title", "/year")))
    }

    fn agent(&mut self) -> Shown {
        self.asked += 1;
        let ask = json!({"jsonrpc":"2.0","id":self.asked,"method":"tools/call","params":{
            "name":"search","arguments":{"query":"invented","limit":25},
            "_meta":{"io.modelcontextprotocol/protocolVersion":ibis::mcp::PROTOCOL_VERSION,
                "io.modelcontextprotocol/clientCapabilities":{}}}});
        writeln!(self.agent.0.stdin.as_mut().unwrap(), "{ask}").unwrap();
        let reply = self.replies.recv_timeout(READINESS_TIMEOUT).unwrap();
        (!missing(&reply)).then(|| works(&reply["result"]["structuredContent"]["hits"], ("/title", "/year")))
    }
}

/// Whether a reply says that the library file is gone. Any other refusal fails the test.
fn missing(reply: &Value) -> bool {
    let error = match reply {
        reply if reply["error"].is_object() => &reply["error"],
        reply if reply["result"]["isError"] == true => &reply["result"]["structuredContent"],
        _ => return false,
    };
    assert!(error.to_string().contains("missing-file"), "{reply}");
    true
}

/// Title and year of each row, which are at these places in it.
fn works(rows: &Value, (title, year): (&str, &str)) -> Vec<String> {
    let rows = rows.as_array().into_iter().flatten();
    let mut works: Vec<_> = rows
        .map(|row| {
            let title = words(row.pointer(title).and_then(Value::as_str).unwrap_or("?"));
            // People read "circa 1890" or "in press" where programs get a number or nothing.
            let year = row.pointer(year).unwrap_or(&Value::Null).to_string();
            let year = year.split(|c: char| !c.is_ascii_digit()).find(|part| !part.is_empty());
            let year = year.unwrap_or("no year");
            format!("{title} ({year})")
        })
        .collect();
    works.sort();
    works
}

/// A title as it reads. Programs get CSL's markup in it, and people don't. AI
/// apps get an accent and its letter as one character.
fn words(title: &str) -> String {
    let title = title.replace("e\u{301}", "é");
    let mut parts = title.split('<');
    let first = parts.next().unwrap_or_default().to_owned();
    parts.fold(first, |words, part| {
        words + part.split_once('>').map_or(part, |(_, rest)| rest)
    })
}

fn write_bib(file: &Path, entries: &[Entry], mess: &[prop::sample::Index], broken: bool) {
    let mut text: String = entries
        .iter()
        .map(|Entry { key, name, year, doi }| {
            let title = title(*name);
            let doi = doi.map_or_else(String::new, |doi| format!(",doi={{10.1234/invented{doi}}}"));
            format!("@book{{file{key},title={{{title}}},author={{Vale, Ada}},year={{{year}}}{doi}}}\n")
        })
        .chain(mess.iter().map(|index| index.get(&MESS).clone()))
        .collect();
    if broken {
        text.truncate(text.trim_end().len().saturating_sub(1));
    }
    std::fs::write(file, text).unwrap();
}

fn draft(original: Option<Value>, number: u8) -> Value {
    json!({"original":original,"item_type":"book",
        "people":[{"origin":null,"role":"author","name":{"kind":"person","family":"Vale","given":"Ada"}}],
        "values":[{"id":"title","value":title(number)},{"id":"issued","value":"2026"}]})
}

/// Who shows something else than a fresh command, for longer than a person
/// would wait. The command is asked again too: Ibis may still be reading the
/// file when it first answers.
fn disagreement(people: &mut People) -> Option<String> {
    let started = std::time::Instant::now();
    loop {
        let (fresh, in_file) = people.fresh();
        // References that are only in Ibis stay private from AI apps, so
        // without the file they have nothing to show and say why.
        let in_file = in_file.filter(|_| people.files[people.chosen].is_file());
        let (who, shown, expected) = [
            ("the Library window", people.window(), &fresh),
            ("the picker", people.picker(), &fresh),
            ("the launcher", people.launcher(), &fresh),
            ("an AI app", people.agent(), &in_file),
        ]
        .into_iter()
        .find(|(_, shown, expected)| shown != *expected)?;
        if started.elapsed() > PATIENCE {
            return Some(format!("{who} shows {shown:?} instead of {expected:?}"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// The same runs every time, so a failure belongs to the change under test. To
// look for new ones, raise `cases` and change the seed.
proptest! {
    #![proptest_config(ProptestConfig { cases: 12, rng_seed: RngSeed::Fixed(7), max_shrink_iters: 60, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn everything_that_shows_the_library_agrees(steps in proptest::collection::vec(step(), 1..12)) {
        let mut people = People::new();
        for (index, step) in steps.iter().enumerate() {
            people.take(step);
            let wrong = disagreement(&mut people);
            prop_assert!(wrong.is_none(), "{} after {:?}", wrong.unwrap(), &steps[..=index]);
        }
    }
}
