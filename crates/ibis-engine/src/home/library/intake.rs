//! Only the connection retains the proposed records and file locations.
//! A save may select offered rows, never supply replacement data.
use super::*;
use crate::chosen;
use crate::{
    online,
    write::{Destination, Identity, NewWork, WriteError, WriteProblem},
};
use ibis_core::contract::{Fingerprint, SnapshotObject};
use ibis_core::identifier::Identifier;
use ibis_os::sync::MutexExt;
use ibis_sources::{
    LoadedLibrary, SourceRevision, WarningCode,
    pdf::{PdfReader, Refusal},
    zotero_local::closed::resident_folder,
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
};

const MAX_FILES: usize = 128;
/// Works in one review, enough for the library of a whole career.
const MAX_WORKS: usize = 20_000;
/// Rows a window lists. One more row stands for the rest.
const MAX_ROWS: usize = 1000;
/// Entries Ibis couldn't read, each with its reason.
const MAX_UNREADABLE: usize = 200;
const MAX_BYTES: usize = 256 * 1024 * 1024;
type Result<T> = std::result::Result<T, EngineError>;
pub(in crate::home) type Pending = Arc<Mutex<Option<Proposal>>>;

/// What the person gave. A review can always be read again from it.
#[derive(Clone)]
pub(super) struct Inputs {
    /// Each at its real place, found once. A link that leads nowhere Ibis may
    /// read stays as it was given.
    pub paths: Vec<std::result::Result<PathBuf, PathBuf>>,
    pub text: String,
    /// Whether what a PDF holds, and prose, may be sent to find details.
    pub online: bool,
    /// What the rows the person ticked came from, once they were shown any.
    /// Nothing else is sent when the inputs are read again.
    ticked: Option<BTreeSet<Lead>>,
    /// What was found already, by what was asked for it. Never asked twice.
    found: BTreeMap<String, Record>,
    /// The titles the person gave to PDFs that say none.
    named: BTreeMap<Fingerprint, String>,
    /// What was asked for by words alone. What was found for it is a best guess.
    guessed: BTreeSet<String>,
}

/// What a row came from that can be looked up. A file is its bytes: one that
/// changed holds something the person was not shown.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Lead {
    Line(String),
    File(Fingerprint),
}

impl Inputs {
    fn may_send(&self, lead: &Lead) -> bool {
        self.ticked.as_ref().is_none_or(|ticked| ticked.contains(lead))
    }
    /// Only reading again: nobody asked for a lookup.
    pub fn send_nothing(&mut self) {
        self.online = false;
        self.ticked = Some(BTreeSet::new());
    }
}

impl Inputs {
    pub fn given(paths: Vec<String>, text: String) -> std::result::Result<Self, EngineError> {
        let place = |path: String| {
            let path = PathBuf::from(path);
            if !path.is_absolute() {
                return Err(ErrorCode::BadInput.into());
            }
            Ok(if let Ok(dir) = resident_folder(&path) {
                Ok(dir)
            } else {
                match chosen::file(&path) {
                    Ok(real) => Ok(real.into()),
                    Err(why) if why.reason == Some(ErrorReason::LinkRefused) => Err(path),
                    // Reading it says what is wrong.
                    Err(_) => Ok(path),
                }
            })
        };
        Ok(Self {
            // One past the limit still shows that some were left out.
            paths: paths
                .into_iter()
                .take(MAX_FILES + 1)
                .map(place)
                .collect::<Result<_>>()?,
            text,
            online: false,
            ticked: None,
            found: BTreeMap::new(),
            named: BTreeMap::new(),
            guessed: BTreeSet::new(),
        })
    }
}

pub(in crate::home) struct Proposal {
    revision: u64,
    /// The library the review names and compares with: nothing is saved elsewhere.
    library: Option<LibraryId>,
    inputs: Inputs,
    sources: BTreeMap<PathBuf, SourceRevision>,
    candidates: Vec<Candidate>,
    /// How many of them have a row of their own, in the same order.
    listed: usize,
    /// What the one row for the others saves.
    rest: Vec<usize>,
}

struct Pdf {
    size: u64,
    path: PathBuf,
    hash: Fingerprint,
}
/// What described a work. The details of a later one win.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    /// A pasted line nothing was found for.
    Line,
    Pdf,
    Entry,
}
/// What the person decided about a row, kept when the inputs are read again.
struct Decided {
    record: Record,
    same: Identity,
    leads: Vec<Lead>,
    files: Vec<PathBuf>,
    origin: Origin,
    kept: Kept,
}
/// What of it a row takes on when the inputs are read again.
#[derive(Clone)]
struct Kept {
    compared: Option<(ItemRef, Fingerprint, Met)>,
    repeat: bool,
    draft: String,
    ticked: bool,
    unlisted: bool,
}
#[derive(Default)]
pub(super) struct Decisions {
    works: Vec<Decided>,
    /// The person left out the row for the works not listed. It can be ticked again.
    without_rest: bool,
}
impl Decisions {
    pub(super) fn drafts(&mut self, titles: Vec<String>) {
        for (work, title) in self.works.iter_mut().zip(titles) {
            work.kept.draft = title;
        }
    }
}
/// One work, however many files and entries it came from.
struct Candidate {
    record: Record,
    same: Identity,
    /// The first file it came from, for the person to recognize.
    source: Option<String>,
    files: Vec<Pdf>,
    /// The pasted lines it came from.
    lines: Vec<String>,
    origin: Origin,
    /// A PDF that says no title shows the name of its file instead.
    untitled: bool,
    /// Disagrees with another work that seems to be the same one.
    repeat: bool,
    note: String,
    compared: Option<(ItemRef, Fingerprint, Met)>,
    /// The key it states belonged to another reference then.
    key_taken: bool,
    /// Its place in what was read. The first to state a key keeps it.
    order: usize,
}
impl Candidate {
    fn unfinished(&self) -> bool {
        self.untitled || online::lookup_input::identifier_title(field(&self.record, "title"))
    }

    /// Everything it came from that can be looked up.
    fn leads(&self) -> impl Iterator<Item = Lead> + '_ {
        let files = self.files.iter().map(|file| Lead::File(file.hash.clone()));
        files.chain(self.lines.iter().cloned().map(Lead::Line))
    }
}
struct Read<'a> {
    work: &'a Work,
    proposal: Proposal,
    known: Known,
    unreadable: Vec<IntakeRow>,
    /// How many there are, also those without a row.
    unread: usize,
    /// Linked PDFs that are missing or can’t be opened.
    no_pdf: usize,
    bytes: usize,
    limited: bool,
    /// Something was left out, whether or not its row is among those listed.
    cut: bool,
    look_up: bool,
    /// Lines whose best guess the person sees for the first time now.
    fresh_guesses: BTreeSet<String>,
    retry: bool,
    attached: BTreeSet<PathBuf>,
    /// The first work with each PDF.
    pdfs: HashMap<Fingerprint, usize>,
}

