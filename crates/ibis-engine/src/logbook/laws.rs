//! The same change, stops and Undo in each kind of document.
use super::*;
use State::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Barrier;

trait Rig {
    const COUNT: usize = 1;
    const MARKED: bool = true;
    fn arrange(dir: &Path, i: usize) -> Site;
}

// The expected contents come from the fixture, never from Carrier::look.
struct Site {
    path: PathBuf,
    step: Step,
    old: String,
    first: String,
    second: String,
    read: fn(&Path) -> String,
    save: fn(&Path, &str),
}
impl Site {
    fn all(&self) -> String {
        (self.read)(&self.path)
    }
    fn put(&self, text: &str) {
        (self.save)(&self.path, text);
    }
    fn added(&self) -> String {
        self.old.clone() + &self.first + &self.second
    }
    fn edit(&self) {
        self.put(&self.all().replace("Lake", "Sea"));
    }
    fn elsewhere(&self) {
        self.put(&("% Note\n".to_owned() + &self.all()));
    }
}

struct Bib;
impl Rig for Bib {
    fn arrange(dir: &Path, _: usize) -> Site {
        let path = dir.join("paper.bib");
        let old = "@book{old,title={Hill}}\n";
        let entries = [("a0", "Lake"), ("b0", "Bay")].map(|(k, v)| (k.into(), format!("@book{{{k},title={{{v}}}}}")));
        let file = ibis_sources::bibtex_edit::BibFile::read(old).unwrap();
        let step = bib::adding(&path, &file, &entries).unwrap();
        fs::write(&path, old).unwrap();
        Site {
            path,
            step,
            old: old.into(),
            first: format!("\n{}", entries[0].1),
            second: format!("\n\n{}\n", entries[1].1),
            read: |p| fs::read_to_string(p).unwrap(),
            save: |p, s| fs::write(p, s).unwrap(),
        }
    }
}

struct Invented<const N: usize = 1, const SHOW: bool = true>;
#[derive(Default)]
struct Page {
    words: String,
    mark: Option<Fingerprint>,
    show: bool,
}

type Hook = (PathBuf, &'static str, fn(&Path));
thread_local! {
    static PAGES: RefCell<HashMap<PathBuf, Page>> = RefCell::default();
    static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
}
fn page<T>(path: &Path, f: impl FnOnce(&mut Page) -> T) -> T {
    PAGES.with_borrow_mut(|pages| f(pages.entry(path.into()).or_default()))
}
impl<const N: usize, const SHOW: bool> Rig for Invented<N, SHOW> {
    const COUNT: usize = N;
    const MARKED: bool = SHOW;

    fn arrange(dir: &Path, i: usize) -> Site {
        let path = dir.join(format!("page{i}"));
        let old = "old Hill\n";
        page(&path, |p| (p.words, p.show) = (old.into(), SHOW));
        let first = format!("a{i} Lake\n");
        let second = format!("b{i} Bay\n");
        let edits = [&first, &second].map(|s| Edit {
            spot: s.split_once(' ').unwrap().0.into(),
            before: None,
            after: Some(Text {
                print: Fingerprint::of_bytes(s.as_bytes()),
                text: Some(s.clone()),
            }),
            needs: if i == 1 { vec![(0, 0)] } else { vec![] },
        });
        let step = Step {
            document: Document::Invented { path: path.clone() },
            edits: edits.into(),
            mark: Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes()),
        };
        Site {
            path,
            step,
            old: old.into(),
            first,
            second,
            read: |path| page(path, |p| p.words.clone()),
            save: |path, s| page(path, |p| (p.words, p.mark) = (s.into(), None)),
        }
    }
}
struct Memory<'a>(&'a Path);
impl Page {
    fn now(&self, edit: &Edit) -> Now {
        let key = format!("{} ", edit.spot);
        match self.words.split_inclusive('\n').find(|s| s.starts_with(&key)) {
            None => Now::Before,
            Some(s) if Some(s) == edit.after.as_ref().unwrap().text.as_deref() => Now::After,
            _ => Now::Changed,
        }
    }
}
impl Carrier for Memory<'_> {
    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        Ok(page(self.0, |p| Seen {
            now: step.edits.iter().map(|e| p.now(e)).collect(),
            marked: p.mark.as_ref() == Some(&step.mark),
        }))
    }
    fn used(&self, going: &[&str]) -> Result<Vec<String>, WriteError> {
        page(self.0, |p| {
            if p.words.contains("unreadable") {
                return Err(WriteProblem::Unreadable.into());
            }
            let used = going.iter().filter(|s| p.words.contains(&format!("use {s}\n")));
            Ok(used.map(|s| s.to_string()).collect())
        })
    }
    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError> {
        check()?;
        page(self.0, |p| {
            for m in &order.moves {
                if p.now(m.edit) != if m.back { Now::After } else { Now::Before } {
                    return Err(WriteProblem::Changed.into());
                }
            }
            for m in &order.moves {
                let text = m.edit.after.as_ref().unwrap().text.as_ref().unwrap();
                if m.back {
                    p.words = p.words.replace(text, "");
                } else {
                    p.words.push_str(text);
                }
            }
            p.mark = p.show.then(|| order.mark.clone());
            Ok(())
        })
    }
}

