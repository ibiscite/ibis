//! A merge that also changes the texts citing its keys. One record says what
//! every file held before and holds after, written before the first of them
//! changes. Saving, recovery after a stop and Undo all follow that record, so
//! they can't disagree: all of the merge stands, or none of it.
use super::{Proposals, Target, WriteError, WriteProblem, bib, manuscript, store::Recovered};
use crate::{Cancellation, chosen::Chosen};
use ibis_core::contract::{Fingerprint, Language};
use ibis_os::atomic_file::{AtomicFile, sync_directory};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct Edit {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

/// How a record's file name starts, beside the proposals, while its files are
/// being written or put back.
pub(super) const UNFINISHED: &str = "merge-";
/// And once all are written, for its Undo.
const DONE: &str = "merged-";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Merge {
    library: PathBuf,
    /// In the order they are written, the last put back first: the list, unless
    /// it already has everything, and then the texts that need its keys.
    files: Vec<Change>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    path: PathBuf,
    resolved: PathBuf,
    before: String,
    after: String,
}

/// How far a merge got.
enum Got {
    /// This many files are written, and the others are as before.
    Written(usize),
    /// Someone changed or removed these since.
    Changed(Vec<PathBuf>),
}

impl Change {
    fn replace(
        &self,
        target: &Target,
        now: &str,
        next: &str,
        check: impl FnOnce() -> Result<(), WriteError>,
    ) -> Result<(), WriteError> {
        let staged = AtomicFile::new(&target.path, next.as_bytes())
            .and_then(AtomicFile::stored)
            .map_err(|_| WriteProblem::NotWritten)?;
        check()?;
        bib::check_write(target, now, &Cancellation::default())?;
        Ok(staged.replace().map_err(|_| WriteProblem::NotWritten)?)
    }
}

impl Merge {
    fn target(&self, file: &Change) -> Result<Target, WriteError> {
        if file.path == self.library {
            bib::target(Chosen::saved(&file.path))
        } else {
            manuscript::target(&file.path)
        }
    }

    /// Files are written in order, so behind one that is as before none is.
    fn got(&self) -> Result<Got, WriteError> {
        let (mut written, mut changed) = (0, Vec::new());
        for file in &self.files {
            match bib::read(&file.path) {
                Ok(text) if text == file.after => written += 1,
                Ok(text) if text == file.before => break,
                Ok(_) => changed.push(file.path.clone()),
                Err(_) if gone(&file.path) => changed.push(file.path.clone()),
                Err(error) => return Err(error),
            }
        }
        Ok(if changed.is_empty() {
            Got::Written(written)
        } else {
            Got::Changed(changed)
        })
    }

    /// Put the first `written` files back.
    fn put_back(&self, written: usize) -> Result<(), WriteError> {
        self.files[..written].iter().rev().try_for_each(|file| {
            let target = self.target(file)?;
            file.replace(&target, &file.after, &file.before, || Ok(()))
        })
    }

    /// End what a stop, a failed write or a failed Undo left open: whole or put
    /// back, unless someone changed a file since. Then all stay as they are.
    fn settle(&self, record: &Path) -> Result<Got, WriteError> {
        let got = match self.got()? {
            Got::Written(all) if all == self.files.len() => {
                finish(record);
                return Ok(Got::Written(all));
            }
            Got::Written(some) => {
                self.put_back(some)?;
                Got::Written(0)
            }
            changed @ Got::Changed(_) => changed,
        };
        let _ = std::fs::remove_file(record);
        Ok(got)
    }

    fn halfway(&self, changed: &[PathBuf]) -> WriteError {
        let files: Vec<_> = if changed.is_empty() {
            self.files.iter().map(|file| super::place(&file.path)).collect()
        } else {
            changed.iter().map(|path| super::place(path)).collect()
        };
        WriteError::naming(WriteProblem::MergeHalfway, files.iter().map(String::as_str))
    }
}

/// A folder that is there without the file: it was moved or deleted. Without
/// the folder, its drive can come back.
fn gone(path: &Path) -> bool {
    let path = path.to_owned();
    ibis_sources::inspect_io(move || matches!(path.try_exists(), Ok(false)) && path.parent().is_some_and(Path::is_dir))
        .unwrap_or(false)
}

fn renamed(record: &Path, prefix: &str) -> Option<PathBuf> {
    let id = record.file_stem()?.to_str()?.split_once('-')?.1;
    let to = record.with_file_name(format!("{prefix}{id}.json"));
    std::fs::rename(record, &to).ok()?;
    sync_directory(&to);
    Some(to)
}

/// Keep the record for Undo. One that can't be renamed now is still whole.
fn finish(record: &Path) {
    renamed(record, DONE);
}

/// What Undo asks for, whatever the record is called at the time.
fn token(record: &Path) -> Option<Fingerprint> {
    let id = record.file_stem()?.to_str()?.split_once('-')?.1;
    Some(Fingerprint::of_bytes(format!("merge {id}").as_bytes()))
}

/// End a merge that a crash cut short. The caller holds the writer lock.
pub(super) fn settle(store: &Proposals, record: &Path) {
    let Some(merge) = store.read_note::<Merge>(record) else {
        return;
    };
    // A drive that is away can come back.
    let Ok(got) = merge.got() else { return };
    let what = match got {
        Got::Written(some) if some == 0 || some == merge.files.len() => None,
        Got::Written(_) => Some(Recovered::Merge),
        Got::Changed(files) => Some(Recovered::MergeChanged(files)),
    };
    if merge.settle(record).is_ok()
        && let Some(what) = what
    {
        let _ = store.report(what, &merge.library);
    }
}

/// Merges that wait for a drive to come back, by their lists. Said once.
pub(super) fn waiting(store: &Proposals, language: Language) -> Vec<String> {
    let records = store.notes(UNFINISHED).into_iter();
    let new = records.filter_map(|record| {
        let merge = store.read_note::<Merge>(&record)?;
        super::store::first_warning(&record).then_some(merge.library)
    });
    new.map(|library| crate::catalogue::say(language, "merge-interrupted", &[("library", &super::place(&library))]))
        .collect()
}

/// Nothing is saved over a file of a merge that is still to be put back.
pub(super) fn check_settled(store: &Proposals, target: &Target) -> Result<(), WriteError> {
    for record in store.notes(UNFINISHED) {
        if let Some(merge) = store.read_note::<Merge>(&record)
            && merge.files.iter().any(|file| file.resolved == target.resolved)
        {
            return Err(merge.halfway(&[]));
        }
    }
    Ok(())
}

/// Take back the merge `named`, if it is one: every file at once, while all are
/// as it left them. The caller holds the writer lock.
pub(super) fn undo(store: &Proposals, named: &Fingerprint) -> Option<Result<(), WriteError>> {
    let mut records = store.notes(DONE).into_iter();
    let record = records.find(|record| token(record).as_ref() == Some(named))?;
    let merge = store.read_note::<Merge>(&record)?;
    let undone = || {
        let all = merge.files.len();
        if !matches!(merge.got()?, Got::Written(written) if written == all) {
            return Err(WriteProblem::Changed.into());
        }
        let record = renamed(&record, UNFINISHED).ok_or(WriteProblem::NotSaved)?;
        let result = merge.put_back(all);
        match merge.settle(&record) {
            // Nothing was put back, so Undo can be tried again.
            Ok(Got::Written(written)) if written == all => result,
            Ok(Got::Written(_)) => Ok(()),
            Ok(Got::Changed(files)) => Err(merge.halfway(&files)),
            Err(_) => Err(merge.halfway(&[])),
        }
    };
    Some(undone())
}

/// Write the merged list and `texts`, once the `inputs` are read to be as the
/// preview showed them. Returns what its Undo asks for.
pub(super) fn write(
    store: &Proposals,
    library: Edit,
    inputs: &[(PathBuf, Fingerprint)],
    texts: Vec<Edit>,
    cancel: &Cancellation,
) -> Result<Fingerprint, WriteError> {
    let _lock = store.lock()?;
    let bib = bib::target(Chosen::saved(&library.path))?;
    let check = || -> Result<(), WriteError> {
        for (i, (input, expected)) in inputs.iter().enumerate() {
            cancel.check().map_err(|_| WriteProblem::Cancelled)?;
            let current = if i == 0 {
                bib::read(input).ok().map(|text| Fingerprint::of_bytes(text.as_bytes()))
            } else {
                let stop = cancel.clone();
                ibis_sources::document::read(
                    input,
                    ibis_sources::document::MAX_OFFICE_BYTES,
                    std::sync::Arc::new(move || stop.is_cancelled()),
                )
                .ok()
                .map(|bytes| Fingerprint::of_bytes(&bytes))
            };
            if current.as_ref() != Some(expected) {
                return Err(WriteProblem::Changed.into());
            }
        }
        Ok(())
    };
    if texts.is_empty() {
        return bib::replace_while(store, &bib, &library.before, &library.after, check, cancel);
    }
    let mut seen = BTreeSet::new();
    let mut targets = Vec::new();
    let mut merge = Merge {
        library: bib.path.clone(),
        files: Vec::new(),
    };
    for edit in std::iter::once(library).chain(texts) {
        let target = if edit.path == merge.library {
            bib.clone()
        } else {
            manuscript::target(&edit.path)?
        };
        if !seen.insert(target.resolved.clone()) {
            return Err(WriteProblem::Invalid.into());
        }
        check_settled(store, &target)?;
        bib::check_write(&target, &edit.before, cancel)?;
        if edit.after.len() as u64 > ibis_sources::MAX_LIBRARY_BYTES {
            return Err(WriteProblem::TooLarge.into());
        }
        // Probe the destination and directory, retaining no staged files.
        drop(AtomicFile::new(&target.path, &[]).map_err(|_| WriteProblem::NotWritten)?);
        if edit.before != edit.after {
            merge.files.push(Change {
                path: target.path.clone(),
                resolved: target.resolved.clone(),
                before: edit.before,
                after: edit.after,
            });
            targets.push(target);
        }
    }
    check()?;
    let record = store.note(UNFINISHED, &merge)?;
    let written = merge.files.iter().zip(&targets).try_for_each(|(file, target)| {
        file.replace(target, &file.before, &file.after, || {
            Ok(cancel.check().map_err(|_| WriteProblem::Cancelled)?)
        })
    });
    let undo = token(&record).ok_or(WriteProblem::NotSaved)?;
    match merge.settle(&record) {
        Ok(Got::Written(all)) if all == merge.files.len() => {
            store.keep_newest(DONE);
            Ok(undo)
        }
        Ok(Got::Written(_)) => Err(written.err().unwrap_or(WriteProblem::Changed.into())),
        Ok(Got::Changed(files)) => Err(merge.halfway(&files)),
        Err(_) => Err(merge.halfway(&[])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "@book{fen,title={Clouds}}\n";
    const MERGED: &str = "@book{fen,title={Clouds}}\n@book{fena,title={Mist}}\n";
    const TEXTS: [&str; 2] = ["first.md", "second.md"];

    /// A merge into a list and two texts, stopped after some of its files.
    struct Stopped {
        dir: tempfile::TempDir,
        store: Proposals,
    }

    impl Stopped {
        fn after(written: usize) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let store = Proposals::beside(&dir.path().join("settings.json"));
            let this = Self { dir, store };
            this.write("ours.bib", LIST);
            for text in TEXTS {
                this.write(text, "[@fen]");
            }
            let lock = this.store.lock().unwrap();
            let change = |name: &str, before: &str, after: &str| Change {
                path: this.path(name),
                resolved: this.path(name).canonicalize().unwrap(),
                before: before.into(),
                after: after.into(),
            };
            let merge = Merge {
                library: this.path("ours.bib"),
                files: vec![
                    change("ours.bib", LIST, MERGED),
                    change(TEXTS[0], "[@fen]", "[@fena]"),
                    change(TEXTS[1], "[@fen]", "[@fena]"),
                ],
            };
            this.store.note(UNFINISHED, &merge).unwrap();
            for file in &merge.files[..written] {
                std::fs::write(&file.path, &file.after).unwrap();
            }
            drop(lock);
            this
        }

        fn path(&self, name: &str) -> PathBuf {
            ibis_sources::plain_path(&self.dir.path().canonicalize().unwrap().join(name))
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.path(name), text).unwrap();
        }

        fn read(&self) -> [String; 3] {
            ["ours.bib", TEXTS[0], TEXTS[1]].map(|name| std::fs::read_to_string(self.path(name)).unwrap_or_default())
        }

        fn merge(&self, texts: &[&str]) -> Result<Fingerprint, WriteError> {
            let read = |name: &str| std::fs::read_to_string(self.path(name)).unwrap();
            let library = Edit {
                path: self.path("ours.bib"),
                before: read("ours.bib"),
                after: MERGED.into(),
            };
            let inputs = [(self.path("ours.bib"), Fingerprint::of_bytes(library.before.as_bytes()))];
            let texts = texts.iter().map(|name| Edit {
                path: self.path(name),
                before: read(name),
                after: "[@fena]".into(),
            });
            write(&self.store, library, &inputs, texts.collect(), &Cancellation::default())
        }

        fn said(&self) -> Option<String> {
            self.store.interrupted(Language::English)
        }
    }

    #[test]
    fn a_stopped_merge_is_put_back_before_anyone_writes_again() {
        for written in 0..=3 {
            let merge = Stopped::after(written);
            merge.store.settle();
            let whole = written == 3;
            let (list, text) = if whole { (MERGED, "[@fena]") } else { (LIST, "[@fen]") };
            assert_eq!(merge.read(), [list, text, text], "{written}");
            assert_eq!(merge.said().is_some(), (1..3).contains(&written));
            assert!(merge.said().is_none());
            assert_eq!(merge.store.notes(DONE).len(), usize::from(whole));
        }
        // Also when another merge is the first to come.
        let merge = Stopped::after(2);
        assert!(merge.merge(&[]).is_err(), "it was planned on half a merge");
        assert_eq!(merge.read(), [LIST, "[@fen]", "[@fen]"]);
        merge.merge(&TEXTS).unwrap();
        assert_eq!(merge.read(), [MERGED, "[@fena]", "[@fena]"]);
    }

    #[test]
    fn recovery_never_takes_back_a_later_merge() {
        // Nothing was written, whatever became of a text since.
        let merge = Stopped::after(0);
        std::fs::remove_file(merge.path(TEXTS[0])).unwrap();
        merge.merge(&[]).unwrap();
        merge.write(TEXTS[0], "[@fen]");
        merge.store.settle();
        assert_eq!(merge.read(), [MERGED, "[@fen]", "[@fen]"]);
        assert!(merge.said().is_none());

        // The list was, and a text was moved away: all stay, and it is said.
        let merge = Stopped::after(1);
        std::fs::remove_file(merge.path(TEXTS[0])).unwrap();
        merge.write("later.md", "[@fen]");
        merge.merge(&["later.md"]).unwrap();
        merge.write(TEXTS[0], "[@fen]");
        merge.store.settle();
        assert_eq!(merge.read(), [MERGED, "[@fen]", "[@fen]"]);
        assert_eq!(std::fs::read_to_string(merge.path("later.md")).unwrap(), "[@fena]");
        assert!(merge.said().unwrap().contains(TEXTS[0]));
    }

    #[test]
    fn recovery_leaves_files_changed_since_and_names_them() {
        for (written, changed) in [(1, "ours.bib"), (2, "ours.bib"), (2, TEXTS[0]), (2, TEXTS[1])] {
            let merge = Stopped::after(written);
            merge.write(changed, "Edited since");
            let before = merge.read();
            merge.store.settle();
            assert_eq!(merge.read(), before);
            assert!(merge.said().unwrap().contains(changed), "{written} {changed}");
            assert!(merge.said().is_none());
            assert!(merge.store.notes(UNFINISHED).is_empty());
        }
    }

    #[test]
    fn while_a_drive_is_away_nothing_is_saved_over_the_other_files() {
        let merge = Stopped::after(2);
        let folder = merge.path("drive");
        std::fs::create_dir(&folder).unwrap();
        // As if the first text had been on that drive.
        let record = merge.store.notes(UNFINISHED).remove(0);
        let mut plan: Merge = merge.store.read_note(&record).unwrap();
        plan.files[1].path = folder.join(TEXTS[0]);
        plan.files[1].resolved = plan.files[1].path.clone();
        std::fs::write(&record, serde_json::to_vec(&plan).unwrap()).unwrap();
        std::fs::rename(merge.path(TEXTS[0]), folder.join(TEXTS[0])).unwrap();
        let away = merge.path("away");
        std::fs::rename(&folder, &away).unwrap();

        merge.write("later.md", "[@fen]");
        for texts in [&[][..], &["later.md"]] {
            assert_eq!(merge.merge(texts).unwrap_err().kind(), WriteProblem::MergeHalfway);
        }
        assert!(merge.said().unwrap().contains("ours.bib"));
        assert!(merge.said().is_none());
        std::fs::rename(&away, &folder).unwrap();
        merge.store.settle();
        assert_eq!(merge.read(), [LIST, "", "[@fen]"]);
        assert_eq!(std::fs::read_to_string(folder.join(TEXTS[0])).unwrap(), "[@fen]");
        assert!(merge.said().is_some());
    }

    #[test]
    fn a_stopped_undo_is_finished_and_one_that_no_longer_fits_changes_nothing() {
        let cancel = Cancellation::default();
        for back in 0..=3 {
            let merge = Stopped::after(0);
            let token = merge.merge(&TEXTS).unwrap();
            let undo = || bib::undo(&merge.store, &merge.path("ours.bib"), &token, &cancel);
            for name in ["ours.bib", TEXTS[1]] {
                let text = std::fs::read_to_string(merge.path(name)).unwrap();
                merge.write(name, "Edited since");
                let before = merge.read();
                assert_eq!(undo().unwrap_err().kind(), WriteProblem::Changed);
                assert_eq!(merge.read(), before);
                merge.write(name, &text);
            }
            // Undo stops after it has put `back` files back, the last first.
            let record = merge.store.notes(DONE).remove(0);
            renamed(&record, UNFINISHED).unwrap();
            for name in [TEXTS[1], TEXTS[0], "ours.bib"].iter().take(back) {
                merge.write(name, if *name == "ours.bib" { LIST } else { "[@fen]" });
            }
            merge.store.settle();
            if back == 0 {
                assert_eq!(merge.read(), [MERGED, "[@fena]", "[@fena]"]);
                undo().unwrap();
            }
            assert_eq!(merge.read(), [LIST, "[@fen]", "[@fen]"], "{back}");
            assert!(undo().is_err());
        }
    }

    #[test]
    fn only_the_newest_merges_keep_their_undo() {
        let merge = Stopped::after(0);
        let mut tokens = Vec::new();
        for _ in 0..super::super::store::MAX_BACKUPS + 1 {
            merge.write("ours.bib", LIST);
            merge.write(TEXTS[0], "[@fen]");
            tokens.push(merge.merge(&TEXTS[..1]).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let undo = |token| bib::undo(&merge.store, &merge.path("ours.bib"), token, &Cancellation::default());
        assert!(undo(&tokens[0]).is_err());
        undo(&tokens[tokens.len() - 1]).unwrap();
        assert_eq!(merge.read()[0], LIST);
    }
}