/// Where to find a work among many without comparing it with each.
#[derive(Default)]
struct Known(HashMap<u64, Vec<usize>>);
impl Known {
    fn add(&mut self, place: usize, same: &Identity) {
        for filed in same.filed() {
            let places = self.0.entry(filed).or_default();
            if let Err(at) = places.binary_search(&place) {
                places.insert(at, place);
            }
        }
    }
    /// The first that matches, one with the same identifier before one that only
    /// has the same title, authors and year.
    fn find<'a>(&self, same: &Identity, at: impl Fn(usize) -> Option<&'a Identity>) -> Option<usize> {
        let first = |filed: &u64| {
            let mut places = self.0.get(filed)?.iter().copied();
            places.find(|place| at(*place).is_some_and(|other| same.matches(other)))
        };
        same.sought()
            .iter()
            .find_map(|places| places.iter().filter_map(first).min())
    }
}

/// Whether the library has a work.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Met {
    No,
    File,
    Alike,
    /// By an identifier, so it is not added again.
    Same,
}

/// What the library holds that a candidate can meet.
struct Saved<'a> {
    attached: HashMap<Fingerprint, usize>,
    records: Vec<(&'a Record, &'a Fingerprint)>,
    works: Vec<Identity>,
    known: Known,
    /// Every key it answers to, in lower case.
    keys: HashSet<String>,
}
impl<'a> Saved<'a> {
    fn of(objects: &'a [Arc<SnapshotObject>], work: &Work, candidates: &[Candidate]) -> Self {
        let mut saved = Self {
            attached: HashMap::new(),
            records: objects
                .iter()
                .filter_map(|o| Some((o.object.as_record()?, &o.fingerprints.full)))
                .collect(),
            works: vec![],
            known: Known::default(),
            keys: HashSet::new(),
        };
        for (record, _) in &saved.records {
            let same = Identity::of(record);
            saved.known.add(saved.works.len(), &same);
            saved.works.push(same);
            saved.keys.extend(record.lookup_keys().map(str::to_lowercase));
        }
        saved.match_files(work, candidates);
        saved
    }

    // Resolve the destination's attachments once, under the same local-file
    // rules as an import. Only read files of a size we are looking for.
    fn match_files(&mut self, work: &Work, candidates: &[Candidate]) {
        let files = candidates.iter().flat_map(|c| &c.files);
        let wanted: HashMap<_, _> = files.clone().map(|f| (&f.path, &f.hash)).collect();
        let sizes: HashSet<_> = files.clone().map(|f| f.size).collect();
        let hashes: HashSet<_> = files.map(|f| &f.hash).collect();
        // The save-time snapshot contains records only. Resolve their files from the library.
        if wanted.is_empty() {
            return;
        }
        let parents: Vec<_> = self.records.iter().map(|&(r, f)| (&r.id, f)).collect();
        let Some((id, _)) = parents.first() else { return };
        let Ok(Some(path)) = work.engine.file_path(&id.library) else {
            return;
        };
        let stop = || work.cancel.is_cancelled();
        let Ok(locations) = ibis_sources::attachment_files(&path, &parents, work.engine.outside_library(), &stop)
        else {
            return;
        };
        for (i, locations) in locations.into_iter().enumerate() {
            for (_, location) in locations {
                if stop() || self.attached.len() == hashes.len() {
                    return;
                }
                let Ok(Some(path)) = location else { continue };
                let hash = if let Some(hash) = wanted.get(&path) {
                    (*hash).clone()
                } else {
                    if !path.metadata().is_ok_and(|m| sizes.contains(&m.len())) {
                        continue;
                    }
                    let Ok(data) = bytes(&path, work) else { continue };
                    Fingerprint::of_bytes(&data)
                };
                if hashes.contains(&hash) {
                    self.attached.entry(hash).or_insert(i);
                }
            }
        }
    }

    fn attachment(&self, c: &Candidate) -> Option<usize> {
        c.files.iter().find_map(|file| self.attached.get(&file.hash).copied())
    }

    fn comparison(&self, index: usize, met: Met) -> (ItemRef, Fingerprint, Met) {
        let (record, fingerprint) = self.records[index];
        (record.id.clone(), fingerprint.clone(), met)
    }

    fn match_record(&self, c: &Candidate) -> (Met, Option<usize>) {
        if let Some(i) = self.attachment(c) {
            return (Met::File, Some(i));
        }
        let at = |place| self.works.get(place);
        if let Some(i) = self
            .known
            .find(&c.same, |place| at(place).filter(|one| c.same.is_certainly(one)))
        {
            (Met::Same, Some(i))
        } else if let Some(i) = self.known.find(&c.same, at) {
            (Met::Alike, Some(i))
        } else {
            (Met::No, None)
        }
    }
    fn key_taken(&self, c: &Candidate) -> bool {
        matches!(c.record.citation_key(), Ok(Some(key)) if self.keys.contains(&key.to_lowercase()))
    }
}

fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Show the differing folders only when a filename alone is ambiguous.
fn pdf_labels(candidates: &[Candidate]) -> HashMap<PathBuf, String> {
    let mut groups: HashMap<String, BTreeSet<&Path>> = HashMap::new();
    for file in candidates.iter().flat_map(|c| &c.files) {
        groups.entry(label(&file.path)).or_default().insert(&file.path);
    }
    let mut labels = HashMap::new();
    for paths in groups.values().filter(|paths| paths.len() > 1) {
        let base = paths
            .first()
            .and_then(|first| first.ancestors().find(|base| paths.iter().all(|p| p.starts_with(base))));
        for &path in paths {
            let suffix = base.and_then(|base| path.strip_prefix(base).ok()).unwrap_or(path);
            labels.insert(path.to_owned(), suffix.display().to_string());
        }
    }
    labels
}
fn pdf(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}
fn bytes(path: &Path, work: &Work) -> std::result::Result<Vec<u8>, Refusal> {
    let stop = work.cancel.clone();
    PdfReader::attachment_bytes(path, Arc::new(move || stop.is_cancelled()))
}
fn blank(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) || v.as_array().is_some_and(Vec::is_empty)
}
fn metadata(key: &str) -> bool {
    !matches!(key, "id" | "file" | "citation-key")
}
/// Adds what `to` lacks and changes nothing it has.
fn fill(to: &mut Record, from: &Record) {
    for (key, v) in from.csl.iter() {
        if metadata(key) && !blank(v) && to.csl.get(key).is_none_or(blank) {
            to.csl.insert(key.clone(), v.clone());
        }
    }
    for id in &from.identifiers {
        if !to.identifiers.iter().any(|held| held.kind == id.kind) {
            to.identifiers.push(id.clone());
        }
    }
}
fn disagree(a: &Record, b: &Record) -> bool {
    let other = |id: &Identifier| b.identifiers.iter().any(|o| o.kind == id.kind);
    let differs = |id| other(id) && !b.identifiers.contains(id);
    a.identifiers.iter().any(differs)
        || a.csl
            .iter()
            .any(|(k, v)| metadata(k) && !blank(v) && b.csl.get(k).is_some_and(|other| !blank(other) && other != v))
}

