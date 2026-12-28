//! The papers that name a grant, set against a report on it. Crossref gets the
//! award number alone. The report is read and compared on this computer.
use super::grant::Grant;
use super::{Answer, GrantMatch, Kind, LookupChoice, answer, doi_path, lookup_crossref, manuscript_inputs, not_found};
use crate::{Cancellation, Engine};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{Csl, EngineError, ErrorCode, LibraryObject, MAX_TEXT_BYTES};
use ibis_core::same_paper::{Description, words};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A shorter title can stand in any sentence, so its first author has to stand near it.
const TELLING_TITLE: usize = 5;
/// How many words before and after a short title an author's name may be.
const NEAR: usize = 40;

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GrantReportRequest {
    /// The report, as an absolute path. It is read on this computer and never sent.
    pub document: PathBuf,
    /// The award number, with ` funder:10.13039/ID` after it to require that funder.
    pub grant: String,
}

/// A paper that names the grant and is not in the report.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct GrantPaper {
    pub doi: String,
    pub title: String,
    /// The journal or other place it appeared in.
    pub container: Option<String>,
    pub year: Option<i64>,
    /// The award as Crossref lists it, with its funder.
    pub grants: Vec<GrantMatch>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema)]
pub struct GrantReportResult {
    pub grant: String,
    /// The papers Crossref lists for this grant.
    pub listed: usize,
    /// Those of them the report lacks.
    pub missing: Vec<GrantPaper>,
    /// Citations in the report that no open library explains.
    pub unresolved_citations: usize,
    /// False when Crossref had more papers than Ibis read.
    pub complete: bool,
}

/// What a report says, in a form a paper can be looked for in.
pub(super) struct Report {
    text: String,
    words: Vec<String>,
    dois: BTreeSet<String>,
    cited: Vec<Description>,
    unresolved: usize,
}

impl Report {
    fn read(engine: &Engine, path: &Path, cancel: &Cancellation) -> Result<Self, EngineError> {
        if !path.is_absolute() {
            return Err(EngineError::new(ErrorCode::BadInput));
        }
        let (lines, _) = engine.plain_lines(path, MAX_TEXT_BYTES as u64, cancel)?;
        let mut report = Self::of(&lines);
        // What a live citation or a key stands for is in the library, not in the text.
        if let Some(cited) = engine.check_with_links(path, cancel)?.online {
            report.unresolved = cited.unresolved;
            report.dois = manuscript_inputs(&cited, Kind::Doi, cancel)?
                .into_iter()
                .map(|doi| doi.to_lowercase())
                .collect();
            let cites = |id| cited.items.as_ref().is_none_or(|items| items.contains(id));
            let objects = cited.snapshot.objects().iter();
            report.cited = objects
                .filter_map(|found| match &found.object {
                    LibraryObject::Record(record) if cites(&record.id) => Some(Description::of(&record.csl)),
                    _ => None,
                })
                .collect();
        }
        Ok(report)
    }

    pub(super) fn of(lines: &[String]) -> Self {
        // LaTeX and BibTeX put braces inside words and a backslash before signs.
        let text = lines.join("\n").replace(['{', '}', '\\'], "");
        Self {
            words: words(&text),
            text: text.to_lowercase(),
            dois: BTreeSet::new(),
            cited: Vec::new(),
            unresolved: 0,
        }
    }

    /// Whether the report has this paper: by its DOI, by a reference it cites,
    /// or by its title in the text.
    pub(super) fn has(&self, doi: &str, csl: &Csl) -> bool {
        let doi = doi.to_lowercase();
        let paper = Description::of(csl);
        self.dois.contains(&doi)
            || self.names(&doi)
            || (self.cited.iter()).any(|cited| cited.title() == paper.title() && !cited.another_work(&paper))
            || self.titles(paper.title(), first_family(csl).as_deref())
    }

    /// Whether `doi` stands in the text, and not as the start of a longer one.
    fn names(&self, doi: &str) -> bool {
        self.text.match_indices(doi).any(|(at, _)| {
            let mut after = self.text[at + doi.len()..].chars();
            match after.next() {
                Some('.') => !after.next().is_some_and(char::is_alphanumeric),
                Some(next) => !next.is_alphanumeric() && !"-_/".contains(next),
                None => true,
            }
        })
    }

    fn titles(&self, title: &[String], author: Option<&[String]>) -> bool {
        !title.is_empty()
            && (self.words.windows(title.len()).enumerate())
                .filter(|(_, words)| *words == title)
                .any(|(at, _)| {
                    title.len() >= TELLING_TITLE
                        || author.is_some_and(|author| {
                            let end = (at + title.len() + NEAR).min(self.words.len());
                            let near = &self.words[at.saturating_sub(NEAR)..end];
                            near.windows(author.len()).any(|words| words == author)
                        })
                })
    }
}

