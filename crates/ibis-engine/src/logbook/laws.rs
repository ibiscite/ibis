//! The same change, stops and Undo in each kind of document.
use super::*;
use State::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Barrier;

trait Rig {
    const ACTION: &'static str = "invent";
    const COUNT: usize = 1;
    const MARKED: bool = true;
    fn arrange(dir: &Path, i: usize) -> Site;
}

// The expected contents come from the fixture, never from Carrier::look.
struct Site {
    path: PathBuf,
    step: Step,
    old: String,
    written: String,
    back: String,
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
        self.written.clone()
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
            written: format!("{old}\n{}\n\n{}\n", entries[0].1, entries[1].1),
            back: String::new(),
            second: format!("\n\n{}\n", entries[1].1),
            read: |p| fs::read_to_string(p).unwrap(),
            save: |p, s| fs::write(p, s).unwrap(),
        }
    }
}

struct Output;
impl Rig for Output {
    const COUNT: usize = 2;
    fn arrange(dir: &Path, i: usize) -> Site {
        let path = dir.join(format!("set{i}.json"));
        let old = "[]";
        let written = r#"["Lake"]"#;
        fs::write(&path, old).unwrap();
        let step = output::step(&path, Some(old.as_bytes()), written.as_bytes(), i == 0);
        Site {
            path,
            step,
            old: old.into(),
            written: written.into(),
            back: String::new(),
            second: String::new(),
            read: |p| fs::read_to_string(p).unwrap(),
            save: |p, s| fs::write(p, s).unwrap(),
        }
    }
}

struct Latex;
struct Markdown;
struct Typst;

fn paper(path: PathBuf, first: &str, second: &str) -> Site {
    let old = format!("Hill {first} and {second}.\n");
    let written = old.replace("lake", "a0").replace("bay", "b0");
    let keys = [(0, "a0"), (1, "b0")];
    let step = text::step(&path, &old, &written, text::Change::Keys(&keys)).unwrap();
    fs::write(&path, &old).unwrap();
    Site {
        path,
        step,
        old,
        written,
        second: second.replace("bay", "b0"),
        back: second.into(),
        read: |p| fs::read_to_string(p).unwrap(),
        save: |p, s| fs::write(p, s).unwrap(),
    }
}

impl Rig for Latex {
    fn arrange(dir: &Path, _: usize) -> Site {
        paper(dir.join("paper.tex"), r"\cite[Lake]{lake}", r"\cite[Bay]{bay}")
    }
}

impl Rig for Markdown {
    fn arrange(dir: &Path, _: usize) -> Site {
        paper(dir.join("paper.md"), "[@lake, Lake]", "[@bay, Bay]")
    }
}

impl Rig for Typst {
    fn arrange(dir: &Path, _: usize) -> Site {
        paper(dir.join("paper.typ"), "#cite(<lake>, supplement: [Lake])", "@bay")
    }
}