impl Work {
    pub(super) fn read_intake(&self, inputs: Inputs, again: Option<String>, decided: Decisions) -> Result<HomeResult> {
        let mut read = Read {
            work: self,
            bytes: 0,
            unreadable: vec![],
            unread: 0,
            no_pdf: 0,
            limited: false,
            cut: false,
            look_up: false,
            fresh_guesses: BTreeSet::new(),
            retry: false,
            attached: Default::default(),
            pdfs: HashMap::new(),
            known: Known::default(),
            proposal: Proposal {
                revision: self.revision,
                library: self.engine.add_library(),
                inputs,
                sources: Default::default(),
                candidates: vec![],
                listed: 0,
                rest: vec![],
            },
        };
        read.inputs()?;
        self.cancel.check()?;
        let again = again.or_else(|| read.lost_a_ticked_file().then(|| self.words.get("intake-changed")));
        let library = read.proposal.library.clone();
        let snapshot = self.engine.snapshot()?;
        let there = snapshot.objects().iter();
        let there: Vec<_> = there
            .filter(|row| Some(&row.object.id().library) == library.as_ref())
            .cloned()
            .collect();
        let common = read.proposal.candidates.first().and_then(|first| {
            first
                .source
                .clone()
                .filter(|_| read.proposal.candidates.iter().all(|c| c.source == first.source))
        });
        let (mut rows, [decisions, new, held]) = read.compare(&there, decided, common.is_some())?;
        if let Some(first) = read.unreadable.first_mut() {
            first.heading = self.words.get("intake-unread");
        }
        rows.append(&mut read.unreadable);
        let mut message = vec![];
        if let Some(why) = again {
            message.push(why);
        }
        message.extend(common);
        if rows.len() > 1 {
            let counts = [
                ("intake-count-review", decisions),
                ("intake-count-new", new),
                ("intake-count-held", held),
                ("intake-count-unread", read.unread),
                ("intake-no-pdf", read.no_pdf),
            ];
            message.extend(
                counts
                    .into_iter()
                    .filter(|&(_, n)| n > 0)
                    .map(|(id, n)| self.words.counted(id, &[("count", n)])),
            );
        }
        let zotero = library
            .as_ref()
            .is_some_and(|id| self.engine.proposal_path(id).is_none());
        let limit = if zotero { crate::write::MAX_ZOTERO } else { MAX_WORKS };
        let result = IntakeReview {
            limit,
            limit_message: if zotero {
                self.words.with("intake-zotero-limit", &[("count", &limit.to_string())])
            } else {
                String::new()
            },
            save_count: self.words.with("intake-save-count", &[("count", "%n")]),
            incoming: self.words.get("intake-incoming"),
            revision: self.revision,
            rows,
            message: (!message.is_empty()).then(|| message.join(" · ")),
            look_up: read.look_up.then(|| {
                self.words.get(if read.retry {
                    "picker-try-again"
                } else {
                    "picker-online-lookup"
                })
            }),
            // Named, so nobody wonders where their references went.
            save: library.and_then(|id| self.engine.picker_library_name(&id)).map_or_else(
                || self.words.get("home-local-save"),
                |name| self.words.with("intake-save-to", &[("library", &name)]),
            ),
        };
        // Until here an earlier review stays valid, so a cancelled read loses nothing.
        self.merge.recover_lock().take();
        *self.intake.recover_lock() = Some(read.proposal);
        Ok(HomeResult::Intake { review: result })
    }
}

