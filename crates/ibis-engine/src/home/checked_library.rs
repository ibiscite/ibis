//! Check Library: the open library's DOIs and ISBNs, fuller names from ORCID
//! and free copies from Unpaywall, as far as each is switched on. What it finds
//! joins what needs attention, and each line goes when its reference changes.

use super::attention::Line;
use super::{Target, Work};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{
    CheckOnlineRequest, CheckScope, IdentifierIssue, IdentifierProblem, OpenAccessStatus, SuggestedChange, still_stands,
};
use ibis_core::contract::home::{HomeFindingKind, HomeResult};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject, Record};
use std::collections::BTreeMap;
use std::path::Path;

/// What the last check of `source` found, in the order to deal with it.
pub(super) struct CheckedLibrary {
    pub source: String,
    issues: Vec<IdentifierIssue>,
    changes: Vec<(HomeFindingKind, SuggestedChange)>,
    free: Vec<FreeCopy>,
}

struct FreeCopy {
    doi: String,
    link: String,
}

fn key(record: &Record) -> &str {
    record.citation_keys.first().map_or(&record.id.key, |key| &key.value)
}

impl Work {
    pub(super) fn check_library(&self, source: String, bib: bool) -> Result<HomeResult, String> {
        let all = || CheckOnlineRequest {
            target: CheckScope::Library { library: None },
        };
        let mut notes = Vec::new();
        self.phase("home-checking-identifiers")?;
        let review = self
            .engine
            .call::<CheckIdentifiers>(all(), &self.cancel)
            .map_err(|error| self.words.error(error))?
            .data;
        let mut checked = CheckedLibrary {
            source,
            issues: review.issues,
            changes: Vec::new(),
            free: Vec::new(),
        };
        let mut suggest = |kind, changes: Vec<SuggestedChange>| {
            checked.changes.extend(changes.into_iter().map(|change| (kind, change)));
        };
        suggest(HomeFindingKind::Identifier, review.changes);
        let offline = !review.online;
        if offline {
            notes.push(self.words.get("review-offline"));
        }

        // The local review already explains the global switch. Keep service-specific failures.
        let mut service_error = |error: EngineError| {
            if offline && error.reason == Some(ErrorReason::OnlineActionsOff) {
                return;
            }
            let note = self.words.error(error);
            if !notes.contains(&note) {
                notes.push(note);
            }
        };
        self.phase("home-checking-names")?;
        match self.engine.call::<SuggestNames>(all(), &self.cancel) {
            Ok(names) => suggest(HomeFindingKind::Name, names.data.changes),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
        }

        self.phase("home-checking-free-copies")?;
        match self.engine.call::<OpenAccess>(all(), &self.cancel) {
            Ok(free) => {
                let found = free.data.checks.into_iter().filter_map(|check| {
                    let copy = check.open_access.filter(|copy| copy.is_oa)?;
                    let link = copy.pdf_url.or(copy.url)?;
                    (check.status == OpenAccessStatus::Found && crate::actions::home::web_link(&link))
                        .then_some(FreeCopy { doi: check.doi, link })
                });
                checked.free.extend(found);
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
        }

        let changes = checked.changes.len();
        let other = checked.issues.len() + checked.free.len();
        let (changes, other) = if bib { (changes, other) } else { (0, changes + other) };
        let counts = [("changes", changes), ("findings", other)];
        notes.insert(0, self.words.counted("home-library-checked", &counts));
        self.checked_library.replace(Some(checked));
        Ok(HomeResult::Attention {
            message: notes.join(" "),
        })
    }

    /// The check's findings that still stand. A `.bib` can be corrected here,
    /// one reference at a time or all at once; any other library shows the
    /// reference.
    pub(super) fn checked_lines(&self, checked: &CheckedLibrary, bib: Option<&Path>) -> Vec<Line> {
        let Ok(snapshot) = self.engine.snapshot() else {
            return Vec::new();
        };
        let records = snapshot.objects().iter().filter_map(|object| match &object.object {
            LibraryObject::Record(record) => Some(record),
            _ => None,
        });
        let (mut by_key, mut by_doi) = (BTreeMap::new(), BTreeMap::new());
        for record in records {
            by_key.insert(key(record), record);
            if let Some(doi) = ibis_core::identifier::record_doi(record) {
                by_doi.insert(doi.to_lowercase(), record);
            }
        }

        let mut lines = Vec::new();
        for issue in &checked.issues {
            let Some(record) = by_key.get(issue.record.as_str()) else {
                continue;
            };
            let value = record.csl.get(&issue.field).and_then(|value| value.as_str());
            let written = issue.value.to_lowercase();
            if !value.is_some_and(|value| value.to_lowercase().contains(&written)) {
                continue;
            }
            let id = match issue.problem {
                IdentifierProblem::InvalidDoi => "review-invalid-doi",
                IdentifierProblem::InvalidIsbn => "review-invalid-isbn",
                IdentifierProblem::DoiNotFound => "review-doi-not-found",
            };
            let text = self.words.with(id, &[("key", &issue.record), ("value", &issue.value)]);
            lines.push(
                Line::new(HomeFindingKind::Identifier, text)
                    .offers(show(record))
                    .may_stay(&[id, &checked.source, &issue.record, &issue.value]),
            );
        }

        let mut corrections = Vec::new();
        for (kind, change) in &checked.changes {
            let record = by_key.get(change.entry.key.as_str());
            let Some(record) = record.filter(|record| still_stands(change, record)) else {
                continue;
            };
            let target = match bib {
                Some(path) => correct(path, std::slice::from_ref(change)),
                None => show(record),
            };
            let line = Line::new(*kind, change.reason.clone()).offers(target).may_stay(&[
                "correct",
                &checked.source,
                &format!("{:?}", change.entry),
            ]);
            if !self.is_left(&line) {
                corrections.push(change.clone());
            }
            lines.push(line);
        }
        if let Some(path) = bib.filter(|_| corrections.len() > 1) {
            let text = self
                .words
                .counted("home-attention-corrections", &[("count", corrections.len())]);
            lines.insert(
                0,
                Line::new(HomeFindingKind::Identifier, text).offers(correct(path, &corrections)),
            );
        }

        for copy in &checked.free {
            let Some(record) = by_doi.get(&copy.doi.to_lowercase()) else {
                continue;
            };
            let title = record.csl.get("title").and_then(|title| title.as_str());
            let title = title.unwrap_or(&copy.doi);
            let text = self.words.with("home-free-copy", &[("title", title)]);
            let url = copy.link.clone();
            lines.push(
                Line::new(HomeFindingKind::FreeCopy, text)
                    .offers(Target::OpenLink { url })
                    .may_stay(&["free-copy", &checked.source, &copy.doi]),
            );
        }
        lines
    }
}

fn correct(path: &Path, changes: &[SuggestedChange]) -> Target {
    Target::Correct {
        path: path.to_owned(),
        set: crate::online::fixes(changes),
    }
}

fn show(record: &Record) -> Target {
    let title = || record.csl.get("title").and_then(|title| title.as_str());
    let query = match (record.citation_keys.first(), title()) {
        (None, Some(title)) => format!("title:\"{}\"", title.replace('"', " ")),
        _ => format!("key:\"{}\"", key(record)),
    };
    Target::SearchLibrary { query }
}
