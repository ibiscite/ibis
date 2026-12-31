//! A save that stops halfway loses nothing, and what Ibis says about it is true.
//!
//! Each test names one way to save. The helper runs it again and again and stops
//! it one step later each time: at its first change to the disk, its second and
//! so on. Once the process is killed there, as in a crash. Once the disk is
//! full. Once the drive stops answering, as when a network folder goes away.
//! Each file is wholly there or unchanged. A merge can stop after its list.
//! Ibis says "saved" only if the whole change is there.
//!
//! Each kind of document has such a test in the engine's `logbook/laws.rs`,
//! which doesn't compile while one is missing. The ones here run the whole
//! program. To cover another way to save, add a test with its own `Save`.
//! `saves.txt` lists every place in the code that writes a file. The engine's
//! `tests/saves.rs` compares it with the code, so a new one can't go unnoticed.
use super::*;
use std::fmt::Debug;

/// One way to save, as a person or a script does it.
struct Save<T> {
    /// Everything before the save. It says what the save needs to know.
    arrange: fn(&Home) -> String,
    /// The save itself, started with the command it is given.
    save: fn(&Home, &str, Command) -> Answer,
    /// What is kept, read by a process that was not there.
    look: fn(&Home) -> T,
    /// The only safe place to stop between files, if there is one.
    between: Option<fn(&T, &T, &T) -> bool>,
}

#[derive(Debug, PartialEq)]
enum Answer {
    Saved,
    /// Ibis said that it did not save, and why.
    Refused(String),
    /// Ibis was gone before it answered.
    Gone,
}

/// Without it nothing here is tested, so a pass would mean nothing.
fn needs_strace() {
    let found = Command::new("strace").arg("--version").output();
    assert!(found.is_ok(), "install strace: these tests stop a save with it");
}

/// What stops the save.
const CRASH: &str = "signal=KILL";
const STOPS: [&str; 3] = [CRASH, "error=ENOSPC", "error=EIO"];
/// Where it comes. The tracer counts each of these calls apart, so each needs its
/// own turn: in one count, the third `mkdir` would hide every later `rename`.
const CHANGES: [&str; 13] = [
    "pwrite64",
    "rename",
    "renameat",
    "renameat2",
    "link",
    "linkat",
    "unlink",
    "unlinkat",
    "mkdir",
    "mkdirat",
    "fsync",
    "fdatasync",
    "ftruncate",
];

/// The calls that `stop` can come at. A program also writes to its own threads
/// and to the screen, so only a crash comes at a plain `write`. A full disk then
/// shows when the file is flushed.
fn calls(stop: &str) -> impl Iterator<Item = &'static str> {
    CHANGES.into_iter().chain((stop == CRASH).then_some("write"))
}

/// `ibis` that does the work itself. Otherwise it would ask a daemon to, which
/// lives on after it.
fn alone(home: &Home) -> Command {
    apart(home, Path::new(IBIS))
}

fn apart(home: &Home, program: &Path) -> Command {
    let mut command = home.program(program);
    command.env_remove("XDG_RUNTIME_DIR");
    command
}

/// `ibis` run so that `stop` happens at `call` number `step` of any of its threads.
fn stopping(home: &Home, (stop, call): (&str, &str), step: usize) -> Command {
    let mut command = apart(home, Path::new("strace"));
    command
        .args(["-f", "-qq", "-o"])
        .arg(home.0.path().join("strace.log"))
        // Not every processor has all of them.
        .arg(format!("-etrace=?write,?{}", CHANGES.join(",?")))
        .arg(format!("-einject=?{call}:{stop}:when={step}"))
        .arg(IBIS);
    command
}

impl<T: Debug + PartialEq + Send + Sync> Save<T> {
    fn holds(&self) {
        needs_strace();
        let home = Home::new();
        let given = (self.arrange)(&home);
        let before = (self.look)(&home);
        assert_eq!((self.save)(&home, &given, alone(&home)), Answer::Saved);
        let after = (self.look)(&home);
        assert_ne!(before, after, "the save changes nothing");
        for stop in STOPS {
            let stops: usize = calls(stop).map(|call| self.stops_at(stop, call, &before, &after)).sum();
            assert!(stops > 3, "{stop:?} came too seldom to test the save");
        }
    }