fn first_family(csl: &Csl) -> Option<Vec<String>> {
    let first = csl.get("author").or(csl.get("editor"))?.get(0)?;
    let name = words(first["family"].as_str().or(first["literal"].as_str())?);
    (!name.is_empty()).then_some(name)
}

/// Whether a person's words can be asked about, before anything is read or sent.
pub(crate) fn accepts(grant: &str) -> bool {
    Grant::parse(grant).is_ok()
}

pub(crate) fn grant_report(
    engine: &Engine,
    request: GrantReportRequest,
    cancel: &Cancellation,
) -> Answer<GrantReportResult> {
    let result = compare(engine, &request.document, &request.grant, cancel)?;
    let lines: Vec<_> = std::iter::once(result.summary())
        .chain(
            (result.missing.iter().enumerate())
                .map(|(at, paper)| format!("{}. {}", at + 1, paper.line().replace('\n', "\n   "))),
        )
        .chain(result.notes())
        .collect();
    let findings = !result.missing.is_empty() || !result.complete || result.listed == 0;
    answer(result, lines.join("\n"), findings)
}

pub(crate) fn compare(
    engine: &Engine,
    document: &Path,
    grant: &str,
    cancel: &Cancellation,
) -> Result<GrantReportResult, EngineError> {
    let http = engine.online_http(cancel)?;
    http.require(OnlineService::Crossref)?;
    let grant = Grant::parse(grant.trim().trim_start_matches("grant:"))?;
    let report = Report::read(engine, document, cancel)?;
    let none = not_found();
    let (papers, complete) = match lookup_crossref::by_grant(&http, &grant) {
        Err(error) if (error.code, error.reason) == (none.code, none.reason) => (Vec::new(), true),
        found => found?,
    };
    let listed = papers.len();
    let missing = (papers.into_iter())
        .filter_map(|paper| missing(&report, paper))
        .collect();
    Ok(GrantReportResult {
        grant: grant.number,
        listed,
        missing,
        unresolved_citations: report.unresolved,
        complete,
    })
}

fn missing(report: &Report, paper: LookupChoice) -> Option<GrantPaper> {
    let csl: Csl = serde_json::from_value(paper.record).ok()?;
    let text = |field: &str| csl.get(field).and_then(|value| value.as_str()).map(str::to_owned);
    let doi = text("DOI")?;
    (!report.has(&doi, &csl)).then(|| GrantPaper {
        title: text("title").unwrap_or_else(|| doi.clone()),
        container: text("container-title"),
        year: ibis_core::summary::issued_year(csl.get("issued")).map(Into::into),
        grants: paper.grants,
        doi,
    })
}

fn say(id: &str, args: &[(&str, &str)], count: usize) -> String {
    crate::catalogue::counted(id, args, &[("count", count)]).unwrap_or_else(|| id.to_owned())
}

impl GrantPaper {
    pub(crate) fn link(&self) -> Option<String> {
        let mut page = url::Url::parse("https://doi.org/").ok()?;
        doi_path(&mut page, &self.doi).ok()?;
        Some(page.into())
    }

    /// The paper on one line, and on the next the award as it is listed there.
    pub(crate) fn line(&self) -> String {
        let year = self.year.map(|year| year.to_string());
        let about: Vec<_> = [Some(self.title.as_str()), self.container.as_deref(), year.as_deref()]
            .into_iter()
            .flatten()
            .chain([self.doi.as_str()])
            .collect();
        std::iter::once(about.join(" · "))
            .chain(self.grants.iter().map(|grant| grant.line(crate::catalogue::language())))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl GrantReportResult {
    pub(crate) fn summary(&self) -> String {
        let id = match (self.listed, self.missing.len()) {
            (0, _) => "grant-report-none",
            (_, 0) => "grant-report-all",
            _ => "grant-report-missing",
        };
        let count = if self.missing.is_empty() {
            self.listed
        } else {
            self.missing.len()
        };
        say(
            id,
            &[("grant", &self.grant), ("listed", &self.listed.to_string())],
            count,
        )
    }

    /// Why the list may lack a paper, one sentence each.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = vec![say("grant-report-limits", &[], 0)];
        if !self.complete {
            notes.push(say("grant-report-incomplete", &[], 0));
        }
        if self.unresolved_citations > 0 {
            notes.push(say("grant-report-unresolved", &[], self.unresolved_citations));
        }
        notes
    }
}
