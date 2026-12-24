//! Only the connection retains the proposed records and file locations.
//! A save may select offered rows and choices, never supply replacement data.
use super::*;
use crate::chosen;
use crate::{library::store, online, write::Identity};
use ibis_core::contract::{Attachment, Availability, Fingerprint, LibraryId};
use ibis_core::identifier::Identifier;
use ibis_os::sync::MutexExt;
use ibis_sources::{
    LoadedLibrary, SourceRevision, WarningCode,
    pdf::{PdfReader, Refusal},
    zotero_local::closed::resident_folder,
};
use rusqlite::Connection;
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
    pub destination: Option<HomeLibraryItem>,
    /// Whether what a PDF holds, and prose, may be sent to find details.
    pub online: bool,
    /// What the rows the person ticked came from, once they were shown any.
    /// Nothing else is sent when the inputs are read again.
    ticked: Option<BTreeSet<Lead>>,
    /// What was found already, by what was asked for it. Never asked twice.
    found: BTreeMap<String, Record>,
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
    pub fn given(
        paths: Vec<String>,
        text: String,
        destination: Option<HomeLibraryItem>,
    ) -> std::result::Result<Self, EngineError> {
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
            destination,
            online: false,
            ticked: None,
            found: BTreeMap::new(),
        })
    }
}

pub(in crate::home) struct Proposal {
    revision: u64,
    inputs: Inputs,
    sources: BTreeMap<PathBuf, SourceRevision>,
    candidates: Vec<Candidate>,
    /// How many of them have a row of their own, in the same order.
    listed: usize,
    /// What the one row for the others saves.
    rest: Vec<IntakePick>,
}

struct Pdf {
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
    pick: Option<IntakePick>,
    /// Left out with the row for the works not listed.
    unlisted: bool,
}
impl Decided {
    fn kept(&self) -> Kept {
        Kept {
            pick: self.pick.clone(),
            unlisted: self.unlisted,
        }
    }
}
/// What of it a row takes on when the inputs are read again.
struct Kept {
    pick: Option<IntakePick>,
    unlisted: bool,
}
#[derive(Default)]
pub(super) struct Decisions {
    works: Vec<Decided>,
    /// The person left out the row for the works not listed. It can be ticked again.
    without_rest: bool,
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
    /// Disagrees with a work above that seems to be the same one.
    repeat: bool,
    note: String,
    /// The saved work it matches, as it was when the person reviewed it.
    target: Option<Target>,
    /// The key it states belonged to another reference then.
    key_taken: bool,
    /// What the person could choose: `None` to save it as it is, nothing at all
    /// when its row could not be ticked.
    offered: Vec<Option<IntakeChoice>>,
    /// Its place in what was read. The first to state a key keeps it.
    order: usize,
    /// The entries of files it came from, each with what it said.
    entries: Vec<(ItemRef, merge::Base)>,
}
impl Candidate {
    fn key_taken(&self, keys: &crate::write::ImportKeys) -> bool {
        matches!(self.record.citation_key(), Ok(Some(key)) if keys.taken(key))
    }
    /// Everything it came from that can be looked up.
    fn leads(&self) -> impl Iterator<Item = Lead> + '_ {
        let files = self.files.iter().map(|file| Lead::File(file.hash.clone()));
        files.chain(self.lines.iter().cloned().map(Lead::Line))
    }
}
#[derive(PartialEq, Eq)]
struct Target {
    id: ItemRef,
    /// Its revision and the files it had.
    seen: Vec<Fingerprint>,
    trashed: bool,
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

/// Saved works a candidate can match, in library order.
struct Works<'a> {
    works: Vec<(Identity, &'a Record)>,
    known: Known,
}
impl<'a> Works<'a> {
    fn of(objects: &'a [LibraryObject], wanted: impl Fn(&Record) -> bool) -> Self {
        let works: Vec<_> = objects
            .iter()
            .filter_map(LibraryObject::as_record)
            .filter(|record| wanted(record))
            .map(|record| (Identity::of(record), record))
            .collect();
        let mut known = Known::default();
        for (place, (same, _)) in works.iter().enumerate() {
            known.add(place, same);
        }
        Self { works, known }
    }
    fn shown(objects: &'a [LibraryObject], review: &merge::Review) -> Self {
        Self::of(objects, |record| review.resolve(&record.id) == Some(&record.id))
    }
    /// Also one whose source is no longer here: a document may cite it.
    fn trashed(objects: &'a [LibraryObject], review: &merge::Review) -> Self {
        Self::of(objects, |record| review.trashed.contains(&record.id))
    }
    fn matching(&self, same: &Identity) -> Option<&'a Record> {
        self.find(same, |_| true)
    }
    fn find(&self, same: &Identity, wanted: impl Fn(&Record) -> bool) -> Option<&'a Record> {
        let place = self.known.find(same, |place| {
            let (other, record) = &self.works[place];
            wanted(record).then_some(other)
        });
        place.map(|place| self.works[place].1)
    }
    /// The same work in the Trash. Taking it back out lets documents that cite
    /// it find it again. A work that states a key of its own, free to use, is
    /// new instead, and so is one whose old key is another reference's now.
    fn returning(
        &self,
        c: &Candidate,
        keys: &crate::write::ImportKeys,
        active: &crate::write::ImportKeys,
    ) -> Option<&'a Record> {
        let stated = c.record.citation_key().ok().flatten();
        self.find(&c.same, |record| {
            stated.is_none_or(|key| record.answers_to(key) || keys.taken(key))
                && !record.lookup_keys().any(|key| active.taken(key))
        })
    }
}

