//! Filling the `[cite: …]` marks a person left in a text file.
use super::document::{excerpt, report};
use super::{Mark, Target, Work};
use crate::service::OpenMark;
use ibis_core::contract::home::*;
use ibis_core::contract::{Fingerprint, ItemRef, Place, TextKind};
use std::collections::BTreeMap;
use std::path::Path;

const WORDS: &str = "words";

/// What a mark needs next.
enum Next {
    /// Every reference is settled.
    Fill(Vec<ItemRef>),
    /// The person chooses the reference after the ones settled.
    Choose(Vec<ItemRef>),
}

fn next(open: &OpenMark, mut picks: Vec<ItemRef>) -> Next {
    while let Some(asked) = open.references.get(picks.len()) {
        match asked.candidates.first().filter(|_| asked.decided) {
            Some(clear) => picks.push(clear.item.clone()),
            None => return Next::Choose(picks),
        }
    }
    if picks.is_empty() {
        Next::Choose(picks)
    } else {
        Next::Fill(picks)
    }
}

impl Work {
    fn text(&self, path: &str) -> Result<(String, Fingerprint), String> {
        let changed = || self.words.get("home-report-changed");
        let text = std::fs::read_to_string(path).map_err(|_| changed())?;
        let original = Fingerprint::of_bytes(text.as_bytes());
        Ok((text, original))
    }

    /// What each mark offers, by where it is: the citation its words clearly
    /// name, or else the choice.
    pub(super) fn mark_fixes(&self, document: &HomeDocument, marks: &[OpenMark]) -> BTreeMap<Place, Target> {
        let path = Path::new(&document.path);
        if marks.is_empty() || crate::write::manuscript::target(path).is_err() {
            return BTreeMap::new();
        }
        let Ok((text, original)) = self.text(&document.path) else {
            return BTreeMap::new();
        };
        (marks.iter())
            .map(|open| {
                let mark = Mark {
                    path: document.path.clone(),
                    place: open.place,
                    words: open.words.clone(),
                    search: open.words.clone(),
                    picks: Vec::new(),
                    original: original.clone(),
                };
                let target = self.settled(open, &mark, &text).unwrap_or(Target::ChooseMark(mark));
                (open.place, target)
            })
            .collect()
    }

    /// The write that ends `mark`, when nothing is left to choose.
    fn settled(&self, open: &OpenMark, mark: &Mark, text: &str) -> Option<Target> {
        let Next::Fill(picks) = next(open, mark.picks.clone()) else {
            return None;
        };
        let (citation, _) = open.citation(TextKind::of(Path::new(&mark.path))?, text, &picks)?;
        let change = crate::write::manuscript::filled(text, mark.place, &mark.words, &citation)?;
        let line = &text[change.line];
        let mark_length = line.len() + citation.len() - change.after.len();
        let shown = HomeLineChange {
            before: excerpt(line, change.at, mark_length),
            after: excerpt(&change.after, change.at, citation.len()),
        };
        Some(Target::FillMark(Mark { picks, ..mark.clone() }, shown))
    }

    fn opened_mark(&self, mark: &Mark) -> Result<(OpenMark, String), String> {
        let (text, original) = self.text(&mark.path)?;
        if original != mark.original {
            return Err(self.words.get("home-report-changed"));
        }
        let open = self
            .engine
            .open_mark(Path::new(&mark.path), mark.place, &mark.search, &self.cancel)
            .map_err(|error| self.words.error(error))?;
        Ok((open, text))
    }

    /// The references a mark may stand for, each with the line it would give,
    /// and a field to look for others.
    pub(super) fn choose_mark(&self, mark: Mark) -> Result<HomeResult, String> {
        let (open, text) = self.opened_mark(&mark)?;
        let picks = match next(&open, mark.picks.clone()) {
            Next::Fill(mut picks) => {
                // Everything is clear, yet it was not written: let the person choose the last one.
                picks.pop();
                picks
            }
            Next::Choose(picks) => picks,
        };
        let asked = open.references.get(picks.len());
        let mut findings = Vec::new();
        for candidate in asked.iter().flat_map(|asked| &asked.candidates) {
            let mut picks = picks.clone();
            picks.push(candidate.item.clone());
            let chosen = Mark { picks, ..mark.clone() };
            let more = chosen.picks.len() < open.references.len();
            let target = (self.settled(&open, &chosen, &text)).or_else(|| more.then_some(Target::ChooseMark(chosen)));
            findings.push(HomeFinding {
                kind: HomeFindingKind::Citation,
                text: crate::missing_work(candidate),
                place: None,
                location: None,
                action: target.map(|target| {
                    let mut action = self.action(target);
                    action.label = self.words.get("home-mark-use");
                    action
                }),
            });
        }
        let query = asked.map_or(mark.search.as_str(), |asked| asked.query.as_str());
        let id = match (query.is_empty(), findings.is_empty()) {
            (true, _) => "home-mark-ask-empty",
            (_, true) => "home-mark-nothing",
            _ => "home-mark-ask",
        };
        let HomeResult::Report { mut report } = report(self.words.with(id, &[("words", query)]), findings, None) else {
            unreachable!()
        };
        report.form = Some(Box::new(HomeForm {
            fields: vec![RecordField {
                id: WORDS.to_owned(),
                label: self.words.get("home-mark-words"),
                value: mark.search.clone(),
                control: RecordControl::Line,
                visible: true,
                problem: None,
            }],
            submit: self.words.get("home-mark-search"),
            help: self.words.get("home-mark-search-help"),
            offer: self.offer(Target::ChooseMark(mark.clone())),
        }));
        report
            .actions
            .push(self.action(Target::BackToCheck { path: mark.path }));
        Ok(HomeResult::Report { report })
    }

    /// The same choice for the words typed in the form.
    pub(super) fn search_mark(&self, mark: Mark, values: &[RecordValue]) -> Result<HomeResult, String> {
        let typed = values.iter().find(|value| value.id == WORDS);
        self.choose_mark(Mark {
            search: typed.map_or("", |value| value.value.trim()).to_owned(),
            picks: Vec::new(),
            ..mark
        })
    }

    /// Write exactly the line that was shown, then check the document again.
    pub(super) fn fill_mark(&self, mark: &Mark, shown: &HomeLineChange) -> Result<HomeResult, String> {
        let changed = || self.words.get("home-report-changed");
        let document = self.standing(&mark.path)?;
        let (open, text) = self.opened_mark(mark)?;
        let same = matches!(self.settled(&open, mark, &text), Some(Target::FillMark(now, line)) if now == *mark && line == *shown);
        let kind = TextKind::of(Path::new(&mark.path)).ok_or_else(changed)?;
        let (citation, keys) = (open.citation(kind, &text, &mark.picks))
            .filter(|_| same)
            .ok_or_else(changed)?;
        let path = Path::new(&document.path);
        let token = self
            .engine
            .project_store()
            .and_then(|store| {
                let fill = crate::write::manuscript::Fill {
                    place: mark.place,
                    words: &mark.words,
                    citation: &citation,
                    keys: &keys,
                };
                crate::write::manuscript::fill(&store, path, &fill, &mark.original, &self.cancel)
            })
            .map_err(|error| self.words.error(error.into()))?;
        let key = keys.join(", ");
        self.written(document, token, |name| {
            self.words
                .with("home-fix-renamed", &[("document", name), ("key", &key)])
        })
    }
}