    /// How many times the save makes `call`, stopped at each in turn.
    fn stops_at(&self, stop: &str, call: &str, before: &T, after: &T) -> usize {
        let next = std::sync::atomic::AtomicUsize::new(1);
        let end = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let relaxed = std::sync::atomic::Ordering::Relaxed;
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    loop {
                        let step = next.fetch_add(1, relaxed);
                        if step >= end.load(relaxed) {
                            break;
                        }
                        if !self.stopped_at((stop, call), step, before, after) {
                            end.fetch_min(step, relaxed);
                        }
                    }
                });
            }
        });
        end.load(relaxed) - 1
    }

    /// Whether the save got as far as `step`.
    fn stopped_at(&self, stop: (&str, &str), step: usize, before: &T, after: &T) -> bool {
        self.stopped_with(stop, step, before, after, false)
    }

    fn stopped_with(&self, stop: (&str, &str), step: usize, before: &T, after: &T, by_daemon: bool) -> bool {
        let home = Home::new();
        let given = (self.arrange)(&home);
        let mut command = stopping(&home, stop, step);
        if by_daemon {
            command.env("XDG_RUNTIME_DIR", home.0.path());
        }
        let answer = (self.save)(&home, &given, command);
        let log = std::fs::read_to_string(home.0.path().join("strace.log")).unwrap();
        let hit = log
            .lines()
            .find(|line| line.contains("(INJECTED)") || line.contains("killed by SIGKILL"));
        let Some(hit) = hit else {
            assert_eq!(answer, Answer::Saved);
            return false;
        };
        let place = format!("{stop:?} at change {step}, `{hit}`: {answer:?}\n{log}");
        let kept = (self.look)(&home);
        if self.between.is_some_and(|between| between(before, &kept, after)) {
            assert_ne!(answer, Answer::Saved, "Ibis said it made the whole change\n{place}");
            return true;
        }
        assert!(
            kept == *before || kept == *after,
            "half a save is left\n{kept:?}\n{place}"
        );
        match answer {
            Answer::Saved => assert_eq!(kept, *after, "Ibis said it saved\n{place}"),
            Answer::Refused(_) => assert_eq!(kept, *before, "Ibis said it did not save\n{place}"),
            Answer::Gone => {}
        }
        if kept == *before {
            let again = (self.save)(&home, &given, alone(&home));
            assert_eq!(again, Answer::Saved, "saving again\n{place}");
            assert_eq!((self.look)(&home), *after, "saving again\n{place}");
        }
        true
    }
}

fn run(mut command: Command) -> Answer {
    let output = command.output().unwrap();
    match output.status.code() {
        Some(0) => Answer::Saved,
        // Killing the daemon's threads can end strace itself, and with it the answer of
        // `ibis`. What the file holds is still checked.
        Some(_) if output.stderr.windows(15).any(|said| said == b"strace: ptrace(") => Answer::Gone,
        Some(_) => {
            let said = [output.stdout, output.stderr].concat();
            Answer::Refused(String::from_utf8_lossy(&said).into_owned())
        }
        None => Answer::Gone,
    }
}

const BIB: &str = include_str!("../../../../fixtures/matrix/bibtex.bib");

fn bib(home: &Home) -> PathBuf {
    home.0.path().join("refs.bib")
}

fn sort(home: &Home, mut command: Command) -> Command {
    command.args(["bib", "fix", "--sort", "--yes"]).arg(bib(home));
    command
}

#[test]
fn a_change_to_a_bib_file() {
    Save {
        between: None,
        arrange: |home| {
            std::fs::write(bib(home), BIB).unwrap();
            String::new()
        },
        save: |home, _, command| run(sort(home, command)),
        look: |home| std::fs::read_to_string(bib(home)).unwrap(),
    }
    .holds();
}

/// The list and the text that cites it change together.
const MERGE: Save<(String, String)> = Save {
    between: Some(|before, kept, after| kept.0 == after.0 && kept.1 == before.1),
    arrange: |home| {
        let write = |name: &str, text: &str| std::fs::write(home.0.path().join(name), text).unwrap();
        write("refs.bib", "@book{fen,title={Invented Clouds}}\n");
        write("theirs.bib", "@book{fen,title={Invented Mist}}\n");
        write("draft.md", "See [@fen].\n");
        String::new()
    },
    save: |home, _, mut command| {
        let file = |name: &str| home.0.path().join(name);
        command.args(["bib", "merge"]).arg(bib(home)).arg(file("theirs.bib"));
        command.arg("--document").arg(file("draft.md"));
        command.args(["--change-text", "--yes"]);
        run(command)
    },
    look: |home| {
        // The next look at any bibliography settles what stopped.
        let _ = alone(home).args(["bib", "check"]).arg(bib(home)).output().unwrap();
        let draft = std::fs::read_to_string(home.0.path().join("draft.md")).unwrap();
        (text(home), draft)
    },
};

