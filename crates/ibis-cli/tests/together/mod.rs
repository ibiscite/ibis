//! Several people use one library file at once, and nobody loses work.
//!
//! Each person has windows on the same `.bib` file, adds references of their
//! own and takes some back with Undo. Two of them share the background
//! process, which is killed again and again. The others have an engine to
//! themselves. What Ibis said it saved is in the file afterwards, what it
//! refused is not, and nothing is there twice.
use super::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// How many changes each person makes.
const CHANGES: usize = 60;

/// The titles of one person's references.
type Kept = BTreeSet<String>;

struct Person<'a> {
    home: &'a Home,
    file: &'a Path,
    name: usize,
    mode: &'a str,
    window: PrivateEngine,
    kept: Kept,
    /// The Undo of this person's last change.
    own: Value,
}

impl<'a> Person<'a> {
    fn new(home: &'a Home, file: &'a Path, name: usize, mode: &'a str) -> Self {
        let window = open(home, mode);
        Self {
            home,
            file,
            name,
            mode,
            window,
            kept: Kept::new(),
            own: Value::Null,
        }
    }

    /// One change after another. Every third one takes the last back.
    fn work(mut self) -> Kept {
        let mut last = None;
        for number in 0..CHANGES {
            let mut after = self.kept.clone();
            let undo = if number % 3 == 2 { self.undo() } else { None };
            let (change, added) = match undo.zip(last.take()) {
                Some((undo, title)) => {
                    after.remove(&title);
                    (json!({"action":"undo","change":undo}), None)
                }
                None => {
                    let title = format!(
                        "Invented {} of {}, {number}",
                        ["Reed", "Tide", "Lamp"][number % 3],
                        self.name
                    );
                    after.insert(title.clone());
                    (json!({"action":"save","draft":draft(&title)}), Some(title))
                }
            };
            match self.change(&change) {
                Some(true) => {
                    self.kept = after;
                    last = added;
                }
                Some(false) => {}
                // Nobody heard whether it was saved, so either is right.
                None => {
                    self.window = open(self.home, self.mode);
                    let now = shown(self.file, self.name);
                    let differs: Vec<_> = now.symmetric_difference(&self.kept).collect();
                    assert!(
                        now == self.kept || now == after,
                        "after {change}, the file differs from what was said in {differs:?}"
                    );
                    self.kept = now;
                }
            }
        }
        self.kept
    }

    /// Whether the change was saved, or nothing when Ibis ended before it said so.
    fn change(&mut self, change: &Value) -> Option<bool> {
        let work = json!({"action":"library-change","change":change});
        let mut frame = ask(&mut self.window, "home/start", &json!({"language":"en-US","work":work}))?;
        let id = frame["result"]["id"].clone();
        loop {
            assert!(!frame["error"].is_object(), "{frame}");
            let job = [&frame["result"], &frame["params"]["event"]["job"]];
            if let Some(done) = job.into_iter().find(|job| job["id"] == id && job["running"] == false) {
                self.own = done["result"]["undo"]["change"].clone();
                return Some(done["result"]["outcome"] == "library-changed");
            }
            frame = read_response_frame(&mut self.window.output).ok()??;
        }
    }

    /// The change this window offers to take back. Windows that share the background
    /// process also share its last change, which can be the other person's.
    fn undo(&mut self) -> Option<Value> {
        let browse = json!({"language":"en-US","query":{"query":"","offset":0}});
        let Some(reply) = ask(&mut self.window, "home/browse", &browse) else {
            self.window = open(self.home, self.mode);
            return None;
        };
        (reply["result"]["undo"].get("change"))
            .filter(|offered| **offered == self.own)
            .cloned()
    }
}

/// One person's references in the file itself.
fn shown(file: &Path, name: usize) -> Kept {
    let text = std::fs::read_to_string(file).unwrap();
    let of = format!(" of {name}, ");
    let mut shown = Kept::new();
    for (start, _) in text.match_indices("Invented ") {
        let title = text[start..].split('}').next().unwrap();
        if title.contains(&of) {
            assert!(shown.insert(title.to_owned()), "{title} is there twice");
        }
    }
    shown
}

/// Opens a window, again and again while the background process is away.
fn open(home: &Home, mode: &str) -> PrivateEngine {
    wait_for("a window to open", READINESS_TIMEOUT, || {
        let mut window = PrivateEngine::spawn(home.command().arg(mode).stderr(Stdio::null()));
        match ask(&mut window, "changes/subscribe", &json!({})) {
            Some(_) => Ok(window),
            None => Err("it ended"),
        }
    })
    .unwrap()
}

/// The reply, or nothing when the engine ended before it.
fn ask(window: &mut PrivateEngine, method: &str, params: &Value) -> Option<Value> {
    let id = window.next;
    window.next += 1;
    let ask = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    write_frame(&mut window.input, &ask).ok()?;
    loop {
        let frame = read_response_frame(&mut window.output).ok()??;
        if frame["id"] == id {
            return Some(frame);
        }
    }
}

fn draft(title: &str) -> Value {
    json!({"item_type":"book",
        "people":[{"role":"author","name":{"kind":"person","family":"Vale","given":"Ada"}}],
        "values":[{"id":"title","value":title},{"id":"issued","value":"2026"}]})
}

#[test]
fn people_at_once_keep_each_others_work() {
    let home = Home::new();
    let file = home.library();
    let chosen = json!({"operation":"choose-file","file":file});
    ask(&mut open(&home, "__picker_stdio"), "settings/change", &chosen).unwrap();
    let done = AtomicBool::new(false);
    let kept = std::thread::scope(|scope| {
        scope.spawn(|| {
            for turn in 0_u64.. {
                let mut daemon = Process(spawn_copy(home.command().arg("daemon").stderr(Stdio::null())));
                let ended = std::time::Instant::now() + Duration::from_millis(400 + turn * 370 % 900);
                while std::time::Instant::now() < ended {
                    if done.load(Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                daemon.0.kill().unwrap();
            }
        });
        let people = ["__picker_stdio", "__picker_daemon", "__picker_stdio", "__picker_daemon"];
        let people: Vec<_> = (0..)
            .zip(people)
            .map(|(name, mode)| {
                (
                    name,
                    mode,
                    scope.spawn({
                        let (home, file) = (&home, &file);
                        move || Person::new(home, file, name, mode).work()
                    }),
                )
            })
            .collect();
        let kept: Vec<_> = people.into_iter().map(|(name, _, work)| (name, work.join())).collect();
        done.store(true, Relaxed);
        kept
    });
    for (name, kept) in kept {
        let kept = kept.unwrap_or_else(|_| panic!("person {name} stopped"));
        assert_eq!(shown(&file, name), kept);
    }
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Invented Lantern"), "what was there first stays");
}