impl Read<'_> {
    /// Whether a file the person ticked now holds something else.
    fn lost_a_ticked_file(&self) -> bool {
        let files = self.proposal.candidates.iter().flat_map(|c| &c.files);
        let held: HashSet<_> = files.map(|file| &file.hash).collect();
        let mut ticked = self.proposal.inputs.ticked.iter().flatten();
        ticked.any(|lead| matches!(lead, Lead::File(hash) if !held.contains(hash)))
    }
    fn full(&mut self) -> bool {
        self.limited |= self.proposal.candidates.len() >= MAX_WORKS || self.bytes > MAX_BYTES;
        self.limited
    }
    fn reject(&mut self, title: String, reason: &str) {
        self.unread += 1;
        self.cut |= reason == "intake-limit";
        if self.unreadable.len() < MAX_UNREADABLE {
            let row = self.unreadable_row(title, reason);
            self.unreadable.push(row);
        }
    }
    fn unreadable_row(&self, title: String, reason: &str) -> IntakeRow {
        IntakeRow {
            heading: String::new(),
            weight: 0,
            comparison: vec![],
            existing: None,
            draft: String::new(),
            title_prompt: None,
            title,
            reason: self.work.words.get(reason),
            state: IntakeState::Blocked,
            details: vec![],
        }
    }
    /// Adds one work, or what it knows to the work it already is.
    fn offer(&mut self, record: Record, source: Option<&Path>, files: Vec<Pdf>, origin: Origin, note: String) {
        self.offer_from(record, source, files, vec![], origin, note);
    }
    fn offer_from(
        &mut self,
        mut record: Record,
        source: Option<&Path>,
        files: Vec<Pdf>,
        lines: Vec<String>,
        origin: Origin,
        note: String,
    ) {
        if self.full() {
            return;
        }
        if field(&record, "type").is_empty() {
            record.csl.insert("type".into(), json!(fields::DEFAULT_TYPE));
        }
        for key in ["id", "file", "citation-key"] {
            record.csl.remove(key);
        }
        let same = Identity::of(&record);
        let untitled = summary(&record).0.trim().is_empty();
        if untitled {
            let Some(file) = files.first().filter(|_| origin == Origin::Pdf) else {
                self.reject(source.map(label).unwrap_or(record.id.key), "intake-no-title");
                return;
            };
            // Only to be shown: a file's name says nothing about which paper it is.
            let name = file.path.file_stem().unwrap_or_default().to_string_lossy();
            record.csl.insert("title".into(), json!(name));
        }
        let mut found = Candidate {
            record,
            same,
            source: source.map(label),
            files,
            lines,
            origin,
            untitled,
            repeat: false,
            note,
            compared: None,
            key_taken: false,
            order: self.proposal.candidates.len(),
        };
        let works = &mut self.proposal.candidates;
        // One PDF can hold several works, so entries that name it stay apart.
        let copy = (origin != Origin::Entry)
            .then(|| found.files.iter().filter_map(|file| self.pdfs.get(&file.hash)).min())
            .flatten()
            .copied();
        let same = || self.known.find(&found.same, |place| Some(&works[place].same));
        if let Some(i) = copy.or_else(same) {
            let one = &mut works[i];
            // A PDF belongs to the entry it matches. Two of a kind that
            // disagree stay two rows, for the person to decide, and so do two
            // with different identifiers.
            let apart =
                one.same.contradicts(&found.same) || one.origin == origin && disagree(&one.record, &found.record);
            if copy.is_some() || !apart {
                if one.origin < origin {
                    std::mem::swap(one, &mut found);
                    one.repeat = found.repeat;
                    one.order = found.order;
                }
                fill(&mut one.record, &found.record);
                // Two copies of one PDF say the same; its title may be its name.
                if one.origin != Origin::Pdf {
                    one.same = Identity::of(&one.record);
                    self.known.add(i, &one.same);
                }
                for file in found.files {
                    self.pdfs.entry(file.hash.clone()).or_insert(i);
                    if !one.files.iter().any(|f| f.hash == file.hash) {
                        one.files.push(file);
                    }
                }
                one.lines.append(&mut found.lines);
                return;
            }
            one.repeat = true;
            found.repeat = true;
        }
        self.known.add(works.len(), &found.same);
        for file in &found.files {
            self.pdfs.entry(file.hash.clone()).or_insert(works.len());
        }
        works.push(found);
    }
    fn inputs(&mut self) -> Result<()> {
        let Inputs { paths, text, .. } = self.proposal.inputs.clone();
        let mut files = BTreeSet::new();
        let mut overflow = paths.len() > MAX_FILES;
        for path in paths.into_iter().take(MAX_FILES) {
            self.work.cancel.check()?;
            let path = match path {
                Ok(path) => path,
                Err(link) => {
                    self.reject(label(&link), "reason-link-refused");
                    continue;
                }
            };
            if files.len() >= MAX_FILES {
                overflow = true;
                break;
            }
            if let Ok(dir) = resident_folder(&path) {
                // As an entry names its files, or one PDF reads as two on Windows.
                let dir = ibis_sources::plain_disk(&dir);
                let stop = self.work.cancel.clone();
                let limit = MAX_FILES - files.len();
                let folder = dir.clone();
                match ibis_sources::inspect_io(move || {
                    ibis_sources::folder::references(&folder, limit, &|| stop.is_cancelled())
                }) {
                    Some(Ok((names, cut, skipped))) if !names.is_empty() => {
                        if skipped > 0 {
                            self.reject(label(&path), "intake-skipped");
                        }
                        overflow |= cut;
                        files.extend(names.iter().map(|name| dir.join(name)));
                    }
                    Some(Err(ibis_sources::SourceError::OnlineOnly)) => {
                        self.reject(label(&path), "reason-online-only-file")
                    }
                    _ => self.reject(label(&path), "intake-folder-empty"),
                }
            } else {
                files.insert(path);
            }
        }
        // Read bibliographies first. A PDF named by an entry in the same
        // folder belongs to that entry, not a second filename-only record.
        for path in files.iter().filter(|p| !pdf(p)) {
            self.work.cancel.check()?;
            if self.full() {
                break;
            }
            if !ibis_sources::names_a_library(path) && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
            {
                self.reject(label(path), "intake-unreadable");
                continue;
            }
            match ibis_sources::load_file_snapshot(path, &|| self.work.cancel.is_cancelled()) {
                Ok((library, source)) => {
                    self.bytes += source.size();
                    self.proposal.sources.insert(path.clone(), source.revision());
                    self.library(library, Some(path));
                }
                Err(ibis_sources::SourceError::OnlineOnly) => self.reject(label(path), "reason-online-only-file"),
                Err(ibis_sources::SourceError::TooLarge) => self.reject(label(path), "intake-limit"),
                Err(_) => self.reject(label(path), "intake-unreadable"),
            }
        }
        for path in files.iter().filter(|p| pdf(p)) {
            self.work.cancel.check()?;
            if self.full() {
                break;
            }
            if !self.attached.contains(path) {
                self.document(path);
            }
        }
        let text = text.trim_start_matches('\u{feff}').trim().to_owned();
        if !text.is_empty() {
            if let Some(format) = online::lookup_input::pasted_format(&text) {
                let mut input = text;
                if format.ends_with("csljson")
                    && let Ok(value) = serde_json::from_str::<Value>(&input)
                {
                    let mut records = match value {
                        Value::Array(rows) => rows,
                        one => vec![one],
                    };
                    for (i, v) in records.iter_mut().enumerate() {
                        if let Some(map) = v.as_object_mut() {
                            map.entry("id").or_insert(json!(format!("pasted-{i}")));
                        }
                    }
                    input = json!(records).to_string();
                }
                match ibis_sources::load_text(online::lookup_library(), format, &input) {
                    Ok(library) => self.library(library, None),
                    Err(_) => self.reject(self.work.words.get("home-add-reference"), "intake-unreadable"),
                }
            } else {
                for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                    self.work.cancel.check()?;
                    if self.full() {
                        break;
                    }
                    self.paste(line);
                }
            }
        }
        if overflow || self.limited || self.cut && self.unreadable.len() >= MAX_UNREADABLE {
            // First, so no other row hides that something was left out.
            let row = self.unreadable_row(self.work.words.get("home-local-import"), "intake-limit");
            self.unreadable.insert(0, row);
            self.unread += 1;
        }
        Ok(())
    }

    fn library(&mut self, library: LoadedLibrary, path: Option<&PathBuf>) {
        let name = || {
            path.map(|p| label(p))
                .unwrap_or_else(|| self.work.words.get("home-add-reference"))
        };
        let mut empty = true;
        let stop = || self.work.cancel.is_cancelled();
        // A later entry under a used key is another paper to a person who adds
        // it; saving gives it a key of its own.
        let repeated = !library.repeats.is_empty();
        let repeats = library.repeats.into_iter().map(LibraryObject::Record).collect();
        let Ok(repeats) = Snapshot::new(repeats) else {
            self.reject(name(), "intake-unreadable");
            return;
        };
        let objects = || library.snapshot.objects().iter().chain(repeats.objects());
        let parents: Vec<_> = objects()
            .filter_map(|row| Some((&row.object.as_record()?.id, &row.fingerprints.full)))
            .take(MAX_WORKS + 1)
            .collect();
        let has_files = objects().any(|o| matches!(o.object, LibraryObject::Attachment(_)));
        let mut locations = if let Some(path) = path
            && (has_files || !repeats.objects().is_empty())
        {
            match ibis_sources::attachment_files(path, &parents, false, &stop) {
                Ok(found) => found.into_iter(),
                Err(_) => {
                    self.reject(name(), "intake-changed");
                    return;
                }
            }
        } else {
            vec![].into_iter()
        };
        for warning in library.warnings {
            if self.full() {
                return;
            }
            let reason = match warning.code {
                // Each entry under the key is a row of its own.
                WarningCode::DuplicateKey if repeated => continue,
                WarningCode::DuplicateKey => "record-duplicate-key",
                WarningCode::WorkLimit => "intake-limit",
                WarningCode::Syntax | WarningCode::InvalidAttachment => "intake-unreadable",
                _ => continue,
            };
            let mut title = name();
            if let Some(entry) = warning.entry.or(warning.key) {
                title.push_str(&format!(" · {entry}"));
            }
            self.reject(title, reason);
            empty = false;
        }
        for record in objects().filter_map(|o| o.object.as_record()) {
            if self.full() || self.work.cancel.is_cancelled() {
                return;
            }
            let (mut files, mut note) = (vec![], String::new());
            for (_, found) in locations.next().unwrap_or_default() {
                match found {
                    Ok(Some(file)) if pdf(&file) => {
                        if let Some((attachment, _)) = self.read_pdf(&file) {
                            self.attached.insert(file);
                            files.push(attachment);
                        }
                    }
                    Ok(Some(_)) => (),
                    // The reference itself was read, so its own row says it.
                    _ => {
                        self.no_pdf += 1;
                        note = self.work.words.get("reason-online-pdf");
                    }
                }
            }
            empty = false;
            self.offer(record.clone(), path.map(PathBuf::as_path), files, Origin::Entry, note);
        }
        if library.cut_short {
            self.reject(name(), "intake-limit");
        }
        if empty {
            self.reject(name(), "intake-unreadable");
        }
    }

    fn read_pdf(&mut self, path: &Path) -> Option<(Pdf, ibis_sources::pdf::PdfDetails)> {
        if self.full() {
            return None;
        }
        let data = match bytes(path, self.work) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.reject(
                    label(path),
                    match error {
                        Refusal::CloudOnly => "reason-online-only-file",
                        Refusal::TooLarge => "intake-limit",
                        _ => "reason-online-pdf",
                    },
                );
                return None;
            }
        };
        let size = data.len() as u64;
        self.bytes += data.len();
        if self.full() {
            return None;
        }
        let hash = Fingerprint::of_bytes(&data);
        let Some(details) = self.work.engine.pdf_reader().and_then(|reader| {
            reader
                .snapshot_details(Arc::new(data), &|| self.work.cancel.is_cancelled())
                .ok()
        }) else {
            self.reject(label(path), "reason-online-pdf");
            return None;
        };
        Some((
            Pdf {
                size,
                path: path.to_owned(),
                hash,
            },
            details,
        ))
    }
    fn document(&mut self, path: &Path) {
        let Some((file, details)) = self.read_pdf(path) else {
            return;
        };
        let mut fields = crate::write::pdf_fields(&details);
        // What the person typed stands, whatever is found online later.
        if let Some(title) = self.proposal.inputs.named.get(&file.hash) {
            fields.insert("title".into(), json!(title));
        }
        let typed = details.container.is_some();
        let arxiv = |id| format!("arXiv:{id}");
        let stated =
            online::pdf_identifier(&details).map(|id| if id.kind == "arxiv" { arxiv(id.value) } else { id.value });
        let printed: Vec<_> = [details.page_doi, details.page_arxiv.map(arxiv)]
            .into_iter()
            .flatten()
            .collect();
        let place = |id: &str| if id.starts_with("arXiv:") { "number" } else { "DOI" };
        if let Some(id) = &stated {
            fields.insert(place(id).into(), json!(id));
        }
        let mut note = String::new();
        let online = self.work.engine.online_actions_enabled();
        let lead = Lead::File(file.hash.clone());
        let send = self.proposal.inputs.online && self.proposal.inputs.may_send(&lead);
        let known = stated.is_some() || !printed.is_empty();
        let mut found = None;
        if !known {
        } else if !online {
            note = self.work.words.get("ai-add-online-off");
        } else if let Some(id) = stated {
            match self.lookup(&id, send) {
                Some(Ok(record)) => found = Some(record),
                Some(Err(reason)) => note = reason,
                None => self.look_up = true,
            }
        } else {
            // An identifier printed on the page can belong to a work the paper
            // cites. It counts only when that work has this paper's own title.
            // Ignore an unversioned work DOI here. The printed version must
            // independently match the title, just as in a picker lookup.
            let this = Identity::read(|field| fields.get(field), vec![]);
            for id in printed {
                let record = self.lookup(&id, send);
                self.look_up |= record.is_none();
                if let Some(Ok(record)) = record
                    && this.possible_pdf_owner(&Identity::of(&record), None)
                {
                    fields.insert(place(&id).into(), json!(id));
                    found = Some(record);
                    break;
                }
            }
        }
        if let Some(found) = found {
            // Without a journal in the file its type is only a guess.
            if !typed && let Some(kind) = found.csl.get("type") {
                fields.insert("type".into(), kind.clone());
            }
            for (k, v) in found.csl.iter() {
                fields.entry(k).or_insert_with(|| v.clone());
            }
        }
        self.offer(local_record(fields.into()), None, vec![file], Origin::Pdf, note);
    }
    /// `None` when it was not found before and may not be sent, or when only a
    /// search could find it and nobody agreed to one yet.
    fn lookup(&mut self, input: &str, send: bool) -> Option<std::result::Result<Record, String>> {
        if let Some(found) = self.proposal.inputs.found.get(input) {
            return Some(Ok(found.clone()));
        }
        // A page's address can hold more than the page's name, so it shows in its row first.
        if !send || !self.proposal.inputs.online && online::shows_first(input) {
            return None;
        }
        let request = online::LookupRequest {
            identifier: input.into(),
            pdf: None,
            cff: None,
            style: None,
            related: None,
        };
        let (engine, cancel) = (&self.work.engine, &self.work.cancel);
        let mut guess = false;
        let found = if self.proposal.inputs.online {
            online::lookup_input::look_up(engine, &request, cancel)
        } else {
            online::lookup_input::routed(engine, &request, cancel).transpose()?
        };
        let found = found.map(|found| match found {
            online::lookup_input::Found::Named(value, _) => Some(value),
            // An award is never the identity of a single reference, even with one hit.
            online::lookup_input::Found::Grants(_) => None,
            online::lookup_input::Found::Offered(mut works) => {
                let sent = online::outgoing(input);
                if online::find::asked(&sent).len() < 3 || works.len() != 1 {
                    return None;
                }
                guess = true;
                works.pop().map(|work| work.record)
            }
        });
        let record = found
            .and_then(|value| online::lookup_snapshot(&value.ok_or(ErrorCode::NotFound)?))
            .and_then(|snapshot| {
                snapshot.objects()[0]
                    .object
                    .as_record()
                    .cloned()
                    .ok_or(ErrorCode::BadInput.into())
            })
            .map_err(|error| self.work.words.error(error));
        if let Ok(record) = &record {
            self.proposal.inputs.found.insert(input.to_owned(), record.clone());
            if guess {
                self.proposal.inputs.guessed.insert(input.to_owned());
                self.fresh_guesses.insert(input.to_owned());
            }
        }
        Some(record)
    }
    fn paste(&mut self, line: &str) {
        if online::lookup_input::grant_query(&online::outgoing(line)).is_some() {
            self.reject(line.chars().take(80).collect(), "intake-grant-search");
            return;
        }
        let send = self.proposal.inputs.may_send(&Lead::Line(line.to_owned()));
        let lines = vec![line.to_owned()];
        match self.lookup(line, send) {
            Some(Ok(record)) => self.offer_from(record, None, vec![], lines, Origin::Entry, String::new()),
            other => {
                let note = if online::lookup_input::identifier_title(line) {
                    if self.work.engine.online_actions_enabled() {
                        self.look_up = true;
                        self.retry |= other.is_some();
                        online::say_sent(self.work.words.0, "picker-online-sends", line, &[]).unwrap_or_default()
                    } else {
                        self.work.words.get("reason-online-actions-off")
                    }
                } else {
                    match other {
                        Some(Err(note)) => note,
                        _ if !self.work.engine.online_actions_enabled() => self.work.words.get("ai-add-online-off"),
                        _ => {
                            self.look_up = true;
                            String::new()
                        }
                    }
                };
                let id = ibis_core::identifier::parse_asked(line);
                if line.len() > 4096 || line.starts_with(['{', '[']) && !line.contains(']') {
                    self.reject(line.chars().take(80).collect(), "intake-unreadable");
                    return;
                }
                let mut fields = Csl::new();
                fields.insert("title".into(), json!(line));
                fields.insert("type".into(), json!("document"));
                if let Some(id) = id {
                    let name = match id.kind.as_str() {
                        "arxiv" => "number",
                        "isbn" => "ISBN",
                        "doi" => "DOI",
                        "pmid" => "PMID",
                        _ => "URL",
                    };
                    let value = match name {
                        "number" => format!("arXiv:{}", id.value),
                        "URL" => line.into(),
                        _ => id.value,
                    };
                    fields.insert(name.into(), json!(value));
                } else if let Some(page) = online::lookup_input::web_address(line) {
                    fields.insert("URL".into(), json!(page));
                }
                // The whole reference as a title would be cited as one, and would
                // hide that the library has the work.
                if let Some(written) = crate::service::verification::written_record(line) {
                    fields = written.into();
                }
                self.offer_from(local_record(fields), None, vec![], lines, Origin::Line, note)
            }
        }
    }
    fn compare(
        &mut self,
        there: &[Arc<SnapshotObject>],
        decided: Decisions,
        common: bool,
    ) -> Result<(Vec<IntakeRow>, [usize; 3])> {
        let mut counts = [0; 3];
        let words = self.work.words;
        let saved = Saved::of(there, self.work, &self.proposal.candidates);
        let mut keys = HashSet::new();
        let candidates = std::mem::take(&mut self.proposal.candidates);
        let labels = pdf_labels(&candidates);
        let alone = candidates.len() == 1;
        let decided_before = Earlier::new(decided.works).take(candidates.iter());
        let mut found = Vec::with_capacity(candidates.len());
        for (mut c, before) in candidates.into_iter().zip(decided_before) {
            self.work.cancel.check()?;
            let (met, matched) = saved.match_record(&c);
            c.compared = matched.map(|i| saved.comparison(i, met));
            c.key_taken = saved.key_taken(&c);
            let mut reasons = vec![];
            let (mut need, mut state) = (Need::New, IntakeState::Selected);
            if let (Met::File, Some(i)) = (met, matched) {
                let title = &summary(saved.records[i].0).0;
                reasons.push(words.with("intake-existing-pdf", &[("title", title)]));
                (need, state) = (Need::Decision, IntakeState::Available);
            } else if met == Met::Same {
                (need, state) = (Need::Nothing, IntakeState::Blocked);
            } else {
                if met == Met::Alike {
                    reasons.push(words.get("intake-alike"));
                }
                if let Ok(Some(key)) = c.record.citation_key()
                    && (!keys.insert(key.to_lowercase()) || c.key_taken)
                {
                    reasons.push(words.get("intake-key"));
                }
                if c.repeat {
                    reasons.push(words.get("intake-repeat"));
                }
                let guess = c.lines.iter().any(|line| self.proposal.inputs.guessed.contains(line));
                if guess {
                    reasons.push(words.get("intake-guess"));
                }
                if c.repeat || met == Met::Alike || guess {
                    (need, state) = (Need::Decision, IntakeState::Available);
                }
            }
            let left_out = before.as_ref().is_some_and(|before| before.unlisted);
            if state != IntakeState::Blocked
                && !left_out
                // The person ticked the words, not the work that was found for them.
                && !c.lines.iter().any(|line| self.fresh_guesses.contains(line))
                && let Some(before) = &before
            {
                state = if before.ticked && before.compared == c.compared && before.repeat == c.repeat {
                    IntakeState::Selected
                } else {
                    IntakeState::Available
                };
            }
            let unfinished = c.unfinished() && met != Met::Same;
            if unfinished {
                need = Need::Decision;
                reasons.insert(
                    0,
                    words.get(if c.untitled {
                        "intake-pdf-untitled"
                    } else {
                        "intake-pending"
                    }),
                );
                if c.lines.is_empty() && !c.untitled {
                    state = IntakeState::Blocked;
                } else if c.untitled && before.is_none() && !alone && state == IntakeState::Selected {
                    // A folder of scans can be saved without a title for each.
                    state = IntakeState::Available;
                }
            }
            if !common {
                reasons.extend(c.source.clone());
            }
            reasons.push(c.note.clone());
            reasons.retain(|reason| !reason.is_empty());
            counts[need as usize] += 1;
            let row = IntakeRow {
                heading: String::new(),
                weight: usize::from(state != IntakeState::Blocked),
                comparison: vec![],
                existing: c.compared.as_ref().map(|(item, ..)| item.clone()),
                draft: before.map(|b| b.draft).unwrap_or_default(),
                title_prompt: (unfinished && (c.untitled || !c.lines.is_empty()))
                    .then(|| words.get("home-local-title")),
                title: summary(&c.record).0,
                reason: reasons.join(" · "),
                state,
                details: vec![],
            };
            found.push((need, c, row, left_out, matched));
        }
        found.sort_by_key(|entry| entry.0);
        let mut rows = vec![];
        let mut previous = None;
        let more = found.len().saturating_sub(MAX_ROWS);
        for (index, (need, c, mut row, left_out, matched)) in found.into_iter().enumerate() {
            if index < MAX_ROWS {
                // Left out before it had a row of its own, it stays so.
                if left_out && row.state == IntakeState::Selected {
                    row.state = IntakeState::Available;
                }
                if previous != Some(need) {
                    row.heading = words.get(match need {
                        Need::Decision => "intake-decisions",
                        Need::New => "intake-new",
                        Need::Nothing => "intake-existing",
                    });
                    previous = Some(need);
                }
                if let Some(i) = matched {
                    row.comparison = fields::details(saved.records[i].0, words, std::iter::empty());
                }
                row.details = fields::details(&c.record, words, std::iter::empty());
                row.details.extend(c.files.iter().map(|file| RecordProperty {
                    label: words.get("home-local-pdf"),
                    value: labels.get(&file.path).cloned().unwrap_or_else(|| label(&file.path)),
                    link: None,
                }));
                rows.push(row);
            } else if row.state == IntakeState::Selected && need != Need::Decision {
                // Nothing that needs the person's decision is saved unseen.
                self.proposal.rest.push(index);
            }
            self.proposal.candidates.push(c);
        }
        self.proposal.listed = rows.len();
        if more > 0 {
            let saves = self.proposal.rest.len();
            rows.push(IntakeRow {
                heading: words.get("intake-more"),
                weight: saves,
                comparison: vec![],
                existing: None,
                draft: String::new(),
                title_prompt: None,
                title: words.counted("intake-rest", &[("count", more)]),
                reason: words.counted("intake-rest-reason", &[("saves", saves), ("left", more - saves)]),
                state: if saves == 0 {
                    IntakeState::Blocked
                } else if decided.without_rest {
                    IntakeState::Available
                } else {
                    IntakeState::Selected
                },
                details: vec![],
            });
        }
        Ok((rows, counts))
    }
}