/// The files each work has, by what they hold.
struct Held(HashMap<ItemRef, Vec<Fingerprint>>);
impl Held {
    fn of(objects: &[LibraryObject], review: &merge::Review) -> Self {
        let mut held: HashMap<_, Vec<_>> = HashMap::new();
        for object in objects {
            if let LibraryObject::Attachment(a) = object
                && review.resolve(&a.id) == Some(&a.id)
                && let (Some(parent), Some(hash)) = (&a.parent, &a.content_hash)
            {
                held.entry(parent.clone()).or_default().push(hash.clone());
            }
        }
        Self(held)
    }
    fn has(&self, work: &ItemRef, hash: &Fingerprint) -> bool {
        self.0.get(work).is_some_and(|files| files.contains(hash))
    }
}

/// The saved work a candidate belongs to.
struct Saved<'a> {
    shown: Works<'a>,
    trashed: Works<'a>,
    keys: crate::write::ImportKeys,
    /// Only those of the references shown.
    active: crate::write::ImportKeys,
}
impl<'a> Saved<'a> {
    fn of(objects: &'a [LibraryObject], review: &merge::Review) -> Self {
        let shown = Works::shown(objects, review);
        let mut active = crate::write::ImportKeys::default();
        for (_, record) in &shown.works {
            active.reserve(record);
        }
        Self {
            shown,
            trashed: Works::trashed(objects, review),
            keys: names(objects),
            active,
        }
    }
    /// For a PDF, the only reference shown that already has this very file.
    fn holder(&self, c: &Candidate, held: &Held) -> Option<&'a Record> {
        let (Origin::Pdf, [file]) = (c.origin, c.files.as_slice()) else {
            return None;
        };
        let records = self.shown.works.iter().map(|(_, record)| *record);
        let mut holders = records.filter(|record| held.has(&record.id, &file.hash));
        holders.next().filter(|_| holders.next().is_none())
    }
    fn target(&self, c: &Candidate, held: &Held, review: &merge::Review) -> Result<Option<Target>> {
        // The same identifier in the Trash says more than the same title here.
        let exact = |record: &&Record| {
            let other = Identity::of(record);
            other.shares_identifier(&c.same) && !other.contradicts(&c.same)
        };
        let shown = self.shown.matching(&c.same);
        let holder = shown.is_none().then(|| self.holder(c, held)).flatten();
        let gone = || self.trashed.returning(c, &self.keys, &self.active);
        let (record, trashed) = match (shown.or(holder), shown.filter(exact).or(holder)) {
            (_, Some(record)) => (record, false),
            (Some(record), None) => gone().filter(exact).map_or((record, false), |gone| (gone, true)),
            (None, None) => match gone() {
                Some(record) => (record, true),
                None => return Ok(None),
            },
        };
        let mut seen = vec![review.revision(&record.id).ok_or_else(stale_edit)?.clone()];
        seen.extend(held.0.get(&record.id).into_iter().flatten().cloned());
        Ok(Some(Target {
            id: record.id.clone(),
            seen,
            trashed,
        }))
    }
}