struct Watch<'a>(&'a Path, Box<dyn Carrier + 'a>);
pub(super) fn carrier(path: &Path) -> Box<dyn Carrier + '_> {
    Box::new(Watch(path, Box::new(Memory(path))))
}
impl Watch<'_> {
    fn at(&self, event: &str) {
        HOOK.with_borrow(|hook| {
            if let Some((path, _, act)) = hook.as_ref().filter(|(p, e, _)| p == self.0 && *e == event) {
                act(path);
            }
        });
    }
}
impl Carrier for Watch<'_> {
    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        self.at("look");
        let seen = self.1.look(step);
        self.at("looked");
        seen
    }
    fn used(&self, going: &[&str]) -> Result<Vec<String>, WriteError> {
        self.at("used");
        let used = self.1.used(going);
        self.at("asked");
        used
    }
    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError> {
        self.at("carry");
        let done = self.1.carry_out(order, &|| {
            self.at("check");
            let result = check();
            self.at("checked");
            result
        });
        self.at("carried");
        done
    }
}

struct Trial {
    _dir: tempfile::TempDir,
    files: Proposals,
    book: Logbook,
    sites: Vec<Site>,
}
fn trial<R: Rig>() -> Trial {
    let dir = crate::test_support::scratch().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let files = Proposals::beside(&root.join("settings.json"));
    let sites = (0..R::COUNT).map(|i| R::arrange(&root, i)).collect();
    Trial {
        _dir: dir,
        book: files.logbook(),
        files,
        sites,
    }
}
fn made<R: Rig>() -> (Trial, Fingerprint) {
    let t = trial::<R>();
    let id = t.make();
    (t, id)
}
fn stop(_: &Path) {
    resume_unwind(Box::new(()))
}
fn stopped<T>(f: impl FnOnce() -> T) {
    let Err(err) = catch_unwind(AssertUnwindSafe(f)) else {
        unreachable!("stop not reached")
    };
    HOOK.set(None);
    if !err.is::<()>() {
        resume_unwind(err);
    }
}
impl Trial {
    fn change(&self) -> Change {
        Change {
            proposed_by: None,
            yes: Fingerprint::of_bytes(b"shown"),
            steps: self.sites.iter().map(|s| s.step.clone()).collect(),
        }
    }
    fn make(&self) -> Fingerprint {
        let last = std::cell::Cell::new(None);
        let check = || {
            let (id, path, open) = self.book.places().pop().unwrap();
            let record = self.book.record(&id).unwrap();
            assert_eq!(record.change, self.change(), "plan at check {path:?}");
            let at = record.states.iter().position(|s| s.0 == Started).unwrap();
            assert!(open, "closed before write {path:?}");
            assert!(
                last.replace(Some(at)).is_none_or(|i| i < at),
                "repeated step {at} at {path:?}"
            );
            let s = &self.sites[at];
            assert_eq!(s.all(), s.old, "already written at check {path:?}");
            Ok(())
        };
        let lock = self.files.lock().unwrap();
        self.book.make(&lock, self.change(), &check).unwrap()
    }
    fn undo(&self, id: &Fingerprint) -> Result<Vec<String>, WriteError> {
        let lock = self.files.lock().unwrap();
        self.files.logbook().undo(&lock, id, &Default::default())
    }
    fn states(&self, id: &Fingerprint) -> Vec<State> {
        self.book.record(id).unwrap().states.into_iter().map(|s| s.0).collect()
    }
    fn twice(&self) {
        drop(self.files.lock().unwrap());
        drop(self.files.lock().unwrap());
    }
    fn news(&self) -> String {
        self.files.interrupted(Default::default()).unwrap_or_default()
    }
    fn hook(&self, i: usize, event: &'static str, act: fn(&Path)) {
        HOOK.set(Some((self.sites[i].path.clone(), event, act)));
    }
}

