//! Merging another list. The card is a projection of the command's review:
//! paths, choices and the confirmation stay here.
use super::*;
use crate::home::card::{self, Held};
use crate::request::{BibRequest, MergeChoice};
use crate::write::{
    Destination,
    bibtools::{BibChange, BibResult, ReviewNote},
};
use ibis_core::contract::{Fingerprint, TextKind};
use ibis_os::sync::MutexExt;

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
    /// The row that was ticked last, which keeps the keyboard.
    ticked: Option<usize>,
    card: Option<HomeCard>,
}

impl Selection {
    pub(in crate::home) fn revision(&self) -> u64 {
        self.revision
    }

    pub(in crate::home) fn base(&self) -> u64 {
        self.card.as_ref().map_or(self.revision, |card| card.base)
    }

    /// Tick a row without planning again. None when the tick changes others too
    /// or a file is no longer as it was shown.
    pub(in crate::home) fn tick(&mut self, words: Words, path: &Path, id: usize, on: bool) -> Option<HomeCard> {
        if self.path != path
            || self.document.is_some()
            || self.linked.contains(&id)
            || self.needs.contains_key(&id)
            || self.dependants.contains_key(&id)
            || !writable(path)
            || !crate::Engine::merge_unchanged(path, &self.other, self.inputs.as_ref()?)
        {
            return None;
        }
        let default = *self.defaults.get(&id)?;
        let next = crate::home::offers::revision().ok()?;
        let card = self.card.as_mut()?;
        let row = id.to_string();
        let tick = card.rows.iter_mut().find(|line| line.id == row)?.tick.as_mut()?;
        tick.on = on;
        if tick.on == default {
            self.choices.remove(&id);
        } else {
            self.choices.insert(id, tick.on);
        }
        let ticks = card.rows.iter().filter(|row| row.tick.is_some_and(|tick| tick.on));
        let count = ticks.count();
        let main = card.buttons.iter_mut().find(|button| button.role == CardRole::Main)?;
        main.enabled = count > 0;
        main.label = words.counted("home-merge-apply", &[("count", count)]);
        card.revision = next;
        card.message = None;
        card.focus = Some(row);
        self.revision = next;
        self.confirm = None;
        Some(card.clone())
    }
}