#[test]
fn a_merge_into_a_bib_file_and_its_text() {
    MERGE.holds();
}

/// The command asks the background program, and that one stops while the files
/// change.
#[test]
fn a_merge_by_a_daemon_that_stops() {
    needs_strace();
    let [before, after] = [false, true].map(|merged| {
        let home = Home::new();
        let given = (MERGE.arrange)(&home);
        if merged {
            assert_eq!((MERGE.save)(&home, &given, alone(&home)), Answer::Saved);
        }
        (MERGE.look)(&home)
    });
    for step in 1..=3 {
        assert!(MERGE.stopped_with((CRASH, "renameat2"), step, &before, &after, true));
    }
}

/// A person who can't put a stopped merge right ends it.
#[test]
fn a_merge_that_can_never_be_put_back_is_ended_by_the_person() {
    needs_strace();
    // Stopped when the list is written and the text is not yet.
    let halfway = (1..20).find_map(|step| {
        let home = Home::new();
        let given = (MERGE.arrange)(&home);
        let draft = home.0.path().join("draft.md");
        let started = std::fs::read_to_string(&draft).unwrap();
        let answer = (MERGE.save)(&home, &given, stopping(&home, (CRASH, "renameat2"), step));
        let written = text(&home).contains("Mist") && std::fs::read_to_string(&draft).unwrap() == started;
        (answer == Answer::Gone && written).then_some((home, draft))
    });
    let (home, draft) = halfway.unwrap();
    std::fs::write(&draft, b"\xff not text").unwrap();
    let merged = text(&home);
    let said = |answer| match answer {
        Answer::Refused(said) => said,
        other => panic!("{other:?}"),
    };
    let change = || {
        let mut change = alone(&home);
        change.args(["bib", "replace"]).arg(bib(&home)).args([
            "--find",
            "Mist",
            "--replace",
            "Fog",
            "--field",
            "title",
            "--yes",
        ]);
        run(change)
    };
    let refused = said(change());
    assert!(refused.contains("--keep-files"), "{refused}");
    let keep = || {
        let mut keep = alone(&home);
        keep.args(["bib", "undo"]).arg(bib(&home)).arg("--keep-files");
        String::from_utf8(keep.output().unwrap().stdout).unwrap()
    };
    assert!(keep().contains("draft.md"));
    assert_eq!(text(&home), merged);
    assert!(keep().starts_with("No merge"));
    assert_eq!(change(), Answer::Saved);
}

/// The file Ibis keeps of a library is replaced as a whole.
#[test]
fn an_export_over_a_kept_bib() {
    Save {
        between: None,
        arrange: |home| {
            let source = home.0.path().join("library.bib");
            let export = |entries: &str| {
                std::fs::write(&source, entries).unwrap();
                run(export_kept(home, alone(home)))
            };
            assert_eq!(export("@book{fen,title={Invented Clouds}}\n"), Answer::Saved);
            std::fs::write(&source, "@book{vale,title={Invented Atlas}}\n").unwrap();
            String::new()
        },
        save: |home, _, command| run(export_kept(home, command)),
        look: text,
    }
    .holds();
}

fn export_kept(home: &Home, mut command: Command) -> Command {
    command
        .args(["bib", "export", "--all", "--file"])
        .arg(home.0.path().join("library.bib"))
        .arg("--to")
        .arg(bib(home));
    command
}

const UNDO: Save<String> = Save {
    between: None,
    arrange: |home| {
        std::fs::write(bib(home), BIB).unwrap();
        let done = sort(home, alone(home)).output().unwrap();
        let said = String::from_utf8(done.stdout).unwrap();
        said.split_whitespace().last().unwrap().to_owned()
    },
    save: undo_bib,
    look: text,
};

#[test]
fn an_undo_in_a_bib_file() {
    UNDO.holds();
}

fn undo_bib(home: &Home, token: &str, mut command: Command) -> Answer {
    command.args(["bib", "undo"]).arg(bib(home)).arg(token);
    run(command)
}