/// Every key a reference has or had, also one that is away with its source or in
/// the Trash: a document may still cite it.
fn names(objects: &[LibraryObject]) -> crate::write::ImportKeys {
    let mut keys = crate::write::ImportKeys::default();
    for record in objects.iter().filter_map(LibraryObject::as_record) {
        keys.reserve(record);
    }
    keys
}
/// The reference a chosen PDF is attached to: the one named, or the one whose
/// PDF it replaces.
fn attach_to<'a>(target: &'a HomeLibraryItem, objects: &'a [LibraryObject], revs: &Revisions) -> Result<&'a Record> {
    let review = revs.review;
    if revs.get(&target.item)? != target.revision || review.resolve(&target.item) != Some(&target.item) {
        return Err(stale_edit());
    }
    let id = parent(objects, &target.item).unwrap_or(&target.item);
    objects
        .iter()
        .filter_map(LibraryObject::as_record)
        .find(|r| &r.id == id && review.resolve(id) == Some(id) && !revs.key_only(id))
        .ok_or_else(stale_edit)
}
fn label(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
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
    pub(super) fn read_intake(
        &self,
        inputs: Inputs,
        again: Option<&'static str>,
        decided: Decisions,
    ) -> Result<HomeResult> {
        let mut read = Read {
            work: self,
            bytes: 0,
            unreadable: vec![],
            unread: 0,
            no_pdf: 0,
            limited: false,
            cut: false,
            look_up: false,
            attached: Default::default(),
            pdfs: HashMap::new(),
            known: Known::default(),
            proposal: Proposal {
                revision: self.revision,
                inputs,
                sources: Default::default(),
                candidates: vec![],
                listed: 0,
                rest: vec![],
            },
        };
        read.inputs()?;
        self.cancel.check()?;
        let again = again.or_else(|| read.lost_a_ticked_file().then_some("intake-changed"));
        let root = crate::settings::library_root(&self.settings)?;
        let mut rows = if let Some(db) = LocalLibrary::existing(&root)? {
            let db = db.unchecked_transaction().map_err(unavailable)?;
            let id: String = db
                .query_row("SELECT id FROM library", [], |row| row.get(0))
                .map_err(unavailable)?;
            let id = LibraryId::new(&id).map_err(unavailable)?;
            let mut objects = read_objects(&db, &id)?;
            let review = merge::review_objects(&db, &id, &objects)?;
            review.follow(&mut objects);
            let revs = Revisions::new(&db, &review, &objects)?;
            read.compare(&objects, &review, Some(&revs), decided)?
        } else {
            read.compare(&[], &merge::Review::default(), None, decided)?
        };
        let held = (read.proposal.candidates.iter())
            .filter(|c| c.target.as_ref().is_some_and(|target| !target.trashed))
            .count();
        let counts = [
            ("new", read.proposal.candidates.len() - held),
            ("held", held),
            ("unread", read.unread),
        ];
        rows.append(&mut read.unreadable);
        let mut message = vec![];
        if let Some(why) = again {
            message.push(self.words.get(why));
        }
        if rows.len() > 1 {
            message.push(self.words.counted("intake-summary", &counts));
            if read.no_pdf > 0 {
                message.push(self.words.counted("intake-no-pdf", &[("count", read.no_pdf)]));
            }
        }
        let result = IntakeReview {
            revision: self.revision,
            rows,
            message: (!message.is_empty()).then(|| message.join(" ")),
            look_up: read.look_up.then(|| self.words.get("picker-online-lookup")),
            save: self.words.get("home-local-save"),
        };
        // Until here an earlier review stays valid, so a cancelled read loses nothing.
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
            title,
            reason: self.work.words.get(reason),
            state: IntakeState::Unreadable,
            details: vec![],
            choices: vec![],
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
        let entry = source.filter(|_| origin == Origin::Entry);
        let entries = entry.map(|_| (record.id.clone(), merge::Base::of(&record)));
        if field(&record, "type").is_empty() {
            record.csl.insert("type".into(), json!(fields::DEFAULT_TYPE));
        }
        for key in ["id", "file", "citation-key"] {
            record.csl.remove(key);
        }
        let same = Identity::of(&record);
        if summary(&record).0.trim().is_empty() {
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
            repeat: false,
            note,
            target: None,
            key_taken: false,
            offered: vec![],
            order: self.proposal.candidates.len(),
            entries: entries.into_iter().collect(),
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
                one.entries.append(&mut found.entries);
                return;
            }
            found.repeat = true;
        }
        self.known.add(works.len(), &found.same);
        for file in &found.files {
            self.pdfs.entry(file.hash.clone()).or_insert(works.len());
        }
        works.push(found);
    }
    fn inputs(&mut self) -> Result<()> {
        let Inputs {
            paths,
            text,
            destination,
            ..
        } = self.proposal.inputs.clone();
        if destination.is_some() {
            let [file] = paths.as_slice() else {
                return Err(ErrorCode::BadInput.into());
            };
            let file = file
                .as_ref()
                .map_err(|_| EngineError::because(ErrorCode::BadInput, ErrorReason::LinkRefused))?;
            if !pdf(file) || !text.is_empty() {
                return Err(ErrorCode::BadInput.into());
            }
            self.document(file);
            return Ok(());
        }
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
        let typed = details.container.is_some();
        let arxiv = |id| format!("arXiv:{id}");
        let stated = details.doi.or(details.arxiv.map(arxiv));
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
        // A file being attached needs no details of its own.
        let known = stated.is_some() || !printed.is_empty();
        let mut found = None;
        if self.proposal.inputs.destination.is_some() || !known {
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
            let this = Identity::of(&local_record(fields.clone().into()));
            for id in printed {
                let record = self.lookup(&id, send);
                self.look_up |= record.is_none();
                if let Some(Ok(record)) = record
                    && this.matches(&Identity::of(&record))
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
        if !send {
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
        let found = if self.proposal.inputs.online {
            online::lookup_input::record(engine, &request, cancel)
        } else {
            online::lookup_input::named(engine, &request, cancel).transpose()?
        };
        let record = found
            .and_then(|(value, _)| online::lookup_snapshot(&value))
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
        }
        Some(record)
    }
    fn paste(&mut self, line: &str) {
        let send = self.proposal.inputs.may_send(&Lead::Line(line.to_owned()));
        let lines = vec![line.to_owned()];
        match self.lookup(line, send) {
            Some(Ok(record)) => self.offer_from(record, None, vec![], lines, Origin::Entry, String::new()),
            other => {
                let note = match other {
                    Some(Err(note)) => note,
                    _ if !self.work.engine.online_actions_enabled() => self.work.words.get("ai-add-online-off"),
                    _ => {
                        self.look_up = true;
                        String::new()
                    }
                };
                let id = ibis_core::identifier::parse_lookup(line);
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
                self.offer_from(local_record(fields), None, vec![], lines, Origin::Line, note)
            }
        }
    }
    fn compare(
        &mut self,
        objects: &[LibraryObject],
        review: &merge::Review,
        revs: Option<&Revisions>,
        decided: Decisions,
    ) -> Result<Vec<IntakeRow>> {
        use IntakeChoice::*;
        let words = self.work.words;
        let mut saved = Saved::of(objects, review);
        let held = Held::of(objects, review);
        let records: HashMap<_, _> = (objects.iter().filter_map(LibraryObject::as_record))
            .map(|record| (&record.id, record))
            .collect();
        let destination = self.proposal.inputs.destination.as_ref();
        let mut found = vec![];
        for mut c in std::mem::take(&mut self.proposal.candidates) {
            self.work.cancel.check()?;
            if destination.is_none() {
                c.target = saved.target(&c, &held, review)?;
            }
            c.key_taken = c.key_taken(&saved.keys);
            found.push((Need::New, c));
        }
        // Works that would each complete one saved reference: only the person
        // knows which of them it is.
        let mut fits: HashMap<ItemRef, usize> = HashMap::new();
        for target in found.iter().filter_map(|(_, c)| c.target.as_ref()) {
            *fits.entry(target.id.clone()).or_default() += 1;
        }
        let decided_before = Earlier::new(decided.works).take(found.iter().map(|(_, c)| c));
        let mut rows = vec![];
        let mut unlisted = vec![];
        for ((need, c), before) in found.iter_mut().zip(decided_before) {
            self.work.cancel.check()?;
            c.repeat |= c.target.as_ref().is_some_and(|target| fits[&target.id] > 1);
            let mut row = IntakeRow {
                title: summary(&c.record).0,
                reason: String::new(),
                state: IntakeState::Selected,
                details: vec![],
                choices: vec![],
            };
            let mut reasons = vec![];
            if let Some(target) = destination {
                let record = attach_to(target, objects, revs.ok_or_else(stale_edit)?)?;
                let replaces = record.id != target.item;
                reasons.push(words.get(if replaces { "intake-replace" } else { "intake-attach" }));
                reasons.push(summary(record).0);
                if c.files.iter().all(|f| held.has(&record.id, &f.hash)) {
                    row.state = IntakeState::Unreadable;
                    reasons.push(words.get("intake-existing"));
                }
            } else if let Some(target) = &c.target {
                let prior = records.get(&target.id).copied().ok_or_else(stale_edit)?;
                let mut filled = prior.clone();
                fill(&mut filled, &c.record);
                let adds = !revs.is_some_and(|r| r.key_only(&target.id))
                    && (filled != *prior || c.files.iter().any(|f| !held.has(&target.id, &f.hash)));
                let first = if target.trashed {
                    "intake-restore"
                } else {
                    "intake-fill"
                };
                for (choice, word) in [(Fill, first), (Both, "intake-both")] {
                    if target.trashed || adds || choice == Both {
                        let label = words.get(word);
                        row.choices.push(IntakeOption { choice, label });
                    }
                }
                let differs = disagree(&c.record, prior);
                *need = match (differs, adds || target.trashed) {
                    (true, _) => Need::Decision,
                    (false, true) => Need::Details,
                    (false, false) => Need::Nothing,
                };
                // With another identifier it is likely another paper.
                if !adds && !target.trashed || c.same.contradicts(&Identity::of(prior)) {
                    row.state = IntakeState::Available;
                }
                reasons.push(words.get(target.reason(differs)));
            } else {
                reasons.push(words.get("intake-new"));
                if let Ok(Some(key)) = c.record.citation_key()
                    && saved.keys.taken(key)
                {
                    reasons.push(words.get("intake-key"));
                }
                saved.keys.reserve(&c.record);
            }
            if c.repeat {
                *need = Need::Decision;
                row.state = IntakeState::Available;
                reasons.push(words.get("intake-repeat"));
            }
            let left_out = before.as_ref().is_some_and(|before| before.unlisted);
            unlisted.push(left_out);
            if row.state != IntakeState::Unreadable
                && !left_out
                && let Some(before) = before
            {
                let choice = before.pick.as_ref().and_then(|pick| pick.choice);
                let offered = match choice {
                    Some(choice) => row.choices.iter().any(|option| option.choice == choice),
                    None => row.choices.is_empty(),
                };
                if before.pick.is_none() {
                    row.state = IntakeState::Available;
                } else if offered {
                    row.state = IntakeState::Selected;
                    // Every app starts on the first choice.
                    row.choices.sort_by_key(|option| Some(option.choice) != choice);
                }
            }
            c.offered = match row.state {
                IntakeState::Unreadable => vec![],
                _ if row.choices.is_empty() => vec![None],
                _ => row.choices.iter().map(|option| Some(option.choice)).collect(),
            };
            reasons.extend(c.source.clone());
            reasons.push(c.note.clone());
            reasons.retain(|reason| !reason.is_empty());
            row.reason = reasons.join(" · ");
            rows.push(row);
        }
        // What needs a decision comes before what is simply new, and what changes
        // nothing comes last.
        let mut found: Vec<_> = found.into_iter().zip(rows.into_iter().zip(unlisted)).collect();
        found.sort_by_key(|((need, _), _)| *need);
        let mut rows = vec![];
        let more = found.len().saturating_sub(MAX_ROWS);
        for (index, ((need, c), (mut row, left_out))) in found.into_iter().enumerate() {
            if index < MAX_ROWS {
                // Left out before it had a row of its own, it stays so.
                if left_out && row.state == IntakeState::Selected {
                    row.state = IntakeState::Available;
                }
                let about = |record| fields::details(record, words, &[], review, &[], &[], &[]);
                row.details = about(&c.record);
                row.details.extend(c.files.iter().map(|file| RecordProperty {
                    label: words.get("home-local-pdf"),
                    value: file.path.display().to_string(),
                    link: None,
                }));
                if let Some(target) = &c.target {
                    let prior = records.get(&target.id).copied().ok_or_else(stale_edit)?;
                    row.details.push(RecordProperty {
                        label: words.get(target.reason(disagree(&c.record, prior))),
                        value: summary(prior).0,
                        link: None,
                    });
                    row.details.extend(about(prior));
                }
                rows.push(row);
            } else if row.state == IntakeState::Selected && need != Need::Decision {
                // Nothing that needs the person's decision is saved unseen.
                self.proposal.rest.push(IntakePick {
                    index,
                    choice: row.choices.first().map(|option| option.choice),
                });
            }
            self.proposal.candidates.push(c);
        }
        self.proposal.listed = rows.len();
        if more > 0 {
            let saves = self.proposal.rest.len();
            rows.push(IntakeRow {
                title: words.counted("intake-rest", &[("count", more)]),
                reason: words.counted("intake-rest-reason", &[("saves", saves), ("left", more - saves)]),
                state: if saves == 0 {
                    IntakeState::Unreadable
                } else if decided.without_rest {
                    IntakeState::Available
                } else {
                    IntakeState::Selected
                },
                details: vec![],
                choices: vec![],
            });
        }
        Ok(rows)
    }
}

/// What a work asks of the person, in the order a review lists them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Need {
    Decision,
    Details,
    New,
    Nothing,
}

