//! The same change, stops and Undo in each kind of document.
use super::*;
use State::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Barrier;

trait Rig {
    const LIST: bool = false;
    const COUNT: usize = 1;
    const MARKED: bool = true;
    fn arrange(dir: &Path, i: usize) -> Site;
    fn partial(t: &Trial, id: &Fingerprint) {
        let s = &t.sites[0];
        s.edit();
        s.elsewhere();
        let left = s.all().replace(&s.second, &s.back);
        assert_eq!(t.undo(id).unwrap(), ["a0"], "name changed spot {:?}", s.path);
        assert_eq!(s.all(), left, "keep both edits {:?}", s.path);
        assert!(t.undo(id).is_err(), "second Undo {:?}", s.path);
    }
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

struct Removing;
struct Renaming;
struct Creating;

const ABSENT: &str = "<no file>";
const LIST: &str = "@book{a0,title={Lake}}\n@book{b0,title={Bay}}\n";

fn list(dir: &Path, before: Option<&str>, after: &str) -> Site {
    let path = dir.join("paper.bib");
    if let Some(old) = before {
        fs::write(&path, old).unwrap();
    }
    Site {
        step: bib::step(&path, before, after).unwrap(),
        path,
        old: before.unwrap_or(ABSENT).into(),
        written: after.into(),
        back: String::new(),
        second: String::new(),
        read: |p| match fs::read_to_string(p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ABSENT.into(),
            text => text.unwrap(),
        },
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
    const LIST: bool = true;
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

impl Rig for Removing {
    fn arrange(dir: &Path, _: usize) -> Site {
        let mut s = list(
            dir,
            Some("@book{old,title={Hill}}\n@book{a0,title={Lake}}\n@string{bay={Bay}}\n@preamble{{Note}}\n"),
            "@book{old,title={Hill}}\n@preamble{{Note}}\n",
        );
        assert_eq!(s.step.edits.len(), 2);
        assert!(s.step.edits.iter().all(|e| e.after.is_none()));
        assert_eq!(s.step.edits[0].at.as_deref(), Some("@book{old,title={Hill}}"));
        s.second = "@string{bay={Bay}}\n".into();
        s
    }
    fn partial(t: &Trial, id: &Fingerprint) {
        let s = &t.sites[0];
        let other = s.all() + "@book{a0,title={Sea}}\n";
        s.put(&other);
        assert_eq!(t.undo(id).unwrap(), ["a0"]);
        assert_eq!(s.all(), other.replace("@preamble", &format!("{}@preamble", s.second)));
    }
}

impl Rig for Renaming {
    fn arrange(dir: &Path, _: usize) -> Site {
        let before = LIST.replace("a0", "lake").replace("b0", "bay");
        let mut s = list(dir, Some(&before), LIST);
        assert_eq!(s.step.edits.len(), 2);
        s.second = "@book{b0,title={Bay}}".into();
        s
    }
    fn partial(t: &Trial, id: &Fingerprint) {
        let s = &t.sites[0];
        s.edit();
        s.elsewhere();
        let left = s.all().replace("b0", "bay");
        assert_eq!(t.undo(id).unwrap(), ["a0"]);
        assert_eq!(s.all(), left);
    }
}

impl Rig for Creating {
    fn arrange(dir: &Path, _: usize) -> Site {
        let s = list(dir, None, LIST);
        assert_eq!(s.step.edits.len(), 1);
        assert!(s.step.edits[0].spot.is_empty() && s.step.edits[0].before.is_none());
        s
    }
    fn partial(t: &Trial, id: &Fingerprint) {
        let s = &t.sites[0];
        s.elsewhere();
        let left = s.all();
        assert!(t.undo(id).is_err());
        assert_eq!(s.all(), left);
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
                around: None,
            }),
            at: None,
            needs: if i == 1 { vec![(0, 0)] } else { vec![] },
        });
        let step = Step {
            document: Document::Invented { path: path.clone() },
            edits: edits.into(),
            relies: vec![],
            created: None,
            staged: None,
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
struct Pane;
struct Word;
struct Writer;
struct GoogleDocs;

fn app_site(dir: &Path, i: usize, app: crate::FieldsApp) -> Site {
    let mut site = Invented::<1>::arrange(dir, i);
    page(&site.path, |p| p.show = app != crate::FieldsApp::Word);
    site.step.document = Document::App {
        app,
        id: app::mark(),
        name: site.path.to_string_lossy().into_owned(),
    };
    site
}

impl Rig for Pane {
    const MARKED: bool = false;
    fn arrange(dir: &Path, i: usize) -> Site {
        app_site(dir, i, crate::FieldsApp::Word)
    }
}
impl Rig for Word {
    const MARKED: bool = false;
    fn arrange(dir: &Path, i: usize) -> Site {
        app_site(dir, i, crate::FieldsApp::Word)
    }
}
impl Rig for Writer {
    fn arrange(dir: &Path, i: usize) -> Site {
        app_site(dir, i, crate::FieldsApp::Libreoffice)
    }
}
impl Rig for GoogleDocs {
    fn arrange(dir: &Path, i: usize) -> Site {
        app_site(dir, i, crate::FieldsApp::GoogleDocs)
    }
}

pub(super) fn open_app(document: &Document) -> Option<Box<dyn Carrier + '_>> {
    let Document::App { name, .. } = document else {
        return None;
    };
    let path = Path::new(name);
    if !PAGES.with_borrow(|pages| pages.contains_key(path)) {
        return None;
    }
    let client = Box::new(move |request: Option<(&app::Page, &Order<'_>)>| {
        page(path, |page| {
            let snapshot = |p: &Page| {
                let mut now = app::Page {
                    document: document.clone(),
                    marks: p.mark.clone().into_iter().collect(),
                    fields: Default::default(),
                };
                for line in p.words.split_inclusive('\n') {
                    let Some((spot, _)) = line.split_once(' ') else {
                        continue;
                    };
                    now.add(
                        spot.into(),
                        Some(Text {
                            bytes: None,
                            text: Some(line.into()),
                            around: None,
                            print: Fingerprint::of_bytes(line.as_bytes()),
                        }),
                    );
                }
                now
            };
            if let Some((_, order)) = request {
                snapshot(page).check(order)?;
                for movement in order.moves(document)? {
                    let text = movement.edit.after.as_ref().unwrap().text.as_ref().unwrap();
                    if movement.back {
                        page.words = page.words.replace(text, "")
                    } else {
                        page.words.push_str(text)
                    }
                }
                if !page.show {
                    // Word can stop after writing the fields and before the preferences.
                    at(path, "carried");
                }
                page.mark = Some(order.mark.clone());
            }
            Ok(snapshot(page))
        })
    });
    Some(watched(path, Box::new(app::Connected { document, client })))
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
    fn review(&self, _: &Proposals, moves: &[Move<'_>], _: &[&Path]) -> Result<Review, WriteError> {
        page(self.0, |p| {
            if p.words.contains("unreadable") {
                return Err(WriteProblem::Unreadable.into());
            }
            let used = |edit: &Edit| p.words.contains(&format!("use {}\n", edit.spot));
            let used = moves.iter().enumerate().filter(|(_, m)| used(m.edit));
            Ok(Review {
                mark: Fingerprint::of_bytes(format!("back from {}", p.words).as_bytes()),
                input: None,
                needed: used.map(|(place, _)| (place, Why::Used("theirs".into()))).collect(),
            })
        })
    }
    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        check(None)?;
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
        static FULL: RefCell<Option<usize>> = const { RefCell::new(None) };
    }
    /// The disk is full in the middle of the line that comes after `lines` more.
    pub fn fill(lines: usize) {
        FULL.set(Some(lines));
    }
    pub fn write(file: &mut fs::File, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        let lines = FULL.take();
        FULL.set(lines.and_then(|lines| lines.checked_sub(1)));
        if lines == Some(0) {
            file.write_all(&bytes[..bytes.len() / 2])?;
            return Err(std::io::ErrorKind::StorageFull.into());
        }
        file.write_all(bytes)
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

pub(super) fn at(path: &Path, event: &str) {
    HOOK.with_borrow(|hook| {
        if let Some((path, _, act)) = hook.as_ref().filter(|(p, e, _)| p == path && *e == event) {
            act(path);
        }
    });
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
        at(self.0, event);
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
    fn review(&self, files: &Proposals, moves: &[Move<'_>], skip: &[&Path]) -> Result<Review, WriteError> {
        self.at("used");
        let review = self.1.review(files, moves, skip);
        self.at("asked");
        review
    }
    fn carry_out(
        &self,
        order: &Order<'_>,
        check: &dyn Fn(Option<Staged>) -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        self.at("carry");
        let done = self.1.carry_out(order, &|file| {
            self.at("check");
            let result = check(file);
            self.at("checked");
            result
        });
        self.at("carried");
        done
    }
}

struct Trial {
    list: bool,
    _dir: tempfile::TempDir,
    files: Proposals,
    book: Logbook,
    sites: Vec<Site>,
}
fn trial<R: Rig>() -> Trial {
    let dir = crate::test_support::scratch().unwrap();
    let root = ibis_sources::real_path(dir.path()).unwrap();
    disk::new();
    let files = Proposals::beside(&root.join("settings.json"));
    let sites = (0..R::COUNT).map(|i| R::arrange(&root, i)).collect();
    Trial {
        list: R::LIST,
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

#[test]
fn undo_preserves_a_parent_linked_after_the_scan() {
    let (t, id) = made::<Bib>();
    t.hook(0, "carry", |path| {
        let text = fs::read_to_string(path).unwrap();
        fs::write(path, text + "@inbook{child,crossref={a0}}\n").unwrap();
    });
    let _ = t.undo(&id);
    let text = t.sites[0].all();
    assert!(text.contains("crossref={a0}") && text.contains("@book{a0,"), "{text}");
}

fn stop(_: &Path) {
    resume_unwind(Box::new(()))
}
fn stopped<T>(f: impl FnOnce() -> T) {
    let Err(err) = catch_unwind(AssertUnwindSafe(f)) else {
        HOOK.with_borrow(|hook| unreachable!("stop not reached at {:?}", hook.as_ref().map(|(p, e, _)| (p, e))))
    };
    HOOK.set(None);
    if !err.is::<()>() {
        resume_unwind(err);
    }
}
impl Trial {
    fn change(&self) -> Change {
        Change {
            action: "invent".into(),
            undo: if self.list {
                Undo::List {
                    file: self.sites[0].path.clone(),
                    paper: None,
                }
            } else {
                Undo::Here
            },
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
            let at = record.states.iter().position(|s| s[0] == Started).unwrap();
            for (i, step) in expected.steps.iter_mut().enumerate() {
                if i < at
                    && let Some(path) = step.document.file()
                {
                    let staged = record.change.steps[i].staged.as_ref().unwrap();
                    assert_eq!(file::identity(path).as_ref(), Some(&staged.file));
                    assert!(staged.replaces.is_some());
                    if matches!(step.document, Document::Bib { .. }) {
                        step.created = file::identity(path);
                    }
                    step.staged = Some(staged.clone());
                }
                if let Document::Output { .. } = step.document {
                    step.edits[0].after.as_mut().unwrap().bytes = None;
                }
            }
            assert_eq!(record.change, expected, "plan at check {path:?}");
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
    let mut permit = Permit {
        change: s.step.mark.clone(),
        step: 0,
        document: s.step.document.clone(),
        back,
        until: u64::MAX,
        proof: s.step.mark.clone(),
    };
    permit.proof = all_of(s, &permit).proof().unwrap();
    permit
}
fn all_of<'a>(s: &'a Site, permit: &'a Permit) -> Order<'a> {
    let runs = if permit.back { TakingBack } else { Started };
    s.step.order(permit, &[runs.clone(), runs])
}
fn history_off(t: &Trial) {
    let settings = t.book.dir().with_file_name("settings.json");
    fs::write(settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
}
/// No file of Ibis has the words of a change to references.
fn no_words(t: &Trial) {
    if !t.change().of_references() {
        return;
    }
    for entry in fs::read_dir(t.book.dir()).into_iter().flatten() {
        let path = entry.unwrap().path();
        let kept = String::from_utf8_lossy(&fs::read(&path).unwrap()).into_owned();
        assert!(
            !["Lake", "Bay", "Hill"].iter().any(|word| kept.contains(word)),
            "{path:?} {kept}"
        );
    }
}
fn stops<R: Rig>(back: bool, power: bool, off: bool) {
    let events = [
        "look", "looked", "used", "asked", "carry", "check", "checked", "carried",
    ];
    for event in events {
        if !back && matches!(event, "used" | "asked") {
            continue;
        }
        for at in 0..R::COUNT {
            let t = trial::<R>();
            if off {
                // Nothing else is taken back while history is off.
                if back && !t.change().leaves_words() {
                    return;
                }
                history_off(&t);
            }
            let undo = back.then(|| t.make());
            let place = &t.sites[at].path;
            let why = format!("Undo={back} power={power} off={off} {place:?} {event}");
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
            if off {
                no_words(&t);
                held::end();
            }
            let writing = !matches!(event, "look" | "looked" | "used" | "asked");
            let mut states = vec![];
            let mut expected = vec![];
            for (i, s) in t.sites.iter().enumerate() {
                let earlier = if back { i > at } else { i < at };
                // A merge asks the list only once the manuscripts are back.
                let restored = back && R::LIST && at == 0 && i > 0;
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
/// The test that stops a save halfway in each kind of document. A new kind
/// doesn't compile until its test is named here.
fn crash_test(document: &Document) -> fn() {
    match document {
        Document::App { .. } | Document::Invented { .. } => documents_made_and_open_in_apps,
        Document::Bib { .. } | Document::Output { .. } => documents_in_text,
        Document::Text { .. } => documents_in_latex,
        Document::Upload { .. } => only_a_stopped_upload_is_interrupted,
        Document::Zotero { .. } => a_stop_after_an_item_may_have_reached_zotero_never_repeats_it,
    }
}

fn check<R: Rig>() {
    for (back, power) in [(false, false), (false, true), (true, false), (true, true)] {
        stops::<R>(back, power, false);
        stops::<R>(back, power, true);
    }
    let (t, id) = made::<R>();
    let _: fn() = crash_test(&t.sites[0].step.document);
    R::partial(&t, &id);

    let t = trial::<R>();
    let s = t.sites.last().unwrap();
    let changed = s.added().replace("Lake", "Sea");
    if changed == s.added() {
        s.put(&(changed + "@book{a0,title={Sea}}\n"));
    } else {
        s.put(&changed);
    }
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
            .carry_out(&all_of(s, &permit), &|_| Ok(()));
        assert!(done.is_err(), "wrote over a changed spot, back={back} {:?}", s.path);
        assert_eq!(all(), before, "changed before writing, back={back} {:?}", s.path);
    }
}

// A Mac really waits for its disk at each save, so all of them together take
// longer than one test may.
#[test]
fn documents_in_text() {
    for power in [true, false] {
        stops::<Output>(false, power, false);
    }
    let (t, id) = made::<Output>();
    assert!(!t.book.record(&id).unwrap().undoable());
    check::<Bib>();
}

#[test]
fn documents_in_latex() {
    check::<Latex>();
}

#[test]
fn documents_in_markdown_and_typst() {
    check::<Markdown>();
    check::<Typst>();
}

#[test]
fn documents_merged() {
    check::<Merge>();
}

#[test]
fn documents_removed() {
    check::<Removing>();
}

#[test]
fn documents_renamed() {
    check::<Renaming>();
}

#[test]
fn documents_made_and_open_in_apps() {
    check::<Creating>();
    check::<Invented>();
    check::<Pane>();
    check::<Writer>();
    check::<Word>();
    check::<GoogleDocs>();
}

#[test]
fn documents_of_other_kinds() {
    check::<Invented<3>>();
    check::<Invented<1, false>>();
}

#[test]
fn private_words_end_with_the_question_or_undo() {
    let t = trial::<Bib>();
    let request = t.book.propose("App".into(), t.change(), Vec::new()).unwrap();
    t.book.decide(&request, waiting::Became::Declined).unwrap();
    let abandoned = t.book.begin(t.change()).unwrap();
    t.twice();
    assert!(!fs::read_to_string(t.book.place(&abandoned)).unwrap().contains("Lake"));
    let saved = t
        .book
        .make(&t.files.lock().unwrap(), t.change(), &|| Ok(()))
        .unwrap()
        .change;
    let settings = t.book.dir().with_file_name("settings.json");
    fs::write(&settings, r#"{"schema_version":2,"recent_citations":false}"#).unwrap();
    crate::recents::clear_disabled(&settings).unwrap();
    // What was only added to a `.bib` is found in the file again.
    assert!(t.book.record(&saved).unwrap().undoable());
    for entry in fs::read_dir(t.book.dir()).unwrap() {
        let path = entry.unwrap().path();
        assert!(!fs::read_to_string(&path).unwrap().contains("Lake"), "{path:?}");
    }
}

#[test]
fn a_read_only_last_destination_stops_the_first_swap() {
    let t = trial::<Merge>();
    let last = &t.sites.last().unwrap().path;
    let original = fs::metadata(last).unwrap().permissions();
    let mut permissions = original.clone();
    permissions.set_readonly(true);
    fs::set_permissions(last, permissions).unwrap();
    let result = t.book.make(&t.files.lock().unwrap(), t.change(), &|| Ok(()));
    fs::set_permissions(last, original).unwrap();
    assert!(result.is_err());
    for site in &t.sites {
        assert_eq!(site.all(), site.old);
    }
}

#[test]
fn a_stopped_merge_names_both_sides_once() {
    for at in 1..3 {
        let t = trial::<Merge>();
        t.hook(at, "carry", stop);
        stopped(|| t.make());
        t.twice();
        let news = t.news();
        for (i, site) in t.sites.iter().enumerate() {
            assert!(
                news.contains(site.path.file_name().unwrap().to_str().unwrap()),
                "{news}"
            );
            assert_eq!(&site.all(), if i < at { &site.written } else { &site.old });
        }
        assert!(t.news().is_empty());
    }
}

#[test]
fn a_citation_added_after_staging_stops_removal() {
    let (t, id) = made::<Bib>();
    t.hook(0, "check", |path| {
        fs::write(path.with_file_name("new.md"), "See [@a0].").unwrap()
    });
    let claims = t.book.undo(&t.files.lock().unwrap(), &id, &Default::default()).unwrap();
    assert!(
        claims
            .iter()
            .any(|c| c.spot == "a0" && c.is == Became::Used && c.by.as_ref().unwrap().ends_with("new.md"))
    );
    assert_eq!(t.sites[0].all(), t.sites[0].written);
}

#[test]
fn a_stopped_merge_waits_for_the_drive_until_the_person_lets_go() {
    let t = trial::<Merge>();
    t.hook(1, "carry", stop);
    stopped(|| t.make());
    let list = &t.sites[0];
    let draft = &t.sites[1];
    fs::remove_file(&draft.path).unwrap();
    t.twice();
    let [(id, path)] = &t.book.waiting_files()[..] else {
        panic!("missing offer")
    };
    assert_eq!(*path, list.path);
    assert_eq!(t.book.begin(t.change()).unwrap_err().kind(), WriteProblem::MergeHalfway);
    assert!(t.book.let_go(path, Some(&Fingerprint::of_bytes(b"another"))).is_err());
    assert!(t.book.let_go(path, Some(id)).unwrap().contains(&draft.path));
    t.twice();
    assert_eq!(t.states(id), [Done, Unknown, NotDone]);
    assert_eq!(list.all(), list.written);
    assert!(!draft.path.exists());
    assert_eq!(t.sites[2].all(), t.sites[2].old);
}

#[test]
fn a_lost_attachment_reply_stops_the_upload_and_keeps_the_item() {
    let t = trial::<Bib>();
    let library = ibis_core::contract::LibraryId::new("invented").unwrap();
    let step = |key: &str| zotero::step(&library, key, Fingerprint::of_bytes(key.as_bytes()), None, None);
    let change = Change::by_person("add", "Atlas".into(), vec![step("item"), step("child"), step("file")]).unwrap();
    let id = t
        .book
        .requests(change, |requests| {
            requests.next(|_| Ok(()))?;
            assert!(requests.next::<()>(|_| Err(WriteProblem::ZoteroWrite.into())).is_err());
            assert!(requests.next::<()>(|_| panic!("sent the file")).is_err());
            Ok(requests.id.clone())
        })
        .unwrap();
    t.twice();
    assert_eq!(t.states(&id), [Done, Unknown, NotDone]);
}

#[test]
fn a_stop_after_an_item_may_have_reached_zotero_never_repeats_it() {
    let t = trial::<Bib>();
    let library = ibis_core::contract::LibraryId::new("invented").unwrap();
    let question = Fingerprint::of_bytes(b"asked");
    let step = zotero::step(&library, "VANT2345", question.clone(), None, None);
    let mut change = Change::by_person("give-keys", "Give keys".into(), vec![step]).unwrap();
    change.answers = Some(question.clone());
    change.undo = Undo::Item { step: 0 };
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

#[test]
fn retry_an_extraction_undo_at_each_record_prefix() {
    use crate::request::BibRequest;
    use crate::write::bibtools::BibResult;
    use ibis_core::contract::write::WriteStatus;

    let original = "@book{fen,title={Invented Beacon}}\n";
    let extracted = "@book{vale,title={Invented Atlas}}\n";
    let edited = "@book{lin,title={Invented Garden}}\n";
    // Before the swap the record can end at Done, Undo or Staged.
    for lines in 0..=2 {
        for edit in [false, true] {
            let dir = crate::test_support::scratch().unwrap();
            let root = ibis_sources::real_path(dir.path()).unwrap();
            let settings = root.join("settings.json");
            let book = Proposals::beside(&settings).logbook();
            let engine = crate::Engine::new()
                .unwrap()
                .with_online_settings(settings)
                .with_documents_in_process();
            let path = root.join("refs.bib");
            fs::write(&path, original).unwrap();
            fs::write(root.join("library.bib"), extracted).unwrap();
            fs::write(root.join("draft.tex"), "\\cite{vale}\n\\bibliography{library}\n").unwrap();
            let run = |request: &BibRequest| engine.bib(request, &Cancellation::default()).unwrap();
            let extract = |apply| {
                run(&BibRequest::Extract {
                    path: root.join("library.bib"),
                    document: root.join("draft.tex"),
                    to: path.clone(),
                    apply,
                })
            };
            let BibResult::Preview(plan) = extract(None) else {
                panic!("preview")
            };
            let BibResult::Applied(done) = extract(Some(plan.changes.confirm)) else {
                panic!("extract")
            };
            let token = done.undo.unwrap();
            let before = fs::read(book.place(&token)).unwrap().len();
            let undo = BibRequest::Undo {
                path: path.clone(),
                token: token.clone(),
            };
            let retry = || run(&undo).outcome(&undo).unwrap().status;
            when(&path, "checked", stop);
            stopped(retry);
            let open = book.place(&token);
            let bytes = fs::read(&open).unwrap();
            // Read every cut and retry once per distinct record.
            let mut cuts = Vec::new();
            let mut last = None;
            for n in before..=bytes.len() {
                let Read::Known(record) = read(&bytes[..n], true) else {
                    panic!("byte {n}")
                };
                let state = (record.change.steps, record.states, record.originals, record.back);
                if last.as_ref() != Some(&state) {
                    cuts.push(n);
                    last = Some(state);
                }
            }
            assert_eq!(cuts.len(), 3);
            fs::write(&open, &bytes[..cuts[lines]]).unwrap();
            assert_eq!(fs::read_to_string(&path).unwrap(), extracted);
            if edit {
                fs::write(&path, edited).unwrap();
                for _ in 0..2 {
                    assert_eq!(retry(), WriteStatus::Refused);
                    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
                }
                fs::write(&path, extracted).unwrap();
            }
            assert_eq!(retry(), WriteStatus::Undone, "lines {lines}, edited {edit}");
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }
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
    let ends: Vec<_> = (0..bytes.len()).filter(|n| bytes[*n] == b'\n').collect();
    let head = ends[0]; // A line ends the one before it first.
    for n in (0..=bytes.len()).filter(|n| *n + 1 >= head || n % 32 == 0) {
        let back = n > turning;
        // Undo installed another file. Rewriting it cannot prove the
        // original trade without the line recording its success.
        let has = |state| {
            bytes[..n]
                .split(|b| *b == b'\n')
                .any(|line| matches!(serde_json::from_slice(line), Ok(Line::Step {is, ..}) if is.contains(&state)))
        };
        let undo = bytes[..n]
            .split(|b| *b == b'\n')
            .any(|line| matches!(serde_json::from_slice(line), Ok(Line::Undo { .. })));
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
            assert!(t.book.record(&id).is_some(), "readable {why}");
            assert_eq!(
                t.states(&id),
                [if back {
                    TakenBack
                } else if undo {
                    // The words are back, but the file that Undo started from is gone.
                    Unknown
                } else if has(Done) {
                    Done
                } else if has(Started) {
                    Unknown
                } else {
                    NotDone
                }],
                "claims {why}"
            );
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
fn two_requests_in_one_service_and_no_late_success() {
    let t = trial::<Bib>();
    let mut plan = t.change();
    plan.steps[0].document = Document::Upload {
        service: "invented".into(),
    };
    plan.steps.push(plan.steps[0].clone());
    let id = t.book.begin(plan.clone()).unwrap();
    assert!(t.book.begin(plan).is_err());
    let first = t.book.start(&id, 0).unwrap();
    t.book.ended(&first, Done).unwrap();
    let mut second = t.book.start(&id, 1).unwrap();
    assert!(t.book.ended(&first, Done).is_err());
    second.until = 0;
    assert!(t.book.ended(&second, Done).is_err());
    assert_eq!(t.states(&id), [Done, Unknown]);
}

/// Another save puts right an upload that stopped, and none that still runs.
#[test]
fn only_a_stopped_upload_is_interrupted() {
    for stopped in [false, true] {
        let t = trial::<Bib>();
        let mut plan = t.change();
        plan.steps[0].document = Document::Upload {
            service: "invented".into(),
        };
        let id = t.book.begin(plan).unwrap();
        let permit = t.book.start(&id, 0).unwrap();
        let uploading = t.book.uploading(&id).unwrap();
        t.twice();
        assert_eq!(t.states(&id), [Started]);
        assert_eq!(t.news(), "");
        if stopped {
            uploading.stop();
            t.twice();
            assert_eq!(t.states(&id), [Unknown]);
            assert!(t.news().contains("invented"));
            assert!(!t.book.is_open() && t.book.ended(&permit, Done).is_err());
        } else {
            t.book.ended(&permit, Done).unwrap();
            t.twice();
            drop(uploading);
            t.twice();
            assert_eq!(t.states(&id), [Done]);
            assert_eq!(t.news(), "");
        }
        let left = fs::read_dir(t.book.dir()).unwrap();
        let mut left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        assert!(!left.any(|name| name.starts_with("uploading-")));
    }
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
    assert!(c.carry_out(&all_of(s, &p), &|_| p.check()).is_err(), "late write");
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

#[test]
fn an_unstarted_change_cannot_undo_a_coauthors_identical_save() {
    // The first step of a change, and a later one after a stop between the two.
    for later in [false, true] {
        let mut t = trial::<Bib>();
        if later {
            let folder = t.sites[0].path.with_file_name("later");
            fs::create_dir(&folder).unwrap();
            t.sites.push(Bib::arrange(&folder, 1));
        }
        let id = if later {
            t.hook(0, "carried", stop);
            stopped(|| t.make());
            t.book.places().pop().unwrap().0
        } else {
            t.book.begin(t.change()).unwrap()
        };
        let theirs = t.sites.last().unwrap();
        theirs.put(&theirs.added());
        t.twice();
        let _ = t.undo(&id);
        assert_eq!(theirs.all(), theirs.added(), "later step: {later}");
        if later {
            assert_eq!(t.sites[0].all(), t.sites[0].old, "the step that was done");
        }
    }
}

#[test]
fn creating_never_takes_another_files_name_or_identity() {
    for theirs in ["", LIST] {
        let t = trial::<Creating>();
        let s = &t.sites[0];
        let lock = t.files.lock().unwrap();
        let made = t.book.make(&lock, t.change(), &|| {
            s.put(theirs);
            Ok(())
        });
        assert_eq!(made.unwrap_err().kind(), WriteProblem::Changed);
        assert_eq!(s.all(), theirs);
        assert!(t.book.undoable().is_empty());
    }
    let t = trial::<Creating>();
    let s = &t.sites[0];
    t.hook(0, "checked", |path| {
        fs::write(path, LIST).unwrap();
        stop(path);
    });
    stopped(|| t.make());
    t.twice();
    assert!(!t.book.is_open());
    assert!(t.book.undoable().is_empty());
    assert_eq!(s.all(), LIST);

    let (t, id) = made::<Creating>();
    let s = &t.sites[0];
    fs::rename(&s.path, s.path.with_extension("aside")).unwrap();
    s.put(LIST);
    t.twice();
    let claims = t.book.undo(&t.files.lock().unwrap(), &id, &Default::default()).unwrap();
    assert_eq!(claims[0].is, Became::Changed);
    assert_eq!(s.all(), LIST);
}

#[cfg(not(windows))]
#[test]
fn a_stopped_removal_restores_the_save_it_moved_aside() {
    let (t, id) = made::<Creating>();
    let s = &t.sites[0];
    t.hook(0, "checked", stop);
    stopped(|| t.undo(&id));
    let record = t.book.record(&id).unwrap();
    let step = &record.change.steps[0];
    let aside = file::removal_path(&s.path, step.created.as_ref().unwrap(), &step.mark).unwrap();
    fs::rename(&s.path, s.path.with_extension("original")).unwrap();
    s.put("Another save");
    ibis_os::atomic_file::rename_free(&s.path, &aside).unwrap();
    for _ in 0..2 {
        drop(t.files.lock().unwrap());
        assert_eq!(s.all(), "Another save");
        assert!(!aside.exists());
        assert!(!t.book.is_open());
        assert!(t.book.undoable().is_empty());
    }
}

#[test]
fn removing_checks_the_users_that_would_remain() {
    let mut t = trial::<Removing>();
    let s = &mut t.sites[0];
    let old = s
        .old
        .replace("@preamble", "@inbook{child,crossref={a0},publisher=bay}\n@preamble");
    *s = list(s.path.parent().unwrap(), Some(&old), &s.written);
    assert_eq!(s.step.edits.len(), 3);
    let id = t.make();
    let s = &t.sites[0];
    s.put("@preamble{{Note}}\n% New ending\n");
    t.undo(&id).unwrap();
    assert_eq!(
        s.all(),
        concat!(
            "@preamble{{Note}}\n% New ending\n\n",
            "@book{a0,title={Lake}}\n@string{bay={Bay}}\n@inbook{child,crossref={a0},publisher=bay}"
        )
    );

    let t = trial::<Removing>();
    let s = &t.sites[0];
    for user in ["@inbook{child,crossref={a0}}", "@book{child,publisher=bay}"] {
        let theirs = format!("{}{user}\n", s.old);
        s.put(&theirs);
        assert!(t.book.make(&t.files.lock().unwrap(), t.change(), &|| Ok(())).is_err());
        assert_eq!(s.all(), theirs);
    }
    let t = trial::<Removing>();
    let s = &t.sites[0];
    t.hook(0, "checked", |p| {
        let text = fs::read_to_string(p).unwrap();
        fs::write(p, text + "@inbook{child,crossref={a0}}\n").unwrap();
    });
    assert!(t.book.make(&t.files.lock().unwrap(), t.change(), &|| Ok(())).is_err());
    assert!(s.all().starts_with(&s.old));
}