// A real Bib has no hook inside make or Undo. Stop at the same calls by hand.
fn through_bib(t: &Trial, undo: Option<&Fingerprint>) {
    let _lock = t.files.lock().unwrap();
    let s = &t.sites[0];
    let c = Watch(&s.path, s.step.document.carrier());
    c.look(&s.step).unwrap();
    let permit = if let Some(id) = undo {
        c.used(&["a0", "b0"]).unwrap();
        let open = t.book.dir.join(format!("{OPEN}{}", id.as_str()));
        fs::rename(t.book.place(id), open).unwrap();
        t.book.add(id, &Line::Undoing(true), true).unwrap();
        permit(id, 0, true)
    } else {
        t.book.start(&t.book.begin(t.change()).unwrap(), 0).unwrap()
    };
    let mut order = s.step.order(&permit);
    order.moves.iter_mut().for_each(|m| m.back = permit.back);
    c.carry_out(&order, &|| permit.check()).unwrap();
}
fn stops<R: Rig>(back: bool) {
    let events = [
        "look", "looked", "used", "asked", "carry", "check", "checked", "carried",
    ];
    for event in events {
        if !back && matches!(event, "used" | "asked") {
            continue;
        }
        for at in 0..R::COUNT {
            let t = trial::<R>();
            let undo = back.then(|| t.make());
            let place = &t.sites[at].path;
            let why = format!("Undo={back} {place:?} {event}");
            t.hook(at, event, stop);
            stopped(|| {
                if matches!(t.sites[0].step.document, Document::Bib { .. }) {
                    through_bib(&t, undo.as_ref());
                } else if let Some(id) = undo {
                    t.undo(&id).unwrap();
                } else {
                    t.make();
                }
            });
            let writing = !matches!(event, "look" | "looked" | "used" | "asked");
            let mut states = vec![];
            let mut expected = vec![];
            for (i, s) in t.sites.iter().enumerate() {
                let earlier = if back { i > at } else { i < at };
                let moved = writing && (earlier || (i == at && event == "carried"));
                expected.push(if moved != back { s.added() } else { s.old.clone() });
                states.push(match (back, moved) {
                    (true, true) => TakenBack,
                    (false, false) => NotDone,
                    (false, true) if i == at && !R::MARKED => Unknown,
                    _ => Done,
                });
            }
            for start in 0..=2 {
                if start == 2 && states.contains(&Unknown) {
                    let news = t.news();
                    assert!(news.contains("a0, b0"), "name a0 and b0 {why}, got {news:?}");
                } else if start > 0 {
                    drop(t.files.lock().unwrap());
                }
                let all: Vec<_> = t.sites.iter().map(Site::all).collect();
                assert_eq!(all, expected, "no replay {why} start {start}");
                if start > 0 && (back || writing) {
                    let (id, _, open) = t.book.places().pop().unwrap();
                    assert!(!open, "still open {why}");
                    assert_eq!(t.states(&id), states, "claims {why} start {start}");
                }
            }
        }
    }
}
fn check<R: Rig>() {
    stops::<R>(false);
    stops::<R>(true);
    let (t, id) = made::<R>();
    let s = &t.sites[0];
    s.edit();
    s.elsewhere();
    let left = s.all().replace(&s.second, "");
    assert_eq!(t.undo(&id).unwrap(), ["a0"], "name changed spot {:?}", s.path);
    assert_eq!(s.all(), left, "keep both edits {:?}", s.path);
    assert!(t.undo(&id).is_err(), "second Undo {:?}", s.path);

    let t = trial::<R>();
    let s = t.sites.last().unwrap();
    s.put(&s.added().replace("Lake", "Sea"));
    let all = || t.sites.iter().map(Site::all).collect::<Vec<_>>();
    let before = all();
    assert!(t.book.make(&t.files.lock().unwrap(), t.change(), &|| Ok(())).is_err());
    assert_eq!(all(), before, "changed before start {:?}", s.path);

    // The document compares for itself: a spot can change after every look.
    for back in [false, true] {
        let permit = permit(&s.step.mark, 0, back);
        let mut order = s.step.order(&permit);
        order.moves.iter_mut().for_each(|m| m.back = back);
        let done = s.step.document.carrier().carry_out(&order, &|| Ok(()));
        assert!(done.is_err(), "wrote over a changed spot, back={back} {:?}", s.path);
        assert_eq!(all(), before, "changed before writing, back={back} {:?}", s.path);
    }
}

