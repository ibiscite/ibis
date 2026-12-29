//! The papers that name a grant, set against a report on it. Crossref gets the
//! award number, and the funder's DOI where the person adds it. The report is
//! read and compared on this computer.
use super::{Ability, Answer, Finding, Known, Online, Question, Reads, Report as Found, Run, Takes};
use crate::health::Checked;
use crate::online::grant::Grant;
use crate::online::{GrantMatch, Kind, LookupChoice, doi_path, manuscript_inputs};
use crate::service::document::CheckResult;
use crate::{Cancellation, Engine};
use ibis_core::contract::home::HomeFindingKind;
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{Csl, EngineError, LibraryObject, MAX_TEXT_BYTES};
use ibis_core::same_paper::{Description, words};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "grant-report",
    docs: "Papers that name a grant and are missing from a report on it.",
    help: include_str!("help.md"),
    after_help: Some(
        "Crossref lists the papers that name the award number. Ibis looks for each in the report by DOI,\n\
         by title and among the references it cites, on this computer. Crossref gets the\n\
         number, and the funder’s DOI if you add it.\n\n\
         Example:\n  ibis grant-report report.docx --grant \"AB-42 funder:10.13039/501100001659\"",
    ),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[Question {
        control: super::RecordControl::Line,
        required: true,
        name: "grant",
        value: "NUMBER",
        help: "The award number, with ` funder:10.13039/ID` after it to require that funder",
    }],
    offer_if: None,
    online: Online::Asks(&[OnlineService::Crossref]),
    lookup: None,
    for_apps: None,
    run: Run::Plan(|known| {
        let grant = match Grant::parse(known.answer("grant")) {
            Ok(grant) => grant,
            Err(error) => {
                return known.checked(Answer::Ask {
                    wrong: Some("grant"),
                    error,
                    form: Default::default(),
                });
            }
        };
        Ok(compare(known, grant)?.map(|found| Answer::Report(found.shown(known))))
    }),
};

/// A shorter title can stand in any sentence, so its first author has to stand near it.
const TELLING_TITLE: usize = 5;
/// How many words before and after a short title an author's name may be.
const NEAR: usize = 40;

/// A paper that names the grant and is not in the report.
#[derive(Serialize)]
struct GrantPaper {
    doi: String,
    title: String,
    /// The journal or other place it appeared in.
    container: Option<String>,
    year: Option<i64>,
    /// The award as Crossref lists it, with its funder.
    grants: Vec<GrantMatch>,
}

#[derive(Serialize)]
struct Compared {
    grant: String,
    /// The papers Crossref lists for this grant.
    listed: usize,
    /// Those of them the report lacks.
    missing: Vec<GrantPaper>,
    /// Citations in the report that no open library explains.
    unresolved_citations: usize,
    /// Papers Crossref sent whose number or funder is written differently, or
    /// whose record can't be used. They may belong to the grant.
    unmatched: usize,
    /// False when some of the report's references couldn't be read, so a paper
    /// it cites can be among the missing.
    references_read: bool,
    /// False when Crossref had more papers than Ibis read.
    complete: bool,
}

/// What a report says, in a form a paper can be looked for in.
struct Report {
    text: String,
    words: Vec<String>,
    dois: BTreeSet<String>,
    cited: Vec<Description>,
    unresolved: usize,
    whole: bool,
}

