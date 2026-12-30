//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.

use super::bib::{self, Offer};
use super::{Ability, Online, Reads, Run, Takes};
use crate::home::{Displayed, Target, Work, document::plain_report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::settings::LibrarySetting;
use ibis_core::contract::{
    Availability, EngineError, ErrorCode, ErrorReason, LibraryObject,
    home::{HomeFinding, HomeFindingKind, HomeResult, HomeSave},
    settings::OnlineService,
};
use ibis_core::same_paper::{self, Description};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    mode: Some("check --online identifiers --library"),
    id: "check-library",
    docs: "Check the open library for incorrect identifiers, missing names and free copies.",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::AnyLibrary,
    takes: &[Takes::Library],
    asks: &[],
    offer_if: None,
    online: Online::Settings(&[OnlineService::Crossref, OnlineService::Orcid, OnlineService::Unpaywall]),
    lookup: None,
    for_apps: None,
    run: Run::LibraryReport {
        status: Work::library_check_status,
        run: Work::review_library,
    },
};

#[cfg(test)]
mod tests;

/// When Check Library last finished, and whether it left something out, per library,
/// beside the settings.
const CHECKS: &str = "library-checks.json";
const DAY: u64 = 24 * 60 * 60;

fn check_key(source: Option<&LibrarySetting>) -> String {
    match source {
        None => "ibis".into(),
        Some(LibrarySetting::Bibtex(path)) => path.to_string_lossy().into_owned(),
        Some(LibrarySetting::Zotero(_)) => "zotero".into(),
        Some(LibrarySetting::ZoteroWeb(_)) => "zotero.org".into(),
        Some(LibrarySetting::SharedBib(bib)) => bib.digest().as_str().to_owned(),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl Work {
    fn checks(&self) -> BTreeMap<String, (u64, bool)> {
        std::fs::read(self.settings.with_file_name(CHECKS))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Remember that Check Library just finished for this library, with this result.
    fn checked_now(&self, source: Option<&LibrarySetting>, result: &HomeResult) {
        let part = matches!(result, HomeResult::Report { report } if report.note.is_some());
        let key = check_key(source);
        let mut checks = self.checks();
        checks.insert(key, (now(), part));
        if let Ok(bytes) = serde_json::to_vec_pretty(&checks) {
            // Only a hint on the start page: a failed write leaves "Not checked yet".
            let _ = std::fs::write(self.settings.with_file_name(CHECKS), bytes);
        }
    }

    fn library_check_status(&self, source: Option<&LibrarySetting>) -> String {
        match self.checks().get(&check_key(source)).copied() {
            None => self.words.get("check-library-never"),
            Some((when, part)) => match now().saturating_sub(when) / DAY {
                0 => self
                    .words
                    .counted("check-library-today", &[("part", usize::from(part))]),
                days => self.words.counted(
                    "check-library-days",
                    &[("count", days as usize), ("part", usize::from(part))],
                ),
            },
        }
    }

    fn review_library(&self, source: &LibrarySetting, displayed: &Displayed) -> Result<HomeResult, String> {
        let bib = displayed.real.as_deref();
        let all = || CheckOnlineRequest {
            target: CheckScope::Library { library: None },
        };
        let mut findings = Vec::new();
        let open = bib
            .filter(|path| path.is_absolute() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")))
            .and_then(Path::to_str)
            .map(|path| self.action(Target::OpenDocument { path: path.into() }));
        if open.is_some() {
            let libraries = self.engine.libraries().map_err(|error| self.words.error(error))?;
            for warning in libraries.libraries.iter().flat_map(|library| &library.warnings) {
                if warning.code == ibis_sources::WarningCode::Syntax
                    && let Some(line) = warning.line
                {
                    let keyless = bib.filter(|_| warning.cause == Some(ibis_sources::WarningCause::NoKey));
                    let id = match keyless {
                        Some(_) => "check-library-keyless-at",
                        None => "home-bib-damaged-at",
                    };
                    let text = self.words.with(id, &[("line", &line.to_string())]);
                    let mut finding = self.library_finding(HomeFindingKind::Document, text, None);
                    finding.action = match keyless {
                        Some(path) => bib::offer(Offer::MissingKey, path, vec![]).map(|target| self.action(target)),
                        None => open.clone(),
                    };
                    findings.push(finding);
                }
            }
        }
        // The writer refuses a damaged file. Show its suggestions as findings.
        let unread = findings.len();
        let bib = bib.filter(|_| unread == 0);
        let mut notes = Vec::new();
        if unread > 0 {
            notes.push(self.words.counted("home-library-unread", &[("count", unread)]));
        }
        let mut suggested: Vec<SuggestedChange> = Vec::new();
        // Read before the checks, which can take minutes: a fix is only for what
        // the entry says now.
        let said = self.engine.entries_said();

        self.phase("check-library-identifiers")?;
        let review = self
            .engine
            .call::<CheckIdentifiers>(
                crate::online::CheckIdentifiersRequest {
                    target: all().target,
                    search_titles: true,
                },
                &self.cancel,
            )
            .map_err(|error| self.words.error(error))?
            .data;
        findings.extend(review.issues.iter().map(|issue| {
            let id = match issue.problem {
                crate::online::IdentifierProblem::InvalidDoi => "review-invalid-doi",
                crate::online::IdentifierProblem::InvalidIsbn => "review-invalid-isbn",
                crate::online::IdentifierProblem::DoiNotFound => "review-doi-not-found",
            };
            self.library_finding(
                HomeFindingKind::Identifier,
                self.words.with(id, &[("key", &issue.record), ("value", &issue.value)]),
                None,
            )
        }));
        let offline = !review.online;
        if offline {
            notes.push(self.words.get("review-offline"));
        }
        for (id, count) in [
            ("review-not-checked", review.not_checked),
            ("review-held-back", review.held_back),
        ] {
            if !offline && count > 0 {
                notes.push(self.words.counted(id, &[("count", count)]));
            }
        }
        suggested.extend(self.reviewed(review, HomeFindingKind::Identifier, bib, &mut findings));
        for mut finding in self.twice() {
            finding.action = open.clone();
            findings.push(finding);
        }
        let snapshot = self.engine.snapshot().map_err(|error| self.words.error(error))?;
        for row in snapshot.objects() {
            let LibraryObject::Attachment(file) = &row.object else {
                continue;
            };
            if file.media_type != "application/pdf" || file.availability != Availability::BrokenLink {
                continue;
            }
            let Some(record) = file
                .parent
                .as_ref()
                .and_then(|id| snapshot.get(id))
                .and_then(|row| row.object.as_record())
            else {
                continue;
            };
            let title = record.summary().title.unwrap_or_default();
            let name = match record.citation_key().ok().flatten() {
                Some(key) => format!("{title} · {}: {key}", self.words.get("local-key")),
                None => title,
            };
            let text = format!("{name} · {}", self.words.get("reason-zotero-pdf-missing"));
            let mut finding = self.library_finding(HomeFindingKind::Link, text, None);
            finding.action = open.clone();
            findings.push(finding);
        }

        // The local review already explains the global switch. Keep service-specific failures.
        let service_error = |error: EngineError, notes: &mut Vec<String>| {
            if offline && error.reason == Some(ErrorReason::OnlineActionsOff) {
                return;
            }
            let note = self.words.error(error);
            if !notes.contains(&note) {
                notes.push(note);
            }
        };
        self.phase("check-library-names")?;
        match self.engine.call::<SuggestNames>(all(), &self.cancel) {
            Ok(names) => {
                if names.data.not_checked > 0 {
                    let service = self.words.get("settings-online-service-orcid");
                    let left = self
                        .words
                        .counted("review-not-checked", &[("count", names.data.not_checked)]);
                    notes.push(format!("{service} · {left}"));
                }
                suggested.extend(self.reviewed(names.data, HomeFindingKind::Name, bib, &mut findings));
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error, &mut notes),
        }

        self.phase("home-checking-free-copies")?;
        match self.engine.call::<OpenAccess>(all(), &self.cancel) {
            Ok(free) => {
                if free.data.not_checked > 0 {
                    let service = self.words.get("settings-online-service-unpaywall");
                    let left = self
                        .words
                        .counted("review-not-checked", &[("count", free.data.not_checked)]);
                    notes.push(format!("{service} · {left}"));
                }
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
                    findings.push(self.library_finding(
                        HomeFindingKind::FreeCopy,
                        self.words.with("check-library-free-copy", &[("title", &title)]),
                        Some(link),
                    ));
                }
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error, &mut notes),
        }

        // Local history is for this library review only. It is never an input to
        // the online checks, manuscript reports, or a shared reference set.
        for review in self
            .engine
            .recent_revisions(&self.cancel)
            .map_err(|error| self.words.error(error))?
        {
            if let Some(confirm) = &review.confirm {
                let text = review.message(self.words.0);
                let mut finding = self.library_finding(HomeFindingKind::Citation, text, None);
                finding.action = Some(self.action(Target::SaveRevision {
                    displayed: Box::new(displayed.clone()),
                    key: review.key,
                    confirm: confirm.clone(),
                    file: HomeSave {
                        basename: self.words.get("revision-filename"),
                        extension: "json".into(),
                    },
                }));
                findings.push(finding);
            }
        }
        let mut fixes = crate::online::fixes(&suggested);
        fixes.retain_mut(|fix| {
            fix.said = said.get(&fix.key).cloned();
            fix.said.is_some()
        });
        let message = self.words.counted(
            "check-library-checked",
            &[
                ("changes", fixes.len()),
                ("findings", findings.len() - unread),
                // What the notes name was left out, so nobody knows about it.
                ("part", usize::from(!notes.is_empty())),
            ],
        );
        let mut report = plain_report(message, findings);
        report.note = (!notes.is_empty()).then(|| notes.join(" "));
        if let Some(bib) = bib.filter(|_| !fixes.is_empty()) {
            report.fixes = bib::offer(Offer::Fields, bib, fixes).map(|target| self.offer(target));
        }
        let result = HomeResult::Report { report };
        self.checked_now(Some(source), &result);
        Ok(result)
    }

    /// A review's suggestions: kept as fixes for the entries of a `.bib`, or
    /// reported as findings for a library whose references Ibis does not change.
    fn reviewed(
        &self,
        review: Suggestions,
        kind: HomeFindingKind,
        bib: Option<&Path>,
        findings: &mut Vec<HomeFinding>,
    ) -> Vec<SuggestedChange> {
        let mut fixes = Vec::new();
        for mut change in review.changes {
            // A file's references are named by their entry.
            if let Some(key) = bib.and_then(|_| change.item.key.strip_prefix("record:")) {
                change.entry.key = key.to_owned();
                fixes.push(change);
            } else {
                findings.push(self.library_finding(kind, change.reason, None));
            }
        }
        fixes
    }

    /// Papers one library holds more than once. Each copy has a key of its own,
    /// so citing both prints one work twice.
    fn twice(&self) -> Vec<HomeFinding> {
        let Ok(snapshot) = self.engine.snapshot() else {
            return Vec::new();
        };
        let mut libraries: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for record in snapshot.objects().iter().filter_map(|row| row.object.as_record()) {
            let work = (record, Description::of(&record.csl));
            libraries.entry(&record.id.library).or_default().push(work);
        }
        let mut findings = Vec::new();
        for copies in libraries.into_values().flat_map(same_paper::copies) {
            let title = copies[0].summary().title.unwrap_or_default();
            let keys: Option<Vec<_>> = copies.iter().map(|record| record.citation_key().ok()?).collect();
            let text = match keys {
                Some(keys) => self.words.with(
                    "check-library-twice-keys",
                    &[("title", &title), ("keys", &keys.join(", "))],
                ),
                None => self.words.with("home-twice", &[("title", &title)]),
            };
            findings.push(self.library_finding(HomeFindingKind::Duplicate, text, None));
        }
        findings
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
                LibraryObject::Record(record) => Some((
                    ibis_core::identifier::record_doi(record)?.to_lowercase(),
                    record.summary().title?,
                )),
                _ => None,
            })
            .collect()
    }

    fn library_finding(&self, kind: HomeFindingKind, text: String, link: Option<String>) -> HomeFinding {
        HomeFinding {
            kind,
            text,
            place: None,
            location: None,
            action: link
                .filter(|url| crate::actions::home::web_link(url))
                .map(|url| self.action(Target::OpenLink { url })),
        }
    }
}