pub(crate) fn bibliography(path: &Path) -> bool {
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
    pub(crate) fn merge_library(&self) -> Result<PathBuf, String> {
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

    pub(crate) fn read_merge(&self, other: PathBuf) -> Result<HomeResult, String> {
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

    pub(in crate::home) fn answer_merge(&self, held: Selection, act: CardAct) -> Result<HomeResult, String> {
        if self.merge_library()? != held.path {
            return Err(self.card_ended());
        }
        let place = |row: String| row.parse().map_err(|_| self.card_ended());
        match act {
            CardAct::Set { row, on } => self.set_merge(held, place(row)?, on),
            CardAct::Choose { .. } | CardAct::Refresh {} => Err(self.card_ended()),
            CardAct::Open { row, open } => self.merge_details(held, place(row)?, open),
            CardAct::Press { button, file } => match (button, file) {
                (CardRole::Main, None) => self.apply_merge(held),
                (CardRole::Back, None) => self.merge_text(held, None),
                (CardRole::More, Some(file)) => self.merge_text(held, Some(file.into())),
                _ => Err(self.card_ended()),
            },
        }
    }

    fn set_merge(&self, mut selection: Selection, id: usize, take: bool) -> Result<HomeResult, String> {
        if selection.document.is_some() || !selection.defaults.contains_key(&id) {
            return Err(self.card_ended());
        }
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
        selection.ticked = Some(id);
        self.run_merge(selection, false, false)
    }

    fn merge_details(&self, mut selection: Selection, id: usize, expand: bool) -> Result<HomeResult, String> {
        let ended = || self.card_ended();
        let (row, card) = (id.to_string(), selection.card.as_mut().ok_or_else(ended)?);
        let shown = |row: &CardRow| row.more.as_ref().map(|more| more.lines.is_some());
        let open = card.rows.iter().find(|line| line.id == row).and_then(shown);
        let _speaking = crate::catalogue::speak(self.words.0);
        open.ok_or_else(ended)?;
        let lines = if !expand {
            None
        } else {
            let lists = selection.lists.as_ref().ok_or_else(ended)?;
            let lines = crate::Engine::addition_details(&selection.path, &selection.other, lists, id);
            if lines.is_none() {
                return self.run_merge(selection, false, true);
            }
            lines
        };
        // One open row at a time keeps the answer small.
        for line in &mut card.rows {
            if let Some(more) = &mut line.more {
                more.lines = lines.clone().filter(|_| line.id == row);
            }
        }
        selection.revision = crate::home::offers::revision().map_err(|error| self.words.error(error))?;
        card.revision = selection.revision;
        card.focus = None;
        let answer = HomeResult::Card {
            card: Box::new(card.clone()),
        };
        // Held only once it can be sent.
        crate::wire::serialized_size(&answer, crate::protocol::MAX_RESULT_BYTES - 8192)
            .map_err(|_| self.words.error(ibis_core::contract::ErrorCode::ResourceLimit.into()))?;
        *self.card.recover_lock() = Some(Held::Merge(Box::new(selection)));
        Ok(answer)
    }

    fn merge_text(&self, mut selection: Selection, document: Option<PathBuf>) -> Result<HomeResult, String> {
        if let Some(path) = &document {
            if !selection.can_choose_text || !path.is_absolute() || TextKind::of(path).is_none() {
                return Err(self.words.get("home-merge-text-file"));
            }
            let lists = selection.lists.clone().ok_or_else(|| self.card_ended())?;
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

    fn apply_merge(&self, selection: Selection) -> Result<HomeResult, String> {
        if !writable(&selection.path) {
            return self.run_merge(selection, false, false);
        }
        let mut buttons = selection.card.iter().flat_map(|card| &card.buttons);
        if !buttons.any(|button| button.role == CardRole::Main && button.enabled) {
            return Err(self.card_ended());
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
            && let (Some(review), Some(card)) = (&change.review, &selection.card)
            && review.can_apply
            && review
                .lines
                .iter()
                .map(|line| (line.id.to_string(), line.taken, &line.window_label))
                .eq(card.rows.iter().filter_map(|row| {
                    let tick = row.tick?;
                    Some((row.id.clone(), tick.on, row.title.as_ref()?))
                }))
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

    fn merge_receipt(&self, selection: Selection, change: BibChange) -> HomeResult {
        *self.card.recover_lock() = None;
        let message = if selection.document.is_some() && !change.changes.diff.is_empty() {
            self.words
                .with("home-merge-done-text", &[("summary", &change.changes.summary)])
        } else {
            change.changes.summary
        };
        HomeResult::LibraryChanged {
            message,
            items: vec![],
            problem: false,
            undo: change.undo.and_then(|undo| self.undoable(&undo)),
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
        // What needs reading comes first, then the choices, then what stays.
        let mut rows = Vec::new();
        let mut notes = Vec::new();
        for (index, note) in review.notes.into_iter().enumerate() {
            match review.separate_notes.get(&index) {
                Some(ReviewNote::Clash(i)) => {
                    let rename = &change.renamed[*i];
                    if let Some(pair) = &rename.clash {
                        let side = |id, key: &str, paper: &str, place: &str| {
                            words.with(id, &[("key", key), ("paper", paper), ("where", place)])
                        };
                        rows.push(CardRow {
                            id: format!("clash-{i}"),
                            heading: Some(words.with("home-merge-clash", &[("key", &rename.key)])),
                            details: vec![
                                side("home-merge-ours", &rename.key, &pair.ours, &pair.ours_at),
                                side("home-merge-theirs", &rename.new_key, &pair.theirs, &pair.theirs_at),
                            ],
                            ..Default::default()
                        });
                    }
                }
                // One Library Undo restores both files in the right order.
                Some(ReviewNote::SeparateUndos) => (),
                None => notes.push(note),
            }
        }
        notes.extend(change.skipped.into_iter().map(|skipped| {
            words.with(
                "cli-bib-skipped",
                &[("name", &skipped.file), ("line", &skipped.line.to_string())],
            )
        }));
        let numbered = |kind: &'static str, lines: Vec<String>| {
            let lines = lines.into_iter().enumerate();
            lines.map(move |(index, text)| card::note(format!("{kind}-{index}"), text))
        };
        rows.extend(numbered("note", notes));
        let places = review.text.into_iter().flat_map(|text| text.lines);
        rows.extend(places.enumerate().map(|(index, line)| CardRow {
            id: format!("place-{index}"),
            heading: Some(words.with(
                "home-merge-line",
                &[("file", &line.file), ("line", &line.line.to_string())],
            )),
            details: vec![
                words.with("home-merge-before", &[("text", &line.before)]),
                words.with("home-merge-after", &[("text", &line.after)]),
            ],
            ..Default::default()
        }));
        rows.extend(review.lines.into_iter().map(|line| CardRow {
            id: line.id.to_string(),
            title: Some(line.window_label),
            tick: Some(CardTick {
                on: line.taken,
                enabled: writable && !preview && line.available,
            }),
            more: line.field.is_none().then(|| CardMore {
                label: words.get("home-merge-details"),
                lines: None,
            }),
            ..Default::default()
        }));
        let yours = review.only_yours.into_iter().map(|entry| entry.label).collect();
        rows.extend(numbered("yours", yours));
        if review.formatting_only > 0 {
            rows.push(card::note("formatting".into(), review.formatting_label));
        }
        let mut buttons = Vec::new();
        if selection.can_choose_text {
            buttons.push(CardButton {
                ask: Some(CardAsk::Open {
                    extensions: ["md", "markdown", "rmd", "qmd", "tex", "ltx", "typ"]
                        .map(String::from)
                        .into(),
                }),
                ..card::button(CardRole::More, words.get("bib-merge-change-text"), true)
            });
        }
        if preview {
            buttons.push(card::button(CardRole::Back, words.get("home-merge-back"), true));
        }
        buttons.push(card::button(CardRole::Cancel, words.get("home-cancel"), true));
        let apply = if preview && count == 0 {
            words.counted("home-merge-text-only", &[("citations", citations)])
        } else if preview {
            words.counted("home-merge-apply-text", &[("count", count), ("citations", citations)])
        } else {
            words.counted("home-merge-apply", &[("count", count)])
        };
        let unknown = ibis_core::contract::write::Claim {
            spot: change.changes.file.clone(),
            is: ibis_core::contract::write::Became::Unknown,
            by: None,
            folder_asked: false,
        };
        buttons.push(CardButton {
            lost: crate::catalogue::left(Some(words.0), &[], &[unknown]),
            ..card::button(CardRole::Main, apply, can_apply)
        });
        let ticked = selection.ticked.take().filter(|_| message.is_none());
        let card = HomeCard {
            base: if changed { selection.revision } else { selection.base() },
            revision: selection.revision,
            heading: words.with(
                "home-merge-heading",
                &[
                    ("other", &crate::write::place(&selection.other)),
                    ("ours", &change.changes.file),
                ],
            ),
            focus: ticked.map(|id| id.to_string()).or_else(|| card::first_tick(&rows)),
            message,
            rows,
            buttons,
        };
        selection.card = Some(card.clone());
        *self.card.recover_lock() = Some(Held::Merge(Box::new(selection)));
        Ok(HomeResult::Card { card: Box::new(card) })
    }
}
