//! Bounded reads and byte-preserving writes for bibliography files.
use super::{Locked, Target, WriteError, WriteProblem};
use crate::Cancellation;
use crate::chosen::Chosen;
use crate::logbook;
use ibis_core::citable::CitableFields;
use ibis_core::contract::Fingerprint;
use ibis_core::syntax::BibDialect;
use ibis_sources::LoadedLibrary;
use ibis_sources::bibtex_edit::{BibFile, EditProblem};
use serde_json::{Map, Value};
use std::io::Read;
use std::path::Path;

/// Read regular UTF-8 text within the library size bound, I/O pool and deadline.
/// Refuse links: replacement would put a file where the link was.
pub(crate) fn read(path: &Path) -> Result<String, WriteError> {
    let path = path.to_path_buf();
    ibis_sources::inspect_io(move || read_sync(&path)).ok_or(WriteProblem::Unreadable)?
}

fn read_sync(path: &Path) -> Result<String, WriteError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|_| WriteProblem::Unreadable)?;
    if !metadata.is_file() || metadata.len() > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(WriteProblem::Unreadable.into());
    }
    let refused = |error| held_or(path, &error, WriteProblem::Unreadable);
    let file = std::fs::File::open(path).map_err(refused)?;
    text(bytes(&file).map_err(refused)?)
}

/// `problem`, unless another program holds the file.
pub(crate) fn held_or(path: &Path, error: &std::io::Error, problem: WriteProblem) -> WriteProblem {
    if ibis_os::atomic_file::held_elsewhere(path, error) {
        WriteProblem::OpenElsewhere
    } else {
        problem
    }
}

#[cfg(windows)]
pub(crate) fn read_file(file: &std::fs::File) -> Result<String, WriteError> {
    text(bytes(file).map_err(|_| WriteProblem::Unreadable)?)
}

fn bytes(file: &std::fs::File) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(ibis_sources::MAX_LIBRARY_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn text(bytes: Vec<u8>) -> Result<String, WriteError> {
    if bytes.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
        return Err(WriteProblem::Unreadable.into());
    }
    String::from_utf8(bytes).map_err(|_| WriteProblem::Unreadable.into())
}

/// One writer for each file: Better BibTeX would replace a change to `file`,
/// a canonical path it exports to.
pub(crate) fn ours(file: &Path) -> Result<(), WriteProblem> {
    if ibis_sources::zotero_source::kept_by_better_bibtex(file) {
        return Err(WriteProblem::KeptByBetterBibtex);
    }
    Ok(())
}

/// The last look before every write: an export can start after a review opened.
pub(super) fn check_write(target: &Target, text: &str, cancel: &Cancellation) -> Result<(), WriteProblem> {
    check_same(target, &Fingerprint::of_bytes(text.as_bytes()), cancel)
}

/// [`check_write`] by what the text's fingerprint is.
pub(crate) fn check_same(target: &Target, text: &Fingerprint, cancel: &Cancellation) -> Result<(), WriteProblem> {
    ours(&target.resolved)?;
    if ibis_sources::real_path(&target.path).ok().as_ref() != Some(&target.resolved) {
        return Err(WriteProblem::LinkMoved);
    }
    if !read(&target.path).is_ok_and(|latest| Fingerprint::of_bytes(latest.as_bytes()) == *text) {
        return Err(WriteProblem::Changed);
    }
    cancel.check().map_err(|_| WriteProblem::Cancelled)
}

/// Save the reviewed entries of an existing file. An unrelated change
/// invalidates the review, even when each of these entries still stands.
pub(super) fn save(
    store: &Locked,
    target: &Target,
    before: &str,
    after: &str,
    action: (&str, &str),
    cancel: &Cancellation,
    check: impl Fn() -> Result<(), WriteProblem>,
) -> Result<Fingerprint, WriteError> {
    let step = logbook::bib::step(&target.resolved, Some(before), after)?;
    let plan = plan(action, vec![step])?;
    publish(store, target, before, plan, cancel, check)
}

pub(super) fn plan(action: (&str, &str), steps: Vec<logbook::Step>) -> Result<logbook::Change, WriteError> {
    let title = crate::catalogue::say(crate::catalogue::language(), action.1, &[]);
    logbook::Change::by_person(action.0, title, steps)
}