/// What a work asks of the person, in the order a review lists them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Decision,
    New,
    Nothing,
}

/// The decisions of a review that is read again.
struct Earlier {
    works: Vec<Decided>,
    taken: Vec<bool>,
    known: Known,
    exact: HashMap<String, Vec<usize>>,
    leads: BTreeMap<Lead, Vec<usize>>,
    files: HashMap<PathBuf, Vec<usize>>,
}
impl Earlier {
    fn new(works: Vec<Decided>) -> Self {
        let mut all = Self {
            taken: vec![false; works.len()],
            works: vec![],
            known: Known::default(),
            exact: HashMap::new(),
            leads: BTreeMap::new(),
            files: HashMap::new(),
        };
        for (place, one) in works.iter().enumerate() {
            // Only an entry of a file is known by what it says. A row that came
            // from a line or a PDF never gives its tick to another of its title.
            if one.origin == Origin::Entry {
                all.known.add(place, &one.same);
            }
            all.exact.entry(json!(one.record).to_string()).or_default().push(place);
            for lead in &one.leads {
                all.leads.entry(lead.clone()).or_default().push(place);
            }
            for file in &one.files {
                all.files.entry(file.clone()).or_default().push(place);
            }
        }
        all.works = works;
        all
    }
    /// The rows that came from what `c` came from: the same bytes or line, or
    /// else a file at the same place.
    fn origins(&self, c: &Candidate) -> Vec<usize> {
        let gather = |places: &mut dyn Iterator<Item = &Vec<usize>>| -> Vec<usize> {
            places.flatten().copied().collect::<BTreeSet<_>>().into_iter().collect()
        };
        let by_lead = gather(&mut c.leads().filter_map(|lead| self.leads.get(&lead)));
        if by_lead.is_empty() {
            gather(&mut c.files.iter().filter_map(|file| self.files.get(&file.path)))
        } else {
            by_lead
        }
    }
    fn free(&self, places: &[usize], wanted: impl Fn(&Decided) -> bool) -> Option<usize> {
        let mut places = places.iter().copied();
        places.find(|&place| !self.taken[place] && wanted(&self.works[place]))
    }
    /// For each work the decision about this very work, then about the same work
    /// from the same place, then about the only entry it can be. A closer claim
    /// goes first, so no other work takes a decision before the one it was made
    /// for. What is left follows what it came from, and stays unticked if any of
    /// that was.
    fn take<'a>(mut self, found: impl Iterator<Item = &'a Candidate>) -> Vec<Option<Kept>> {
        let found: Vec<_> = found.collect();
        if self.works.is_empty() {
            return found.iter().map(|_| None).collect();
        }
        let origins: Vec<_> = found.iter().map(|c| self.origins(c)).collect();
        type Claim = fn(&Earlier, &Candidate, &[usize]) -> Option<usize>;
        let claims: [Claim; 3] = [
            |all, c, from| {
                let said = all.exact.get(&json!(c.record).to_string())?;
                let both: Vec<_> = said.iter().copied().filter(|place| from.contains(place)).collect();
                let entry = |one: &Decided| c.origin == Origin::Entry && one.origin == Origin::Entry;
                all.free(&both, |_| true).or_else(|| all.free(said, entry))
            },
            |all, c, from| all.free(from, |one| one.same.matches(&c.same)),
            |all, c, from| {
                if c.origin != Origin::Entry || !from.is_empty() {
                    return None;
                }
                let left = |place: usize| (!all.taken[place]).then_some(&all.works[place].same);
                let place = all.known.find(&c.same, left)?;
                let other = all.known.find(&c.same, |next| left(next).filter(|_| next != place));
                other.is_none().then_some(place)
            },
        ];
        let mut decisions = vec![None; found.len()];
        for claim in claims {
            for ((c, from), one) in found.iter().zip(&origins).zip(&mut decisions) {
                if one.is_none()
                    && let Some(place) = claim(&self, c, from)
                {
                    self.taken[place] = true;
                    *one = Some(place);
                }
            }
        }
        for (from, one) in origins.iter().zip(&mut decisions).filter(|(_, one)| one.is_none()) {
            let unticked = from.iter().find(|&&place| !self.works[place].kept.ticked);
            *one = unticked.or(from.first()).copied();
        }
        decisions
            .into_iter()
            .zip(found)
            .map(|(place, candidate)| {
                let earlier = &self.works[place?];
                let mut kept = earlier.kept.clone();
                // A reused path can preserve an exclusion, never a title or approval for a different scan.
                if candidate.origin == Origin::Pdf && !candidate.leads().any(|lead| earlier.leads.contains(&lead)) {
                    kept.draft.clear();
                    kept.ticked = false;
                }
                Some(kept)
            })
            .collect()
    }
}

