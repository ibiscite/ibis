//! Citations that came along with a copied paragraph. The keys in it are the
//! first document's: here they can be missing, or name another paper. The
//! papers are added to this document's `.bib`, a key that means two papers is
//! changed in the copied lines alone, and one Undo takes all of it back.
#[cfg(test)]
mod tests;

use super::bibtools::merge::{Merged, Text};
use super::{WriteError, WriteProblem, bib, change, manuscript};
use crate::chosen::Chosen;
use crate::logbook::{self, Document, Relied};
use crate::service::{DispatchResult, bibliography_files};
use crate::{Cancellation, Engine, catalogue};
use ibis_core::contract::{EngineError, ErrorCode, ExitCode, Fingerprint, Record, TextKind};
use ibis_sources::bibtex_edit::BibFile;
use ibis_sources::bibtex_tools as tools;
use ibis_sources::document::without_bom;
use ibis_sources::project::{ProjectBibliography, another_work};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Fewer words than this can stand in any two documents by chance.
const TELLING: usize = 4;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CarryRequest {
    /// The text the paragraph was pasted into, as an absolute path.
    pub document: PathBuf,
    /// The text it was copied from.
    pub from: PathBuf,
    /// Write exactly what the preview with this token showed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Fingerprint>,
}

/// A paper the copied lines cite that this document's list lacks.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct CarriedPaper {
    /// Its key here.
    pub key: String,
    pub title: String,
}

/// A key the two documents don't use for the same thing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct CarriedKey {
    /// As it was copied.
    pub key: String,
    /// As the copied lines cite the paper from now on.
    pub now: String,
    /// The paper it names in the first document.
    pub title: String,
    /// The other paper it names here, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub here: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct CarriedLine {
    pub line: usize,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct CarryResult {
    /// The list that gets the papers.
    pub file: String,
    /// How many lines with citations stand in both documents.
    pub copied: usize,
    pub added: Vec<CarriedPaper>,
    pub changed: Vec<CarriedKey>,
    pub lines: Vec<CarriedLine>,
    /// Copied keys that the first document's own list doesn't have either.
    pub unknown: Vec<String>,
    /// Give this back to write what is shown. None when nothing is to be done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<Fingerprint>,
    /// Takes the whole change back, once it is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo: Option<Fingerprint>,
}

impl CarryResult {
    /// What will be done, or was, in one sentence or two.
    pub fn summary(&self) -> String {
        let say =
            |id, count: usize| catalogue::counted(id, &[("file", &self.file)], &[("count", count)]).unwrap_or_default();
        if self.copied == 0 {
            return catalogue::text("carry-none", None, &[]).unwrap_or_default();
        }
        let mut said = Vec::new();
        if self.added.is_empty() && self.changed.is_empty() {
            if self.unknown.is_empty() {
                said.push(say("carry-right", self.copied));
            }
        } else {
            let written = self.undo.is_some();
            if !self.added.is_empty() {
                said.push(say(if written { "carry-added" } else { "carry-add" }, self.added.len()));
            }
            if !self.lines.is_empty() {
                let id = if written { "carry-changed" } else { "carry-change" };
                said.push(say(id, self.lines.len()));
            }
        }
        said.join(" ")
    }

    /// Each key that means something else here, and each nobody can explain.
    pub fn notes(&self) -> Vec<String> {
        let mut notes: Vec<_> = (self.changed.iter())
            .map(|key| {
                let args = [("key", key.key.as_str()), ("now", &key.now), ("title", &key.title)];
                match &key.here {
                    Some(here) => {
                        let [a, b, c] = args;
                        catalogue::text("carry-clash", None, &[a, b, c, ("here", here)])
                    }
                    None => catalogue::text("carry-other-key", None, &args),
                }
                .unwrap_or_default()
            })
            .collect();
        if !self.unknown.is_empty() {
            let keys = self.unknown.join(", ");
            notes.extend(catalogue::text("carry-unknown", None, &[("keys", &keys)]));
        }
        notes
    }

    fn print(&self) -> String {
        let mut lines = vec![self.summary()];
        lines.extend(self.notes());
        lines.extend(
            self.added
                .iter()
                .map(|paper| format!("+ {}: {}", paper.key, paper.title)),
        );
        for line in &self.lines {
            lines.push(format!("{}:\n- {}\n+ {}", line.line, line.before, line.after));
        }
        if let Some(token) = &self.undo {
            lines.extend(catalogue::text(
                "cli-carry-undo",
                None,
                &[("file", self.file.as_str()), ("token", token.as_str())],
            ));
        } else if let Some(token) = &self.confirm {
            lines.extend(catalogue::text("cli-carry-confirm", None, &[("token", token.as_str())]));
        }
        lines.join("\n") + "\n"
    }
}