pub(super) fn publish(
    store: &Locked,
    target: &Target,
    before: &str,
    plan: logbook::Change,
    cancel: &Cancellation,
    check: impl Fn() -> Result<(), WriteProblem>,
) -> Result<Fingerprint, WriteError> {
    logbook::file::settle_beside(store, &target.resolved)?;
    check_write(target, before, cancel)?;
    let copies: Vec<_> = plan
        .steps
        .iter()
        .filter_map(|step| match &step.document {
            logbook::Document::Output { path } => Some(super::place(path)),
            _ => None,
        })
        .collect();
    if !copies.is_empty() {
        if target
            .resolved
            .metadata()
            .map_err(|_| WriteProblem::Unreadable)?
            .permissions()
            .readonly()
        {
            return Err(WriteProblem::NotWritten.into());
        }
        if ibis_os::atomic_file::has_other_name(&target.resolved).map_err(|_| WriteProblem::Unreadable)? {
            return Err(WriteProblem::HardLink.into());
        }
    }
    let backed_up = std::cell::Cell::new(false);
    let last = || {
        check()?;
        check_write(target, before, cancel)?;
        if !backed_up.replace(true) {
            store.back_up(target, before)?;
        }
        Ok(())
    };
    let made = store.logbook().make(store, plan, &last)?;
    if !ibis_core::contract::write::Claim::all_done(&made.claims) {
        let placed: Vec<_> = copies
            .into_iter()
            .zip(&made.claims)
            .filter(|(_, claim)| claim.is == ibis_core::contract::write::Became::Done)
            .map(|(file, _)| file)
            .collect();
        return Err(WriteError::from(WriteProblem::NotWritten).staying(&placed));
    }
    Ok(made.change)
}

pub(crate) fn problem(problem: EditProblem) -> WriteError {
    match problem {
        EditProblem::NotClosed(line) => return WriteError::on_line(WriteProblem::NotClosed, line),
        EditProblem::Damaged => WriteProblem::Damaged,
        EditProblem::NotFound => WriteProblem::Changed,
        EditProblem::Repeated => WriteProblem::Repeated,
        // Only a field edit meets a value that is not plain text, and no write edits one.
        EditProblem::Altered => WriteProblem::WouldChange,
        EditProblem::NotLiteral => WriteProblem::Invalid,
    }
    .into()
}

/// The references `before` holds, as the library shows them.
pub(super) fn load(file: &Target, before: &str) -> Result<LoadedLibrary, WriteError> {
    ibis_sources::load_text(file.library.clone(), "library.bib", before).map_err(|_| WriteProblem::Damaged.into())
}

/// `before`, for adding entries at its end. Damaged entries and keys used
/// twice stay as they are and are no hindrance, unless one is never closed or
/// the file is past a read limit.
pub(super) fn to_add<'a>(current: &LoadedLibrary, before: &'a str) -> Result<BibFile<'a>, WriteError> {
    if current.cut_short {
        return Err(WriteProblem::Damaged.into());
    }
    let file = BibFile::for_adding(before).map_err(problem)?;
    check_links(&file)?;
    Ok(file)
}

pub(crate) fn check_links(file: &BibFile<'_>) -> Result<(), WriteError> {
    if let Some(line) = file.unread_link() {
        return Err(WriteError::on_line(WriteProblem::Damaged, line));
    }
    Ok(())
}

/// The text of `file` with `entry`, which holds `keys`, at its end. Read back
/// before it is written: every earlier entry is as it was, and only these came.
pub(crate) fn appended(file: &BibFile<'_>, entry: &str, keys: &[&str]) -> Result<String, WriteError> {
    let after = file.append(entry);
    if !file.only_gains(&after, keys) {
        return Err(WriteProblem::Damaged.into());
    }
    Ok(after)
}

/// The references `before` holds, when all of it can be read and no key names
/// two entries: an entry is only changed in a file that needs no mending.
pub(super) fn sound(file: &Target, before: &str) -> Result<LoadedLibrary, WriteError> {
    let current = load(file, before)?;
    if !current.duplicate_keys.is_empty() {
        return Err(WriteProblem::Repeated.into());
    }
    if current.cut_short || !current.damaged_keys.is_empty() {
        return Err(WriteProblem::Damaged.into());
    }
    Ok(current)
}

/// The one entry writer: a new entry for `file` under `key`, in the file's
/// own dialect (classic entry and field names, including `journal` and
/// `year`, unless the file uses BibLaTeX) and its own layout.
pub(crate) fn entry(file: &BibFile<'_>, key: &str, fields: &Map<String, Value>) -> Result<String, WriteError> {
    Ok(file.style_entry(&entry_text(file, key, fields)?))
}

/// [`entry`] before it takes the file's layout.
pub(super) fn entry_text(file: &BibFile<'_>, key: &str, fields: &Map<String, Value>) -> Result<String, WriteError> {
    let dialect = if file.uses_biblatex() {
        BibDialect::Biblatex
    } else {
        BibDialect::Bibtex
    };
    ibis_core::syntax::bib_entry(dialect, key, &CitableFields::for_shared_file(fields.clone()))
        .ok_or_else(|| WriteError::about("key"))
}

/// The library file at `path`, which must be an absolute `.bib` path.
pub(crate) fn target(path: Chosen) -> Result<Target, WriteError> {
    if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")) {
        return Err(WriteProblem::Invalid.into());
    }
    Target::of(path)
}

pub(crate) fn new_target(path: &Path) -> Result<Target, WriteError> {
    let parent = path.parent().ok_or(WriteProblem::Invalid)?;
    let resolved = ibis_sources::real_path(parent)
        .map_err(|_| WriteProblem::Unreadable)?
        .join(path.file_name().ok_or(WriteProblem::Invalid)?);
    // A new file can be one Better BibTeX is yet to write.
    ours(&resolved)?;
    Ok(Target {
        library: ibis_sources::library_id(&resolved),
        path: path.to_owned(),
        resolved,
    })
}

