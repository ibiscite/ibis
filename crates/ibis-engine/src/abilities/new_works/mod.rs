//! Works published since a day that cite what a draft cites. OpenAlex gets the
//! public DOIs of the draft's references, its own work IDs and the dates. The
//! draft, its label and its path stay here, where the overlap is counted too.
use super::{Ability, Answer, Finding, Form, Known, Online, Origin, Question, Reads, Report, Run, Takes, past_date};
use crate::health::Checked;
use crate::online::http::Http;
use crate::online::{Kind, doi_path, input, manuscript_inputs, overlap, today};
use crate::{Cancellation, CheckResult};
use ibis_core::contract::home::{HomeFindingKind, RecordControl};
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, ErrorReason};
use jiff::civil::Date;
use overlap::SharedReference;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    mode: None,
    id: "new-works",
    docs: "Works published since a date that share references with a draft, the largest overlap first.",
    help: include_str!("help.md"),
    after_help: Some(
        "Works that cite at least one of the draft's references, the most shared first. OpenAlex gets\n\
         the DOIs of up to 100 references, its own numbers for those works and the dates,\n\
         never the draft, its path or its label.\n\n\
         Example:\n  ibis new-works chapter.docx --since 2026-01-31 --label \"Chapter 2\"",
    ),
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[
        Question {
            name: "label",
            value: "NAME",
            control: RecordControl::Line,
            required: false,
            help: "Your name for this draft in the result. The file's name without one. Never sent.",
        },
        Question {
            name: "since",
            value: "DATE",
            control: RecordControl::Date,
            required: true,
            help: "The first day of publication to include, as YYYY-MM-DD.",
        },
    ],
    offer_if: Some(|document, cancel| {
        let dois = manuscript_inputs(document, Kind::Doi, cancel)?;
        Ok(!asked(&dois).is_empty())
    }),
    online: Online::Asks(&[OnlineService::Openalex]),
    lookup: None,
    for_apps: None,
    run: Run::Plan(run),
};

/// References compared in one search, and works of OpenAlex they may stand for.
/// With [`BATCH`] and [`PAGES`] this is at most six requests; OpenAlex allows
/// about a hundred a day without a key.
const MAX_REFERENCES: usize = 100;
const BATCH: usize = 50;
const PAGES: usize = 2;
/// The most works listed, and titles of shared references named for each.
const MAX_WORKS: usize = 25;
const NAMED: usize = 5;
const MAX_LABEL: usize = 200;
/// A longer DOI would make the address of a whole batch too long.
const MAX_DOI: usize = 100;

#[derive(Serialize)]
struct NewWork {
    /// The work's OpenAlex link.
    id: String,
    doi: Option<String>,
    title: String,
    /// The journal or other place it appeared in.
    container: Option<String>,
    /// The day of publication OpenAlex lists, as YYYY-MM-DD.
    published: String,
    /// Why it is listed: the draft's references it cites, at least one.
    shared: Vec<SharedReference>,
}

#[derive(Serialize)]
struct Compared {
    label: String,
    since: String,
    /// The most shared references first, then the newest. No more than 25.
    works: Vec<NewWork>,
    /// How many works were found, listed or not.
    found: usize,
    /// The draft's references that were compared.
    compared: usize,
    /// DOIs OpenAlex has no work for.
    unknown: Vec<String>,
    /// DOIs not compared: past the limit, or OpenAlex gave no answer.
    not_checked: usize,
    /// Citations in the draft that no open library explains.
    unresolved_citations: usize,
    /// False when OpenAlex had more works than Ibis read, or stopped answering,
    /// so some may be missing.
    complete: bool,
}

/// What one search found, before a draft's name is put on it.
struct Found {
    works: Vec<NewWork>,
    compared: usize,
    unknown: Vec<String>,
    not_checked: usize,
    complete: bool,
}

/// The name for a draft in the result: the person's own, or else the file's.
fn label(document: &Path, label: &str) -> String {
    if label.is_empty() {
        document.file_name().unwrap_or_default().to_string_lossy().into_owned()
    } else {
        label.chars().take(MAX_LABEL).collect()
    }
}