/// Lines of `text` that were copied from `other`: they cite something and read
/// the same there. Lines beside each other count together, so that a citation
/// on a line of its own belongs to its paragraph.
fn copied(text: &str, keys: &manuscript::Keys, other: &str) -> BTreeSet<usize> {
    let there: BTreeSet<&str> = other.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    let cited = keys.cited();
    let mut found = BTreeSet::new();
    let mut run = Vec::new();
    let mut words = 0;
    let mut end = |run: &mut Vec<usize>, words: &mut usize| {
        let citing = run.drain(..).filter(|line| cited.contains_key(line));
        if std::mem::take(words) >= TELLING {
            found.extend(citing);
        }
    };
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if !there.contains(line) {
            end(&mut run, &mut words);
            continue;
        }
        let number = index + 1;
        let keys = cited.get(&number).map_or(&[][..], Vec::as_slice);
        words += line
            .split_whitespace()
            .filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() > 1)
            .filter(|word| !keys.iter().any(|key| word.contains(key)))
            .count();
        run.push(number);
    }
    end(&mut run, &mut words);
    found
}

/// A `.bib` file and its bytes at the time.
struct List {
    path: PathBuf,
    text: String,
}

impl List {
    fn read(path: PathBuf) -> Result<Self, WriteError> {
        let text = bib::read(&path)?;
        Ok(Self { path, text })
    }

    fn works(&self, text: &str) -> Result<ProjectBibliography, WriteError> {
        ProjectBibliography::from_text(&self.path, text).map_err(|_| WriteProblem::Damaged.into())
    }
}

struct Plan {
    result: CarryResult,
    list: List,
    merged: Merged,
}

fn refused(problem: tools::MergeProblem) -> WriteError {
    match problem {
        tools::MergeProblem::Repeated(key) => WriteError::naming(WriteProblem::Repeated, std::iter::once(key.as_str())),
        tools::MergeProblem::Unreadable => WriteProblem::Damaged.into(),
        tools::MergeProblem::StringConflict(_) => WriteProblem::StringConflict.into(),
    }
}

fn plan(document: &Path, from: &Path, cancel: &Cancellation) -> Result<Plan, EngineError> {
    for path in [document, from] {
        if !path.is_absolute() || TextKind::of(path).is_none() {
            return Err(WriteError::from(WriteProblem::Invalid).into());
        }
    }
    let lists = |path: &Path| -> Result<Vec<PathBuf>, EngineError> {
        let (files, failed) = bibliography_files(path, cancel)?;
        if !failed.is_empty() {
            return Err(WriteError::from(WriteProblem::Unreadable).into());
        }
        Ok(files)
    };
    let ours = lists(document)?;
    let theirs = lists(from)?;
    // With two lists, only the person knows which one a new paper belongs in.
    let ([ours], false) = (ours.as_slice(), theirs.is_empty()) else {
        return Err(WriteError::from(WriteProblem::NoTarget).into());
    };
    let ours = PathBuf::from(Chosen::file(ours).map_err(|_| WriteError::from(WriteProblem::Unreadable))?);
    Ok(planned(document, from, List::read(ours)?, theirs, cancel)?)
}