/// Names one replacement of `before` by `after` in the file at `path`.
pub(super) fn token(path: &Path, before: &str, after: &str) -> Fingerprint {
    let before = Fingerprint::of_bytes(before.as_bytes());
    let after = Fingerprint::of_bytes(after.as_bytes());
    Fingerprint::of_bytes(
        &[
            path.as_os_str().as_encoded_bytes(),
            before.as_str().as_bytes(),
            after.as_str().as_bytes(),
        ]
        .concat(),
    )
}

pub(super) fn create(
    store: &Locked,
    path: &Path,
    after: &str,
    action: (&str, &str),
    check: impl Fn() -> Result<(), WriteError>,
) -> Result<Fingerprint, WriteError> {
    let step = logbook::bib::step(path, None, after)?;
    create_plan(store, path, plan(action, vec![step])?, check)
}

pub(super) fn create_plan(
    store: &Locked,
    path: &Path,
    plan: logbook::Change,
    check: impl Fn() -> Result<(), WriteError>,
) -> Result<Fingerprint, WriteError> {
    logbook::file::settle_beside(store, path)?;
    let receipt = store.logbook().make(store, plan, &check)?;
    if !ibis_core::contract::write::Claim::all_done(&receipt.claims) {
        return Err(WriteProblem::NotWritten.into());
    }
    Ok(receipt.change)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_date_added_to_a_bib_reads_back_as_the_same_date() {
        for issued in [
            json!({"date-parts":[[-350]]}),
            json!({"date-parts":[[-350,5,3]]}),
            json!({"date-parts":[[-1]]}),
            json!({"date-parts":[[-1000],[-900]]}),
            json!({"date-parts":[[-100],[50]]}),
            json!({"date-parts":[[1650,3]],"circa":true}),
            json!({"date-parts":[[-350]],"circa":true}),
            json!({"date-parts":[[2020,5]]}),
        ] {
            let work = json!({"type":"book","title":"Tides","issued":issued});
            for file in ["", "@article{old,title={x},journaltitle={J},date={2020-01}}\n"] {
                let file = BibFile::read(file).unwrap();
                let after = file.append(&entry(&file, "tides", work.as_object().unwrap()).unwrap());
                let library = ibis_core::contract::LibraryId::new("bib").unwrap();
                let read = ibis_sources::load_text(library, "library.bib", &after).unwrap();
                let mut record = read.snapshot.objects().iter().filter_map(|row| row.object.as_record());
                assert_eq!(
                    record.next_back().unwrap().csl.get("issued"),
                    work.get("issued"),
                    "{after}"
                );
            }
        }
    }

    proptest::proptest! {
        /// Ten minutes of it: PROPTEST_CASES=200000 in a release build.
        #[test]
        fn a_reference_added_to_a_damaged_file_changes_nothing_else(
            hurt in proptest::collection::vec((proptest::prelude::any::<proptest::sample::Index>(), 0..40_usize, "[{}\"@,=#%\\\\\n a]{0,3}"), 1..4),
            which in 0..3_usize,
        ) {
            use ibis_core::contract::{LibraryId, LibraryObject};
            let whole = [
                include_str!("../../../../fixtures/bibtex/real-world.bib"),
                include_str!("../../../../fixtures/bibtex/jabref.bib"),
                include_str!("../../../../fixtures/bibtex/mendeley.bib"),
            ][which];
            let mut before = whole.to_owned();
            for (at, gone, new) in hurt {
                let places: Vec<_> = before.char_indices().map(|(place, _)| place).chain([before.len()]).collect();
                let at = at.index(places.len());
                before.replace_range(places[at]..places[(at + gone).min(places.len() - 1)], &new);
            }
            let read = |text: &str| {
                let read = ibis_sources::load_text(LibraryId::digest(b"invented"), "damaged.bib", text).unwrap();
                read.snapshot
                    .objects()
                    .iter()
                    .filter_map(|held| match &held.object {
                        LibraryObject::Record(record) => Some(record.csl.to_map()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            let loaded = ibis_sources::load_text(LibraryId::digest(b"invented"), "damaged.bib", &before).unwrap();
            // Refusing is always right.
            let Ok(file) = to_add(&loaded, &before) else { return Ok(()) };
            let fields = serde_json::json!({"type": "book", "title": "Invented addition"});
            let entry = entry(&file, "invented-new", fields.as_object().unwrap()).unwrap();
            let Ok(after) = appended(&file, &entry, &["invented-new"]) else { return Ok(()) };
            proptest::prop_assert!(after.starts_with(before.trim_end()), "{}", after);
            let (old, mut new) = (read(&before), read(&after));
            let place = new.iter().position(|record| record["id"] == "invented-new").unwrap();
            let added = new.remove(place);
            proptest::prop_assert_eq!(&added["title"], "Invented addition");
            proptest::prop_assert_eq!(old, new);
        }
    }
}