#[test]
fn documents() {
    check::<Bib>();
    check::<Invented>();
    check::<Invented<3>>();
    check::<Invented<1, false>>();
}

// Undo replaces the record at the end. Keep the lines before that happens.
fn cuts(torn: bool) {
    let (t, id) = made::<Bib>();
    let s = &t.sites[0];
    through_bib(&t, Some(&id));
    let open = t.book.place(&id);
    assert_eq!(s.all(), s.old, "before cutting Undo {open:?}");
    let turning = fs::read(&open).unwrap().len();
    t.book.add(&id, &said(0, TakenBack), false).unwrap();
    let bytes = fs::read(&open).unwrap();
    let head = bytes.iter().position(|b| *b == b'\n').unwrap();
    let partial = turning + 2..bytes.len() - 1;
    for n in (0..=bytes.len()).filter(|n| {
        if torn {
            partial.contains(n)
        } else {
            *n + 1 >= head || n % 32 == 0
        }
    }) {
        let back = n > turning;
        let words = if back { s.old.clone() } else { s.added() };
        s.put(&words);
        fs::write(&open, &bytes[..n]).unwrap();
        let why = format!("{open:?} byte {n}");
        if n < head {
            let news = t.news();
            assert!(news.contains(id.as_str()), "name damage {why}, got {news:?}");
            fs::remove_file(open.with_extension("invalid")).unwrap();
        } else {
            drop(t.files.lock().unwrap());
        }
        drop(t.files.lock().unwrap());
        assert_eq!(s.all(), words, "no replay {why}");
        if n >= head {
            if torn || !partial.contains(&n) {
                assert_eq!(t.states(&id), [if back { TakenBack } else { Done }], "claims {why}");
            }
            fs::remove_file(t.book.place(&id)).unwrap();
        }
    }
}
#[test]
fn every_record_prefix() {
    cuts(false);
}
#[test]
#[ignore = "breaks: a torn step in Undo turns TakenBack into NotDone"]
fn a_torn_line_remembers_which_way_the_edit_went() {
    cuts(true);
}

#[test]
fn a_late_change_spares_independent_steps() {
    let t = trial::<Invented<3>>();
    t.hook(0, "checked", |path| page(path, |p| p.words.push_str("a0 Sea\n")));
    let id = t.make();
    assert_eq!(t.states(&id), [Unknown, NotDone, Done], "changed a0 at check");
    let s = &t.sites;
    assert_eq!(s[0].all(), "old Hill\na0 Sea\n", "a0 changed after check");
    assert_eq!(s[1].all(), s[1].old, "a1 needs a0");
    assert_eq!(s[2].all(), s[2].added(), "a2 is independent");
}

#[test]
fn undo_keeps_what_is_used() {
    let (t, id) = made::<Bib>();
    let s = &t.sites[0];
    s.put(&(s.added() + "@book{child,crossref={a0}}\n"));
    let left = s.all().replace(&s.second, "\n");
    assert_eq!(t.undo(&id).unwrap(), ["a0"]);
    assert_eq!(s.all(), left, "child needs a0");
}

