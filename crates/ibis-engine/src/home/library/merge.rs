//! The Library's sheet is a projection of the command's review. Keep paths,
//! choices and the confirmation here. A window can only answer the last view.
use super::*;
use crate::request::{BibRequest, MergeChoice};
use crate::write::{
    Destination,
    bibtools::{BibChange, BibResult, FileUndo, ReviewNote},
};
use ibis_core::contract::{Fingerprint, TextKind};
use ibis_os::sync::MutexExt;
use std::sync::Mutex;

pub(in crate::home) type Pending = Arc<Mutex<Option<Selection>>>;

#[derive(Clone, Default)]
pub(in crate::home) struct Selection {
    revision: u64,
    path: PathBuf,
    other: PathBuf,
    document: Option<PathBuf>,
    // The revision before choosing their text, for Back.
    lists: Option<Fingerprint>,
    inputs: Option<Fingerprint>,
    confirm: Option<Fingerprint>,
    // Defaults by enabled id, and only the departures from those defaults.
    defaults: BTreeMap<usize, bool>,
    choices: BTreeMap<usize, bool>,
    can_choose_text: bool,
    linked: BTreeSet<usize>,
    needs: BTreeMap<usize, Vec<usize>>,
    dependants: BTreeMap<usize, Vec<usize>>,
    joint: Option<bool>,
    view: Option<Box<HomeMergeView>>,
}

pub(super) fn bibliography(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib"))
}

fn writable(path: &Path) -> bool {
    // Replacing the list needs permission to create a sibling. A Windows
    // folder’s read-only attribute says nothing about that permission.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        use rustix::fs::{Access, access};
        if !path
            .parent()
            .is_some_and(|dir| access(dir, Access::WRITE_OK | Access::EXEC_OK).is_ok())
        {
            return false;
        }
    }
    std::fs::metadata(path).is_ok_and(|file| file.is_file() && !file.permissions().readonly())
        && std::fs::OpenOptions::new().write(true).open(path).is_ok()
}

impl Work {
    pub(super) fn merge_library(&self) -> Result<PathBuf, String> {
        let library = self
            .engine
            .add_library()
            .ok_or_else(|| self.words.get("home-merge-bib"))?;
        match self
            .engine
            .add_destination(&self.settings, Some(&library))
            .map_err(|error| self.words.problem(error.into()))?
        {
            Destination::Bibtex { file, .. } if bibliography(&file.path) => Ok(file.path),
            _ => Err(self.words.get("home-merge-bib")),
        }
    }

    pub(super) fn read_merge(&self, other: PathBuf) -> Result<HomeResult, String> {
        if !other.is_absolute() || !bibliography(&other) {
            return Err(self.words.get("home-merge-bib"));
        }
        let path = self.merge_library()?;
        let other = PathBuf::from(crate::chosen::file(&other).map_err(|error| self.words.error(error))?);
        let stop = self.cancel.clone();
        if other == path
            || matches!(
                ibis_sources::zotero_local::closed::same_local_file(
                    &path,
                    &other,
                    Arc::new(move || stop.is_cancelled()),
                    ibis_sources::document::READ_BUDGET,
                ),
                Ok(Some(true))
            )
        {
            return Err(self.words.get("home-merge-same"));
        }
        self.run_merge(
            Selection {
                path,
                other,
                ..Default::default()
            },
            false,
            false,
        )
    }

    fn selection(&self, revision: u64) -> Result<Selection, String> {
        let path = self.merge_library()?;
        self.merge
            .recover_lock()
            .as_ref()
            .filter(|s| s.revision == revision && s.path == path)
            .cloned()
            .ok_or_else(|| self.words.get("home-merge-ended"))
    }