fn extract(home: &Home) -> String {
    let source = home.0.path().join("library.bib");
    let draft = home.0.path().join("draft.tex");
    std::fs::write(&source, "@book{vale,title={Invented Atlas}}\n").unwrap();
    // The draft names the library it uses, so it doesn't need the extracted list.
    std::fs::write(&draft, "\\cite{vale}\n\\bibliography{library}\n").unwrap();
    let output = alone(home)
        .args(["--json", "bib", "export", "--from"])
        .arg(source)
        .arg("--document")
        .arg(draft)
        .arg("--to")
        .arg(bib(home))
        .arg("--yes")
        .output()
        .unwrap();
    let said: Value = serde_json::from_slice(&output.stdout).unwrap();
    said["data"]["undo"]
        .as_str()
        .unwrap_or_else(|| panic!("{said}"))
        .to_owned()
}

/// An edit before recovery must survive.
fn edit_before_retry(home: &Home, token: &str) {
    let edited = "@book{lin,title={Invented Garden}}\n";
    std::fs::write(bib(home), edited).unwrap();
    for _ in 0..2 {
        assert!(matches!(undo_bib(home, token, alone(home)), Answer::Refused(_)));
        assert_eq!(text(home), edited);
    }
}

/// Once Undo has put the old list back, the same extraction is a new change.
#[test]
fn an_extraction_repeated_after_its_undo_stopped() {
    needs_strace();
    let original = "@book{fen,title={Invented Beacon}}\n";
    let mut recovered = 0;
    // The directory flush just after replacement precedes backup cleanup.
    let call = "fsync";
    for another_extraction in [true, false] {
        let mut restored = 0;
        for step in 1.. {
            let home = Home::new();
            std::fs::write(bib(&home), original).unwrap();
            let first = extract(&home);
            let extracted = text(&home);
            assert!(extracted.contains("vale") && !extracted.contains("fen"));
            if undo_bib(&home, &first, stopping(&home, (CRASH, call), step)) != Answer::Gone {
                break;
            }
            if text(&home) == extracted {
                if !another_extraction {
                    edit_before_retry(&home, &first);
                    recovered += 1;
                    std::fs::write(bib(&home), &extracted).unwrap();
                }
                assert_eq!(undo_bib(&home, &first, alone(&home)), Answer::Saved, "{call} {step}");
            } else {
                restored += 1;
                assert_eq!(text(&home), original);
                // Either the next extraction or the retry itself is the
                // first time Ibis can settle the interrupted Undo.
                let second = if another_extraction {
                    Some(extract(&home))
                } else {
                    std::fs::write(bib(&home), &extracted).unwrap();
                    None
                };
                assert_eq!(text(&home), extracted);
                let retry = undo_bib(&home, &first, alone(&home));
                assert_eq!(text(&home), extracted, "{call} {step}: {retry:?}");
                assert!(matches!(retry, Answer::Refused(_)));
                let Some(second) = second else { continue };
                assert_eq!(undo_bib(&home, &second, alone(&home)), Answer::Saved);
            }
            assert_eq!(text(&home), original);
        }
        assert!(restored > 0, "no {call} stopped after restoring the old list");
    }
    assert!(recovered > 0, "no stop left an unpublished Undo to recover");
}

fn obsidian(home: &Home, mut command: Command, action: &str) -> Command {
    let folder = |name: &str| home.0.path().join(name);
    command.args(["--json", "obsidian", "--obsidian-profile"]);
    command.arg(folder("profile")).arg(action);
    if action != "status" {
        command.arg("--vault").arg(folder("Notes"));
    }
    command
}

#[test]
fn the_plugin_set_up_in_an_obsidian_vault() {
    Save {
        between: None,
        arrange: |home| {
            std::fs::create_dir_all(home.0.path().join("Notes/.obsidian")).unwrap();
            String::new()
        },
        save: |home, _, command| run(obsidian(home, command, "setup")),
        look: |home| {
            let said = obsidian(home, alone(home), "status").output().unwrap().stdout;
            let status: Value = serde_json::from_slice(&said).unwrap();
            status["data"]["vaults"][0]["enabled"] == true
        },
    }
    .holds();
}

