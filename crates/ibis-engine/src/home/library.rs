//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.
use super::{HomeResult, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use ibis_core::contract::home::{HomeFinding, HomeFindingKind};
use ibis_core::contract::{ErrorCode, LibraryObject};
use std::collections::BTreeMap;
use std::path::Path;

impl Work {
    pub(super) fn check_library(&self, bib: Option<&Path>) -> Result<HomeResult, String> {
        let all = || CheckOnlineRequest {
            target: CheckScope::Library { library: None },
        };
        let mut findings = Vec::new();
        let mut notes = Vec::new();
        let mut add_note = |note| {
            if !notes.contains(&note) {
                notes.push(note);
            }
        };
        let mut suggested: Vec<SuggestedChange> = Vec::new();

        self.phase("home-checking-identifiers")?;
        let review = self
            .engine
            .call::<CheckIdentifiers>(all(), &self.cancel)
            .map_err(|error| self.words.error(error))?
            .data;
        findings.extend(review.issues.iter().map(|issue| {
            let id = match issue.problem {
                crate::online::IdentifierProblem::InvalidDoi => "review-invalid-doi",
                crate::online::IdentifierProblem::InvalidIsbn => "review-invalid-isbn",
                crate::online::IdentifierProblem::DoiNotFound => "review-doi-not-found",
            };
            finding(
                HomeFindingKind::Identifier,
                self.words.with(id, &[("key", &issue.record), ("value", &issue.value)]),
                None,
            )
        }));
        if !review.online {
            add_note(self.words.get("review-offline"));
        }
        suggested.extend(self.reviewed(review, HomeFindingKind::Identifier, bib, &mut findings));

        self.phase("home-checking-names")?;
        match self.engine.call::<SuggestNames>(all(), &self.cancel) {
            Ok(names) => suggested.extend(self.reviewed(names.data, HomeFindingKind::Name, bib, &mut findings)),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => add_note(self.words.error(error)),
        }

        self.phase("home-checking-free-copies")?;
        match self.engine.call::<OpenAccess>(all(), &self.cancel) {
            Ok(free) => {
                let titles = self.titles_by_doi();
                for check in free.data.checks {
                    let Some(found) = check.open_access.filter(|found| found.is_oa) else {
                        continue;
                    };
                    if check.status != OpenAccessStatus::Found {
                        continue;
                    }
                    let Some(link) = found.pdf_url.or(found.url) else {
                        continue;
                    };
                    let title = titles.get(&check.doi.to_lowercase()).cloned().unwrap_or(check.doi);
                    findings.push(finding(
                        HomeFindingKind::FreeCopy,
                        self.words.with("home-free-copy", &[("title", &title)]),
                        Some(link),
                    ));
                }
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => add_note(self.words.error(error)),
        }

        let fixes = crate::online::fixes(&suggested);
        let message = self.words.counted(
            "home-library-checked",
            &[("changes", fixes.len()), ("findings", findings.len())],
        );
        let mut result = report(message, findings, None);
        if let HomeResult::Report { report } = &mut result {
            report.note = (!notes.is_empty()).then(|| notes.join(" "));
            if let Some(bib) = bib.filter(|_| !fixes.is_empty()) {
                report.fixes_file = Some(bib.display().to_string());
                report.fixes = fixes;
            }
        }
        Ok(result)
    }

    /// A review's suggestions: kept as fixes for a `.bib`, or reported as
    /// findings for a library Ibis does not write to.
    fn reviewed(
        &self,
        review: Suggestions,
        kind: HomeFindingKind,
        bib: Option<&Path>,
        findings: &mut Vec<HomeFinding>,
    ) -> Vec<SuggestedChange> {
        if bib.is_some() {
            return review.changes;
        }
        findings.extend(
            review
                .changes
                .into_iter()
                .map(|change| finding(kind, change.reason, None)),
        );
        Vec::new()
    }

    /// Each record's title by its DOI, lowercased, to name a free copy.
    fn titles_by_doi(&self) -> BTreeMap<String, String> {
        let Ok(snapshot) = self.engine.snapshot() else {
            return BTreeMap::new();
        };
        snapshot
            .objects()
            .iter()
            .filter_map(|object| match &object.object {
                LibraryObject::Record(record) => {
                    let csl = record.csl.to_map();
                    Some((
                        ibis_core::identifier::record_doi(record)?.to_lowercase(),
                        csl.get("title")?.as_str()?.to_owned(),
                    ))
                }
                _ => None,
            })
            .collect()
    }
}

fn finding(kind: HomeFindingKind, text: String, link: Option<String>) -> HomeFinding {
    HomeFinding {
        kind,
        text,
        place: None,
        location: None,
        document: String::new(),
        archive_url: None,
        fix: None,
        link,
    }
}