    /// Before opening the library for a job, try the held review. A linked
    /// choice or changed input falls through to the normal command planner.
    pub(in crate::home) fn tick_held(&self, path: &Path, revision: u64, id: usize) -> Option<HomeResult> {
        let mut pending = self.merge.recover_lock();
        let selection = pending.as_mut()?;
        if selection.revision != revision
            || selection.path != path
            || selection.document.is_some()
            || selection.linked.contains(&id)
            || selection.needs.contains_key(&id)
            || selection.dependants.contains_key(&id)
            || !writable(path)
            || !selection.defaults.contains_key(&id)
            || !crate::Engine::merge_unchanged(path, &selection.other, selection.inputs.as_ref()?)
        {
            return None;
        }
        let next = crate::home::offers::revision().ok()?;
        let view = selection.view.as_mut()?;
        let line = view.lines.iter_mut().find(|line| line.id == id && line.enabled)?;
        line.taken = !line.taken;
        if line.taken == selection.defaults[&id] {
            selection.choices.remove(&id);
        } else {
            selection.choices.insert(id, line.taken);
        }
        let count = view.lines.iter().filter(|line| line.taken).count();
        view.can_apply = count > 0;
        view.apply = self.words.counted("home-merge-apply", &[("count", count)]);
        view.revision = next;
        view.message = None;
        selection.revision = next;
        selection.confirm = None;
        Some(HomeResult::Merge { review: view.clone() })
    }

    pub(super) fn toggle_merge(&self, revision: u64, id: usize) -> Result<HomeResult, String> {
        let mut selection = self.selection(revision)?;
        if selection.document.is_some() || !selection.defaults.contains_key(&id) {
            return Err(self.words.get("home-merge-ended"));
        }
        let take = !selection.choices.get(&id).copied().unwrap_or(selection.defaults[&id]);
        let linked = if take { &selection.needs } else { &selection.dependants };
        let mut pending = vec![id];
        let mut seen = BTreeSet::new();
        let mut changed = 0;
        while let Some(next) = pending.pop() {
            if !seen.insert(next) {
                continue;
            }
            let default = selection.defaults[&next];
            if selection.choices.get(&next).copied().unwrap_or(default) != take {
                changed += 1;
                if take == default {
                    selection.choices.remove(&next);
                } else {
                    selection.choices.insert(next, take);
                }
            }
            if let Some(links) = linked.get(&next) {
                pending.extend_from_slice(links)
            }
        }
        selection.joint = (changed > 1).then_some(take);
        self.run_merge(selection, false, false)
    }

    pub(super) fn merge_details(&self, revision: u64, id: usize) -> Result<HomeResult, String> {
        let mut selection = self.selection(revision)?;
        let ended = || self.words.get("home-merge-ended");
        let view = selection.view.as_mut().ok_or_else(ended)?;
        let opening = view
            .lines
            .iter()
            .find(|l| l.id == id)
            .and_then(|l| l.details.as_ref())
            .ok_or_else(ended)?
            .is_empty();
        let _speaking = crate::catalogue::speak(self.words.0);
        let details = if opening {
            let Some(lines) = crate::Engine::addition_details(
                &selection.path,
                &selection.other,
                selection.lists.as_ref().ok_or_else(ended)?,
                id,
            ) else {
                return self.run_merge(selection, false, true);
            };
            lines
        } else {
            Vec::new()
        };
        for line in &mut view.lines {
            if let Some(old) = &mut line.details {
                old.clear();
            }
        }
        view.lines.iter_mut().find(|l| l.id == id).ok_or_else(ended)?.details = Some(details);
        selection.revision = crate::home::offers::revision().map_err(|error| self.words.error(error))?;
        view.revision = selection.revision;
        let answer = HomeResult::Merge { review: view.clone() };
        crate::wire::serialized_size(&answer, crate::protocol::MAX_RESULT_BYTES - 8192)
            .map_err(|_| self.words.error(ibis_core::contract::ErrorCode::ResourceLimit.into()))?;
        *self.merge.recover_lock() = Some(selection);
        Ok(answer)
    }

    pub(super) fn merge_text(&self, revision: u64, document: Option<PathBuf>) -> Result<HomeResult, String> {
        let mut selection = self.selection(revision)?;
        if let Some(path) = &document {
            if !selection.can_choose_text || !path.is_absolute() || TextKind::of(path).is_none() {
                return Err(self.words.get("home-merge-text-file"));
            }
            let lists = selection
                .lists
                .clone()
                .ok_or_else(|| self.words.get("home-merge-ended"))?;
            selection.inputs = Some(
                self.engine
                    .with_merge_document(lists, path, &self.cancel)
                    .map_err(|error| self.words.error(error))?,
            );
        } else {
            selection.inputs = selection.lists.clone();
        }
        selection.document = document;
        self.run_merge(selection, false, false)
    }

    pub(super) fn apply_merge(&self, revision: u64) -> Result<HomeResult, String> {
        let selection = self.selection(revision)?;
        if !writable(&selection.path) {
            return self.run_merge(selection, false, false);
        }
        if !selection.view.as_ref().is_some_and(|view| view.can_apply) {
            return Err(self.words.get("home-merge-ended"));
        }
        self.run_merge(selection, true, false)
    }