#[test]
fn one_writer_and_no_late_answer() {
    let t = trial::<Bib>();
    let gate = Barrier::new(2);
    let begin = || {
        gate.wait();
        t.book.begin(t.change())
    };
    let id = std::thread::scope(|s| {
        let other = s.spawn(begin);
        let mut won = [begin(), other.join().unwrap()].into_iter().flatten();
        let id = won.next().unwrap();
        assert!(won.next().is_none(), "two writers of paper.bib");
        id
    });
    let mut p = t.book.start(&id, 0).unwrap();
    p.until = 0;
    let s = &t.sites[0];
    let c = s.step.document.carrier();
    assert!(c.carry_out(&s.step.order(&p), &|| p.check()).is_err(), "late write");
    t.book.ended(&p, Done).unwrap();
    assert_eq!(t.states(&id), [Started], "late Done");
    t.twice();
    assert!(t.book.ended(&p, Done).is_err());
    assert_eq!(t.states(&id), [NotDone]);
    assert_eq!(s.all(), s.old);
}
#[test]
#[ignore = "breaks: ended accepts a permit for a planned step that never started"]
fn a_foreign_permit_has_no_say() {
    let t = trial::<Bib>();
    let id = t.book.begin(t.change()).unwrap();
    let _ = t.book.ended(&permit(&id, 0, true), Done);
    assert_eq!(t.states(&id), [Planned], "Undo permit during make");
}
#[test]
#[ignore = "breaks: make calls their equal entries Done and Undo removes them"]
fn equal_words_at_the_last_check_are_not_ours() {
    let t = trial::<Bib>();
    let s = &t.sites[0];
    let theirs = "% Note\n".to_owned() + &s.added();
    let check = || {
        s.put(&theirs);
        Ok(())
    };
    let _ = t.book.make(&t.files.lock().unwrap(), t.change(), &check);
    let offered = t.book.undoable();
    for (id, _) in &offered {
        let _ = t.undo(id);
    }
    assert_eq!((s.all(), offered.len()), (theirs, 0), "same entries at check");
}
#[test]
#[ignore = "breaks: Undo calls an untouched step TakenBack and drops its words"]
fn an_unreadable_user_leaves_the_whole_step() {
    let (t, id) = made::<Invented<3>>();
    let s = &t.sites[1];
    s.put(&(s.all() + "unreadable\n"));
    assert_eq!(t.undo(&id).unwrap(), ["a0", "a1", "b1"]);
    let r = t.book.record(&id).unwrap();
    assert_ne!(r.states[1].0, TakenBack, "a1 and b1 still in use");
    assert!(r.change.steps[1].edits.iter().all(Edit::has_way_back), "{r:?}");
}
#[test]
#[ignore = "breaks: settle calls someone else's words TakenBack"]
fn a_change_during_undo_is_not_a_reversal() {
    let (t, id) = made::<Invented>();
    t.hook(0, "carry", stop);
    stopped(|| t.undo(&id));
    let s = &t.sites[0];
    s.put("old Hill\na0 Sea\n");
    t.twice();
    assert_ne!(t.states(&id), [TakenBack], "changed a0 at stop");
}
#[test]
#[ignore = "breaks: one used spot makes settle call the whole step Done"]
fn a_kept_spot_does_not_hide_a_reversal() {
    let (t, id) = made::<Invented>();
    let s = &t.sites[0];
    s.put(&(s.all() + "use a0\n"));
    t.hook(0, "carried", stop);
    stopped(|| t.undo(&id));
    t.twice();
    assert_ne!(t.states(&id), [Done], "b0 gone, found {:?}", s.all());
}
#[test]
#[ignore = "breaks: failed Undo with a changed spot reads TakenBack"]
fn failed_undo_cannot_claim_success() {
    let (t, id) = made::<Invented>();
    t.hook(0, "check", |path| page(path, |p| p.words = "old Hill\na0 Sea\n".into()));
    let _ = t.undo(&id);
    assert_ne!(t.states(&id), [TakenBack], "changed a0 at check");
}
#[test]
#[ignore = "breaks: undoable silently skips a damaged closed record"]
fn closed_damage_is_named() {
    let (t, id) = made::<Bib>();
    fs::write(t.book.place(&id), b"{").unwrap();
    let _ = t.book.undoable();
    assert!(t.news().contains(id.as_str()), "missing warning for {id:?}");
}
#[test]
#[ignore = "breaks: the record forgets which spot stayed and why"]
fn the_record_names_what_undo_left() {
    let (t, id) = made::<Bib>();
    t.sites[0].edit();
    assert_eq!(t.undo(&id).unwrap(), ["a0"]);
    t.twice();
    let r = serde_json::to_string(&t.book.record(&id).unwrap()).unwrap();
    assert!(r.contains("changed") && r.contains("left"), "a0 left changed, got {r}");
}
#[test]
#[ignore = "settings do not yet remember that a logbook was begun"]
fn a_missing_logbook_is_unknown() {
    let (t, _) = made::<Bib>();
    fs::remove_dir_all(&t.book.dir).unwrap();
    assert!(!t.news().is_empty(), "no warning after removing logbook");
}
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
#[ignore = "breaks: the other save stays under a temporary name and settle says Done"]
fn a_stop_between_trades_keeps_the_other_save() {
    let t = trial::<Bib>();
    let s = &t.sites[0];
    let id = t.book.begin(t.change()).unwrap();
    t.book.start(&id, 0).unwrap();
    let file = AtomicFile::new(&s.path, s.added().as_bytes()).unwrap();
    let staged = file.stored().unwrap();
    let theirs = "% Note\n".to_owned() + &s.old;
    let same = |path: &Path| {
        if path != s.path {
            assert_eq!(fs::read_to_string(path).unwrap(), theirs);
            stop(path);
        }
        s.put(&theirs);
        true
    };
    stopped(|| staged.replace_only(same));
    t.twice();
    assert_eq!((s.all(), t.states(&id)), (theirs, vec![NotDone]), "between trades");
}
