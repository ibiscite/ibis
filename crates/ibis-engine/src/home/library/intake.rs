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
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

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
        })
    }
}

pub(in crate::home) struct Proposal {
    revision: u64,
    inputs: Inputs,
    sources: BTreeMap<PathBuf, SourceRevision>,
    candidates: Vec<Candidate>,
    /// What the row for the works not listed saves.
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
pub(super) struct Decided {
    same: Identity,
    files: Vec<PathBuf>,
    pick: Option<IntakePick>,
}
/// One work, however many files and entries it came from.
struct Candidate {
    record: Record,
    same: Identity,
    /// The first file it came from, for the person to recognize.
    source: Option<String>,
    files: Vec<Pdf>,
    origin: Origin,
    /// Disagrees with a work above that seems to be the same one.
    repeat: bool,
    note: String,
    /// The saved work it matches, as it was when the person reviewed it.
    target: Option<Target>,
}
/// A saved record, its revision and the files it has.
type Target = (ItemRef, Vec<Fingerprint>);
struct Read<'a> {
    work: &'a Work,
    proposal: Proposal,
    known: Known,
    unreadable: Vec<IntakeRow>,
    bytes: usize,
    limited: bool,
    look_up: bool,
    attached: BTreeSet<PathBuf>,
}

/// Where to find a work among many without comparing it with each: two that
/// match share a title or an identifier.
#[derive(Default)]
struct Known(HashMap<String, Vec<usize>>);
impl Known {
    fn add(&mut self, place: usize, same: &Identity) {
        for handle in same.handles() {
            self.0.entry(handle).or_default().push(place);
        }
    }
    /// The first place that matches.
    fn find(&self, same: &Identity, matches: impl Fn(usize) -> bool) -> Option<usize> {
        let mut places: Vec<_> = (same.handles())
            .filter_map(|handle| self.0.get(&handle))
            .flatten()
            .copied()
            .collect();
        places.sort_unstable();
        places.into_iter().find(|place| matches(*place))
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
    fn trashed(objects: &'a [LibraryObject], review: &merge::Review) -> Self {
        Self::of(objects, |record| {
            review.trashed.contains(&record.id) && !review.away.contains(&record.id)
        })
    }
    fn matching(&self, same: &Identity) -> Option<&'a Record> {
        self.find(same, |_| true)
    }
    fn find(&self, same: &Identity, wanted: impl Fn(&Record) -> bool) -> Option<&'a Record> {
        let place = self.known.find(same, |place| {
            let (other, record) = &self.works[place];
            same.matches(other) && wanted(record)
        });
        place.map(|place| self.works[place].1)
    }
    /// The same work in the Trash, under the key this one states or without a key
    /// stated. Saving takes it back out, so documents that cite it find it again.
    fn returning(&self, c: &Candidate) -> Option<&'a Record> {
        let stated = c.record.citation_key().ok().flatten();
        self.find(&c.same, |record| stated.is_none_or(|key| record.answers_to(key)))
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
fn evidence(record: &Record, objects: &[LibraryObject], review: &merge::Review) -> Result<Target> {
    let mut seen = vec![review.revision(&record.id).ok_or_else(stale_edit)?.clone()];
    seen.extend(objects.iter().filter_map(|o| match o {
        LibraryObject::Attachment(a)
            if a.parent.as_ref() == Some(&record.id) && review.resolve(&a.id) == Some(&a.id) =>
        {
            a.content_hash.clone()
        }
        _ => None,
    }));
    Ok((record.id.clone(), seen))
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
/// Whether `record` already has these bytes, so they need no second attachment.
fn has_file(objects: &[LibraryObject], review: &merge::Review, record: &ItemRef, hash: &Fingerprint) -> bool {
    objects.iter().any(|o| {
        let LibraryObject::Attachment(a) = o else { return false };
        a.parent.as_ref() == Some(record)
            && a.content_hash.as_ref() == Some(hash)
            // One added by this save isn't reviewed yet.
            && (review.resolve(&a.id) == Some(&a.id) || review.revision(&a.id).is_none())
    })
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
    pub(super) fn read_intake(&self, inputs: Inputs, changed: bool, decided: Vec<Decided>) -> Result<HomeResult> {
        let mut read = Read {
            work: self,
            bytes: 0,
            unreadable: vec![],
            limited: false,
            look_up: false,
            attached: Default::default(),
            known: Known::default(),
            proposal: Proposal {
                revision: self.revision,
                inputs,
                sources: Default::default(),
                candidates: vec![],
                rest: vec![],
            },
        };
        read.inputs()?;
        self.cancel.check()?;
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
        let held = read.proposal.candidates.iter().filter(|c| c.target.is_some()).count();
        let counts = [
            ("new", rows.len() - held),
            ("held", held),
            ("unread", read.unreadable.len()),
        ];
        let listed = rows.len();
        read.proposal.rest = shorten(&mut rows);
        if !read.proposal.rest.is_empty() || listed > rows.len() {
            rows.push(IntakeRow {
                title: self.words.counted("intake-rest", &[("count", listed - MAX_ROWS)]),
                reason: self.words.get(if read.proposal.rest.is_empty() {
                    "intake-existing"
                } else {
                    "intake-rest-reason"
                }),
                state: if read.proposal.rest.is_empty() {
                    IntakeState::Unreadable
                } else {
                    IntakeState::Selected
                },
                details: vec![],
                choices: vec![],
            });
        }
        read.unreadable.truncate(MAX_UNREADABLE);
        rows.append(&mut read.unreadable);
        let mut message = vec![];
        if changed {
            message.push(self.words.get("intake-changed"));
        }
        if rows.len() > 1 {
            message.push(self.words.counted("intake-summary", &counts));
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

/// Leaves the rows a window lists and answers what saving the others does.
fn shorten(rows: &mut Vec<IntakeRow>) -> Vec<IntakePick> {
    if rows.len() <= MAX_ROWS {
        return vec![];
    }
    (rows.drain(MAX_ROWS..).enumerate())
        .filter(|(_, row)| row.state == IntakeState::Selected)
        .map(|(index, row)| IntakePick {
            index: MAX_ROWS + index,
            choice: row.choices.first().map(|option| option.choice),
        })
        .collect()
}

impl Read<'_> {
    fn full(&mut self) -> bool {
        let rows = self.proposal.candidates.len() + self.unreadable.len();
        self.limited |= rows >= MAX_WORKS || self.bytes > MAX_BYTES;
        self.limited
    }
    fn unreadable(&mut self, title: String, reason: &str) {
        self.unreadable.push(IntakeRow {
            title,
            reason: self.work.words.get(reason),
            state: IntakeState::Unreadable,
            details: vec![],
            choices: vec![],
        });
    }
    fn reject(&mut self, title: String, reason: &str) {
        if !self.full() {
            self.unreadable(title, reason);
        }
    }
    /// Adds one work, or what it knows to the work it already is.
    fn offer(&mut self, mut record: Record, source: Option<&Path>, files: Vec<Pdf>, origin: Origin, note: String) {
        if self.full() {
            return;
        }
        if summary(&record).0.trim().is_empty() {
            self.reject(source.map(label).unwrap_or(record.id.key), "intake-no-title");
            return;
        }
        if field(&record, "type").is_empty() {
            record.csl.insert("type".into(), json!(fields::DEFAULT_TYPE));
        }
        for key in ["id", "file", "citation-key"] {
            record.csl.remove(key);
        }
        let same = Identity::of(&record);
        let mut found = Candidate {
            record,
            same,
            source: source.map(label),
            files,
            origin,
            repeat: false,
            note,
            target: None,
        };
        let shares = |c: &Candidate| c.files.iter().any(|f| found.files.iter().any(|new| new.hash == f.hash));
        let works = &mut self.proposal.candidates;
        // One PDF can hold several works, so entries that name it stay apart.
        let copy = (!found.files.is_empty()).then(|| {
            works
                .iter()
                .position(|c| (c.origin != Origin::Entry || origin != Origin::Entry) && shares(c))
        });
        let same = || {
            self.known
                .find(&found.same, |place| works[place].same.matches(&found.same))
        };
        let copy = copy.flatten();
        if let Some(i) = copy.or_else(same) {
            let one = &mut works[i];
            // A PDF belongs to the entry it matches. Two of a kind that
            // disagree stay two rows, for the person to decide.
            if copy.is_some() || one.origin != origin || !disagree(&one.record, &found.record) {
                if one.origin < origin {
                    std::mem::swap(one, &mut found);
                    one.repeat = found.repeat;
                }
                fill(&mut one.record, &found.record);
                one.same = Identity::of(&one.record);
                self.known.add(i, &one.same);
                for file in found.files {
                    if !one.files.iter().any(|f| f.hash == file.hash) {
                        one.files.push(file);
                    }
                }
                return;
            }
            found.repeat = true;
        }
        self.known.add(works.len(), &found.same);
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
        if overflow || self.limited {
            self.unreadable(self.work.words.get("home-local-import"), "intake-limit");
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
            let mut files = vec![];
            for (_, found) in locations.next().unwrap_or_default() {
                match found {
                    Ok(Some(file)) if pdf(&file) => {
                        if let Some((attachment, _)) = self.read_pdf(&file) {
                            self.attached.insert(file);
                            files.push(attachment);
                        }
                    }
                    Ok(Some(_)) => (),
                    _ => self.reject(summary(record).0, "reason-online-pdf"),
                }
            }
            empty = false;
            self.offer(
                record.clone(),
                path.map(PathBuf::as_path),
                files,
                Origin::Entry,
                String::new(),
            );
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
        // A file being attached needs no details of its own.
        let known = stated.is_some() || !printed.is_empty();
        let mut found = None;
        if self.proposal.inputs.destination.is_some() || !known {
        } else if !online {
            note = self.work.words.get("ai-add-online-off");
        } else if !self.proposal.inputs.online {
            self.look_up = true;
        } else if let Some(id) = stated {
            match self.lookup(&id) {
                Some(Ok(record)) => found = Some(record),
                Some(Err(reason)) => note = reason,
                None => {}
            }
        } else {
            // An identifier printed on the page can belong to a work the paper
            // cites. It counts only when that work has this paper's own title.
            let this = Identity::of(&local_record(fields.clone().into()));
            for id in printed {
                if let Some(Ok(record)) = self.lookup(&id)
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
        fields
            .entry("title")
            .or_insert_with(|| json!(path.file_stem().unwrap_or_default().to_string_lossy()));
        self.offer(local_record(fields.into()), None, vec![file], Origin::Pdf, note);
    }
    /// `None` when only a search could find it and nobody agreed to one yet.
    fn lookup(&self, input: &str) -> Option<std::result::Result<Record, String>> {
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
        Some(record)
    }
    fn paste(&mut self, line: &str) {
        match self.lookup(line) {
            Some(Ok(record)) => self.offer(record, None, vec![], Origin::Entry, String::new()),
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
                self.offer(local_record(fields), None, vec![], Origin::Line, note)
            }
        }
    }
    fn compare(
        &mut self,
        objects: &[LibraryObject],
        review: &merge::Review,
        revs: Option<&Revisions>,
        mut decided: Vec<Decided>,
    ) -> Result<Vec<IntakeRow>> {
        use IntakeChoice::*;
        let words = self.work.words;
        let (saved, trashed) = (Works::shown(objects, review), Works::trashed(objects, review));
        let mut keys = names(objects);
        let destination = self.proposal.inputs.destination.as_ref();
        for c in &mut self.proposal.candidates {
            self.work.cancel.check()?;
            if destination.is_none()
                && let Some(prior) = saved.matching(&c.same)
            {
                c.target = Some(evidence(prior, objects, review)?);
            }
        }
        // What needs a decision comes before what is simply new.
        self.proposal
            .candidates
            .sort_by_key(|c| c.target.is_none() && !c.repeat);
        let mut rows = vec![];
        for c in &self.proposal.candidates {
            self.work.cancel.check()?;
            let mut row = IntakeRow {
                title: summary(&c.record).0,
                reason: String::new(),
                state: IntakeState::Selected,
                details: fields::details(&c.record, words, &[], review, &[], &[], &[]),
                choices: vec![],
            };
            row.details.extend(c.files.iter().map(|file| RecordProperty {
                label: words.get("home-local-pdf"),
                value: file.path.display().to_string(),
                link: None,
            }));
            let mut reasons = vec![];
            if let Some(target) = destination {
                let record = attach_to(target, objects, revs.ok_or_else(stale_edit)?)?;
                let replaces = record.id != target.item;
                reasons.push(words.get(if replaces { "intake-replace" } else { "intake-attach" }));
                reasons.push(summary(record).0);
                if c.files.iter().all(|f| has_file(objects, review, &record.id, &f.hash)) {
                    row.state = IntakeState::Unreadable;
                    reasons.push(words.get("intake-existing"));
                }
            } else if let Some((id, _)) = &c.target {
                let prior = saved.matching(&c.same).ok_or_else(stale_edit)?;
                let mut filled = prior.clone();
                fill(&mut filled, &c.record);
                let adds = !revs.is_some_and(|r| r.key_only(id))
                    && (filled != *prior || c.files.iter().any(|f| !has_file(objects, review, id, &f.hash)));
                for (choice, word) in [(Fill, "intake-fill"), (Both, "intake-both")] {
                    if adds || choice == Both {
                        let label = words.get(word);
                        row.choices.push(IntakeOption { choice, label });
                    }
                }
                if !adds {
                    row.state = IntakeState::Available;
                }
                let reason = words.get(if disagree(&c.record, prior) {
                    "intake-conflict"
                } else {
                    "intake-existing"
                });
                row.details.push(RecordProperty {
                    label: reason.clone(),
                    value: summary(prior).0,
                    link: None,
                });
                row.details
                    .extend(fields::details(prior, words, &[], review, &[], &[], &[]));
                reasons.push(reason);
            } else if trashed.returning(c).is_some() {
                reasons.push(words.get("intake-trashed"));
            } else {
                reasons.push(words.get("intake-new"));
                if let Ok(Some(key)) = c.record.citation_key()
                    && keys.taken(key)
                {
                    reasons.push(words.get("intake-key"));
                }
                keys.reserve(&c.record);
            }
            if c.repeat {
                row.state = IntakeState::Available;
                reasons.push(words.get("intake-repeat"));
            }
            let before = decided.iter().position(|d| d.same.matches(&c.same)).or_else(|| {
                decided
                    .iter()
                    .position(|d| c.files.iter().any(|file| d.files.contains(&file.path)))
            });
            if row.state != IntakeState::Unreadable
                && let Some(before) = before
            {
                let pick = decided.remove(before).pick;
                let choice = pick.as_ref().and_then(|pick| pick.choice);
                let offered = match choice {
                    Some(choice) => row.choices.iter().any(|option| option.choice == choice),
                    None => row.choices.is_empty(),
                };
                if pick.is_none() {
                    row.state = IntakeState::Available;
                } else if offered {
                    row.state = IntakeState::Selected;
                    // Every app starts on the first choice.
                    row.choices.sort_by_key(|option| Some(option.choice) != choice);
                }
            }
            reasons.extend(c.source.clone());
            reasons.push(c.note.clone());
            reasons.retain(|reason| !reason.is_empty());
            row.reason = reasons.join(" · ");
            rows.push(row);
        }
        Ok(rows)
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

pub(super) struct Saved {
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
    fn expanded(&self, mut picks: Vec<IntakePick>) -> Vec<IntakePick> {
        if !self.rest.is_empty()
            && let Some(place) = picks.iter().position(|pick| pick.index == MAX_ROWS)
        {
            picks.swap_remove(place);
            picks.extend(self.rest.iter().cloned());
        }
        picks
    }
    /// What it takes to read this review again without losing a decision.
    pub(super) fn again(&self, revision: u64, picks: &[IntakePick]) -> Option<(Inputs, Vec<Decided>)> {
        let mut picks: HashMap<_, _> = (self.expanded(picks.to_vec()).into_iter())
            .map(|pick| (pick.index, pick))
            .collect();
        let decided = self.candidates.iter().enumerate().map(|(index, c)| Decided {
            same: Identity::of(&c.record),
            files: c.files.iter().map(|file| file.path.clone()).collect(),
            pick: picks.remove(&index),
        });
        (self.revision == revision).then(|| (self.inputs.clone(), decided.collect()))
    }

    pub(super) fn save(
        &self,
        work: &Work,
        tx: &Connection,
        library: &LibraryId,
        objects: &mut Vec<LibraryObject>,
        revs: &Revisions,
        mut picks: Vec<IntakePick>,
    ) -> Result<Saved> {
        use IntakeChoice::*;
        let bad = || EngineError::from(ErrorCode::BadInput);
        picks = self.expanded(picks);
        if picks.is_empty() || picks.len() > self.candidates.len() {
            return Err(bad());
        }
        picks.sort_by_key(|p| p.index);
        if picks.windows(2).any(|pair| pair[0].index == pair[1].index) {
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
        let saved = Works::shown(objects, revs.review);
        let trashed = Works::trashed(objects, revs.review);
        for pick in picks {
            let c = self.candidates.get(pick.index).ok_or_else(bad)?;
            let target = match (&attach, &c.target, pick.choice) {
                (Some(id), _, None) => Some(id.clone()),
                (None, None, None) | (None, Some(_), Some(Both)) => None,
                (None, Some((id, _)), Some(Fill)) if !revs.key_only(id) => Some(id.clone()),
                _ => return Err(bad()),
            };
            if attach.is_none() {
                let now = (saved.matching(&c.same))
                    .map(|r| evidence(r, objects, revs.review))
                    .transpose()?;
                if now != c.target {
                    return Err(stale_edit());
                }
            }
            let back = target.is_none().then(|| trashed.returning(c).cloned()).flatten();
            chosen.push((c, pick.choice, target, back));
        }
        let mut keys = names(objects);
        // A key made up for one work never takes the one another states.
        chosen.sort_by_key(|(c, ..)| !matches!(c.record.citation_key(), Ok(Some(key)) if !keys.taken(key)));
        let root = crate::settings::library_root(&work.settings)?.join(ibis_os::paths::PROFILE);
        let mut changed = BTreeSet::new();
        let mut affected = BTreeSet::new();
        let mut reverse = vec![];
        let mut item = None;
        let mut added = 0;
        for (c, choice, target, back) in chosen {
            work.cancel.check()?;
            let id = if let Some(id) = target {
                let obj = objects.iter_mut().find(|o| o.id() == &id).ok_or_else(stale_edit)?;
                let old = obj.clone();
                let LibraryObject::Record(record) = obj else {
                    return Err(bad());
                };
                if choice == Some(Fill) {
                    fill(record, &c.record);
                }
                if *obj != old {
                    if affected.insert(id.clone()) {
                        reverse.push(Reverse::Save(old));
                    }
                    merge::save(tx, obj)?;
                    changed.insert(id.clone());
                }
                id
            } else if let Some(old) = back.filter(|record| !changed.contains(&record.id)) {
                let id = old.id.clone();
                let mut record = c.record.clone();
                record.id = id.clone();
                record.citation_keys = old.citation_keys.clone();
                record.aliases = old.aliases.clone();
                record.added_at = old.added_at.clone();
                let object = LibraryObject::Record(record);
                merge::save(tx, &object)?;
                merge::decide_in(tx, revs.review, &id, Decision::Trash(false))?;
                reverse.push(Reverse::Trash(id.clone(), true));
                reverse.push(Reverse::Save(LibraryObject::Record(old)));
                *objects.iter_mut().find(|o| o.id() == &id).ok_or_else(stale_edit)? = object;
                affected.insert(id.clone());
                changed.insert(id.clone());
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
                objects.push(object);
                reverse.push(Reverse::Trash(id.clone(), true));
                affected.insert(id.clone());
                changed.insert(id.clone());
                added += 1;
                id
            };
            for file in &c.files {
                let data = reread(&file.path, work)?;
                if Fingerprint::of_bytes(&data) != file.hash {
                    return Err(stale_edit());
                }
                store::install_pdf(&root, &data)?;
                let replaced = destination.map(|d| &d.item).filter(|item| **item != id);
                if replaced.is_none() && has_file(objects, revs.review, &id, &file.hash) {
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
                objects.push(object);
                reverse.push(Reverse::Trash(attachment.clone(), true));
                affected.insert(attachment);
                changed.insert(id.clone());
            }
            if changed.contains(&id) {
                item = Some(id.clone());
            }
        }
        let action = match (destination, &attach) {
            (Some(target), Some(record)) if target.item != *record => "intake-replace",
            (Some(_), _) => "intake-attach",
            _ if added == 0 => "intake-fill",
            _ if added == changed.len() => "home-add-reference",
            _ => "home-local-import",
        };
        Ok(Saved {
            affected,
            reverse,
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
    for object in objects {
        if let LibraryObject::Attachment(a) = object
            && a.parent.as_ref() == Some(&record.id)
            && a.media_type == "application/pdf"
            && a.content_hash.is_some()
            && revs.review.resolve(&a.id) == Some(&a.id)
        {
            if preferred.as_ref() != Some(&a.id.key) {
                add(Prefer, "intake-prefer", &a.id, &a.title)?;
            }
            add(Choose, "intake-replace", &a.id, &a.title)?;
            add(Unlink, "intake-unlink", &a.id, &a.title)?;
        }
    }
    Ok(actions)
}