    fn run_merge(&self, selection: Selection, apply: bool, changed: bool) -> Result<HomeResult, String> {
        let _speaking = crate::catalogue::speak(self.words.0);
        let ids = |take| {
            selection
                .choices
                .iter()
                .filter_map(|(&id, &chosen)| (chosen == take).then_some(MergeChoice::Id(id)))
                .collect()
        };
        let mut request = BibRequest::Merge {
            path: selection.path.clone(),
            other: selection.other.clone(),
            documents: selection.document.iter().cloned().collect(),
            change_text: selection.document.is_some(),
            revision: selection.inputs.clone(),
            take: ids(true),
            leave: ids(false),
            apply: if apply { selection.confirm.clone() } else { None },
        };
        let run = |request: &BibRequest| {
            self.engine
                .bib(request, &self.cancel)
                .map_err(|error| self.words.error(error))
        };
        let mut result = run(&request)?;
        // A cheap tick invalidates the old write token. Derive a new one
        // only after checking the original inputs and the exact displayed choices.
        if apply
            && selection.confirm.is_none()
            && let BibResult::Preview(change) = &result
            && let (Some(review), Some(view)) = (&change.review, &selection.view)
            && review.can_apply
            && review
                .lines
                .iter()
                .map(|l| (l.id, l.taken, &l.window_label))
                .eq(view.lines.iter().map(|l| (l.id, l.taken, &l.label)))
            && let BibRequest::Merge { apply, .. } = &mut request
        {
            *apply = Some(change.changes.confirm.clone());
            result = run(&request)?;
        }
        match result {
            BibResult::Preview(change) => self.show_merge(selection, change, changed || apply),
            BibResult::Refused {
                refreshed: Some(fresh), ..
            } => {
                // Even the meaning of a line number may have changed. Start
                // with the defaults and require a fresh choice of text.
                let fresh_selection = Selection {
                    path: selection.path,
                    other: selection.other,
                    ..Default::default()
                };
                if selection.document.is_some() {
                    self.run_merge(fresh_selection, false, true)
                } else {
                    self.show_merge(fresh_selection, *fresh, true)
                }
            }
            BibResult::Refused {
                refusal,
                message,
                line,
                files,
                pdfs,
                ..
            } => Err(message.unwrap_or_else(|| self.words.refused(refusal, line, &files, &pdfs))),
            BibResult::Applied(change) => Ok(self.merge_receipt(selection, change)),
            _ => Err(self.words.get("picker-native-request-failed")),
        }
    }

    fn merge_receipt(&self, selection: Selection, mut change: BibChange) -> HomeResult {
        *self.merge.recover_lock() = None;
        if let Some(token) = change.undo {
            change.undos.push(FileUndo {
                file: selection.path.clone(),
                token,
            });
        }
        let message = if !change.not_written.is_empty() {
            let text = change
                .not_written
                .iter()
                .map(|path| crate::write::place(path))
                .collect::<Vec<_>>()
                .join(", ");
            self.words
                .with("home-merge-partial", &[("list", &change.changes.file), ("text", &text)])
        } else if selection.document.is_some() && !change.changes.diff.is_empty() {
            self.words
                .with("home-merge-done-text", &[("summary", &change.changes.summary)])
        } else {
            change.changes.summary
        };
        HomeResult::LibraryChanged {
            message,
            items: vec![],
            problem: !change.not_written.is_empty(),
            undo: (!change.undos.is_empty()).then(|| self.merged(selection.path, change.undos)),
        }
    }