/// A change in the Library window, by an engine of its own. When Ibis shows what it
/// read first, everything it ticked is saved.
fn change(home: &Home, mut command: Command, change: &Value) -> Answer {
    command.env("XDG_RUNTIME_DIR", home.0.path());
    let mut window = PrivateEngine::spawn(command.arg("__picker_stdio"));
    let answer = (|| {
        let mut ask = |id: u8, method: &str, params: Value| {
            let ask = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
            write_frame(&mut window.input, &ask).ok()
        };
        ask(1, "changes/subscribe", json!({}))?;
        ask(4, "home/overview", json!({"language":"en-US"}))?;
        let basis = loop {
            let frame = read_response_frame(&mut window.output).ok()??;
            if frame["id"] == 4 {
                break frame["result"]["basis"].clone();
            }
        };
        let start = |work: &Value| json!({"language":"en-US","basis":basis,"work":work});
        ask(
            2,
            "home/start",
            start(&json!({"action":"library-change","change":change})),
        )?;
        let mut reviewed = false;
        loop {
            let frame = read_response_frame(&mut window.output).ok()??;
            if frame["error"].is_object() {
                return Some(Answer::Refused(frame.to_string()));
            }
            let job = [&frame["result"], &frame["params"]["job"]];
            let Some(done) = job.into_iter().find(|job| job["running"] == false) else {
                continue;
            };
            let result = &done["result"];
            if result["outcome"] == "library-changed" {
                return Some(Answer::Saved);
            }
            // A second look means that the save was refused.
            let card = &result["card"];
            if card.is_null() || std::mem::replace(&mut reviewed, true) {
                return Some(Answer::Refused(done.to_string()));
            }
            let press = json!({"action":"card","revision":card["revision"],"typed":[],
                "act":{"act":"press","button":"main"}});
            ask(3, "home/start", start(&press))?;
        }
    })();
    // Only an engine that has ended has a whole log of its changes.
    let PrivateEngine { mut child, input, .. } = window;
    drop(input);
    child.wait().unwrap();
    answer.unwrap_or(Answer::Gone)
}

fn draft(title: &str, library: &Value) -> Value {
    json!({"action":"save","library":library,"draft":{"item_type":"book",
        "people":[{"role":"author","name":{"kind":"person","family":"Vale","given":"Ada"}}],
        "values":[{"id":"title","value":title},{"id":"issued","value":"2026"}]}})
}

/// The .bib that Ibis has chosen, with one reference in it.
fn choose(home: &Home) -> PrivateEngine {
    std::fs::write(bib(home), BIB).unwrap();
    let chosen = json!({"operation":"choose-file","file":bib(home)});
    let mut window = PrivateEngine::start(home);
    window.call("settings/change", chosen);
    window
}

fn text(home: &Home) -> String {
    std::fs::read_to_string(bib(home)).unwrap()
}

fn make(home: &Home, given: &str, command: Command) -> Answer {
    change(home, command, &serde_json::from_str(given).unwrap())
}

fn append(home: &Home, mut command: Command) -> Command {
    let library = home.0.path().join("Library.bib");
    command.arg(crate::changes_a_project().unwrap().id).arg(bib(home));
    command.args(["beacon", "--yes", "--file"]).arg(library);
    command
}

fn library(home: &Home) {
    std::fs::write(bib(home), BIB).unwrap();
    let library = home.0.path().join("Library.bib");
    std::fs::write(library, "@book{beacon,title={Invented Beacon},year={2026}}\n").unwrap();
}

#[test]
fn a_reference_added_to_a_project() {
    if crate::changes_a_project().is_none() {
        return;
    }
    Save {
        between: None,
        arrange: |home| {
            library(home);
            String::new()
        },
        save: |home, _, command| run(append(home, command)),
        look: text,
    }
    .holds();
}

#[test]
fn an_undo_of_a_reference_added_to_a_project() {
    if crate::changes_a_project().is_none() {
        return;
    }
    Save {
        between: None,
        arrange: |home| {
            library(home);
            let done = append(home, alone(home)).arg("--json").output().unwrap();
            let said: Value = serde_json::from_slice(&done.stdout).unwrap();
            said["data"]["made"].as_str().unwrap().to_owned()
        },
        save: |_, undo, mut command| {
            command.args(["undo", undo, "--yes"]);
            run(command)
        },
        look: text,
    }
    .holds();
}

#[test]
fn a_new_reference_in_the_chosen_file() {
    Save {
        between: None,
        arrange: |home| {
            let mut window = choose(home);
            let overview = window.call("home/overview", json!({"language":"en-US"}));
            window.close();
            let destination = &overview["destination"];
            assert!(destination.is_string(), "{overview}");
            draft("Invented Beacon", destination).to_string()
        },
        save: make,
        look: text,
    }
    .holds();
}

#[test]
fn a_file_imported_into_the_chosen_file() {
    Save {
        between: None,
        arrange: |home| {
            choose(home).close();
            let import = home.0.path().join("import.bib");
            std::fs::write(&import, "@book{beacon,title={Invented Beacon},year={2026}}\n").unwrap();
            json!({"action":"read-intake","paths":[import],"text":""}).to_string()
        },
        save: make,
        look: text,
    }
    .holds();
}

