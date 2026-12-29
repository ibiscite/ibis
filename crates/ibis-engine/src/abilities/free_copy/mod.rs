//! A single explicit check. Only the DOI and configured email go to Unpaywall. Neither the
//! downloaded bytes nor the reader's answer goes through a library or index.
use super::{Ability, Answer, Finding, Form, Known, MAX_QUOTATION_CHARS, Online, Origin, Reads, Report, Run, Takes};
use crate::health::{Checked, SourceHealth};
use crate::online::{self, OpenAccessStatus};
use crate::service::reading::PassageVerdict;
use crate::{Cancellation, Engine};
use ibis_core::contract::home::HomeFindingKind;
use ibis_core::contract::settings::OnlineService;
use ibis_core::contract::{EngineError, ErrorCode, Fingerprint, Language};
use ibis_core::identifier::public_doi;
use ibis_sources::reading::DocumentText;
use serde::Serialize;

pub(super) static ABILITY: Ability = Ability {
    mode: Some("check --free-copy"),
    id: "free-copy",
    docs: "Preview checking one quotation from stdin (up to 1,024 characters) against a free PDF",
    help: include_str!("help.md"),
    after_help: Some("Send the previewed DOI and email to Unpaywall, then check the same quotation locally"),
    reads: Reads::Nothing,
    takes: &[Takes::Quotation],
    asks: &[],
    offer_if: None,
    online: Online::Asks(&[OnlineService::Unpaywall]),
    lookup: None,
    for_apps: None,
    run: Run::Plan(run),
};

fn run(known: &Known) -> Result<Checked<Answer>, EngineError> {
    let input = known.quotation.ok_or(ErrorCode::BadInput)?;
    let (confirm, language) = match &known.origin {
        Origin::Command => (input.confirm.as_deref(), None),
        Origin::Window(shown) => (shown.as_ref().map(Fingerprint::as_str), Some(known.words.0)),
        Origin::App => return Err(ErrorCode::BadInput.into()),
    };
    let check = check(known.engine, &input.doi, &input.words, confirm, language, known.cancel)?;
    let source_health = SourceHealth::of([]);
    let mut result = Report {
        summary: check.message.clone(),
        data: super::named(&check),
        notes: Vec::new(),
        findings: Vec::new(),
        found: !matches!(
            &check.outcome,
            Outcome::Preview { .. } | Outcome::Read(PassageVerdict::Found { .. })
        ),
    };
    if matches!(known.origin, Origin::Command) {
        if let Some(options) = check.other_copies {
            options.append_to(&mut result.summary);
        }
        if let Outcome::Preview { confirm } = check.outcome {
            result.summary.push('\n');
            result.summary.push_str(
                &crate::catalogue::text("free-copy-confirm", None, &[("token", confirm.as_str())]).unwrap_or_default(),
            );
        }
    } else if let Outcome::Preview { confirm } = check.outcome {
        return Ok(Checked {
            source_health,
            value: Answer::Ask {
                wrong: None,
                error: ErrorCode::BadInput.into(),
                form: Form {
                    message: Some(check.message),
                    shown: Some(confirm),
                    ..Form::default()
                },
            },
        });
    } else if let Some(options) = check.other_copies {
        result.notes.extend(options.note);
        result.findings = options
            .links
            .into_iter()
            .map(|link| Finding {
                kind: HomeFindingKind::Link,
                text: link.label,
                opens: Some(link.url),
            })
            .collect();
    }
    Ok(Checked {
        value: Answer::Report(result),
        source_health,
    })
}

#[derive(Debug, Serialize)]
struct Check {
    pub doi: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_copies: Option<online::CopyOptions>,
    #[serde(flatten)]
    pub outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "kebab-case")]
enum Outcome {
    Preview {
        confirm: Fingerprint,
    },
    NoCopy,
    #[serde(untagged)]
    Read(PassageVerdict),
}

/// Preview the exact disclosure first. Changing the DOI, words or email invalidates consent.
fn check(
    engine: &Engine,
    doi: &str,
    quote: &str,
    confirm: Option<&str>,
    language: Option<Language>,
    cancel: &Cancellation,
) -> Result<Check, EngineError> {
    use Outcome::*;
    use PassageVerdict::*;
    if engine.for_ai_app || !quote.chars().any(char::is_alphanumeric) || quote.chars().count() > MAX_QUOTATION_CHARS {
        return Err(ErrorCode::BadInput.into());
    }
    let doi = public_doi(doi).ok_or(ErrorCode::BadInput)?;
    let mut http = online::unpaywall_ready(engine, cancel)?.http;
    let email = http.pin_unpaywall_email()?;
    let shown = Fingerprint::of_bytes(format!("free-copy\0{doi}\0{email}\0{quote}").as_bytes());
    let say = |id: &str, args: &[(&str, &str)]| match language {
        Some(language) => crate::catalogue::say(language, id, args),
        None => crate::catalogue::text(id, None, args).unwrap_or_else(|| id.to_owned()),
    };
    if confirm != Some(shown.as_str()) {
        return Ok(Check {
            message: say("free-copy-disclosure", &[("doi", &doi), ("email", &email)]),
            doi,
            outcome: Preview { confirm: shown },
            other_copies: None,
        });
    }
    let reader = engine.pdf_reader().ok_or(ErrorCode::SourceUnavailable)?;
    let check = online::check_unpaywall(&http, doi.clone());
    cancel.check()?;
    let url = check
        .open_access
        .filter(|copy| copy.is_oa)
        .and_then(|copy| copy.pdf_url);
    let outcome = match url {
        None if check.status == OpenAccessStatus::CouldNotCheck => Read(Unchecked),
        None => NoCopy,
        Some(url) => {
            let pdf = online::snapshot_pdf(&http, &url, cancel)
                .ok()
                .and_then(|bytes| reader.snapshot_document(bytes.into(), &|| cancel.is_cancelled()).ok());
            cancel.check()?;
            Read(match pdf {
                Some(document) => {
                    crate::service::reading::check_passage(&DocumentText::from_pdf(document), quote, cancel)?
                }
                None => Unchecked,
            })
        }
    };
    let message = match &outcome {
        Preview { .. } => unreachable!(),
        Read(Unchecked) => say("free-copy-unchecked", &[]),
        Read(Inconclusive) => say("free-copy-inconclusive", &[]),
        NoCopy => say("free-copy-unavailable", &[]),
        Read(NotFound) => say("free-copy-not-found", &[]),
        Read(Multiple) => say("free-copy-multiple", &[]),
        Read(Found { pages: None }) => say("free-copy-unknown-page", &[]),
        Read(Found { pages: Some(pages) }) => say("free-copy-found", &[("pages", pages)]),
    };
    let other_copies = if matches!(outcome, NoCopy | Read(Unchecked)) {
        online::CopyOptions::for_doi(engine, language, &doi)
    } else {
        None
    };
    Ok(Check {
        doi,
        message,
        outcome,
        other_copies,
    })
}

#[cfg(test)]
mod tests;