impl Report {
    fn read(engine: &Engine, path: &Path, cancel: &Cancellation) -> Result<Self, EngineError> {
        let text = engine.plain_lines(path, MAX_TEXT_BYTES as u64, cancel)?;
        // Law and history name most papers in a footnote alone.
        let mut report = Self::of(&[text.lines, text.aside].concat());
        let check = engine.check_with_links(path, cancel)?;
        report.whole = matches!(&check.result, CheckResult::Checked(checked)
            if checked.read.complete
                && checked.read.unread_files.is_empty()
                && checked.read.unread_bibliography.is_empty());
        // What a live citation or a key stands for is in the library, not in the text.
        if let Some(cited) = check.online {
            report.unresolved = cited.unresolved;
            report.dois = manuscript_inputs(&cited, Kind::Doi, cancel)?
                .into_iter()
                .map(|doi| doi.to_lowercase())
                .collect();
            let cites = |id| cited.items.contains(id);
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

    fn of(lines: &[String]) -> Self {
        // LaTeX and BibTeX put braces inside words and a backslash before signs.
        let text = lines.join("\n").replace(['{', '}', '\\'], "");
        Self {
            words: words(&text),
            text: text.to_lowercase(),
            dois: BTreeSet::new(),
            cited: Vec::new(),
            unresolved: 0,
            whole: true,
        }
    }

    /// Whether the report has this paper: by its DOI, by a reference it cites,
    /// or by its title in the text.
    fn has(&self, doi: &str, csl: &Csl) -> bool {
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
                Some('.' | ':' | '(') => !after.next().is_some_and(char::is_alphanumeric),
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

fn compare(known: &Known, grant: Grant) -> Result<Checked<Compared>, EngineError> {
    let http = known.online()?;
    let report = Report::read(known.engine, known.document()?, known.cancel)?;
    let found = grant.works(&http)?;
    let (mut listed, mut unmatched, mut missing) = (0, found.unmatched, Vec::new());
    for paper in found.choices {
        let Some((csl, paper)) = read(paper) else {
            unmatched += 1;
            continue;
        };
        listed += 1;
        if !report.has(&paper.doi, &csl) {
            missing.push(paper);
        }
    }
    let (_, source_health) = known.engine.snapshot_with_health()?;
    Ok(Checked {
        value: Compared {
            grant: grant.number,
            listed,
            missing,
            unresolved_citations: report.unresolved,
            unmatched,
            references_read: report.whole,
            complete: found.complete,
        },
        source_health,
    })
}

fn read(paper: LookupChoice) -> Option<(Csl, GrantPaper)> {
    let csl: Csl = serde_json::from_value(paper.record).ok()?;
    let text = |field: &str| csl.get(field).and_then(|value| value.as_str()).map(str::to_owned);
    let doi = text("DOI")?;
    let paper = GrantPaper {
        title: text("title").unwrap_or_else(|| doi.clone()),
        container: text("container-title"),
        year: ibis_core::summary::issued_year(csl.get("issued")).map(Into::into),
        grants: paper.grants,
        doi,
    };
    Some((csl, paper))
}

impl GrantPaper {
    fn link(&self) -> Option<String> {
        let mut page = url::Url::parse("https://doi.org/").ok()?;
        doi_path(&mut page, &self.doi).ok()?;
        Some(page.into())
    }

    /// The paper on one line, and on the next the award as it is listed there.
    fn line(&self, known: &Known) -> String {
        let year = self.year.map(|year| year.to_string());
        let about: Vec<_> = [Some(self.title.as_str()), self.container.as_deref(), year.as_deref()]
            .into_iter()
            .flatten()
            .chain([self.doi.as_str()])
            .collect();
        std::iter::once(about.join(" · "))
            .chain(self.grants.iter().map(|grant| grant.line(known.words.0)))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Compared {
    fn shown(&self, known: &Known) -> Found {
        let finding = |paper: &GrantPaper| Finding {
            kind: HomeFindingKind::NewWork,
            text: paper.line(known),
            opens: paper.link(),
        };
        Found {
            summary: self.summary(known),
            findings: self.missing.iter().map(finding).collect(),
            notes: self.notes(known),
            data: super::named(self),
            found: !self.missing.is_empty() || !self.complete || self.unmatched > 0 || self.listed == 0,
        }
    }

    fn summary(&self, known: &Known) -> String {
        let id = match (self.listed, self.missing.len()) {
            (0, _) if self.unmatched == 0 && self.complete => "grant-report-none",
            (0, _) => "grant-report-unsure",
            (_, 0) if self.unmatched > 0 || !self.complete => "grant-report-compared",
            (_, 0) => "grant-report-all",
            _ => "grant-report-missing",
        };
        let count = if self.missing.is_empty() {
            self.listed
        } else {
            self.missing.len()
        };
        known.counted(
            id,
            &[("grant", &self.grant), ("listed", &self.listed.to_string())],
            count,
        )
    }

    /// Why the list may lack a paper, one sentence each.
    fn notes(&self, known: &Known) -> Vec<String> {
        let mut notes = vec![known.counted("grant-report-limits", &[], 0)];
        if !self.complete {
            notes.push(known.counted("grant-report-incomplete", &[], 0));
        }
        if self.unmatched > 0 {
            notes.push(known.counted("grant-report-unmatched", &[], self.unmatched));
        }
        if !self.references_read && !self.missing.is_empty() {
            notes.push(known.counted("grant-report-unread", &[], 0));
        }
        if self.unresolved_citations > 0 {
            notes.push(known.counted("grant-report-unresolved", &[], self.unresolved_citations));
        }
        notes
    }
}

#[cfg(test)]
mod tests;
