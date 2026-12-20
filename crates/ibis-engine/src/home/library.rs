//! Check Library: the open library's DOIs and ISBNs, fuller names from
//! ORCID and free copies from Unpaywall, as far as each is switched on. For a
//! `.bib`, the fixes come back ready for Review Changes; for other libraries
//! they are only reported.
use super::{HomeResult, Work, document::report};
use crate::method::methods::{CheckIdentifiers, OpenAccess, SuggestNames};
use crate::online::{CheckOnlineRequest, CheckScope, OpenAccessStatus, SuggestedChange, Suggestions};
use crate::settings::LibrarySetting;
use ibis_core::contract::home::{HomeFinding, HomeFindingKind, HomeLibraryOverview, HomeTarget};
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason, LibraryObject};
use std::collections::BTreeMap;
use std::path::Path;

/// When Check Library last finished, per library, beside the settings.
const CHECKS: &str = "library-checks.json";
const DAY: u64 = 24 * 60 * 60;

fn check_key(source: Option<&LibrarySetting>) -> Option<String> {
    match source? {
        LibrarySetting::Bibtex(path) => Some(path.to_string_lossy().into_owned()),
        LibrarySetting::Zotero(_) => Some("zotero".to_owned()),
        LibrarySetting::ZoteroWeb(_) => Some("zotero.org".to_owned()),
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl Work {
    fn checks(&self) -> BTreeMap<String, u64> {
        std::fs::read(self.settings.with_file_name(CHECKS))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Remember that Check Library just finished for this library.
    pub(super) fn checked_now(&self, source: Option<&LibrarySetting>) {
        let Some(key) = check_key(source) else {
            return;
        };
        let mut checks = self.checks();
        checks.insert(key, now());
        if let Ok(bytes) = serde_json::to_vec_pretty(&checks) {
            // Only a hint on the start page: a failed write leaves "Not checked yet".
            let _ = std::fs::write(self.settings.with_file_name(CHECKS), bytes);
        }
    }

    /// The start page's account of the library: read now, so its count and
    /// any problem are current. A library that cannot be read is reported,
    /// not an error, so the page still offers its ways out.
    pub(super) fn library_overview(
        &self,
        source: Option<&LibrarySetting>,
        profile: Option<&str>,
    ) -> HomeLibraryOverview {
        let Some(source) = source else {
            return HomeLibraryOverview {
                name: self.words.get("library-none-chosen"),
                kind: String::new(),
                path: None,
                references: None,
                checked: self.words.get("home-library-checked-never"),
                problem: Some(self.words.get("picker-native-choose-sources")),
                actions: Vec::new(),
            };
        };
        let (name, kind, path, bib) = match source {
            LibrarySetting::Bibtex(path) => (
                crate::picker::library_display_name(ibis_core::contract::LibraryKind::File, &path.to_string_lossy()),
                self.words.get("home-library-kind-file"),
                Some(path.to_string_lossy().into_owned()),
                path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("bib")),
            ),
            LibrarySetting::Zotero(_) => (
                "Zotero".to_owned(),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
            LibrarySetting::ZoteroWeb(_) => (
                "zotero.org".to_owned(),
                self.words.get("home-library-kind-zotero"),
                None,
                false,
            ),
        };
        let read = crate::picker::open_library(&self.engine, source, false, profile, &self.cancel)
            .and_then(|()| self.engine.snapshot());
        let (references, problem) = match read {
            Ok(snapshot) => {
                let count = crate::health::counts(&snapshot).values().sum();
                (
                    Some(self.words.counted("home-library-references", &[("count", count)])),
                    None,
                )
            }
            Err(error) => (None, Some(self.words.error(error))),
        };
        let checked = match check_key(Some(source)).and_then(|key| self.checks().get(&key).copied()) {
            None => self.words.get("home-library-checked-never"),
            Some(when) => match now().saturating_sub(when) / DAY {
                0 => self.words.get("home-library-checked-today"),
                days => self
                    .words
                    .counted("home-library-checked-days", &[("count", days as usize)]),
            },
        };
        let mut actions = Vec::new();
        if problem.is_none() {
            let action = |target| self.words.action(self.revision, target);
            actions.push(action(HomeTarget::CheckLibrary {}));
            if let Some(path) = path.as_ref().filter(|path| bib && Path::new(path).is_absolute()) {
                actions.push(action(HomeTarget::TidyFile { path: path.clone() }));
                actions.push(action(HomeTarget::RenameFiles { path: path.clone() }));
                if self.engine.online_actions_enabled() {
                    actions.push(action(HomeTarget::FreePdfs { path: path.clone() }));
                }
            }
        }
        HomeLibraryOverview {
            name,
            kind,
            path,
            references,
            checked,
            problem,
            actions,
        }
    }

    pub(super) fn check_library(&self, bib: Option<&Path>) -> Result<HomeResult, String> {
        let all = || CheckOnlineRequest {
            target: CheckScope::Library { library: None },
        };
        let mut findings = Vec::new();
        let mut notes = Vec::new();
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
        suggested.extend(self.reviewed(review, HomeFindingKind::Identifier, bib, &mut findings));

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
            Ok(names) => suggested.extend(self.reviewed(names.data, HomeFindingKind::Name, bib, &mut findings)),
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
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
                    findings.push(self.library_finding(
                        HomeFindingKind::FreeCopy,
                        self.words.with("home-free-copy", &[("title", &title)]),
                        Some(link),
                    ));
                }
            }
            Err(error) if error.code == ErrorCode::Cancelled => return Err(self.words.error(error)),
            Err(error) => service_error(error),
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
                .map(|change| self.library_finding(kind, change.reason, None)),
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

    fn library_finding(&self, kind: HomeFindingKind, text: String, link: Option<String>) -> HomeFinding {
        HomeFinding {
            kind,
            text,
            place: None,
            location: None,
            action: link
                .filter(|url| crate::actions::home::web_link(url))
                .map(|url| self.words.action(self.revision, HomeTarget::OpenLink { url })),
        }
    }
}
