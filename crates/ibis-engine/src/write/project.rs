//! Append a citation's entries as one guarded write, with one exact undo.
use super::{Locked, Proposals, Target, WriteError, WriteProblem, bib};
use crate::catalogue;
use crate::chosen::Chosen;
use crate::logbook::{self, Change, Receipt, Step};
use crate::{Cancellation, Doubt, KeyCheck, ProjectProblem, ProjectRead};
use ibis_core::contract::{Fingerprint, Record};
use ibis_sources::{bibtex_edit::BibFile, project::another_work};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

pub(crate) struct Appended {
    pub keys: Vec<String>,
    pub undo: Fingerprint,
}

/// Why one reference is not in the file.
pub(crate) enum Unsettled {
    /// Its key belongs to this other work.
    Clash(Record),
    Problem(WriteProblem),
    /// It is no longer meant for this file.
    Withdrawn,
}

#[derive(Default)]
pub(crate) struct Settled {
    pub undo: Option<Fingerprint>,
    /// Each by its place in `records`. The file holds all the others.
    pub open: Vec<(usize, Unsettled)>,
}

/// Bring the file to hold `records`, as often as anyone likes. Someone else can
/// save it at any moment, so each try starts from the file and all of `records`
/// again, and only a read that finds a reference settles it. The file is
/// written only while `records` still belong there, as `stands` says at the
/// last moment. `looked` gets each read.
pub(crate) fn settle(
    store: &Proposals,
    path: &Path,
    previous: Option<&ProjectRead>,
    records: &[Record],
    undo: logbook::Undo,
    stands: &dyn Fn() -> bool,
    mut looked: impl FnMut(&ProjectRead),
) -> Settled {
    const TRIES: usize = 4;
    let mut settled = Settled::default();
    let mut tries = 0;
    loop {
        tries += 1;
        settled.open.clear();
        let file = match fresh(path, previous) {
            Ok(file) => file,
            Err(problem) if problem.kind() == WriteProblem::Changed && tries < TRIES => continue,
            Err(problem) => {
                let all = 0..records.len();
                settled.open = all.map(|place| (place, Unsettled::Problem(problem.kind()))).collect();
                return settled;
            }
        };
        looked(&file.read);
        let mut missing: Vec<usize> = Vec::new();
        for (place, record) in records.iter().enumerate() {
            let key = key(record);
            let entry = file.read.record(key);
            let mut queued = missing.iter().map(|place| &records[*place]);
            let queued = queued.find(|other| same_letters(self::key(other), key));
            let namesake = entry.or(queued.filter(|other| self::key(other) == key));
            let why = if let Some(other) = namesake.filter(|other| another_work(other, record)) {
                Unsettled::Clash(other.clone())
            } else {
                match file.read.check(key, Some(record)) {
                    // One spelling at a time, or the file refuses all that is missing.
                    KeyCheck::Missing if queued.is_some_and(|other| self::key(other) != key) => {
                        Unsettled::Problem(WriteProblem::KeyTaken)
                    }
                    KeyCheck::Missing => {
                        missing.push(place);
                        continue;
                    }
                    KeyCheck::In { .. }
                    | KeyCheck::MayNameAnother {
                        doubt: Doubt::Fields, ..
                    } => continue,
                    KeyCheck::CouldNotCheck if entry.is_some() => continue,
                    KeyCheck::CouldNotCheck => Unsettled::Problem(WriteProblem::Damaged),
                    _ => Unsettled::Problem(WriteProblem::KeyTaken),
                }
            };
            settled.open.push((place, why));
        }
        if missing.is_empty() {
            return settled;
        }
        let wanted: Vec<_> = missing.iter().map(|place| &records[*place]).collect();
        let problem = match append_for(store, &file, &wanted, undo.clone(), stands, &Cancellation::default()) {
            Ok(appended) => {
                settled.undo = appended.map(|appended| appended.undo).or(settled.undo);
                WriteProblem::Changed
            }
            Err(problem) => problem.kind(),
        };
        if !problem.is_theirs() || tries >= TRIES {
            let missing = missing.into_iter().map(|place| match problem {
                WriteProblem::Cancelled => (place, Unsettled::Withdrawn),
                _ => (place, Unsettled::Problem(problem)),
            });
            settled.open.extend(missing);
            return settled;
        }
    }
}

