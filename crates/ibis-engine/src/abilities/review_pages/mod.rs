//! Offer a fresh PDF comparison even when an older index agreed on the pages.
use super::{Ability, Draft, Online, Reads, Run, Takes};
use crate::home::{Target, Work, document};
use crate::request::AbilityRequest;
use crate::{CheckResult, ManuscriptKind, PagesResult};
use ibis_core::contract::home::{
    CardAsk, CardRow, CardTick, HomeLineChange, HomeResult, HomeSave,
};
use ibis_core::contract::{EngineError, ErrorCode};
use std::path::Path;

pub(super) static ABILITY: Ability = Ability {
    id: "review-pages",
    mode: Some("correct-pages"),
    docs: "Review the pages cited for quotations against the attached PDFs.",
    help: include_str!("help.md"),
    after_help: None,
    reads: Reads::AnyLibrary,
    takes: &[Takes::Document],
    asks: &[],
    offer_if: None,
    online: Online::Never,
    lookup: None,
    for_apps: None,
    run: Run::Review { offers, run },
};

fn offers(draft: &Draft) -> Result<Vec<AbilityRequest>, EngineError> {
    if let CheckResult::Checked(found) = &draft.check.result
        && draft.set.is_none()
        && found.read.complete
        && found.read.kind != ManuscriptKind::Comments
        && draft.check.citations.iter().any(|citation| citation.quoted_page)
    {
        return Ok(vec![AbilityRequest::of(ABILITY.id)]);
    }
    Ok(Vec::new())
}

fn run(work: &Work, request: AbilityRequest) -> Result<HomeResult, String> {
    let document = work.offered_document(&request)?;
    let review = match work.pages(&document, Vec::new(), None)? {
        PagesResult::Review(review) => review,
        PagesResult::Refused(refusal) => return Err(refusal.message(work.words)),
        PagesResult::Written(_) => return Err(work.words.error(ErrorCode::Internal.into())),
    };
    let findings = work.unresolved_pages(&document, &review.unresolved);
    let mut report = document::plain_report(review.count(work.words.0), findings);
    let paragraphs = matches!(review.kind, crate::ManuscriptKind::Docx | crate::ManuscriptKind::Odt);
    report.note = Some(work.words.get("home-pages-limits"));
    if !review.corrections.is_empty() {
        let name = Path::new(&document.path);
        let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
        let rows: Vec<_> = review
            .corrections
            .into_iter()
            .map(|found| CardRow {
                id: found.id,
                title: Some(found.quote),
                tick: Some(CardTick {
                    on: false,
                    enabled: true,
                }),
                details: vec![work.place(paragraphs, &found.place)],
                line: Some(HomeLineChange {
                    before: found.before,
                    after: found.after,
                }),
                ..Default::default()
            })
            .collect();
        let file = HomeSave {
            basename: format!("{}-{}", part(name.file_stem()), work.words.get("review-pages-suffix")),
            extension: part(name.extension()),
        };
        let ask = CardAsk::Save {
            file,
            help: work.words.get("review-pages-save-help"),
        };
        let (heading, save) = (work.words.get("review-pages-choices"), work.words.get("home-pages-save"));
        report.card = Some(work.show_pages(&document.path, heading, rows, save, ask)?);
    } else {
        work.forget_pages();
    }
    report
        .actions
        .push(work.action(Target::CheckDocument { path: document.path }));
    Ok(HomeResult::Report { report })
}

#[cfg(test)]
mod tests;