fn local_record(csl: Csl) -> Record {
    Record {
        id: ItemRef {
            library: online::lookup_library(),
            key: "intake".into(),
        },
        csl,
        citation_keys: vec![],
        aliases: vec![],
        warnings: vec![],
        identifiers: vec![],
        added_at: None,
    }
}

impl Proposal {
    /// Every work the ticked rows stand for.
    fn picked(&self, picks: &[usize]) -> Result<Vec<usize>> {
        let bad = || EngineError::from(ErrorCode::BadInput);
        let mut rows = BTreeSet::new();
        let mut works = vec![];
        for &pick in picks {
            if !rows.insert(pick) {
                return Err(bad());
            }
            if pick < self.listed && !matches!(self.candidates[pick].compared, Some((_, _, Met::Same))) {
                works.push(pick);
            } else if pick == self.listed && !self.rest.is_empty() {
                works.extend(&self.rest);
            } else {
                return Err(bad());
            }
        }
        Ok(works)
    }
    /// What it takes to read this review again without losing a decision.
    pub(super) fn again(&self, revision: u64, picks: &[usize]) -> Result<(Inputs, Decisions)> {
        if self.revision != revision {
            return Err(stale());
        }
        let ticked = self.picked(picks)?;
        let ticked = ticked.iter().filter_map(|&pick| self.candidates.get(pick));
        let inputs = Inputs {
            ticked: Some(ticked.flat_map(Candidate::leads).collect()),
            ..self.inputs.clone()
        };
        let without_rest = !self.rest.is_empty() && !picks.contains(&self.listed);
        let decided = |index: usize, unlisted| {
            let c = &self.candidates[index];
            Decided {
                record: c.record.clone(),
                same: c.same.clone(),
                leads: c.leads().collect(),
                files: c.files.iter().map(|file| file.path.clone()).collect(),
                origin: c.origin,
                kept: Kept {
                    draft: String::new(),
                    compared: c.compared.clone(),
                    repeat: c.repeat,
                    ticked: picks.contains(&index),
                    unlisted,
                },
            }
        };
        let mut works: Vec<_> = (0..self.listed).map(|index| decided(index, false)).collect();
        if without_rest {
            works.extend(self.rest.iter().map(|&index| decided(index, true)));
        }
        Ok((inputs, Decisions { works, without_rest }))
    }