fn run(known: &Known) -> Result<Checked<Answer>, EngineError> {
    let path = known.document()?;
    let date = past_date(known.answer("since"));
    let document = match known.origin {
        Origin::Window(_) => {
            // Resolve the document's own bibliography just as the window did at check time.
            let check = known.engine.check_with_links(path, known.cancel)?;
            if !matches!(check.result, CheckResult::Checked(checked) if checked.read.complete) {
                return Err(EngineError::because(
                    ErrorCode::BadInput,
                    ErrorReason::DocumentCitations,
                ));
            }
            check.online.ok_or_else(input)?
        }
        Origin::Command => {
            known.online()?;
            if date.is_none() {
                return Err(input());
            }
            known.engine.online_manuscript(path, known.cancel)?
        }
        Origin::App => return Err(input()),
    };
    let dois = manuscript_inputs(&document, Kind::Doi, known.cancel)?;
    let outgoing = asked(&dois);
    if let Origin::Window(shown) = &known.origin {
        let changed = shown.as_ref() != Some(&super::fingerprint(&outgoing)?);
        if date.is_none() || changed {
            let name = label(path, "");
            let since = today()
                .checked_sub(jiff::Span::new().months(3))
                .map(|date| date.to_string())
                .unwrap_or_default();
            let mut message = known.counted("new-works-ask", &[("label", &name)], outgoing.len());
            if changed && shown.is_some() {
                message = format!("{} {message}", known.word("new-works-changed"));
            }
            return known.checked(Answer::Ask {
                wrong: date.is_none().then_some("since"),
                error: input(),
                form: Form {
                    shown: None,
                    message: Some(message),
                    defaults: [("label", name), ("since", since)].into(),
                    citations: outgoing.into_iter().map(str::to_owned).collect(),
                },
            });
        }
    }
    // No file is read again. Search only the list checked against the form.
    let from = date.ok_or_else(input)?;
    let found = find(&known.online()?, &dois, &outgoing, from, known.cancel)?;
    let mut works = found.works;
    let count = works.len();
    works.truncate(MAX_WORKS);
    let compared = Compared {
        label: label(path, known.answer("label")),
        since: from.to_string(),
        works,
        found: count,
        compared: found.compared,
        unknown: found.unknown,
        not_checked: found.not_checked,
        unresolved_citations: document.unresolved,
        complete: found.complete,
    };
    known.checked(Answer::Report(compared.shown(known)))
}

/// Whether a DOI can stand in a filter: these characters are the filter's own.
fn filters(doi: &str) -> bool {
    doi.len() <= MAX_DOI
        && !doi.contains(|c: char| c.is_whitespace() || c.is_control() || ['|', ',', '+', '"', '\\', '$'].contains(&c))
}

/// The DOIs a search asks about, in the draft's order.
fn asked(dois: &[String]) -> Vec<&str> {
    let dois = dois.iter().map(String::as_str);
    dois.filter(|doi| filters(doi)).take(MAX_REFERENCES).collect()
}

/// A withdrawn permission or a cancelled request ends the search. After any other
/// failure Ibis asks nothing more and keeps what it has.
fn ends(error: &EngineError) -> bool {
    error.code == ErrorCode::Cancelled
        || matches!(
            error.reason,
            Some(ErrorReason::OnlineActionsOff | ErrorReason::OnlineServiceOff)
        )
}