impl Target {
    fn reason(&self, differs: bool) -> &'static str {
        match (self.trashed, differs) {
            (true, _) => "intake-trashed",
            (_, true) => "intake-conflict",
            _ => "intake-existing",
        }
    }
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
        let mut decisions: Vec<Option<Kept>> = found.iter().map(|_| None).collect();
        for claim in claims {
            for ((c, from), one) in found.iter().zip(&origins).zip(&mut decisions) {
                if one.is_none()
                    && let Some(place) = claim(&self, c, from)
                {
                    self.taken[place] = true;
                    *one = Some(self.works[place].kept());
                }
            }
        }
        for (from, one) in origins.iter().zip(&mut decisions).filter(|(_, one)| one.is_none()) {
            let unticked = from.iter().find(|&&place| self.works[place].pick.is_none());
            *one = unticked.or(from.first()).map(|&place| self.works[place].kept());
        }
        decisions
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

pub(super) struct Done {
    pub affected: BTreeSet<ItemRef>,
    pub reverse: Vec<Reverse>,
    pub item: Option<ItemRef>,
    pub count: usize,
    /// The word for what was done, for Undo.
    pub action: &'static str,
}
impl Proposal {
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }
    /// Every work the ticked rows stand for.
    fn picked(&self, picks: &[IntakePick]) -> Result<Vec<IntakePick>> {
        let bad = || EngineError::from(ErrorCode::BadInput);
        let mut rows = BTreeSet::new();
        let mut works = vec![];
        for pick in picks {
            if !rows.insert(pick.index) {
                return Err(bad());
            }
            if pick.index < self.listed && self.candidates[pick.index].offered.contains(&pick.choice) {
                works.push(pick.clone());
            } else if pick.index == self.listed && !self.rest.is_empty() && pick.choice.is_none() {
                works.extend(self.rest.iter().cloned());
            } else {
                return Err(bad());
            }
        }
        Ok(works)
    }
    /// Whether these picks would make one reference of two different works.
    pub(super) fn joins_two_works(&self, picks: &[IntakePick]) -> Result<bool> {
        let picks = self.picked(picks)?;
        let mut fillers: HashMap<&ItemRef, Vec<&Identity>> = HashMap::new();
        for pick in picks.iter().filter(|pick| pick.choice == Some(IntakeChoice::Fill)) {
            let c = &self.candidates[pick.index];
            if let Some(target) = &c.target {
                let others = fillers.entry(&target.id).or_default();
                if others.iter().any(|other| !other.matches(&c.same)) {
                    return Ok(true);
                }
                others.push(&c.same);
            }
        }
        Ok(false)
    }
    /// What it takes to read this review again without losing a decision.
    pub(super) fn again(&self, revision: u64, picks: &[IntakePick]) -> Result<(Inputs, Decisions)> {
        if self.revision != revision {
            return Err(stale_edit());
        }
        let ticked = self.picked(picks)?;
        let ticked = ticked.iter().filter_map(|pick| self.candidates.get(pick.index));
        let inputs = Inputs {
            ticked: Some(ticked.flat_map(Candidate::leads).collect()),
            ..self.inputs.clone()
        };
        let mut picks: HashMap<_, _> = picks.iter().map(|pick| (pick.index, pick)).collect();
        let without_rest = !self.rest.is_empty() && !picks.contains_key(&self.listed);
        let mut decided = |index: usize, unlisted| {
            let c = &self.candidates[index];
            Decided {
                record: c.record.clone(),
                same: c.same.clone(),
                leads: c.leads().collect(),
                files: c.files.iter().map(|file| file.path.clone()).collect(),
                origin: c.origin,
                pick: picks.remove(&index).cloned(),
                unlisted,
            }
        };
        let mut works: Vec<_> = (0..self.listed).map(|index| decided(index, false)).collect();
        if without_rest {
            works.extend(self.rest.iter().map(|pick| decided(pick.index, true)));
        }
        Ok((inputs, Decisions { works, without_rest }))
    }

    pub(super) fn save(
        &self,
        work: &Work,
        tx: &Connection,
        library: &LibraryId,
        objects: &mut Vec<LibraryObject>,
        revs: &Revisions,
        picks: Vec<IntakePick>,
    ) -> Result<Done> {
        use IntakeChoice::*;
        let bad = || EngineError::from(ErrorCode::BadInput);
        let picks = self.picked(&picks)?;
        if picks.is_empty() {
            return Err(bad());
        }
        // Only a change to what the person decided on asks for another look.
        if self.sources.iter().any(|(path, read)| !read.is_current(path)) {
            return Err(stale_edit());
        }
        let destination = self.inputs.destination.as_ref();
        let attach = destination
            .map(|target| attach_to(target, objects, revs).map(|record| record.id.clone()))
            .transpose()?;
        let mut chosen = vec![];
        let mut held = Held::of(objects, revs.review);
        let Saved { mut keys, .. } = {
            let saved = Saved::of(objects, revs.review);
            for pick in picks {
                work.cancel.check()?;
                let c = self.candidates.get(pick.index).ok_or_else(bad)?;
                let target = match (&attach, &c.target, pick.choice) {
                    (Some(id), _, None) => Some((id.clone(), false)),
                    (None, None, None) | (None, Some(_), Some(Both)) => None,
                    (None, Some(target), Some(Fill)) if target.trashed || !revs.key_only(&target.id) => {
                        Some((target.id.clone(), target.trashed))
                    }
                    _ => return Err(bad()),
                };
                let same = || Ok::<_, EngineError>(saved.target(c, &held, revs.review)? == c.target);
                if attach.is_none() && (c.key_taken(&saved.keys) != c.key_taken || !same()?) {
                    return Err(stale_edit());
                }
                chosen.push((c, pick.choice, target));
            }
            saved
        };
        // The first new work to state a key keeps it, as the review said. One
        // saved beside the work it matches comes after, and a key made up last.
        chosen.sort_by_key(|(c, ..)| (c.target.is_some(), c.order));
        for (c, _, target) in &chosen {
            if target.is_none()
                && let Ok(Some(key)) = c.record.citation_key()
            {
                keys.expect(key);
            }
        }
        let mut places: HashMap<_, _> = (objects.iter().enumerate())
            .map(|(place, object)| (object.id().clone(), place))
            .collect();
        let root = crate::settings::library_root(&work.settings)?.join(ibis_os::paths::PROFILE);
        let mut changed = BTreeSet::new();
        let mut affected = BTreeSet::new();
        // Undo puts back what a work said before it goes back to the Trash.
        let (mut before, mut reverse) = (vec![], vec![]);
        let (mut kept, mut restored) = (BTreeSet::new(), BTreeSet::new());
        let mut item = None;
        let mut added = 0;
        for (c, choice, target) in chosen {
            work.cancel.check()?;
            let id = if let Some((id, trashed)) = target {
                let obj = &mut objects[*places.get(&id).ok_or_else(stale_edit)?];
                if trashed && restored.insert(id.clone()) {
                    merge::decide_in(tx, revs.review, &id, Decision::Trash(false))?;
                    reverse.push(Reverse::Trash(id.clone(), true));
                    // No source offers it any more: now it is the person's.
                    if revs.review.away.contains(&id)
                        && let Some(gone) = merge::own(tx, &id.key)?
                    {
                        reverse.push(Reverse::Source(id.clone(), gone));
                    }
                    affected.insert(id.clone());
                    changed.insert(id.clone());
                }
                let old = obj.clone();
                let LibraryObject::Record(record) = obj else {
                    return Err(bad());
                };
                // What Zotero says about its own reference stays Zotero's.
                if choice == Some(Fill) && !revs.key_only(&id) {
                    fill(record, &c.record);
                }
                if *obj != old {
                    merge::save(tx, obj)?;
                    if kept.insert(id.clone()) {
                        before.push(Reverse::Save(old));
                    }
                    affected.insert(id.clone());
                    changed.insert(id.clone());
                }
                id
            } else {
                let id = ItemRef {
                    library: library.clone(),
                    key: random_id()?,
                };
                let mut record = c.record.clone();
                record.id = id.clone();
                record.citation_keys.clear();
                record.aliases.clear();
                record.added_at = Some(jiff::Timestamp::now().to_string());
                keys.assign_shared(&mut record, &c.record)?;
                let object = LibraryObject::Record(record);
                merge::save(tx, &object)?;
                places.insert(id.clone(), objects.len());
                objects.push(object);
                reverse.push(Reverse::Trash(id.clone(), true));
                affected.insert(id.clone());
                changed.insert(id.clone());
                added += 1;
                id
            };
            for (entry, said) in c.entries.iter().filter(|_| !revs.key_only(&id)) {
                let LibraryObject::Record(record) = &objects[*places.get(&id).ok_or_else(stale_edit)?] else {
                    return Err(bad());
                };
                let named = record.citation_keys.first().map_or("", |key| &key.value);
                let said = serde_json::to_string(said).map_err(unavailable)?;
                tx.execute(
                    "INSERT OR REPLACE INTO imported VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![entry.library.as_str(), entry.key, id.key, said, named],
                )
                .map_err(unavailable)?;
            }
            for file in &c.files {
                let data = reread(&file.path, work)?;
                if Fingerprint::of_bytes(&data) != file.hash {
                    return Err(stale_edit());
                }
                store::install_pdf(&root, &data)?;
                let replaced = destination.map(|d| &d.item).filter(|item| **item != id);
                if replaced.is_none() && held.has(&id, &file.hash) {
                    continue;
                }
                let attachment = ItemRef {
                    library: library.clone(),
                    key: random_id()?,
                };
                // Replacement retires an ID. Never assign it to another
                // document, even if the same path and title are used.
                if let Some(old) = replaced {
                    merge::decide_in(tx, revs.review, old, Decision::Trash(true))?;
                    reverse.push(Reverse::Trash(old.clone(), false));
                    affected.insert(old.clone());
                    if LocalLibrary::preferred_pdf(tx, &id)?.as_ref() == Some(&old.key) {
                        reverse.push(Reverse::Preferred(id.clone(), Some(old.key.clone())));
                        prefer(tx, &id, Some(&attachment.key))?;
                    }
                }
                let object = LibraryObject::Attachment(Attachment {
                    id: attachment.clone(),
                    parent: Some(id.clone()),
                    media_type: "application/pdf".into(),
                    title: label(&file.path),
                    availability: Availability::OnDisk,
                    content_hash: Some(file.hash.clone()),
                });
                merge::save(tx, &object)?;
                held.0.entry(id.clone()).or_default().push(file.hash.clone());
                objects.push(object);
                reverse.push(Reverse::Trash(attachment.clone(), true));
                affected.insert(attachment);
                changed.insert(id.clone());
            }
            if changed.contains(&id) {
                item = Some(id.clone());
            }
        }
        before.append(&mut reverse);
        let action = match (destination, &attach) {
            (Some(target), Some(record)) if target.item != *record => "intake-replace",
            (Some(_), _) => "intake-attach",
            _ if added == 0 => "intake-fill",
            _ if added == changed.len() => "home-add-reference",
            _ => "home-local-import",
        };
        Ok(Done {
            affected,
            reverse: before,
            item,
            count: changed.len(),
            action,
        })
    }
}