fn key(record: &Record) -> &str {
    record.citation_key().ok().flatten().unwrap_or_default()
}

/// Classic BibTeX takes two spellings of a key for one.
fn same_letters(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// The keys of a project's `.bib`. `previous` spares parsing the same text again.
#[allow(
    clippy::disallowed_methods,
    reason = "one of the two places that read a project's file"
)]
pub(crate) fn keys(path: &Path, previous: Option<&ProjectRead>) -> ProjectRead {
    ProjectRead::read(path, previous)
}

/// A project's `.bib` as it is now: one settled read, for the check and the write.
pub(crate) struct Fresh {
    target: Target,
    pub read: ProjectRead,
    text: Arc<String>,
}

#[allow(
    clippy::disallowed_methods,
    reason = "one of the two places that read a project's file"
)]
pub(crate) fn fresh(path: &Path, previous: Option<&ProjectRead>) -> Result<Fresh, WriteError> {
    let target = bib::target(Chosen::saved(path))?;
    let (read, text) = ProjectRead::read_text(path, previous);
    let text = text.ok_or(match read.problem() {
        Some(ProjectProblem::Changing) => WriteProblem::Changed,
        Some(ProjectProblem::TooLarge) => WriteProblem::TooLarge,
        _ => WriteProblem::Unreadable,
    })?;
    Ok(Fresh { target, read, text })
}

/// The one step that brings the entries a file lacks, each under exactly the
/// key it was cited by.
pub(crate) struct Adding {
    /// None when it lacks nothing.
    pub step: Option<Step>,
    pub keys: Vec<String>,
    /// Keys whose work is there already.
    pub there: Vec<String>,
}

/// `marked` entries say that an AI app brought them.
pub(crate) fn adding(
    file: &Fresh,
    records: &[&Record],
    marked: bool,
    cancel: &Cancellation,
) -> Result<Adding, WriteError> {
    let Fresh { target, read, text } = file;
    let file = BibFile::read(text).map_err(bib::problem)?;
    if !read.current_complete() {
        return Err(WriteProblem::Damaged.into());
    }
    let mut entries = Vec::new();
    let mut there = Vec::new();
    let mut taken: BTreeMap<String, &Record> = BTreeMap::new();
    for record in records {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        let key = record.citation_key().ok().flatten().ok_or(WriteProblem::Invalid)?;
        match read.check(key, Some(record)) {
            KeyCheck::In { .. } => {
                there.push(key.to_owned());
                continue;
            }
            KeyCheck::MayNameAnother {
                doubt: Doubt::Fields, ..
            } if !read.record(key).is_none_or(|held| another_work(held, record)) => {
                there.push(key.to_owned());
                continue;
            }
            KeyCheck::Missing => {
                bib::check_links(&file)?;
                if !file.key_unused(key) {
                    return Err(WriteProblem::KeyTaken.into());
                }
            }
            _ => return Err(WriteProblem::KeyTaken.into()),
        }
        if record.parent_missing {
            return Err(WriteProblem::WouldChange.into());
        }
        if let Some(previous) = taken.insert(key.to_lowercase(), record) {
            if previous.id != record.id && !previous.same_work_as(record, key) {
                return Err(WriteProblem::KeyTaken.into());
            }
            continue;
        }
        let mut fields = record.csl.to_map();
        if marked {
            super::mark(&mut fields);
        }
        entries.push((key.to_owned(), bib::entry(&file, key, &fields)?));
    }
    let step = match entries.is_empty() {
        true => None,
        false => Some(logbook::bib::adding(&target.resolved, &file, &entries)?),
    };
    let keys = entries.into_iter().map(|(key, _)| key).collect();
    Ok(Adding { step, keys, there })
}

/// Add the entries `file` lacks. A file saved since it was read is refused as
/// changed, and the write is cancelled when it no longer `stands`.
pub(crate) fn append(
    store: &Proposals,
    file: &Fresh,
    records: &[&Record],
    stands: &dyn Fn() -> bool,
    cancel: &Cancellation,
) -> Result<Option<Appended>, WriteError> {
    append_for(store, file, records, logbook::Undo::Here, stands, cancel)
}