#[test]
fn a_new_reference_with_its_pdf() {
    Save {
        between: None,
        arrange: |home| {
            std::fs::write(bib(home), BIB).unwrap();
            std::fs::write(home.0.path().join("beacon.pdf"), b"%PDF-1.7\ninvented\n").unwrap();
            let work = home.0.path().join("beacon.json");
            std::fs::write(work, r#"{"type":"book","title":"Invented Beacon"}"#).unwrap();
            String::new()
        },
        save: |home, _, mut command| {
            let work = std::fs::File::open(home.0.path().join("beacon.json")).unwrap();
            command.stdin(work).args(["add", "--yes", "--bib"]).arg(bib(home));
            command.arg("--pdf").arg(home.0.path().join("beacon.pdf"));
            run(command)
        },
        // The PDFs the file names, and its text. A copy nothing names may stay.
        look: |home| {
            let pdfs = std::fs::read_dir(home.0.path().join("PDFs"));
            let pdfs: Vec<_> = pdfs.into_iter().flatten().map(|pdf| pdf.unwrap().file_name()).collect();
            let text = text(home);
            let named = pdfs.into_iter().filter(|pdf| text.contains(pdf.to_str().unwrap()));
            (named.collect::<Vec<_>>(), text)
        },
    }
    .holds();
}

fn add(home: &Home, mut command: Command) -> std::process::Output {
    let work = std::fs::File::open(home.0.path().join("beacon.json")).unwrap();
    command
        .stdin(work)
        .args(["--json", "add", "--yes", "--bib"])
        .arg(bib(home));
    command.output().unwrap()
}

/// The library with a reference added, and the id that undoes it.
fn added(home: &Home) -> String {
    std::fs::write(bib(home), BIB).unwrap();
    let work = home.0.path().join("beacon.json");
    std::fs::write(work, r#"{"type":"book","title":"Invented Beacon"}"#).unwrap();
    let said: Value = serde_json::from_slice(&add(home, alone(home)).stdout).unwrap();
    said["data"]["undo"]
        .as_str()
        .unwrap_or_else(|| panic!("{said}"))
        .to_owned()
}

fn undo(_: &Home, id: &str, mut command: Command) -> Answer {
    command.args(["undo", "--yes", id]);
    run(command)
}

#[test]
fn an_undo_of_a_new_reference() {
    Save {
        between: None,
        arrange: added,
        save: undo,
        look: |home| {
            use ibis_engine::write::{Proposals, ReviewState};
            let settings = home.config().join(PICKER_PROFILE).join("settings.json");
            let store = Proposals::beside(&settings);
            let mut desktop = PrivateEngine::start(home);
            desktop.call("changes/subscribe", json!({"desktop":true}));
            desktop.close();
            let entries = store.list().unwrap();
            assert_eq!(entries.len(), 1);
            let entry = &entries[0];
            let kept = text(home);
            assert_eq!(
                entry.status,
                if kept == BIB {
                    ReviewState::Undone
                } else {
                    ReviewState::Kept
                }
            );
            // A stop can leave the words of the reference. The next change takes them away.
            if kept == BIB {
                std::fs::write(bib(home), PAIR).unwrap();
                assert_eq!(run(sort(home, alone(home))), Answer::Saved);
                assert!(!words_kept(&home.config().join(PICKER_PROFILE), "Invented Beacon"));
            }
            kept
        },
    }
    .holds();
}

/// The undo stops, the reference is added again, and the same undo comes once more.
#[test]
fn a_reference_added_again_after_an_undo_that_stopped() {
    needs_strace();
    let mut gone = 0;
    for call in ["rename", "fsync"] {
        for step in 1.. {
            let home = Home::new();
            let id = added(&home);
            let with = text(&home);
            if undo(&home, &id, stopping(&home, (CRASH, call), step)) != Answer::Gone {
                break;
            }
            if text(&home) == with {
                continue;
            }
            gone += 1;
            assert!(add(&home, alone(&home)).status.success(), "{call} {step}");
            let again = text(&home);
            assert_eq!(again, with, "{call} {step}");
            assert!(
                matches!(undo(&home, &id, alone(&home)), Answer::Refused(_)),
                "{call} {step}"
            );
            assert_eq!(text(&home), again, "{call} {step}");
        }
    }
    assert!(gone > 0, "no undo stopped after it changed the file");
}

fn set_appearance(home: &Home, value: &str) {
    let mut set = alone(home);
    set.args(["settings", "set", "appearance", value]);
    assert_eq!(run(set), Answer::Saved);
}

/// Someone edits the settings file by hand while Ibis waits for a busy disk
/// with its own change ready.
#[test]
fn an_edit_of_the_settings_file_during_a_save_is_never_replaced() {
    let home = Home::new();
    set_appearance(&home, "light");
    let folder = home.config().join(PICKER_PROFILE);
    let mut ours = alone(&home);
    let mut ours = ours
        .args(["settings", "set", "appearance", "dark"])
        .env("IBIS_TEST_SLOW_DISK", "settings.json")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    wait_for("the change to be ready", READINESS_TIMEOUT, || {
        let ready = folder.join("settings.json.tmp-1").exists();
        ready.then_some(()).ok_or("not yet")
    })
    .unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let file = folder.join("settings.json");
    let theirs = std::fs::read_to_string(&file).unwrap().replace("light", "system");
    std::fs::write(&file, &theirs).unwrap();
    assert!(!ours.wait().unwrap().success(), "Ibis said it saved");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
}

const PAIR: &str = "@book{fen,title={Invented Clouds}}\n@book{elm,title={Invented Mist}}\n";

fn history(on: &str, mut command: Command) -> Answer {
    command.args(["settings", "set", "recent_citations", on]);
    run(command)
}

/// The next command finishes what was stopped, also one that only reads.
#[test]
fn turning_citation_history_off() {
    needs_strace();
    let save = Save {
        between: None,
        arrange: |home| {
            std::fs::write(bib(home), PAIR).unwrap();
            assert_eq!(run(sort(home, alone(home))), Answer::Saved);
            String::new()
        },
        save: |_, _, command| history("false", command),
        look: |home| {
            let get = |key| {
                let said = alone(home).args(["settings", "get", key]).output().unwrap();
                String::from_utf8(said.stdout).unwrap()
            };
            (
                get("recent_citations"),
                words_kept(&home.config().join(PICKER_PROFILE), "Invented"),
            )
        },
    };
    let [before, after] = ["", "false"].map(|value| {
        let home = Home::new();
        (save.arrange)(&home);
        if !value.is_empty() {
            assert_eq!(history(value, alone(&home)), Answer::Saved);
        }
        (save.look)(&home)
    });
    assert!(before.1 && !after.1, "{before:?} {after:?}");
    let stops: usize = calls(CRASH)
        .map(|call| save.stops_at(CRASH, call, &before, &after))
        .sum();
    assert!(stops > 3);
}

/// Whether any file below `folder` holds `words`.
fn words_kept(folder: &Path, words: &str) -> bool {
    std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            return words_kept(&path, words);
        }
        std::fs::read(&path).is_ok_and(|bytes| String::from_utf8_lossy(&bytes).contains(words))
    })
}