/// The bytes a review read, once more. Cancelling is not a changed file.
pub(super) fn reread(path: &Path, work: &Work) -> Result<Vec<u8>> {
    let read = bytes(path, work);
    work.cancel.check()?;
    read.map_err(|_| stale_edit())
}

pub(super) fn parent<'a>(objects: &'a [LibraryObject], file: &ItemRef) -> Result<&'a ItemRef> {
    objects
        .iter()
        .find_map(|o| match o {
            LibraryObject::Attachment(a)
                if &a.id == file && a.media_type == "application/pdf" && a.content_hash.is_some() =>
            {
                a.parent.as_ref()
            }
            _ => None,
        })
        .ok_or_else(stale_edit)
}
pub(super) fn prefer(db: &Connection, parent: &ItemRef, file: Option<&str>) -> Result<()> {
    db.execute("DELETE FROM preferred_pdfs WHERE parent=?", [&parent.key])
        .map_err(unavailable)?;
    if let Some(file) = file {
        db.execute("INSERT INTO preferred_pdfs VALUES(?,?)", params![parent.key, file])
            .map_err(unavailable)?;
    }
    Ok(())
}

pub(super) fn actions(
    db: &Connection,
    words: Words,
    record: &Record,
    objects: &[LibraryObject],
    revs: &Revisions,
) -> Result<Vec<LibraryPdfAction>> {
    use LibraryPdfOperation::*;
    let mut actions = vec![];
    let mut add = |operation, word, item: &ItemRef, title: &str| -> Result<()> {
        let mut label = words.get(word);
        if !title.is_empty() {
            label.push_str(&format!(" · {title}"));
        }
        actions.push(LibraryPdfAction {
            operation,
            label,
            target: HomeLibraryItem {
                item: item.clone(),
                revision: revs.get(item)?,
            },
        });
        Ok(())
    };
    add(Choose, "intake-attach", &record.id, "")?;
    let preferred = LocalLibrary::preferred_pdf(db, &record.id)?;
    let files: Vec<_> = (objects.iter())
        .filter_map(|object| match object {
            LibraryObject::Attachment(a) => Some(a),
            _ => None,
        })
        .filter(|a| {
            a.parent.as_ref() == Some(&record.id)
                && a.media_type == "application/pdf"
                && a.content_hash.is_some()
                && revs.review.resolve(&a.id) == Some(&a.id)
        })
        .collect();
    for a in &files {
        // One PDF alone always opens first.
        if files.len() > 1 && preferred.as_ref() != Some(&a.id.key) {
            add(Prefer, "intake-prefer", &a.id, &a.title)?;
        }
        add(Choose, "intake-replace", &a.id, &a.title)?;
        add(Unlink, "intake-unlink", &a.id, &a.title)?;
    }
    Ok(actions)
}
