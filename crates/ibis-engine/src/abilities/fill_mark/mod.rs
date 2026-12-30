use super::{
    Ability, Online, Reads, Run, Takes,
    window::{Checked, Prepared},
};
use crate::home::{Target, Work};
use std::sync::Arc;

pub(super) static ABILITY: Ability = Ability {
    id: "fill-mark",
    mode: Some("check"),
    docs: "Choose references for a citation mark and review the line that will replace it.",
    help: include_str!("help.md"),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[],
    after_help: None,
    offer_if: None,
    lookup: None,
    online: Online::Never,
    for_apps: None,
    run: Run::Document(offer),
};

use crate::home::document::{excerpt, report};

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
    fn choose_button(&self, mark: Mark) -> Target {
        Target::Prepared(Prepared {
            label_id: "fill-mark-mark-choose",
            label: self.words.get("fill-mark-mark-choose"),
            help: self.words.get("fill-mark-mark-choose-help"),
            line: None,
            optional: Some(mark.path.clone()),
            form: true,
            writes: false,
            cancellable: true,
            run: Arc::new(move |work, values| match values {
                None => work.choose_mark(mark.clone()),
                Some(values) => work.search_mark(mark.clone(), values),
            }),
        })
    }
    fn settled(&self, open: &OpenMark, mark: &Mark, text: &str) -> Option<Target> {
        let (now, line) = self.resolve_mark(open, mark, text)?;
        Some(Target::Prepared(Prepared {
            label_id: "fill-mark-mark-fill",
            label: self.words.get("fill-mark-mark-fill"),
            help: self.words.get("fill-mark-mark-fill-help"),
            line: Some(line.clone()),
            optional: Some(now.path.clone()),
            form: false,
            writes: true,
            cancellable: true,
            run: Arc::new(move |work, _| work.fill_mark(&now, &line)),
        }))
    }
    fn text(&self, path: &str) -> Result<(String, Fingerprint), String> {
        let changed = || self.words.get("home-report-changed");
        let text = std::fs::read_to_string(path).map_err(|_| changed())?;
        let original = Fingerprint::of_bytes(text.as_bytes());
        Ok((text, original))
    }

    /// What each mark offers, by where it is: the citation its words clearly
    /// name, or else the choice.
    fn mark_fixes(&self, document: &HomeDocument, marks: &[OpenMark]) -> BTreeMap<Place, Target> {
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
                let target = self.settled(open, &mark, &text).unwrap_or(self.choose_button(mark));
                (open.place, target)
            })
            .collect()
    }

    /// The write that ends `mark`, when nothing is left to choose.
    fn resolve_mark(&self, open: &OpenMark, mark: &Mark, text: &str) -> Option<(Mark, HomeLineChange)> {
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
        Some((Mark { picks, ..mark.clone() }, shown))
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
    fn choose_mark(&self, mark: Mark) -> Result<HomeResult, String> {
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
            let target = (self.settled(&open, &chosen, &text)).or_else(|| more.then_some(self.choose_button(chosen)));
            findings.push(HomeFinding {
                kind: HomeFindingKind::Citation,
                text: crate::missing_work(candidate),
                place: None,
                location: None,
                action: target.map(|target| {
                    let mut action = self.action(target);
                    action.label = self.words.get("fill-mark-mark-use");
                    action
                }),
            });
        }
        let query = asked.map_or(mark.search.as_str(), |asked| asked.query.as_str());
        let id = match (query.is_empty(), findings.is_empty()) {
            (true, _) => "fill-mark-mark-ask-empty",
            (_, true) => "fill-mark-mark-nothing",
            _ => "fill-mark-mark-ask",
        };
        let HomeResult::Report { mut report } = report(self.words.with(id, &[("words", query)]), findings, None) else {
            unreachable!()
        };
        report.form = Some(Box::new(HomeForm {
            fields: vec![RecordField {
                id: WORDS.to_owned(),
                label: self.words.get("fill-mark-mark-words"),
                value: mark.search.clone(),
                control: RecordControl::Line,
                visible: true,
                problem: None,
            }],
            submit: self.words.get("fill-mark-mark-search"),
            help: self.words.get("fill-mark-mark-search-help"),
            offer: self.offer(self.choose_button(mark.clone())),
        }));
        report
            .actions
            .push(self.action(Target::BackToCheck { path: mark.path }));
        Ok(HomeResult::Report { report })
    }

    /// The same choice for the words typed in the form.
    fn search_mark(&self, mark: Mark, values: &[RecordValue]) -> Result<HomeResult, String> {
        let typed = values.iter().find(|value| value.id == WORDS);
        self.choose_mark(Mark {
            search: typed.map_or("", |value| value.value.trim()).to_owned(),
            picks: Vec::new(),
            ..mark
        })
    }

    /// Write exactly the line that was shown, then check the document again.
    fn fill_mark(&self, mark: &Mark, shown: &HomeLineChange) -> Result<HomeResult, String> {
        let changed = || self.words.get("home-report-changed");
        let document = self.standing(&mark.path)?;
        let (open, text) = self.opened_mark(mark)?;
        let same = matches!(self.resolve_mark(&open, mark, &text), Some((now, line)) if now == *mark && line == *shown);
        let kind = TextKind::of(Path::new(&mark.path)).ok_or_else(changed)?;
        let (citation, keys) = (open.citation(kind, &text, &mark.picks))
            .filter(|_| same)
            .ok_or_else(changed)?;
        let path = Path::new(&document.path);
        self.engine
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
        self.written(document)
    }
}
/// A `[cite: …]` mark in a text file, and the references chosen for it.
#[derive(Clone, Debug, PartialEq)]
struct Mark {
    pub path: String,
    pub place: ibis_core::contract::Place,
    /// As the document has them.
    pub words: String,
    /// The words looked up: the mark's own, or others typed for it.
    pub search: String,
    /// One for each reference settled so far.
    pub picks: Vec<ItemRef>,
    pub original: Fingerprint,
}

fn offer(checked: &mut Checked) -> Result<(), String> {
    let fixes = checked.work.mark_fixes(checked.document, checked.marks);
    for (index, finding) in checked.read.findings.iter().enumerate() {
        if finding.problem == crate::DocumentProblem::LeftMark
            && let Some(target) = finding.place.as_ref().and_then(|p| fixes.get(p))
        {
            checked.fixes.insert(index, target.clone());
        }
    }
    Ok(())
}