    pub(super) fn titled(&self, revision: u64, picks: &[usize], titles: &[String]) -> Result<(Inputs, Decisions)> {
        let (mut inputs, decided) = self.again(revision, picks)?;
        inputs.send_nothing();
        if titles.len() != picks.len() {
            return Err(ErrorCode::BadInput.into());
        }
        for (&index, title) in picks.iter().zip(titles) {
            let Some(c) = self.candidates.get(index).filter(|c| c.unfinished()) else {
                continue;
            };
            let title = title.trim();
            if title.is_empty() || title.len() > 4096 || online::lookup_input::identifier_title(title) {
                return Err(ErrorCode::BadInput.into());
            }
            let mut record = c.record.clone();
            record.csl.insert("title".into(), json!(title));
            for line in &c.lines {
                inputs.found.insert(line.clone(), record.clone());
                inputs.guessed.remove(line);
            }
            for file in &c.files {
                inputs.named.insert(file.hash.clone(), title.to_owned());
            }
        }
        Ok((inputs, decided))
    }

    /// The ticked works as they will be written, unless what the person decided
    /// on is no longer so.
    fn chosen(
        &self,
        work: &Work,
        picks: &[usize],
        there: &[Arc<SnapshotObject>],
    ) -> std::result::Result<Vec<NewWork>, WriteError> {
        let saved = Saved::of(there, work, &self.candidates);
        let mut picks = picks.to_vec();
        // The first to state a key keeps it, as the review said.
        picks.sort_by_key(|&pick| self.candidates[pick].order);
        let mut works = Vec::with_capacity(picks.len());
        for pick in picks {
            work.cancel.check().map_err(|_| WriteProblem::Cancelled)?;
            let c = &self.candidates[pick];
            let (met, matched) = saved.match_record(c);
            if matched.map(|i| saved.comparison(i, met)) != c.compared || saved.key_taken(c) != c.key_taken {
                return Err(WriteProblem::Changed.into());
            }
            let mut pdfs = vec![];
            for file in &c.files {
                let data = bytes(&file.path, work);
                // Cancelling is not a changed file.
                work.cancel.check().map_err(|_| WriteProblem::Cancelled)?;
                let data = data.ok().filter(|data| Fingerprint::of_bytes(data) == file.hash);
                pdfs.push(crate::write::Pdf {
                    title: label(&file.path),
                    bytes: data.ok_or(WriteProblem::Changed)?,
                });
            }
            let mut fields = c.record.csl.to_map();
            // No field of its own holds an arXiv number, so its page does.
            if !fields.contains_key("URL")
                && let Some(page) = c.record.identifiers.iter().find_map(Identifier::public_link)
            {
                fields.insert("URL".into(), json!(page));
            }
            works.push(NewWork {
                fields,
                key: c.record.citation_key().ok().flatten().map(str::to_owned),
                apart: c.repeat || matches!(met, Met::Alike | Met::File),
                pdfs,
            });
        }
        Ok(works)
    }
}