fn append_for(
    store: &Proposals,
    file: &Fresh,
    records: &[&Record],
    undo: logbook::Undo,
    stands: &dyn Fn() -> bool,
    cancel: &Cancellation,
) -> Result<Option<Appended>, WriteError> {
    let store = store.lock()?;
    let Adding {
        step: Some(step), keys, ..
    } = adding(file, records, false, cancel)?
    else {
        return Ok(None);
    };
    let mut change = {
        let title = catalogue::say(catalogue::language(), "home-add-reference", &[]);
        Change::by_person("add-reference", title, vec![step])?
    };
    change.undo = undo;
    let check = || {
        if !stands() {
            return Err(WriteProblem::Cancelled.into());
        }
        Ok(bib::check_write(&file.target, &file.text, cancel)?)
    };
    let undo = make(&store, change, &check)?.change;
    Ok(Some(Appended { keys, undo }))
}

/// The key under which `file` has the work of `record`. A co-author's own key
/// for it wins, but one that can also name another work settles nothing.
pub(crate) fn held<'a>(file: &'a Fresh, record: &Record) -> Result<Option<&'a str>, WriteError> {
    let keys = file.read.keys_of(record);
    let sure = |key: &&&str| matches!(file.read.check(key, Some(record)), KeyCheck::In { .. });
    match keys.iter().find(sure) {
        None if !keys.is_empty() => Err(WriteProblem::KeyTaken.into()),
        key => Ok(key.copied()),
    }
}

/// Refuse a change that waited when someone brought one of its works meanwhile
/// under another key.
pub(crate) fn still_new(change: &Change) -> Result<(), WriteError> {
    for step in &change.steps {
        let Some(path) = step.document.file() else { continue };
        let new = step.edits.iter().filter(|edit| edit.before.is_none());
        let new: Vec<_> = new.filter_map(|edit| edit.after.as_ref()?.text.as_deref()).collect();
        let had = fresh(path, None)?.read.has_under_another_key(path, &new.join("\n"));
        if had.map_err(|_| WriteProblem::Damaged)? {
            return Err(WriteProblem::Changed.into());
        }
    }
    Ok(())
}

/// Whether a change that waited still brings only what is new, each under a key
/// nobody took meanwhile.
pub(crate) fn still_fits(change: &Change) -> Result<(), WriteError> {
    still_new(change)?;
    for step in &change.steps {
        let Some(path) = step.document.file() else { continue };
        let file = fresh(path, None)?;
        let file = BibFile::read(&file.text).map_err(bib::problem)?;
        let mut new = step.edits.iter().filter(|edit| edit.before.is_none());
        if new.any(|edit| !file.key_unused(&edit.spot)) {
            return Err(WriteProblem::KeyTaken.into());
        }
    }
    Ok(())
}