fn planned(
    document: &Path,
    from: &Path,
    ours: List,
    theirs: Vec<PathBuf>,
    cancel: &Cancellation,
) -> Result<Plan, WriteError> {
    let before = bib::read(document)?;
    let source = bib::read(from)?;
    let bom = before.len() - without_bom(&before).len();
    let keys = manuscript::keys(document, &before, cancel).ok_or(WriteProblem::Unreadable)?;
    let copied = copied(&before[bom..], &keys, without_bom(&source));
    let cited = keys.cited();
    let mut unsettled: BTreeSet<&str> = (cited.iter())
        .filter(|(line, _)| copied.contains(line))
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect();

    let mut result = CarryResult {
        file: super::place(&ours.path),
        copied: copied.len(),
        added: Vec::new(),
        changed: Vec::new(),
        lines: Vec::new(),
        unknown: Vec::new(),
        confirm: None,
        undo: None,
    };
    let here = ours.works(&ours.text)?;
    let mut inputs = Vec::new();
    let mut list = ours.text.clone();
    // What each copied key means, and the key that names it here.
    let mut settled = BTreeMap::new();
    for path in theirs {
        cancel.check().map_err(|_| WriteProblem::Cancelled)?;
        let other = List::read(path)?;
        inputs.push((other.path.clone(), Fingerprint::of_bytes(other.text.as_bytes())));
        let there = other.works(&other.text)?;
        let found: Vec<_> = (unsettled.iter())
            .filter_map(|&key| Some((key, there.work(key)?.clone())))
            .collect();
        unsettled.retain(|key| there.work(key).is_none());
        // One list for both documents: every key means what it meant.
        if found.is_empty() || same_file(&other.path, &ours.path) {
            continue;
        }
        let (into, theirs) = (
            BibFile::read(&list).map_err(bib::problem)?,
            BibFile::read(&other.text).map_err(bib::problem)?,
        );
        let folders = ours.path.parent().zip(other.path.parent());
        let mut keep = BTreeSet::new();
        let merged = tools::merge(&into, &theirs, folders, |merged| {
            keep = needed(merged, found.iter().map(|(key, _)| *key));
            let added = merged.added.iter().map(|added| added.key.clone());
            added.filter(|key| !keep.contains(key)).collect()
        })
        .map_err(refused)?;
        let mut text = merged.text.clone();
        merged.protect_files(&mut text, into.entries().len()).map_err(refused)?;
        let kept = merged.added.iter().filter(|added| keep.contains(&added.key));
        result.added.extend(kept.map(|added| CarriedPaper {
            key: added.key.clone(),
            title: added.title.clone(),
        }));
        for (key, work) in found {
            let now = destination(&merged, key).to_owned();
            if now != key {
                result.changed.push(CarriedKey {
                    key: key.to_owned(),
                    now: now.clone(),
                    title: title(&work),
                    here: here.work(key).filter(|other| another_work(other, &work)).map(title),
                });
            }
            settled.insert(key, (now, work));
        }
        list = text;
    }
    result.unknown = unsettled.into_iter().map(str::to_owned).collect();

    let mut changes = Vec::new();
    let mut after = String::with_capacity(before.len());
    let mut done = 0;
    for &line in &copied {
        let change = |key: &str| Some(settled.get(key)?.0.as_str()).filter(|now| *now != key);
        if !cited[&line].iter().any(|key| change(key).is_some()) {
            continue;
        }
        let edit = manuscript::renamed(&before, &keys, line, change).ok_or(WriteProblem::Invalid)?;
        for (index, key) in keys.replaced(&edit) {
            changes.push((index, settled[key].0.clone()));
        }
        after.push_str(&before[done..edit.line.start]);
        after.push_str(&edit.after);
        done = edit.line.end;
        result.lines.push(CarriedLine {
            line,
            before: before[edit.line].to_owned(),
            after: edit.after,
        });
    }
    after.push_str(&before[done..]);

    // Read both files again as they will be: each copied citation has to name
    // the paper it named, and every other citation stays as it is.
    let read = manuscript::keys(document, &after, cancel).ok_or(WriteProblem::Invalid)?;
    let expected = cited.iter().map(|(line, keys)| {
        let now = |key| {
            (settled.get(key))
                .filter(|_| copied.contains(line))
                .map_or(key, |(now, _)| now.as_str())
        };
        (*line, keys.iter().map(|key| now(*key)).collect::<Vec<_>>())
    });
    if !read.cited().into_iter().eq(expected) {
        return Err(WriteProblem::Invalid.into());
    }
    let there = ours.works(&list)?;
    for (now, work) in settled.values() {
        if there.work(now).is_none_or(|found| another_work(found, work)) {
            return Err(WriteProblem::KeyTaken.into());
        }
        // A new entry must not answer another line's citation that had no paper.
        let elsewhere = |(line, keys): (&usize, &Vec<&str>)| !copied.contains(line) && keys.contains(&now.as_str());
        if here.work(now).is_none() && cited.iter().any(elsewhere) {
            return Err(WriteError::naming(
                WriteProblem::KeyTaken,
                std::iter::once(now.as_str()),
            ));
        }
    }

    inputs.push((from.to_owned(), Fingerprint::of_bytes(source.as_bytes())));
    if list != ours.text || after != before {
        let mut all = String::new();
        for (path, before, after) in [(&*ours.path, &ours.text, &list), (document, &before, &after)] {
            for part in [&*path.to_string_lossy(), before, after] {
                all.push_str(Fingerprint::of_bytes(part.as_bytes()).as_str());
            }
        }
        result.confirm = Some(Fingerprint::of_bytes(all.as_bytes()));
    }
    inputs.insert(0, (document.to_owned(), Fingerprint::of_bytes(before.as_bytes())));
    let text = (after != before).then(|| Text {
        changes,
        path: document.to_owned(),
        before,
        after,
    });
    Ok(Plan {
        result,
        list: ours,
        merged: Merged {
            after: list,
            texts: text.into_iter().collect(),
            inputs,
        },
    })
}

/// Where a key of the other list points once the lists are one.
fn destination<'a>(merged: &'a tools::Merged, key: &'a str) -> &'a str {
    let shared = || (merged.duplicates.iter()).find(|(from, _)| from == key && !merged.retained_aliases.contains(key));
    (merged.renamed.iter())
        .find(|renamed| renamed.key == key)
        .map(|renamed| &renamed.new_key)
        .or_else(|| shared().map(|(_, to)| to))
        .map_or(key, String::as_str)
}