impl Work {
    pub(super) fn save_intake(
        &self,
        revision: u64,
        picks: &[usize],
    ) -> std::result::Result<std::result::Result<HomeResult, String>, WriteError> {
        let mut pending = self.intake.recover_lock();
        let Some(proposal) = pending.as_ref().filter(|proposal| proposal.revision == revision) else {
            return Ok(Err(self.words.error(stale())));
        };
        let picks = match proposal.picked(picks) {
            Ok(picks) if !picks.is_empty() => picks,
            Ok(_) => return Ok(Err(self.words.error(ErrorCode::BadInput.into()))),
            Err(error) => return Ok(Err(self.words.error(error))),
        };
        if proposal.sources.iter().any(|(path, read)| !read.is_current(path)) {
            return Err(WriteProblem::Changed.into());
        }
        if picks.iter().any(|&i| proposal.candidates[i].unfinished()) {
            return Ok(Err(self.words.get("picker-flag-needs-title")));
        }
        if self.engine.add_library() != proposal.library {
            return Err(WriteProblem::Changed.into());
        }
        let library = proposal.library.as_ref().ok_or(WriteProblem::NoTarget)?;
        let destination = self.engine.add_destination(&self.settings, Some(library))?;
        if matches!(destination, Destination::Zotero { .. }) && picks.len() > crate::write::MAX_ZOTERO {
            let most = crate::write::MAX_ZOTERO.to_string();
            return Ok(Err(self.words.with("intake-zotero-limit", &[("count", &most)])));
        }
        let choose = |there: &[Arc<SnapshotObject>]| proposal.chosen(self, &picks, there);
        let added = self
            .engine
            .add_works(&self.settings, &destination, choose, &self.cancel)?;
        let action = if picks.len() == 1 {
            "home-add-reference"
        } else {
            "home-local-import"
        };
        pending.take();
        Ok(Ok(self.added(added, action)))
    }
}