    fn show_merge(&self, mut selection: Selection, change: BibChange, changed: bool) -> Result<HomeResult, String> {
        let review = change
            .review
            .ok_or_else(|| self.words.get("picker-native-request-failed"))?;
        let words = self.words;
        let preview = selection.document.is_some();
        let citations = review.text.as_ref().map_or(0, |text| text.count);
        let count = review.lines.iter().filter(|line| line.taken).count();
        let writable = writable(&selection.path);
        let can_apply = writable && review.can_apply && if preview { citations > 0 } else { count > 0 };
        selection.revision = crate::home::offers::revision().map_err(|error| words.error(error))?;
        if !preview {
            selection.lists = Some(review.revision.clone());
        }
        selection.linked = review.linked;
        selection.needs = review.needs;
        selection.dependants = review.dependants;
        selection.inputs = Some(review.revision);
        selection.confirm = can_apply.then_some(change.changes.confirm);
        selection.can_choose_text = writable && !preview && review.suggest_documents;
        selection.defaults = review
            .lines
            .iter()
            .filter(|line| writable && line.available)
            .map(|line| (line.id, line.default_taken))
            .collect();
        let joint = selection.joint.take();
        let message = if !writable {
            Some(words.get("home-merge-read-only"))
        } else if changed {
            Some(words.get("home-merge-changed"))
        } else if preview && citations == 0 {
            Some(words.get("home-merge-no-citations"))
        } else if let Some(taken) = joint {
            Some(words.get(if taken {
                "home-merge-together-on"
            } else {
                "home-merge-together-off"
            }))
        } else if review.definitions_only {
            Some(words.get("home-merge-only-definitions"))
        } else if review.lines.is_empty() && !preview && !selection.can_choose_text {
            Some(words.get("home-merge-empty"))
        } else {
            None
        };
        let mut clashes = Vec::new();
        let mut notes = Vec::new();
        for (index, note) in review.notes.into_iter().enumerate() {
            match review.separate_notes.get(&index) {
                Some(ReviewNote::Clash(i)) => {
                    let rename = &change.renamed[*i];
                    if let Some(pair) = &rename.clash {
                        clashes.push(HomeMergeClash {
                            heading: words.with("home-merge-clash", &[("key", &rename.key)]),
                            ours: words.with(
                                "home-merge-ours",
                                &[("key", &rename.key), ("paper", &pair.ours), ("where", &pair.ours_at)],
                            ),
                            theirs: words.with(
                                "home-merge-theirs",
                                &[
                                    ("key", &rename.new_key),
                                    ("paper", &pair.theirs),
                                    ("where", &pair.theirs_at),
                                ],
                            ),
                        });
                    }
                }
                // One Library Undo restores both files in the right order.
                Some(ReviewNote::SeparateUndos) => (),
                None => notes.push(note),
            }
        }
        for skipped in change.skipped {
            notes.push(words.with(
                "cli-bib-skipped",
                &[("name", &skipped.file), ("line", &skipped.line.to_string())],
            ));
        }
        let places = review
            .text
            .into_iter()
            .flat_map(|text| text.lines)
            .map(|line| HomeMergePlace {
                location: words.with(
                    "home-merge-line",
                    &[("file", &line.file), ("line", &line.line.to_string())],
                ),
                before: words.with("home-merge-before", &[("text", &line.before)]),
                after: words.with("home-merge-after", &[("text", &line.after)]),
            })
            .collect();
        let view = HomeMergeView {
            details_label: words.get("home-merge-details"),
            revision: selection.revision,
            heading: words.with(
                "home-merge-heading",
                &[
                    ("other", &crate::write::place(&selection.other)),
                    ("ours", &change.changes.file),
                ],
            ),
            message,
            lines: review
                .lines
                .into_iter()
                .map(|line| HomeMergeLine {
                    id: line.id,
                    kind: line.kind,
                    label: line.window_label,
                    details: line.field.is_none().then(Vec::new),
                    taken: line.taken,
                    enabled: writable && !preview && line.available,
                })
                .collect(),
            clashes,
            only_yours: review.only_yours.into_iter().map(|entry| entry.label).collect(),
            formatting: (review.formatting_only > 0).then_some(review.formatting_label),
            notes,
            choose_text: selection.can_choose_text.then(|| words.get("bib-merge-change-text")),
            text_extensions: ["md", "markdown", "rmd", "qmd", "tex", "ltx", "typ"]
                .map(String::from)
                .into(),
            back: preview.then(|| words.get("home-merge-back")),
            places,
            apply: if preview && count == 0 {
                words.counted("home-merge-text-only", &[("citations", citations)])
            } else if preview {
                words.counted("home-merge-apply-text", &[("count", count), ("citations", citations)])
            } else {
                words.counted("home-merge-apply", &[("count", count)])
            },
            can_apply,
            cancel: words.get("home-cancel"),
        };
        selection.view = Some(Box::new(view.clone()));
        // A newly displayed review replaces the earlier one, including an import.
        self.intake.recover_lock().take();
        *self.merge.recover_lock() = Some(selection);
        Ok(HomeResult::Merge { review: Box::new(view) })
    }
}