/// The entries `cited` stands for, with the books and shared fields they need.
fn needed<'a>(merged: &tools::Merged, cited: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let mut keep = BTreeSet::new();
    let mut next: Vec<&str> = cited.map(|key| destination(merged, key)).collect();
    while let Some(key) = next.pop() {
        let owner =
            (merged.added.iter()).find(|added| added.key == key || added.aliases.iter().any(|name| name == key));
        let key = owner.map_or(key, |added| &added.key);
        if keep.insert(key.to_owned()) {
            next.extend(merged.needs.get(key).into_iter().flatten().map(String::as_str));
        }
    }
    keep
}

fn same_file(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    one == other || real(one).is_some_and(|one| Some(one) == real(other))
}

fn title(work: &Record) -> String {
    let title = work.csl.get("title").and_then(|title| title.as_str());
    title.unwrap_or_default().to_owned()
}

/// Show what the copied lines need, or do exactly what was shown.
pub(crate) fn carry(
    engine: &Engine,
    CarryRequest {
        document,
        from,
        confirm,
    }: CarryRequest,
    cancel: &Cancellation,
) -> Result<CarryResult, EngineError> {
    if document == from {
        return Err(EngineError::new(ErrorCode::BadInput));
    }
    let plan = plan(&document, &from, cancel)?;
    let mut result = plan.result;
    let Some(confirm) = confirm else { return Ok(result) };
    if result.confirm.as_ref() != Some(&confirm) {
        return Err(WriteError::from(WriteProblem::Changed).into());
    }
    let store = engine.project_store()?;
    let files = store.lock()?;
    let paper = manuscript::target(&document)?;
    let list = bib::target(Chosen::saved(&plan.list.path))?;
    let merged = plan.merged;
    let mut steps = Vec::new();
    let mut inputs = vec![Relied {
        document: Document::Bib {
            path: list.resolved.clone(),
        },
        spot: String::new(),
        print: Some(Fingerprint::of_bytes(plan.list.text.as_bytes())),
    }];
    for (path, print) in &merged.inputs {
        let source = if path == &document {
            Document::Text {
                path: paper.resolved.clone(),
            }
        } else if TextKind::of(path).is_some() {
            Document::Text { path: path.clone() }
        } else {
            Document::Bib { path: path.clone() }
        };
        inputs.push(Relied {
            document: source,
            spot: String::new(),
            print: Some(print.clone()),
        });
    }
    // Put the papers in first so a stop never leaves a new key without
    // its paper. Undo visits the text first for the same reason.
    if merged.after != plan.list.text {
        steps.push(logbook::bib::step(&list.resolved, &plan.list.text, &merged.after)?);
    }
    for text in &merged.texts {
        steps.push(text.step(steps.first())?);
    }
    for step in &mut steps {
        change::may_write(
            &files,
            step.document
                .file()
                .ok_or_else(|| WriteError::from(WriteProblem::Invalid))?,
        )?;
        step.document.carrier().settle(&files)?;
        step.relies.clone_from(&inputs);
    }
    let name = document.file_name().unwrap_or_default().to_string_lossy();
    let title = catalogue::say(catalogue::language(), "home-carry-done", &[("document", &name)]);
    let change = logbook::Change::by_person("carry", title, steps)?;
    let check = || {
        super::cancelled(cancel)?;
        for target in [&paper, &list] {
            if target.path.canonicalize().ok().as_ref() != Some(&target.resolved) {
                return Err(WriteProblem::LinkMoved.into());
            }
        }
        bib::ours(&list.resolved)?;
        Ok(())
    };
    let receipt = files.logbook().make(&files, change, &check)?;
    if !ibis_core::contract::write::Claim::all_done(&receipt.claims) {
        return Err(WriteError::naming(
            WriteProblem::MergeHalfway,
            receipt
                .claims
                .iter()
                .filter(|claim| claim.is != ibis_core::contract::write::Became::Done)
                .map(|claim| claim.spot.as_str()),
        )
        .into());
    }
    result.undo = Some(receipt.change);
    result.confirm = None;
    Ok(result)
}

pub(crate) fn answer(
    engine: &Engine,
    request: CarryRequest,
    cancel: &Cancellation,
) -> Result<DispatchResult<CarryResult>, EngineError> {
    let result = carry(engine, request, cancel)?;
    let text = result.print();
    DispatchResult {
        exit_code: ExitCode::from_check(result.unknown.is_empty()),
        data: result,
        text: Some(text),
        source_findings: false,
    }
    .bounded()
}