/// Make a change in files. An older Undo must not take out what it brings.
pub(crate) fn make(
    store: &Locked,
    change: Change,
    check: &dyn Fn() -> Result<(), WriteError>,
) -> Result<Receipt, WriteError> {
    store.logbook().make(store, change, check)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cited(key: &str, title: &str) -> Record {
        let text = format!("@book{{{key},title={{{title}}},author={{Vale, Ada}},year={{2026}}}}\n");
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("cited.bib");
        std::fs::write(&path, text).unwrap();
        keys(&path, None).record(key).unwrap().clone()
    }

    #[test]
    fn the_second_alias_owner_can_name_another_work() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        std::fs::write(
            &path,
            "@book{first,ids={old},title={Invented Lantern}}\n@book{second,ids={old},title={Imagined Bridge}}\n",
        )
        .unwrap();
        let cited = cited("old", "Invented Lantern");
        let read = keys(&path, None);
        let clash = read.named("old").find(|other| another_work(other, &cited));
        assert_eq!(clash, read.record("second"));
        assert!(clash.is_some());
    }

    #[test]
    fn another_work_under_the_key_is_never_counted_as_there() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let theirs = "@book{vale,title={Winter Maps},author={Fen, Otto},year={1980}}\n";
        std::fs::write(&path, theirs).unwrap();
        let add = |records: &[&Record]| {
            let file = fresh(&path, None).unwrap();
            append(&store, &file, records, &|| true, &Cancellation::default())
        };
        let (vale, bridge) = (cited("vale", "Invented Lantern"), cited("bridge", "Imagined Bridge"));
        for records in [&[&vale][..], &[&vale, &bridge]] {
            assert_eq!(
                add(records).err().map(|error| error.kind()),
                Some(WriteProblem::KeyTaken)
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), theirs);
        }
        // The same work with a longer title and another year is there.
        std::fs::write(
            &path,
            "@book{vale,title={Invented Lantern: A Study},author={Vale, Ada},year={2025}}\n",
        )
        .unwrap();
        assert!(add(&[&vale]).unwrap().is_none());
    }

    #[test]
    fn a_reference_removed_between_two_tries_is_added_again() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let (lantern, bridge) = (cited("lantern", "Invented Lantern"), cited("bridge", "Imagined Bridge"));
        std::fs::write(
            &path,
            "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n",
        )
        .unwrap();
        let mut looks = 0;
        let settled = settle(
            &store,
            &path,
            None,
            &[lantern, bridge],
            logbook::Undo::Here,
            &|| true,
            |_| {
                looks += 1;
                if looks == 1 {
                    std::fs::write(&path, "% Someone else emptied the file\n").unwrap();
                }
            },
        );
        assert!(settled.open.is_empty() && settled.undo.is_some());
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.contains("@book{lantern,") && written.contains("@book{bridge,"),
            "{written}"
        );
    }

    #[test]
    fn a_key_that_a_second_entry_also_answers_to_is_not_settled() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let text = "@book{lantern,title={Invented Lantern},author={Vale, Ada},year={2026}}\n\
                    @book{harbor,ids={lantern},title={Invented Harbor}}\n";
        std::fs::write(&path, text).unwrap();
        let settled = settle(
            &store,
            &path,
            None,
            &[cited("lantern", "Invented Lantern")],
            logbook::Undo::Here,
            &|| true,
            |_| {},
        );
        assert!(matches!(
            settled.open[..],
            [(0, Unsettled::Problem(WriteProblem::KeyTaken))]
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn one_reference_whose_key_is_taken_does_not_hold_up_the_others() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let harbor = "@book{lantern,title={Invented Harbor},author={Fen, Mira},year={2019}}\n";
        std::fs::write(&path, harbor).unwrap();
        let cited = [
            cited("lantern", "Imagined Lantern"),
            cited("bridge", "Imagined Bridge"),
            cited("bridge", "Quiet Orchards"),
            cited("Bridge", "Fen Meadows"),
        ];
        let mut settled = settle(&store, &path, None, &cited, logbook::Undo::Here, &|| true, |_| {});
        let spelling = settled.open.iter().position(|(place, _)| *place == 3).unwrap();
        let (_, why) = settled.open.remove(spelling);
        assert!(matches!(why, Unsettled::Problem(WriteProblem::KeyTaken)));
        let clashes: Vec<_> = settled
            .open
            .iter()
            .map(|(place, why)| match why {
                Unsettled::Clash(other) => (*place, other.csl.get("title").unwrap().as_str().unwrap().to_owned()),
                Unsettled::Problem(problem) => panic!("{problem:?}"),
                Unsettled::Withdrawn => panic!("withdrawn"),
            })
            .collect();
        assert_eq!(clashes, [(0, "Invented Harbor".into()), (2, "Imagined Bridge".into())]);
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(written.starts_with(harbor) && written.matches("@book{bridge,").count() == 1);
    }

    /// Settings are asked first, so a save by another editor just before Ibis
    /// writes is still seen.
    #[test]
    fn a_file_saved_in_the_last_instant_is_not_overwritten() {
        let dir = crate::test_support::scratch().unwrap();
        let path = dir.path().join("project.bib");
        let store = Proposals::beside(&dir.path().join("settings.json"));
        let harbor = "@book{harbor,title={Invented Harbor},author={Fen, Mira},year={2019}}\n";
        std::fs::write(&path, "").unwrap();
        let saved = std::cell::Cell::new(false);
        let stands = || {
            if !saved.replace(true) {
                std::fs::write(&path, harbor).unwrap();
            }
            true
        };
        settle(
            &store,
            &path,
            None,
            &[cited("lantern", "Invented Lantern")],
            logbook::Undo::Here,
            &stands,
            |_| {},
        );
        assert!(saved.get());
        assert!(std::fs::read_to_string(&path).unwrap().contains("Invented Harbor"));
    }
}