struct Merge;
impl Rig for Merge {
    const COUNT: usize = 3;
    const ACTION: &'static str = "merge";
    fn arrange(dir: &Path, i: usize) -> Site {
        let list = Bib::arrange(dir, 0);
        if i == 0 {
            return list;
        }
        let mut paper = if i == 1 {
            Markdown::arrange(dir, i)
        } else {
            Latex::arrange(dir, i)
        };
        let keys = [(0, "a0"), (1, "b0")];
        paper.step = text::following(
            &paper.path,
            &paper.old,
            &paper.written,
            text::Change::Keys(&keys),
            Some(&list.step),
        )
        .unwrap();
        paper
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
                bytes: None,
                print: Fingerprint::of_bytes(s.as_bytes()),
                text: Some(s.clone()),
            }),
            at: None,
            needs: if i == 1 { vec![(0, 0)] } else { vec![] },
        });
        let step = Step {
            document: Document::Invented { path: path.clone() },
            edits: edits.into(),
            relies: vec![],
            mark: Fingerprint::of_bytes(path.as_os_str().as_encoded_bytes()),
        };
        Site {
            path,
            step,
            old: old.into(),
            written: old.to_owned() + &first + &second,
            back: String::new(),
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
    fn settle(&self, _: &Locked) -> Result<(), WriteError> {
        Ok(())
    }
    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        Ok(page(self.0, |p| Seen {
            now: step.edits.iter().map(|e| p.now(e)).collect(),
            marked: p.mark.as_ref() == Some(&step.mark),
        }))
    }
    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        let of = |text: &str| Fingerprint::of_bytes(text.as_bytes());
        page(self.0, |p| {
            let mut lines = p.words.split_inclusive('\n');
            Ok(match spot {
                "" => Some(of(&p.words)),
                _ => lines.find(|s| s.starts_with(&format!("{spot} "))).map(of),
            })
        })
    }
    fn mark(&self, _: &[Move<'_>]) -> Result<Fingerprint, WriteError> {
        page(self.0, |p| {
            Ok(Fingerprint::of_bytes(format!("back from {}", p.words).as_bytes()))
        })
    }
    fn needed(&self, _: &Proposals, going: &[&Edit]) -> Result<Vec<(usize, Why)>, WriteError> {
        page(self.0, |p| {
            if p.words.contains("unreadable") {
                return Err(WriteProblem::Unreadable.into());
            }
            let used = |edit: &Edit| p.words.contains(&format!("use {}\n", edit.spot));
            let used = going.iter().enumerate().filter(|(_, edit)| used(edit));
            Ok(used.map(|(place, _)| (place, Why::Used("theirs".into()))).collect())
        })
    }
    fn carry_out(&self, order: &Order<'_>, check: &dyn Fn() -> Result<(), WriteError>) -> Result<(), WriteError> {
        check()?;
        let moves = order.moves(&Document::Invented { path: self.0.into() })?;
        page(self.0, |p| {
            for m in moves {
                if p.now(m.edit) != if m.back { Now::After } else { Now::Before } {
                    return Err(WriteProblem::Changed.into());
                }
            }
            for m in moves {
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

/// The disk the record is on. It forgets what it was not told to keep.
pub(super) mod disk {
    use super::*;
    thread_local! {
        static KEPT: RefCell<HashMap<PathBuf, Option<Vec<u8>>>> = RefCell::default();
    }
    pub fn touched(path: &Path) {
        KEPT.with_borrow_mut(|kept| {
            kept.entry(path.into()).or_insert_with(|| fs::read(path).ok());
        });
    }
    pub fn kept(path: &Path) {
        KEPT.with_borrow_mut(|kept| kept.insert(path.into(), fs::read(path).ok()));
    }
    pub fn new() {
        KEPT.take();
    }
    pub fn cut_power() {
        for (path, bytes) in KEPT.take() {
            match bytes {
                Some(bytes) => fs::write(path, bytes).unwrap(),
                None => drop(fs::remove_file(path)),
            }
        }
    }
}

/// Do `act` at the document at `path` each time a carrier comes to `event`.
pub(crate) fn when(path: &Path, event: &'static str, act: fn(&Path)) {
    HOOK.set(Some((path.into(), event, act)));
}

struct Watch<'a>(&'a Path, Box<dyn Carrier + 'a>);
pub(super) fn carrier(path: &Path) -> Box<dyn Carrier + '_> {
    watched(path, Box::new(Memory(path)))
}
pub(super) fn watched<'a>(path: &'a Path, carrier: Box<dyn Carrier + 'a>) -> Box<dyn Carrier + 'a> {
    Box::new(Watch(path, carrier))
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
    fn settle(&self, files: &Locked) -> Result<(), WriteError> {
        self.1.settle(files)
    }
    fn look(&self, step: &Step) -> Result<Seen, WriteError> {
        self.at("look");
        let seen = self.1.look(step);
        self.at("looked");
        seen
    }
    fn print(&self, spot: &str) -> Result<Option<Fingerprint>, WriteError> {
        self.1.print(spot)
    }
    fn mark(&self, moves: &[Move<'_>]) -> Result<Fingerprint, WriteError> {
        self.1.mark(moves)
    }
    fn needed(&self, files: &Proposals, going: &[&Edit]) -> Result<Vec<(usize, Why)>, WriteError> {
        self.at("used");
        let used = self.1.needed(files, going);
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
    action: &'static str,
    _dir: tempfile::TempDir,
    files: Proposals,
    book: Logbook,
    sites: Vec<Site>,
}
fn trial<R: Rig>() -> Trial {
    let dir = crate::test_support::scratch().unwrap();
    let root = dir.path().canonicalize().unwrap();
    disk::new();
    let files = Proposals::beside(&root.join("settings.json"));
    let sites = (0..R::COUNT).map(|i| R::arrange(&root, i)).collect();
    Trial {
        action: R::ACTION,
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
            action: self.action.into(),
            title: "Invent".into(),
            proposed_by: None,
            answers: None,
            yes: Fingerprint::of_bytes(b"shown"),
            renamed: vec![],
            steps: self.sites.iter().map(|s| s.step.clone()).collect(),
        }
    }
    fn make(&self) -> Fingerprint {
        let last = std::cell::Cell::new(None);
        let check = || {
            let (id, path, open) = self.book.places().pop().unwrap();
            let record = self.book.record(&id).unwrap();
            let mut expected = self.change();
            for step in &mut expected.steps {
                if let Document::Output { .. } = step.document {
                    step.edits[0].after.as_mut().unwrap().bytes = None;
                }
            }
            assert_eq!(record.change, expected, "plan at check {path:?}");
            let at = record.states.iter().position(|s| s[0] == Started).unwrap();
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
        self.book.make(&lock, self.change(), &check).unwrap().change
    }
    fn undo(&self, id: &Fingerprint) -> Result<Vec<String>, WriteError> {
        let lock = self.files.lock().unwrap();
        super::tests::stays(self.files.logbook().undo(&lock, id, &Default::default()))
    }
    fn states(&self, id: &Fingerprint) -> Vec<State> {
        self.book.record(id).unwrap().states.iter().map(|s| whole(s)).collect()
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

/// One word for a step, the most doubtful of its edits.
fn whole(states: &[State]) -> State {
    let is = |of: fn(&State) -> bool| states.iter().find(|state| of(state)).cloned();
    let doubt = is(|s| *s == Unknown).or(is(|s| matches!(s, Left(_))));
    doubt.unwrap_or_else(|| {
        assert!(states.iter().all(|s| *s == states[0]), "{states:?}");
        states[0].clone()
    })
}
fn allow(s: &Site, back: bool) -> Permit {
    Permit {
        change: s.step.mark.clone(),
        shown: s.step.shown(0, back),
        step: 0,
        document: s.step.document.clone(),
        back,
        until: u64::MAX,
    }
}
fn all_of<'a>(s: &'a Site, permit: &'a Permit) -> Order<'a> {
    let runs = if permit.back { TakingBack } else { Started };
    s.step.order(permit, &[runs.clone(), runs])
}
fn stops<R: Rig>(back: bool, power: bool) {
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
            let why = format!("Undo={back} power={power} {place:?} {event}");
            t.hook(at, event, stop);
            stopped(|| {
                if let Some(id) = undo {
                    t.undo(&id).unwrap();
                } else {
                    t.make();
                }
            });
            if power {
                disk::cut_power();
            }
            let writing = !matches!(event, "look" | "looked" | "used" | "asked");
            let mut states = vec![];
            let mut expected = vec![];
            for (i, s) in t.sites.iter().enumerate() {
                let earlier = if back { i > at } else { i < at };
                // A merge asks the list only once the manuscripts are back.
                let restored = back && R::ACTION == "merge" && at == 0 && i > 0;
                let moved = restored || writing && (earlier || (i == at && event == "carried"));
                expected.push(if moved != back { s.added() } else { s.old.clone() });
                states.push(match (back, moved) {
                    (_, true) if i == at && !R::MARKED => Unknown,
                    (true, true) => TakenBack,
                    (false, false) => NotDone,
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
    for (back, power) in [(false, false), (false, true), (true, false), (true, true)] {
        stops::<R>(back, power);
    }
    let (t, id) = made::<R>();
    let s = &t.sites[0];
    s.edit();
    s.elsewhere();
    let left = s.all().replace(&s.second, &s.back);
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
        let permit = allow(s, back);
        let done = s
            .step
            .document
            .carrier()
            .unwrap()
            .carry_out(&all_of(s, &permit), &|| Ok(()));
        assert!(done.is_err(), "wrote over a changed spot, back={back} {:?}", s.path);
        assert_eq!(all(), before, "changed before writing, back={back} {:?}", s.path);
    }
}

#[test]
fn documents() {
    for power in [true, false] {
        stops::<Output>(false, power);
    }
    let (t, id) = made::<Output>();
    assert!(!t.book.record(&id).unwrap().undoable());
    check::<Bib>();
    check::<Latex>();
    check::<Markdown>();
    check::<Merge>();
    check::<Typst>();
    check::<Invented>();
    check::<Invented<3>>();
    check::<Invented<1, false>>();
}

#[test]
fn a_stop_after_an_item_may_have_reached_zotero_never_repeats_it() {
    let t = trial::<Bib>();
    let library = ibis_core::contract::LibraryId::new("invented").unwrap();
    let question = Fingerprint::of_bytes(b"asked");
    let step = zotero::step(&library, "VANT2345", question.clone(), None, None);
    let mut change = Change::by_person("give-keys", "Give keys".into(), vec![step]).unwrap();
    change.answers = Some(question.clone());
    let id = t.book.begin(change).unwrap();
    t.book.start(&id, 0).unwrap();
    disk::cut_power();
    t.twice();
    assert_eq!(t.states(&id), [Unknown]);
    assert!(t.book.start(&id, 0).is_err());
    t.book.received(&question, &library, "OTHER456").unwrap();
    assert_eq!(t.states(&id), [Unknown]);
    t.book.received(&question, &library, "VANT2345").unwrap();
    assert_eq!(t.states(&id), [Done]);
}

// Undo replaces the record at the end. Keep the lines before that happens.
#[test]
fn every_record_prefix() {
    let (t, id) = made::<Bib>();
    let s = &t.sites[0];
    t.hook(0, "carried", stop);
    stopped(|| t.undo(&id));
    let open = t.book.place(&id);
    assert_eq!(s.all(), s.old, "before cutting Undo {open:?}");
    let turning = fs::read(&open).unwrap().len();
    t.book.add(&id, &said(0, vec![TakenBack; 2]), false).unwrap();
    let bytes = fs::read(&open).unwrap();
    let head = bytes.iter().position(|b| *b == b'\n').unwrap();
    for n in (0..=bytes.len()).filter(|n| *n + 1 >= head || n % 32 == 0) {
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
            assert_eq!(t.states(&id), [if back { TakenBack } else { Done }], "claims {why}");
            fs::remove_file(t.book.place(&id)).unwrap();
        }
    }
}
#[test]
fn a_late_change_spares_independent_steps() {
    let t = trial::<Invented<3>>();
    t.hook(0, "checked", |path| page(path, |p| p.words.push_str("a0 Sea\n")));
    let id = t.make();
    assert_eq!(t.states(&id), [NotDone, NotDone, Done], "changed a0 at check");
    let s = &t.sites;
    assert_eq!(s[0].all(), "old Hill\na0 Sea\n", "a0 changed after check");
    assert_eq!(s[1].all(), s[1].old, "a1 needs a0");
    assert_eq!(s[2].all(), s[2].added(), "a2 is independent");
}

#[test]
fn a_later_step_needs_the_entry_to_still_be_there() {
    let t = trial::<Invented<3>>();
    t.hook(0, "carried", |path| page(path, |p| p.words = "old Hill\n".into()));
    let id = t.make();
    assert_eq!(t.states(&id), [Done, NotDone, Done]);
    assert_eq!(t.sites[1].all(), t.sites[1].old);
}

#[test]
fn the_same_document_does_not_make_it_the_same_step() {
    let t = trial::<Bib>();
    let s = &t.sites[0];
    let permit = allow(s, false);
    let mut other = s.step.clone();
    other.edits.pop();
    let order = other.order(&permit, &[Started]);
    assert!(order.moves(&other.document).is_err());
}

#[test]
fn an_open_change_holds_its_file_against_undo_too() {
    let (t, id) = made::<Bib>();
    let files = t.files.lock().unwrap();
    t.book.begin(t.change()).unwrap();
    assert_eq!(
        t.book.undo(&files, &id, &Cancellation::default()).unwrap_err().kind(),
        WriteProblem::Busy
    );
    assert_eq!(t.sites[0].all(), t.sites[0].added());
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
    let c = s.step.document.carrier().unwrap();
    assert!(c.carry_out(&all_of(s, &p), &|| p.check()).is_err(), "late write");
    t.book.ended(&p, Done).unwrap();
    assert_eq!(t.states(&id), [Started], "late Done");
    t.twice();
    assert!(t.book.ended(&p, Done).is_err());
    assert_eq!(t.states(&id), [NotDone]);
    assert_eq!(s.all(), s.old);
}
#[test]
fn a_foreign_permit_has_no_say() {
    let t = trial::<Bib>();
    let id = t.book.begin(t.change()).unwrap();
    let _ = t.book.ended(
        &Permit {
            change: id.clone(),
            ..allow(&t.sites[0], true)
        },
        Done,
    );
    assert_eq!(t.states(&id), [Planned], "Undo permit during make");
}
#[test]
fn equal_words_at_the_last_check_are_not_ours() {
    equal_words::<Bib>();
    equal_words::<Markdown>();
}
fn equal_words<R: Rig>() {
    let t = trial::<R>();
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
fn an_unreadable_user_leaves_the_whole_step() {
    let (t, id) = made::<Invented<3>>();
    let s = &t.sites[1];
    s.put(&(s.all() + "unreadable\n"));
    assert_eq!(t.undo(&id).unwrap(), ["a0", "a1", "b1"]);
    let r = t.book.record(&id).unwrap();
    assert_eq!(
        r.states[1],
        [Left(Why::CantTell(None)), Left(Why::CantTell(None))],
        "a1 and b1 still in use"
    );
    assert!(r.change.steps[1].edits.iter().all(Edit::has_way_back), "{r:?}");
}
#[test]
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
fn failed_undo_cannot_claim_success() {
    let (t, id) = made::<Invented>();
    t.hook(0, "check", |path| page(path, |p| p.words = "old Hill\na0 Sea\n".into()));
    let _ = t.undo(&id);
    assert_ne!(t.states(&id), [TakenBack], "changed a0 at check");
}
#[test]
fn closed_damage_is_named() {
    let (t, id) = made::<Bib>();
    fs::write(t.book.place(&id), b"{").unwrap();
    let _ = t.book.undoable();
    assert!(t.news().contains(id.as_str()), "missing warning for {id:?}");
}
#[test]
fn the_record_names_what_undo_left() {
    let (t, id) = made::<Bib>();
    t.sites[0].edit();
    assert_eq!(t.undo(&id).unwrap(), ["a0"]);
    t.twice();
    let r = serde_json::to_string(&t.book.record(&id).unwrap()).unwrap();
    assert!(r.contains("changed") && r.contains("left"), "a0 left changed, got {r}");
}
#[test]
fn a_missing_logbook_is_unknown() {
    let (t, _) = made::<Bib>();
    fs::remove_dir_all(&t.book.dir).unwrap();
    assert!(!t.news().is_empty(), "no warning after removing logbook");
}
#[test]
fn a_stop_between_trades_keeps_the_other_save() {
    let t = trial::<Bib>();
    let s = &t.sites[0];
    let id = t.book.begin(t.change()).unwrap();
    t.book.start(&id, 0).unwrap();
    let file = AtomicFile::new(&s.path, s.added().as_bytes()).unwrap();
    let staged = file.stored().unwrap();
    let theirs = "% Note\n".to_owned() + &s.old;
    let before = Fingerprint::of_bytes(s.old.as_bytes());
    let aside = file::aside(&s.path, &before, &s.step.mark).unwrap();
    let seen = |path: &Path| {
        if path != s.path {
            assert_eq!(fs::read_to_string(path).unwrap(), theirs);
            stop(path);
        }
        s.put(&theirs);
        true
    };
    stopped(|| staged.replace_only(&aside, seen, |_| false));
    t.twice();
    assert_eq!((s.all(), t.states(&id)), (theirs, vec![NotDone]), "between trades");
}

/// The open record as it stood just before a file traded places.
pub(crate) struct Begun(PathBuf, Vec<u8>);
impl Begun {
    pub(crate) fn leave(&self, store: &Proposals) {
        let book = store.logbook();
        let done = self
            .0
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix(OPEN)
            .unwrap();
        let _ = fs::remove_file(book.dir.join(done));
        fs::write(&self.0, &self.1).unwrap();
    }
}

pub(crate) fn begun_undo(files: &Locked, id: &Fingerprint) -> Begun {
    let book = files.logbook();
    let record = book.record(id).unwrap();
    let step = &record.change.steps[0];
    let path = step.document.file().unwrap();
    if step
        .document
        .carrier()
        .unwrap()
        .look(step)
        .unwrap()
        .now
        .contains(&Now::After)
    {
        when(path, "carry", stop);
        stopped(|| book.undo(files, id, &Cancellation::default()).unwrap());
    } else {
        book.undo(files, id, &Cancellation::default()).unwrap();
    }
    let path = book.place(id);
    let bytes = fs::read(&path).unwrap();
    Begun(path, bytes)
}

pub(crate) fn before_write(files: &Locked, step: Step) {
    let path = step.document.file().unwrap();
    when(path, "carry", stop);
    let plan = Change::by_person("import", "Import".into(), vec![step]).unwrap();
    stopped(|| files.logbook().make(files, plan, &|| Ok(())).unwrap());
}