fn find(
    http: &Http,
    dois: &[String],
    outgoing: &[&str],
    since: Date,
    cancel: &Cancellation,
) -> Result<Found, EngineError> {
    http.require(OnlineService::Openalex)?;
    let mut failure = None;
    let mut known = BTreeMap::new();
    let mut answered = BTreeSet::new();
    let mut whole = true;
    for batch in outgoing.chunks(BATCH) {
        cancel.check()?;
        match overlap::by_dois(http, batch) {
            Ok((works, more)) => {
                // With works left out, a DOI without one here may still have one.
                let seen: BTreeSet<_> = works.iter().map(|(_, shared)| shared.doi.as_str()).collect();
                answered.extend(batch.iter().copied().filter(|doi| !more || seen.contains(doi)));
                whole &= !more;
                known.extend(works);
            }
            Err(error) if ends(&error) => return Err(error),
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    let compared: BTreeSet<_> = known.values().map(|shared| shared.doi.clone()).collect();
    let mut found = Found {
        works: Vec::new(),
        compared: compared.len(),
        unknown: answered
            .iter()
            .filter(|doi| !compared.contains(**doi))
            .map(|doi| (*doi).to_owned())
            .collect(),
        not_checked: dois.len() - answered.len(),
        complete: whole && failure.is_none(),
    };
    if known.is_empty() {
        return failure.map_or(Ok(found), Err);
    }

    // OpenAlex can hold one DOI many times. Each DOI has its first work asked about
    // before any has a second, and the limit keeps the number of requests.
    let mut first = BTreeSet::new();
    let (mut digits, others): (Vec<_>, Vec<_>) = known.iter().partition(|(_, shared)| first.insert(&shared.doi));
    digits.extend(others);
    found.complete &= digits.len() <= MAX_REFERENCES;
    let digits: Vec<_> = digits
        .into_iter()
        .take(MAX_REFERENCES)
        .map(|(digits, _)| digits.as_str())
        .collect();

    // A work dated ahead of today is not published yet.
    let until = today();
    let mut works = BTreeMap::new();
    let mut read = false;
    'asking: for batch in digits.chunks(BATCH) {
        for page in 1..=PAGES {
            cancel.check()?;
            match overlap::citing(http, batch, (since, until), page) {
                Ok((citing, more)) => {
                    read = true;
                    works.extend(citing.into_iter().map(|work| (work.digits.clone(), work)));
                    if !more {
                        break;
                    }
                    found.complete &= page < PAGES;
                }
                Err(error) if ends(&error) => return Err(error),
                Err(error) => {
                    if !read {
                        return Err(error);
                    }
                    found.complete = false;
                    break 'asking;
                }
            }
        }
    }
    cancel.check()?;

    let cited: BTreeSet<_> = dois.iter().map(String::as_str).collect();
    for work in works.into_values() {
        if known.contains_key(&work.digits)
            || work.doi.as_deref().is_some_and(|doi| cited.contains(doi))
            || !(since..=until).contains(&work.date)
        {
            continue;
        }
        let shared: BTreeMap<_, _> = work
            .references
            .iter()
            .filter_map(|digits| known.get(digits))
            .map(|shared| (&shared.doi, shared))
            .collect();
        if shared.is_empty() {
            continue;
        }
        found.works.push(NewWork {
            id: format!("https://openalex.org/W{}", work.digits),
            doi: work.doi,
            title: work.title,
            container: work.container,
            published: work.date.to_string(),
            shared: shared.into_values().cloned().collect(),
        });
    }
    found.works.sort_by(|a, b| {
        let overlap = b.shared.len().cmp(&a.shared.len());
        overlap
            .then_with(|| b.published.cmp(&a.published))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(found)
}

impl NewWork {
    /// Where to read about it.
    fn link(&self) -> String {
        let page = self.doi.as_ref().and_then(|doi| {
            let mut page = url::Url::parse("https://doi.org/").ok()?;
            doi_path(&mut page, doi).ok()?;
            Some(page.into())
        });
        page.unwrap_or_else(|| self.id.clone())
    }

    /// The work on one line, and on the next the references it shares.
    fn line(&self, known: &Known) -> String {
        let about: Vec<_> = [Some(self.title.as_str()), self.container.as_deref()]
            .into_iter()
            .flatten()
            .chain([self.published.as_str(), self.doi.as_deref().unwrap_or(self.id.as_str())])
            .collect();
        let mut named: Vec<_> = self
            .shared
            .iter()
            .take(NAMED)
            .map(|shared| shared.title.as_deref().unwrap_or(&shared.doi))
            .collect();
        if self.shared.len() > NAMED {
            named.push("…");
        }
        let shares = known.counted("new-works-shares", &[("works", &named.join("; "))], self.shared.len());
        format!("{}\n{shares}", about.join(" · "))
    }
}

impl Compared {
    fn shown(&self, known: &Known) -> Report {
        Report {
            summary: self.summary(known),
            findings: self
                .works
                .iter()
                .map(|work| Finding {
                    kind: HomeFindingKind::NewWork,
                    text: work.line(known),
                    opens: Some(work.link()),
                })
                .collect(),
            notes: self.notes(known),
            data: super::named(self),
            found: !self.complete || self.not_checked > 0 || self.unresolved_citations > 0,
        }
    }

    fn summary(&self, known: &Known) -> String {
        let args = [("label", self.label.as_str()), ("since", self.since.as_str())];
        let id = if self.compared == 0 {
            "new-works-nothing-compared"
        } else if self.found == 0 {
            "new-works-none"
        } else {
            "new-works-found"
        };
        known.counted(id, &args, self.found)
    }

    /// What was left out, one sentence each.
    fn notes(&self, known: &Known) -> Vec<String> {
        let mut notes = Vec::new();
        let mut note = |id, count| {
            if count > 0 {
                notes.push(known.counted(id, &[], count));
            }
        };
        note(
            "new-works-shown",
            if self.found > self.works.len() {
                self.works.len()
            } else {
                0
            },
        );
        note("new-works-incomplete", usize::from(!self.complete));
        note("new-works-not-checked", self.not_checked);
        note("new-works-unknown", self.unknown.len());
        note("new-works-unresolved", self.unresolved_citations);
        notes
    }
}

#[cfg(test)]
mod tests;