/// With Citation history off, a command's Undo is named only if the next command can do it.
#[test]
fn an_undo_is_named_only_where_it_works() {
    let home = Home::new();
    assert_eq!(history("false", alone(&home)), Answer::Saved);
    let told = |mut command: Command| {
        let output = command.output().unwrap();
        assert!(output.status.success(), "{output:?}");
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    for (daemon, open) in [(false, false), (true, false), (true, true)] {
        let ibis = || if daemon { home.command() } else { alone(&home) };
        let _daemon = open.then(|| home.daemon());
        let app = open.then(|| {
            let mut app = window(&home, true).unwrap();
            app.call("changes/subscribe", json!({"desktop":true}));
            app
        });
        let undone = |said: &str, command: &[&str]| {
            let id = said.rsplit(' ').next().unwrap().trim();
            assert_eq!(run_with(ibis(), command, id), Answer::Saved, "{said}");
            assert_eq!(text(&home), PAIR);
        };
        // Only an open Ibis holds the words that Undo needs.
        std::fs::write(bib(&home), PAIR).unwrap();
        let said = told(sort(&home, ibis()));
        assert_eq!(said.contains("undo"), open, "{daemon} {said}");
        if open {
            undone(&said, &["bib", "undo", bib(&home).to_str().unwrap()]);
        }
        std::fs::write(bib(&home), PAIR).unwrap();
        let work = home.0.path().join("beacon.json");
        std::fs::write(
            &work,
            r#"{"type":"book","title":"Invented Beacon","author":[{"family":"Vale"}]}"#,
        )
        .unwrap();
        let mut add = ibis();
        add.stdin(std::fs::File::open(work).unwrap())
            .args(["add", "--yes", "--bib"])
            .arg(bib(&home));
        let said = told(add);
        assert_eq!(said.contains("undo"), open, "{daemon} {said}");
        if open {
            undone(&said, &["undo", "--yes"]);
        }
        if let Some(app) = app {
            app.finish();
        }
    }
}

fn run_with(mut command: Command, arguments: &[&str], last: &str) -> Answer {
    command.args(arguments).arg(last);
    run(command)
}

const BACKUP: Save<String> = Save {
    between: None,
    arrange: |home| {
        set_appearance(home, "dark");
        let backup = home.0.path().join("backup.json");
        let mut export = alone(home);
        export.args(["settings", "export"]).arg(&backup);
        assert_eq!(run(export), Answer::Saved);
        set_appearance(home, "light");
        backup.to_str().unwrap().to_owned()
    },
    save: |_, backup, mut command| {
        command.args(["settings", "import", backup]);
        run(command)
    },
    look: |home| {
        let kept = alone(home).args(["settings", "get", "appearance"]).output();
        String::from_utf8(kept.unwrap().stdout).unwrap()
    },
};

#[test]
fn a_backup_put_back() {
    BACKUP.holds();
}

/// The command asks the daemon, and the daemon stops before it answers.
#[test]
fn a_backup_put_back_by_a_daemon_that_stops() {
    needs_strace();
    let [before, after] = ["light", "dark"].map(|value| {
        let home = Home::new();
        set_appearance(&home, value);
        (BACKUP.look)(&home)
    });
    // It flushes the kept copy, its folder, the settings and their folder.
    for step in 1..=4 {
        assert!(BACKUP.stopped_with((CRASH, "fsync"), step, &before, &after, true));
    }
}

#[test]
fn a_batch_stopped_between_pdfs_names_the_copies_on_restart() {
    needs_strace();
    for call in ["renameat2", "link", "linkat"] {
        for step in 1.. {
            let home = Home::new();
            choose(&home);
            let incoming = home.0.path().join("incoming");
            std::fs::create_dir(&incoming).unwrap();
            let import = incoming.join("papers.bib");
            let mut entries = String::new();
            for name in ["Reef", "Harbor"] {
                let paper = ibis_sources::pdf::invented::invented_pdf(&[name], None);
                std::fs::write(incoming.join(format!("{name}.pdf")), paper).unwrap();
                entries.push_str(&format!(
                    "@book{{{name},title={{Invented {name}}},file={{{name}.pdf}}}}\n"
                ));
            }
            std::fs::write(&import, entries).unwrap();
            let intake = json!({"action":"read-intake","paths":[import],"text":""});
            let answer = change(&home, stopping(&home, (CRASH, call), step), &intake);
            if answer == Answer::Saved {
                break;
            }
            assert_eq!(answer, Answer::Gone);
            let folder = home.0.path().join("PDFs");
            if !folder.is_dir() || std::fs::read_dir(&folder).unwrap().count() != 1 {
                continue;
            }
            assert_eq!(text(&home), BIB);
            let mut desktop = PrivateEngine::start(&home);
            desktop.call("changes/subscribe", json!({"desktop":true}));
            let mut said = String::new();
            while !(said.contains("Reef.pdf") && said.contains("Harbor.pdf")) {
                said = read_response_frame(&mut desktop.output).unwrap().unwrap().to_string();
            }
            desktop.close();
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
            assert_eq!(change(&home, alone(&home), &intake), Answer::Saved);
            assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
            let saved = text(&home);
            assert!(saved.contains("Reef.pdf") && saved.contains("Harbor.pdf"));
            return;
        }
    }
    panic!("no stop between PDF placements");
}

#[test]
fn a_drive_without_exclusive_rename_keeps_the_paper() {
    needs_strace();
    let home = Home::new();
    let before = "@book{lake,title={Invented Lake},file={paper.pdf}}\n";
    let paper = home.0.path().join("paper.pdf");
    std::fs::write(&paper, "invented").unwrap();
    std::fs::write(bib(&home), before).unwrap();
    let output = apart(&home, Path::new("strace"))
        .args([
            "-f",
            "-qq",
            "-etrace=renameat2",
            "-einject=renameat2:error=EINVAL",
            IBIS,
        ])
        .args(["--json", "bib", "fix", "--rename-files", "--yes"])
        .arg(bib(&home))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        said.contains("no-safe-rename"),
        "{said} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(text(&home), before);
    assert_eq!(std::fs::read_to_string(paper).unwrap(), "invented");
}
