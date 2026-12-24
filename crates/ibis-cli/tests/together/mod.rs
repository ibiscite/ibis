//! Several people and programs use one library at once, and nobody loses work.
//!
//! Each person has windows on the same library and adds, corrects and trashes
//! references of their own. Two of them share the background process, which is
//! killed again and again. The others have an engine to themselves. Meanwhile
//! someone chooses one library file after the other, and another program
//! writes those files. What Ibis said it saved is there afterwards, what it
//! refused is not, and nothing is there twice.
use super::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// How many changes each person makes.
const CHANGES: usize = 60;

/// The references of one person: the title of each, and whether it is in the Trash.
type Kept = BTreeMap<String, bool>;

struct Person<'a> {
    home: &'a Home,
    name: usize,
    mode: &'a str,
    window: PrivateEngine,
    kept: Kept,
}

impl<'a> Person<'a> {
    fn new(home: &'a Home, name: usize, mode: &'a str) -> Self {
        let window = open(home, mode);
        Self {
            home,
            name,
            mode,
            window,
            kept: Kept::new(),
        }
    }

    /// One change after another, each to a reference as the window shows it then.
    fn work(mut self) -> Kept {
        for number in 0..CHANGES {
            let title = format!("Invented {} of {}", ["Reed", "Tide", "Lamp"][number % 3], self.name);
            let fresh = format!("{title}, {number}");
            let mine = self.kept.keys().nth(number % self.kept.len().max(1)).cloned();
            let mut after = self.kept.clone();
            let change = match mine.filter(|_| number % 3 > 0) {
                None => {
                    after.insert(fresh.clone(), false);
                    json!({"action":"save","draft":draft(None, &fresh)})
                }
                Some(old) => {
                    let trashed = after[&old];
                    let Some(row) = self.row(&old, trashed) else {
                        panic!("{old} is gone from {:?}", self.kept)
                    };
                    if trashed {
                        after.insert(old, false);
                        json!({"action":"restore","items":[row]})
                    } else if number % 2 == 0 {
                        after.insert(old, true);
                        json!({"action":"trash","items":[row]})
                    } else {
                        after.remove(&old);
                        after.insert(fresh.clone(), false);
                        json!({"action":"save","draft":draft(Some(row), &fresh)})
                    }
                }
            };
            match self.change(&change) {
                Some(true) => self.kept = after,
                Some(false) => {}
                // Nobody heard whether it was saved, so either is right.
                None => {
                    self.window = open(self.home, self.mode);
                    let now = self.shown();
                    assert!(now == self.kept || now == after, "half of {change} is there: {now:?}");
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
                return Some(done["result"]["outcome"] == "library-changed");
            }
            frame = read_response_frame(&mut self.window.output).ok()??;
        }
    }

    fn row(&mut self, title: &str, trash: bool) -> Option<Value> {
        let rows = self.rows(trash);
        let row = rows.iter().find(|row| row["title"] == title)?;
        Some(json!({"item":row["item"],"revision":row["revision"]}))
    }

    /// This person's references, in or out of the Trash.
    fn rows(&mut self, trash: bool) -> Vec<Value> {
        loop {
            let query = json!({"query":format!("of {}", self.name),"trash":trash,"offset":0});
            let params = json!({"language":"en-US","query":query});
            if let Some(reply) = ask(&mut self.window, "home/browse", &params) {
                let Some(rows) = reply["result"]["rows"].as_array() else {
                    panic!("{reply}")
                };
                let of = format!(" of {},", self.name);
                let mine = rows.iter().filter(|row| row["title"].as_str().unwrap().contains(&of));
                return mine.cloned().collect();
            }
            self.window = open(self.home, self.mode);
        }
    }

    fn shown(&mut self) -> Kept {
        let mut shown = Kept::new();
        for trash in [false, true] {
            for row in self.rows(trash) {
                let title = row["title"].as_str().unwrap().to_owned();
                assert_eq!(shown.insert(title.clone(), trash), None, "{title} is there twice");
            }
        }
        shown
    }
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

fn draft(original: Option<Value>, title: &str) -> Value {
    json!({"original":original,"item_type":"book",
        "people":[{"origin":null,"role":"author","name":{"kind":"person","family":"Vale","given":"Ada"}}],
        "values":[{"id":"title","value":title},{"id":"issued","value":"2026"}]})
}

#[test]
fn people_and_programs_at_once_keep_each_others_work() {
    let home = Home::new();
    let files = ["one.bib", "two.bib"].map(|name| home.0.path().join(name));
    let write = |turn: usize| {
        let entry = |key| format!("@book{{file{key},title={{Written {turn}}},author={{Fen, Rui}},year={{2025}}}}\n");
        let text: String = (0..turn % 7).map(entry).collect();
        std::fs::write(&files[turn % 2], text).unwrap();
    };
    write(1);
    write(2);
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
        scope.spawn(|| {
            let mut window = open(&home, "__picker_stdio");
            for turn in 0.. {
                if done.load(Relaxed) {
                    return;
                }
                write(turn + turn / 2);
                let choice = json!({"operation":"choose-file","file":files[turn / 2 % 2]});
                ask(&mut window, "settings/change", &choice).unwrap();
                ask(&mut window, "home/overview", &json!({"language":"en-US"})).unwrap();
                std::thread::sleep(Duration::from_millis(30));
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
                        let home = &home;
                        move || Person::new(home, name, mode).work()
                    }),
                )
            })
            .collect();
        let kept: Vec<_> = people
            .into_iter()
            .map(|(name, mode, work)| (name, mode, work.join()))
            .collect();
        done.store(true, Relaxed);
        kept
    });
    for (name, _, kept) in kept {
        let kept = kept.unwrap_or_else(|_| panic!("person {name} stopped"));
        assert_eq!(Person::new(&home, name, "__picker_stdio").shown(), kept);
    }
}
